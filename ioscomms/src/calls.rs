//! Calls, voicemail and blocked callers.

use std::collections::HashMap;

use lovelycarve_ios::{decoded, present, property_list, unreadable, Database, Dictionary, HOME};
use lovelycarve_plugin::{FileLocation, Record, Result, Run, TimeConversion, Timestamp};

use crate::people::People;

#[derive(Default, Record)]
#[record(
    id = "ios.call",
    label = "通话记录",
    title = "{party}",
    icon = "icons/call.svg",
    group = "kind",
    call(
        party = "party",
        time = "time",
        duration = "duration",
        direction = "direction"
    )
)]
pub struct Call {
    #[field(label = "时间", timeline = "call", key)]
    time: Option<Timestamp>,
    #[field(label = "对方号码", key)]
    party: Option<String>,
    #[field(label = "联系人")]
    name: Option<String>,
    #[field(label = "方向", kind = "enum", choices = "incoming=呼入,outgoing=呼出")]
    direction: Option<&'static str>,
    #[field(label = "已接听")]
    answered: Option<bool>,
    #[field(label = "时长", kind = "duration")]
    duration: Option<f64>,
    #[field(
        label = "类型",
        kind = "enum",
        choices = "phone=电话,facetime_video=FaceTime 视频,facetime_audio=FaceTime 音频,app=应用通话"
    )]
    kind: Option<&'static str>,
    #[field(label = "参与者")]
    participants: Vec<String>,
    #[field(label = "应用", hidden)]
    service: Option<String>,
    #[field(label = "国家或地区", hidden)]
    country: Option<String>,
    #[field(label = "归属地", hidden)]
    place: Option<String>,
}

pub fn calls(run: &Run) -> Result<()> {
    let people = People::load(run)?;
    let mut current = false;
    for name in ["CallHistory.storedata", "CallHistoryTemp.storedata"] {
        let path = format!("{HOME}/Library/CallHistoryDB/{name}");
        if let Some(database) = Database::open(run, &path)? {
            current = true;
            history(run, &database, &people)?;
        }
    }
    if !current {
        // iOS 7 and earlier.
        for path in [
            format!("{HOME}/Library/CallHistoryDB/call_history.db"),
            "private/var/wireless/Library/CallHistory/call_history.db".to_owned(),
        ] {
            if let Some(database) = Database::open(run, &path)? {
                early_history(run, &database, &people)?;
            }
        }
    }
    pending(run, &people)
}

const MAX_PENDING: u64 = 64 << 20;

/// Calls that wait to be written to the database: for each the length of an archive
/// and the archive, which holds another.
fn pending(run: &Run, people: &People) -> Result<()> {
    let path = format!("{HOME}/Library/CallHistoryTransactions/transactions.log");
    let Some(file) = run.require_view()?.open(&path)? else {
        return Ok(());
    };
    let bytes = match file.read_all(MAX_PENDING) {
        Ok(bytes) => bytes,
        Err(error) => return unreadable(run, &path, error),
    };
    let mut rest = bytes.as_slice();
    while let Some((length, after)) = rest.split_first_chunk() {
        let length = u32::from_le_bytes(*length) as usize;
        let Some((archive, after)) = after.split_at_checked(length) else {
            break;
        };
        let offset = bytes.len() - rest.len() + 4;
        rest = after;
        let call = decoded(archive)
            .as_ref()
            .and_then(Dictionary::of)
            .and_then(|archive| decoded(archive.get("record")?.as_slice()?));
        let Some(call) = call.as_ref().and_then(Dictionary::of) else {
            continue;
        };
        let party = call
            .dictionaries("remoteParticipantHandles")
            .find_map(|handle| present(handle.text("value")));
        run.record(&Call {
            time: call.time("date"),
            name: name(people, party.as_deref()),
            party: party.or_else(|| present(call.text("callerId"))),
            direction: match call.int("callStatus") {
                Some(1) => Some("incoming"),
                Some(2) => Some("outgoing"),
                _ => None,
            },
            duration: call.float("duration"),
            ..Call::default()
        })
        .from(&file)
        .at(offset as u64, length as u64)
        .emit()?;
    }
    Ok(())
}

