//! Social apps. Most keep a message whole, as JSON, an archive or a protocol buffer.

use std::collections::HashMap;

use lovelycarve_ios::{
    decoded, device_path, joined, json, places, position, present, protobuf, xml, Database,
    Dictionary, Directories, APPS, GROUPS,
};
use lovelycarve_plugin::{
    plist, Geo, Result, Run, SqliteRow,
    TimeConversion::{MacAbsolute, Unix},
    Value,
};

use crate::records::{direction, rows, Account, Call, Columns, Contact, Group, Message};

pub fn messenger(run: &Run) -> Result<()> {
    let mut patterns = places("FBMessagingMailboxCaskStore/*/fb-msys-*.db");
    patterns.extend(places("lightspeed-userDatabases/*.db"));
    for database in Database::open_all(run, &patterns)? {
        let owner = "(SELECT max(facebook_user_id) FROM _user_info)";
        if database.has_table("thread_messages")? {
            let sql = format!(
                "SELECT m.rowid AS pk, m.message_id AS id, m.timestamp_ms AS time, m.text,
                        m.sender_id = {owner} AS outgoing, m.thread_key AS chat_id,
                        CASE WHEN m.sender_id <> {owner} THEN coalesce(c.name, m.sender_id) END AS sender,
                        coalesce(t.thread_name, p.names) AS chat,
                        CASE WHEN a.title LIKE '%call%' THEN 'call' WHEN a.message_id IS NULL THEN NULL
                             WHEN a.file LIKE '%.mp4' THEN 'video' WHEN a.file LIKE 'audio%' THEN 'audio'
                             WHEN a.file LIKE 'image%' THEN 'image' ELSE 'other' END AS kind
                 FROM thread_messages m
                 LEFT JOIN contacts c ON c.id = m.sender_id
                 LEFT JOIN threads t ON t.thread_key = m.thread_key
                 LEFT JOIN (SELECT thread_key, group_concat(name, ', ') AS names
                            FROM thread_participant_detail GROUP BY thread_key) p
                     ON p.thread_key = m.thread_key
                 LEFT JOIN (SELECT message_id, max(title_text) AS title, max(filename) AS file
                            FROM attachments GROUP BY message_id) a ON a.message_id = m.message_id
                 ORDER BY m.rowid"
            );
            rows::<Message>(run, &database, "thread_messages", Unix, &sql)?;
        }
        if database.has_table("client_messages")? {
            let person = |column: &str| {
                format!(
                    "coalesce((SELECT server_contact_id FROM fb_transport_contacts
                               WHERE client_contact_pk = {column}), {column})"
                )
            };
            // Some stores number contacts themselves and map them to accounts.
            let person = if database.has_table("fb_transport_contacts")? {
                [person("m.sender_contact_pk"), person("p.contact_pk")]
            } else {
                ["m.sender_contact_pk".to_owned(), "p.contact_pk".to_owned()]
            };
            let [sender, participant] = person;
            let sql = format!(
                "SELECT m.pk, m.pk AS id, m.display_ts_ms AS time, m.text, {sender} = {owner} AS outgoing,
                        m.thread_pk AS chat_id,
                        CASE WHEN {sender} <> {owner} THEN coalesce(c.name, {sender}) END AS sender, t.chat,
                        CASE WHEN a.mime_type LIKE 'image/%' THEN 'image' WHEN a.mime_type LIKE 'video/%' THEN 'video'
                             WHEN a.mime_type LIKE 'audio/%' THEN 'audio'
                             WHEN a.mime_type IS NOT NULL THEN 'document' END AS kind
                 FROM client_messages m
                 LEFT JOIN contacts c ON c.id = {sender}
                 LEFT JOIN (SELECT p.thread_pk, group_concat(c.name, ', ') AS chat FROM client_participants p
                            LEFT JOIN contacts c ON c.id = {participant} GROUP BY p.thread_pk) t
                     ON t.thread_pk = m.thread_pk
                 LEFT JOIN (SELECT message_pk, max(mime_type) AS mime_type
                            FROM client_attachments GROUP BY message_pk) a ON a.message_pk = m.pk
                 ORDER BY m.pk"
            );
            rows::<Message>(run, &database, "client_messages", Unix, &sql)?;
        }
        let people = "SELECT rowid AS pk, name, id AS account FROM contacts";
        let sql = format!("{people} WHERE id = {owner}");
        if database.has_table("_user_info")? && database.has_table("contacts")? {
            rows::<Account>(run, &database, "contacts", Unix, &sql)?;
            rows::<Contact>(
                run,
                &database,
                "contacts",
                Unix,
                &format!("{people} ORDER BY rowid"),
            )?;
        }
    }
    Ok(())
}

