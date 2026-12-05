//! More apps people talk in: social networks, assistants, dating and cloud apps.

use std::collections::{BTreeSet, HashMap};

use aes::cipher::{block_padding::Pkcs7, BlockDecryptMut, KeyIvInit};
use base64::Engine;
use lovelycarve_ios::{
    decoded, joined, json, places, position, present, unreadable, xml, Database, Dictionary, APPS,
    GROUPS,
};
use lovelycarve_plugin::{
    value, Geo, Result, Run, SqliteRow,
    TimeConversion::{MacAbsolute, Unix},
    Value,
};
use sha1::{Digest, Sha1};

use crate::records::{rows, Account, Columns, Contact, Group, Message};

/// The key KakaoTalk derives those of its users from.
const KAKAO_KEY: [u8; 16] = [
    0x16, 0x08, 0x09, 0x6f, 0x02, 0x17, 0x2b, 0x08, 0x21, 0x21, 0x0a, 0x10, 0x03, 0x03, 0x07, 0x06,
];
const KAKAO_VECTOR: [u8; 16] = [
    0x0f, 0x08, 0x01, 0x00, 0x19, 0x47, 0x25, 0xdc, 0x15, 0xf5, 0x17, 0xe0, 0xe1, 0x15, 0x0c, 0x35,
];

fn keyed_hash(key: &[u8; 16], message: &[&[u8]]) -> [u8; 20] {
    let mut pads = [[0x36_u8; 64], [0x5c_u8; 64]];
    for pad in &mut pads {
        for (byte, key) in pad.iter_mut().zip(key) {
            *byte ^= key;
        }
    }
    let mut inner = Sha1::new_with_prefix(pads[0]);
    for part in message {
        inner.update(part);
    }
    let outer = Sha1::new_with_prefix(pads[1]).chain_update(inner.finalize());
    outer.finalize().into()
}

/// What a user wrote in KakaoTalk: PBKDF2 of two rounds, salted with the user's
/// number, makes the key of their messages.
fn kakao_text(user: &str, text: &str) -> Option<String> {
    let encrypted = base64::engine::general_purpose::STANDARD
        .decode(text)
        .ok()?;
    let mut salt = [0_u8; 16];
    for (byte, digit) in salt.iter_mut().zip(user.bytes()) {
        *byte = digit;
    }
    let mut key = Vec::with_capacity(40);
    for block in 1_u32..=2 {
        let first = keyed_hash(&KAKAO_KEY, &[&salt, &block.to_be_bytes()]);
        let second = keyed_hash(&KAKAO_KEY, &[&first]);
        key.extend(
            first
                .iter()
                .zip(second)
                .map(|(first, second)| first ^ second),
        );
    }
    let key: [u8; 32] = key[..32].try_into().ok()?;
    let text = cbc::Decryptor::<aes::Aes256>::new(&key.into(), &KAKAO_VECTOR.into())
        .decrypt_padded_vec_mut::<Pkcs7>(&encrypted)
        .ok()?;
    String::from_utf8(text).ok()
}

