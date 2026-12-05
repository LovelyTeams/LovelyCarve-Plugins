//! Calendar events and reminders.

use std::collections::HashMap;

use lovelycarve_ios::{database::is_entity, joined, position, present, Database, GROUPS, HOME};
use lovelycarve_plugin::{Geo, Record, Result, Run, SqliteRow, TimeConversion, Timestamp, Url};

#[derive(Record)]
#[record(
    id = "ios.event",
    label = "日历事件",
    title = "{title}",
    icon = "icons/event.svg",
    group = "calendar",
    location(position = "position", time = "start")
)]
pub struct Event {
    #[field(label = "开始时间", timeline = "event", key)]
    start: Option<Timestamp>,
    #[field(label = "结束时间")]
    end: Option<Timestamp>,
    #[field(label = "标题", key)]
    title: Option<String>,
    #[field(label = "日历")]
    calendar: Option<String>,
    #[field(label = "账号")]
    account: Option<String>,
    #[field(label = "地点")]
    place: Option<String>,
    #[field(label = "位置")]
    position: Option<Geo>,
    #[field(label = "组织者")]
    organizer: Option<String>,
    #[field(label = "参与者")]
    invitees: Vec<String>,
    #[field(label = "备注")]
    note: Option<String>,
    #[field(label = "网址", hidden)]
    link: Option<Url>,
    #[field(label = "附件", hidden)]
    attachments: Vec<String>,
    #[field(label = "生日", hidden)]
    birthday: bool,
    #[field(label = "创建时间", timeline = "created")]
    created: Option<Timestamp>,
    #[field(label = "修改时间", timeline = "modified")]
    modified: Option<Timestamp>,
}

pub fn events(run: &Run) -> Result<()> {
    let places = [
        format!("{HOME}/Library/Calendar/Calendar.sqlitedb"),
        format!("{GROUPS}/*/Calendar.sqlitedb"),
    ];
    for database in Database::open_all(run, &places.each_ref().map(String::as_str))? {
        calendar(run, &database)?;
    }
    Ok(())
}

fn calendar(run: &Run, database: &Database) -> Result<()> {
    let mut invitees = people(run, database)?;
    let mut attachments = attachments(run, database)?;
    let sql = "SELECT i.ROWID AS id, i.summary, i.description, i.start_date, i.end_date,
                      i.start_tz, i.all_day, i.calendar_scale, i.url, i.conference_url,
                      i.conference_url_detected, i.creation_date, i.last_modified,
                      c.title AS calendar, s.name AS account, l.title AS place, l.address,
                      l.latitude, l.longitude, p.email AS organizer_email,
                      o.display_name AS organizer_name
               FROM CalendarItem i
               LEFT JOIN Calendar c ON c.ROWID = i.calendar_id
               LEFT JOIN Store s ON s.ROWID = c.store_id
               LEFT JOIN Location l ON l.ROWID = i.location_id
               LEFT JOIN Participant p ON p.ROWID = i.organizer_id
               LEFT JOIN Identity o ON o.ROWID = p.identity_id
               ORDER BY i.start_date, i.ROWID";
    database.rows(run, sql, |row| {
        let id = row.read::<i64>("id");
        // All-day events and events without a time zone are on the clock of
        // wherever the device is.
        let floating = row.read::<bool>("all_day") == Some(true)
            || row.read::<String>("start_tz").as_deref() == Some("_float");
        let time = |column| {
            let time = row.time(column, TimeConversion::MacAbsolute)?;
            if floating {
                Timestamp::parse(time.as_str().trim_end_matches('Z'))
            } else {
                Some(time)
            }
        };
        run.record(&Event {
            start: time("start_date"),
            end: time("end_date"),
            title: row.read("summary"),
            calendar: row.read("calendar"),
            account: row.read("account"),
            place: joined([row.read("place"), row.read("address")], " "),
            position: position(row.read("latitude"), row.read("longitude"), None),
            organizer: person(row.read("organizer_name"), row.read("organizer_email")),
            invitees: id.and_then(|id| invitees.remove(&id)).unwrap_or_default(),
            note: present(row.read("description")),
            link: ["conference_url", "conference_url_detected", "url"]
                .into_iter()
                .find_map(|column| present(row.read(column)))
                .map(Url),
            attachments: id
                .and_then(|id| attachments.remove(&id))
                .unwrap_or_default(),
            birthday: row.read::<String>("calendar_scale").as_deref() == Some("gregorian"),
            created: row.time("creation_date", TimeConversion::MacAbsolute),
            modified: row.time("last_modified", TimeConversion::MacAbsolute),
        })
        .source(database.row("CalendarItem", id))
        .emit()
    })
}

/// A person by name and mail address.
fn person(name: Option<String>, address: Option<String>) -> Option<String> {
    let address = present(address).map(|address| address.trim_start_matches("mailto:").to_owned());
    match (present(name), address) {
        (Some(name), Some(address)) if name != address => Some(format!("{name} ({address})")),
        (name, address) => name.or(address),
    }
}

