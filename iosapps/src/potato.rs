//! Potato Chat. It keeps the database of an early Telegram: tables with a version in
//! their names, and media in an encoding of its own.

use std::collections::HashMap;

use lovelycarve_ios::{json, places, position, present, Database, Dictionary};
use lovelycarve_plugin::{FileLocation, Result, Run, TimeConversion::Unix, View};

use crate::records::{direction, Call, Columns, Contact, Message};

pub fn analyze(run: &Run) -> Result<()> {
    for database in Database::open_all(run, &places("tgdata.db"))? {
        Store::read(run, &database)?.messages()?;
    }
    Ok(())
}

/// The table `name` of `database`, which has a version at its end.
fn versioned(run: &Run, database: &Database, name: &str) -> Result<Option<String>> {
    let mut table = None;
    let sql = format!(
        "SELECT name FROM sqlite_master
         WHERE type = 'table' AND name GLOB '{name}_v[0-9]*' ORDER BY name"
    );
    database.rows(run, &sql, |row| {
        table = row.read("name");
        Ok(())
    })?;
    Ok(table)
}

/// What the messages of an account refer to.
struct Store<'a> {
    run: &'a Run,
    view: &'a View,
    database: &'a Database,
    people: HashMap<i64, String>,
    groups: HashMap<i64, String>,
    /// The kinds of the media the device has, by their identifiers.
    media: HashMap<i64, i64>,
}

impl<'a> Store<'a> {
    fn read(run: &'a Run, database: &'a Database) -> Result<Self> {
        let mut store = Self {
            run,
            view: run.require_view()?,
            database,
            people: HashMap::new(),
            groups: HashMap::new(),
            media: HashMap::new(),
        };
        if let Some(table) = versioned(run, database, "users")? {
            let sql = format!(
                "SELECT uid AS pk, uid AS account, username, phone_number AS phone, last_seen AS time,
                        trim(coalesce(first_name, '') || ' ' || coalesce(last_name, '')) AS name
                 FROM {table} ORDER BY uid"
            );
            database.records(run, &table, &sql, |row| {
                let contact = Contact::of(row, Unix);
                store
                    .people
                    .extend(row.read::<i64>("pk").zip(contact.name.clone()));
                Ok(Some(contact))
            })?;
        }
        if let Some(table) = versioned(run, database, "media_cache")? {
            let sql = format!("SELECT media_id, media_type FROM {table}");
            database.rows(run, &sql, |row| {
                store
                    .media
                    .extend(row.read::<i64>("media_id").zip(row.read("media_type")));
                Ok(())
            })?;
        }
        let dialogs = format!("{}/shareDialogList.db", database.directory());
        if let Some(dialogs) = Database::open(run, &dialogs)? {
            if let Some(table) = versioned(run, &dialogs, "share_dialog_list_users")? {
                let sql = format!("SELECT userInfosJson FROM {table} WHERE typeId = 2");
                dialogs.rows(run, &sql, |row| {
                    let groups: String = row.read("userInfosJson").unwrap_or_default();
                    let groups = json(groups.as_bytes());
                    let groups = groups.as_ref().and_then(|groups| groups.as_array());
                    for group in groups.into_iter().flatten().filter_map(Dictionary::of) {
                        let title = present(group.text("title"));
                        store.groups.extend(group.int("groupId").zip(title));
                    }
                    Ok(())
                })?;
            }
        }
        Ok(store)
    }

    fn name(&self, id: i64) -> String {
        let name = self.people.get(&id).or_else(|| self.groups.get(&id));
        name.cloned().unwrap_or_else(|| id.to_string())
    }

    fn messages(&self) -> Result<()> {
        if let Some(table) = versioned(self.run, self.database, "messages")? {
            let sql = format!(
                "SELECT rowid AS pk, mid AS id, date AS time, message AS text, outgoing, cid AS chat_id,
                        from_id, media
                 FROM {table} ORDER BY date, mid"
            );
            self.database.rows(self.run, &sql, |row| {
                let mut message = Message::of(row, Unix);
                message.chat = row.read("chat_id").map(|chat| self.name(chat));
                message.sender = row
                    .read("from_id")
                    .filter(|_| message.outgoing != Some(true))
                    .map(|sender| self.name(sender));
                let media: Vec<u8> = row.read("media").unwrap_or_default();
                self.emit(message, &media, &table, row.read("pk"))
            })?;
        }
        if let Some(table) = versioned(self.run, self.database, "channel_messages")? {
            let sql = format!("SELECT rowid AS pk, data FROM {table} ORDER BY rowid");
            self.database.rows(self.run, &sql, |row| {
                let data: Vec<u8> = row.read("data").unwrap_or_default();
                let field = |name: &str| {
                    let mut fields = fields(&data);
                    fields.find_map(|(field, value)| (field == name.as_bytes()).then_some(value))
                };
                let number = |name| {
                    let bytes = field(name)?.first_chunk()?;
                    Some(i64::from(i32::from_le_bytes(*bytes)))
                };
                // Identifiers of groups are negative.
                let chat = number("ti").or_else(|| number("ci")).map(i64::abs);
                let outgoing = number("out").map(|outgoing| outgoing != 0);
                let text = field("t").map(|text| String::from_utf8_lossy(text).into_owned());
                let message = Message {
                    time: number("d").and_then(|date| Unix.read(date)),
                    chat: chat.map(|chat| self.name(chat)),
                    sender: number("fi")
                        .filter(|_| outgoing != Some(true))
                        .map(|sender| self.name(sender)),
                    outgoing: Some(outgoing == Some(true)),
                    text: present(text),
                    chat_id: chat.map(|chat| chat.to_string()),
                    id: number("i").map(|id| id.to_string()),
                    ..Message::default()
                };
                let media = field("md").unwrap_or_default();
                self.emit(message, media, &table, row.read("pk"))
            })?;
        }
        Ok(())
    }

