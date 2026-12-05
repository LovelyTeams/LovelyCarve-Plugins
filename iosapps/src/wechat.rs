//! WeChat. An account has a directory named after the MD5 of its user name
//! (`Documents/<MD5>`), and a conversation a table named after the MD5 of the
//! other side's (`Chat_<MD5>`), spread over several databases.

use std::collections::{BTreeMap, HashMap};

use lovelycarve_ios::{position, present, protobuf, xml, Database, Directories, APPS};
use lovelycarve_plugin::{FileLocation, Geo, Result, Run, SqliteRow, TimeConversion};
use md5::{Digest, Md5};

use crate::records::{Account, Contact, Group, Message};

/// A person, a group or an official account.
#[derive(Default)]
struct Party {
    account: String,
    name: Option<String>,
    /// The name people can be found by.
    alias: Option<String>,
    remark: Option<String>,
    /// The accounts in a group.
    members: Vec<String>,
}

impl Party {
    fn shown(&self) -> &str {
        let name = self.remark.as_deref().or(self.name.as_deref());
        name.unwrap_or(&self.account)
    }

    fn is_group(&self) -> bool {
        self.account.ends_with("chatroom")
    }
}

/// The address book of an account, by the MD5 of user names.
#[derive(Default)]
struct Parties(HashMap<String, Party>);

impl Parties {
    fn read(run: &Run, database: &Database) -> Result<Self> {
        let mut parties = HashMap::new();
        let sql = "SELECT userName, dbContactRemark, dbContactChatRoom FROM Friend";
        database.rows(run, sql, |row| {
            if let Some(party) = party(row) {
                parties.insert(hash(&party.account), party);
            }
            Ok(())
        })?;
        Ok(Self(parties))
    }

    /// The name of an account.
    fn name(&self, account: &str) -> String {
        let party = self.0.get(&hash(account));
        party.map_or(account, Party::shown).to_owned()
    }

    /// An account with its name.
    fn named(&self, account: &str) -> String {
        let name = self.name(account);
        if name == account {
            name
        } else {
            format!("{name} ({account})")
        }
    }
}

fn party(row: &SqliteRow) -> Option<Party> {
    let account = present(row.read("userName"))?;
    let names: Vec<u8> = row.read("dbContactRemark").unwrap_or_default();
    let names = protobuf::Message(&names);
    let room: Vec<u8> = row.read("dbContactChatRoom").unwrap_or_default();
    Some(Party {
        account,
        name: present(names.text(1)),
        alias: present(names.text(2)),
        remark: present(names.text(3)),
        members: members(protobuf::Message(&room)),
    })
}

/// The accounts in a group: a list of them, or the XML that also has the names
/// they use there.
fn members(room: protobuf::Message<'_>) -> Vec<String> {
    let texts = room.fields().filter_map(|(_, field)| match field {
        protobuf::Field::Bytes(bytes) => std::str::from_utf8(bytes).ok(),
        _ => None,
    });
    let mut listed = Vec::new();
    for text in texts {
        let found: Vec<String> = if text.contains("<RoomData") {
            let members = text.split("<Member").skip(1);
            members
                .filter_map(|member| xml::attribute(member, "UserName"))
                .collect()
        } else if text.contains(';') && !text.contains('<') {
            let members = text.split(';').map(str::trim);
            members
                .filter(|member| !member.is_empty())
                .map(str::to_owned)
                .collect()
        } else {
            continue;
        };
        if found.len() > listed.len() {
            listed = found;
        }
    }
    listed
}

fn hash(text: &str) -> String {
    let digest = Md5::digest(text.as_bytes());
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn analyze(run: &Run) -> Result<()> {
    let view = run.require_view()?;
    let mut accounts: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for path in view.find(&[&format!("{APPS}/*/Documents/*/DB/*.sqlite")])? {
        let Some((account, store)) = path.split_once("/DB/") else {
            continue;
        };
        let directory = account.rsplit('/').next().unwrap_or(account);
        if directory.len() == 32 && directory.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            let stores = accounts.entry(account.to_owned()).or_default();
            stores.push(store.to_owned());
        }
    }
    for (account, stores) in &accounts {
        let parties = match Database::open(run, &format!("{account}/DB/WCDB_Contact.sqlite"))? {
            Some(contacts) => {
                let parties = Parties::read(run, &contacts)?;
                address_book(run, &contacts, account, &parties)?;
                parties
            }
            None => Parties::default(),
        };
        let conversations = Conversations {
            run,
            account,
            parties: &parties,
            files: Directories::new(view),
        };
        for store in stores {
            if store == "MM.sqlite" || store.starts_with("message_") {
                conversations.read(store)?;
            }
        }
    }
    Ok(())
}

