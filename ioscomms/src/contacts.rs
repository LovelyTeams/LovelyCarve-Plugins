//! The address book.

use std::collections::HashMap;

use lovelycarve_ios::{image_type, joined, present, Database, HOME};
use lovelycarve_plugin::{Blob, Record, Result, Run, TimeConversion, Timestamp};

use crate::people::{address_book, name};

#[derive(Default, Record)]
#[record(
    id = "ios.contact",
    label = "联系人",
    title = "{name}",
    icon = "icons/contact.svg",
    group = "store",
    media(field = "photo", caption = "name"),
    contact(id = "handle", name = "name")
)]
pub struct Contact {
    #[field(label = "头像")]
    photo: Option<Blob>,
    #[field(label = "姓名", key)]
    name: Option<String>,
    #[field(label = "昵称", hidden)]
    nickname: Option<String>,
    #[field(label = "电话")]
    phones: Vec<String>,
    #[field(label = "邮箱")]
    emails: Vec<String>,
    #[field(label = "单位")]
    organization: Option<String>,
    #[field(label = "职务", hidden)]
    position: Option<String>,
    #[field(label = "地址")]
    addresses: Vec<String>,
    #[field(label = "网络账号")]
    profiles: Vec<String>,
    #[field(label = "网址", hidden)]
    links: Vec<String>,
    #[field(label = "关系人", hidden)]
    relatives: Vec<String>,
    #[field(label = "生日", hidden)]
    birthday: Option<String>,
    #[field(label = "备注")]
    note: Option<String>,
    #[field(label = "分组", hidden)]
    groups: Vec<String>,
    #[field(label = "存储位置")]
    store: Option<String>,
    #[field(label = "机主名片", hidden)]
    me: bool,
    #[field(label = "创建时间", timeline = "created")]
    created: Option<Timestamp>,
    #[field(label = "修改时间", timeline = "modified")]
    modified: Option<Timestamp>,
    #[field(label = "首个联系方式", key, hidden)]
    handle: Option<String>,
}

const PHONE: i64 = 3;
const EMAIL: i64 = 4;
const ADDRESS: i64 = 5;
const MESSENGER: i64 = 13;
const URL: i64 = 22;
const RELATIVE: i64 = 23;
const PROFILE: i64 = 46;

/// One value of a person: a number, an address, an account.
struct Detail {
    property: i64,
    label: Option<String>,
    value: String,
}

pub fn run(run: &Run) -> Result<()> {
    let Some(database) = address_book(run)? else {
        return Ok(());
    };
    let mut details = details(run, &database)?;
    let mut groups = groups(run, &database)?;
    let photos = Photos::open(run)?;
    let sql = "SELECT p.ROWID AS id, p.First, p.Middle, p.Last, p.Nickname, p.Organization,
                      p.Department, p.JobTitle, p.Note, p.Birthday, p.CreationDate,
                      p.ModificationDate, s.Name AS store, s.MeIdentifier
               FROM ABPerson p LEFT JOIN ABStore s ON s.ROWID = p.StoreID ORDER BY p.ROWID";
    database.rows(run, sql, |row| {
        let Some(id) = row.read::<i64>("id") else {
            return Ok(());
        };
        let details = details.remove(&id).unwrap_or_default();
        let of = |properties: &[i64]| -> Vec<String> {
            details
                .iter()
                .filter(|detail| properties.contains(&detail.property))
                .map(|detail| match &detail.label {
                    Some(label) => format!("{} ({label})", detail.value),
                    None => detail.value.clone(),
                })
                .collect()
        };
        run.record(&Contact {
            photo: photos.of(run, id)?,
            name: name(row),
            nickname: present(row.read("Nickname")),
            phones: of(&[PHONE]),
            emails: of(&[EMAIL]),
            organization: present(row.read("Organization")),
            position: joined([row.read("Department"), row.read("JobTitle")], " "),
            addresses: of(&[ADDRESS]),
            profiles: of(&[MESSENGER, PROFILE]),
            links: of(&[URL]),
            relatives: of(&[RELATIVE]),
            birthday: row
                .time("Birthday", TimeConversion::MacAbsolute)
                .and_then(|time| birthday(&time)),
            note: present(row.read("Note")),
            groups: groups.remove(&id).unwrap_or_default(),
            store: present(row.read("store")),
            me: row.read::<i64>("MeIdentifier") == Some(id),
            created: row.time("CreationDate", TimeConversion::MacAbsolute),
            modified: row.time("ModificationDate", TimeConversion::MacAbsolute),
            handle: details
                .iter()
                .filter(|detail| [PHONE, EMAIL].contains(&detail.property))
                .min_by_key(|detail| detail.property)
                .map(|detail| detail.value.clone()),
        })
        .source(database.row("ABPerson", Some(id)))
        .emit()
    })
}