pub fn instagram(run: &Run) -> Result<()> {
    let patterns = [format!(
        "{APPS}/*/Library/Application Support/DirectSQLiteDatabase/*.db"
    )];
    for database in Database::open_all(run, &patterns)? {
        let mut people: HashMap<String, String> = HashMap::new();
        database.rows(run, "SELECT metadata FROM threads", |row| {
            let metadata: Option<Vec<u8>> = row.read("metadata");
            let Some(metadata) = metadata.and_then(|metadata| decoded(&metadata)) else {
                return Ok(());
            };
            let thread = Dictionary::of(&metadata);
            let users = thread.map(|thread| thread.dictionaries("NSArray<IGUser *>*users"));
            for user in users.into_iter().flatten() {
                let details = user.dictionary("NSDictionary<NSString *, id>*userDict");
                let text = |key| details.and_then(|details| details.text(key));
                if let Some(id) = text("pk").or_else(|| user.text("pk")) {
                    let name = text("full_name").or_else(|| text("username"));
                    let name = name.or_else(|| user.text("fullName"));
                    people.extend(present(name).map(|name| (id, name)));
                }
            }
            Ok(())
        })?;
        let sql = "SELECT m.rowid AS pk, m.message_id AS id, m.thread_id AS chat_id, m.archive, t.viewer_id
                   FROM messages m LEFT JOIN threads t ON t.thread_id = m.thread_id ORDER BY m.rowid";
        database.records(run, "messages", sql, |row| {
            let archive: Option<Vec<u8>> = row.read("archive");
            let archive = archive.and_then(|archive| decoded(&archive));
            let Some(archive) = archive.as_ref().and_then(Dictionary::of) else {
                return Ok(None);
            };
            let metadata = archive.dictionary("IGDirectPublishedMessageMetadata*metadata");
            let content = archive.dictionary("IGDirectPublishedMessageContent*content");
            let sender = metadata.and_then(|metadata| metadata.text("NSString*senderPk"));
            let outgoing = sender.is_some() && sender == row.read("viewer_id");
            let activity = content.and_then(|content| {
                content.dictionary("IGDirectThreadActivityAnnouncement*threadActivity")
            });
            let media = content
                .and_then(|content| content.dictionary("IGDirectPublishedMessageMedia*media"));
            let sender = sender.map(|id| people.get(&id).cloned().unwrap_or(id));
            let chat: Option<String> = row.read("chat_id");
            Ok(Some(Message {
                time: metadata.and_then(|metadata| metadata.time("NSDate*serverTimestamp")),
                sender: sender.filter(|_| !outgoing),
                outgoing: Some(outgoing),
                text: content
                    .and_then(|content| present(content.text("NSString*string")))
                    .or_else(|| activity?.text("NSString*voipTitle")),
                kind: match (activity, media) {
                    (Some(_), _) => Some("call".to_owned()),
                    (None, Some(_)) => Some("image".to_owned()),
                    (None, None) => None,
                },
                chat: chat.clone(),
                chat_id: chat,
                id: row.read("id"),
                ..Message::default()
            }))
        })?;
    }
    Ok(())
}

pub fn discord(run: &Run) -> Result<()> {
    let patterns = [format!("{APPS}/*/Library/Caches/kv-storage/@account*/a")];
    for database in Database::open_all(run, &patterns)? {
        let owner = database.directory().rsplit("@account.").next();
        let owner = owner.unwrap_or_default().to_owned();
        // Values are JSON after a byte that tells their version.
        let value = |row: &SqliteRow| {
            let data: Vec<u8> = row.read("data")?;
            json(data.get(1..)?)
        };
        let mut names = HashMap::new();
        let mut channels = HashMap::new();
        database.rows(run, "SELECT a, data FROM kv_cache0", |row| {
            let Some(record) = value(row) else {
                return Ok(());
            };
            let Some(record) = Dictionary::of(&record) else {
                return Ok(());
            };
            let Some(id) = record.text("id") else {
                return Ok(());
            };
            let kind: String = row.read("a").unwrap_or_default();
            if kind.ends_with("guild_channels") {
                let users = record.dictionaries("rawRecipients");
                let users = users.map(|user| user.text("username"));
                let name = present(record.text("name")).or_else(|| joined(users, ", "));
                channels.insert(id, (name, record.text("guild_id")));
            } else if kind.ends_with("guilds") {
                names.extend(record.text("name").map(|name| (id, name)));
            }
            Ok(())
        })?;
        database.records(
            run,
            "messages0",
            "SELECT rowid AS pk, data FROM messages0",
            |row| {
                let record = value(row);
                let message = record.as_ref().and_then(Dictionary::of);
                let Some(message) = message.and_then(|record| record.dictionary("message")) else {
                    return Ok(None);
                };
                let author = message.dictionary("author");
                let text = |key| author.and_then(|author| present(author.text(key)));
                let outgoing = text("id").map(|id| id == owner);
                let channel = message.text("channel_id");
                let place = channel.as_ref().and_then(|channel| channels.get(channel));
                let (name, guild) = place.cloned().unwrap_or_default();
                let guild = guild.and_then(|guild| names.get(&guild).cloned());
                let file = message.dictionaries("attachments").next();
                let content = [
                    message.text("content"),
                    file.and_then(|file| file.text("filename")),
                ];
                Ok(Some(Message {
                    time: message.time("timestamp"),
                    chat: joined([guild, name], " / ").or_else(|| channel.clone()),
                    sender: text("global_name")
                        .or_else(|| text("globalName"))
                        .or_else(|| text("username"))
                        .filter(|_| outgoing != Some(true)),
                    outgoing,
                    text: joined(content, "\n"),
                    kind: match (message.int("type"), file) {
                        (Some(3), _) => Some("call".to_owned()),
                        (Some(0 | 19) | None, None) => None,
                        (Some(0 | 19) | None, Some(file)) => {
                            let mime = file.text("content_type").unwrap_or_default();
                            let kind = mime.split('/').next().unwrap_or_default();
                            let media = matches!(kind, "image" | "video" | "audio");
                            Some(if media { kind } else { "document" }.to_owned())
                        }
                        _ => Some("event".to_owned()),
                    },
                    chat_id: channel,
                    id: message.text("id"),
                    ..Message::default()
                }))
            },
        )?;
    }
    Ok(())
}

