//! Devices with the apps of `social` and Telegram.

use lovelycarve_ios::protobuf::{encode, Field};
use lovelycarve_plugin::{value::map, Value};

use super::{hex, Device, APPS, GROUPS};
use crate::telegram::tests::{message, stored};

pub fn telegram(device: Device) -> Device {
    let directory = format!("{GROUPS}/TELEGRAM/telegram-data/account-1/postbox");
    let person = |name: &str, username: &str, phone: &str| {
        hex(&stored(map([
            ("fn", Value::from(name)),
            ("un", Value::from(username)),
            ("p", Value::from(phone)),
        ])))
    };
    let key = |peer: i64, time: i32, id: i32| {
        let mut key = peer.to_be_bytes().to_vec();
        key.extend([0; 4]);
        key.extend(time.to_be_bytes());
        key.extend(id.to_be_bytes());
        hex(&key)
    };
    let photo = map([(
        "r",
        Value::Array(vec![map([(
            "r",
            map([
                ("d", Value::from(2)),
                ("i", Value::from(77)),
                ("s", Value::from("x")),
            ]),
        )])]),
    )]);
    let call = map([
        ("_rawValue", Value::from(14)),
        ("d", Value::from(42)),
        ("dr", Value::from(2)),
    ]);
    device
        .file(&format!("{directory}/media/telegram-cloud-photo-size-2-77-x"), b"jpeg")
        .database(
            &format!("{directory}/db/db_sqlite"),
            &format!(
                "CREATE TABLE t0(key INTEGER PRIMARY KEY, value BLOB);
                 CREATE TABLE t2(key INTEGER PRIMARY KEY, value BLOB);
                 CREATE TABLE t6(key BLOB PRIMARY KEY, value BLOB);
                 CREATE TABLE t7(key BLOB PRIMARY KEY, value BLOB);
                 INSERT INTO t0 VALUES (2, x'{owner}');
                 INSERT INTO t2 VALUES (1, x'{me}'), (5, x'{ann}'), (-100, x'{group}');
                 INSERT INTO t7 VALUES (x'{first}', x'{hello}'), (x'{second}', x'{picture}'), (x'{third}', x'{called}');",
                owner = hex(&stored(map([("peerId", Value::from(1))]))),
                me = person("我", "me", "8613800138000"),
                ann = person("Ann", "ann_lee", ""),
                group = hex(&stored(map([("t", Value::from("同学")), ("d", Value::from(1_600_000_000))]))),
                first = key(5, 1_700_000_000, 1),
                second = key(5, 1_700_000_010, 2),
                third = key(5, 1_700_000_020, 3),
                hello = hex(&message(true, 5, "你好", None)),
                picture = hex(&message(false, 1, "", Some(photo))),
                called = hex(&message(true, 5, "", Some(call))),
            ),
        )
}

pub fn messenger(device: Device) -> Device {
    device.database(
        &format!("{GROUPS}/MESSENGER/lightspeed-userDatabases/100.db"),
        "CREATE TABLE thread_messages(message_id, timestamp_ms, text, sender_id, thread_key);
         CREATE TABLE contacts(id, name);
         CREATE TABLE threads(thread_key, thread_name);
         CREATE TABLE thread_participant_detail(thread_key, name);
         CREATE TABLE attachments(message_id, title_text, filename);
         CREATE TABLE _user_info(facebook_user_id);
         CREATE TABLE client_messages(pk INTEGER PRIMARY KEY, display_ts_ms, text, sender_contact_pk, thread_pk);
         CREATE TABLE client_participants(thread_pk, contact_pk);
         CREATE TABLE client_attachments(message_pk, mime_type);
         CREATE TABLE fb_transport_contacts(client_contact_pk, server_contact_id);
         INSERT INTO _user_info VALUES (100);
         INSERT INTO contacts VALUES (100, 'Me'), (200, 'Ann');
         INSERT INTO threads VALUES (9, NULL);
         INSERT INTO thread_participant_detail VALUES (9, 'Ann'), (9, 'Me');
         INSERT INTO attachments VALUES ('m2', 'Ann missed your call', NULL);
         INSERT INTO thread_messages VALUES ('m1', 1700000000000, 'hi', 200, 9), ('m2', 1700000001000, NULL, 100, 9);
         INSERT INTO fb_transport_contacts VALUES (1, 100), (2, 200);
         INSERT INTO client_participants VALUES (4, 1), (4, 2);
         INSERT INTO client_attachments VALUES (2, 'image/jpeg');
         INSERT INTO client_messages VALUES (1, 1700000002000, 'sealed', 2, 4), (2, 1700000003000, NULL, 1, 4);",
    )
}