pub fn kakaotalk(run: &Run) -> Result<()> {
    let patterns = [APPS, GROUPS]
        .map(|containers| format!("{containers}/*/Library/PrivateDocuments/Talk.sqlite"));
    for database in Database::open_all(run, &patterns)? {
        let mut people: HashMap<String, String> = HashMap::new();
        let sql = "SELECT Z_PK AS pk, ZID AS account, coalesce(ZNAME, ZNICKNAME) AS name, ZCUSTOMNAME AS remark,
                          ZNICKNAME AS username, ZPHONENUMBER AS phone, ZEMAIL AS email,
                          ZSTATUSMESSAGE AS about
                   FROM ZUSER ORDER BY Z_PK";
        database.records(run, "ZUSER", sql, |row| {
            let contact = Contact::of(row, MacAbsolute);
            let shown = contact.remark.clone().or_else(|| contact.name.clone());
            people.extend(contact.account.clone().zip(shown));
            Ok(Some(contact))
        })?;
        let mut chats: HashMap<String, String> = HashMap::new();
        database.rows(run, "SELECT ZID, ZROOMNAME FROM ZCHAT", |row| {
            chats.extend(
                row.read::<String>("ZID")
                    .zip(present(row.read("ZROOMNAME"))),
            );
            Ok(())
        })?;
        let path = format!("{}/Message.sqlite", database.directory());
        let Some(messages) = Database::open(run, &path)? else {
            continue;
        };
        let sql = "SELECT rowid AS pk, serverLogId AS id, sentAt AS time, chatId AS chat_id, userId, message,
                          CASE type WHEN 2 THEN 'image' WHEN 3 THEN 'video' WHEN 5 THEN 'audio'
                              WHEN 18 THEN 'document' WHEN 12 THEN 'sticker' WHEN 20 THEN 'sticker' END AS kind
                   FROM Message ORDER BY rowid";
        messages.records(run, "Message", sql, |row| {
            let mut message = Message::of(row, MacAbsolute);
            let user: String = row.read("userId").unwrap_or_default();
            let text: Option<String> = present(row.read("message"));
            // Some messages are kept as they are.
            message.text = text.map(|text| kakao_text(&user, &text).unwrap_or(text));
            message.sender = Some(people.get(&user).cloned().unwrap_or(user));
            let chat = message.chat_id.as_ref().and_then(|chat| chats.get(chat));
            message.chat = chat.cloned().or(message.chat);
            Ok(Some(message))
        })?;
    }
    Ok(())
}

/// Odnoklassniki keeps objects in MessagePack.
pub fn odnoklassniki(run: &Run) -> Result<()> {
    for database in Database::open_all(run, &places("ru.ok.tt/*/app.db"))? {
        let object = |data: Option<Vec<u8>>| value::decode(&data?).ok();
        let mut people: HashMap<String, String> = HashMap::new();
        let sql =
            "SELECT rowid AS pk, data FROM database2 WHERE collection = 'contacts' ORDER BY rowid";
        database.records(run, "database2", sql, |row| {
            let data = object(row.read("data"));
            let Some(person) = data.as_ref().and_then(Dictionary::of) else {
                return Ok(None);
            };
            let names = person.dictionaries("names").map(|name| name.text("name"));
            let contact = Contact {
                name: joined(names, " "),
                phone: person.text("phone").filter(|phone| phone != "0"),
                account: person.text("id").or_else(|| person.text("serverId")),
                ..Contact::default()
            };
            people.extend(contact.account.clone().zip(contact.name.clone()));
            Ok(Some(contact))
        })?;
        let mut chats: HashMap<String, String> = HashMap::new();
        let sql = "SELECT key, data FROM database2 WHERE collection = 'chats'";
        database.rows(run, sql, |row| {
            let data = object(row.read("data"));
            let chat = data.as_ref().and_then(Dictionary::of);
            let title = chat.and_then(|chat| {
                ["safeTitle", "title", "localTitle"]
                    .iter()
                    .find_map(|key| present(chat.text(key)))
            });
            chats.extend(row.read::<String>("key").zip(title));
            Ok(())
        })?;
        let sql =
            "SELECT rowid AS pk, data FROM database2 WHERE collection = 'messages' ORDER BY rowid";
        database.records(run, "database2", sql, |row| {
            let data = object(row.read("data"));
            let Some(stored) = data.as_ref().and_then(Dictionary::of) else {
                return Ok(None);
            };
            let outgoing = stored.flag("my").unwrap_or_default();
            let chat = stored.text("chatPrimaryKey");
            let sender = stored.text("sender").filter(|_| !outgoing);
            let attached = stored.dictionaries("attaches").next().is_some();
            Ok(Some(Message {
                time: stored
                    .int("time")
                    .and_then(|time| lovelycarve_plugin::TimeConversion::UnixMs.read(time)),
                chat: chat
                    .as_ref()
                    .map(|chat| chats.get(chat).unwrap_or(chat).clone()),
                sender: sender.map(|id| people.get(&id).cloned().unwrap_or(id)),
                outgoing: Some(outgoing),
                // So the app spells it.
                text: stored
                    .dictionary("messsageText")
                    .and_then(|text| present(text.text("text"))),
                kind: attached.then(|| "other".to_owned()),
                chat_id: chat,
                id: stored.text("id"),
                ..Message::default()
            }))
        })?;
    }
    Ok(())
}

