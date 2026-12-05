//! Messengers that keep conversations in tables a statement can read.

use std::collections::HashSet;

use lovelycarve_ios::{
    joined, places, present, property_list, Containers, Database, Dictionary, Directories, APPS,
    GROUPS,
};
use lovelycarve_plugin::{Result, Run, TimeConversion::MacAbsolute, TimeConversion::Unix};

use crate::records::{rows, Account, Call, Columns, Contact, Group, Message};

pub fn kik(run: &Run) -> Result<()> {
    let files = Directories::new(run.require_view()?);
    let mut patterns = places("kik.sqlite");
    patterns.push(format!("{GROUPS}/*/cores/private/*/kik.sqlite"));
    for database in Database::open_all(run, &patterns)? {
        let attachments = format!("{}/content_manager/data_cache", database.directory());
        let sql = "SELECT m.Z_PK AS pk, m.ZSTANZAID AS id, m.ZTIMESTAMP AS time, m.ZBODY AS text,
                          m.ZTYPE = 2 AS outgoing, CASE WHEN m.ZTYPE IN (3, 4) THEN 'event' END AS kind,
                          coalesce(u.ZDISPLAYNAME, u.ZUSERNAME) AS chat, u.ZJID AS chat_id,
                          CASE m.ZTYPE WHEN 1 THEN coalesce(u.ZDISPLAYNAME, u.ZUSERNAME) END AS sender,
                          a.ZCONTENT AS file
                   FROM ZKIKMESSAGE m
                   LEFT JOIN ZKIKUSER u ON u.Z_PK = m.ZUSER
                   LEFT JOIN ZKIKATTACHMENT a ON a.ZMESSAGE = m.Z_PK
                   ORDER BY m.Z_PK";
        database.records(run, "ZKIKMESSAGE", sql, |row| {
            let mut message = Message::of(row, MacAbsolute);
            if let Some(file) = present(row.read("file")) {
                message.attachment = files.file(&attachments, &[file])?;
            }
            Ok(Some(message))
        })?;
        let sql = "SELECT Z_PK AS pk, ZDISPLAYNAME AS name, ZUSERNAME AS username, ZEMAIL AS email,
                          ZJID AS account
                   FROM ZKIKUSER ORDER BY Z_PK";
        rows::<Contact>(run, &database, "ZKIKUSER", MacAbsolute, sql)?;
    }
    Ok(())
}

