//! Messengers that encrypt their database with a key from the keychain. They can
//! be read when the extraction has a dump of it.

use std::collections::HashMap;

use lovelycarve_ios::{decoded, present, Database, Dictionary, Keychain, GROUPS};
use lovelycarve_plugin::{Result, Run, SqliteKey, TimeConversion::Unix};

use crate::records::{rows, Columns, Contact, Group, Message};

/// The databases at `pattern`, opened with what `key` finds in the keychain.
fn open(
    run: &Run,
    pattern: &str,
    key: impl Fn(&Keychain) -> Option<SqliteKey>,
) -> Result<Vec<Database>> {
    let paths = run.require_view()?.find(&[pattern])?;
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let key = Keychain::read(run)?.as_ref().and_then(key);
    if key.is_none() {
        for path in paths {
            let message = format!("{path}：数据库已加密，检材中没有它的密钥");
            run.warn("DATABASE_ENCRYPTED", message)?;
        }
        return Ok(Vec::new());
    }
    let mut databases = Vec::new();
    for path in paths {
        databases.extend(Database::open_with(run, &path, key.clone())?);
    }
    Ok(databases)
}

/// A key and its salt, as Signal and its relatives keep them.
fn key_specification(keychain: &Keychain, group: &str) -> Option<SqliteKey> {
    let secret = keychain.secret(group, "GRDBDatabaseCipherKeySpec")?;
    Some(SqliteKey {
        raw_key: Some(secret.iter().map(|byte| format!("{byte:02x}")).collect()),
        ..SqliteKey::default()
    })
}

pub fn signal(run: &Run) -> Result<()> {
    let pattern = format!("{GROUPS}/*/grdb*/signal.sqlite");
    let key = |keychain: &Keychain| key_specification(keychain, "org.whispersystems.signal");
    for database in open(run, &pattern, key)? {
        let view = run.require_view()?;
        let container = database.directory().rsplit_once('/');
        let container = container.map_or("", |(container, _)| container);
        // Names of the threads: groups keep theirs in an archived model.
        let name =
            "nullif(trim(coalesce(p.profileName, '') || ' ' || coalesce(p.familyName, '')), '')";
        let mut threads = HashMap::new();
        let sql = format!(
            "SELECT t.id AS pk, t.uniqueId, t.groupModel, t.creationDate AS time,
                    coalesce({name}, t.contactPhoneNumber, t.contactUUID) AS name
             FROM model_TSThread t
             LEFT JOIN model_OWSUserProfile p ON p.recipientUUID = t.contactUUID ORDER BY t.id"
        );
        database.records(run, "model_TSThread", &sql, |row| {
            let Some(thread) = row.read::<String>("uniqueId") else {
                return Ok(None);
            };
            let model: Option<Vec<u8>> = row.read("groupModel");
            let Some(model) = model.and_then(|model| decoded(&model)) else {
                threads.insert(thread, row.read::<String>("name"));
                return Ok(None);
            };
            let model = Dictionary::of(&model);
            let name = present(model.and_then(|model| model.text("groupName")));
            threads.insert(thread.clone(), name.clone());
            Ok(Some(Group {
                name,
                account: Some(thread),
                ..Group::of(row, Unix)
            }))
        })?;
        let sql = format!(
            "SELECT m.id AS pk, m.uniqueId AS id, m.timestamp AS time, m.body AS text,
                    m.recordType = 21 AS outgoing, m.uniqueThreadId AS chat_id,
                    CASE m.recordType WHEN 19
                        THEN coalesce({name}, m.authorPhoneNumber, m.authorUUID) END AS sender,
                    CASE WHEN m.recordType NOT IN (19, 21) THEN 'event'
                         WHEN m.isVoiceMessage THEN 'audio'
                         WHEN a.contentType LIKE 'image/%' THEN 'image'
                         WHEN a.contentType LIKE 'video/%' THEN 'video'
                         WHEN a.contentType IS NOT NULL THEN 'document' END AS kind,
                    m.wasRemotelyDeleted AS deleted, a.file
             FROM model_TSInteraction m
             LEFT JOIN model_OWSUserProfile p ON p.recipientUUID = m.authorUUID
             LEFT JOIN (SELECT albumMessageId, max(localRelativeFilePath) AS file, max(contentType) AS contentType
                        FROM model_TSAttachment GROUP BY albumMessageId) a ON a.albumMessageId = m.uniqueId
             ORDER BY m.id"
        );
        database.records(run, "model_TSInteraction", &sql, |row| {
            let mut message = Message::of(row, Unix);
            let thread = message.chat_id.as_ref().and_then(|id| threads.get(id));
            if let Some(Some(name)) = thread {
                message.chat = Some(name.clone());
            }
            if let Some(file) = present(row.read("file")) {
                let file = file.trim_start_matches('/');
                message.attachment = view.file(&format!("{container}/Attachments/{file}"))?;
            }
            Ok(Some(message))
        })?;
        let sql = format!(
            "SELECT r.id AS pk, {name} AS name, r.recipientPhoneNumber AS phone,
                    r.recipientUUID AS account
             FROM model_SignalRecipient r
             LEFT JOIN model_OWSUserProfile p ON p.recipientUUID = r.recipientUUID ORDER BY r.id"
        );
        rows::<Contact>(run, &database, "model_SignalRecipient", Unix, &sql)?;
    }
    Ok(())
}