pub fn mastodon(run: &Run) -> Result<()> {
    let patterns = [format!("{GROUPS}/*/Databases/shared.sqlite")];
    for database in Database::open_all(run, &patterns)? {
        if !database.has_table("ZMASTODONUSER")? {
            continue;
        }
        // Notifications still name an account that has signed out.
        let owner = "(SELECT l.ZUSERID FROM ZMASTODONAUTHENTICATION l WHERE l.ZUSERID IS NOT NULL
                      UNION SELECT n.ZUSERID FROM ZNOTIFICATION n WHERE n.ZUSERID IS NOT NULL)";
        // Direct messages are posts only those named can see.
        let sql = format!(
            "SELECT s.Z_PK AS pk, s.ZID AS id, s.ZCREATEDAT AS time, s.ZCONTENT AS text,
                    u.ZID IN {owner} AS outgoing, u.ZACCT AS author, s.ZVISIBILITYRAW AS chat,
                    CASE WHEN u.ZID NOT IN {owner} THEN coalesce(nullif(u.ZDISPLAYNAME, ''), u.ZACCT) END AS sender,
                    s.ZDELETEDAT IS NOT NULL AS deleted, s.ZMENTIONS AS mentions, s.ZATTACHMENTS AS attachments
             FROM ZSTATUS s
             LEFT JOIN ZMASTODONUSER u ON u.Z_PK = s.ZAUTHOR
             WHERE s.ZVISIBILITYRAW = 'direct' OR u.ZID IN {owner}
             ORDER BY s.Z_PK"
        );
        database.records(run, "ZSTATUS", &sql, |row| {
            let mut message = Message::of(row, MacAbsolute);
            message.text = message.text.and_then(|text| xml::plain_text(&text));
            if message.chat.as_deref() == Some("direct") {
                let mentions = list(row, "mentions");
                let mentions = mentions.iter().filter_map(Dictionary::of);
                let people: BTreeSet<String> = mentions
                    .filter_map(|person| person.text("acct"))
                    .chain(row.read("author"))
                    .collect();
                message.chat = joined(people.into_iter().map(Some), ", ");
            }
            message.chat_id = message.chat.clone();
            let attachments = list(row, "attachments");
            let attached = attachments.iter().find_map(Dictionary::of);
            let kind = attached.map(|file| file.text("kind").unwrap_or_default());
            message.kind = kind.map(|kind| media(&kind).to_owned());
            Ok(Some(message))
        })?;
        let people = "SELECT Z_PK AS pk, ZDISPLAYNAME AS name, ZACCT AS username, ZID AS account,
                             ZCREATEDAT AS time FROM ZMASTODONUSER";
        let sql = format!("{people} WHERE ZID IN {owner}");
        rows::<Account>(run, &database, "ZMASTODONUSER", MacAbsolute, &sql)?;
        let sql = format!("{people} ORDER BY Z_PK");
        rows::<Contact>(run, &database, "ZMASTODONUSER", MacAbsolute, &sql)?;
    }
    Ok(())
}

/// The items of the JSON array in `column`.
fn list(row: &SqliteRow, column: &str) -> Vec<Value> {
    let bytes: Option<Vec<u8>> = row.read(column);
    match bytes.and_then(|bytes| json(&bytes)) {
        Some(Value::Array(items)) => items,
        _ => Vec::new(),
    }
}

/// The kind of a message with media of `kind`.
fn media(kind: &str) -> &'static str {
    match kind {
        "image" | "photo" => "image",
        "video" | "gifv" => "video",
        "audio" | "voice" => "audio",
        "document" | "file" => "document",
        _ => "other",
    }
}