pub fn viber(run: &Run) -> Result<()> {
    let files = Directories::new(run.require_view()?);
    let attachments = Containers::default()
        .data(run, "com.viber")?
        .map(|container| format!("{container}/Documents/Attachments"));
    let patterns = [format!("{GROUPS}/*/com.viber/database/Contacts.data")];
    for database in Database::open_all(run, &patterns)? {
        let sql = "SELECT m.Z_PK AS pk, m.ZDATE AS time, m.ZTEXT AS text,
                          m.ZSTATE <> 'received' AS outgoing,
                          CASE m.ZSTATE WHEN 'received' THEN coalesce(s.ZDISPLAYFULLNAME, s.ZNAME) END AS sender,
                          coalesce(c.ZNAME, i.ZDISPLAYFULLNAME, i.ZNAME) AS chat, c.Z_PK AS chat_id,
                          l.ZLATITUDE AS latitude, l.ZLONGITUDE AS longitude, a.ZNAME AS file,
                          m.ZBEINGDELETED AS deleted,
                          CASE WHEN l.Z_PK IS NOT NULL THEN 'location'
                               WHEN m.ZSYSTEMTYPE IS NOT NULL AND m.ZSYSTEMTYPE <> '' THEN 'event'
                               ELSE CASE a.ZTYPE WHEN 'picture' THEN 'image' WHEN 'video' THEN 'video'
                                   WHEN 'audio_ptt' THEN 'audio' WHEN 'file' THEN 'document'
                                   WHEN 'sticker' THEN 'sticker' END END AS kind
                   FROM ZVIBERMESSAGE m
                   LEFT JOIN ZCONVERSATION c ON c.Z_PK = m.ZCONVERSATION
                   LEFT JOIN ZMEMBER i ON i.Z_PK = c.ZINTERLOCUTOR
                   LEFT JOIN ZMEMBER s ON s.Z_PK = m.ZPHONENUMINDEX
                   LEFT JOIN ZVIBERLOCATION l ON l.Z_PK = m.ZLOCATION
                   LEFT JOIN ZATTACHMENT a ON a.Z_PK = m.ZATTACHMENT
                   ORDER BY m.Z_PK";
        database.records(run, "ZVIBERMESSAGE", sql, |row| {
            let mut message = Message::of(row, MacAbsolute);
            if let (Some(directory), Some(file)) = (&attachments, present(row.read("file"))) {
                message.attachment = files.file(directory, &[file])?;
            }
            Ok(Some(message))
        })?;
        let sql = "SELECT r.Z_PK AS pk, r.ZDATE AS time, r.ZDURATION AS duration,
                          r.ZCALLTYPE LIKE 'outgoing%' AS outgoing, r.ZCALLTYPE LIKE '%video' AS video,
                          CASE WHEN r.ZCALLTYPE LIKE 'missed%' THEN 'missed' END AS outcome,
                          l.ZPHONENUMBER AS party
                   FROM ZRECENT r LEFT JOIN ZRECENTSLINE l ON l.Z_PK = r.ZRECENTSLINE ORDER BY r.Z_PK";
        rows::<Call>(run, &database, "ZRECENT", MacAbsolute, sql)?;
        let sql = "SELECT c.Z_PK AS pk, c.ZMAINNAME AS name, n.ZPHONE AS phone, c.ZCONTACTID AS account
                   FROM ZABCONTACT c LEFT JOIN ZABCONTACTNUMBER n ON n.ZCONTACT = c.Z_PK ORDER BY c.Z_PK";
        rows::<Contact>(run, &database, "ZABCONTACT", MacAbsolute, sql)?;
    }
    let patterns = [format!("{GROUPS}/*/com.viber/settings/Settings.data")];
    for database in Database::open_all(run, &patterns)? {
        let sql = "SELECT max(CASE key WHEN '_myUserName' THEN value END) AS name,
                          max(CASE key WHEN '_myFormattedPhoneNumber' THEN value END) AS phone,
                          max(CASE key WHEN '_currentEmail' THEN value END) AS email,
                          max(CASE key WHEN '_registrationDate' THEN value END) AS time,
                          max(CASE key WHEN '_uid' THEN value END) AS account
                   FROM Data HAVING account IS NOT NULL OR phone IS NOT NULL";
        rows::<Account>(run, &database, "Data", Unix, sql)?;
    }
    Ok(())
}

pub fn slack(run: &Run) -> Result<()> {
    let patterns = [
        format!("{GROUPS}/*/*/ModelDatabase/db.sqlite"),
        format!("{GROUPS}/*/*/*/ModelDatabase/db.sqlite"),
    ];
    for database in Database::open_all(run, &patterns)? {
        let sql = "SELECT m.Z_PK AS pk, m.ZTIMESTAMP AS time, m.ZTEXT AS text, u.ZISME AS outgoing,
                          CASE u.ZISME WHEN 0 THEN coalesce(u.ZREALNAME, u.ZNAME) END AS sender,
                          coalesce(c.ZNAME, p.ZREALNAME) AS chat, m.ZCONVERSATIONID AS chat_id
                   FROM ZCOREDATAMESSAGE m
                   LEFT JOIN ZCOREDATAUSER u ON u.ZTSID = m.ZUSERID
                   LEFT JOIN ZCOREDATACONVERSATION c ON c.ZTSID = m.ZCONVERSATIONID
                   LEFT JOIN ZCOREDATAUSER p ON p.ZTSID = c.ZIMUSERID
                   ORDER BY m.Z_PK";
        rows::<Message>(run, &database, "ZCOREDATAMESSAGE", Unix, sql)?;
        let people = "SELECT Z_PK AS pk, ZREALNAME AS name, ZNAME AS username, ZEMAIL AS email,
                             ZPHONE AS phone, ZTSID AS account FROM ZCOREDATAUSER";
        let sql = format!("{people} WHERE ZISME = 1 ORDER BY Z_PK");
        rows::<Account>(run, &database, "ZCOREDATAUSER", Unix, &sql)?;
        let sql = format!("{people} ORDER BY Z_PK");
        rows::<Contact>(run, &database, "ZCOREDATAUSER", Unix, &sql)?;
    }
    let patterns = [format!(
        "{APPS}/*/Library/Application Support/Slack/*/*/main_db"
    )];
    for database in Database::open_all(run, &patterns)? {
        for prefix in ["ZSLKDEPRECATED", "ZSLK"] {
            let table = format!("{prefix}MESSAGE");
            if !database.has_table(&table)? {
                continue;
            }
            let sql = format!(
                "SELECT m.Z_PK AS pk, m.ZTIMESTAMP AS time, m.ZTEXT AS text,
                        coalesce(u.ZREALNAME, u.ZNAME) AS sender, t.ZTSID IS NOT NULL AS outgoing,
                        max(c.ZNAME) AS chat, m.ZCHANNELID AS chat_id
                 FROM {table} m
                 LEFT JOIN {prefix}COREDATAUSER u ON u.ZTSID = m.ZUSERID
                 LEFT JOIN {prefix}TEAM t ON t.ZAUTHUSERID = m.ZUSERID
                 LEFT JOIN {prefix}BASECHANNEL c ON m.ZCHANNELID IN (c.ZTSID, c.ZTSID1)
                 GROUP BY m.Z_PK ORDER BY m.Z_PK"
            );
            rows::<Message>(run, &database, &table, Unix, &sql)?;
            let table = format!("{prefix}COREDATAUSER");
            let sql = format!(
                "SELECT Z_PK AS pk, ZREALNAME AS name, ZNAME AS username, ZPHONE AS phone,
                        ZTSID AS account
                 FROM {table} ORDER BY Z_PK"
            );
            rows::<Contact>(run, &database, &table, Unix, &sql)?;
            break;
        }
    }
    Ok(())
}