/// The string in field `slot` of a FlatBuffers table.
fn table_text(buffer: &[u8], slot: usize) -> Option<String> {
    let int = |position: usize| {
        let bytes = buffer.get(position..position.checked_add(4)?)?;
        Some(u32::from_le_bytes(bytes.try_into().ok()?) as usize)
    };
    let short = |position: usize| {
        let bytes = buffer.get(position..position.checked_add(2)?)?;
        Some(usize::from(u16::from_le_bytes(bytes.try_into().ok()?)))
    };
    let table = int(0)?;
    let fields = table.checked_sub(int(table)?)?;
    let field = 4 + slot * 2;
    let offset = (field < short(fields)?)
        .then(|| short(fields + field))
        .flatten()?;
    let text = (offset > 0).then_some(table + offset)?;
    let text = text + int(text)?;
    let content = buffer.get(text + 4..text.checked_add(4 + int(text)?)?)?;
    present(String::from_utf8(content.to_vec()).ok())
}

pub fn snapchat(run: &Run) -> Result<()> {
    let patterns = [format!("{APPS}/*/Documents/user_scoped/*/arroyo/arroyo.db")];
    for database in Database::open_all(run, &patterns)? {
        let scope = database.path().trim_end_matches("/arroyo/arroyo.db");
        let mut people: HashMap<String, String> = HashMap::new();
        let store = format!("{scope}/DocObjects/primary.docobjects");
        if let Some(store) = Database::open(run, &store)? {
            let sql = "SELECT s.rowid AS pk, s.userId AS account, s.p, u.username
                       FROM snapchatter s LEFT JOIN index_snapchatterusername u ON u.rowid = s.rowid
                       ORDER BY s.rowid";
            store.records(run, "snapchatter", sql, |row| {
                let mut contact = Contact::of(row, Unix);
                let person: Vec<u8> = row.read("p").unwrap_or_default();
                contact.name = table_text(&person, 2);
                let shown = contact.name.clone().or_else(|| contact.username.clone());
                if let (Some(account), Some(name)) = (&contact.account, shown) {
                    people.insert(account.clone(), name);
                }
                Ok(Some(contact))
            })?;
        }
        let named = |id: &str| people.get(id).cloned().unwrap_or_else(|| id.to_owned());
        let mut chats = HashMap::new();
        let sql = "SELECT client_conversation_id AS id, conversation_metadata FROM conversation";
        database.rows(run, sql, |row| {
            let metadata: Vec<u8> = row.read("conversation_metadata").unwrap_or_default();
            let members = protobuf::Message(&metadata).messages(3).map(|member| {
                let id = member.message(1)?.bytes(1)?;
                plist::uuid_text(id).map(|id| named(&id.to_ascii_lowercase()))
            });
            if let Some(id) = row.read::<String>("id") {
                chats.insert(id, joined(members, ", "));
            }
            Ok(())
        })?;
        // Only messages written on the device keep a local content; one author has them.
        let owner = "(SELECT CASE WHEN count(DISTINCT sender_id) = 1 THEN max(sender_id) END
                      FROM conversation_message WHERE local_message_content_id IS NOT NULL)";
        let sql = format!(
            "SELECT rowid AS pk, client_conversation_id AS chat_id, creation_timestamp AS time,
                    client_conversation_id || '/' || client_message_id AS id, sender_id,
                    sender_id = {owner} AS outgoing, content_type, message_content
             FROM conversation_message ORDER BY rowid"
        );
        database.records(run, "conversation_message", &sql, |row| {
            let mut message = Message::of(row, Unix);
            let chat = message.chat_id.as_ref().and_then(|chat| chats.get(chat));
            message.chat = chat.cloned().flatten().or(message.chat);
            message.sender = row
                .read::<String>("sender_id")
                .filter(|_| message.outgoing != Some(true))
                .map(|id| named(&id));
            let content: Vec<u8> = row.read("message_content").unwrap_or_default();
            // Other types are media kept on the server.
            if row.read::<i64>("content_type") == Some(1) {
                message.text = protobuf::Message(&content).text_at(&[4, 4, 2, 1]);
            } else {
                message.kind = Some("other".to_owned());
            }
            Ok(Some(message))
        })?;
    }
    Ok(())
}