pub fn truth_social(run: &Run) -> Result<()> {
    let patterns = [format!("{GROUPS}/*/chat/v1/*/ChatModel.sqlite")];
    for database in Database::open_all(run, &patterns)? {
        let sql = "SELECT e.Z_PK AS pk, e.ZMESSAGEID AS id, e.ZCREATEDAT AS time, e.ZTYPE AS type,
                          coalesce(e.ZCONTENT, e.ZTEXT) AS text,
                          e.ZCHATID AS chat_id, coalesce(o.ZDISPLAYNAME, o.ZACCT) AS chat,
                          e.account = c.ZOWNEDBYACCOUNTID AS outgoing,
                          CASE WHEN e.account <> c.ZOWNEDBYACCOUNTID
                               THEN coalesce(a.ZDISPLAYNAME, a.ZACCT, e.account) END AS sender,
                          (SELECT max(ZTYPE) FROM ZMANAGEDATTACHMENT WHERE ZMESSAGE = e.Z_PK) AS media
                   FROM (SELECT *, coalesce(ZACCOUNTID1, ZACCOUNTID) AS account FROM ZMANAGEDEVENTBASE) e
                   LEFT JOIN ZMANAGEDCHAT c ON c.ZSERVERID = e.ZCHATID
                   LEFT JOIN ZMANAGEDACCOUNT o ON o.ZSERVERID = c.ZOTHERACCOUNTID
                   LEFT JOIN ZMANAGEDACCOUNT a ON a.ZSERVERID = e.account
                   ORDER BY e.Z_PK";
        database.records(run, "ZMANAGEDEVENTBASE", sql, |row| {
            let mut message = Message::of(row, MacAbsolute);
            let event = present(row.read("type")).filter(|event| event != "message");
            if event.is_some() {
                message.kind = Some("event".to_owned());
                message.text = event;
            } else {
                message.text = message.text.and_then(|text| xml::plain_text(&text));
                let attached = present(row.read("media"));
                message.kind = attached.map(|kind| media(&kind).to_owned());
            }
            Ok(Some(message))
        })?;
        let sql = "SELECT Z_PK AS pk, ZDISPLAYNAME AS name, ZACCT AS username, ZSERVERID AS account
                   FROM ZMANAGEDACCOUNT ORDER BY Z_PK";
        rows::<Contact>(run, &database, "ZMANAGEDACCOUNT", MacAbsolute, sql)?;
    }
    Ok(())
}

/// The position an OpenStreetMap link marks.
fn linked_position(text: &str) -> Option<Geo> {
    let (_, query) = text.split_once("openstreetmap.org/?")?;
    let value = |name| {
        let mut pairs = query.split(['&', ';']);
        pairs.find_map(|pair| pair.strip_prefix(name)?.parse().ok())
    };
    position(value("mlat="), value("mlon="), None)
}

pub fn mewe(run: &Run) -> Result<()> {
    let patterns = [format!("{APPS}/*/Documents/sgrouplesdb.sqlite")];
    for database in Database::open_all(run, &patterns)? {
        let name = "coalesce(nullif(u.ZNAME, ''), u.ZHANDLE)";
        let sql = format!(
            "SELECT m.Z_PK AS pk, m.ZMESSAGEID AS id, m.ZDATE AS time, m.ZTEXT AS text, m.ZTHREADID AS chat_id,
                    coalesce(u.ZCURRENTUSER, 0) AS outgoing, p.names AS chat, m.ZDELETEDBYSENDER AS deleted,
                    CASE WHEN u.ZCURRENTUSER IS NOT 1 THEN coalesce({name}, m.ZSENDER) END AS sender,
                    CASE WHEN m.ZCALLDURATION > 0 THEN 'call' WHEN m.ZEVENTTYPE <> '' THEN 'event' END AS kind,
                    (SELECT max(ZATYPE) FROM ZCHATATTACHMENT WHERE ZCHATMESSAGE = m.Z_PK) AS media
             FROM ZCHATMESSAGE m
             LEFT JOIN ZUSER u ON u.ZUSERID = m.ZSENDER
             LEFT JOIN (SELECT m.ZTHREADID AS thread, group_concat(DISTINCT {name}) AS names
                        FROM ZCHATMESSAGE m JOIN ZUSER u ON u.ZUSERID = m.ZSENDER
                        WHERE u.ZCURRENTUSER IS NOT 1 GROUP BY m.ZTHREADID) p ON p.thread = m.ZTHREADID
             ORDER BY m.Z_PK"
        );
        database.records(run, "ZCHATMESSAGE", &sql, |row| {
            let mut message = Message::of(row, MacAbsolute);
            message.position = message.text.as_deref().and_then(linked_position);
            if message.position.is_some() {
                message.kind = Some("location".to_owned());
            } else if let Some(kind) = present(row.read("media")) {
                message.kind = Some(media(&kind).to_owned());
            }
            Ok(Some(message))
        })?;
        let sql = format!(
            "SELECT c.Z_PK AS pk, {name} AS name, u.ZHANDLE AS username, u.ZUSERID AS account,
                    c.ZPRIMARYPHONE AS phone, c.ZPRIMARYEMAIL AS email
             FROM ZCURRENTUSER c LEFT JOIN ZUSER u ON u.Z_PK = c.ZUSER"
        );
        rows::<Account>(run, &database, "ZCURRENTUSER", MacAbsolute, &sql)?;
        let sql = format!(
            "SELECT u.Z_PK AS pk, {name} AS name, u.ZHANDLE AS username, u.ZUSERID AS account
             FROM ZUSER u ORDER BY u.Z_PK"
        );
        rows::<Contact>(run, &database, "ZUSER", MacAbsolute, &sql)?;
        let sql =
            "SELECT Z_PK AS pk, ZNAME AS name, ZGROUPID AS account, ZDESCRIPTIONPLAIN AS about,
                          ZOWNERID AS owner
                   FROM ZGROUP ORDER BY Z_PK";
        rows::<Group>(run, &database, "ZGROUP", MacAbsolute, sql)?;
    }
    Ok(())
}