pub fn google_voice(run: &Run) -> Result<()> {
    for database in Database::open_all(run, &places("threadingStore.sqlite"))? {
        let items = "FROM ThreadItem i
                     LEFT JOIN Thread t ON t.threadKey = i.threadKey AND t.threadType = i.threadType
                     LEFT JOIN (SELECT threadKey, threadType, group_concat(phoneNumberE164, ', ') AS numbers
                                FROM ThreadParticipant GROUP BY threadKey, threadType) p
                         ON p.threadKey = i.threadKey AND p.threadType = i.threadType";
        let sql = format!(
            "SELECT i.rowid AS pk, i.threadItemKey AS id, i.timestamp AS time,
                    coalesce(nullif(i.messageText, ''), r.text) AS text, i.itemType = 'SmsOut' AS outgoing,
                    CASE i.itemType WHEN 'SmsOut' THEN NULL ELSE i.senderPhoneNumber END AS sender,
                    coalesce(t.groupName, p.numbers, i.threadKey) AS chat, i.threadKey AS chat_id,
                    CASE i.itemType WHEN 'Voicemail' THEN 'audio' END AS kind, i.isDeleted AS deleted
             {items}
             LEFT JOIN Transcript r
                 ON r.threadItemKey = i.threadItemKey AND r.threadItemType = i.threadItemType
             WHERE i.itemType IN ('SmsIn', 'SmsOut', 'Voicemail') ORDER BY i.sortID"
        );
        rows::<Message>(run, &database, "ThreadItem", Unix, &sql)?;
        let sql = format!(
            "SELECT i.rowid AS pk, i.timestamp AS time, i.duration, i.itemType = 'OutgoingCall' AS outgoing,
                    CASE i.itemType WHEN 'MissedCall' THEN 'missed' END AS outcome,
                    coalesce(p.numbers, i.senderPhoneNumber) AS party
             {items}
             WHERE i.itemType IN ('IncomingCall', 'OutgoingCall', 'MissedCall') ORDER BY i.sortID"
        );
        rows::<Call>(run, &database, "ThreadItem", Unix, &sql)?;
        let sql = "SELECT rowid AS pk, phoneNumberE164 AS phone, phoneNumberE164 AS account,
                          isBlocked AS blocked
                   FROM Participant ORDER BY phoneNumberE164";
        rows::<Contact>(run, &database, "Participant", Unix, sql)?;
    }
    Ok(())
}

pub fn google_chat(run: &Run) -> Result<()> {
    let patterns = [format!("{APPS}/*/Documents/user_accounts/*/dynamite.db")];
    for database in Database::open_all(run, &patterns)? {
        // The directory is named after the account.
        let account = database.directory().rsplit('/').next().unwrap_or_default();
        let account = account.replace('\'', "''");
        let sql = format!(
            "SELECT m.rowid AS pk, m.id, m.create_time AS time, m.text_body AS text,
                    CAST(m.creator_id AS TEXT) = '{account}' AS outgoing,
                    CASE WHEN CAST(m.creator_id AS TEXT) <> '{account}' THEN coalesce(u.name, u.email) END AS sender,
                    g.name AS chat, m.group_id AS chat_id
             FROM topic_messages m
             LEFT JOIN users u ON u.user_id = m.creator_id
             LEFT JOIN Groups g ON g.group_id = m.group_id
             ORDER BY m.rowid"
        );
        rows::<Message>(run, &database, "topic_messages", Unix, &sql)?;
        let sql = "SELECT rowid AS pk, name, email, user_id AS account FROM users ORDER BY rowid";
        rows::<Contact>(run, &database, "users", Unix, sql)?;
    }
    Ok(())
}

