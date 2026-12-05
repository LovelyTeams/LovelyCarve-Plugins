//! Devices with the apps of `more`.

use lovelycarve_plugin::{value, Value};

use super::{hex, Device, APPS, GROUPS};

pub fn apps(device: Device) -> Device {
    let kakao = format!("{APPS}/KAKAO/Library/PrivateDocuments");
    let support = "Library/Application Support";
    let object = |object: Value| hex(&value::encode(&object).expect("object"));
    device
        .database(
            &format!("{kakao}/Talk.sqlite"),
            "CREATE TABLE ZUSER(Z_PK INTEGER PRIMARY KEY, ZID, ZNAME, ZNICKNAME);
             CREATE TABLE ZCHAT(ZID, ZROOMNAME);
             INSERT INTO ZUSER VALUES (1, 123456789, 'Ann', 'ann'); INSERT INTO ZCHAT VALUES (5, '친구');",
        )
        .database(
            &format!("{kakao}/Message.sqlite"),
            "CREATE TABLE Message(serverLogId, sentAt, chatId, userId, type, message);
             INSERT INTO Message VALUES (1, 700000000, 5, 123456789, 1, '5vSDdPaJxFurQCT4cN3Ptw==');",
        )
        .database(
            &format!("{APPS}/OK/{support}/ru.ok.tt/a/app.db"),
            &format!(
                "CREATE TABLE database2(collection, key, data BLOB);
                 INSERT INTO database2 VALUES ('contacts', 'c1', x'{}'), ('chats', 'k1', x'{}'), ('messages', 'm1', x'{}');",
                object(value::map([
                    ("id", Value::from(200)),
                    ("names", Value::Array(vec![value::map([("name", Value::from("Ann"))])])),
                ])),
                object(value::map([("title", Value::from("Друзья"))])),
                object(value::map([
                    ("id", Value::from(9)),
                    ("time", Value::from(1_700_000_000_000_i64)),
                    ("sender", Value::from(200)),
                    ("chatPrimaryKey", Value::from("k1")),
                    ("messsageText", value::map([("text", Value::from("привет"))])),
                ])),
            ),
        )
        .database(
            &format!("{GROUPS}/MASTODON/Databases/shared.sqlite"),
            "CREATE TABLE ZSTATUS(Z_PK INTEGER PRIMARY KEY, ZID, ZCREATEDAT, ZCONTENT, ZVISIBILITYRAW, ZDELETEDAT, ZAUTHOR,
                 ZMENTIONS, ZATTACHMENTS);
             CREATE TABLE ZMASTODONUSER(Z_PK INTEGER PRIMARY KEY, ZID, ZDISPLAYNAME, ZACCT);
             CREATE TABLE ZNOTIFICATION(ZUSERID);
             INSERT INTO ZNOTIFICATION VALUES ('1');
             INSERT INTO ZMASTODONUSER VALUES (1, '1', 'Me', 'me'), (2, '2', 'Ann', 'ann'), (3, '3', 'Club', 'club');
             INSERT INTO ZSTATUS VALUES
                 (1, 's1', 700000000, '<p>hi</p>', 'direct', NULL, 2, CAST('[{\"acct\":\"me\"}]' AS BLOB), CAST('[{\"kind\":\"image\"}]' AS BLOB)),
                 (2, 's2', 700000001, '<p>post</p>', 'public', NULL, 1, CAST('[]' AS BLOB), NULL),
                 (3, 's3', 700000002, '<p>news</p>', 'public', NULL, 3, NULL, NULL);",
        )
        .database(
            &format!("{GROUPS}/TRUTH/chat/v1/a/ChatModel.sqlite"),
            "CREATE TABLE ZMANAGEDEVENTBASE(Z_PK INTEGER PRIMARY KEY, ZMESSAGEID, ZCREATEDAT, ZTYPE, ZCONTENT, ZCHATID,
                 ZACCOUNTID, ZACCOUNTID1);
             CREATE TABLE ZMANAGEDATTACHMENT(ZMESSAGE, ZTYPE);
             CREATE TABLE ZMANAGEDCHAT(ZSERVERID, ZOWNEDBYACCOUNTID, ZOTHERACCOUNTID);
             CREATE TABLE ZMANAGEDACCOUNT(Z_PK INTEGER PRIMARY KEY, ZSERVERID, ZDISPLAYNAME, ZACCT);
             INSERT INTO ZMANAGEDACCOUNT VALUES (1, '2', 'Ann', 'ann');
             INSERT INTO ZMANAGEDCHAT VALUES ('c1', '1', '2');
             INSERT INTO ZMANAGEDATTACHMENT VALUES (3, 'image');
             INSERT INTO ZMANAGEDEVENTBASE VALUES (1, NULL, 699999999, 'memberJoined', NULL, 'c1', '2', NULL),
                 (2, 'm1', 700000000, 'message', '<p>hi</p>', 'c1', NULL, '2'), (3, 'm2', 700000001, 'message', NULL, 'c1', NULL, '1');",
        )
        .database(
            &format!("{APPS}/MEWE/Documents/sgrouplesdb.sqlite"),
            "CREATE TABLE ZCHATMESSAGE(Z_PK INTEGER PRIMARY KEY, ZMESSAGEID, ZDATE, ZTEXT, ZTHREADID, ZSENDER);
             CREATE TABLE ZCHATATTACHMENT(ZCHATMESSAGE, ZATYPE);
             CREATE TABLE ZUSER(Z_PK INTEGER PRIMARY KEY, ZUSERID, ZNAME, ZHANDLE, ZCURRENTUSER);
             CREATE TABLE ZCURRENTUSER(Z_PK INTEGER PRIMARY KEY, ZUSER, ZPRIMARYPHONE);
             CREATE TABLE ZGROUP(Z_PK INTEGER PRIMARY KEY, ZNAME, ZGROUPID);
             INSERT INTO ZUSER VALUES (1, 'u1', 'Me', 'me', 1), (2, 'u2', 'Ann Lee', 'ann', NULL);
             INSERT INTO ZCURRENTUSER VALUES (1, 1, '+15550100002');
             INSERT INTO ZGROUP VALUES (1, 'Club', 'g1');
             INSERT INTO ZCHATATTACHMENT VALUES (2, 'photo');
             INSERT INTO ZCHATMESSAGE VALUES (1, 'm1', 700000000, 'hi', 't1', 'u2'), (2, 'm2', 700000001, '', 't1', 'u1'),
                 (3, 'm3', 700000002, 'https://www.openstreetmap.org/?mlat=22.5&mlon=114.1&zoom=17', 't1', 'u2');",
        )
        .database(
            &format!("{APPS}/TINDER/{support}/Tinder/Tinder2.sqlite"),
            "CREATE TABLE ZMESSAGE(Z_PK INTEGER PRIMARY KEY, ZMESSAGEID, ZCREATED, ZTEXT, ZFROMUSERID, ZMATCH);
             CREATE TABLE ZUSER(Z_PK INTEGER PRIMARY KEY, ZUSERID, ZFIRSTNAME, ZISCURRENTUSER);
             CREATE TABLE ZMATCH(Z_PK INTEGER PRIMARY KEY, ZMATCHID, ZUSER, ZCREATED);
             INSERT INTO ZUSER VALUES (1, 'u1', 'Me', 1), (2, 'u2', 'Ann', 0);
             INSERT INTO ZMATCH VALUES (1, 'h1', 2, 690000000);
             INSERT INTO ZMESSAGE VALUES (1, 'm1', 700000000, 'hi', 'u2', 1), (2, 'm2', 700000001, 'yo', 'u1', 1);",
        )
        .file(
            &format!("{APPS}/GPT/{support}/conversations-1/a.json"),
            r#"{"id":"c1","title":"行程","tree":{"storage":[{"content":{"created_at":700000000.5,"content":{"id":"m1",
                "author":{"role":"user"},"create_time":1700000000.5,"content":{"content_type":"text","parts":["推荐路线"]}}}},
                {"content":{"content":{"id":"m2","author":{"role":"assistant"},"content":{"parts":["好的"]}}}}]}}"#,
        )
        .database(
            &format!("{APPS}/CLAUDE/{support}/ClaudeCache/cache_1.sqlite"),
            "CREATE TABLE conversations(id, name);
             CREATE TABLE messages(id, createdAt, conversationId, sender, content);
             INSERT INTO conversations VALUES ('c1', '笔记');
             INSERT INTO messages VALUES ('m1', '2023-11-14T22:13:20Z', 'c1', 'human', '[{\"type\":\"text\",\"text\":\"总结一下\"}]');",
        )
        .plist(
            &format!("{APPS}/X/Library/Caches/com.atebits.tweetie.direct-message.cache/1"),
            "<dict><key>cachedUserByUserID</key><dict><key>1</key><dict><key>userID</key><integer>1</integer>
             <key>fullName</key><string>Me</string></dict><key>2</key><dict><key>userID</key><integer>2</integer>
             <key>fullName</key><string>Ann</string><key>username</key><string>ann</string></dict></dict>
             <key>inbox</key><dict><key>context</key><dict><key>userID</key><integer>1</integer></dict>
             <key>trusted_conversations_timeline</key><dict><key>conversations</key><array><dict>
               <key>identifier</key><dict><key>canonicalID</key><string>1-2</string></dict>
               <key>participants</key><array><dict><key>participatingUser</key><dict><key>userID</key><integer>2</integer>
                 <key>fullName</key><string>Ann</string></dict></dict></array>
               <key>entries</key><array><dict><key>time</key><date>2023-11-14T22:13:20Z</date>
                 <key>sender</key><dict><key>userID</key><integer>2</integer><key>fullName</key><string>Ann</string></dict>
                 <key>displayText</key><string>hi</string></dict>
                 <dict><key>time</key><date>2023-11-14T22:13:21Z</date>
                 <key>sender</key><dict><key>userID</key><integer>1</integer></dict>
                 <key>displayText</key><string>yo</string></dict></array></dict></array></dict></dict></dict>",
        )
        .database(
            &format!("{APPS}/MEGA/Documents/karere-1.db"),
            "CREATE TABLE history(msgid, ts, chatid, userid, data, is_encrypted);
             CREATE TABLE chats(chatid, title, peer);
             CREATE TABLE contacts(userid, email, since);
             CREATE TABLE vars(name, value);
             INSERT INTO vars VALUES ('my_handle', 1);
             INSERT INTO contacts VALUES (2, 'ann@example.com', 1600000000);
             INSERT INTO chats VALUES (7, '', 2);
             INSERT INTO history VALUES (1, 1700000000, 7, 2, CAST('hi' AS BLOB), 0);",
        )
        .database(
            &format!("{APPS}/PAN/Documents/mbox_main.sqlite"),
            "CREATE TABLE mbox_msg(time, content, msguk, is_receive, username, path);
             CREATE TABLE mbox_friendlist(uk, uname, displayname, nickname);
             INSERT INTO mbox_friendlist VALUES (9, 'ann', '安', NULL);
             INSERT INTO mbox_msg VALUES (1700000000, '文件发你了', 9, 1, 'ann', NULL);",
        )
}