pub fn instagram(device: Device) -> Device {
    let archive = |inner: &str| {
        format!("<?xml version=\"1.0\"?><plist version=\"1.0\"><dict>{inner}</dict></plist>")
            .replace('\'', "''")
    };
    let thread = archive(
        "<key>NSArray&lt;IGUser *&gt;*users</key><array><dict>
         <key>NSDictionary&lt;NSString *, id&gt;*userDict</key><dict><key>pk</key><string>200</string>
         <key>full_name</key><string>Ann Lee</string></dict></dict></array>",
    );
    let message = archive(
        "<key>IGDirectPublishedMessageMetadata*metadata</key><dict>
         <key>NSString*senderPk</key><string>200</string>
         <key>NSDate*serverTimestamp</key><date>2023-11-14T22:13:20Z</date></dict>
         <key>IGDirectPublishedMessageContent*content</key><dict>
         <key>NSString*string</key><string>hi</string></dict>",
    );
    device.database(
        &format!("{APPS}/INSTAGRAM/Library/Application Support/DirectSQLiteDatabase/1.db"),
        &format!(
            "CREATE TABLE threads(thread_id, viewer_id, metadata);
             CREATE TABLE messages(message_id, thread_id, archive);
             INSERT INTO threads VALUES ('t1', '100', '{thread}');
             INSERT INTO messages VALUES ('m1', 't1', '{message}');"
        ),
    )
}

pub fn discord(device: Device) -> Device {
    let value = |json: &str| hex(format!("\u{1}{json}").as_bytes());
    device.database(
        &format!("{APPS}/DISCORD/Library/Caches/kv-storage/@account.100/a"),
        &format!(
            "CREATE TABLE kv_cache0(a BLOB, data BLOB);
             CREATE TABLE messages0(a BLOB, data BLOB);
             INSERT INTO kv_cache0 VALUES (CAST('1guilds' AS BLOB), x'{}'), (CAST('1guild_channels' AS BLOB), x'{}');
             INSERT INTO messages0 VALUES (x'01', x'{}'), (x'02', x'{}');",
            value(r#"{"id":"9","name":"Club"}"#),
            value(r#"{"id":"90","name":"general","guild_id":"9"}"#),
            value(
                r#"{"message":{"id":"1","type":0,"channel_id":"90","timestamp":"2023-11-14T22:13:20.5+00:00",
                    "content":"hi","author":{"id":"200","username":"ann","global_name":"Ann"}}}"#
            ),
            value(
                r#"{"message":{"id":"2","type":0,"channel_id":"90","timestamp":"2023-11-14T22:13:30+00:00",
                    "content":"","author":{"id":"100","username":"me"},
                    "attachments":[{"filename":"a.png","content_type":"image/png"}]}}"#
            ),
        ),
    )
}

pub fn snapchat(device: Device) -> Device {
    const ANN: [u8; 16] = [0xaa; 16];
    let id = "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa";
    let member = encode(&[(1, Field::Bytes(&encode(&[(1, Field::Bytes(&ANN))])))]);
    let inner = encode(&[(1, Field::Bytes(b"hi"))]);
    let inner = encode(&[(2, Field::Bytes(&inner))]);
    let inner = encode(&[(4, Field::Bytes(&inner))]);
    // A table whose third field is the name.
    let mut person = vec![16, 0, 0, 0, 10, 0, 8, 0, 0, 0, 0, 0, 4, 0, 0, 0];
    person.extend([12, 0, 0, 0, 4, 0, 0, 0, 3, 0, 0, 0]);
    person.extend(b"Ann\0");
    let scope = format!("{APPS}/SNAPCHAT/Documents/user_scoped/u");
    device
        .database(
            &format!("{scope}/DocObjects/primary.docobjects"),
            &format!(
                "CREATE TABLE snapchatter(userId, p);
                 CREATE TABLE index_snapchatterusername(username);
                 INSERT INTO snapchatter VALUES ('{id}', x'{}');
                 INSERT INTO index_snapchatterusername VALUES ('ann_lee');",
                hex(&person)
            ),
        )
        .database(
            &format!("{scope}/arroyo/arroyo.db"),
            &format!(
                "CREATE TABLE conversation(client_conversation_id, conversation_metadata);
                 CREATE TABLE conversation_message(client_conversation_id, client_message_id, creation_timestamp,
                     sender_id, content_type, message_content, local_message_content_id);
                 INSERT INTO conversation VALUES ('c1', x'{}');
                 INSERT INTO conversation_message VALUES ('c1', 1, 1700000000000, '{id}', 1, x'{}', NULL),
                     ('c1', 2, 1700000001000, 'me', 0, x'', 'L1');",
                hex(&encode(&[(3, Field::Bytes(&member))])),
                hex(&encode(&[(4, Field::Bytes(&inner))])),
            ),
        )
}

