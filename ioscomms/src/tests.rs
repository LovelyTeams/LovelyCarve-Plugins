use std::io::Write;

use flate2::{write::GzEncoder, Compression};
use lovelycarve_ios::testing::{self, Device};

use super::plugin;

const HOME: &str = "private/var/mobile";

fn address_book(device: Device) -> Device {
    device.database(
        &format!("{HOME}/Library/AddressBook/AddressBook.sqlitedb"),
        "CREATE TABLE ABPerson(ROWID INTEGER PRIMARY KEY, First, Middle, Last, Nickname,
             Organization, JobTitle, Note, Birthday, CreationDate, ModificationDate, StoreID);
         CREATE TABLE ABMultiValue(UID INTEGER PRIMARY KEY, record_id, property, label, value);
         CREATE TABLE ABMultiValueLabel(value);
         CREATE TABLE ABMultiValueEntry(parent_id, key, value);
         CREATE TABLE ABGroup(ROWID INTEGER PRIMARY KEY, Name);
         CREATE TABLE ABGroupMembers(group_id, member_id);
         CREATE TABLE ABStore(ROWID INTEGER PRIMARY KEY, Name, MeIdentifier);
         INSERT INTO ABStore VALUES (1, 'iCloud', 2);
         INSERT INTO ABPerson VALUES
             (1, '三', NULL, '张', '老张', '某公司', '经理', '同学', '-347414400.0', 700000000, 700000100, 1),
             (2, 'Ann', NULL, 'Lee', NULL, NULL, NULL, NULL, '-12522297600', 700000200, 700000300, 1);
         INSERT INTO ABMultiValueLabel VALUES ('_$!<Mobile>!$_'), ('公司');
         INSERT INTO ABMultiValue VALUES (1, 1, 3, 1, '+86 138 0013 8000'), (2, 1, 5, 2, NULL),
             (3, 2, 4, NULL, 'ann@example.com');
         INSERT INTO ABMultiValueEntry VALUES (2, 1, '某路 1 号'), (2, 2, '某市');
         INSERT INTO ABGroup VALUES (1, '朋友');
         INSERT INTO ABGroupMembers VALUES (1, 1);",
    )
}

fn messages(device: Device) -> Device {
    let attachment = "Library/SMS/Attachments/00/00/A/photo.jpg";
    device
        .file(&format!("{HOME}/{attachment}"), b"jpeg")
        .database(
            &format!("{HOME}/Library/SMS/sms.db"),
            &format!(
                "CREATE TABLE handle(ROWID INTEGER PRIMARY KEY, id);
                 CREATE TABLE chat(ROWID INTEGER PRIMARY KEY, chat_identifier, display_name);
                 CREATE TABLE chat_handle_join(chat_id, handle_id);
                 CREATE TABLE chat_message_join(chat_id, message_id);
                 CREATE TABLE chat_recoverable_message_join(chat_id, message_id, delete_date);
                 CREATE TABLE recoverable_message_part(chat_id, message_id, part_index, part_text, delete_date);
                 CREATE TABLE attachment(ROWID INTEGER PRIMARY KEY, filename, transfer_name);
                 CREATE TABLE message_attachment_join(message_id, attachment_id);
                 CREATE TABLE message(ROWID INTEGER PRIMARY KEY AUTOINCREMENT, guid UNIQUE, text, attributedBody,
                     service, date, is_from_me, handle_id, other_handle, item_type, group_action_type,
                     group_title, associated_message_guid, associated_message_type,
                     thread_originator_guid, date_edited, message_summary_info);
                 INSERT INTO handle VALUES (1, '+8613800138000'), (2, 'ann@example.com');
                 INSERT INTO chat VALUES (1, '+8613800138000', ''), (2, 'chat1', '周末');
                 INSERT INTO chat_handle_join VALUES (1, 1), (2, 1), (2, 2);
                 INSERT INTO message(ROWID, guid, text, attributedBody, service, date, is_from_me, handle_id)
                     VALUES (1, 'G1', NULL, x'040B73747265616D747970656484012B06E4BDA0E5A5BD86', 'iMessage',
                         700000000000000000, 0, 1),
                     (2, 'G2', '照片', NULL, 'SMS', 700000010, 1, 0),
                     (3, 'G3', '已删除', NULL, 'SMS', 700000020, 0, 1);
                 INSERT INTO message(ROWID, guid, text, date, is_from_me, handle_id, thread_originator_guid)
                     VALUES (4, 'G4', '回复', 700000030, 0, 2, 'G1');
                 INSERT INTO message(ROWID, guid, text, date, is_from_me, associated_message_guid, associated_message_type)
                     VALUES (5, 'G5', 'Loved', 700000040, 1, 'p:0/G1', 2000),
                     (6, 'G6', 'Removed', 700000050, 1, 'bp:G1', 3000);
                 INSERT INTO message(ROWID, guid, date, is_from_me, handle_id, other_handle, item_type, group_action_type, group_title)
                     VALUES (7, 'G7', 700000060, 0, 1, 2, 1, 0, NULL), (8, 'G8', 700000070, 0, 1, 0, 2, 0, '周末');
                 INSERT INTO message(ROWID, guid, date, is_from_me, handle_id, date_edited, message_summary_info)
                     VALUES (9, 'G9', 700000080, 0, 1, 700000090,
                     CAST('<plist version=\"1.0\"><dict><key>rp</key><array><integer>0</integer></array></dict></plist>' AS BLOB));
                 INSERT INTO message(ROWID, guid, text, date, is_from_me, handle_id)
                     VALUES (12, 'G12', '到了', 700000120, 1, 0), (14, 'G14', '算了', 700000140, 1, 0);
                 DELETE FROM message WHERE ROWID = 14;
                 INSERT INTO chat_message_join VALUES (1, 1), (1, 2), (2, 4), (1, 5), (1, 6), (2, 7), (2, 8), (1, 9), (1, 12);
                 INSERT INTO attachment VALUES (1, '~/{attachment}', 'photo.jpg'), (2, '/var/tmp/gone.mov', 'gone.mov');
                 INSERT INTO message_attachment_join VALUES (2, 1), (2, 2);
                 INSERT INTO chat_recoverable_message_join VALUES (1, 3, 700000100000000000);
                 INSERT INTO recoverable_message_part VALUES
                     (1, 2, 1, x'040B73747265616D747970656484012B06E5889AE6898D86', 700000110000000000);"
            ),
        )
}

