//! Devices with the apps of `messengers`, `line` and `encrypted`.

use super::{hex, Device, APPS, GROUPS};

pub fn line(device: Device) -> Device {
    let store = format!("{GROUPS}/LINE/Library/Application Support/PrivateStore/P_u1");
    device
        .file(&format!("{store}/Message Attachments/u2/902.jpg"), b"jpeg")
        .database(
            &format!("{store}/Messages/Line.sqlite"),
            "CREATE TABLE ZMESSAGE(Z_PK INTEGER PRIMARY KEY, ZID, ZTIMESTAMP, ZTEXT, ZSENDER, ZCHAT, ZCONTENTTYPE,
                 ZCONTENTMETADATA);
             CREATE TABLE ZUSER(Z_PK INTEGER PRIMARY KEY, ZMID, ZNAME, ZCUSTOMNAME, ZISBLOCKED);
             CREATE TABLE ZCHAT(Z_PK INTEGER PRIMARY KEY, ZMID);
             CREATE TABLE ZGROUP(Z_PK INTEGER PRIMARY KEY, ZID, ZNAME);
             INSERT INTO ZUSER VALUES (1, 'u2', 'Ann', '安', 0);
             INSERT INTO ZCHAT VALUES (1, 'u2'), (2, 'c3');
             INSERT INTO ZGROUP VALUES (1, 'c3', '同学');
             INSERT INTO ZMESSAGE VALUES
                 (1, 901, 1700000000123, '你好', 1, 1, 0, NULL),
                 (2, 902, 1700000001000, NULL, NULL, 1, 1, NULL),
                 (3, 903, 1700000002000, '到了', 1, 2, 0, NULL),
                 (4, 904, 1700000003000, NULL, NULL, 1, 6, NULL);",
        )
}

pub fn kik(device: Device) -> Device {
    let directory = format!("{GROUPS}/KIK/cores/private/ab");
    device
        .file(&format!("{directory}/content_manager/data_cache/F1"), b"jpeg")
        .database(
            &format!("{directory}/kik.sqlite"),
            "CREATE TABLE ZKIKMESSAGE(Z_PK INTEGER PRIMARY KEY, ZTIMESTAMP, ZBODY, ZTYPE, ZUSER);
             CREATE TABLE ZKIKUSER(Z_PK INTEGER PRIMARY KEY, ZDISPLAYNAME, ZUSERNAME, ZJID);
             CREATE TABLE ZKIKATTACHMENT(Z_PK INTEGER PRIMARY KEY, ZMESSAGE, ZCONTENT);
             INSERT INTO ZKIKUSER VALUES (1, 'Ann', 'ann', 'ann@talk.kik.com');
             INSERT INTO ZKIKATTACHMENT VALUES (1, 2, 'F1');
             INSERT INTO ZKIKMESSAGE VALUES (1, 700000000, 'hi', 1, 1), (2, 700000001, NULL, 2, 1);",
        )
}

