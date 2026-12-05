//! Telegram. Its database keeps numbered tables of keys and values, the values in
//! an encoding of its own ([`object`]).

use std::collections::HashMap;

use lovelycarve_ios::{joined, position, present, Database, Dictionary, Directories, APPS, GROUPS};
use lovelycarve_plugin::{FileLocation, Result, Run, TimeConversion, Value};

use crate::records::{direction, Account, Call, Contact, Group, Message};

/// Bytes read from the front, little endian.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, length: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        Some(taken)
    }

    fn byte(&mut self) -> Option<u8> {
        self.take(1).map(|byte| byte[0])
    }

    fn int(&mut self) -> Option<i32> {
        Some(i32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }

    fn long(&mut self) -> Option<i64> {
        Some(i64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }

    /// Bytes after their length.
    fn bytes(&mut self) -> Option<&'a [u8]> {
        let length = usize::try_from(self.int()?).ok()?;
        self.take(length)
    }

    fn text(&mut self) -> Option<String> {
        self.bytes()
            .map(|text| String::from_utf8_lossy(text).into_owned())
    }

    fn list<T>(&mut self, mut item: impl FnMut(&mut Self) -> Option<T>) -> Option<Vec<T>> {
        (0..self.int()?).map(|_| item(self)).collect()
    }

    /// An object: the hash of its type, its length and its fields.
    fn object(&mut self, depth: u8) -> Option<Value> {
        self.int()?;
        fields(self.bytes()?, depth)
    }

    fn value(&mut self, depth: u8) -> Option<Value> {
        Some(match self.byte()? {
            0 => Value::from(self.int()?),
            1 => Value::from(self.long()?),
            2 => Value::from(self.byte()? != 0),
            3 => Value::from(f64::from_bits(self.long()? as u64)),
            4 => Value::from(self.text()?),
            5 => self.object(depth)?,
            6 => Value::Array(self.list(|reader| reader.int().map(Value::from))?),
            7 => Value::Array(self.list(|reader| reader.long().map(Value::from))?),
            8 => Value::Array(self.list(|reader| reader.object(depth))?),
            9 => Value::Array(self.list(|reader| {
                let key = reader.object(depth)?;
                Some(Value::Array(vec![key, reader.object(depth)?]))
            })?),
            10 => Value::Binary(self.bytes()?.to_vec()),
            11 => Value::Nil,
            12 => Value::Array(self.list(|reader| reader.text().map(Value::from))?),
            13 => Value::Array(
                self.list(|reader| reader.bytes().map(|bytes| Value::Binary(bytes.to_vec())))?,
            ),
            _ => return None,
        })
    }
}

/// The fields of an object: a short name, a type and a value each.
fn fields(bytes: &[u8], depth: u8) -> Option<Value> {
    let depth = depth.checked_sub(1)?;
    let mut reader = Reader(bytes);
    let mut fields = Vec::new();
    while !reader.0.is_empty() {
        let length = reader.byte()?;
        let name = std::str::from_utf8(reader.take(usize::from(length))?).ok()?;
        fields.push((Value::from(name), reader.value(depth)?));
    }
    Some(Value::Map(fields))
}

/// The object a table keeps.
fn object(bytes: &[u8]) -> Option<Value> {
    let Value::Map(mut fields) = fields(bytes, 32)? else {
        return None;
    };
    let root = fields
        .iter()
        .position(|(name, _)| name.as_str() == Some("_"))?;
    Some(fields.swap_remove(root).1)
}

/// What a message keeps besides its place, which is its key.
struct Stored {
    incoming: bool,
    author: Option<i64>,
    text: String,
    media: Vec<Value>,
    /// Media in a table of their own.
    referenced: Vec<(i32, i64)>,
}

impl Stored {
    fn read(value: &[u8]) -> Option<Self> {
        let mut reader = Reader(value);
        // Anything else is a hole in the history.
        (reader.byte()? == 0).then_some(())?;
        reader.take(8)?;
        let data = reader.byte()?;
        // Identifiers and tags that are there when their bit is set.
        for (bit, length) in [8, 4, 8, 4, 4, 8].into_iter().enumerate() {
            if data & 1 << bit != 0 {
                reader.take(length)?;
            }
        }
        let flags = reader.int()?;
        reader.int()?;
        forwarded(&mut reader)?;
        let author = match reader.byte()? {
            1 => Some(reader.long()?),
            _ => None,
        };
        let text = reader.text()?;
        reader.list(|reader| reader.bytes())?;
        let media = reader.list(|reader| reader.bytes())?;
        let referenced = reader
            .list(|reader| Some((reader.int()?, reader.long()?)))
            .unwrap_or_default();
        Some(Self {
            incoming: flags & 4 != 0,
            author,
            text,
            media: media.into_iter().filter_map(object).collect(),
            referenced,
        })
    }
}