fn remains(device: Device) -> Device {
    // An archive in an archive, after its length.
    let call = "<plist version=\"1.0\"><dict><key>record</key><data>
             PHBsaXN0IHZlcnNpb249IjEuMCI+PGRpY3Q+PGtleT5kYXRlPC9rZXk+PGRhdGU+MjAyMy0xMS0xNFQyMjoxMzoyMFo8L2Rh
             dGU+PGtleT5jYWxsU3RhdHVzPC9rZXk+PGludGVnZXI+MjwvaW50ZWdlcj48a2V5PmR1cmF0aW9uPC9rZXk+PHJlYWw+OC41
             PC9yZWFsPjxrZXk+cmVtb3RlUGFydGljaXBhbnRIYW5kbGVzPC9rZXk+PGFycmF5PjxkaWN0PjxrZXk+dmFsdWU8L2tleT48
             c3RyaW5nPis4NjEzODAwMTM4MDAwPC9zdHJpbmc+PC9kaWN0PjwvYXJyYXk+PC9kaWN0PjwvcGxpc3Q+
             </data></dict></plist>";
    let transactions = [&(call.len() as u32).to_le_bytes()[..], call.as_bytes()].concat();
    device
        .file(
            &format!("{HOME}/Library/CallHistoryTransactions/transactions.log"),
            transactions,
        )
        .plist(
            &format!("{HOME}/Library/SMS/Drafts/+8613800138000/composition.plist"),
            // An archived text.
            "<dict><key>text</key><data>PHBsaXN0IHZlcnNpb249IjEuMCI+PGRpY3Q+PGtleT5OU1N0cmluZzwva2V5PjxzdHJpbmc+6L+Y
             5rKh5oOz5aW9PC9zdHJpbmc+PC9kaWN0PjwvcGxpc3Q+</data></dict>",
        )
        .plist(
            &format!("{HOME}/Library/IdentityServices/idstatuscache.plist"),
            "<dict><key>com.apple.madrid</key><dict><key>tel:+8613800138000</key><dict>
             <key>LookupDate</key><real>700000000.5</real><key>IDStatus</key><integer>1</integer></dict></dict></dict>",
        )
}

