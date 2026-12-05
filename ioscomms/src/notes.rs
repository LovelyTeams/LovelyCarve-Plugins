//! Notes and their attachments.

use std::io::Read;

use flate2::read::GzDecoder;
use lovelycarve_ios::{
    database::is_entity, decoded, present, protobuf::Message, Database, Dictionary, GROUPS,
};
use lovelycarve_plugin::{FileLocation, Record, Result, Run, TimeConversion, Timestamp};

#[derive(Record)]
#[record(
    id = "ios.note",
    label = "备忘录",
    title = "{title}",
    icon = "icons/note.svg",
    group = "folder",
    deleted = "deleted"
)]
pub struct Note {
    #[field(label = "标题", key)]
    title: Option<String>,
    #[field(label = "内容")]
    text: Option<String>,
    #[field(label = "文件夹")]
    folder: Option<String>,
    #[field(label = "账号")]
    account: Option<String>,
    #[field(label = "创建时间", timeline = "created", key)]
    created: Option<Timestamp>,
    #[field(label = "修改时间", timeline = "modified")]
    modified: Option<Timestamp>,
    #[field(label = "已加密")]
    locked: Option<bool>,
    #[field(label = "密码提示", hidden)]
    hint: Option<String>,
    #[field(label = "置顶", hidden)]
    pinned: Option<bool>,
    #[field(label = "共享参与者", hidden)]
    participants: Vec<String>,
    #[field(label = "已删除", hidden)]
    deleted: bool,
}

#[derive(Record)]
#[record(
    id = "ios.note_attachment",
    label = "备忘录附件",
    title = "{name}",
    icon = "icons/note_attachment.svg",
    media(field = "file", caption = "name")
)]
pub struct Attachment {
    #[field(label = "所在备忘录")]
    note: Option<String>,
    #[field(label = "名称", key)]
    name: Option<String>,
    #[field(label = "文件")]
    file: Option<FileLocation>,
    #[field(label = "类型")]
    kind: Option<String>,
    #[field(label = "大小", kind = "size")]
    size: Option<u64>,
    #[field(label = "网址")]
    link: Option<String>,
    #[field(label = "创建时间", timeline = "created", key)]
    created: Option<Timestamp>,
    #[field(label = "修改时间", timeline = "modified")]
    modified: Option<Timestamp>,
}

/// Notes, folders, accounts and attachments share one table.
const OBJECTS: &str = "ZICCLOUDSYNCINGOBJECT";
/// Most bytes of text one note can have; a note is compressed.
const MAX_NOTE: u64 = 64 * 1024 * 1024;

pub fn run(run: &Run) -> Result<()> {
    let pattern = format!("{GROUPS}/*/NoteStore.sqlite");
    for database in Database::open_all(run, &[&pattern])? {
        notes(run, &database)?;
        attachments(run, &database)?;
    }
    Ok(())
}

fn notes(run: &Run, database: &Database) -> Result<()> {
    let note = |name| property(database, "ICNote", name, "n");
    let (title, created, modified) = (
        note("ZTITLE")?,
        note("ZCREATIONDATE")?,
        note("ZMODIFICATIONDATE")?,
    );
    let (folder, account) = (note("ZFOLDER")?, note("ZACCOUNT")?);
    let folder_title = property(database, "ICFolder", "ZTITLE", "f")?;
    let account_name = property(database, "ICAccount", "ZNAME", "a")?;
    let sql = format!(
        "SELECT n.Z_PK, n.ZSNIPPET, n.ZISPASSWORDPROTECTED, n.ZPASSWORDHINT,
                n.ZMARKEDFORDELETION, n.ZISPINNED, n.ZSERVERSHAREDATA, d.ZDATA, {title} AS title,
                {created} AS created, {modified} AS modified, {folder_title} AS folder,
                {account_name} AS account
         FROM ZICNOTEDATA d JOIN {OBJECTS} n ON n.Z_PK = d.ZNOTE
         LEFT JOIN {OBJECTS} f ON f.Z_PK = {folder}
         LEFT JOIN {OBJECTS} a ON a.Z_PK = {account}
         ORDER BY n.Z_PK"
    );
    database.rows(run, &sql, |row| {
        let locked = row.read("ZISPASSWORDPROTECTED");
        // The text of a locked note is encrypted.
        let text = row
            .read::<Vec<u8>>("ZDATA")
            .filter(|_| locked != Some(true))
            .and_then(|data| text(&data));
        run.record(&Note {
            title: row.read("title"),
            text: text.or_else(|| present(row.read("ZSNIPPET"))),
            folder: row.read("folder"),
            account: row.read("account"),
            created: row.time("created", TimeConversion::MacAbsolute),
            modified: row.time("modified", TimeConversion::MacAbsolute),
            locked,
            hint: present(row.read("ZPASSWORDHINT")),
            pinned: row.read("ZISPINNED"),
            participants: row
                .read::<Vec<u8>>("ZSERVERSHAREDATA")
                .and_then(|share| participants(&share))
                .unwrap_or_default(),
            deleted: row.read("ZMARKEDFORDELETION").unwrap_or_default(),
        })
        .source(database.row(OBJECTS, row.read("Z_PK")))
        .emit()
    })
}

