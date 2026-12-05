//! Messages: SMS, MMS, RCS and iMessage, with their edits, reactions and
//! deletions.

use std::collections::HashMap;

use lovelycarve_ios::{
    decoded, device_path, joined, present, typedstream::attributed_text, Database, Dictionary, HOME,
};
use lovelycarve_plugin::{FileLocation, Record, Result, Run, SqliteRow, TimeConversion, Timestamp};

use crate::people::People;

#[derive(Clone, Default, Record)]
#[record(
    id = "ios.message",
    label = "短信",
    title = "{text}",
    icon = "icons/message.svg",
    group = "chat",
    deleted = "deleted",
    messages(body = "text", time = "time", sender = "sender", outgoing = "outgoing"),
    media(field = "attachment")
)]
pub struct Message {
    #[field(label = "时间", timeline = "message")]
    time: Option<Timestamp>,
    #[field(label = "会话")]
    chat: Option<String>,
    #[field(label = "发送方")]
    sender: Option<String>,
    #[field(label = "本机发送")]
    outgoing: Option<bool>,
    #[field(label = "内容")]
    text: Option<String>,
    #[field(label = "附件")]
    attachment: Option<FileLocation>,
    #[field(label = "附件名称")]
    attachment_name: Option<String>,
    #[field(
        label = "类型",
        kind = "enum",
        choices = "reply=回复,reaction=表态,reaction_removed=取消表态,unsent=已撤回,member_added=添加成员,member_removed=移除成员,member_left=成员退出,group_renamed=修改群名称,group_photo=修改群头像,location=开始共享位置,location_stopped=停止共享位置,audio_kept=保留语音消息,shareplay=同播共享"
    )]
    kind: Option<&'static str>,
    #[field(label = "表态")]
    reaction: Option<String>,
    #[field(label = "相关内容")]
    about: Option<String>,
    #[field(label = "链接或应用内容")]
    preview: Option<String>,
    #[field(label = "服务")]
    service: Option<String>,
    #[field(label = "本机号码", hidden)]
    account: Option<String>,
    #[field(label = "参与者", hidden)]
    participants: Vec<String>,
    #[field(label = "送达时间", hidden)]
    delivered: Option<Timestamp>,
    #[field(label = "阅读时间", hidden)]
    read: Option<Timestamp>,
    #[field(label = "编辑时间", hidden)]
    edited: Option<Timestamp>,
    #[field(label = "撤回时间", hidden)]
    unsent: Option<Timestamp>,
    #[field(label = "删除时间", key, hidden, timeline = "deleted")]
    removed: Option<Timestamp>,
    #[field(label = "已删除", hidden)]
    deleted: bool,
    #[field(label = "消息标识", key, hidden)]
    guid: Option<String>,
    #[field(label = "部分", key, hidden)]
    part: Option<i64>,
}

#[derive(Record)]
#[record(
    id = "ios.message_version",
    label = "短信编辑记录",
    title = "{text}",
    icon = "icons/message_version.svg",
    group = "chat"
)]
pub struct Version {
    #[field(label = "写入时间", timeline = "modified")]
    written: Option<Timestamp>,
    #[field(label = "会话")]
    chat: Option<String>,
    #[field(label = "发送方")]
    sender: Option<String>,
    #[field(label = "内容")]
    text: Option<String>,
    #[field(label = "版本", key)]
    number: i64,
    #[field(label = "当前内容")]
    current: bool,
    #[field(label = "消息标识", key, hidden)]
    guid: Option<String>,
    #[field(label = "部分", key, hidden)]
    part: String,
}

struct Chat {
    title: String,
    participants: Vec<String>,
}

struct Attachment {
    path: Option<String>,
    name: Option<String>,
}