pub fn viber(device: Device) -> Device {
    let directory = format!("{GROUPS}/VIBER/com.viber");
    device
        .file(&format!("{APPS}/com.viber/Documents/Attachments/a.jpg"), b"jpeg")
        .database(
            &format!("{directory}/database/Contacts.data"),
            "CREATE TABLE ZVIBERMESSAGE(Z_PK INTEGER PRIMARY KEY, ZDATE, ZTEXT, ZSTATE, ZCONVERSATION, ZPHONENUMINDEX,
                 ZATTACHMENT, ZLOCATION, ZSYSTEMTYPE);
             CREATE TABLE ZCONVERSATION(Z_PK INTEGER PRIMARY KEY, ZNAME, ZINTERLOCUTOR);
             CREATE TABLE ZMEMBER(Z_PK INTEGER PRIMARY KEY, ZDISPLAYFULLNAME, ZNAME);
             CREATE TABLE ZATTACHMENT(Z_PK INTEGER PRIMARY KEY, ZNAME, ZTYPE);
             CREATE TABLE ZVIBERLOCATION(Z_PK INTEGER PRIMARY KEY, ZLATITUDE, ZLONGITUDE);
             CREATE TABLE ZRECENT(Z_PK INTEGER PRIMARY KEY, ZDATE, ZDURATION, ZCALLTYPE, ZRECENTSLINE);
             CREATE TABLE ZRECENTSLINE(Z_PK INTEGER PRIMARY KEY, ZPHONENUMBER);
             CREATE TABLE ZABCONTACT(Z_PK INTEGER PRIMARY KEY, ZMAINNAME, ZCONTACTID);
             CREATE TABLE ZABCONTACTNUMBER(Z_PK INTEGER PRIMARY KEY, ZCONTACT, ZPHONE);
             INSERT INTO ZMEMBER VALUES (1, 'Ann Lee', NULL);
             INSERT INTO ZCONVERSATION VALUES (1, NULL, 1);
             INSERT INTO ZATTACHMENT VALUES (1, 'a.jpg', 'picture');
             INSERT INTO ZVIBERMESSAGE VALUES (1, 700000000, 'hi', 'received', 1, 1, NULL, NULL, NULL),
                 (2, 700000001, NULL, 'delivered', 1, NULL, 1, NULL, NULL);
             INSERT INTO ZRECENTSLINE VALUES (1, '+15550100001');
             INSERT INTO ZRECENT VALUES (1, 700000002, 30, 'incoming_with_video', 1);
             INSERT INTO ZABCONTACT VALUES (1, 'Ann Lee', 'C1');
             INSERT INTO ZABCONTACTNUMBER VALUES (1, 1, '+15550100001');",
        )
        .database(
            &format!("{directory}/settings/Settings.data"),
            "CREATE TABLE Data(key, value);
             INSERT INTO Data VALUES ('_myUserName', '我'), ('_myFormattedPhoneNumber', '+86 138 0013 8000'),
                 ('_registrationDate', 1600000000);",
        )
}

pub fn slack(device: Device) -> Device {
    device
        .database(
            &format!("{GROUPS}/SLACK/T1/ModelDatabase/db.sqlite"),
            "CREATE TABLE ZCOREDATAMESSAGE(Z_PK INTEGER PRIMARY KEY, ZTIMESTAMP, ZTEXT, ZUSERID, ZCONVERSATIONID);
             CREATE TABLE ZCOREDATAUSER(Z_PK INTEGER PRIMARY KEY, ZREALNAME, ZNAME, ZEMAIL, ZISME, ZTSID);
             CREATE TABLE ZCOREDATACONVERSATION(Z_PK INTEGER PRIMARY KEY, ZNAME, ZTSID, ZIMUSERID);
             INSERT INTO ZCOREDATAUSER VALUES (1, 'Me', 'me', 'me@example.com', 1, 'U1'), (2, 'Ann', 'ann', NULL, 0, 'U2');
             INSERT INTO ZCOREDATACONVERSATION VALUES (1, NULL, 'D1', 'U2'), (2, 'general', 'C1', NULL);
             INSERT INTO ZCOREDATAMESSAGE VALUES (1, 1700000000.5, 'hi', 'U2', 'D1'), (2, 1700000001.0, 'all', 'U1', 'C1');",
        )
        .database(
            &format!("{APPS}/SLACK/Library/Application Support/Slack/a/b/main_db"),
            "CREATE TABLE ZSLKMESSAGE(Z_PK INTEGER PRIMARY KEY, ZTIMESTAMP, ZTEXT, ZUSERID, ZCHANNELID);
             CREATE TABLE ZSLKCOREDATAUSER(Z_PK INTEGER PRIMARY KEY, ZREALNAME, ZNAME, ZPHONE, ZTSID);
             CREATE TABLE ZSLKBASECHANNEL(Z_PK INTEGER PRIMARY KEY, ZNAME, ZTSID, ZTSID1);
             CREATE TABLE ZSLKTEAM(Z_PK INTEGER PRIMARY KEY, ZAUTHUSERID, ZTSID);
             INSERT INTO ZSLKCOREDATAUSER VALUES (1, 'Me', 'me', NULL, 'U1'), (2, 'Bob', 'bob', NULL, 'U3');
             INSERT INTO ZSLKTEAM VALUES (1, 'U1', 'T1');
             INSERT INTO ZSLKBASECHANNEL VALUES (1, 'random', NULL, 'C2');
             INSERT INTO ZSLKMESSAGE VALUES (1, '1700000002.0001', 'old', 'U3', 'C2'), (2, '1700000003.0001', 'mine', 'U1', 'C2');",
        )
}