/// Emits the owner of `account`, their contacts and their groups.
fn address_book(run: &Run, database: &Database, account: &str, parties: &Parties) -> Result<()> {
    let sql = "SELECT rowid AS pk, userName, dbContactRemark, dbContactChatRoom FROM Friend";
    database.rows(run, sql, |row| {
        let Some(party) = party(row) else {
            return Ok(());
        };
        let source = database.row("Friend", row.read("pk"));
        if party.is_group() {
            let group = Group {
                name: party.remark.or(party.name),
                members: party.members.iter().map(|one| parties.named(one)).collect(),
                account: Some(party.account),
                ..Group::default()
            };
            return run.record(&group).source(source).emit();
        }
        if account.ends_with(&hash(&party.account)) {
            let owner = Account {
                name: party.name.clone(),
                username: party.alias.clone(),
                account: Some(party.account.clone()),
                ..Account::default()
            };
            run.record(&owner).source(source.clone()).emit()?;
        }
        let contact = Contact {
            name: party.name,
            remark: party.remark,
            username: party.alias,
            account: Some(party.account),
            ..Contact::default()
        };
        run.record(&contact).source(source).emit()
    })
}

/// The conversations of an account.
struct Conversations<'a> {
    run: &'a Run,
    /// The account's directory.
    account: &'a str,
    parties: &'a Parties,
    files: Directories<'a>,
}

impl Conversations<'_> {
    fn read(&self, store: &str) -> Result<()> {
        let path = format!("{}/DB/{store}", self.account);
        let Some(database) = Database::open(self.run, &path)? else {
            return Ok(());
        };
        let mut tables = Vec::new();
        let sql = "SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name";
        database.rows(self.run, sql, |row| {
            tables.extend(row.read::<String>("name"));
            Ok(())
        })?;
        for table in &tables {
            let Some(chat) = table.strip_prefix("Chat_") else {
                continue;
            };
            let sql = format!(
                "SELECT MesLocalID AS pk, MesSvrID, CreateTime, Des, Type, Message
                 FROM \"{table}\" ORDER BY MesLocalID"
            );
            database.records(self.run, table, &sql, |row| {
                self.message(chat, row).map(Some)
            })?;
        }
        Ok(())
    }

    fn message(&self, chat: &str, row: &SqliteRow) -> Result<Message> {
        let party = self.parties.0.get(chat);
        let outgoing = row.read::<i64>("Des").map(|direction| direction == 0);
        let mut text: String = row.read("Message").unwrap_or_default();
        let mut sender = party.map(Party::shown).map(str::to_owned);
        // What others say in a group starts with their account.
        if outgoing != Some(true) && party.is_none_or(Party::is_group) {
            if let Some((account, said)) = text.split_once(":\n") {
                if !account.contains(char::is_whitespace) {
                    sender = Some(self.parties.name(account));
                    text = said.to_owned();
                }
            }
        }
        let content = Content::of(row.read("Type").unwrap_or_default(), &text);
        Ok(Message {
            time: row.time("CreateTime", TimeConversion::Unix),
            chat: Some(party.map_or(chat, Party::shown).to_owned()),
            sender: sender.filter(|_| outgoing != Some(true) && !content.is_event()),
            outgoing,
            attachment: self.attachment(chat, row.read("pk"), &content)?,
            deleted: content.kind == Some("revoked"),
            text: content.text,
            kind: content.kind.map(str::to_owned),
            position: content.position,
            chat_id: Some(party.map_or(chat, |party| &party.account).to_owned()),
            id: row.read::<String>("MesSvrID").filter(|id| id != "0"),
        })
    }

    /// The file of a message: each kind has a directory, each conversation one
    /// below it, and files are named after the rows.
    fn attachment(
        &self,
        chat: &str,
        row: Option<i64>,
        content: &Content,
    ) -> Result<Option<FileLocation>> {
        let Some(row) = row else {
            return Ok(None);
        };
        let (directory, extensions): (_, &[&str]) = match content.kind {
            Some("image") => ("Img", &["pic_hd", "pic", "pic_thum"]),
            Some("audio") => ("Audio", &["aud"]),
            Some("video") => ("Video", &["mp4", "video_thum"]),
            Some("document") => {
                let directory = format!("{}/OpenData/{chat}", self.account);
                return self.files.named(&directory, &row.to_string());
            }
            _ => return Ok(None),
        };
        let names: Vec<String> = extensions
            .iter()
            .map(|extension| format!("{row}.{extension}"))
            .collect();
        self.files
            .file(&format!("{}/{directory}/{chat}", self.account), &names)
    }
}

