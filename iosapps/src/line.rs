//! LINE. Each account has a private store with its databases and attachments.

use std::collections::HashMap;

use lovelycarve_ios::{decoded, files_below, present, Database, Dictionary, APPS, GROUPS};
use lovelycarve_plugin::{Result, Run, TimeConversion};

use crate::records::{direction, rows, Call, Columns, Contact, Message};

const STORE: &str = "Library/Application Support/PrivateStore/*/Messages/Line.sqlite";

pub fn analyze(run: &Run) -> Result<()> {
    let view = run.require_view()?;
    let patterns = [APPS, GROUPS].map(|containers| format!("{containers}/*/{STORE}"));
    for database in Database::open_all(run, &patterns.each_ref().map(String::as_str))? {
        let store = database.path().trim_end_matches("/Messages/Line.sqlite");
        // Files are named after their messages.
        let mut attachments = HashMap::new();
        for path in files_below(view, &format!("{store}/Message Attachments"))? {
            let name = path.rsplit('/').next().unwrap_or(&path);
            let stem = name.split('.').next().unwrap_or(name).to_owned();
            attachments.entry(stem).or_insert(path);
        }
        let sql = "SELECT m.Z_PK AS pk, m.ZID AS id, m.ZTIMESTAMP AS time, m.ZTEXT AS text,
                          m.ZSENDER IS NULL AS outgoing, s.ZNAME AS sender, c.ZMID AS chat_id,
                          coalesce(u.name, g.ZNAME) AS chat,
                          m.ZLATITUDE AS latitude, m.ZLONGITUDE AS longitude,
                          CASE m.ZCONTENTTYPE
                              WHEN 1 THEN 'image' WHEN 2 THEN 'video' WHEN 3 THEN 'audio'
                              WHEN 6 THEN 'call' WHEN 7 THEN 'sticker' WHEN 12 THEN 'link'
                              WHEN 13 THEN 'contact' WHEN 14 THEN 'document'
                              WHEN 15 THEN 'location' WHEN 18 THEN 'event' END AS kind,
                          m.ZCONTENTMETADATA AS metadata
                   FROM ZMESSAGE m
                   LEFT JOIN ZUSER s ON s.Z_PK = m.ZSENDER
                   LEFT JOIN ZCHAT c ON c.Z_PK = m.ZCHAT
                   LEFT JOIN (SELECT ZMID AS mid, max(ZNAME) AS name FROM ZUSER GROUP BY ZMID) u
                       ON u.mid = c.ZMID
                   LEFT JOIN ZGROUP g ON g.ZID = c.ZMID
                   ORDER BY m.Z_PK";
        database.records(run, "ZMESSAGE", sql, |row| {
            let mut message = Message::of(row, TimeConversion::UnixMs);
            let file = message.id.as_ref().and_then(|id| attachments.get(id));
            if let Some(path) = file {
                message.attachment = view.file(path)?;
            }
            if message.kind.as_deref() == Some("call") {
                let metadata: Option<Vec<u8>> = row.read("metadata");
                let metadata = metadata.and_then(|metadata| decoded(&metadata));
                let duration = metadata.as_ref().and_then(Dictionary::of);
                let duration = duration.and_then(|metadata| metadata.text("DURATION"));
                let call = Call {
                    time: message.time.clone(),
                    party: message.chat.clone(),
                    direction: message.outgoing.map(|out| direction(out).to_owned()),
                    duration: duration
                        .and_then(|milliseconds| milliseconds.parse::<f64>().ok())
                        .map(|milliseconds| milliseconds / 1000.0),
                    ..Call::default()
                };
                run.record(&call)
                    .source(database.row("ZMESSAGE", row.read("pk")))
                    .emit()?;
            }
            Ok(Some(message))
        })?;
        let sql = "SELECT Z_PK AS pk, ZNAME AS name, ZCUSTOMNAME AS remark, ZMID AS account,
                          ZSTATUSMESSAGE AS about, ZISBLOCKED AS blocked
                   FROM ZUSER ORDER BY Z_PK";
        rows::<Contact>(run, &database, "ZUSER", TimeConversion::MacAbsolute, sql)?;
        let Some(synced) =
            Database::open(run, &format!("{store}/Contacts Syncing/Contacts.sqlite"))?
        else {
            continue;
        };
        let sql = "SELECT Z_PK AS pk, ZNAME AS name, ZPHONENUMBER AS phone, ZMID AS account,
                          ZCREATEDAT AS time
                   FROM ZMANAGEDCNCONTACT ORDER BY Z_PK";
        synced.records(run, "ZMANAGEDCNCONTACT", sql, |row| {
            let contact = Contact::of(row, TimeConversion::MacAbsolute);
            // People who are not on LINE have no account.
            Ok(present(contact.name.clone()).map(|_| contact))
        })?;
    }
    Ok(())
}
