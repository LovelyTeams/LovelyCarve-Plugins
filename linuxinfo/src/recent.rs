//! GTK recent documents (XBEL). URIs and application commands remain inert.
use lovelycarve_plugin::{Error, Result, View};
use quick_xml::{
    events::{BytesStart, Event},
    Reader,
};
use std::collections::{BTreeMap, BTreeSet};

use crate::records::{integer, present, present_optional, timestamp, Found, Origin, Recent};

/// An element's attributes by lowercase local name.
type Fields = BTreeMap<String, String>;

fn fields(element: &BytesStart<'_>) -> Result<Fields> {
    element
        .attributes()
        .map(|attribute| {
            let attribute = attribute.map_err(|error| Error::plugin(error.to_string()))?;
            Ok((
                String::from_utf8_lossy(attribute.key.local_name().as_ref()).to_lowercase(),
                attribute
                    .unescape_value()
                    .map_err(|error| Error::plugin(error.to_string()))?
                    .into_owned(),
            ))
        })
        .collect()
}

/// A bookmark being read: its own attributes and its MIME type.
struct Bookmark {
    fields: Fields,
    mime: Option<String>,
}

fn parse(bytes: &[u8], user: &str, source: &str) -> Result<Vec<Found<Recent>>> {
    let mut reader = Reader::from_reader(bytes);
    let mut records = Vec::new();
    let mut bookmark: Option<Bookmark> = None;
    let mut events = 0;
    let mut stack = Vec::new();
    let mut root_seen = false;
    loop {
        let event = reader
            .read_event()
            .map_err(|error| Error::plugin(format!("{source} XBEL: {error}")))?;
        let start = matches!(&event, Event::Start(_));
        match event {
            Event::Start(element) | Event::Empty(element) => {
                if start {
                    if stack.len() >= 64 {
                        return Err(Error::new("RESOURCE_LIMIT", "XBEL 嵌套超过 64 层"));
                    }
                    stack.push(element.name().as_ref().to_vec());
                }
                match element.local_name().as_ref() {
                    b"xbel" => root_seen = true,
                    b"bookmark" if root_seen => {
                        if bookmark.is_some() {
                            return Err(Error::plugin("XBEL bookmark 嵌套"));
                        }
                        bookmark = Some(Bookmark {
                            fields: fields(&element)?,
                            mime: None,
                        });
                    }
                    b"mime-type" => {
                        if let Some(bookmark) = &mut bookmark {
                            if let Some(mime) = fields(&element)?.remove("type") {
                                bookmark.mime = Some(mime);
                            }
                        }
                    }
                    b"application" => {
                        if let Some(bookmark) = &bookmark {
                            let application = fields(&element)?;
                            let mark = |key: &str| bookmark.fields.get(key).map(String::as_str);
                            let app = |key: &str| application.get(key).map(String::as_str);
                            records.push(Found::new(
                                Recent {
                                    user: present(user),
                                    application: present_optional(app("name")),
                                    href: present_optional(mark("href")),
                                    mime: present_optional(bookmark.mime.as_deref()),
                                    modified: timestamp(mark("modified")),
                                    application_modified: timestamp(app("modified")),
                                    application_count: app("count").and_then(integer),
                                    application_exec: present_optional(app("exec")),
                                    added: timestamp(mark("added")),
                                    visited: present_optional(mark("visited")),
                                },
                                vec![Origin::file(source)],
                            ));
                        }
                    }
                    _ => {}
                }
            }
            Event::End(element) => {
                if stack.pop().as_deref() != Some(element.name().as_ref()) {
                    return Err(Error::plugin("XBEL 标签不匹配"));
                }
                if element.local_name().as_ref() == b"bookmark" {
                    bookmark = None;
                }
            }
            Event::DocType(_) => return Err(Error::plugin("XBEL 不接受 DTD")),
            Event::Eof => break,
            _ => {}
        }
        events += 1;
        if events > 100_000 {
            return Err(Error::new("RESOURCE_LIMIT", "XBEL 事件数量超限"));
        }
    }
    if !root_seen || bookmark.is_some() || !stack.is_empty() {
        return Err(Error::plugin("XBEL 根元素缺失或文件未结束"));
    }
    Ok(records)
}

pub fn collect(volume: &View) -> Result<Vec<Found<Recent>>> {
    let mut homes = BTreeSet::new();
    for user in crate::users::parse_passwd(
        crate::evidence::text(volume, "etc/passwd", 8 * 1024 * 1024)?.as_deref(),
    ) {
        if user.home != "/" && user.home != "/nonexistent" {
            homes.insert((user.name, user.home.trim_start_matches('/').to_owned()));
        }
    }
    let mut records = Vec::new();
    for (user, home) in homes {
        let source = format!("{home}/.local/share/recently-used.xbel");
        volume.context().check_cancelled()?;
        if let Some(bytes) = crate::evidence::read(volume, &source, 8 * 1024 * 1024)? {
            records.extend(parse(&bytes, &user, &source)?);
        }
    }
    Ok(records)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn applications_entities_and_invalid_xml() {
        let records = parse(br#"<xbel xmlns:b="urn:bookmark"><bookmark href="file:///a%20b" modified="2022-05-25T15:30:06Z"><b:mime-type type="text/plain"/><b:application name="gedit" exec="&apos;gedit %u&apos;" count="3"/><b:application name="other" count="1"/></bookmark></xbel>"#, "alice", "a.xbel").unwrap();
        assert_eq!(records.len(), 2);
        assert_eq!(
            records[0].record.application_exec.as_deref(),
            Some("'gedit %u'")
        );
        assert_eq!(records[0].record.application_count, Some(3));
        assert_eq!(records[1].record.mime.as_deref(), Some("text/plain"));
        assert_eq!(
            records[1]
                .record
                .modified
                .as_ref()
                .map(|time| time.as_str()),
            Some("2022-05-25T15:30:06Z")
        );
        assert!(parse(b"<!DOCTYPE xbel><xbel/>", "a", "a").is_err());
        assert!(parse(b"<xbel><bookmark>", "a", "a").is_err());
    }
}
