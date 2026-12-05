//! WhatsApp.

use std::collections::HashMap;

use lovelycarve_ios::{position, present, Database, GROUPS};
use lovelycarve_plugin::{Result, Run, TimeConversion};

use crate::records::{direction, rows, Call, Columns, Contact, Group, Message};

/// The names of WhatsApp accounts, which are phone numbers with a domain.
#[derive(Default)]
struct Names(HashMap<String, String>);

impl Names {
    /// The names in the databases beside `database`: those of the address book
    /// before those people gave themselves.
    fn beside(run: &Run, database: &Database) -> Result<Self> {
        let mut names = HashMap::new();
        for (file, sql) in [
            (
                "ContactsV2.sqlite",
                "SELECT ZWHATSAPPID AS account, ZFULLNAME AS name FROM ZWAADDRESSBOOKCONTACT",
            ),
            (
                "ChatStorage.sqlite",
                "SELECT ZJID AS account, ZPUSHNAME AS name FROM ZWAPROFILEPUSHNAME",
            ),
        ] {
            let path = format!("{}/{file}", database.directory());
            let Some(database) = Database::open(run, &path)? else {
                continue;
            };
            database.rows(run, sql, |row| {
                if let (Some(account), Some(name)) =
                    (row.read("account"), present(row.read("name")))
                {
                    names.entry(account).or_insert(name);
                }
                Ok(())
            })?;
        }
        Ok(Self(names))
    }

    /// An account by name and number.
    fn named(&self, account: &str) -> String {
        let number = number(account);
        match self.0.get(account) {
            Some(name) => format!("{name} ({number})"),
            None => number,
        }
    }
}

/// The phone number of a person's account; groups and channels have none.
fn number(account: &str) -> String {
    match account.split_once('@') {
        Some((digits, "s.whatsapp.net")) => format!("+{digits}"),
        _ => account.to_owned(),
    }
}

pub fn analyze(run: &Run) -> Result<()> {
    messages(run)?;
    contacts(run)?;
    groups(run)?;
    calls(run)
}

fn messages(run: &Run) -> Result<()> {
    for database in Database::open_all(run, &[&format!("{GROUPS}/*/ChatStorage.sqlite")])? {
        let names = Names::beside(run, &database)?;
        let view = run.require_view()?;
        let sql =
            "SELECT m.Z_PK AS pk, m.ZSTANZAID, m.ZMESSAGEDATE, m.ZISFROMME, m.ZFROMJID, m.ZTEXT,
                          m.ZMESSAGETYPE, c.ZPARTNERNAME, c.ZCONTACTJID, g.ZMEMBERJID,
                          i.ZMEDIALOCALPATH, i.ZTITLE, i.ZVCARDNAME, i.ZLATITUDE, i.ZLONGITUDE
                   FROM ZWAMESSAGE m
                   LEFT JOIN ZWACHATSESSION c ON c.Z_PK = m.ZCHATSESSION
                   LEFT JOIN ZWAGROUPMEMBER g ON g.Z_PK = m.ZGROUPMEMBER
                   LEFT JOIN ZWAMEDIAITEM i ON i.Z_PK = m.ZMEDIAITEM
                   ORDER BY m.Z_PK";
        database.rows(run, sql, |row| {
            let outgoing = row.read::<bool>("ZISFROMME");
            let kind = kind(row.read("ZMESSAGETYPE"));
            let account = row
                .read::<String>("ZMEMBERJID")
                .or_else(|| row.read("ZFROMJID"));
            let attachment = match present(row.read("ZMEDIALOCALPATH")) {
                Some(path) => {
                    let path = path.trim_start_matches('/');
                    view.file(&format!("{}/Message/{path}", database.directory()))?
                }
                None => None,
            };
            // Other kinds of media keep their dimensions in these columns.
            let place = kind == Some("location");
            let coordinate = |column| row.read(column).filter(|_| place);
            run.record(&Message {
                time: row.time("ZMESSAGEDATE", TimeConversion::MacAbsolute),
                chat: present(row.read("ZPARTNERNAME")).or_else(|| row.read("ZCONTACTJID")),
                sender: account
                    .filter(|_| outgoing != Some(true))
                    .map(|account| names.named(&account)),
                outgoing,
                text: present(row.read("ZTEXT"))
                    .or_else(|| present(row.read("ZTITLE")))
                    .or_else(|| {
                        present(row.read("ZVCARDNAME")).filter(|_| kind == Some("contact"))
                    }),
                attachment,
                kind: kind.map(str::to_owned),
                position: position(coordinate("ZLATITUDE"), coordinate("ZLONGITUDE"), None),
                deleted: kind == Some("revoked"),
                chat_id: row.read("ZCONTACTJID"),
                id: row.read("ZSTANZAID"),
            })
            .source(database.row("ZWAMESSAGE", row.read("pk")))
            .emit()
        })?;
    }
    Ok(())
}

/// What a message is besides text.
fn kind(number: Option<i64>) -> Option<&'static str> {
    Some(match number? {
        0 => return None,
        1 => "image",
        2 => "video",
        3 => "audio",
        4 => "contact",
        5 => "location",
        6 | 10 => "event",
        7 => "link",
        8 => "document",
        11 => "image",
        14 => "revoked",
        15 => "sticker",
        _ => "other",
    })
}