pub fn tinder(run: &Run) -> Result<()> {
    let patterns = [format!(
        "{APPS}/*/Library/Application Support/Tinder/Tinder2.sqlite"
    )];
    for database in Database::open_all(run, &patterns)? {
        let sql = "SELECT m.Z_PK AS pk, m.ZMESSAGEID AS id, m.ZCREATED AS time, m.ZTEXT AS text,
                          s.ZISCURRENTUSER AS outgoing, o.ZFIRSTNAME AS chat, h.ZMATCHID AS chat_id,
                          CASE WHEN s.ZISCURRENTUSER IS NOT 1 THEN s.ZFIRSTNAME END AS sender,
                          CASE WHEN m.ZPHOTOURL IS NOT NULL THEN 'image' WHEN m.ZMEDIAURL IS NOT NULL THEN 'other' END AS kind
                   FROM ZMESSAGE m
                   LEFT JOIN ZUSER s ON s.ZUSERID = m.ZFROMUSERID
                   LEFT JOIN ZMATCH h ON h.Z_PK = m.ZMATCH
                   LEFT JOIN ZUSER o ON o.Z_PK = h.ZUSER
                   ORDER BY m.Z_PK";
        rows::<Message>(run, &database, "ZMESSAGE", MacAbsolute, sql)?;
        let sql = "SELECT u.Z_PK AS pk, u.ZFIRSTNAME AS name, u.ZPUBLICUSERNAME AS username, u.ZBIO AS about,
                          u.ZUSERID AS account, h.ZCREATED AS time
                   FROM ZUSER u LEFT JOIN ZMATCH h ON h.ZUSER = u.Z_PK ORDER BY u.Z_PK";
        rows::<Contact>(run, &database, "ZUSER", MacAbsolute, sql)?;
    }
    Ok(())
}

pub fn claude(run: &Run) -> Result<()> {
    let support = "Library/Application Support";
    let patterns = [
        format!("{APPS}/*/{support}/ClaudeCache/cache_*.sqlite"),
        format!("{APPS}/*/{support}/accounts/*/claude.ai/orgs/*/chat.sqlite"),
    ];
    for database in Database::open_all(run, &patterns)? {
        let sql = "SELECT m.rowid AS pk, m.id, m.createdAt AS time, c.name AS chat, c.id AS chat_id,
                          m.sender = 'human' AS outgoing, nullif(m.sender, 'human') AS sender,
                          (SELECT group_concat(json_extract(p.value, '$.text'), char(10))
                           FROM json_each(m.content) p WHERE json_extract(p.value, '$.type') = 'text') AS text
                   FROM messages m LEFT JOIN conversations c ON c.id = m.conversationId ORDER BY m.rowid";
        rows::<Message>(run, &database, "messages", Unix, sql)?;
    }
    Ok(())
}

const MAX_CONVERSATION: u64 = 64 << 20;