fn property(database: &Database, entity: &str, name: &str, place: &str) -> Result<String> {
    database.property(OBJECTS, &is_entity(entity), name, place)
}

/// The text of a note: a compressed message holds the document, which holds the
/// note with its text and formatting. Placeholders stand for attachments.
fn text(data: &[u8]) -> Option<String> {
    let mut document = Vec::new();
    GzDecoder::new(data)
        .take(MAX_NOTE)
        .read_to_end(&mut document)
        .ok()?;
    let text = Message(&document).message(2)?.message(3)?.text(2)?;
    present(Some(text.replace('\u{fffc}', "")))
}

/// The people of a shared note's CloudKit record.
fn participants(share: &[u8]) -> Option<Vec<String>> {
    let share = decoded(share)?;
    let participants = Dictionary::of(&share)?
        .dictionaries("LastFetchedParticipants")
        .filter_map(|participant| {
            let identity = participant.dictionary("UserIdentity")?;
            let lookup = identity.dictionary("LookupInfo");
            let handle = lookup.and_then(|lookup| {
                lookup
                    .text("EmailAddress")
                    .or_else(|| lookup.text("PhoneNumber"))
            });
            let name = identity
                .dictionary("NameComponents")
                .and_then(|name| name.dictionary("NS.nameComponentsPrivate"))
                .map(|name| [name.text("NS.givenName"), name.text("NS.familyName")])
                .map(|parts| parts.into_iter().flatten().collect::<Vec<_>>().join(" "));
            match (present(name), handle) {
                (Some(name), Some(handle)) => Some(format!("{name} ({handle})")),
                (name, handle) => name.or(handle),
            }
        })
        .collect();
    Some(participants)
}

fn attachments(run: &Run, database: &Database) -> Result<()> {
    let attachment = |name| property(database, "ICAttachment", name, "t");
    let columns = [
        ("type", attachment("ZTYPEUTI")?),
        ("title", attachment("ZTITLE")?),
        ("link", attachment("ZURLSTRING")?),
        ("size", attachment("ZFILESIZE")?),
        ("created", attachment("ZCREATIONDATE")?),
        ("modified", attachment("ZMODIFICATIONDATE")?),
        ("note", property(database, "ICNote", "ZTITLE", "n")?),
        ("name", property(database, "ICMedia", "ZFILENAME", "m")?),
        ("media", property(database, "ICMedia", "ZIDENTIFIER", "m")?),
    ]
    .map(|(name, column)| format!("{column} AS {name}"))
    .join(", ");
    let (note, media) = (attachment("ZNOTE")?, attachment("ZMEDIA")?);
    let sql = format!(
        "SELECT t.Z_PK AS id, {columns} FROM (SELECT * FROM {OBJECTS} WHERE {}) t
         LEFT JOIN {OBJECTS} n ON n.Z_PK = {note}
         LEFT JOIN {OBJECTS} m ON m.Z_PK = {media}
         ORDER BY t.Z_PK",
        is_entity("ICAttachment")
    );
    let directory = database.path().trim_end_matches("/NoteStore.sqlite");
    database.rows(run, &sql, |row| {
        let name = present(row.read("name"));
        let file = match (row.read::<String>("media"), &name) {
            (Some(media), Some(name)) => file(run, directory, &media, name)?,
            _ => None,
        };
        run.record(&Attachment {
            note: row.read("note"),
            name: name.or_else(|| present(row.read("title"))),
            file,
            kind: row.read("type"),
            size: row.read("size"),
            link: row.read("link"),
            created: row.time("created", TimeConversion::MacAbsolute),
            modified: row.time("modified", TimeConversion::MacAbsolute),
        })
        .source(database.row(OBJECTS, row.read("id")))
        .emit()
    })
}

/// The file of an attachment, in a directory named after its media below the
/// account's; newer versions add a directory for each generation of it.
fn file(run: &Run, directory: &str, media: &str, name: &str) -> Result<Option<FileLocation>> {
    let view = run.require_view()?;
    for account in view.list_or_empty(&format!("{directory}/Accounts"))? {
        let media = format!("{directory}/Accounts/{}/Media/{media}", account.name);
        if let Some(file) = view.file(&format!("{media}/{name}"))? {
            return Ok(Some(file));
        }
        for generation in view.list_or_empty(&media)? {
            if let Some(file) = view.file(&format!("{media}/{}/{name}", generation.name))? {
                return Ok(Some(file));
            }
        }
    }
    Ok(None)
}