/// Skips where a message was forwarded from.
fn forwarded(reader: &mut Reader<'_>) -> Option<()> {
    let flags = reader.byte()?;
    if flags == 0 {
        return Some(());
    }
    reader.take(12)?;
    if flags & 2 != 0 {
        reader.take(8)?;
    }
    if flags & 4 != 0 {
        reader.take(16)?;
    }
    for bit in [8, 16] {
        if flags & bit != 0 {
            reader.bytes()?;
        }
    }
    if flags & 32 != 0 {
        reader.int()?;
    }
    Some(())
}

/// The people, groups and channels of an account by their identifiers.
struct Peers(HashMap<i64, Value>);

impl Peers {
    fn read(run: &Run, database: &Database) -> Result<Self> {
        let mut peers = HashMap::new();
        database.rows(run, "SELECT key, value FROM t2", |row| {
            let value: Option<Vec<u8>> = row.read("value");
            if let (Some(key), Some(peer)) = (row.read("key"), value.and_then(|it| object(&it))) {
                peers.insert(key, peer);
            }
            Ok(())
        })?;
        Ok(Self(peers))
    }

    fn get(&self, id: i64) -> Option<Dictionary<'_>> {
        self.0.get(&id).and_then(Dictionary::of)
    }

    fn name(&self, id: i64) -> String {
        self.get(id)
            .and_then(|peer| {
                let person = joined([peer.text("fn"), peer.text("ln")], " ");
                person.or_else(|| present(peer.text("t")))
            })
            .unwrap_or_else(|| id.to_string())
    }
}

pub fn analyze(run: &Run) -> Result<()> {
    let view = run.require_view()?;
    let patterns = [GROUPS, APPS]
        .map(|containers| format!("{containers}/*/telegram-data/account-*/postbox/db/db_sqlite"));
    for database in Database::open_all(run, &patterns)? {
        let peers = Peers::read(run, &database)?;
        let owner = owner(run, &database)?;
        people(run, &database, &peers, owner)?;
        let chats = Chats {
            run,
            database: &database,
            peers: &peers,
            media: format!("{}/media", database.directory().trim_end_matches("/db")),
            files: Directories::new(view),
        };
        chats.read()?;
    }
    Ok(())
}

/// The peer that is the account itself.
fn owner(run: &Run, database: &Database) -> Result<Option<i64>> {
    let mut owner = None;
    database.rows(run, "SELECT value FROM t0 WHERE key = 2", |row| {
        let state: Option<Vec<u8>> = row.read("value");
        let state = state.and_then(|state| object(&state));
        owner = state
            .as_ref()
            .and_then(Dictionary::of)
            .and_then(|state| state.int("peerId"));
        Ok(())
    })?;
    Ok(owner)
}

/// Emits the account, the people it knows and its groups and channels.
fn people(run: &Run, database: &Database, peers: &Peers, owner: Option<i64>) -> Result<()> {
    let mut identifiers: Vec<i64> = peers.0.keys().copied().collect();
    identifiers.sort_unstable();
    for id in identifiers {
        let Some(peer) = peers.get(id) else {
            continue;
        };
        let source = database.row("t2", Some(id));
        let title = present(peer.text("t"));
        if title.is_some() {
            let group = Group {
                name: title,
                created: peer
                    .int("d")
                    .and_then(|date| TimeConversion::Unix.read(date)),
                account: Some(id.to_string()),
                ..Group::default()
            };
            run.record(&group).source(source).emit()?;
            continue;
        }
        let name = joined([peer.text("fn"), peer.text("ln")], " ");
        let (username, phone) = (present(peer.text("un")), present(peer.text("p")));
        if owner == Some(id) {
            let account = Account {
                name: name.clone(),
                username: username.clone(),
                phone: phone.clone(),
                account: Some(id.to_string()),
                ..Account::default()
            };
            run.record(&account).source(source.clone()).emit()?;
        }
        let contact = Contact {
            name,
            username,
            phone,
            account: Some(id.to_string()),
            ..Contact::default()
        };
        run.record(&contact).source(source).emit()?;
    }
    Ok(())
}

/// The messages of an account.
struct Chats<'a> {
    run: &'a Run,
    database: &'a Database,
    peers: &'a Peers,
    /// The directory of downloaded media.
    media: String,
    files: Directories<'a>,
}

