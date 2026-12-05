//! What messages leave besides themselves: drafts, the numbers of deleted ones and
//! the addresses the device asked about.

use lovelycarve_ios::{decoded, present, property_list, Database, Dictionary, HOME};
use lovelycarve_plugin::{Record, Result, Run, TimeConversion, Timestamp};

use crate::messages::time;

#[derive(Record)]
#[record(
    id = "ios.draft",
    label = "短信草稿",
    title = "{text}",
    icon = "icons/draft.svg"
)]
pub struct Draft {
    #[field(label = "会话", key)]
    chat: String,
    #[field(label = "内容")]
    text: String,
    #[field(label = "保存时间", timeline = "modified")]
    saved: Option<Timestamp>,
}

pub fn drafts(run: &Run) -> Result<()> {
    let directory = format!("{HOME}/Library/SMS/Drafts");
    let view = run.require_view()?;
    for chat in view.list_or_empty(&directory)? {
        let place = format!("{directory}/{}", chat.name);
        for file in view.list_or_empty(&place)? {
            if file.name != "composition.plist" {
                continue;
            }
            let Some(list) = property_list(run, &format!("{place}/{}", file.name))? else {
                continue;
            };
            // An archived attributed string.
            let text = Dictionary::of(list.value())
                .and_then(|draft| decoded(draft.get("text")?.as_slice()?));
            let text = text.as_ref().and_then(|text| match Dictionary::of(text) {
                Some(text) => text.text("NSString"),
                None => text.as_str().map(str::to_owned),
            });
            let Some(text) = present(text) else {
                continue;
            };
            let draft = Draft {
                chat: chat.name.clone(),
                text,
                saved: file
                    .timestamps
                    .modified
                    .as_deref()
                    .and_then(Timestamp::parse),
            };
            run.record(&draft).source(list.source().clone()).emit()?;
        }
    }
    Ok(())
}

#[derive(Record)]
#[record(
    id = "ios.message_gap",
    label = "缺失的短信编号",
    title = "{first} – {last}",
    icon = "icons/message_gap.svg"
)]
pub struct Gap {
    #[field(label = "起始编号", key)]
    first: i64,
    #[field(label = "结束编号", key)]
    last: i64,
    #[field(label = "条数")]
    count: i64,
    #[field(label = "前一条短信", timeline = "message")]
    after: Option<Timestamp>,
    #[field(label = "后一条短信")]
    before: Option<Timestamp>,
}

/// Messages are numbered once and for all: a number that is not there was deleted.
pub fn gaps(run: &Run) -> Result<()> {
    let Some(database) = Database::open(run, &format!("{HOME}/Library/SMS/sms.db"))? else {
        return Ok(());
    };
    let sql = "SELECT previous + 1 AS first, id - 1 AS last, earlier, date
               FROM (SELECT ROWID AS id, date, lag(ROWID) OVER (ORDER BY ROWID) AS previous,
                            lag(date) OVER (ORDER BY ROWID) AS earlier FROM message)
               WHERE id > previous + 1
               UNION ALL
               SELECT m.id + 1, s.seq, m.date, NULL
               FROM (SELECT max(ROWID) AS id, date FROM message) m
               JOIN sqlite_sequence s ON s.name = 'message' AND s.seq > m.id
               ORDER BY first";
    database.rows(run, sql, |row| {
        let (Some(first), Some(last)) = (row.read::<i64>("first"), row.read::<i64>("last")) else {
            return Ok(());
        };
        let gap = Gap {
            first,
            last,
            count: last - first + 1,
            after: time(row, "earlier"),
            before: time(row, "date"),
        };
        run.record(&gap)
            .source(database.row("message", None))
            .emit()
    })
}

#[derive(Record)]
#[record(
    id = "ios.address_lookup",
    label = "查询过的地址",
    title = "{address}",
    icon = "icons/address_lookup.svg",
    group = "service"
)]
pub struct Lookup {
    #[field(label = "地址", key)]
    address: String,
    #[field(label = "服务", key)]
    service: String,
    #[field(label = "查询时间", timeline = "searched")]
    time: Option<Timestamp>,
    #[field(label = "结果代码")]
    status: Option<i64>,
}

/// Before a message or a call, the device asks whether an address has the service.
pub fn lookups(run: &Run) -> Result<()> {
    for path in [
        "Library/IdentityServices/idstatuscache.plist",
        "Library/Preferences/com.apple.identityservices.idstatuscache.plist",
    ] {
        let Some(list) = property_list(run, &format!("{HOME}/{path}"))? else {
            continue;
        };
        let services = Dictionary::of(list.value()).into_iter();
        for (service, addresses) in services.flat_map(Dictionary::entries) {
            let addresses = Dictionary::of(addresses).into_iter();
            for (address, found) in addresses.flat_map(Dictionary::entries) {
                let Some(found) = Dictionary::of(found) else {
                    continue;
                };
                let lookup = Lookup {
                    // `tel:` or `mailto:` comes first.
                    address: address
                        .split_once(':')
                        .map_or(address, |(_, address)| address)
                        .to_owned(),
                    service: service.to_owned(),
                    time: found
                        .float("LookupDate")
                        .and_then(|time| TimeConversion::MacAbsolute.read(time)),
                    status: found.int("IDStatus"),
                };
                run.record(&lookup).source(list.source().clone()).emit()?;
            }
        }
    }
    Ok(())
}