/// TikTok and Douyin.
pub fn tiktok(run: &Run) -> Result<()> {
    let patterns = [format!(
        "{APPS}/*/Library/Application Support/ChatFiles/*/db.sqlite"
    )];
    for database in Database::open_all(run, &patterns)? {
        let owner = database.directory().rsplit('/').next().unwrap_or_default();
        let owner = owner.replace('\'', "''");
        let mut people: HashMap<String, String> = HashMap::new();
        let container = database
            .path()
            .split("/Library/")
            .next()
            .unwrap_or_default();
        let patterns = [
            format!("{container}/Library/Application Support/*/AwemeIM.db"),
            format!("{container}/Library/Application Support/AwemeIM.db"),
            format!("{container}/Documents/AwemeIM.db"),
        ];
        for contacts in Database::open_all(run, &patterns)? {
            let mut tables = Vec::new();
            let sql = "SELECT name FROM sqlite_master WHERE type = 'table' AND name LIKE 'AwemeContacts%'";
            contacts.rows(run, sql, |row| {
                tables.extend(row.read::<String>("name"));
                Ok(())
            })?;
            for table in tables {
                let sql = format!(
                    "SELECT rowid AS pk, uid AS account, customid AS username, nickname AS name
                     FROM \"{}\" ORDER BY rowid",
                    table.replace('"', "\"\"")
                );
                contacts.records(run, &table, &sql, |row| {
                    let contact = Contact::of(row, Unix);
                    if let (Some(account), Some(name)) = (&contact.account, &contact.name) {
                        people.insert(account.clone(), name.clone());
                    }
                    Ok(Some(contact))
                })?;
            }
        }
        let content = |path: &str| {
            format!("CASE WHEN json_valid(content) THEN json_extract(content, '{path}') END")
        };
        let sql = format!(
            "SELECT rowid AS pk, coalesce(servercreatedat, localcreatedat) AS time, sender,
                    CAST(sender AS TEXT) = '{owner}' AS outgoing, belongingConversationIdentifier AS chat_id,
                    coalesce({}, {}, {}) AS text, deleted
             FROM TIMMessageORM ORDER BY rowid",
            content("$.text"),
            content("$.tips"),
            content("$.display_name")
        );
        database.records(run, "TIMMessageORM", &sql, |row| {
            let mut message = Message::of(row, Unix);
            let named = |id: &str| people.get(id).cloned().unwrap_or_else(|| id.to_owned());
            // `0:1:<account>:<account>` for two people.
            let chat = message.chat_id.clone().unwrap_or_default();
            let others: Vec<String> = match chat.split(':').collect::<Vec<_>>()[..] {
                [_, "1", one, two] => [one, two]
                    .into_iter()
                    .filter(|id| *id != owner)
                    .map(named)
                    .collect(),
                _ => vec![chat.clone()],
            };
            message.chat = present(Some(others.join(", ")));
            message.sender = message
                .sender
                .filter(|_| message.outgoing != Some(true))
                .map(|id| named(&id));
            Ok(Some(message))
        })?;
    }
    Ok(())
}

pub fn vk(run: &Run) -> Result<()> {
    for database in Database::open_all(run, &places("VKM_*/messages-store.sqlite"))? {
        let mut people: HashMap<String, String> = HashMap::new();
        let store = format!("{}/content-store.sqlite", database.directory());
        if let Some(store) = Database::open(run, &store)? {
            let sql = "SELECT rowid AS pk, id AS account,
                              trim(coalesce(json_extract(data, '$.first_name'), '') || ' '
                                   || coalesce(json_extract(data, '$.last_name'), '')) AS name,
                              json_extract(data, '$.screen_name') AS username
                       FROM user ORDER BY rowid";
            store.records(run, "user", sql, |row| {
                let contact = Contact::of(row, Unix);
                if let (Some(account), Some(name)) = (&contact.account, &contact.name) {
                    people.insert(account.clone(), name.clone());
                }
                Ok(Some(contact))
            })?;
        }
        let sql = "SELECT m.rowid AS pk, m.cmid AS id, coalesce(json_extract(m.data, '$.date'), m.date) AS time,
                          json_extract(m.data, '$.text') AS text, json_extract(m.data, '$.out') AS outgoing,
                          json_extract(m.data, '$.from_id') AS sender, p.title AS chat, m.peer AS chat_id,
                          CASE json_extract(m.data, '$.attachments[0].type') WHEN 'photo' THEN 'image'
                              WHEN 'video' THEN 'video' WHEN 'audio_message' THEN 'audio' WHEN 'doc' THEN 'document'
                              WHEN 'sticker' THEN 'sticker' WHEN 'link' THEN 'link' END AS kind
                   FROM message m LEFT JOIN peer_title p ON p.docid = m.peer ORDER BY m.rowid";
        database.records(run, "message", sql, |row| {
            let mut message = Message::of(row, Unix);
            message.sender = message
                .sender
                .filter(|_| message.outgoing != Some(true))
                .map(|id| people.get(&id).cloned().unwrap_or(id));
            Ok(Some(message))
        })?;
    }
    Ok(())
}