/// The date of a birthday, which is kept as noon of the day. Apple stores the
/// year 1604 for people who gave none.
fn birthday(time: &Timestamp) -> Option<String> {
    let date = time.as_str().get(..10)?;
    Some(date.strip_prefix("1604-").unwrap_or(date).to_owned())
}

fn details(run: &Run, database: &Database) -> Result<HashMap<i64, Vec<Detail>>> {
    // Addresses and accounts are made of several entries.
    let mut entries: HashMap<i64, Vec<String>> = HashMap::new();
    let sql = "SELECT parent_id, value FROM ABMultiValueEntry ORDER BY parent_id, key";
    database.rows(run, sql, |row| {
        if let (Some(parent), Some(value)) = (row.read("parent_id"), present(row.read("value"))) {
            entries.entry(parent).or_default().push(value);
        }
        Ok(())
    })?;
    let mut details: HashMap<i64, Vec<Detail>> = HashMap::new();
    let sql = "SELECT v.UID, v.record_id, v.property, v.value, l.value AS label
               FROM ABMultiValue v LEFT JOIN ABMultiValueLabel l ON l.ROWID = v.label
               ORDER BY v.UID";
    database.rows(run, sql, |row| {
        let (Some(person), Some(property)) = (row.read("record_id"), row.read("property")) else {
            return Ok(());
        };
        let value = present(row.read("value")).or_else(|| {
            let parts = entries.remove(&row.read("UID")?)?;
            Some(parts.join(" "))
        });
        if let Some(value) = value {
            details.entry(person).or_default().push(Detail {
                property,
                label: present(row.read("label")).map(plain_label),
                value,
            });
        }
        Ok(())
    })?;
    Ok(details)
}

/// A label without the marks of the predefined ones (`_$!<Mobile>!$_`).
fn plain_label(label: String) -> String {
    label
        .strip_prefix("_$!<")
        .and_then(|label| label.strip_suffix(">!$_"))
        .map(str::to_owned)
        .unwrap_or(label)
}

fn groups(run: &Run, database: &Database) -> Result<HashMap<i64, Vec<String>>> {
    let mut groups: HashMap<i64, Vec<String>> = HashMap::new();
    let sql = "SELECT m.member_id, g.Name AS name FROM ABGroupMembers m
               JOIN ABGroup g ON g.ROWID = m.group_id ORDER BY g.ROWID";
    database.rows(run, sql, |row| {
        if let (Some(person), Some(name)) = (row.read("member_id"), present(row.read("name"))) {
            groups.entry(person).or_default().push(name);
        }
        Ok(())
    })?;
    Ok(groups)
}

/// The pictures of the address book, in a database of their own.
struct Photos(Option<Database>);

impl Photos {
    fn open(run: &Run) -> Result<Self> {
        let path = format!("{HOME}/Library/AddressBook/AddressBookImages.sqlitedb");
        Database::open(run, &path).map(Self)
    }

    /// The largest picture of a person.
    fn of(&self, run: &Run, person: i64) -> Result<Option<Blob>> {
        let Some(database) = &self.0 else {
            return Ok(None);
        };
        let sql = "SELECT data FROM (
                       SELECT data FROM ABFullSizeImage WHERE record_id = ?1
                       UNION ALL
                       SELECT data FROM ABThumbnailImage WHERE record_id = ?1)
                   ORDER BY length(data) DESC LIMIT 1";
        let Some(Ok(row)) = database.sqlite().query(sql, (person,))?.next() else {
            return Ok(None);
        };
        match row.read::<Vec<u8>>("data") {
            Some(picture) => run.blob(image_type(&picture), &picture),
            None => Ok(None),
        }
    }
}
