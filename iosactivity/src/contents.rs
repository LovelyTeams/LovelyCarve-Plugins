//! What the system keeps of the contents of apps, to search them and to suggest
//! them. It can outlast what the apps themselves keep.

use std::collections::HashSet;

use lovelycarve_ios::{
    activity::{knowledge, log},
    decoded, device_path, joined, position, present,
    protobuf::Message,
    xml, Dictionary,
};
use lovelycarve_plugin::{
    FileLocation, Geo, Record, Result, Run, SourceRef, TimeConversion, Timestamp, Url,
};

#[derive(Default, Record)]
#[record(
    id = "ios.kept",
    label = "留存内容",
    title = "{subject} {text}",
    icon = "icons/kept.svg",
    group = "kind"
)]
pub struct Kept {
    #[field(label = "时间", timeline = "message")]
    time: Option<Timestamp>,
    #[field(
        label = "来源",
        key,
        kind = "enum",
        choices = "message=信息,mail=邮件,note=备忘录"
    )]
    kind: &'static str,
    #[field(label = "发送方")]
    sender: Option<String>,
    #[field(label = "接收方")]
    recipients: Option<String>,
    #[field(label = "本机发送")]
    outgoing: Option<bool>,
    #[field(label = "主题")]
    subject: Option<String>,
    #[field(label = "内容")]
    text: Option<String>,
    #[field(label = "附件")]
    attachment: Option<FileLocation>,
    #[field(label = "会话标识", hidden)]
    chat: Option<String>,
    #[field(label = "标识", key, hidden)]
    id: Option<String>,
}

pub fn kept(run: &Run) -> Result<()> {
    let view = run.require_view()?;
    // The system notes the same content again and again.
    let mut seen = HashSet::new();
    let mut emit = |kept: Kept, source: SourceRef| {
        let content = (kept.subject.clone(), kept.text.clone());
        if seen.insert((kept.kind, kept.id.clone(), content)) {
            run.record(&kept).source(source).emit()?;
        }
        Ok(())
    };
    log(run, "ProactiveHarvesting.Messages", |entry| {
        let message = entry.message;
        // A name and an address.
        let person = |person: Message<'_>| joined([person.text(1), person.text(2)], " ");
        let path = message.messages(16).find_map(|file| file.text(3));
        let attachment = match path {
            Some(path) => view.file(&device_path(&path))?,
            None => None,
        };
        let kept = Kept {
            time: entry.time(3).or_else(|| entry.written.clone()),
            kind: "message",
            sender: message.message(11).and_then(person),
            recipients: joined(message.messages(12).map(person), ", "),
            outgoing: message.int(22).map(|outgoing| outgoing != 0),
            text: present(message.text(10)),
            attachment,
            chat: message.text(2),
            id: message.text(1),
            ..Kept::default()
        };
        emit(kept, entry.source)
    })?;
    for name in ["ProactiveHarvesting.Mail", "MailContent"] {
        log(run, name, |entry| {
            let mail = entry.message;
            let header = |name: &str| {
                let mut headers = mail.messages(10);
                let header = headers.find(|header| {
                    header
                        .text(1)
                        .is_some_and(|it| it.eq_ignore_ascii_case(name))
                });
                present(header?.text(2))
            };
            let kept = Kept {
                time: entry.time(3).or_else(|| entry.written.clone()),
                kind: "mail",
                sender: header("From"),
                recipients: header("To"),
                subject: present(mail.text(11)),
                text: mail.text(14).and_then(|text| xml::plain_text(&text)),
                id: mail.text(5).or_else(|| mail.text(1)),
                ..Kept::default()
            };
            emit(kept, entry.source)
        })?;
    }
    for name in ["ProactiveHarvesting.Notes", "NotesContent"] {
        log(run, name, |entry| {
            let kept = Kept {
                time: entry.time(3).or_else(|| entry.written.clone()),
                kind: "note",
                text: present(entry.message.text(5)),
                id: entry.message.text(1),
                ..Kept::default()
            };
            emit(kept, entry.source)
        })?;
    }
    Ok(())
}

#[derive(Default, Record)]
#[record(
    id = "ios.user_activity",
    label = "应用内活动",
    title = "{title} {url}",
    icon = "icons/user_activity.svg",
    group = "app"
)]
pub struct Activity {
    #[field(label = "时间", timeline = "opened", key)]
    time: Option<Timestamp>,
    #[field(label = "应用", key)]
    app: Option<String>,
    #[field(label = "标题", key)]
    title: Option<String>,
    #[field(label = "说明")]
    text: Option<String>,
    #[field(label = "网址", key)]
    url: Option<Url>,
    #[field(label = "位置")]
    position: Option<Geo>,
    #[field(label = "活动类型")]
    kind: Option<String>,
    #[field(label = "来自其他设备")]
    remote: bool,
}