pub fn zalo(run: &Run) -> Result<()> {
    let view = run.require_view()?;
    let files = Directories::new(view);
    let patterns = [format!("{APPS}/*/Documents/chat_dbs/*/*.db")];
    let mut people: HashMap<String, HashMap<String, String>> = HashMap::new();
    for database in Database::open_all(run, &patterns)? {
        let path = database.path();
        let Some((documents, inside)) = path.split_once("/chat_dbs/") else {
            continue;
        };
        let (Some((owner, name)), false) = (inside.split_once('/'), path.ends_with("_ext.db"))
        else {
            continue;
        };
        // Conversations are databases; names are in two others of the app.
        if !people.contains_key(documents) {
            let mut names = HashMap::new();
            for (file, table, sql) in [
                (
                    "profile.sqlite",
                    "ProfileEntity",
                    "SELECT rowid AS pk, userid AS account, displayname AS name FROM ProfileEntity",
                ),
                (
                    "chatgroup.sqlite",
                    "GroupEntity",
                    "SELECT rowid AS pk, groupid AS account, name FROM GroupEntity",
                ),
            ] {
                let Some(store) = Database::open(run, &format!("{documents}/{file}"))? else {
                    continue;
                };
                store.rows(run, sql, |row| {
                    let contact = Contact::of(row, Unix);
                    if let (Some(account), Some(name)) = (&contact.account, &contact.name) {
                        names.insert(account.clone(), name.clone());
                    }
                    let source = store.row(table, row.read("pk"));
                    if table == "GroupEntity" {
                        return run.record(&Group::of(row, Unix)).source(source).emit();
                    }
                    run.record(&contact).source(source).emit()
                })?;
            }
            people.insert(documents.to_owned(), names);
        }
        let names = &people[documents];
        let named = |id: &str| names.get(id).cloned().unwrap_or_else(|| id.to_owned());
        let chat = name.trim_end_matches(".db").trim_start_matches("group_");
        let owner = owner.replace('\'', "''");
        let sql = format!(
            "SELECT rowid AS pk, CliMsgId AS id, TimeStamp AS time, MsgContent AS text, SenderId AS sender,
                    CAST(SenderId AS TEXT) = '{owner}' AS outgoing, LocalPath,
                    CASE MsgType WHEN 2 THEN 'image' WHEN 6 THEN 'audio' WHEN 10 THEN 'sticker'
                        WHEN 18 THEN 'location' WHEN 19 THEN 'video' WHEN 22 THEN 'document'
                        WHEN 0 THEN NULL WHEN 15 THEN 'event' WHEN 20 THEN 'event' WHEN 24 THEN 'event'
                        WHEN 36 THEN 'event' ELSE 'other' END AS kind
             FROM ChatContent ORDER BY rowid"
        );
        database.records(run, "ChatContent", &sql, |row| {
            let mut message = Message::of(row, Unix);
            message.chat = Some(named(chat));
            message.chat_id = Some(chat.to_owned());
            message.sender = message
                .sender
                .filter(|_| message.outgoing != Some(true))
                .map(|id| named(&id));
            if let Some(path) = present(row.read("LocalPath")) {
                // A path of the container the app had then.
                if let Some((_, inside)) = path.rsplit_once("/Documents/") {
                    let path = format!("{documents}/{inside}");
                    if let Some((directory, name)) = path.rsplit_once('/') {
                        message.attachment = files.file(directory, &[name.to_owned()])?;
                    }
                }
            }
            Ok(Some(message))
        })?;
    }
    Ok(())
}

/// The place the cards of a message show, and what they call it.
fn shared_place(cards: &Value) -> Option<(Geo, Option<String>)> {
    let cards = cards.as_array()?.iter().filter_map(Dictionary::of);
    let contents: Vec<Dictionary<'_>> = cards
        .filter_map(|card| card.dictionary("content"))
        .collect();
    let items = || {
        contents
            .iter()
            .flat_map(|content| content.dictionaries("body"))
    };
    let place = items().find_map(|item| {
        let link = item.dictionary("selectAction")?.text("url")?;
        let numbers = link.split_once("~pos.")?.1;
        let mut numbers = numbers.split('_').map(|number| number.parse().ok());
        position(numbers.next()?, numbers.next()?, None)
    })?;
    let mut names: Vec<Option<String>> = items().map(|item| item.text("text")).collect();
    names.dedup();
    Some((place, joined(names, ", ")))
}