fn history(run: &Run, database: &Database, people: &People) -> Result<()> {
    let participants = participants(run, database)?;
    let sql = "SELECT Z_PK, ZDATE, ZADDRESS, ZORIGINATED, ZANSWERED, ZDURATION, ZCALLTYPE,
                      ZSERVICE_PROVIDER, ZISO_COUNTRY_CODE, ZLOCATION
               FROM ZCALLRECORD ORDER BY ZDATE, Z_PK";
    database.rows(run, sql, |row| {
        let id = row.read::<i64>("Z_PK");
        let party = present(row.read("ZADDRESS"));
        let others = id.and_then(|id| participants.get(&id));
        let outgoing = row.read::<bool>("ZORIGINATED");
        run.record(&Call {
            time: row.time("ZDATE", TimeConversion::MacAbsolute),
            name: name(people, party.as_deref()),
            party,
            direction: direction(outgoing),
            // Outgoing calls never set it.
            answered: row.read("ZANSWERED").filter(|_| outgoing == Some(false)),
            duration: row.read("ZDURATION"),
            kind: match row.read::<i64>("ZCALLTYPE") {
                Some(0) => Some("app"),
                Some(1) => Some("phone"),
                Some(8) => Some("facetime_video"),
                Some(16) => Some("facetime_audio"),
                _ => None,
            },
            participants: others
                .into_iter()
                .flatten()
                .map(|handle| people.named(handle.clone()))
                .collect(),
            service: row.read("ZSERVICE_PROVIDER"),
            country: row
                .read::<String>("ZISO_COUNTRY_CODE")
                .map(|code| code.to_uppercase()),
            place: row.read("ZLOCATION"),
        })
        .source(database.row("ZCALLRECORD", id))
        .emit()
    })
}

/// The handles of each call with several participants.
fn participants(run: &Run, database: &Database) -> Result<HashMap<i64, Vec<String>>> {
    let mut participants: HashMap<i64, Vec<String>> = HashMap::new();
    let Some([table, call, handle]) =
        database.relation("REMOTEPARTICIPANTCALLS", "REMOTEPARTICIPANTHANDLES")?
    else {
        return Ok(participants);
    };
    let sql = format!(
        "SELECT j.{call} AS call, coalesce(h.ZNORMALIZEDVALUE, h.ZVALUE) AS handle
         FROM {table} j JOIN ZHANDLE h ON h.Z_PK = j.{handle}
         WHERE j.{call} IN (SELECT {call} FROM {table} GROUP BY 1 HAVING count(*) > 1)"
    );
    database.rows(run, &sql, |row| {
        if let (Some(call), Some(handle)) = (row.read("call"), row.read("handle")) {
            participants.entry(call).or_default().push(handle);
        }
        Ok(())
    })?;
    Ok(participants)
}

fn early_history(run: &Run, database: &Database, people: &People) -> Result<()> {
    let sql = "SELECT ROWID AS id, address, date, duration, flags FROM call ORDER BY date, ROWID";
    database.rows(run, sql, |row| {
        let party = present(row.read("address"));
        let flags = row.read::<i64>("flags").unwrap_or_default();
        run.record(&Call {
            time: row.time("date", TimeConversion::Unix),
            name: name(people, party.as_deref()),
            party,
            direction: direction(Some(flags & 1 != 0)),
            duration: row.read("duration"),
            kind: Some(if flags & 16 != 0 {
                "facetime_video"
            } else {
                "phone"
            }),
            ..Call::default()
        })
        .source(database.row("call", row.read("id")))
        .emit()
    })
}

fn name(people: &People, party: Option<&str>) -> Option<String> {
    people.name(party?).map(str::to_owned)
}