pub fn google(device: Device) -> Device {
    device
        .database(
            &format!("{GROUPS}/VOICE/Library/Application Support/100/threadingStore.sqlite"),
            "CREATE TABLE ThreadItem(threadItemKey, threadItemType, threadKey, threadType, itemType, timestamp,
                 messageText, senderPhoneNumber, duration, isDeleted, sortID);
             CREATE TABLE Thread(threadKey, threadType, groupName);
             CREATE TABLE ThreadParticipant(threadKey, threadType, phoneNumberE164);
             CREATE TABLE Participant(phoneNumberE164, isBlocked);
             CREATE TABLE Transcript(threadItemKey, threadItemType, text);
             INSERT INTO Thread VALUES ('t1', 1, NULL);
             INSERT INTO ThreadParticipant VALUES ('t1', 1, '+15550100001');
             INSERT INTO Participant VALUES ('+15550100001', 0);
             INSERT INTO Transcript VALUES ('i3', 1, 'call me');
             INSERT INTO ThreadItem VALUES ('i1', 1, 't1', 1, 'SmsIn', 1700000000000, 'hi', '+15550100001', NULL, 0, 1),
                 ('i2', 1, 't1', 1, 'MissedCall', 1700000001000, NULL, '+15550100001', 0, 0, 2),
                 ('i3', 1, 't1', 1, 'Voicemail', 1700000002000, '', '+15550100001', 9, 0, 3);",
        )
        .database(
            &format!("{APPS}/CHAT/Documents/user_accounts/100/dynamite.db"),
            "CREATE TABLE topic_messages(id, create_time, text_body, creator_id, group_id);
             CREATE TABLE users(user_id, name, email);
             CREATE TABLE Groups(group_id, name);
             INSERT INTO users VALUES ('100', 'Me', NULL), ('200', 'Ann', 'ann@example.com');
             INSERT INTO Groups VALUES ('g1', 'Team');
             INSERT INTO topic_messages VALUES ('m1', 1700000000000000, 'hi', '200', 'g1'),
                 ('m2', 1700000001000000, 'yes', '100', 'g1');",
        )
        .database(
            &format!("{APPS}/DUO/Library/Application Support/DataStore"),
            "CREATE TABLE call_history(call_history_timestamp, call_history_duration, call_history_is_outgoing_call,
                 call_history_is_video_call, call_history_other_user_id);
             CREATE TABLE contact(contact_id, contact_name, contact_reg_data_timestamp);
             INSERT INTO contact VALUES ('+15550100001', 'Ann', 1600000000000000);
             INSERT INTO call_history VALUES (1700000000, 61, 1, 1, '+15550100001');",
        )
}