impl Chats<'_> {
    fn read(&self) -> Result<()> {
        let sql = "SELECT key, value FROM t7 ORDER BY key";
        self.database.rows(self.run, sql, |row| {
            let (key, value): (Option<Vec<u8>>, Option<Vec<u8>>) =
                (row.read("key"), row.read("value"));
            let (Some(key), Some(value)) = (key, value) else {
                return Ok(());
            };
            match (place(&key), Stored::read(&value)) {
                (Some(place), Some(stored)) => self.message(place, stored),
                _ => Ok(()),
            }
        })
    }

    fn message(&self, (peer, time, id): (i64, i32, i32), stored: Stored) -> Result<()> {
        let mut media = stored.media;
        for reference in &stored.referenced {
            media.extend(self.referenced(*reference)?);
        }
        let time = TimeConversion::Unix.read(i64::from(time));
        // The author can be a channel the account writes for.
        let outgoing = !stored.incoming;
        let chat = self.peers.name(peer);
        let source = self
            .database
            .row("t7", None)
            .note(format!("t7 表，消息 {id}"));
        let mut message = Message {
            time: time.clone(),
            sender: stored
                .author
                .filter(|_| !outgoing)
                .map(|author| self.peers.name(author)),
            chat: Some(chat.clone()),
            outgoing: Some(outgoing),
            text: present(Some(stored.text)),
            chat_id: Some(peer.to_string()),
            id: Some(format!("{peer}/{id}")),
            ..Message::default()
        };
        for item in media.iter().filter_map(Dictionary::of) {
            let content = Content::of(item);
            message.kind = content.kind.map(str::to_owned);
            message.position = position(item.float("la"), item.float("lo"), None);
            message.text = message.text.or(content.text);
            if message.attachment.is_none() {
                message.attachment = self.file(&content.files)?;
            }
            // A phone call is an action; its reason says how it ended.
            if content.kind == Some("call") {
                let call = Call {
                    time: time.clone(),
                    party: Some(chat.clone()),
                    direction: Some(direction(outgoing).to_owned()),
                    duration: item.float("d").or_else(|| Some(item.int("d")? as f64)),
                    outcome: item.int("dr").and_then(|reason| {
                        let outcomes = ["missed", "ended", "ended", "rejected"];
                        let reason = usize::try_from(reason).ok()?;
                        outcomes.get(reason).map(|outcome| (*outcome).to_owned())
                    }),
                    video: item.flag("vc"),
                };
                self.run.record(&call).source(source.clone()).emit()?;
            }
        }
        self.run.record(&message).source(source).emit()
    }

    /// A media object messages share.
    fn referenced(&self, (namespace, id): (i32, i64)) -> Result<Option<Value>> {
        let mut key = namespace.to_be_bytes().to_vec();
        key.extend(id.to_be_bytes());
        let sql = "SELECT value FROM t6 WHERE key = ?";
        let rows = self.database.sqlite().query(sql, (Value::Binary(key),))?;
        for row in rows {
            let entry: Vec<u8> = row?.get(0)?;
            // The object itself; otherwise it is in another message.
            let mut reader = Reader(&entry);
            if reader.byte() == Some(0) {
                return Ok(reader.bytes().and_then(object));
            }
        }
        Ok(None)
    }

    fn file(&self, names: &[String]) -> Result<Option<FileLocation>> {
        for name in names {
            let file = self.files.named(&self.media, name)?;
            if file.is_some() {
                return Ok(file);
            }
        }
        Ok(None)
    }
}

/// Conversation, time and number of a message, from its key.
fn place(key: &[u8]) -> Option<(i64, i32, i32)> {
    let int = |start: usize| {
        let bytes = key.get(start..start + 4)?;
        Some(i32::from_be_bytes(bytes.try_into().ok()?))
    };
    let peer = i64::from_be_bytes(key.get(..8)?.try_into().ok()?);
    Some((peer, int(12)?, int(16)?))
}

/// What a media object is.
#[derive(Default)]
struct Content {
    kind: Option<&'static str>,
    text: Option<String>,
    /// Names its file can have, best first.
    files: Vec<String>,
}