    /// Emits `message` with what its media hold.
    fn emit(
        &self,
        mut message: Message,
        media: &[u8],
        table: &str,
        row: Option<i64>,
    ) -> Result<()> {
        let source = self.database.row(table, row);
        let number = |at: usize| Some(f64::from_le_bytes(*media.get(at..)?.first_chunk()?));
        match media.get(4..8) {
            Some([0x6e, 0xd0, 0x9e, 0x0c]) => {
                message.kind = Some("location".to_owned());
                message.position = position(number(12), number(20), None);
            }
            Some([0x63, 0x56, 0x0a, 0xb9]) => message.kind = Some("contact".to_owned()),
            Some([0x8b, 0xe2, 0x67, 0x11]) => {
                message.kind = Some("call".to_owned());
                let seconds = media.get(32..36).and_then(|bytes| bytes.first_chunk());
                let call = Call {
                    time: message.time.clone(),
                    party: message.chat.clone(),
                    direction: message.outgoing.map(|it| direction(it).to_owned()),
                    duration: seconds.map(|bytes| f64::from(u32::from_le_bytes(*bytes))),
                    outcome: None,
                    video: media.get(16).map(|kind| matches!(kind, 0x05 | 0x27)),
                };
                self.run.record(&call).source(source.clone()).emit()?;
            }
            _ => {
                if let Some((kind, file)) = self.attachment(media)? {
                    message.kind = Some(kind.to_owned());
                    message.attachment = file;
                }
            }
        }
        self.run.record(&message).source(source).emit()
    }

    /// The kind and the file of the first media the device has.
    fn attachment(&self, media: &[u8]) -> Result<Option<(&'static str, Option<FileLocation>)>> {
        let mut identifiers = media
            .windows(8)
            .filter_map(|bytes| Some(i64::from_le_bytes(*bytes.first_chunk()?)));
        let Some((id, kind)) =
            identifiers.find_map(|id| self.media.get(&id).map(|kind| (id, *kind)))
        else {
            return Ok(None);
        };
        let documents = self.database.directory();
        if kind == 1 {
            let file = self
                .view
                .file(&format!("{documents}/video/remote{id:x}.mov"))?;
            return Ok(Some(("video", file)));
        }
        let (kind, prefixes) = if kind == 2 {
            ("image", ["image-remote-", "image-local"])
        } else {
            ("document", ["", "local"])
        };
        for prefix in prefixes {
            let directory = format!("{documents}/files/{prefix}{id:x}");
            for node in self.view.list_or_empty(&directory)? {
                let file = self.view.file(&format!("{directory}/{}", node.name))?;
                if file.is_some() {
                    return Ok(Some((kind, file)));
                }
            }
        }
        Ok(Some((kind, None)))
    }
}

/// The fields of an object: a short name, a type and a value each.
fn fields(mut data: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    std::iter::from_fn(move || {
        let (length, rest) = data.split_first()?;
        let (name, rest) = rest.split_at_checked(usize::from(*length))?;
        let (kind, mut rest) = rest.split_first()?;
        let length = match kind {
            2 => 4,
            3 => 8,
            // Text and bytes follow their length.
            1 | 6 => {
                let mut length = 0_usize;
                for shift in (0..28).step_by(7) {
                    let (byte, after) = rest.split_first()?;
                    rest = after;
                    length |= usize::from(byte & 0x7f) << shift;
                    if byte & 0x80 == 0 {
                        break;
                    }
                }
                length
            }
            _ => return None,
        };
        let (value, rest) = rest.split_at_checked(length)?;
        data = rest;
        Some((name, value))
    })
}

#[cfg(test)]
mod tests {
    use super::fields;

    #[test]
    fn fields_end_at_the_first_that_is_cut() {
        let data = b"\x01t\x01\x02hi\x02fi\x02\x07\0\0\0\x03out\x01\x7f";
        let fields: Vec<_> = fields(data).collect();
        assert_eq!(
            fields,
            [(&b"t"[..], &b"hi"[..]), (&b"fi"[..], &[7, 0, 0, 0][..])]
        );
    }
}