pub fn groupme(device: Device) -> Device {
    device
        .plist(
            &format!("{APPS}/GROUPME/Library/Preferences/com.groupme.iphone-app.plist"),
            "<dict><key>userId</key><string>7</string><key>user</key><dict><key>name</key><string>Me</string>
             <key>phone_number</key><string>+15550100002</string></dict></dict>",
        )
        .database(
            &format!("{APPS}/GROUPME/Library/Application Support/GroupMe.sqlite"),
            "CREATE TABLE ZGMMESSAGE(Z_PK INTEGER PRIMARY KEY, ZSOURCEGUID, ZCREATEDAT, ZMESSAGE, ZUSERID, ZNAME, ZSYSTEM,
                 ZGROUP, ZUSER);
             CREATE TABLE ZGMCHAT(Z_PK INTEGER PRIMARY KEY, ZNAME, ZCHATID, ZCREATEDAT, ZCREATORID);
             CREATE TABLE ZGMATTACHMENT(Z_PK INTEGER PRIMARY KEY, ZMESSAGE, ZTYPE, ZLAT, ZLNG);
             CREATE TABLE ZGMMEMBER(Z_PK INTEGER PRIMARY KEY, ZGROUP, ZNAME);
             CREATE TABLE ZGMRELATIONSHIP(Z_PK INTEGER PRIMARY KEY, ZNAME, ZPHONENUMBER, ZUSERID);
             INSERT INTO ZGMCHAT VALUES (1, 'Hikers', '55', 690000000, '8');
             INSERT INTO ZGMMEMBER VALUES (1, 1, 'Ann'), (2, 1, 'Me');
             INSERT INTO ZGMATTACHMENT VALUES (1, 2, 'location', 22.5, 114.1);
             INSERT INTO ZGMRELATIONSHIP VALUES (1, 'Ann', '+15550100001', '8');
             INSERT INTO ZGMMESSAGE VALUES (1, 'G1', 700000000, 'go?', '8', 'Ann', 0, 1, NULL),
                 (2, 'G2', 700000001, NULL, '7', 'Me', 0, 1, NULL),
                 (3, 'G3', 700000002, 'Ann joined', 'system', 'GroupMe', 1, 1, NULL);",
        )
}

pub fn potato(device: Device) -> Device {
    let documents = format!("{GROUPS}/POTATO/Documents");
    let place = [
        &[1, 0, 0, 0, 0x6e, 0xd0, 0x9e, 0x0c, 16, 0, 0, 0][..],
        &22.5_f64.to_le_bytes(),
        &114.1_f64.to_le_bytes(),
    ]
    .concat();
    let image = [&[1, 0, 0, 0, 9, 9, 9, 9][..], &0x1234_i64.to_le_bytes()].concat();
    // Text, date, group, sender and number.
    let data = b"\x01t\x01\x05hello\x01d\x02\x00\xf1\x53\x65\x02ti\x02\xce\xff\xff\xff\x02fi\x02\x07\0\0\0\x01i\x02\x05\0\0\0";
    device
        .file(
            &format!("{documents}/files/image-remote-1234/image.jpg"),
            b"jpeg",
        )
        .database(
            &format!("{documents}/shareDialogList.db"),
            "CREATE TABLE share_dialog_list_users_v10(typeId, userInfosJson);
             INSERT INTO share_dialog_list_users_v10 VALUES (2, '[{\"groupId\":50,\"title\":\"工作群\"}]');",
        )
        .database(
            &format!("{documents}/tgdata.db"),
            &format!(
                "CREATE TABLE users_v29(uid, first_name, last_name, username, phone_number, last_seen);
                 CREATE TABLE media_cache_v29(media_type, media_id);
                 CREATE TABLE messages_v29(mid, date, message, outgoing, cid, from_id, media BLOB);
                 CREATE TABLE channel_messages_v29(mid, data BLOB);
                 INSERT INTO users_v29 VALUES (7, '小', '李', 'li', '8613800138000', 1700000000);
                 INSERT INTO media_cache_v29 VALUES (2, 4660);
                 INSERT INTO messages_v29 VALUES (1, 1700000000, '在吗', 0, 7, 7, NULL),
                     (2, 1700000001, '', 1, 7, 1, x'{}'), (3, 1700000002, '', 0, 7, 7, x'{}');
                 INSERT INTO channel_messages_v29 VALUES (5, x'{}');",
                hex(&image),
                hex(&place),
                hex(data)
            ),
        )
        .database(
            &format!("{APPS}/COVERME/Documents/miliao.db"),
            "CREATE TABLE sms(SMS_field1, SMS_field2, SMS_field4, SMS_field5, SMS_field10);
             CREATE TABLE KVirtualNumberCallHistoryTable(VirtualNumberHistory_field6, VirtualNumberHistory_field7,
                 VirtualNumberHistory_field10, VirtualNumberHistory_field11);
             INSERT INTO sms VALUES (1, '+15550100001', 'c2VjcmV0', '1700000000', NULL);
             INSERT INTO KVirtualNumberCallHistoryTable VALUES ('+15550100001', 'Ann', 1700000010, 12);",
        )
}