impl Content {
    fn of(media: Dictionary<'_>) -> Self {
        let resource = |item: Dictionary<'_>| {
            let item = item.dictionary("r")?;
            let center = item.int("d")?;
            Some(match item.int("f") {
                Some(file) => format!("telegram-cloud-document-{center}-{file}"),
                None => format!(
                    "telegram-cloud-photo-size-{center}-{}-{}",
                    item.int("i")?,
                    item.text("s")?
                ),
            })
        };
        if let Some(action) = media.int("_rawValue") {
            let called = matches!(action, 14 | 22 | 48);
            return Self {
                kind: Some(if called { "call" } else { "event" }),
                text: media.text("title").or_else(|| media.text("text")),
                files: Vec::new(),
            };
        }
        if let Some(kind) = media.text("mt") {
            let previews = media.dictionaries("pr").filter_map(resource);
            let name = media.dictionaries("at").find_map(|it| it.text("fn"));
            return Self {
                kind: Some(match kind.split('/').next() {
                    Some("image") if kind.contains("webp") => "sticker",
                    Some("image") => "image",
                    Some("video") => "video",
                    Some("audio") => "audio",
                    _ => "document",
                }),
                text: name,
                files: resource(media).into_iter().chain(previews).collect(),
            };
        }
        if media.get("la").is_some() && media.get("lo").is_some() {
            return Self {
                kind: Some("location"),
                ..Self::default()
            };
        }
        if let Some(phone) = media.text("pn") {
            let name = joined([media.text("n.f"), media.text("n.l")], " ");
            return Self {
                kind: Some("contact"),
                text: joined([name, Some(phone)], " "),
                files: Vec::new(),
            };
        }
        if let Some(address) = media.text("u") {
            return Self {
                kind: Some("link"),
                text: Some(address),
                files: Vec::new(),
            };
        }
        // Representations from small to large.
        let mut sizes: Vec<String> = media.dictionaries("r").filter_map(resource).collect();
        sizes.reverse();
        Self {
            kind: (!sizes.is_empty()).then_some("image"),
            text: None,
            files: sizes,
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// `value` in the encoding of the database.
    fn encode(value: &Value, bytes: &mut Vec<u8>) {
        let block = |content: &[u8], bytes: &mut Vec<u8>| {
            bytes.extend((content.len() as i32).to_le_bytes());
            bytes.extend(content);
        };
        match value {
            Value::Integer(number) => {
                bytes.push(1);
                bytes.extend(number.as_i64().expect("number").to_le_bytes());
            }
            Value::F64(number) => {
                bytes.push(3);
                bytes.extend(number.to_le_bytes());
            }
            Value::String(text) => {
                bytes.push(4);
                block(text.as_bytes(), bytes);
            }
            Value::Map(_) => {
                bytes.push(5);
                bytes.extend([0; 4]);
                block(&encoded(value), bytes);
            }
            Value::Array(items) => {
                bytes.push(8);
                bytes.extend((items.len() as i32).to_le_bytes());
                for item in items {
                    bytes.extend([0; 4]);
                    block(&encoded(item), bytes);
                }
            }
            _ => bytes.push(11),
        }
    }

    fn encoded(object: &Value) -> Vec<u8> {
        let mut bytes = Vec::new();
        for (name, value) in object.as_map().expect("object") {
            let name = name.as_str().expect("name");
            bytes.push(name.len() as u8);
            bytes.extend(name.as_bytes());
            encode(value, &mut bytes);
        }
        bytes
    }

    /// An object as a table keeps it.
    pub fn stored(object: Value) -> Vec<u8> {
        encoded(&Value::Map(vec![(Value::from("_"), object)]))
    }

    /// A message of `author` with one media object.
    pub fn message(incoming: bool, author: i64, text: &str, media: Option<Value>) -> Vec<u8> {
        let mut bytes = vec![0; 9];
        // A grouping key follows.
        bytes.push(4);
        bytes.extend([7; 8]);
        bytes.extend(i32::from(incoming).wrapping_mul(4).to_le_bytes());
        bytes.extend([0; 4]);
        // Forwarded, with a signature.
        bytes.push(1 | 8);
        bytes.extend([0; 12]);
        bytes.extend(3_i32.to_le_bytes());
        bytes.extend(b"sig");
        bytes.push(1);
        bytes.extend(author.to_le_bytes());
        bytes.extend((text.len() as i32).to_le_bytes());
        bytes.extend(text.as_bytes());
        bytes.extend([0; 4]);
        let media: Vec<Vec<u8>> = media.into_iter().map(stored).collect();
        bytes.extend((media.len() as i32).to_le_bytes());
        for media in media {
            bytes.extend((media.len() as i32).to_le_bytes());
            bytes.extend(media);
        }
        bytes.extend([0; 4]);
        bytes
    }

    #[test]
    fn damaged_values_read_as_nothing() {
        let bytes = message(true, 5, "hello", None);
        let stored = Stored::read(&bytes).expect("message");
        assert_eq!((stored.text.as_str(), stored.author), ("hello", Some(5)));
        for length in 0..bytes.len() - 4 {
            assert!(Stored::read(&bytes[..length]).is_none(), "{length}");
        }
        assert!(object(&[1, b'_', 5, 0]).is_none());
        // A length far past the end.
        assert!(object(&[1, b'_', 8, 0xff, 0xff, 0xff, 0x7f]).is_none());
    }
}