pub fn run(run: &Run) -> Result<()> {
    let Some(database) = Database::open(run, &format!("{HOME}/Library/SMS/sms.db"))? else {
        return Ok(());
    };
    let reader = Reader {
        run,
        people: People::load(run)?,
        database,
    };
    let chats = reader.chats()?;
    let mut attachments = reader.attachments()?;
    let removals = reader.removals()?;
    // A reaction names its target as `p:<part>/<guid>` or `bp:<guid>`.
    let sql = "SELECT m.ROWID AS id, m.guid, m.text, m.attributedBody, m.service, m.date,
                      m.date_read, m.date_delivered, m.date_edited, m.date_retracted,
                      m.is_from_me, m.item_type, m.group_action_type, m.group_title,
                      m.share_status, m.associated_message_type, m.associated_message_emoji,
                      m.thread_originator_guid, m.payload_data, m.message_summary_info,
                      m.destination_caller_id, m.account, h.id AS handle, o.id AS other,
                      j.chat_id, t.text AS target_text, t.attributedBody AS target_body
               FROM message m
               LEFT JOIN handle h ON h.ROWID = m.handle_id
               LEFT JOIN handle o ON o.ROWID = m.other_handle
               LEFT JOIN chat_message_join j ON j.message_id = m.ROWID
               LEFT JOIN message t ON t.guid = coalesce(
                   nullif(m.thread_originator_guid, ''),
                   substr(m.associated_message_guid, 1 + max(
                       instr(m.associated_message_guid, '/'),
                       instr(m.associated_message_guid, ':'))))
               ORDER BY m.ROWID";
    let mut previous = None;
    reader.database.rows(run, sql, |row| {
        let id: Option<i64> = row.read("id");
        if id == previous {
            // The message belongs to several chats.
            return Ok(());
        }
        previous = id;
        let removal = id.and_then(|id| removals.get(&id));
        let chat = row
            .read::<i64>("chat_id")
            .or_else(|| removal.map(|removal| removal.chat))
            .and_then(|chat| chats.get(&chat));
        let mut message = reader.message(row, chat);
        message.removed = removal.and_then(|removal| removal.time.clone());
        message.deleted = removal.is_some();
        reader.versions(row, &mut message)?;
        let attachments = id
            .and_then(|id| attachments.remove(&id))
            .unwrap_or_default();
        let source = || reader.database.row("message", id);
        let mut attachments = attachments.into_iter();
        if let Some(attachment) = attachments.next() {
            reader.attach(&mut message, attachment)?;
        }
        run.record(&message).source(source()).emit()?;
        // A bubble of its own for each further attachment.
        for (index, attachment) in (1..).zip(attachments) {
            let mut further = Message {
                text: None,
                preview: None,
                part: Some(index),
                ..message.clone()
            };
            reader.attach(&mut further, attachment)?;
            run.record(&further).source(source()).emit()?;
        }
        Ok(())
    })?;
    reader.removed_parts(&chats)
}

/// When a message was deleted, and the chat it was in.
struct Removal {
    time: Option<Timestamp>,
    chat: i64,
}

struct Reader<'a> {
    run: &'a Run,
    people: People,
    database: Database,
}