pub fn chatgpt(run: &Run) -> Result<()> {
    let view = run.require_view()?;
    let support = format!("{APPS}/*/Library/Application Support");
    let patterns = [
        format!("{support}/conversations*/**/*.json"),
        format!("{support}/workspace-data/*/conversations*/**/*.json"),
    ];
    for path in view.find(&patterns.each_ref().map(String::as_str))? {
        let Some(file) = view.open(&path)? else {
            continue;
        };
        let bytes = match file.read_all(MAX_CONVERSATION) {
            Ok(bytes) => bytes,
            Err(error) => {
                unreadable(run, &path, error)?;
                continue;
            }
        };
        let conversation = json(&bytes);
        let Some(conversation) = conversation.as_ref().and_then(Dictionary::of) else {
            continue;
        };
        let (id, title) = (conversation.text("id"), present(conversation.text("title")));
        // Nodes of a tree, in a list or by their identifier.
        let tree = conversation.dictionary("tree");
        let storage = tree.and_then(|tree| tree.get("storage"));
        let nodes: Vec<Dictionary<'_>> = match storage.and_then(|it| it.as_array()) {
            Some(nodes) => nodes.iter().filter_map(Dictionary::of).collect(),
            None => storage
                .and_then(Dictionary::of)
                .into_iter()
                .flat_map(Dictionary::entries)
                .filter_map(|(_, node)| Dictionary::of(node))
                .collect(),
        };
        for node in nodes.into_iter().filter_map(|it| it.dictionary("content")) {
            let Some(content) = node.dictionary("content") else {
                continue;
            };
            let role = content.dictionary("author").and_then(|it| it.text("role"));
            let body = content.dictionary("content");
            let parts = body.and_then(|body| body.get("parts")?.as_array());
            let parts = parts.into_iter().flatten();
            let Some(text) = joined(parts.map(|it| it.as_str().map(str::to_owned)), "\n") else {
                continue;
            };
            let message = Message {
                time: content
                    .float("create_time")
                    .and_then(|time| Unix.read(time))
                    .or_else(|| MacAbsolute.read(node.float("created_at")?)),
                chat: title.clone().or_else(|| id.clone()),
                outgoing: Some(role.as_deref() == Some("user")),
                sender: role.filter(|role| role != "user"),
                text: Some(text),
                chat_id: id.clone(),
                id: content.text("id"),
                ..Message::default()
            };
            run.emit_from(&file, &message)?;
        }
    }
    Ok(())
}
/// X keeps an archive of the conversations of each account.
pub fn twitter(run: &Run) -> Result<()> {
    let view = run.require_view()?;
    let cache = "Library/Caches/com.atebits.tweetie.direct-message.cache";
    for path in view.find(&[&format!("{APPS}/*/{cache}/*")])? {
        let Some(file) = view.open(&path)? else {
            continue;
        };
        let bytes = match file.read_all(MAX_CONVERSATION) {
            Ok(bytes) => bytes,
            Err(error) => {
                unreadable(run, &path, error)?;
                continue;
            }
        };
        // Other files lie beside it.
        let archive = decoded(&bytes);
        let Some(archive) = archive.as_ref().and_then(Dictionary::of) else {
            continue;
        };
        let inbox = archive.dictionary("inbox");
        let owner = inbox.and_then(|inbox| inbox.dictionary("context")?.text("userID"));
        let people = archive.get("cachedUserByUserID");
        let people = people.and_then(Value::as_map).into_iter().flatten();
        for person in people.filter_map(|(_, person)| Dictionary::of(person)) {
            let contact = Contact {
                name: present(person.text("fullName")),
                username: person.text("username"),
                about: present(person.text("bio")),
                time: person.time("kUpdatedTimestampCodingKey"),
                blocked: person.flag("blocking"),
                account: person.text("userID"),
                ..Contact::default()
            };
            if owner.is_some() && owner == contact.account {
                let account = Account {
                    name: contact.name.clone(),
                    username: contact.username.clone(),
                    account: contact.account.clone(),
                    ..Account::default()
                };
                run.emit_from(&file, &account)?;
            }
            run.emit_from(&file, &contact)?;
        }
        let name = |person: Dictionary<'_>| {
            present(person.text("fullName")).or_else(|| person.text("username"))
        };
        let timelines = [
            "trusted_conversations_timeline",
            "untrusted_conversations_timeline",
            "low_quality_conversations_timeline",
        ];
        let timelines =
            timelines.map(|timeline| inbox.and_then(|inbox| inbox.dictionary(timeline)));
        let chats = timelines.into_iter().flatten();
        for chat in chats.flat_map(|timeline| timeline.dictionaries("conversations")) {
            let id = chat.dictionary("identifier");
            let id = id.and_then(|id| id.text("canonicalID").or_else(|| id.text("localID")));
            let others = chat
                .dictionaries("participants")
                .filter_map(|member| member.dictionary("participatingUser"))
                .filter(|person| person.text("userID") != owner);
            let others = joined(others.map(name), ", ");
            let title = present(chat.text("conversationName")).or(others);
            for entry in chat.dictionaries("entries") {
                let sender = entry.dictionary("sender");
                let outgoing = owner.is_some() && sender.and_then(|it| it.text("userID")) == owner;
                let text = present(entry.text("displayText"));
                let media = entry.dictionary("attachment");
                let media = media.and_then(|media| media.dictionary("entityMedia"));
                let message = Message {
                    time: entry.time("time"),
                    chat: title.clone().or_else(|| id.clone()),
                    sender: sender.filter(|_| !outgoing).and_then(name),
                    outgoing: Some(outgoing),
                    text: text.or_else(|| present(entry.text("originalText"))),
                    kind: media.map(|_| "image".to_owned()),
                    chat_id: id.clone(),
                    id: entry
                        .dictionary("identifier")
                        .and_then(|id| id.text("canonicalID")),
                    ..Message::default()
                };
                run.emit_from(&file, &message)?;
            }
        }
    }
    Ok(())
}