fn contacts(run: &Run) -> Result<()> {
    for database in Database::open_all(run, &[&format!("{GROUPS}/*/ContactsV2.sqlite")])? {
        let sql =
            "SELECT Z_PK AS pk, ZFULLNAME AS name, ZPHONENUMBER AS phone, ZABOUTTEXT AS about,
                          ZABOUTTIMESTAMP AS time, ZWHATSAPPID AS account
                   FROM ZWAADDRESSBOOKCONTACT ORDER BY Z_PK";
        rows::<Contact>(
            run,
            &database,
            "ZWAADDRESSBOOKCONTACT",
            TimeConversion::MacAbsolute,
            sql,
        )?;
    }
    Ok(())
}

fn groups(run: &Run) -> Result<()> {
    for database in Database::open_all(run, &[&format!("{GROUPS}/*/ChatStorage.sqlite")])? {
        let names = Names::beside(run, &database)?;
        let mut members: HashMap<i64, Vec<String>> = HashMap::new();
        let sql = "SELECT ZCHATSESSION AS chat, ZMEMBERJID FROM ZWAGROUPMEMBER
                   WHERE ZMEMBERJID IS NOT NULL ORDER BY Z_PK";
        database.rows(run, sql, |row| {
            if let (Some(chat), Some(account)) =
                (row.read("chat"), row.read::<String>("ZMEMBERJID"))
            {
                members.entry(chat).or_default().push(names.named(&account));
            }
            Ok(())
        })?;
        let sql = "SELECT c.Z_PK AS pk, c.ZPARTNERNAME AS name, c.ZCONTACTJID AS account,
                          i.ZCREATIONDATE AS time, coalesce(i.ZCREATORJID, i.ZOWNERJID) AS owner
                   FROM ZWACHATSESSION c LEFT JOIN ZWAGROUPINFO i ON i.Z_PK = c.ZGROUPINFO
                   WHERE c.ZCONTACTJID LIKE '%@g.us' ORDER BY c.Z_PK";
        database.records(run, "ZWACHATSESSION", sql, |row| {
            let mut group = Group::of(row, TimeConversion::MacAbsolute);
            group.owner = group.owner.map(|account| names.named(&account));
            let chat = row.read::<i64>("pk").unwrap_or_default();
            group.members = members.remove(&chat).unwrap_or_default();
            Ok(Some(group))
        })?;
    }
    Ok(())
}

fn calls(run: &Run) -> Result<()> {
    for database in Database::open_all(run, &[&format!("{GROUPS}/*/CallHistory.sqlite")])? {
        if !database.has_table("ZWACDCALLEVENT")? {
            continue;
        }
        let names = Names::beside(run, &database)?;
        // Calls and participants belong to the event they were combined into.
        let mut participants: HashMap<i64, Vec<String>> = HashMap::new();
        let sql = "SELECT Z1PARTICIPANTS AS event, ZJIDSTRING FROM ZWACDCALLEVENTPARTICIPANT ORDER BY Z_PK";
        database.rows(run, sql, |row| {
            if let (Some(event), Some(account)) =
                (row.read("event"), row.read::<String>("ZJIDSTRING"))
            {
                participants.entry(event).or_default().push(account);
            }
            Ok(())
        })?;
        let sql = "SELECT e.Z_PK AS pk, e.ZDATE, e.ZDURATION, e.ZOUTCOME, e.Z1CALLEVENTS AS event,
                          e.ZGROUPCALLCREATORUSERJIDSTRING AS creator, a.ZINCOMING, a.ZVIDEO
                   FROM ZWACDCALLEVENT e
                   LEFT JOIN ZWAAGGREGATECALLEVENT a ON a.Z_PK = e.Z1CALLEVENTS ORDER BY e.Z_PK";
        database.rows(run, sql, |row| {
            let others = row
                .read::<i64>("event")
                .and_then(|event| participants.get(&event));
            let creator: Option<String> = row.read("creator");
            // Earlier versions only say who started the call.
            let incoming = row
                .read::<bool>("ZINCOMING")
                .or_else(|| Some(others?.contains(creator.as_ref()?)));
            run.record(&Call {
                time: row.time("ZDATE", TimeConversion::MacAbsolute),
                party: others.map(|others| {
                    let others: Vec<String> =
                        others.iter().map(|account| names.named(account)).collect();
                    others.join(", ")
                }),
                direction: incoming.map(|incoming| direction(!incoming).to_owned()),
                duration: row.read("ZDURATION"),
                outcome: match row.read::<i64>("ZOUTCOME") {
                    Some(0) => Some("ended".to_owned()),
                    Some(1) => Some("missed".to_owned()),
                    Some(4) => Some("rejected".to_owned()),
                    _ => None,
                },
                video: row.read("ZVIDEO"),
            })
            .source(database.row("ZWACDCALLEVENT", row.read("pk")))
            .emit()
        })?;
    }
    Ok(())
}