pub fn google_duo(run: &Run) -> Result<()> {
    let patterns = [APPS, GROUPS]
        .map(|containers| format!("{containers}/*/Library/Application Support/DataStore"));
    for database in Database::open_all(run, &patterns)? {
        if !database.has_table("call_history")? {
            continue;
        }
        let sql = "SELECT h.rowid AS pk, h.call_history_timestamp AS time,
                          h.call_history_duration AS duration,
                          h.call_history_is_outgoing_call AS outgoing,
                          h.call_history_is_video_call AS video,
                          coalesce(c.contact_name, h.call_history_other_user_id) AS party
                   FROM call_history h
                   LEFT JOIN contact c ON c.contact_id = h.call_history_other_user_id
                   ORDER BY h.rowid";
        rows::<Call>(run, &database, "call_history", Unix, sql)?;
        let sql = "SELECT rowid AS pk, contact_name AS name, contact_id AS account,
                          contact_reg_data_timestamp AS time
                   FROM contact ORDER BY rowid";
        rows::<Contact>(run, &database, "contact", Unix, sql)?;
    }
    Ok(())
}

pub fn groupme(run: &Run) -> Result<()> {
    let patterns = [
        format!("{APPS}/*/Library/Application Support/GroupMe.sqlite"),
        format!("{APPS}/*/Documents/GroupMe.sqlite"),
    ];
    // An update leaves the database it copied.
    let mut accounts = HashSet::new();
    for database in Database::open_all(run, &patterns)? {
        // The preferences of the app tell who is signed in.
        let container = database.path().split("/Library/").next();
        let container = container.and_then(|path| path.split("/Documents/").next());
        let path = format!(
            "{}/Library/Preferences/com.groupme.iphone-app.plist",
            container.unwrap_or_default()
        );
        let mut owner = String::new();
        if let Some(list) = property_list(run, &path)? {
            let preferences = Dictionary::of(list.value());
            let user = preferences.and_then(|preferences| preferences.dictionary("user"));
            let text = |key| user.and_then(|user| present(user.text(key)));
            let account = Account {
                name: text("name"),
                phone: text("phone_number"),
                email: text("email"),
                created: user.and_then(|user| user.time("created_at")),
                account: preferences
                    .and_then(|preferences| preferences.text("userId"))
                    .or_else(|| text("user_id")),
                ..Account::default()
            };
            if let Some(id) = &account.account {
                owner = id.replace('\'', "''");
                if accounts.insert(path) {
                    let source = list.source().clone();
                    run.record(&account).source(source).emit()?;
                }
            }
        }
        let sql = format!(
            "SELECT m.Z_PK AS pk, m.ZSOURCEGUID AS id, m.ZCREATEDAT AS time, m.ZMESSAGE AS text,
                    CASE WHEN m.ZSYSTEM IS NOT 1 THEN CAST(m.ZUSERID AS TEXT) = '{owner}' END AS outgoing,
                    CASE WHEN CAST(m.ZUSERID AS TEXT) <> '{owner}' AND m.ZSYSTEM IS NOT 1 THEN m.ZNAME END AS sender,
                    c.ZNAME AS chat, c.ZCHATID AS chat_id, a.latitude, a.longitude,
                    CASE WHEN m.ZSYSTEM = 1 THEN 'event' ELSE CASE a.type
                        WHEN 'image' THEN 'image' WHEN 'linked_image' THEN 'image' WHEN 'video' THEN 'video'
                        WHEN 'location' THEN 'location' WHEN 'file' THEN 'document' END END AS kind,
                    m.ZMESSAGEDELETIONSTATUS > 0 AS deleted
             FROM ZGMMESSAGE m
             LEFT JOIN ZGMCHAT c ON c.Z_PK = coalesce(m.ZGROUP, m.ZUSER)
             LEFT JOIN (SELECT ZMESSAGE AS message, max(ZTYPE) AS type, max(ZLAT) AS latitude,
                               max(ZLNG) AS longitude
                        FROM ZGMATTACHMENT GROUP BY ZMESSAGE) a ON a.message = m.Z_PK
             ORDER BY m.Z_PK"
        );
        rows::<Message>(run, &database, "ZGMMESSAGE", MacAbsolute, &sql)?;
        let sql = "SELECT Z_PK AS pk, ZNAME AS name, ZPHONENUMBER AS phone, ZUSERID AS account,
                          ZCREATEDAT AS time, ZBLOCKED AS blocked
                   FROM ZGMRELATIONSHIP ORDER BY Z_PK";
        rows::<Contact>(run, &database, "ZGMRELATIONSHIP", MacAbsolute, sql)?;
        let sql =
            "SELECT c.Z_PK AS pk, c.ZNAME AS name, c.ZCHATID AS account, c.ZCREATEDAT AS time,
                          c.ZGROUPDESCRIPTION AS about, c.ZCREATORID AS owner,
                          (SELECT group_concat(coalesce(m.ZNAME, m.ZREALNAME), char(10))
                           FROM ZGMMEMBER m WHERE m.ZGROUP = c.Z_PK) AS members
                   FROM ZGMCHAT c WHERE c.ZCREATORID IS NOT NULL ORDER BY c.Z_PK";
        rows::<Group>(run, &database, "ZGMCHAT", MacAbsolute, sql)?;
    }
    Ok(())
}