fn calls(device: Device) -> Device {
    device
        .database(
            &format!("{HOME}/Library/CallHistoryDB/CallHistory.storedata"),
            "CREATE TABLE ZCALLRECORD(Z_PK INTEGER PRIMARY KEY, ZDATE, ZADDRESS, ZORIGINATED, ZANSWERED,
                 ZDURATION, ZCALLTYPE, ZSERVICE_PROVIDER, ZISO_COUNTRY_CODE, ZLOCATION);
             CREATE TABLE ZHANDLE(Z_PK INTEGER PRIMARY KEY, ZNORMALIZEDVALUE, ZVALUE);
             CREATE TABLE Z_2REMOTEPARTICIPANTHANDLES(Z_2REMOTEPARTICIPANTCALLS, Z_4REMOTEPARTICIPANTHANDLES);
             INSERT INTO ZCALLRECORD VALUES
                 (1, 700000000.5, CAST('13800138000' AS BLOB), 0, 1, 61.5, 1, 'com.apple.Telephony', 'cn', '某市'),
                 (2, 700000100, 'ann@example.com', 1, 0, 0, 8, 'com.apple.FaceTime', NULL, NULL);
             INSERT INTO ZHANDLE VALUES (1, '+8613800138000', '13800138000'), (2, NULL, 'ann@example.com');
             INSERT INTO Z_2REMOTEPARTICIPANTHANDLES VALUES (1, 1), (2, 1), (2, 2);",
        )
        .database(
            &format!("{HOME}/Library/Voicemail/voicemail.db"),
            "CREATE TABLE voicemail(ROWID INTEGER PRIMARY KEY, date, sender, callback_num, duration, trashed_date);
             INSERT INTO voicemail VALUES (1, 1678307200, '+8613800138000', NULL, 12, 0), (2, 1678307300, NULL, '10010', 3, 700000000);",
        )
        .file(&format!("{HOME}/Library/Voicemail/1.amr"), b"#!AMR\n")
        .plist(
            &format!("{HOME}/Library/Voicemail/1.transcript"),
            "<dict><key>transcriptionString</key><string>请回电话</string></dict>",
        )
        .plist(
            &format!("{HOME}/Library/Preferences/com.apple.cmfsyncagent.plist"),
            "<dict><key>__kCMFBlockListStoreTopLevelKey</key><dict>
               <key>__kCMFBlockListStoreArrayKey</key><array>
                 <dict><key>__kCMFItemTypeKey</key><integer>0</integer>
                   <key>__kCMFItemPhoneNumberUnformattedKey</key><string>13800138000</string>
                   <key>__kCMFItemPhoneNumberCountryCodeKey</key><string>cn</string></dict>
                 <dict><key>__kCMFItemTypeKey</key><integer>1</integer>
                   <key>__kCMFItemEmailUnformattedKey</key><string>spam@example.com</string></dict>
               </array></dict></dict>",
        )
}

fn mail(device: Device) -> Device {
    let directory = format!("{HOME}/Library/Mail");
    device
        .database(
            &format!("{directory}/Envelope Index"),
            "CREATE TABLE messages(ROWID INTEGER PRIMARY KEY, global_message_id, date_sent, date_received,
                 subject, sender, summary, mailbox, read, flagged, deleted);
             CREATE TABLE mailboxes(ROWID INTEGER PRIMARY KEY, url);
             CREATE TABLE recipients(ROWID INTEGER PRIMARY KEY, message, type, address);
             CREATE TABLE message_attachments(ROWID INTEGER PRIMARY KEY, global_message_id, name);
             INSERT INTO mailboxes VALUES (1, 'imap://ACCOUNT/%5BGmail%5D/All%20Mail');
             INSERT INTO messages VALUES (1, 7, 1678307200, 1678307201, 1, 1, 1, 1, 1, 0, 0);
             INSERT INTO recipients VALUES (1, 1, 1, 2), (2, 1, 2, 1);
             INSERT INTO message_attachments VALUES (1, 7, 'a.pdf');",
        )
        .database(
            &format!("{directory}/Protected Index"),
            "CREATE TABLE addresses(ROWID INTEGER PRIMARY KEY, address, comment);
             CREATE TABLE subjects(ROWID INTEGER PRIMARY KEY, subject);
             CREATE TABLE summaries(ROWID INTEGER PRIMARY KEY, summary);
             INSERT INTO addresses VALUES (1, 'ann@example.com', 'Ann Lee'), (2, 'me@example.com', '');
             INSERT INTO subjects VALUES (1, 'Hello'); INSERT INTO summaries VALUES (1, 'How are you');",
        )
        .file(&format!("{directory}/MessageData/7/partial.emlx"), "Subject: Hello\n\n")
        .file(
            &format!("{directory}/MessageData/9/full.emlx"),
            "182 \nReceived: by mx.example.com; Wed, 08 Mar 2023 21:26:42 +0100 (CET)\n\
             Date: Wed, 8 Mar 2023 20:26:40 +0000\nFrom: =?gb2312?B?1cXI/Q==?= <zhang@example.com>\n\
             To: me@example.com, Ann <ann@example.com>\nSubject: =?utf-8?B?5pyq5YiX5Ye6?=\n\
             Message-ID: <1@example.com>\nContent-Type: multipart/mixed; boundary=x\n\n\
             --x\nContent-Type: text/plain; charset=utf-8\nContent-Transfer-Encoding: base64\n\n5q2j5paH\n\
             --x\nContent-Type: application/pdf; name=b.pdf\nContent-Disposition: attachment; filename=b.pdf\n\nPDF\n--x--\n",
        )
}