/// What a message says.
#[derive(Debug, Default, PartialEq)]
struct Content {
    kind: Option<&'static str>,
    text: Option<String>,
    position: Option<Geo>,
}

impl Content {
    /// Messages other than text are XML.
    fn of(number: i64, message: &str) -> Self {
        let element = |name| xml::element(message, name);
        let attribute = |name| xml::attribute(message, name);
        let (kind, text) = match number {
            1 => (None, Some(message.to_owned())),
            3 => (Some("image"), None),
            34 => (Some("audio"), None),
            43 | 62 => (Some("video"), None),
            47 => (Some("sticker"), None),
            42 => (Some("contact"), attribute("nickname")),
            48 => {
                let coordinate = |name| attribute(name)?.parse().ok();
                return Self {
                    kind: Some("location"),
                    text: attribute("poiname").or_else(|| attribute("label")),
                    position: position(coordinate("x"), coordinate("y"), None),
                };
            }
            49 => return Self::of_app(message),
            50 | 64 => (Some("call"), element("msg")),
            10_000 | 10_002 => {
                let revoked = ["revokemsg", "撤回了一条消息", "recalled a message"]
                    .iter()
                    .any(|text| message.contains(text));
                let text = element("replacemsg").or_else(|| element("plain"));
                let text = text.or_else(|| (!message.starts_with('<')).then(|| message.to_owned()));
                (Some(if revoked { "revoked" } else { "event" }), text)
            }
            _ => (Some("other"), element("title")),
        };
        Self {
            kind,
            text: present(text),
            position: None,
        }
    }

    /// Links, files, payments, quotes and what else other apps can send.
    fn of_app(message: &str) -> Self {
        let element = |name| xml::element(message, name);
        let title = element("title");
        let (kind, text) = match element("type").and_then(|kind| kind.parse::<i64>().ok()) {
            // A quote: its own text is the title.
            Some(57) => (None, title),
            Some(6 | 74) => (Some("document"), title),
            Some(8) => (Some("sticker"), None),
            Some(17) => (Some("location"), title),
            Some(2000) => {
                let memo = element("pay_memo");
                let parts = [element("feedesc").or(title), memo];
                (Some("money"), lovelycarve_ios::joined(parts, " "))
            }
            Some(2001) => (Some("money"), element("sendertitle").or(title)),
            _ => {
                let parts = [title, element("url")];
                (Some("link"), lovelycarve_ios::joined(parts, "\n"))
            }
        };
        Self {
            kind,
            text,
            position: None,
        }
    }

    /// Something that happened in the conversation rather than was said.
    fn is_event(&self) -> bool {
        matches!(self.kind, Some("event" | "revoked"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_of_apps_say_what_they_carry() {
        let app = |kind: i64, inner: &str| {
            let message = format!(
                "<msg><appmsg><title>标题</title><type>{kind}</type>{inner}</appmsg></msg>"
            );
            let content = Content::of(49, &message);
            (content.kind, content.text.unwrap_or_default())
        };
        assert_eq!(
            app(5, "<url>https://example.com/?a=1&amp;b=2</url>"),
            (
                Some("link"),
                "标题\nhttps://example.com/?a=1&b=2".to_owned()
            )
        );
        assert_eq!(app(57, ""), (None, "标题".to_owned()));
        assert_eq!(
            app(
                2000,
                "<wcpayinfo><feedesc><![CDATA[￥100.00]]></feedesc><pay_memo>房租</pay_memo></wcpayinfo>"
            ),
            (Some("money"), "￥100.00 房租".to_owned())
        );
    }

    #[test]
    fn the_members_of_a_group_come_from_either_list() {
        let encode = |field: u8, text: &str| {
            let mut message = vec![(field << 3) | 2, text.len() as u8];
            message.extend_from_slice(text.as_bytes());
            message
        };
        let listed = encode(1, "wxid_a;wxid_b;");
        assert_eq!(members(protobuf::Message(&listed)), ["wxid_a", "wxid_b"]);
        let xml = encode(
            6,
            "<RoomData><Member UserName=\"wxid_c\"/><Member UserName=\"wxid_d\"/></RoomData>",
        );
        assert_eq!(members(protobuf::Message(&xml)), ["wxid_c", "wxid_d"]);
    }
}