pub fn imo(run: &Run) -> Result<()> {
    for database in Database::open_all(run, &places("IMODb2.sqlite"))? {
        let sql = "SELECT m.Z_PK AS pk, m.ZTS AS time, m.ZTEXT AS text, m.ZISSENT AS outgoing,
                          coalesce(c.ZDISPLAY, c.ZALIAS, m.ZALIAS) AS chat, m.ZBUID AS chat_id,
                          CASE m.ZISSENT WHEN 0 THEN coalesce(s.ZDISPLAY, s.ZALIAS, m.ZALIAS) END AS sender
                   FROM ZIMOCHATMSG m
                   LEFT JOIN ZIMOCONTACT c ON c.ZBUID = m.ZBUID
                   LEFT JOIN ZIMOCONTACT s ON s.ZBUID = m.ZA_UID
                   ORDER BY m.Z_PK";
        rows::<Message>(run, &database, "ZIMOCHATMSG", Unix, sql)?;
        let sql = "SELECT Z_PK AS pk, coalesce(ZDISPLAY, ZALIAS) AS name, ZPH_NAME AS remark,
                          ZPHONE AS phone, ZBUID AS account
                   FROM ZIMOCONTACT ORDER BY Z_PK";
        rows::<Contact>(run, &database, "ZIMOCONTACT", Unix, sql)?;
        let sql = "SELECT max(CASE ZKEY WHEN 'imo_account_alias' THEN ZSTRING_VAL END) AS name,
                          max(CASE ZKEY WHEN 'imo_account_uid' THEN ZSTRING_VAL END) AS account
                   FROM ZIMOKEYVAL HAVING account IS NOT NULL";
        if database.has_table("ZIMOKEYVAL")? {
            rows::<Account>(run, &database, "ZIMOKEYVAL", Unix, sql)?;
        }
    }
    Ok(())
}