pub fn teams(run: &Run) -> Result<()> {
    let patterns = [format!("{GROUPS}/*/SkypeSpacesDogfood/*/Skype*.sqlite")];
    for database in Database::open_all(run, &patterns)? {
        let sql = "SELECT m.Z_PK AS pk, m.ZTSID AS id, m.ZARRIVALTIME AS time, m.ZCONTENT AS text,
                          m.ZTS_ISSENTBYME AS outgoing, m.ZTHREADID AS chat_id,
                          CASE m.ZTS_ISSENTBYME WHEN 0 THEN coalesce(m.ZIMDISPLAYNAME, m.ZFROM) END AS sender,
                          t.ZTHREADTOPIC AS chat, m.ZMESSAGETYPE AS type, p.ZPROPERTIES AS properties
                   FROM ZSMESSAGE m
                   LEFT JOIN ZTHREAD t ON t.ZTSID = m.ZTHREADID
                   LEFT JOIN ZMESSAGEPROPERTIES p ON p.ZTSID = m.ZTSID
                   ORDER BY m.Z_PK";
        database.records(run, "ZSMESSAGE", sql, |row| {
            let mut message = Message::of(row, MacAbsolute);
            let text = message.text.take().unwrap_or_default();
            let kind: String = row.read("type").unwrap_or_default();
            let (kind, event) = kind.split_once('/').unwrap_or((&kind, ""));
            if matches!(kind, "ThreadActivity" | "Event") {
                message.kind = Some("event".to_owned());
            } else if text.matches("<img").count() > text.matches("/Emoji\"").count() {
                message.kind = Some("image".to_owned());
            }
            message.text = match kind {
                "Text" => present(Some(text)),
                "ThreadActivity" => {
                    let value = xml::element(&text, "value");
                    let value = value.or_else(|| xml::element(&text, "target"));
                    joined([Some(event.to_owned()), value], " ")
                }
                _ => xml::plain_text(&text),
            };
            let properties: Option<Vec<u8>> = row.read("properties");
            let properties = properties.and_then(|properties| decoded(&properties));
            let property = |name| {
                let property = Dictionary::of(properties.as_ref()?)?.get(name)?;
                // Most are JSON.
                match property.as_str() {
                    Some(text) => json(text.as_bytes()),
                    None => Some(property.clone()),
                }
            };
            if let Some((place, name)) = property("cards").as_ref().and_then(shared_place) {
                message.kind = Some("location".to_owned());
                message.position = Some(place);
                message.text = message.text.or(name);
            }
            let log = property("call-log");
            if let Some(log) = log.as_ref().and_then(Dictionary::of) {
                message.kind = Some("call".to_owned());
                let time = |key| log.time(key);
                let outgoing = log
                    .text("callDirection")
                    .map(|it| it.eq_ignore_ascii_case("outgoing"));
                let party = if outgoing == Some(true) {
                    "targetParticipant"
                } else {
                    "originatorParticipant"
                };
                let call = Call {
                    time: time("startTime"),
                    party: log
                        .dictionary(party)
                        .and_then(|party| party.text("displayName")),
                    direction: outgoing.map(|outgoing| direction(outgoing).to_owned()),
                    duration: time("connectTime")
                        .and_then(|start| start.seconds_until(&time("endTime")?)),
                    outcome: match log.text("callState").as_deref() {
                        Some("Missed" | "missed") => Some("missed".to_owned()),
                        Some("Declined" | "declined") => Some("rejected".to_owned()),
                        Some("Accepted" | "accepted") => Some("ended".to_owned()),
                        _ => None,
                    },
                    video: None,
                };
                let source = database.row("ZSMESSAGE", row.read("pk"));
                run.record(&call).source(source).emit()?;
            }
            Ok(Some(message))
        })?;
        let sql = "SELECT Z_PK AS pk, ZDISPLAYNAME AS name, coalesce(ZTELEPHONENUMBER, ZMOBILE) AS phone,
                          coalesce(ZMAIL, ZUSERPRINCIPALNAME) AS email, ZTSID AS account, ZISBLOCKED AS blocked
                   FROM ZUSER ORDER BY Z_PK";
        rows::<Contact>(run, &database, "ZUSER", MacAbsolute, sql)?;
        // The address book of the device, which Teams looks for other users.
        let sql = "SELECT Z_PK AS pk, ZDISPLAYNAME AS name, ZPHONENUMBER AS phone, ZEMAIL AS email
                   FROM ZDEVICECONTACTHASH ORDER BY Z_PK";
        if database.has_table("ZDEVICECONTACTHASH")? {
            rows::<Contact>(run, &database, "ZDEVICECONTACTHASH", MacAbsolute, sql)?;
        }
    }
    Ok(())
}

pub fn linkedin(run: &Run) -> Result<()> {
    let patterns = [format!("{APPS}/*/Documents/msg_database.sqlite")];
    for database in Database::open_all(run, &patterns)? {
        let member = "json_extract(m.serializedMessage, '$.sender.participantType.member";
        let sql = format!(
            "SELECT m.rowid AS pk, m.deliveredAt AS time, json_extract(m.serializedMessage, '$.body.text') AS text,
                    {member}.distance') = 'SELF' AS outgoing, m.conversationUrn AS chat_id,
                    CASE WHEN {member}.distance') <> 'SELF' THEN trim(coalesce({member}.firstName.text'), '')
                        || ' ' || coalesce({member}.lastName.text'), '')) END AS sender,
                    (SELECT group_concat(trim(
                                coalesce(json_extract(p.value, '$.participantType.member.firstName.text'), '') || ' '
                                || coalesce(json_extract(p.value, '$.participantType.member.lastName.text'), '')), ', ')
                     FROM json_each(c.serializedConversation, '$.conversationParticipants') p
                     WHERE json_extract(p.value, '$.participantType.member.distance') IS NOT 'SELF') AS chat
             FROM messages m LEFT JOIN conversations c ON c.conversationUrn = m.conversationUrn
             ORDER BY m.rowid"
        );
        rows::<Message>(run, &database, "messages", Unix, &sql)?;
    }
    Ok(())
}