pub fn tiktok(device: Device) -> Device {
    let support = format!("{APPS}/TIKTOK/Library/Application Support");
    device
        .database(
            &format!("{support}/AwemeIM.db"),
            "CREATE TABLE AwemeContactsV5(uid, customid, nickname);
             INSERT INTO AwemeContactsV5 VALUES ('200', 'ann', '安');",
        )
        .database(
            &format!("{support}/ChatFiles/100/db.sqlite"),
            "CREATE TABLE TIMMessageORM(servercreatedat, sender, belongingConversationIdentifier, content, deleted);
             INSERT INTO TIMMessageORM VALUES (1700000000, '200', '0:1:100:200', '{\"text\":\"你好\"}', 0),
                 (1700000001, '100', '0:1:100:200', '{\"tips\":\"[图片]\"}', 1);",
        )
}

pub fn others(device: Device) -> Device {
    let vk = format!("{APPS}/VK/Library/Application Support/VKM_1");
    let zalo = format!("{APPS}/ZALO/Documents");
    let threema = format!("{GROUPS}/THREEMA");
    device
        .database(
            &format!("{vk}/content-store.sqlite"),
            "CREATE TABLE user(id, data);
             INSERT INTO user VALUES (200, '{\"first_name\":\"Ann\",\"last_name\":\"Lee\",\"screen_name\":\"ann\"}');",
        )
        .database(
            &format!("{vk}/messages-store.sqlite"),
            "CREATE TABLE message(cmid, peer, date, data);
             CREATE TABLE peer_title(docid, title);
             INSERT INTO peer_title VALUES (200, 'Ann Lee');
             INSERT INTO message VALUES (1, 200, 0, '{\"date\":1700000000,\"text\":\"hi\",\"out\":0,\"from_id\":200}');",
        )
        .database(
            &format!("{zalo}/profile.sqlite"),
            "CREATE TABLE ProfileEntity(userid, displayname); INSERT INTO ProfileEntity VALUES ('200', 'Ann');",
        )
        .file(&format!("{zalo}/100/5/a.jpg"), b"jpeg")
        .database(
            &format!("{zalo}/chat_dbs/100/200.db"),
            "CREATE TABLE ChatContent(CliMsgId, TimeStamp, MsgContent, SenderId, MsgType, LocalPath);
             INSERT INTO ChatContent VALUES (1, 1700000000000, 'hi', 200, 0, NULL),
                 (2, 1700000001000, NULL, 100, 2, '/var/mobile/Containers/Data/Application/OLD/Documents/100/5/a.jpg');",
        )
        .file(&format!("{threema}/.ThreemaData_SUPPORT/_EXTERNAL_DATA/F1"), b"jpeg")
        .database(
            &format!("{threema}/ThreemaData.sqlite"),
            "CREATE TABLE ZMESSAGE(Z_PK INTEGER PRIMARY KEY, Z_ENT, ZID, ZDATE, ZTEXT, ZISOWN, ZCONVERSATION, ZSENDER, ZIMAGE);
             CREATE TABLE ZCONVERSATION(Z_PK INTEGER PRIMARY KEY, ZGROUPNAME, ZCONTACT);
             CREATE TABLE ZCONTACT(Z_PK INTEGER PRIMARY KEY, ZFIRSTNAME, ZLASTNAME, ZIDENTITY);
             CREATE TABLE ZIMAGEDATA(Z_PK INTEGER PRIMARY KEY, ZDATA);
             CREATE TABLE Z_PRIMARYKEY(Z_ENT, Z_NAME);
             INSERT INTO Z_PRIMARYKEY VALUES (1, 'TextMessage'), (2, 'ImageMessage');
             INSERT INTO ZCONTACT VALUES (1, 'Ann', NULL, 'ABCDEFGH');
             INSERT INTO ZCONVERSATION VALUES (1, NULL, 1);
             INSERT INTO ZIMAGEDATA VALUES (1, x'02463100');
             INSERT INTO ZMESSAGE VALUES (1, 1, x'01', 700000000, 'hi', 0, 1, NULL, NULL), (2, 2, x'02', 700000001, NULL, 1, 1, NULL, 1);",
        )
        .database(
            &format!("{GROUPS}/TEAMS/SkypeSpacesDogfood/a/Skype-1.sqlite"),
            "CREATE TABLE ZSMESSAGE(Z_PK INTEGER PRIMARY KEY, ZTSID, ZARRIVALTIME, ZCONTENT, ZIMDISPLAYNAME, ZTHREADID,
                 ZTS_ISSENTBYME, ZMESSAGETYPE);
             CREATE TABLE ZTHREAD(ZTSID, ZTHREADTOPIC);
             CREATE TABLE ZMESSAGEPROPERTIES(ZTSID, ZPROPERTIES);
             CREATE TABLE ZUSER(Z_PK INTEGER PRIMARY KEY, ZDISPLAYNAME, ZTELEPHONENUMBER, ZTSID);
             INSERT INTO ZTHREAD VALUES ('t1', '周会');
             INSERT INTO ZUSER VALUES (1, 'Ann', NULL, 'U2');
             INSERT INTO ZMESSAGEPROPERTIES VALUES ('m2', '<?xml version=\"1.0\"?><plist version=\"1.0\"><dict>
                 <key>call-log</key><string>{\"startTime\":\"2023-11-14T22:13:20Z\",\"connectTime\":\"2023-11-14T22:13:25Z\",
                 \"endTime\":\"2023-11-14T22:14:25Z\",\"callDirection\":\"Incoming\",\"callState\":\"Accepted\",
                 \"originatorParticipant\":{\"displayName\":\"Ann\"}}</string></dict></plist>'),
                 ('m4', '<?xml version=\"1.0\"?><plist version=\"1.0\"><dict><key>cards</key>
                 <string>[{\"content\":{\"body\":[{\"selectAction\":{\"url\":\"https://www.bing.com/maps?rtp=adr.~pos.22.5_114.1_A\"}},
                 {\"text\":\"Park\"},{\"text\":\"Park\"}]}}]</string></dict></plist>');
             INSERT INTO ZSMESSAGE VALUES (1, 'm1', 700000000, '<p>a &amp; b</p>', 'Ann', 't1', 0, 'RichText/Html'),
                 (2, 'm2', 700000001, 'Call log', 'Ann', 't1', 0, 'Text'),
                 (3, 'm3', 700000002, '<topicupdate><value>周会</value></topicupdate>', NULL, 't1', 0, 'ThreadActivity/TopicUpdate'),
                 (4, 'm4', 700000003, '<div><span itemid=\"c\"></span></div>', 'Ann', 't1', 0, 'RichText/Html');",
        )
        .database(
            &format!("{APPS}/LINKEDIN/Documents/msg_database.sqlite"),
            "CREATE TABLE messages(deliveredAt, conversationUrn, serializedMessage);
             CREATE TABLE conversations(conversationUrn, serializedConversation);
             INSERT INTO conversations VALUES ('c1', '{\"conversationParticipants\":[
                 {\"participantType\":{\"member\":{\"distance\":\"SELF\",\"firstName\":{\"text\":\"Me\"}}}},
                 {\"participantType\":{\"member\":{\"distance\":\"DISTANCE_1\",\"firstName\":{\"text\":\"Ann\"}}}}]}');
             INSERT INTO messages VALUES (1700000000000, 'c1', '{\"body\":{\"text\":\"hi\"},\"sender\":{\"participantType\":
                 {\"member\":{\"distance\":\"DISTANCE_1\",\"firstName\":{\"text\":\"Ann\"},\"lastName\":{\"text\":\"Lee\"}}}}}');",
        )
        .database(
            &format!("{APPS}/TEXTNOW/Documents/5550100001"),
            "CREATE TABLE ZTMOINTERACTION(Z_PK INTEGER PRIMARY KEY, ZLOCALTIMESTAMP, ZCONTENT, ZDIRECTION, ZCONVERSATION,
                 ZCALLID, ZLENGTH, ZMESSAGEID);
             CREATE TABLE ZTMOCONVERSATION(Z_PK INTEGER PRIMARY KEY, ZCONTACTVALUE);
             CREATE TABLE ZTMOCONTACTVALUE(Z_PK INTEGER PRIMARY KEY, ZCONTACTNAME, ZCONTACTVALUE);
             CREATE TABLE ZTMOACCOUNTINFO(Z_PK INTEGER PRIMARY KEY, ZUSERNAME, ZPHONENUMBER, ZUSERID);
             INSERT INTO ZTMOCONTACTVALUE VALUES (1, 'Ann', '+15550100002');
             INSERT INTO ZTMOCONVERSATION VALUES (1, 1);
             INSERT INTO ZTMOACCOUNTINFO VALUES (1, 'me', '5550100001', 'U1');
             INSERT INTO ZTMOINTERACTION VALUES (1, 700000000, 'hi', 1, 1, NULL, NULL, 'M1'), (2, 700000001, NULL, 2, 1, 'K1', 30, NULL);",
        )
        .database(
            &format!("{APPS}/BOTIM/Library/DB/t_common_db_1.sqlite"),
            "CREATE TABLE kFtsMessageTable(timestamp, sessionId, senderUid, content);
             CREATE TABLE kFtsUserTable(uid, content);
             INSERT INTO kFtsUserTable VALUES (200, 'Ann');
             INSERT INTO kFtsMessageTable VALUES (1700000000000, 200, 200, 'hi,');",
        )
        .database(
            &format!("{APPS}/REDDIT/Library/Caches/MatrixChat/roomsAccount/a/Account-1/Account.db"),
            "CREATE TABLE ZACCOUNTSTORAGETIMELINEITEM(Z_PK INTEGER PRIMARY KEY, ZORIGINSERVERDATE, ZITEMIDFIELD, ZSENDERFIELD,
                 ZSTATEKEYFIELD, ZEVENTTYPEFIELD, ZDATA BLOB);
             CREATE TABLE ZACCOUNTSTORAGEACCOUNTDATAITEM(ZEVENTTYPEFIELD, ZDATA BLOB);
             INSERT INTO ZACCOUNTSTORAGEACCOUNTDATAITEM VALUES ('m.push_rules', CAST('{\"content\":{\"global\":{\"override\":[
                 {\"rule_id\":\".m.rule.tombstone\",\"conditions\":[{\"key\":\"state_key\",\"pattern\":\"\"}]},
                 {\"rule_id\":\".m.rule.invite_for_me\",\"conditions\":[{\"key\":\"state_key\",\"pattern\":\"@me\"}]}]}}}' AS BLOB));
             INSERT INTO ZACCOUNTSTORAGETIMELINEITEM VALUES
                 (1, 700000000, 'r1|s1', '@ann', '@ann', 'm.room.member', CAST('{\"content\":{\"displayname\":\"Ann\"}}' AS BLOB)),
                 (2, 700000000, 'r1|s2', '@me', '@me', 'm.room.member', CAST('{\"content\":{\"displayname\":\"Me\"}}' AS BLOB)),
                 (3, 700000001, 'r1|e1', '@ann', NULL, 'm.room.message', CAST('{\"content\":{\"body\":\"hi\",\"msgtype\":\"m.text\"}}' AS BLOB)),
                 (4, 700000002, 'r1|e2', '@me', NULL, 'm.room.message', CAST('{\"content\":{\"body\":\"yo\",\"msgtype\":\"m.text\"}}' AS BLOB));",
        )
        .file(&format!("{APPS}/ZOOM/Documents/data/me@xmpp.zoom.us/a.png"), b"png")
        .database(
            &format!("{APPS}/ZOOM/Documents/data/me@xmpp.zoom.us/me.asyn.db"),
            "CREATE TABLE msg_t_1(messageID, messageTimestamp, body, sentByMe, senderName, buddyID);
             CREATE TABLE zoom_mm_file(messageID, localPath);
             CREATE TABLE zoom_mm_call_history(time, len, caller_name, callee_name);
             INSERT INTO zoom_mm_file VALUES ('m1', '/var/mobile/Containers/Data/Application/ZOOM/Documents/data/me@xmpp.zoom.us/a.png');
             INSERT INTO msg_t_1 VALUES ('m1', 1700000000000, 'see', 0, 'Ann', 'ann@xmpp.zoom.us');
             INSERT INTO zoom_mm_call_history VALUES (1700000001, 60, 'Ann', 'Me');",
        )
}