fn people(run: &Run, database: &Database) -> Result<HashMap<i64, Vec<String>>> {
    let mut people: HashMap<i64, Vec<String>> = HashMap::new();
    let sql = "SELECT p.owner_id, p.email, i.display_name FROM Participant p
               LEFT JOIN Identity i ON i.ROWID = p.identity_id
               WHERE p.entity_type = 7 ORDER BY p.ROWID";
    database.rows(run, sql, |row| {
        let person = person(row.read("display_name"), row.read("email"));
        if let (Some(event), Some(person)) = (row.read("owner_id"), person) {
            people.entry(event).or_default().push(person);
        }
        Ok(())
    })?;
    Ok(people)
}

fn attachments(run: &Run, database: &Database) -> Result<HashMap<i64, Vec<String>>> {
    let sql = if database.has_table("AttachmentFile")? {
        "SELECT a.owner_id, f.filename FROM Attachment a
         JOIN AttachmentFile f ON f.ROWID = a.file_id ORDER BY a.ROWID"
    } else {
        "SELECT owner_id, filename FROM Attachment ORDER BY ROWID"
    };
    let mut attachments: HashMap<i64, Vec<String>> = HashMap::new();
    database.rows(run, sql, |row| {
        if let (Some(event), Some(name)) = (row.read("owner_id"), row.read("filename")) {
            attachments.entry(event).or_default().push(name);
        }
        Ok(())
    })?;
    Ok(attachments)
}

#[derive(Record)]
#[record(
    id = "ios.reminder",
    label = "提醒事项",
    title = "{title}",
    icon = "icons/reminder.svg",
    group = "list",
    deleted = "deleted"
)]
pub struct Reminder {
    #[field(label = "标题", key)]
    title: Option<String>,
    #[field(label = "备注")]
    note: Option<String>,
    #[field(label = "列表")]
    list: Option<String>,
    #[field(label = "截止时间", timeline = "event")]
    due: Option<Timestamp>,
    #[field(label = "已完成")]
    completed: Option<bool>,
    #[field(label = "完成时间", timeline = "completed")]
    finished: Option<Timestamp>,
    #[field(label = "旗标", hidden)]
    flagged: Option<bool>,
    #[field(label = "创建时间", timeline = "created", key)]
    created: Option<Timestamp>,
    #[field(label = "修改时间", timeline = "modified")]
    modified: Option<Timestamp>,
    #[field(label = "已删除", hidden)]
    deleted: bool,
}

pub fn reminders(run: &Run) -> Result<()> {
    let places = [
        format!("{GROUPS}/*/Container_v1/Stores/*.sqlite"),
        format!("{HOME}/Library/Reminders/Container_v1/Stores/*.sqlite"),
    ];
    for database in Database::open_all(run, &places.each_ref().map(String::as_str))? {
        if database.has_table("ZREMCDREMINDER")? {
            list(run, &database, "ZREMCDREMINDER", "1")?;
        } else if database.has_table("ZREMCDOBJECT")? {
            // Earlier versions keep every entity in one table.
            list(run, &database, "ZREMCDOBJECT", &is_entity("REMCDReminder"))?;
        }
    }
    Ok(())
}

/// The reminders among the rows of `table`: those where `condition` holds.
fn list(run: &Run, database: &Database, table: &str, condition: &str) -> Result<()> {
    let reminder = |name| database.property(table, condition, name, "r");
    let columns = [
        ("title", reminder("ZTITLE")?),
        ("note", reminder("ZNOTES")?),
        ("due", reminder("ZDUEDATE")?),
        ("completed", reminder("ZCOMPLETED")?),
        ("finished", reminder("ZCOMPLETIONDATE")?),
        ("flagged", reminder("ZFLAGGED")?),
        ("created", reminder("ZCREATIONDATE")?),
        ("modified", reminder("ZLASTMODIFIEDDATE")?),
        ("deleted", reminder("ZMARKEDFORDELETION")?),
        ("list", reminder("ZLIST")?),
    ]
    .map(|(name, column)| format!("{column} AS {name}"))
    .join(", ");
    let lists = lists(run, database, table)?;
    let sql =
        format!("SELECT r.Z_PK AS id, {columns} FROM {table} r WHERE {condition} ORDER BY r.Z_PK");
    database.rows(run, &sql, |row: &SqliteRow| {
        let time = |column| row.time(column, TimeConversion::MacAbsolute);
        run.record(&Reminder {
            title: row.read("title"),
            note: present(row.read("note")),
            list: row
                .read::<i64>("list")
                .and_then(|list| lists.get(&list).cloned()),
            due: time("due"),
            completed: row.read("completed"),
            finished: time("finished"),
            flagged: row.read("flagged"),
            created: time("created"),
            modified: time("modified"),
            deleted: row.read("deleted").unwrap_or_default(),
        })
        .source(database.row(table, row.read("id")))
        .emit()
    })
}

/// The names of the lists.
fn lists(run: &Run, database: &Database, table: &str) -> Result<HashMap<i64, String>> {
    let mut lists = HashMap::new();
    let sql = if database.has_table("ZREMCDBASELIST")? {
        "SELECT Z_PK AS id, ZNAME AS name FROM ZREMCDBASELIST".to_owned()
    } else {
        let list = is_entity("REMCDList");
        let name = database.property(table, &list, "ZNAME", "l")?;
        format!("SELECT l.Z_PK AS id, {name} AS name FROM {table} l WHERE {list}")
    };
    database.rows(run, &sql, |row| {
        if let (Some(id), Some(name)) = (row.read("id"), row.read("name")) {
            lists.insert(id, name);
        }
        Ok(())
    })?;
    Ok(lists)
}