fn notes(device: Device) -> Device {
    let directory = format!("{HOME}/Containers/Shared/AppGroup/GROUP");
    // Document 2 → note 3 → text 2.
    let text = "购物\n牛奶";
    let length = u8::try_from(text.len()).expect("short text");
    let document = [
        &[0x12, length + 4, 0x1a, length + 2, 0x12, length],
        text.as_bytes(),
    ]
    .concat();
    let mut body = GzEncoder::new(Vec::new(), Compression::fast());
    body.write_all(&document).expect("note");
    let body: String = body
        .finish()
        .expect("note")
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    device
        .database(
            &format!("{directory}/NoteStore.sqlite"),
            &format!(
                "CREATE TABLE Z_PRIMARYKEY(Z_ENT, Z_NAME);
                 CREATE TABLE ZICCLOUDSYNCINGOBJECT(Z_PK INTEGER PRIMARY KEY, Z_ENT, ZTITLE, ZTITLE1, ZTITLE2,
                     ZNAME, ZFOLDER, ZACCOUNT2, ZCREATIONDATE, ZCREATIONDATE1, ZMODIFICATIONDATE1, ZNOTE, ZMEDIA,
                     ZTYPEUTI, ZFILESIZE, ZFILENAME, ZIDENTIFIER, ZISPASSWORDPROTECTED, ZMARKEDFORDELETION);
                 CREATE TABLE ZICNOTEDATA(Z_PK INTEGER PRIMARY KEY, ZNOTE, ZDATA);
                 INSERT INTO Z_PRIMARYKEY VALUES (4, 'ICAttachment'), (10, 'ICMedia'), (11, 'ICNote'),
                     (13, 'ICAccount'), (14, 'ICFolder');
                 INSERT INTO ZICCLOUDSYNCINGOBJECT(Z_PK, Z_ENT, ZNAME) VALUES (1, 13, 'iCloud');
                 INSERT INTO ZICCLOUDSYNCINGOBJECT(Z_PK, Z_ENT, ZTITLE2) VALUES (2, 14, '生活');
                 INSERT INTO ZICCLOUDSYNCINGOBJECT(Z_PK, Z_ENT, ZTITLE1, ZFOLDER, ZACCOUNT2, ZCREATIONDATE1,
                     ZMODIFICATIONDATE1, ZISPASSWORDPROTECTED, ZMARKEDFORDELETION)
                     VALUES (3, 11, '购物', 2, 1, 700000000, 700000100, 0, 1), (4, 11, '密码', 2, 1, 700000200, 700000300, 1, 0);
                 INSERT INTO ZICCLOUDSYNCINGOBJECT(Z_PK, Z_ENT, ZFILENAME, ZIDENTIFIER) VALUES (5, 10, '清单.pdf', 'MEDIA');
                 INSERT INTO ZICCLOUDSYNCINGOBJECT(Z_PK, Z_ENT, ZNOTE, ZMEDIA, ZTYPEUTI, ZFILESIZE, ZCREATIONDATE)
                     VALUES (6, 4, 3, 5, 'com.adobe.pdf', 3, 700000050);
                 INSERT INTO ZICNOTEDATA VALUES (1, 3, x'{body}'), (2, 4, x'00');"
            ),
        )
        .file(&format!("{directory}/Accounts/ID/Media/MEDIA/1_G/清单.pdf"), b"pdf")
}

