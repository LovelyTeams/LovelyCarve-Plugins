//! Mail: the index of the mailboxes, and messages it does not list.

use std::collections::{HashMap, HashSet};

use lovelycarve_ios::{percent_decoded, present, unreadable, Database, HOME};
use lovelycarve_plugin::{
    FileLocation, Record, Result, Run, SqliteRow, TimeConversion, Timestamp, View,
};
use mailparse::{addrparse_header, MailAddr, MailHeaderMap, ParsedMail};

#[derive(Default, Record)]
#[record(
    id = "ios.mail",
    label = "邮件",
    title = "{subject}",
    icon = "icons/mail.svg",
    group = "mailbox",
    deleted = "deleted"
)]
pub struct Mail {
    #[field(label = "收到时间", timeline = "received")]
    received: Option<Timestamp>,
    #[field(label = "发送时间")]
    sent: Option<Timestamp>,
    #[field(label = "发件人")]
    sender: Option<String>,
    #[field(label = "收件人")]
    recipients: Vec<String>,
    #[field(label = "抄送", hidden)]
    copies: Vec<String>,
    #[field(label = "主题")]
    subject: Option<String>,
    #[field(label = "正文摘要")]
    summary: Option<String>,
    #[field(label = "附件")]
    attachments: Vec<String>,
    #[field(label = "邮箱")]
    mailbox: Option<String>,
    #[field(label = "已读")]
    read: Option<bool>,
    #[field(label = "旗标", hidden)]
    flagged: Option<bool>,
    #[field(label = "已删除", hidden)]
    deleted: bool,
    #[field(label = "邮件文件")]
    file: Option<FileLocation>,
    #[field(label = "邮件标识", hidden)]
    message_id: Option<String>,
    #[field(label = "编号", key, hidden)]
    number: Option<i64>,
    #[field(label = "邮箱地址", key, hidden)]
    place: Option<String>,
}

/// Largest message file read for its headers.
const MAX_MESSAGE: u64 = 32 * 1024 * 1024;

pub fn run(run: &Run) -> Result<()> {
    let directory = format!("{HOME}/Library/Mail");
    let mut listed = HashSet::new();
    if let Some(index) = Database::open(run, &format!("{directory}/Envelope Index"))? {
        let texts = Texts::load(run, &format!("{directory}/Protected Index"))?;
        listed = envelopes(run, &index, &texts, &directory)?;
    }
    let messages = format!("{directory}/MessageData");
    for message in run.require_view()?.list_or_empty(&messages)? {
        let number = message.name.parse().ok();
        if message.is_dir() && number.is_none_or(|number| !listed.contains(&number)) {
            unlisted(run, &format!("{messages}/{}", message.name), number)?;
        }
    }
    Ok(())
}

/// Addresses, subjects and summaries, which a database of their own keeps under
/// a stricter protection class than the index.
#[derive(Default)]
struct Texts {
    addresses: HashMap<i64, String>,
    subjects: HashMap<i64, String>,
    summaries: HashMap<i64, String>,
}

impl Texts {
    fn load(run: &Run, path: &str) -> Result<Self> {
        let Some(database) = Database::open(run, path)? else {
            return Ok(Self::default());
        };
        let texts = |sql: &str| -> Result<HashMap<i64, String>> {
            let mut texts = HashMap::new();
            database.rows(run, sql, |row| {
                let text = row.read("text").map(|text| address(row.read("name"), text));
                texts.extend(row.read::<i64>("id").zip(text));
                Ok(())
            })?;
            Ok(texts)
        };
        Ok(Self {
            addresses: texts(
                "SELECT ROWID AS id, address AS text, comment AS name FROM addresses",
            )?,
            subjects: texts("SELECT ROWID AS id, subject AS text FROM subjects")?,
            summaries: texts("SELECT ROWID AS id, summary AS text FROM summaries")?,
        })
    }
}

/// An address the way mail programs write it.
fn address(name: Option<String>, address: String) -> String {
    match present(name) {
        Some(name) => format!("{name} <{address}>"),
        None => address,
    }
}

/// Emits the messages of the index and returns their numbers.
fn envelopes(run: &Run, index: &Database, texts: &Texts, directory: &str) -> Result<HashSet<i64>> {
    let mut recipients = lists(
        run,
        index,
        "SELECT message AS id, address AS value FROM recipients WHERE type = 1 ORDER BY ROWID",
        |row| texts.addresses.get(&row.read("value")?).cloned(),
    )?;
    let attachments = if index.has_table("message_attachments")? {
        "SELECT global_message_id AS id, name AS value FROM message_attachments ORDER BY ROWID"
    } else {
        "SELECT message AS id, name AS value FROM attachments ORDER BY ROWID"
    };
    let attachments = lists(run, index, attachments, |row| row.read("value"))?;
    let sql = "SELECT m.ROWID AS id, m.global_message_id AS number, m.date_sent, m.date_received,
                      m.subject, m.sender, m.summary, m.read, m.flagged, m.deleted, b.url
               FROM messages m LEFT JOIN mailboxes b ON b.ROWID = m.mailbox ORDER BY m.ROWID";
    let view = run.require_view()?;
    let mut listed = HashSet::new();
    index.rows(run, sql, |row| {
        let id = row.read::<i64>("id");
        let number = row.read::<i64>("number").or(id);
        listed.extend(number);
        let text = |texts: &HashMap<i64, String>, column| texts.get(&row.read(column)?).cloned();
        let place = row.read::<String>("url");
        let file = match number {
            Some(number) => file(view, &format!("{directory}/MessageData/{number}"))?,
            None => None,
        };
        run.record(&Mail {
            received: row.time("date_received", TimeConversion::Unix),
            sent: row.time("date_sent", TimeConversion::Unix),
            sender: text(&texts.addresses, "sender"),
            recipients: id.and_then(|id| recipients.remove(&id)).unwrap_or_default(),
            subject: text(&texts.subjects, "subject"),
            summary: text(&texts.summaries, "summary"),
            attachments: number
                .and_then(|number| attachments.get(&number).cloned())
                .unwrap_or_default(),
            mailbox: place.as_deref().map(mailbox),
            read: row.read("read"),
            flagged: row.read("flagged"),
            deleted: row.read("deleted").unwrap_or_default(),
            file,
            number,
            place,
            ..Mail::default()
        })
        .source(index.row("messages", id))
        .emit()
    })?;
    Ok(listed)
}