pub fn session(run: &Run) -> Result<()> {
    let pattern = format!("{GROUPS}/*/database/Session.sqlite");
    let key = |keychain: &Keychain| key_specification(keychain, "com.loki-project.loki-messenger");
    for database in open(run, &pattern, key)? {
        let sql = "SELECT i.id AS pk, i.timestampMs AS time, i.body AS text, i.variant = 1 AS outgoing,
                          CASE i.variant WHEN 0 THEN coalesce(a.nickname, a.name, i.authorId) END AS sender,
                          coalesce(c.nickname, c.name, i.threadId) AS chat, i.threadId AS chat_id,
                          CASE WHEN i.variant = 5000 THEN 'call' WHEN i.variant >= 1000 THEN 'event'
                               WHEN i.variant BETWEEN 2 AND 6 THEN 'revoked' END AS kind,
                          i.variant BETWEEN 2 AND 6 AS deleted
                   FROM interaction i
                   LEFT JOIN profile a ON a.id = i.authorId
                   LEFT JOIN profile c ON c.id = i.threadId
                   ORDER BY i.id";
        rows::<Message>(run, &database, "interaction", Unix, sql)?;
        let sql = "SELECT c.rowid AS pk, p.name, p.nickname AS remark, c.id AS account,
                          c.isBlocked AS blocked
                   FROM contact c LEFT JOIN profile p ON p.id = c.id ORDER BY c.rowid";
        rows::<Contact>(run, &database, "contact", Unix, sql)?;
    }
    Ok(())
}

pub fn simplex(run: &Run) -> Result<()> {
    let pattern = format!("{GROUPS}/*/simplex_v1_chat.db");
    let key = |keychain: &Keychain| {
        let secret = keychain.secret("chat.simplex.app", "databasePassword")?;
        Some(SqliteKey {
            passphrase: String::from_utf8(secret).ok(),
            ..SqliteKey::default()
        })
    };
    for database in open(run, &pattern, key)? {
        let view = run.require_view()?;
        let sql = "SELECT i.chat_item_id AS pk, unixepoch(i.item_ts) AS time, i.item_text AS text,
                          i.item_sent AS outgoing, i.item_deleted > 0 AS deleted,
                          CASE i.item_sent WHEN 0 THEN coalesce(mp.display_name, m.local_display_name,
                              nullif(cp.local_alias, ''), cp.display_name) END AS sender,
                          coalesce(gp.display_name, nullif(cp.local_alias, ''), cp.display_name) AS chat,
                          coalesce('g' || i.group_id, 'c' || i.contact_id) AS chat_id, f.file_name AS file
                   FROM chat_items i
                   LEFT JOIN contacts c ON c.contact_id = i.contact_id
                   LEFT JOIN contact_profiles cp ON cp.contact_profile_id = c.contact_profile_id
                   LEFT JOIN groups g ON g.group_id = i.group_id
                   LEFT JOIN group_profiles gp ON gp.group_profile_id = g.group_profile_id
                   LEFT JOIN group_members m ON m.group_member_id = i.group_member_id
                   LEFT JOIN contact_profiles mp ON mp.contact_profile_id = m.member_profile_id
                   LEFT JOIN files f ON f.chat_item_id = i.chat_item_id
                   ORDER BY i.chat_item_id";
        database.records(run, "chat_items", sql, |row| {
            let mut message = Message::of(row, Unix);
            if let Some(file) = present(row.read("file")) {
                message.attachment =
                    view.file(&format!("{}/app_files/{file}", database.directory()))?;
            }
            Ok(Some(message))
        })?;
        let sql = "SELECT c.contact_id AS pk, p.display_name AS name, p.local_alias AS remark,
                          unixepoch(c.created_at) AS time, c.contact_id AS account
                   FROM contacts c
                   LEFT JOIN contact_profiles p ON p.contact_profile_id = c.contact_profile_id
                   ORDER BY c.contact_id";
        rows::<Contact>(run, &database, "contacts", Unix, sql)?;
        let sql = "SELECT g.group_id AS pk, p.display_name AS name, g.group_id AS account,
                          (SELECT group_concat(m.local_display_name, char(10))
                           FROM group_members m WHERE m.group_id = g.group_id) AS members
                   FROM groups g
                   LEFT JOIN group_profiles p ON p.group_profile_id = g.group_profile_id
                   ORDER BY g.group_id";
        rows::<Group>(run, &database, "groups", Unix, sql)?;
    }
    Ok(())
}
