//! Whom the user dealt with, and what apps told the user.

use std::collections::HashMap;

use lovelycarve_ios::{
    activity::{knowledge, log},
    joined, present, property_list, Database, Dictionary, HOME,
};
use lovelycarve_plugin::{Record, Result, Run, TimeConversion, Timestamp, Value};

#[derive(Record)]
#[record(
    id = "ios.interaction",
    label = "联系人往来",
    title = "{sender} {recipients}",
    icon = "icons/interaction.svg",
    group = "app"
)]
pub struct Interaction {
    #[field(label = "时间", timeline = "interaction", key)]
    start: Option<Timestamp>,
    #[field(label = "结束时间")]
    end: Option<Timestamp>,
    #[field(
        label = "方向",
        kind = "enum",
        choices = "incoming=收到,outgoing=发出,both=双向"
    )]
    direction: Option<&'static str>,
    #[field(label = "发起方", key)]
    sender: Option<String>,
    #[field(label = "接收方", key)]
    recipients: Option<String>,
    #[field(label = "应用", key)]
    app: Option<String>,
    #[field(label = "本机账号", hidden)]
    account: Option<String>,
}

pub fn interactions(run: &Run) -> Result<()> {
    let path = format!("{HOME}/Library/CoreDuet/People/interactionC.db");
    let Some(database) = Database::open(run, &path)? else {
        return Ok(());
    };
    let mut recipients: HashMap<i64, Vec<String>> = HashMap::new();
    if let Some([table, contact, interaction]) =
        database.relation("RECIPIENTS", "INTERACTIONRECIPIENT")?
    {
        let sql = format!(
            "SELECT j.{interaction} AS interaction, c.ZDISPLAYNAME, c.ZIDENTIFIER
             FROM {table} j JOIN ZCONTACTS c ON c.Z_PK = j.{contact} ORDER BY c.Z_PK"
        );
        database.rows(run, &sql, |row| {
            let contact = named(row.read("ZDISPLAYNAME"), row.read("ZIDENTIFIER"));
            if let (Some(interaction), Some(contact)) = (row.read("interaction"), contact) {
                recipients.entry(interaction).or_default().push(contact);
            }
            Ok(())
        })?;
    }
    let sql =
        "SELECT i.Z_PK AS id, i.ZSTARTDATE, i.ZENDDATE, i.ZDIRECTION, i.ZBUNDLEID, i.ZACCOUNT,
                      c.ZDISPLAYNAME, c.ZIDENTIFIER
               FROM ZINTERACTIONS i LEFT JOIN ZCONTACTS c ON c.Z_PK = i.ZSENDER ORDER BY i.Z_PK";
    database.rows(run, sql, |row| {
        let id = row.read::<i64>("id");
        run.record(&Interaction {
            start: row.time("ZSTARTDATE", TimeConversion::MacAbsolute),
            end: row.time("ZENDDATE", TimeConversion::MacAbsolute),
            direction: match row.read::<i64>("ZDIRECTION") {
                Some(0) => Some("incoming"),
                Some(1) => Some("outgoing"),
                Some(2) => Some("both"),
                _ => None,
            },
            sender: named(row.read("ZDISPLAYNAME"), row.read("ZIDENTIFIER")),
            recipients: id
                .and_then(|id| recipients.remove(&id))
                .map(|recipients| recipients.join(", ")),
            app: row.read("ZBUNDLEID"),
            account: present(row.read("ZACCOUNT")),
        })
        .source(database.row("ZINTERACTIONS", id))
        .emit()
    })
}

/// A contact by name and by the number or address it is reached at.
fn named(name: Option<String>, identifier: Option<String>) -> Option<String> {
    match (present(name), present(identifier)) {
        (Some(name), Some(identifier)) if name != identifier => {
            Some(format!("{name} ({identifier})"))
        }
        (name, identifier) => name.or(identifier),
    }
}

#[derive(Default, Record)]
#[record(
    id = "ios.notification",
    label = "通知",
    title = "{title}",
    icon = "icons/notification.svg",
    group = "app"
)]
pub struct Notification {
    #[field(label = "时间", timeline = "notified", key)]
    time: Option<Timestamp>,
    #[field(label = "应用", key)]
    app: Option<String>,
    #[field(label = "标题", key)]
    title: Option<String>,
    #[field(label = "内容")]
    text: Option<String>,
    #[field(label = "发送者")]
    sender: Option<String>,
    #[field(
        label = "处理",
        key,
        kind = "enum",
        choices = "delivered=送达,opened=打开,cleared=清除"
    )]
    outcome: Option<&'static str>,
}