impl Reader<'_> {
    fn chats(&self) -> Result<HashMap<i64, Chat>> {
        let mut participants: HashMap<i64, Vec<String>> = HashMap::new();
        let sql = "SELECT j.chat_id, h.id FROM chat_handle_join j
                   JOIN handle h ON h.ROWID = j.handle_id ORDER BY j.chat_id, j.handle_id";
        self.database.rows(self.run, sql, |row| {
            if let (Some(chat), Some(handle)) = (row.read("chat_id"), row.read("id")) {
                participants
                    .entry(chat)
                    .or_default()
                    .push(self.people.named(handle));
            }
            Ok(())
        })?;
        let mut chats = HashMap::new();
        let sql = "SELECT ROWID AS id, chat_identifier, display_name FROM chat";
        self.database.rows(self.run, sql, |row| {
            let Some(id) = row.read("id") else {
                return Ok(());
            };
            let participants = participants.remove(&id).unwrap_or_default();
            let title = present(row.read("display_name"))
                .or_else(|| (!participants.is_empty()).then(|| participants.join(", ")))
                .or_else(|| row.read("chat_identifier"))
                .unwrap_or_default();
            chats.insert(
                id,
                Chat {
                    title,
                    participants,
                },
            );
            Ok(())
        })?;
        Ok(chats)
    }

    fn attachments(&self) -> Result<HashMap<i64, Vec<Attachment>>> {
        let sql = "SELECT j.message_id, a.filename, a.transfer_name FROM message_attachment_join j
                   JOIN attachment a ON a.ROWID = j.attachment_id ORDER BY a.ROWID";
        let mut attachments: HashMap<i64, Vec<Attachment>> = HashMap::new();
        self.database.rows(self.run, sql, |row| {
            if let Some(message) = row.read("message_id") {
                attachments.entry(message).or_default().push(Attachment {
                    path: row.read("filename"),
                    name: row.read("transfer_name"),
                });
            }
            Ok(())
        })?;
        Ok(attachments)
    }

    /// Messages in Recently Deleted, which iOS 16 and later keep for 30 days.
    fn removals(&self) -> Result<HashMap<i64, Removal>> {
        let mut removals = HashMap::new();
        if self.database.has_table("chat_recoverable_message_join")? {
            let sql = "SELECT message_id, chat_id, delete_date FROM chat_recoverable_message_join";
            self.database.rows(self.run, sql, |row| {
                if let (Some(message), Some(chat)) = (row.read("message_id"), row.read("chat_id")) {
                    let time = time(row, "delete_date");
                    removals.insert(message, Removal { time, chat });
                }
                Ok(())
            })?;
        }
        Ok(removals)
    }

    fn message(&self, row: &SqliteRow, chat: Option<&Chat>) -> Message {
        let outgoing = row.read::<bool>("is_from_me");
        let target = body(row, "target_text", "target_body");
        let (kind, reaction) = kind(row);
        let about = match kind {
            Some("member_added" | "member_removed") => row
                .read::<String>("other")
                .map(|handle| self.people.named(handle)),
            Some("group_renamed") => row.read("group_title"),
            _ => target,
        };
        Message {
            time: time(row, "date"),
            chat: chat.map(|chat| chat.title.clone()),
            sender: self.sender(row),
            outgoing,
            text: body(row, "text", "attributedBody"),
            kind,
            reaction,
            about,
            preview: row
                .read::<Vec<u8>>("payload_data")
                .and_then(|payload| preview(&payload)),
            service: row.read("service"),
            account: present(row.read("destination_caller_id")).or_else(|| {
                let account = row.read::<String>("account")?;
                let (_, address) = account.split_once(':')?;
                present(Some(address.to_owned()))
            }),
            participants: chat
                .map(|chat| chat.participants.clone())
                .unwrap_or_default(),
            delivered: time(row, "date_delivered"),
            read: time(row, "date_read"),
            edited: time(row, "date_edited"),
            unsent: time(row, "date_retracted"),
            guid: row.read("guid"),
            ..Message::default()
        }
    }

    fn sender(&self, row: &SqliteRow) -> Option<String> {
        if row.read::<bool>("is_from_me") == Some(true) {
            return None;
        }
        Some(self.people.named(row.read("handle")?))
    }

    /// Emits what an edited message said before, and notes what it took back.
    fn versions(&self, row: &SqliteRow, message: &mut Message) -> Result<()> {
        let summary = row
            .read::<Vec<u8>>("message_summary_info")
            .and_then(|summary| decoded(&summary));
        let Some(summary) = summary.as_ref().and_then(Dictionary::of) else {
            return Ok(());
        };
        let taken_back = summary
            .get("rp")
            .and_then(|parts| parts.as_array())
            .is_some_and(|parts| !parts.is_empty());
        if taken_back {
            message.unsent = message.unsent.take().or_else(|| message.edited.clone());
            if message.text.is_none() {
                message.kind = Some("unsent");
            }
        }
        let Some(parts) = summary.dictionary("ec") else {
            return Ok(());
        };
        for (part, _) in parts.entries() {
            let count = parts.dictionaries(part).count();
            for (index, version) in parts.dictionaries(part).enumerate() {
                let text = version
                    .get("t")
                    .and_then(|text| text.as_slice())
                    .and_then(attributed_text);
                self.run
                    .record(&Version {
                        written: version
                            .float("d")
                            .and_then(|seconds| TimeConversion::MacAbsolute.read(seconds)),
                        chat: message.chat.clone(),
                        sender: message.sender.clone(),
                        text,
                        number: index as i64 + 1,
                        current: index + 1 == count,
                        guid: message.guid.clone(),
                        part: part.to_owned(),
                    })
                    .source(self.database.row("message", row.read("id")))
                    .emit()?;
            }
        }
        Ok(())
    }

    fn attach(&self, message: &mut Message, attachment: Attachment) -> Result<()> {
        message.attachment = match &attachment.path {
            Some(path) => self.run.require_view()?.file(&device_path(path))?,
            None => None,
        };
        message.attachment_name = attachment.name.or(attachment.path);
        Ok(())
    }

    /// Parts deleted from messages that remain.
    fn removed_parts(&self, chats: &HashMap<i64, Chat>) -> Result<()> {
        if !self.database.has_table("recoverable_message_part")? {
            return Ok(());
        }
        let sql = "SELECT r.chat_id, r.part_index, r.part_text, r.delete_date,
                          m.ROWID AS id, m.guid, m.date, m.service, m.is_from_me, h.id AS handle
                   FROM recoverable_message_part r
                   JOIN message m ON m.ROWID = r.message_id
                   LEFT JOIN handle h ON h.ROWID = m.handle_id
                   ORDER BY m.ROWID, r.part_index";
        self.database.rows(self.run, sql, |row| {
            let chat = row.read("chat_id").and_then(|chat: i64| chats.get(&chat));
            let message = Message {
                text: archived(row, "part_text"),
                removed: time(row, "delete_date"),
                deleted: true,
                part: row.read("part_index"),
                ..self.message(row, chat)
            };
            let source = self.database.row("message", row.read("id"));
            self.run.record(&message).source(source).emit()
        })
    }
}