pub fn zangi(run: &Run) -> Result<()> {
    for database in Database::open_all(run, &places("zangidb*.sqlite"))? {
        // Contacts and numbers, in a table of pairs.
        let [by_number, by_contact] = match database.relation("CONTACT", "CONTACTNUMBER")? {
            Some([pairs, contact, number]) => [
                format!(
                    "LEFT JOIN {pairs} r ON r.{number} = n.Z_PK LEFT JOIN ZCONTACT c ON c.Z_PK = r.{contact}"
                ),
                format!(
                    "LEFT JOIN {pairs} r ON r.{contact} = c.Z_PK
                     LEFT JOIN ZCONTACTNUMBER n ON n.Z_PK = r.{number}"
                ),
            ],
            None => [
                "LEFT JOIN ZCONTACT c ON 0".to_owned(),
                "LEFT JOIN ZCONTACTNUMBER n ON 0".to_owned(),
            ],
        };
        let name = "coalesce(nullif(c.ZDISPLAYNAME, ''),
                             nullif(trim(coalesce(c.ZFIRSTNAME, '') || ' ' || coalesce(c.ZLASTNAME, '')), ''),
                             n.ZFULLNUMBER)";
        let people =
            format!("(SELECT n.Z_PK AS id, {name} AS name FROM ZCONTACTNUMBER n {by_number})");
        // Earlier versions name the sender in the message, later ones in a table.
        let (table, sender, join) = if database.has_table("ZZANGIMESSAGE")? {
            ("ZZANGIMESSAGE", "m.ZFROM", "")
        } else {
            (
                "ZZMESSAGE",
                "s.ZCONTACTNUMBER",
                "LEFT JOIN ZZMESSAGEUSER s ON s.ZMESSAGE = m.Z_PK",
            )
        };
        let sql = format!(
            "SELECT m.Z_PK AS pk, m.ZMESSAGEID AS id, m.ZMESSAGETIME AS time, m.ZMESSAGE AS text,
                    m.ZISRECEIVED = 0 AS outgoing, CASE m.ZISRECEIVED WHEN 1 THEN n.name END AS sender,
                    coalesce(nullif(v.ZGROUPNAME, ''), p.name, v.ZUID) AS chat, v.ZUID AS chat_id,
                    CASE m.ZTYPE WHEN 1 THEN 'image' WHEN 2 THEN 'video' WHEN 3 THEN 'location'
                        WHEN 4 THEN 'audio' WHEN 8 THEN 'link' WHEN 9 THEN 'document'
                        WHEN 101 THEN 'event' WHEN 115 THEN 'event'
                        WHEN 160 THEN 'call' WHEN 175 THEN 'call' END AS kind
             FROM {table} m {join}
             LEFT JOIN {people} n ON n.id = {sender}
             LEFT JOIN ZCONVERSATION v ON v.Z_PK = m.ZCONVERSATION
             LEFT JOIN {people} p ON p.id = v.ZMEMBER
             ORDER BY m.Z_PK"
        );
        rows::<Message>(run, &database, table, MacAbsolute, &sql)?;
        let sql = format!(
            "SELECT c.Z_PK AS pk, {name} AS name, n.ZFULLNUMBER AS phone, n.ZEMAIL AS email,
                    c.ZIDENTIFIRE AS account, c.ZISBLOCKED AS blocked, c.ZMODIFICATIONDATE AS time
             FROM ZCONTACT c {by_contact} ORDER BY c.Z_PK"
        );
        rows::<Contact>(run, &database, "ZCONTACT", MacAbsolute, &sql)?;
        let sql = "SELECT Z_PK AS pk, trim(coalesce(ZNAME, '') || ' ' || coalesce(ZLASTNAME, '')) AS name,
                          ZNICKNAME AS username, ZNUMBER AS phone, ZUSEREMAIL AS email, ZNUMBER AS account
                   FROM ZUSER ORDER BY Z_PK";
        rows::<Account>(run, &database, "ZUSER", MacAbsolute, sql)?;
    }
    Ok(())
}
pub fn burner(run: &Run) -> Result<()> {
    for database in Database::open_all(run, &places("Phoenix.sqlite"))? {
        let joins = "FROM ZMESSAGE m
                     LEFT JOIN ZBURNER b ON b.ZBURNERID = m.ZBURNERID
                     LEFT JOIN ZMESSAGETHREAD t ON t.Z_PK = m.ZMESSAGETHREAD
                     LEFT JOIN ZCONTACT c ON c.Z_PK = t.ZCONTACT";
        let party = "coalesce(c.ZNAME || ' (' || c.ZPHONENUMBER || ')', c.ZPHONENUMBER)";
        let sql = format!(
            "SELECT m.Z_PK AS pk, m.ZMESSAGEID AS id, m.ZDATECREATED AS time, m.ZBODY AS text,
                    m.ZDIRECTION = 2 AS outgoing, {party} AS chat, t.ZMESSAGETHREADID AS chat_id,
                    CASE m.ZDIRECTION WHEN 1 THEN {party} END AS sender,
                    CASE WHEN m.ZASSETURL IS NOT NULL THEN 'image' END AS kind
             {joins} WHERE m.ZTYPE IS NOT 1 ORDER BY m.Z_PK"
        );
        rows::<Message>(run, &database, "ZMESSAGE", MacAbsolute, &sql)?;
        let sql = format!(
            "SELECT m.Z_PK AS pk, m.ZDATECREATED AS time, m.ZDIRECTION = 2 AS outgoing, {party} AS party,
                    CASE m.ZSTATE WHEN 3 THEN 'ended' WHEN 4 THEN 'missed' WHEN 5 THEN 'missed' END AS outcome
             {joins} WHERE m.ZTYPE = 1 ORDER BY m.Z_PK"
        );
        rows::<Call>(run, &database, "ZMESSAGE", MacAbsolute, &sql)?;
        let sql = "SELECT Z_PK AS pk, ZNAME AS name, ZPHONENUMBER AS phone, ZCONTACTID AS account,
                          ZBLOCKED AS blocked
                   FROM ZCONTACT ORDER BY Z_PK";
        rows::<Contact>(run, &database, "ZCONTACT", MacAbsolute, sql)?;
        // The numbers the account rents, besides its own.
        let sql =
            "SELECT Z_PK AS pk, ZPHONENUMBER AS phone, ZUSERID AS account, ZDATECREATED AS time
                   FROM ZUSER ORDER BY Z_PK";
        rows::<Account>(run, &database, "ZUSER", MacAbsolute, sql)?;
        let sql = "SELECT Z_PK AS pk, ZNAME AS name, ZPHONENUMBER AS phone, ZBURNERID AS account,
                          ZDATECREATED AS time FROM ZBURNER ORDER BY Z_PK";
        rows::<Account>(run, &database, "ZBURNER", MacAbsolute, sql)?;
    }
    Ok(())
}