pub fn mega(run: &Run) -> Result<()> {
    for database in Database::open_all(run, &places("karere-*.db"))? {
        let owner = "(SELECT value FROM vars WHERE name = 'my_handle')";
        let sql = format!(
            "SELECT h.rowid AS pk, h.msgid AS id, h.ts AS time, CASE h.is_encrypted WHEN 0 THEN CAST(h.data AS TEXT) END AS text,
                    h.chatid AS chat_id, coalesce(nullif(c.title, ''), p.email, h.chatid) AS chat,
                    coalesce(s.email, h.userid) AS sender, h.userid = {owner} AS outgoing
             FROM history h
             LEFT JOIN chats c ON c.chatid = h.chatid
             LEFT JOIN contacts p ON p.userid = c.peer
             LEFT JOIN contacts s ON s.userid = h.userid
             ORDER BY h.ts, h.rowid"
        );
        rows::<Message>(run, &database, "history", Unix, &sql)?;
        let sql = "SELECT rowid AS pk, email, userid AS account, since AS time FROM contacts ORDER BY rowid";
        rows::<Contact>(run, &database, "contacts", Unix, sql)?;
    }
    Ok(())
}

/// Conversations in Baidu Netdisk and TeraBox.
pub fn baidu(run: &Run) -> Result<()> {
    for database in Database::open_all(run, &places("mbox_main.sqlite"))? {
        let sql = "SELECT m.rowid AS pk, m.time, m.content AS text, m.msguk AS chat_id,
                          coalesce(f.remark, f.displayname, f.uname, m.username) AS chat,
                          m.is_receive = 0 AS outgoing,
                          CASE m.is_receive WHEN 1 THEN coalesce(f.displayname, f.uname, m.username) END AS sender,
                          CASE WHEN m.path IS NOT NULL AND m.path <> '' THEN 'document' END AS kind
                   FROM mbox_msg m LEFT JOIN mbox_friendlist f ON f.uk = m.msguk ORDER BY m.rowid";
        rows::<Message>(run, &database, "mbox_msg", Unix, sql)?;
        let sql = "SELECT rowid AS pk, uk AS account, coalesce(displayname, nickname, uname) AS name, remark,
                          uname AS username, securemobil AS phone, secureemail AS email, intro AS about
                   FROM mbox_friendlist ORDER BY rowid";
        rows::<Contact>(run, &database, "mbox_friendlist", Unix, sql)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kakao_messages_open_with_the_key_of_their_user() {
        // Encrypted with Python's hashlib.pbkdf2_hmac and AES-CBC.
        assert_eq!(
            kakao_text("123456789", "5vSDdPaJxFurQCT4cN3Ptw==").as_deref(),
            Some("안녕하세요")
        );
        assert_eq!(kakao_text("1", "plain text"), None);
    }
}