fn direction(outgoing: Option<bool>) -> Option<&'static str> {
    Some(if outgoing? { "outgoing" } else { "incoming" })
}

#[derive(Record)]
#[record(
    id = "ios.voicemail",
    label = "语音信箱",
    title = "{sender}",
    icon = "icons/voicemail.svg",
    deleted = "deleted",
    media(field = "audio", caption = "transcript")
)]
pub struct Voicemail {
    #[field(label = "时间", timeline = "received", key)]
    time: Option<Timestamp>,
    #[field(label = "来电号码", key)]
    sender: Option<String>,
    #[field(label = "联系人")]
    name: Option<String>,
    #[field(label = "时长", kind = "duration")]
    duration: Option<f64>,
    #[field(label = "录音")]
    audio: Option<FileLocation>,
    #[field(label = "转写文字")]
    transcript: Option<String>,
    #[field(label = "本机号码", hidden)]
    receiver: Option<String>,
    #[field(label = "删除时间", hidden, timeline = "deleted")]
    removed: Option<Timestamp>,
    #[field(label = "已删除", hidden)]
    deleted: bool,
}

pub fn voicemail(run: &Run) -> Result<()> {
    let directory = format!("{HOME}/Library/Voicemail");
    let Some(database) = Database::open(run, &format!("{directory}/voicemail.db"))? else {
        return Ok(());
    };
    let people = People::load(run)?;
    let sql = "SELECT ROWID AS id, date, sender, callback_num, receiver, duration, trashed_date
               FROM voicemail ORDER BY date, ROWID";
    database.rows(run, sql, |row| {
        let Some(id) = row.read::<i64>("id") else {
            return Ok(());
        };
        let transcript = property_list(run, &format!("{directory}/{id}.transcript"))?;
        let transcript = transcript
            .as_ref()
            .and_then(|plist| Dictionary::of(plist.value()))
            .and_then(|transcript| transcript.text("transcriptionString"));
        let sender = present(row.read("sender")).or_else(|| present(row.read("callback_num")));
        let removed = row.time("trashed_date", TimeConversion::MacAbsolute);
        run.record(&Voicemail {
            time: row.time("date", TimeConversion::Unix),
            name: name(&people, sender.as_deref()),
            sender,
            duration: row.read("duration"),
            audio: run.require_view()?.file(&format!("{directory}/{id}.amr"))?,
            transcript,
            receiver: row.read("receiver"),
            deleted: removed.is_some(),
            removed,
        })
        .source(database.row("voicemail", Some(id)))
        .emit()
    })
}

#[derive(Record)]
#[record(
    id = "ios.blocked",
    label = "屏蔽的联系人",
    title = "{handle}",
    icon = "icons/blocked.svg"
)]
pub struct Blocked {
    #[field(label = "号码或地址", key)]
    handle: String,
    #[field(label = "联系人")]
    name: Option<String>,
    #[field(label = "国家或地区")]
    country: Option<String>,
}

pub fn blocked(run: &Run) -> Result<()> {
    let path = format!("{HOME}/Library/Preferences/com.apple.cmfsyncagent.plist");
    let Some(plist) = property_list(run, &path)? else {
        return Ok(());
    };
    let Some(list) = Dictionary::of(plist.value())
        .and_then(|root| root.dictionary("__kCMFBlockListStoreTopLevelKey"))
    else {
        return Ok(());
    };
    let people = People::load(run)?;
    for item in list.dictionaries("__kCMFBlockListStoreArrayKey") {
        let handle = item
            .text("__kCMFItemPhoneNumberUnformattedKey")
            .or_else(|| item.text("__kCMFItemEmailUnformattedKey"));
        let Some(handle) = handle else {
            continue;
        };
        run.record(&Blocked {
            name: name(&people, Some(&handle)),
            handle,
            country: item
                .text("__kCMFItemPhoneNumberCountryCodeKey")
                .map(|code| code.to_uppercase()),
        })
        .source(plist.source().clone())
        .emit()?;
    }
    Ok(())
}