pub fn textnow(run: &Run) -> Result<()> {
    // The database is named after the account's phone number.
    let patterns = [format!("{APPS}/*/Documents/??????????*")];
    for path in run
        .require_view()?
        .find(&patterns.each_ref().map(String::as_str))?
    {
        let name = path.rsplit('/').next().unwrap_or(&path);
        if !name.bytes().all(|byte| byte.is_ascii_digit()) {
            continue;
        }
        let Some(database) = Database::open(run, &path)? else {
            continue;
        };
        if !database.has_table("ZTMOINTERACTION")? {
            continue;
        }
        let joins = "FROM ZTMOINTERACTION i
                     LEFT JOIN ZTMOCONVERSATION c ON c.Z_PK = i.ZCONVERSATION
                     LEFT JOIN ZTMOCONTACTVALUE v ON v.Z_PK = c.ZCONTACTVALUE";
        let party = "coalesce(v.ZCONTACTNAME, v.ZCONTACTVALUE)";
        let sql = format!(
            "SELECT i.Z_PK AS pk, i.ZMESSAGEID AS id, i.ZLOCALTIMESTAMP AS time, i.ZCONTENT AS text,
                    i.ZDIRECTION = 2 AS outgoing, {party} AS chat, i.ZCONVERSATION AS chat_id,
                    CASE i.ZDIRECTION WHEN 1 THEN coalesce(i.ZAUTHORNAME, {party}) END AS sender,
                    CASE WHEN i.ZIMAGETYPE IS NOT NULL THEN 'image' END AS kind,
                    i.ZDELETEDSTATE > 0 AS deleted
             {joins} WHERE i.ZCALLID IS NULL ORDER BY i.Z_PK"
        );
        rows::<Message>(run, &database, "ZTMOINTERACTION", MacAbsolute, &sql)?;
        let sql = format!(
            "SELECT i.Z_PK AS pk, i.ZLOCALTIMESTAMP AS time, i.ZLENGTH AS duration,
                    i.ZDIRECTION = 2 AS outgoing, {party} AS party
             {joins} WHERE i.ZCALLID IS NOT NULL ORDER BY i.Z_PK"
        );
        rows::<Call>(run, &database, "ZTMOINTERACTION", MacAbsolute, &sql)?;
        let sql = "SELECT Z_PK AS pk, ZCONTACTNAME AS name, ZCONTACTVALUE AS phone,
                          ZCONTACTVALUE AS account
                   FROM ZTMOCONTACTVALUE ORDER BY Z_PK";
        rows::<Contact>(run, &database, "ZTMOCONTACTVALUE", MacAbsolute, sql)?;
        let sql = "SELECT Z_PK AS pk, trim(coalesce(ZFIRSTNAME, '') || ' ' || coalesce(ZLASTNAME, '')) AS name,
                          ZUSERNAME AS username, ZPHONENUMBER AS phone, ZEMAIL AS email, ZUSERID AS account
                   FROM ZTMOACCOUNTINFO ORDER BY Z_PK";
        rows::<Account>(run, &database, "ZTMOACCOUNTINFO", MacAbsolute, sql)?;
    }
    Ok(())
}

pub fn threema(run: &Run) -> Result<()> {
    let view = run.require_view()?;
    let patterns = [format!("{GROUPS}/*/ThreemaData.sqlite")];
    for database in Database::open_all(run, &patterns)? {
        let name = |contact: &str| {
            format!(
                "coalesce(nullif(trim(coalesce({contact}.ZFIRSTNAME, '') || ' ' || coalesce({contact}.ZLASTNAME, '')), ''),
                          {contact}.ZPUBLICNICKNAME, {contact}.ZIDENTITY)"
            )
        };
        let sql = format!(
            "SELECT m.Z_PK AS pk, hex(m.ZID) AS id, m.ZDATE AS time, coalesce(m.ZTEXT, m.ZCAPTION, m.ZFILENAME) AS text,
                    m.ZISOWN AS outgoing, coalesce(v.ZGROUPNAME, {}) AS chat, v.Z_PK AS chat_id,
                    CASE m.ZISOWN WHEN 0 THEN coalesce({}, {}) END AS sender,
                    m.ZLATITUDE AS latitude, m.ZLONGITUDE AS longitude,
                    CASE p.Z_NAME WHEN 'AudioMessage' THEN 'audio' WHEN 'VideoMessage' THEN 'video'
                        WHEN 'ImageMessage' THEN 'image' WHEN 'FileMessage' THEN 'document'
                        WHEN 'LocationMessage' THEN 'location' WHEN 'SystemMessage' THEN 'event' END AS kind,
                    coalesce(a.ZDATA, w.ZDATA, i.ZDATA, f.ZDATA) AS data
             FROM ZMESSAGE m
             LEFT JOIN Z_PRIMARYKEY p ON p.Z_ENT = m.Z_ENT
             LEFT JOIN ZAUDIODATA a ON a.Z_PK = m.ZAUDIO
             LEFT JOIN ZVIDEODATA w ON w.Z_PK = m.ZVIDEO
             LEFT JOIN ZIMAGEDATA i ON i.Z_PK = m.ZIMAGE
             LEFT JOIN ZFILEDATA f ON f.Z_PK = m.ZDATA
             LEFT JOIN ZCONTACT s ON s.Z_PK = m.ZSENDER
             LEFT JOIN ZCONVERSATION v ON v.Z_PK = m.ZCONVERSATION
             LEFT JOIN ZCONTACT c ON c.Z_PK = v.ZCONTACT
             ORDER BY m.Z_PK",
            name("c"),
            name("s"),
            name("c")
        );
        database.records(run, "ZMESSAGE", &sql, |row| {
            let mut message = Message::of(row, MacAbsolute);
            let data: Vec<u8> = row.read("data").unwrap_or_default();
            // Core Data keeps large values in files named after a UUID.
            if let [2, name @ .., 0] = data.as_slice() {
                if let Ok(name) = std::str::from_utf8(name) {
                    let directory = format!("{}/.ThreemaData_SUPPORT", database.directory());
                    message.attachment =
                        view.file(&format!("{directory}/_EXTERNAL_DATA/{name}"))?;
                }
            }
            Ok(Some(message))
        })?;
        let sql = format!(
            "SELECT c.Z_PK AS pk, {} AS name, c.ZPUBLICNICKNAME AS username, c.ZIDENTITY AS account
             FROM ZCONTACT c ORDER BY c.Z_PK",
            name("c")
        );
        rows::<Contact>(run, &database, "ZCONTACT", MacAbsolute, &sql)?;
    }
    Ok(())
}