pub fn others(device: Device) -> Device {
    device
        .database(
            &format!("{APPS}/IMO/Documents/IMODb2.sqlite"),
            "CREATE TABLE ZIMOCHATMSG(Z_PK INTEGER PRIMARY KEY, ZTS, ZTEXT, ZISSENT, ZBUID, ZA_UID, ZALIAS);
             CREATE TABLE ZIMOCONTACT(Z_PK INTEGER PRIMARY KEY, ZBUID, ZDISPLAY, ZPHONE);
             INSERT INTO ZIMOCONTACT VALUES (1, 'b1', 'Ann', '+15550100001');
             INSERT INTO ZIMOCHATMSG VALUES (1, 1700000000000000000, 'hi', 0, 'b1', 'b1', 'Ann');
             CREATE TABLE ZIMOKEYVAL(ZKEY, ZSTRING_VAL);
             INSERT INTO ZIMOKEYVAL VALUES ('imo_account_alias', 'Me'), ('imo_account_uid', 'b9');",
        )
        .database(
            &format!("{GROUPS}/ZANGI/zangidb1.sqlite"),
            "CREATE TABLE ZZANGIMESSAGE(Z_PK INTEGER PRIMARY KEY, ZMESSAGEID, ZMESSAGETIME, ZMESSAGE, ZISRECEIVED, ZFROM,
                 ZCONVERSATION, ZTYPE);
             CREATE TABLE ZCONTACTNUMBER(Z_PK INTEGER PRIMARY KEY, ZFULLNUMBER);
             CREATE TABLE ZCONVERSATION(Z_PK INTEGER PRIMARY KEY, ZUID, ZGROUPNAME, ZMEMBER);
             CREATE TABLE ZCONTACT(Z_PK INTEGER PRIMARY KEY, ZFIRSTNAME, ZLASTNAME, ZIDENTIFIRE);
             CREATE TABLE Z_4CONTACTNUMBER(Z_4CONTACT, Z_5CONTACTNUMBER);
             CREATE TABLE ZUSER(Z_PK INTEGER PRIMARY KEY, ZNUMBER, ZNAME);
             INSERT INTO ZCONTACTNUMBER VALUES (1, '+15550100001');
             INSERT INTO ZCONVERSATION VALUES (1, 11, NULL, 1);
             INSERT INTO ZCONTACT VALUES (1, 'Ann', 'Lee', 'Z1');
             INSERT INTO Z_4CONTACTNUMBER VALUES (1, 1);
             INSERT INTO ZUSER VALUES (1, '+15550109999', 'Me');
             INSERT INTO ZZANGIMESSAGE VALUES (1, 'z1', 700000000, 'hi', 1, 1, 1, 0);",
        )
        .database(
            &format!("{GROUPS}/BURNER/Phoenix.sqlite"),
            "CREATE TABLE ZMESSAGE(Z_PK INTEGER PRIMARY KEY, ZMESSAGEID, ZDATECREATED, ZBODY, ZDIRECTION, ZTYPE, ZSTATE,
                 ZBURNERID, ZMESSAGETHREAD);
             CREATE TABLE ZMESSAGETHREAD(Z_PK INTEGER PRIMARY KEY, ZMESSAGETHREADID, ZCONTACT);
             CREATE TABLE ZCONTACT(Z_PK INTEGER PRIMARY KEY, ZNAME, ZPHONENUMBER, ZCONTACTID, ZBLOCKED);
             CREATE TABLE ZBURNER(Z_PK INTEGER PRIMARY KEY, ZNAME, ZPHONENUMBER, ZBURNERID, ZDATECREATED);
             CREATE TABLE ZUSER(Z_PK INTEGER PRIMARY KEY, ZPHONENUMBER, ZUSERID, ZDATECREATED);
             INSERT INTO ZCONTACT VALUES (1, 'Ann', '+15550100001', 'C1', 0);
             INSERT INTO ZMESSAGETHREAD VALUES (1, 'T1', 1);
             INSERT INTO ZBURNER VALUES (1, 'work', '+15550108888', 'B1', 690000000);
             INSERT INTO ZUSER VALUES (1, '+15550109999', 'U1', 680000000);
             INSERT INTO ZMESSAGE VALUES (1, 'M1', 700000000, 'hi', 1, 2, 3, 'B1', 1), (2, 'M2', 700000001, NULL, 2, 1, 4, 'B1', 1);",
        )
        .database(
            &format!("{GROUPS}/TELEGUARD/Library/teleguard_database.db"),
            "CREATE TABLE messages(createDate, content, chatId, sender, type);
             CREATE TABLE contacts(serverId, alias, info, lastActivityTime);
             CREATE TABLE service(id, data);
             INSERT INTO service VALUES ('user', '{\"serverId\":\"S1\",\"alias\":\"me\",\"personalId\":\"P1\"}');
             INSERT INTO contacts VALUES ('S2', 'Ann', NULL, 1700000000000);
             INSERT INTO messages VALUES (1700000000000, 'hi', 'S2', 'S2', 'TEXT'), (1700000001000, 'yo', 'S2', 'S1', 'TEXT');",
        )
        .database(
            &format!("{GROUPS}/WIRE/AccountData/A/store/store.wiredatabase"),
            "CREATE TABLE ZMESSAGE(Z_PK INTEGER PRIMARY KEY, ZSERVERTIMESTAMP, ZNORMALIZEDTEXT, ZSENDER, ZCACHEDCATEGORY,
                 ZVISIBLEINCONVERSATION, ZHIDDENINCONVERSATION);
             CREATE TABLE ZUSER(Z_PK INTEGER PRIMARY KEY, ZNAME, ZHANDLE, ZREMOTEIDENTIFIER_DATA);
             CREATE TABLE ZSESSION(ZSELFUSER);
             CREATE TABLE ZCONVERSATION(Z_PK INTEGER PRIMARY KEY, ZUSERDEFINEDNAME, ZONEONONEUSER);
             INSERT INTO ZSESSION VALUES (1);
             INSERT INTO ZUSER VALUES (1, 'Me', 'me', x'01'), (2, 'Ann', 'ann', x'02');
             INSERT INTO ZCONVERSATION VALUES (1, NULL, 2);
             INSERT INTO ZMESSAGE VALUES (1, 700000000, 'hi', 2, 2, 1, NULL), (2, 700000001, 'gone', 1, 2, NULL, 1);",
        )
        .database(
            &format!("{APPS}/PINGER/Documents/Messaging_1.sqlite"),
            "CREATE TABLE ZCOMMUNICATIONCD(Z_PK INTEGER PRIMARY KEY, ZTIMECREATED, ZTEXT, ZCONVERSATION);
             CREATE TABLE ZCONVERSATIONCD(Z_PK INTEGER PRIMARY KEY, ZDISPLAYNAME);
             INSERT INTO ZCONVERSATIONCD VALUES (1, 'Ann');
             INSERT INTO ZCOMMUNICATIONCD VALUES (1, 1700000000, 'hi', 1);",
        )
        .database(
            &format!("{APPS}/RONG/Library/Application Support/RongCloud/appkey/u1/storage"),
            "CREATE TABLE RCT_MESSAGE(target_id, sender_id, send_time, clazz_name, content, extra_column5);
             INSERT INTO RCT_MESSAGE VALUES
                 ('u2', 'u2', 1700000000000, 'RC:TxtMsg', '{\"content\":\"你好\",\"user\":{\"name\":\"安\"}}', 'R1'),
                 ('u2', 'u1', 1700000001000, 'RC:ImgMsg', '{\"imageUri\":\"https://example.com/a\"}', 'R2');",
        )
}