impl Activity {
    /// Adds where it happened: an address, or only the name of a site.
    fn at(mut self, place: Option<String>) -> Self {
        match place {
            Some(address) if address.contains("://") => self.url = Some(Url(address)),
            site => self.title = self.title.or(site),
        }
        self
    }
}

/// A stream of activities and the fields it has them in.
struct Stream {
    name: &'static str,
    app: u32,
    kind: u32,
    title: u32,
    text: &'static [u32],
    /// The address, or what there is of it.
    url: [u32; 2],
}

const STREAMS: [Stream; 4] = [
    Stream {
        name: "App.Activity",
        app: 1,
        kind: 2,
        title: 4,
        text: &[14],
        url: [9, 0],
    },
    Stream {
        name: "App.LocationActivity",
        app: 1,
        kind: 2,
        title: 34,
        text: &[29, 26],
        url: [9, 35],
    },
    Stream {
        name: "App.WebUsage",
        app: 6,
        kind: 0,
        title: 0,
        text: &[],
        url: [4, 5],
    },
    Stream {
        name: "Safari.Navigations",
        app: 0,
        kind: 0,
        title: 0,
        text: &[],
        url: [8, 1],
    },
];

pub fn activities(run: &Run) -> Result<()> {
    if let Some(database) = knowledge(run)? {
        let activity = "m.Z_DKAPPLICATIONACTIVITYMETADATAKEY__";
        let place = "m.Z_DKLOCATIONAPPLICATIONACTIVITYMETADATAKEY__";
        let web = "m.Z_DKDIGITALHEALTHMETADATAKEY__";
        let sql = format!(
            "SELECT o.Z_PK AS pk, o.ZSTARTDATE AS time, o.ZVALUESTRING AS app,
                    coalesce({place}DISPLAYNAME, {place}LOCATIONNAME, {activity}TITLE) AS title,
                    coalesce({place}FULLYFORMATTEDADDRESS, {activity}CONTENTDESCRIPTION) AS text,
                    coalesce({activity}ITEMRELATEDCONTENTURL, {web}WEBPAGEURL, {web}WEBDOMAIN) AS url,
                    {place}LATITUDE AS latitude, {place}LONGITUDE AS longitude,
                    {activity}ACTIVITYTYPE AS kind, s.ZDEVICEID AS device
             FROM ZOBJECT o LEFT JOIN ZSTRUCTUREDMETADATA m ON m.Z_PK = o.ZSTRUCTUREDMETADATA
             LEFT JOIN ZSOURCE s ON s.Z_PK = o.ZSOURCE
             WHERE o.ZSTREAMNAME IN ('/app/activity', '/app/locationActivity', '/app/webUsage')
             ORDER BY o.Z_PK"
        );
        database.records(run, "ZOBJECT", &sql, |row| {
            let activity = Activity {
                time: row.time("time", TimeConversion::MacAbsolute),
                app: present(row.read("app")),
                title: present(row.read("title")),
                text: present(row.read("text")),
                position: position(row.read("latitude"), row.read("longitude"), None),
                kind: present(row.read("kind")),
                remote: row.read::<String>("device").is_some(),
                ..Activity::default()
            };
            Ok(Some(activity.at(present(row.read("url")))))
        })?;
    }
    for stream in STREAMS {
        log(run, stream.name, |entry| {
            let text = |field| present(entry.message.text(field));
            let activity = Activity {
                time: entry.written.clone(),
                app: text(stream.app),
                title: text(stream.title),
                text: joined(stream.text.iter().map(|field| text(*field)), ", "),
                kind: text(stream.kind),
                remote: entry.remote,
                ..Activity::default()
            };
            let activity = activity.at(stream.url.into_iter().find_map(text));
            run.record(&activity).source(entry.source).emit()
        })?;
    }
    for name in [
        "UniversalRecents.UserActivity.Metadata",
        "UserActivityMetadata",
    ] {
        log(run, name, |entry| {
            let archive = entry.message.bytes(2).and_then(decoded);
            let archive = archive.as_ref().and_then(Dictionary::of);
            let text = |field| present(entry.message.text(field));
            let activity = Activity {
                time: archive
                    .and_then(|archive| archive.time("when"))
                    .or_else(|| entry.written.clone()),
                app: text(5),
                title: archive.and_then(|archive| present(archive.text("title"))),
                kind: text(4),
                remote: entry.remote,
                ..Activity::default()
            };
            run.record(&activity.at(text(6)))
                .source(entry.source)
                .emit()
        })?;
    }
    Ok(())
}