pub fn botim(run: &Run) -> Result<()> {
    let patterns =
        [APPS, GROUPS].map(|containers| format!("{containers}/*/Library/DB/t_common_db_*.sqlite"));
    for database in Database::open_all(run, &patterns)? {
        let sql = "SELECT m.rowid AS pk, m.timestamp AS time, trim(m.content, ',') AS text,
                          m.sessionId AS chat_id, coalesce(c.content, m.sessionId) AS chat,
                          coalesce(s.content, m.senderUid) AS sender
                   FROM kFtsMessageTable m
                   LEFT JOIN kFtsUserTable c ON c.uid = m.sessionId
                   LEFT JOIN kFtsUserTable s ON s.uid = m.senderUid
                   ORDER BY m.rowid";
        rows::<Message>(run, &database, "kFtsMessageTable", Unix, sql)?;
        let sql = "SELECT rowid AS pk, uid AS account, trim(content, ',') AS name
                   FROM kFtsUserTable ORDER BY rowid";
        rows::<Contact>(run, &database, "kFtsUserTable", Unix, sql)?;
    }
    Ok(())
}

pub fn reddit(run: &Run) -> Result<()> {
    let patterns = [format!(
        "{APPS}/*/Library/Caches/MatrixChat/roomsAccount/*/Account-*/Account.db"
    )];
    for database in Database::open_all(run, &patterns)? {
        // An event is JSON. Its identifier follows that of its room.
        let events = "(SELECT *, CAST(ZDATA AS TEXT) AS data, instr(ZITEMIDFIELD, '|') AS bar,
                              substr(ZITEMIDFIELD, 1, instr(ZITEMIDFIELD, '|') - 1) AS room
                       FROM ZACCOUNTSTORAGETIMELINEITEM)";
        // The rule for invitations names the account.
        let owner = "(SELECT json_extract(c.value, '$.pattern')
                      FROM ZACCOUNTSTORAGEACCOUNTDATAITEM a, json_tree(CAST(a.ZDATA AS TEXT)) c
                      WHERE a.ZEVENTTYPEFIELD = 'm.push_rules' AND c.type = 'object'
                          AND json_extract(c.value, '$.key') = 'state_key'
                          AND json_extract(c.value, '$.pattern') LIKE '@%' LIMIT 1)";
        let sql = format!(
            "SELECT m.Z_PK AS pk, substr(m.ZITEMIDFIELD, m.bar + 1) AS id, m.ZORIGINSERVERDATE AS time,
                    json_extract(m.data, '$.content.body') AS text, m.room AS chat_id, r.names AS chat,
                    m.ZSENDERFIELD = {owner} AS outgoing,
                    CASE WHEN m.ZSENDERFIELD IS NOT {owner} THEN coalesce(u.name, m.ZSENDERFIELD) END AS sender,
                    CASE json_extract(m.data, '$.content.msgtype') WHEN 'm.image' THEN 'image'
                        WHEN 'm.video' THEN 'video' WHEN 'm.file' THEN 'document' END AS kind
             FROM {events} m
             LEFT JOIN (SELECT ZSTATEKEYFIELD AS account, max(json_extract(data, '$.content.displayname')) AS name
                        FROM {events} WHERE ZEVENTTYPEFIELD = 'm.room.member'
                        GROUP BY ZSTATEKEYFIELD) u ON u.account = m.ZSENDERFIELD
             LEFT JOIN (SELECT room, group_concat(DISTINCT json_extract(data, '$.content.displayname')) AS names
                        FROM {events} WHERE ZEVENTTYPEFIELD = 'm.room.member' AND ZSTATEKEYFIELD IS NOT {owner}
                        GROUP BY room) r ON r.room = m.room
             WHERE m.ZEVENTTYPEFIELD = 'm.room.message' ORDER BY m.Z_PK"
        );
        rows::<Message>(
            run,
            &database,
            "ZACCOUNTSTORAGETIMELINEITEM",
            MacAbsolute,
            &sql,
        )?;
    }
    Ok(())
}

pub fn zoom(run: &Run) -> Result<()> {
    let view = run.require_view()?;
    let patterns = [format!("{APPS}/*/Documents/data/*@xmpp.zoom.us/*.asyn.db")];
    for database in Database::open_all(run, &patterns)? {
        let mut tables = Vec::new();
        let sql = "SELECT name FROM sqlite_master
                   WHERE type = 'table' AND name LIKE 'msg\\_t\\_%' ESCAPE '\\' ORDER BY name";
        database.rows(run, sql, |row| {
            tables.extend(row.read::<String>("name"));
            Ok(())
        })?;
        for table in tables {
            let sql = format!(
                "SELECT m.rowid AS pk, m.messageID AS id, coalesce(m.messageTimestamp, m.timeStamp) AS time,
                        m.body AS text, m.sentByMe AS outgoing, coalesce(m.buddyID, m.groupID) AS chat_id,
                        CASE m.sentByMe WHEN 0 THEN m.senderName END AS sender, f.localPath AS file
                 FROM \"{}\" m LEFT JOIN zoom_mm_file f ON f.messageID = m.messageID ORDER BY m.rowid",
                table.replace('"', "\"\"")
            );
            database.records(run, &table, &sql, |row| {
                let mut message = Message::of(row, Unix);
                if let Some(path) = present(row.read("file")) {
                    message.attachment = view.file(&device_path(&path))?;
                }
                Ok(Some(message))
            })?;
        }
        let sql = "SELECT rowid AS pk, time, len AS duration, caller_name || ' → ' || callee_name AS party
                   FROM zoom_mm_call_history ORDER BY rowid";
        rows::<Call>(run, &database, "zoom_mm_call_history", Unix, sql)?;
    }
    Ok(())
}