/// The values `value` finds in the rows of `sql`, by their `id`.
fn lists(
    run: &Run,
    database: &Database,
    sql: &str,
    value: impl Fn(&SqliteRow) -> Option<String>,
) -> Result<HashMap<i64, Vec<String>>> {
    let mut lists: HashMap<i64, Vec<String>> = HashMap::new();
    database.rows(run, sql, |row| {
        if let (Some(id), Some(value)) = (row.read("id"), value(row)) {
            lists.entry(id).or_default().push(value);
        }
        Ok(())
    })?;
    Ok(lists)
}

/// The name of the mailbox at `url` (`imap://<account>/%5BGmail%5D/Trash`).
fn mailbox(url: &str) -> String {
    let path = url.split_once("://").map_or(url, |(_, rest)| rest);
    let name = path.split_once('/').map_or(path, |(_, name)| name);
    percent_decoded(name)
}

/// The file of the message in `directory`: whole, or without the parts that were
/// not downloaded or are files of their own.
fn file(view: &View, directory: &str) -> Result<Option<FileLocation>> {
    for name in ["full.emlx", "partial.emlx"] {
        if let Some(file) = view.file(&format!("{directory}/{name}"))? {
            return Ok(Some(file));
        }
    }
    Ok(None)
}

/// Emits a message the index lacks from its own headers.
fn unlisted(run: &Run, directory: &str, number: Option<i64>) -> Result<()> {
    let view = run.require_view()?;
    for name in ["full.emlx", "partial.emlx"] {
        let path = format!("{directory}/{name}");
        let Some(file) = view.open(&path)? else {
            continue;
        };
        let bytes = match file.read_all(MAX_MESSAGE) {
            Ok(bytes) => bytes,
            Err(error) => return unreadable(run, &path, error),
        };
        let Ok(message) = mailparse::parse_mail(content(&bytes)) else {
            return run.warn_file(&file, "INPUT_UNREADABLE", format!("{path}：不是邮件"));
        };
        let mut parts = Parts::default();
        parts.add(&message);
        let headers = &message.headers;
        let value = |name| present(headers.get_first_value(name));
        return run
            .record(&Mail {
                // The last server to pass the message on noted when.
                received: value("Received").and_then(|hop| time(hop.rsplit_once(';')?.1)),
                sent: value("Date").and_then(|date| time(&date)),
                sender: addresses(&message, "From").into_iter().next(),
                recipients: addresses(&message, "To"),
                copies: addresses(&message, "Cc"),
                subject: value("Subject"),
                summary: parts.text,
                attachments: parts.names,
                file: FileLocation::of(&file),
                message_id: value("Message-ID"),
                number,
                ..Mail::default()
            })
            .from(&file)
            .emit();
    }
    Ok(())
}

/// A time as mail headers write it.
fn time(text: &str) -> Option<Timestamp> {
    TimeConversion::Unix.read(mailparse::dateparse(text.trim()).ok()?)
}

/// The message in a file, which may start with a line that counts its bytes.
fn content(bytes: &[u8]) -> &[u8] {
    match bytes.iter().position(|byte| *byte == b'\n') {
        Some(end)
            if bytes[..end]
                .iter()
                .all(|byte| b" \r0123456789".contains(byte)) =>
        {
            &bytes[end + 1..]
        }
        _ => bytes,
    }
}

fn addresses(message: &ParsedMail<'_>, header: &str) -> Vec<String> {
    let mut addresses = Vec::new();
    for header in message.headers.get_all_headers(header) {
        let Ok(list) = addrparse_header(header) else {
            addresses.extend(present(Some(header.get_value())));
            continue;
        };
        for entry in list.iter() {
            let members = match entry {
                MailAddr::Single(single) => std::slice::from_ref(single),
                MailAddr::Group(group) => group.addrs.as_slice(),
            };
            addresses.extend(
                members
                    .iter()
                    .map(|member| address(member.display_name.clone(), member.addr.clone())),
            );
        }
    }
    addresses
}

/// The plain text of a message and the names of its attachments.
#[derive(Default)]
struct Parts {
    text: Option<String>,
    names: Vec<String>,
}

impl Parts {
    fn add(&mut self, part: &ParsedMail<'_>) {
        let disposition = part.get_content_disposition();
        let name = disposition
            .params
            .get("filename")
            .or_else(|| part.ctype.params.get("name"));
        if let Some(name) = name {
            self.names.push(name.clone());
        } else if self.text.is_none() && part.ctype.mimetype == "text/plain" {
            self.text = present(part.get_body().ok());
        }
        for part in &part.subparts {
            self.add(part);
        }
    }
}