fn plans(device: Device) -> Device {
    let store = format!("{HOME}/Containers/Shared/AppGroup/GROUP/Container_v1/Stores");
    device
        .database(
            &format!("{HOME}/Library/Calendar/Calendar.sqlitedb"),
            "CREATE TABLE CalendarItem(ROWID INTEGER PRIMARY KEY, summary, start_date, end_date, start_tz, all_day,
                 calendar_scale, calendar_id, location_id, organizer_id);
             CREATE TABLE Calendar(ROWID INTEGER PRIMARY KEY, title, store_id);
             CREATE TABLE Store(ROWID INTEGER PRIMARY KEY, name);
             CREATE TABLE Location(ROWID INTEGER PRIMARY KEY, title, address, latitude, longitude);
             CREATE TABLE Identity(ROWID INTEGER PRIMARY KEY, display_name);
             CREATE TABLE Participant(ROWID INTEGER PRIMARY KEY, entity_type, owner_id, email, identity_id);
             CREATE TABLE Attachment(ROWID INTEGER PRIMARY KEY, owner_id, file_id);
             CREATE TABLE AttachmentFile(ROWID INTEGER PRIMARY KEY, filename);
             INSERT INTO Store VALUES (1, 'iCloud'); INSERT INTO Calendar VALUES (1, '工作', 1);
             INSERT INTO Location VALUES (1, '会议室', NULL, 39.9, 116.4);
             INSERT INTO Identity VALUES (1, 'Ann Lee');
             INSERT INTO Participant VALUES (1, 8, 1, 'ann@example.com', 1), (2, 7, 1, 'mailto:me@example.com', NULL);
             INSERT INTO Attachment VALUES (1, 1, 1); INSERT INTO AttachmentFile VALUES (1, '议程.docx');
             INSERT INTO CalendarItem VALUES
                 (1, '例会', 700000000, 700003600, 'Asia/Shanghai', 0, NULL, 1, 1, 1),
                 (2, '张三的生日', 700012800, 700099199, '_float', 1, 'gregorian', 1, 0, 0);",
        )
        .database(
            &format!("{store}/Data-new.sqlite"),
            "CREATE TABLE ZREMCDREMINDER(Z_PK INTEGER PRIMARY KEY, Z_ENT, ZTITLE, ZNOTES, ZDUEDATE, ZCOMPLETED,
                 ZCREATIONDATE, ZLIST, ZMARKEDFORDELETION);
             CREATE TABLE ZREMCDBASELIST(Z_PK INTEGER PRIMARY KEY, ZNAME);
             INSERT INTO ZREMCDBASELIST VALUES (1, '购物');
             INSERT INTO ZREMCDREMINDER VALUES (1, 9, '牛奶', '两盒', 700003600, 0, 700000000, 1, 0);",
        )
        .database(
            &format!("{store}/Data-old.sqlite"),
            "CREATE TABLE Z_PRIMARYKEY(Z_ENT, Z_NAME);
             CREATE TABLE ZREMCDOBJECT(Z_PK INTEGER PRIMARY KEY, Z_ENT, ZTITLE, ZTITLE1, ZNAME, ZNAME2, ZLIST, ZCOMPLETED);
             INSERT INTO Z_PRIMARYKEY VALUES (5, 'REMCDAlarm'), (20, 'REMCDList'), (30, 'REMCDReminder');
             INSERT INTO ZREMCDOBJECT VALUES (1, 5, '别的', NULL, '别的', NULL, NULL, NULL),
                 (2, 20, NULL, NULL, NULL, '家务', NULL, NULL), (3, 30, NULL, '洗衣', NULL, NULL, 2, 1);",
        )
}

/// Every record of every analyzer, values and sources included: a change to what
/// the plugin reports shows up as a reviewed snapshot diff.
#[test]
fn every_analyzer_matches_its_snapshot() {
    let device = [address_book, messages, remains, calls, mail, notes, plans]
        .into_iter()
        .fold(Device::new(), |device, add| add(device));
    insta::assert_snapshot!(device.snapshot(plugin));
}

/// Counts of records and warnings on real extractions.
#[test]
#[ignore = "needs LOVELYCARVE_IOS_CORPUS"]
fn corpus() {
    testing::run_corpus(plugin);
}