pub fn teleguard(run: &Run) -> Result<()> {
    let patterns = [format!("{GROUPS}/*/Library/teleguard_database.db")];
    for database in Database::open_all(run, &patterns)? {
        let sql = "SELECT rowid AS pk, json_extract(data, '$.alias') AS name,
                          json_extract(data, '$.personalId') AS username,
                          json_extract(data, '$.serverId') AS account
                   FROM service WHERE id = 'user'";
        rows::<Account>(run, &database, "service", Unix, sql)?;
        let owner = "(SELECT json_extract(data, '$.serverId') FROM service WHERE id = 'user')";
        let sql = format!(
            "SELECT m.rowid AS pk, m.createDate AS time, m.content AS text, m.chatId AS chat_id,
                    m.sender = {owner} AS outgoing, coalesce(c.alias, m.chatId) AS chat,
                    CASE WHEN m.sender <> {owner} THEN coalesce(s.alias, m.sender) END AS sender,
                    CASE m.type WHEN 'IMAGE' THEN 'image' WHEN 'VIDEO' THEN 'video' WHEN 'AUDIO' THEN 'audio'
                        WHEN 'FILE' THEN 'document' WHEN 'CALL' THEN 'call' WHEN 'SERVICE' THEN 'event'
                        WHEN 'LOCATION' THEN 'location' END AS kind
             FROM messages m
             LEFT JOIN contacts c ON c.serverId = m.chatId
             LEFT JOIN contacts s ON s.serverId = m.sender
             ORDER BY m.rowid"
        );
        rows::<Message>(run, &database, "messages", Unix, &sql)?;
        let sql = "SELECT rowid AS pk, alias AS name, serverId AS account, info AS about,
                          lastActivityTime AS time
                   FROM contacts ORDER BY rowid";
        rows::<Contact>(run, &database, "contacts", Unix, sql)?;
    }
    Ok(())
}

pub fn wire(run: &Run) -> Result<()> {
    let patterns = [format!("{GROUPS}/*/AccountData/*/store/store.wiredatabase")];
    for database in Database::open_all(run, &patterns)? {
        let sql = "SELECT m.Z_PK AS pk, m.ZSERVERTIMESTAMP AS time, m.ZNORMALIZEDTEXT AS text,
                          m.ZSENDER = s.ZSELFUSER AS outgoing,
                          CASE WHEN m.ZSENDER <> s.ZSELFUSER THEN u.ZNAME END AS sender,
                          coalesce(c.ZUSERDEFINEDNAME, p.ZNAME) AS chat, c.Z_PK AS chat_id,
                          m.ZDURATION AS duration,
                          CASE WHEN m.ZSYSTEMMESSAGETYPE IN (7, 18) THEN 'call'
                               ELSE CASE m.ZCACHEDCATEGORY WHEN 8 THEN 'image' WHEN 256 THEN 'location'
                                   WHEN 2048 THEN 'event' END END AS kind,
                          m.ZHIDDENINCONVERSATION IS NOT NULL AS deleted
                   FROM ZMESSAGE m
                   LEFT JOIN ZUSER u ON u.Z_PK = m.ZSENDER
                   LEFT JOIN (SELECT max(ZSELFUSER) AS ZSELFUSER FROM ZSESSION) s
                   LEFT JOIN ZCONVERSATION c
                       ON c.Z_PK = coalesce(m.ZVISIBLEINCONVERSATION, m.ZHIDDENINCONVERSATION)
                   LEFT JOIN ZUSER p ON p.Z_PK = c.ZONEONONEUSER
                   WHERE m.ZCACHEDCATEGORY IS NOT 1 ORDER BY m.Z_PK";
        rows::<Message>(run, &database, "ZMESSAGE", MacAbsolute, sql)?;
        let people = "SELECT Z_PK AS pk, ZNAME AS name, ZHANDLE AS username, ZEMAILADDRESS AS email,
                             ZPHONENUMBER AS phone, hex(ZREMOTEIDENTIFIER_DATA) AS account FROM ZUSER";
        let sql = format!("{people} WHERE Z_PK IN (SELECT ZSELFUSER FROM ZSESSION)");
        rows::<Account>(run, &database, "ZUSER", MacAbsolute, &sql)?;
        rows::<Contact>(
            run,
            &database,
            "ZUSER",
            MacAbsolute,
            &format!("{people} ORDER BY Z_PK"),
        )?;
    }
    Ok(())
}