/// A time of the database: nanoseconds since 2001, or seconds before iOS 11.
pub fn time(row: &SqliteRow, column: &str) -> Option<Timestamp> {
    let number: i64 = row.read(column)?;
    if number.unsigned_abs() > 1_000_000_000_000 {
        TimeConversion::MacAbsoluteNs.read(number)
    } else {
        TimeConversion::MacAbsolute.read(number)
    }
}

/// The text of a message: newer versions keep it in the attributed body only.
fn body(row: &SqliteRow, text: &str, attributed: &str) -> Option<String> {
    match present(row.read(text)) {
        Some(text) => written(text),
        None => archived(row, attributed),
    }
}

/// The text of the attributed string in `column`.
fn archived(row: &SqliteRow, column: &str) -> Option<String> {
    written(attributed_text(&row.read::<Vec<u8>>(column)?)?)
}

/// `text` without the placeholders of its attachments.
fn written(text: String) -> Option<String> {
    present(Some(text.replace('\u{fffc}', "")))
}

/// What a message that is more than text does, and the reaction it adds.
fn kind(row: &SqliteRow) -> (Option<&'static str>, Option<String>) {
    let number = |column| row.read::<i64>(column).unwrap_or_default();
    let associated = number("associated_message_type");
    if associated == 1000 || (2000..4000).contains(&associated) {
        let reaction = match associated % 1000 {
            0 if associated == 1000 => None,
            0 => Some("❤️".to_owned()),
            1 => Some("👍".to_owned()),
            2 => Some("👎".to_owned()),
            3 => Some("😂".to_owned()),
            4 => Some("‼️".to_owned()),
            5 => Some("❓".to_owned()),
            6 => row.read("associated_message_emoji"),
            _ => None,
        };
        let kind = if associated < 3000 {
            "reaction"
        } else {
            "reaction_removed"
        };
        return (Some(kind), reaction);
    }
    let kind = match (number("item_type"), number("group_action_type")) {
        (1, 0) => "member_added",
        (1, _) => "member_removed",
        (2, _) => "group_renamed",
        (3, 0) => "member_left",
        (3, _) => "group_photo",
        (4, _) if number("share_status") == 0 => "location",
        (4, _) => "location_stopped",
        (5, _) => "audio_kept",
        (6, _) => "shareplay",
        _ => {
            let reply = present(row.read("thread_originator_guid")).is_some();
            return (reply.then_some("reply"), None);
        }
    };
    (Some(kind), None)
}

/// What a link or an app shows in a message.
fn preview(payload: &[u8]) -> Option<String> {
    let archive = decoded(payload)?;
    let root = Dictionary::of(&archive)?;
    let link = root
        .dictionary("richLinkMetadata")
        .or_else(|| root.dictionary("metadata"));
    let shown = match link {
        Some(link) => vec![link.text("title"), link.text("summary")],
        None => {
            let info = root.dictionary("userInfo");
            let caption = |key| info.and_then(|info| info.text(key));
            vec![
                root.text("an"),
                root.text("ldtext"),
                caption("caption"),
                caption("subcaption"),
                caption("image-title"),
                caption("image-subtitle"),
            ]
        }
    };
    joined(shown, "\n")
}