/// The names of what becomes of a notification, by the numbers logs use.
const USES: [&str; 10] = [
    "Unknown",
    "Receive",
    "DefaultAction",
    "SuppAction",
    "Clear",
    "ClearAll",
    "IndirectClear",
    "Hidden",
    "Orb",
    "Dismiss",
];

/// What a name of [`USES`] tells; nothing for changes on the screen.
fn outcome_of(name: &str) -> Option<&'static str> {
    match name {
        "Receive" => Some("delivered"),
        "DefaultAction" | "SuppAction" => Some("opened"),
        "Clear" | "ClearAll" | "IndirectClear" | "Dismiss" => Some("cleared"),
        _ => None,
    }
}

pub fn notifications(run: &Run) -> Result<()> {
    let directory = format!("{HOME}/Library/UserNotifications");
    // Directories are named after their apps, or after identifiers a list gives
    // the apps of.
    let library = property_list(run, &format!("{directory}/Library.plist"))?;
    let library = library.map(|library| library.unarchive().unwrap_or(library.value().clone()));
    let apps: HashMap<String, &str> = library
        .as_ref()
        .and_then(Dictionary::of)
        .into_iter()
        .flat_map(Dictionary::entries)
        .filter_map(|(app, directory)| Some((directory.as_str()?.to_owned(), app)))
        .collect();
    let pattern = format!("{directory}/*/DeliveredNotifications.plist");
    for path in run.require_view()?.find(&[&pattern])? {
        let Some(plist) = property_list(run, &path)? else {
            continue;
        };
        let place = path.rsplit('/').nth(1).unwrap_or_default();
        let app = apps.get(place).copied().unwrap_or(place);
        let delivered = plist.unarchive();
        let delivered = delivered.as_ref().and_then(Value::as_array);
        for item in delivered.into_iter().flatten().filter_map(Dictionary::of) {
            let text = |key| present(item.text(key));
            run.record(&Notification {
                time: item.time("AppNotificationCreationDate"),
                app: Some(app.to_owned()),
                title: joined(
                    [
                        text("AppNotificationTitle"),
                        text("AppNotificationSubtitle"),
                    ],
                    " ",
                ),
                text: text("AppNotificationMessage"),
                sender: text("CommunicationContextDisplayName"),
                outcome: None,
            })
            .source(plist.source().clone())
            .emit()?;
        }
    }
    if let Some(database) = knowledge(run)? {
        let sql = "SELECT o.Z_PK AS pk, o.ZSTARTDATE, o.ZVALUESTRING,
                          m.Z_DKNOTIFICATIONUSAGEMETADATAKEY__BUNDLEID AS app
                   FROM ZOBJECT o LEFT JOIN ZSTRUCTUREDMETADATA m ON m.Z_PK = o.ZSTRUCTUREDMETADATA
                   WHERE o.ZSTREAMNAME = '/notification/usage' ORDER BY o.Z_PK";
        database.records(run, "ZOBJECT", sql, |row| {
            let outcome = row.read::<String>("ZVALUESTRING");
            let outcome = outcome.and_then(|name| outcome_of(&name));
            Ok(outcome.map(|outcome| Notification {
                time: row.time("ZSTARTDATE", TimeConversion::MacAbsolute),
                app: present(row.read("app")),
                outcome: Some(outcome),
                ..Notification::default()
            }))
        })?;
    }
    for name in ["Notification", "Notification.Usage"] {
        log(run, name, |entry| {
            let message = entry.message;
            let outcome = message
                .int(3)
                .and_then(|number| USES.get(usize::try_from(number).ok()?))
                .and_then(|name| outcome_of(name));
            if outcome.is_none() {
                return Ok(());
            }
            run.record(&Notification {
                time: entry.time(2).or_else(|| entry.written.clone()),
                app: message.text(4),
                title: joined([message.text(8), message.text(9)], " "),
                text: None,
                sender: present(message.text(15)),
                outcome,
            })
            .source(entry.source)
            .emit()
        })?;
    }
    Ok(())
}