pub fn text_free(run: &Run) -> Result<()> {
    for database in Database::open_all(run, &places("Messaging_*.sqlite"))? {
        let sql =
            "SELECT m.Z_PK AS pk, m.ZTIMECREATED AS time, m.ZTEXT AS text, c.ZDISPLAYNAME AS chat,
                          m.ZCONVERSATION AS chat_id
                   FROM ZCOMMUNICATIONCD m LEFT JOIN ZCONVERSATIONCD c ON c.Z_PK = m.ZCONVERSATION
                   ORDER BY m.Z_PK";
        rows::<Message>(run, &database, "ZCOMMUNICATIONCD", Unix, sql)?;
    }
    Ok(())
}

/// Apps built on the RongCloud messaging service keep one database for each account.
pub fn rongcloud(run: &Run) -> Result<()> {
    let store = "Library/Application Support/RongCloud";
    let patterns = [
        format!("{APPS}/*/{store}/*/storage"),
        format!("{APPS}/*/{store}/*/*/storage"),
    ];
    for database in Database::open_all(run, &patterns)? {
        let owner = database.directory().rsplit('/').next().unwrap_or_default();
        let owner = owner.replace('\'', "''");
        // Elsewhere the directory is named after something else.
        let outgoing = format!(
            "CASE WHEN '{owner}' IN (SELECT sender_id FROM RCT_MESSAGE) THEN sender_id = '{owner}' END"
        );
        let sql = format!(
            "SELECT rowid AS pk, extra_column5 AS id, send_time AS time,
                    CASE WHEN json_valid(content) THEN coalesce(json_extract(content, '$.content'),
                        json_extract(content, '$.title'), json_extract(content, '$.message')) END AS text,
                    {outgoing} AS outgoing,
                    CASE WHEN sender_id <> '{owner}' THEN coalesce(
                        CASE WHEN json_valid(content) THEN json_extract(content, '$.user.name') END,
                        sender_id) END AS sender,
                    target_id AS chat, target_id AS chat_id,
                    CASE clazz_name WHEN 'RC:ImgMsg' THEN 'image' WHEN 'RC:SightMsg' THEN 'video'
                        WHEN 'RC:VcMsg' THEN 'audio' WHEN 'RC:HQVCMsg' THEN 'audio'
                        WHEN 'RC:FileMsg' THEN 'document' WHEN 'RC:LBSMsg' THEN 'location'
                        WHEN 'RC:RcNtf' THEN 'revoked' WHEN 'RC:InfoNtf' THEN 'event' END AS kind
             FROM RCT_MESSAGE ORDER BY rowid"
        );
        rows::<Message>(run, &database, "RCT_MESSAGE", Unix, &sql)?;
    }
    Ok(())
}

/// CoverMe numbers the columns of its tables. The texts of messages are encrypted.
pub fn cover_me(run: &Run) -> Result<()> {
    for database in Database::open_all(run, &places("miliao.db"))? {
        let sql =
            "SELECT rowid AS pk, SMS_field5 AS time, SMS_field2 AS chat, SMS_field2 AS chat_id,
                          CASE WHEN SMS_field10 <> '' THEN 'other' END AS kind
                   FROM sms ORDER BY rowid";
        if database.has_table("sms")? {
            rows::<Message>(run, &database, "sms", Unix, sql)?;
        }
        let table = "KVirtualNumberCallHistoryTable";
        let sql = format!(
            "SELECT rowid AS pk, VirtualNumberHistory_field10 AS time, VirtualNumberHistory_field11 AS duration,
                    VirtualNumberHistory_field6 AS number, VirtualNumberHistory_field7 AS name
             FROM {table} ORDER BY rowid"
        );
        if database.has_table(table)? {
            database.records(run, table, &sql, |row| {
                let mut call = Call::of(row, Unix);
                call.party = joined([row.read("name"), row.read("number")], " ");
                Ok(Some(call))
            })?;
        }
    }
    Ok(())
}