pub fn encrypted(device: Device) -> Device {
    let key = "<dict><key>agrp</key><string>U68MSDN6DR.org.whispersystems.signal</string>
               <key>acct</key><string>GRDBDatabaseCipherKeySpec</string><key>v_Data</key><data>AQI=</data></dict>
               <dict><key>agrp</key><string>T.com.loki-project.loki-messenger</string>
               <key>acct</key><string>GRDBDatabaseCipherKeySpec</string><key>v_Data</key><data>AQI=</data></dict>";
    device
        .plist(
            "extra/KeychainDump/backup_keychain_v2.plist",
            &format!("<dict><key>genp</key><array>{key}</array></dict>"),
        )
        .file(&format!("{GROUPS}/SIGNAL/Attachments/a/1.jpg"), b"jpeg")
        .database(
            &format!("{GROUPS}/SIGNAL/grdb/signal.sqlite"),
            "CREATE TABLE model_TSInteraction(id INTEGER PRIMARY KEY, uniqueId, timestamp, body, recordType, uniqueThreadId,
                 authorUUID, wasRemotelyDeleted);
             CREATE TABLE model_TSThread(id INTEGER PRIMARY KEY, uniqueId, contactUUID, groupModel, creationDate);
             CREATE TABLE model_OWSUserProfile(recipientUUID, profileName, familyName);
             CREATE TABLE model_TSAttachment(albumMessageId, localRelativeFilePath, contentType);
             CREATE TABLE model_SignalRecipient(id INTEGER PRIMARY KEY, recipientPhoneNumber, recipientUUID);
             INSERT INTO model_OWSUserProfile VALUES ('A1', 'Ann', 'Lee');
             INSERT INTO model_TSThread VALUES (1, 'T1', 'A1', NULL, 1690000000);
             INSERT INTO model_TSAttachment VALUES ('M2', '/a/1.jpg', 'image/jpeg');
             INSERT INTO model_SignalRecipient VALUES (1, '+15550100001', 'A1');
             INSERT INTO model_TSInteraction VALUES (1, 'M1', 1700000000000, 'hi', 19, 'T1', 'A1', 0),
                 (2, 'M2', 1700000001000, NULL, 21, 'T1', NULL, 0);",
        )
        .database(
            &format!("{GROUPS}/SESSION/database/Session.sqlite"),
            "CREATE TABLE interaction(id INTEGER PRIMARY KEY, timestampMs, body, variant, authorId, threadId);
             CREATE TABLE profile(id, name, nickname);
             CREATE TABLE contact(id, isBlocked);
             INSERT INTO profile VALUES ('05a', 'Ann', NULL);
             INSERT INTO contact VALUES ('05a', 0);
             INSERT INTO interaction VALUES (1, 1700000000000, 'hi', 0, '05a', '05a'), (2, 1700000001000, 'yo', 1, '05b', '05a');",
        )
        // Its password is not in the dump.
        .database(
            &format!("{GROUPS}/SIMPLEX/simplex_v1_chat.db"),
            "CREATE TABLE chat_items(chat_item_id INTEGER PRIMARY KEY, item_ts);",
        )
}
