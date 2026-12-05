use lovelycarve_ios::{
    protobuf::{encode, Field},
    segb,
    testing::{self, Device},
};

use super::plugin;

const LIBRARY: &str = "private/var/mobile/Library";

fn seconds(time: f64) -> Field<'static> {
    Field::Fixed64(time.to_bits())
}

fn text(text: &str) -> Field<'_> {
    Field::Bytes(text.as_bytes())
}

fn habits(device: Device) -> Device {
    device
        .database(
            &format!("{LIBRARY}/Shortcuts/Shortcuts.sqlite"),
            "CREATE TABLE ZSHORTCUT(Z_PK INTEGER PRIMARY KEY, ZNAME, ZCREATIONDATE, ZLASTRUNEVENTDATE, ZRUNEVENTSCOUNT,
                 ZACTIONCOUNT, ZTOMBSTONED, ZWORKFLOWID);
             CREATE TABLE ZSHORTCUTRUNEVENT(Z_PK INTEGER PRIMARY KEY, ZDATE, ZSHORTCUT, ZSOURCE);
             INSERT INTO ZSHORTCUT VALUES (1, '回家', 690000000, 700000000, 1, 3, 0, 'W1');
             INSERT INTO ZSHORTCUTRUNEVENT VALUES (1, 700000000, 1, 'widget');",
        )
        .plist(
            &format!("{LIBRARY}/Preferences/com.apple.mobiletimerd.plist"),
            "<dict><key>MTAlarms</key><dict><key>MTAlarms</key><array><dict><key>$MTAlarm</key><dict>
             <key>MTAlarmHour</key><integer>7</integer><key>MTAlarmMinute</key><integer>5</integer>
             <key>MTAlarmTitle</key><string>起床</string><key>MTAlarmEnabled</key><true/>
             <key>MTAlarmFireDate</key><date>2023-11-14T22:13:20Z</date></dict></dict></array></dict></dict>",
        )
        .database(
            &format!("{LIBRARY}/Recents/Recents"),
            "CREATE TABLE recents(last_date, sending_address, original_source, count);
             CREATE TABLE contacts(recent_id, kind, address, display_name);
             INSERT INTO recents VALUES (1700000000000, 'me@example.com', 'com.apple.mobilemail', 2);
             INSERT INTO contacts VALUES (1, 'email', 'ann@example.com', 'Ann');",
        )
        .file(
            &format!("{LIBRARY}/Keyboard/en_US-dynamic.lm/dynamic-lexicon.dat"),
            "DynamicDictionary-9\0\u{1}rendezvous\0\u{2}微信\0",
        )
        .database(
            &format!("{LIBRARY}/KeyboardServices/TextReplacements.db"),
            "CREATE TABLE ZTEXTREPLACEMENTENTRY(Z_PK INTEGER PRIMARY KEY, ZPHRASE, ZSHORTCUT, ZTIMESTAMP, ZWASDELETED);
             INSERT INTO ZTEXTREPLACEMENTENTRY VALUES (1, '在路上了', 'zls', 700000000, 0);",
        )
        .database(
            &format!("{LIBRARY}/Caches/com.apple.parsecd/EngagedCompletions/Cache.db"),
            "CREATE TABLE completion_cache_engagement(engagement_date, input, completion);
             INSERT INTO completion_cache_engagement VALUES (700000000, 'wea', 'weather');",
        )
        .plist(
            "private/var/mobile/Media/PhotoData/Caches/search/RecentSearches.plist",
            "<array><dict><key>SearchText</key><string>海边</string></dict></array>",
        )
        .plist(
            &format!("{LIBRARY}/Preferences/com.apple.Music.plist"),
            "<dict><key>recentSearchTerms</key><array><string>钢琴</string></array></dict>",
        )
}

fn knowledge(device: Device) -> Device {
    device.database(
        &format!("{LIBRARY}/CoreDuet/Knowledge/knowledgeC.db"),
        "CREATE TABLE ZOBJECT(Z_PK INTEGER PRIMARY KEY, ZSTREAMNAME, ZSTARTDATE, ZENDDATE, ZVALUESTRING,
             ZVALUEINTEGER, ZSOURCE, ZSTRUCTUREDMETADATA);
         CREATE TABLE ZSOURCE(Z_PK INTEGER PRIMARY KEY, ZDEVICEID);
         CREATE TABLE ZSTRUCTUREDMETADATA(Z_PK INTEGER PRIMARY KEY, Z_DKNOWPLAYINGMETADATAKEY__TITLE,
             Z_DKNOWPLAYINGMETADATAKEY__ARTIST, Z_DKNOWPLAYINGMETADATAKEY__DURATION,
             Z_DKAPPLICATIONACTIVITYMETADATAKEY__TITLE, Z_DKLOCATIONAPPLICATIONACTIVITYMETADATAKEY__DISPLAYNAME,
             Z_DKLOCATIONAPPLICATIONACTIVITYMETADATAKEY__LATITUDE, Z_DKLOCATIONAPPLICATIONACTIVITYMETADATAKEY__LONGITUDE,
             Z_DKDIGITALHEALTHMETADATAKEY__WEBPAGEURL, Z_DKINTENTMETADATAKEY__INTENTCLASS,
             Z_DKNOTIFICATIONUSAGEMETADATAKEY__BUNDLEID);
         INSERT INTO ZSOURCE VALUES (1, NULL), (2, 'IPAD');
         INSERT INTO ZSTRUCTUREDMETADATA VALUES (1, '歌曲', '歌手', 200.5, NULL, NULL, NULL, NULL, NULL, NULL, NULL),
             (2, NULL, NULL, NULL, '购物清单', NULL, NULL, NULL, NULL, NULL, NULL),
             (3, NULL, NULL, NULL, NULL, '公园', 22.5, 114.1, NULL, NULL, NULL),
             (4, NULL, NULL, NULL, NULL, NULL, NULL, NULL, 'https://example.com/a', NULL, NULL),
             (5, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, 'INStartCallIntent', NULL),
             (6, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, 'com.example.chat');
         INSERT INTO ZOBJECT VALUES
             (1, '/app/inFocus', 700000000, 700000060, 'com.example.chat', NULL, 1, NULL),
             (2, '/app/inFocus', 700000100, 700000160, 'com.example.notes', NULL, 2, NULL),
             (3, '/app/usage', 700000000.5, 700000060, 'com.example.chat', NULL, 1, NULL),
             (4, '/device/isLocked', 700000200, 700000300, NULL, 1, 1, NULL),
             (5, '/device/isLocked', 700000200, 700000300, NULL, 1, 2, NULL),
             (6, '/device/batteryPercentage', 700000200, 700000300, NULL, 80, 1, NULL),
             (7, '/bluetooth/isConnected', 700000400, 700000500, '耳机', 1, 1, NULL),
             (8, '/media/nowPlaying', 700000600, 700000700, 'com.apple.Music', NULL, 1, 1),
             (9, '/app/install', 700000800, 700000800, 'com.example.game', NULL, 1, NULL),
             (10, '/app/activity', 700000900, 700000900, 'com.apple.mobilenotes', NULL, 1, 2),
             (11, '/app/locationActivity', 700000901, 700000901, 'com.apple.Maps', NULL, 2, 3),
             (12, '/app/webUsage', 700000902, 700000960, 'com.example.web', NULL, 1, 4),
             (13, '/app/intents', 700000903, 700000903, 'com.apple.mobilephone', NULL, 1, 5),
             (14, '/notification/usage', 700000904, 700000904, 'DefaultAction', NULL, 1, 6),
             (15, '/notification/usage', 700000905, 700000905, 'Orb', NULL, 1, 6);",
    )
}

/// Streams only Biome has.
fn streams(device: Device) -> Device {
    let on = Field::Varint(1);
    let person = encode(&[(1, text("张三")), (2, text("+8613800138000"))]);
    let file = encode(&[(3, text("/var/mobile/Library/SMS/Attachments/a.jpg"))]);
    let from = encode(&[(1, text("from")), (2, text("ann@example.com"))]);
    let activity = "<plist version=\"1.0\"><dict><key>title</key><string>订单</string>
        <key>when</key><date>2023-11-14T22:13:20Z</date></dict></plist>";
    let interaction = "<plist version=\"1.0\"><dict><key>direction</key><integer>1</integer>
        <key>_donatedBySiri</key><false/><key>groupIdentifier</key><string>G1</string>
        <key>dateInterval</key><dict><key>NS.startDate</key><date>2023-11-14T22:13:20Z</date></dict>
        <key>intent</key><dict><key>backingStore</key><dict><key>bytes</key><data>KgkKBxIFaGVsbG8=</data></dict></dict>
        </dict></plist>";
    let entity = encode(&[(1, text("+8613800138000")), (4, text(r#"{"name":"张三"}"#))]);
    let recipient = encode(&[(1, text("recipients")), (2, Field::Bytes(&entity))]);
    let donated = encode(&[
        (2, text("INSendMessageIntent")),
        (4, text("com.example.chat")),
        (6, Field::Varint(2)),
        (8, seconds(1_700_000_000.0)),
    ]);
    let parameter = encode(&[(1, text("query")), (2, text("天气"))]);
    let shown = encode(&[(1, text("OpenPage")), (7, Field::Bytes(&parameter))]);
    let token = encode(&[(1, text("rendezvous")), (2, Field::Varint(3))]);
    let way = encode(&[(1, on), (2, on), (3, on)]);
    let logs = [
        (
            "ProactiveHarvesting.Messages",
            encode(&[
                (1, text("M1")),
                (3, seconds(700_003_000.0)),
                (10, text("看照片")),
                (11, Field::Bytes(&person)),
                (16, Field::Bytes(&file)),
                (22, Field::Varint(0)),
            ]),
        ),
        (
            "ProactiveHarvesting.Mail",
            encode(&[
                (5, text("<1@example.com>")),
                (10, Field::Bytes(&from)),
                (11, text("合同")),
                (14, text("<p>见附件</p>")),
            ]),
        ),
        (
            "ProactiveHarvesting.Notes",
            encode(&[(1, text("N1")), (5, text("清单"))]),
        ),
        (
            "App.Activity",
            encode(&[
                (1, text("com.example.shop")),
                (2, text("view")),
                (4, text("鞋")),
                (9, text("https://example.com/1")),
            ]),
        ),
        ("Safari.Navigations", encode(&[(1, text("example.com"))])),
        (
            "UniversalRecents.UserActivity.Metadata",
            encode(&[(2, text(activity)), (5, text("com.example.shop"))]),
        ),
        (
            "App.Intent",
            encode(&[
                (2, text("com.example.chat")),
                (4, text("INSendMessageIntent")),
                (8, text(interaction)),
            ]),
        ),
        (
            "App.Intents.Transcript",
            encode(&[
                (1, text("com.example.web")),
                (2, Field::Varint(3)),
                (5, Field::Bytes(&shown)),
            ]),
        ),
        (
            "Siri.Remembers.MessageHistory",
            encode(&[(1, Field::Bytes(&donated)), (2, Field::Bytes(&recipient))]),
        ),
        ("Screenshots.Screenshot", encode(&[(1, on)])),
        ("Messages.Read", encode(&[(1, text("+8613800138000"))])),
        (
            "ShareSheet.Feedback",
            encode(&[
                (2, text("com.example.chat")),
                (15, text("com.apple.mobileslideshow")),
                (20, on),
            ]),
        ),
        ("Photos.Delete", encode(&[(1, text("P1"))])),
        ("Clock.Alarm", encode(&[(2, on)])),
        (
            "LocalAuthentication.Interactive.Evaluations",
            encode(&[(3, Field::Bytes(&way))]),
        ),
        ("Device.BootSession", encode(&[(2, on)])),
        ("Device.TimeZone", encode(&[(2, text("Asia/Shanghai"))])),
        (
            "UserFocus.InferredMode",
            encode(&[(6, on), (14, text("工作"))]),
        ),
        ("Motion.Activity", encode(&[(4, on)])),
        (
            "Keyboard.TokenFrequency",
            encode(&[(1, Field::Bytes(&token)), (2, text("en_US"))]),
        ),
        ("SystemSettings.SearchTerms", encode(&[(1, text("定位"))])),
        (
            "App.Install",
            encode(&[(1, text("com.example.burn")), (5, Field::Varint(0))]),
        ),
    ];
    let device = device
        .file(&format!("{LIBRARY}/SMS/Attachments/a.jpg"), b"jpeg")
        .file(
            "private/var/mobile/Media/DCIM/100APPLE/IMG_0001.HEIC",
            b"heic",
        )
        .database(
            "private/var/mobile/Media/PhotoData/Photos.sqlite",
            "CREATE TABLE ZASSET(Z_PK INTEGER PRIMARY KEY, ZUUID, ZDIRECTORY, ZFILENAME);
             INSERT INTO ZASSET VALUES (1, 'P1', 'DCIM/100APPLE', 'IMG_0001.HEIC');",
        );
    let client = encode(&[(2, text("com.example.chat"))]);
    let event = encode(&[(1, Field::Bytes(&client)), (2, text("ACCESS-1"))]);
    let access = encode(&[
        (1, Field::Bytes(&event)),
        (2, text("kTCCServiceMicrophone")),
    ]);
    let device = device.file(
        &format!(
            "{LIBRARY}/PrivacyAccounting/Biome/com.apple.privacy.accounting.stream.tcc/local/1000"
        ),
        segb::log(&[(700_003_200.0, &access), (700_003_260.0, &access)]),
    );
    logs.into_iter().fold(device, |device, (name, entry)| {
        let path = format!("{LIBRARY}/Biome/streams/restricted/{name}/local/1000");
        device.file(&path, segb::log(&[(700_003_100.0, &entry)]))
    })
}

fn biome(device: Device) -> Device {
    let streams = format!("{LIBRARY}/Biome/streams");
    let focus = |starting, time, app| {
        encode(&[
            (1, text("com.apple.SpringBoard.transitionReason.homescreen")),
            (3, Field::Varint(starting)),
            (4, seconds(time)),
            (6, text(app)),
        ])
    };
    let stream = encode(&[(1, text("/app/inFocus"))]);
    let value = encode(&[(3, text("com.example.map"))]);
    let event = encode(&[
        (1, Field::Bytes(&stream)),
        (2, seconds(700_002_000.0)),
        (3, seconds(700_002_060.0)),
        (4, Field::Bytes(&value)),
    ]);
    let playing = encode(&[
        (2, seconds(700_002_100.0)),
        (3, Field::Varint(1)),
        (4, text("专辑")),
        (5, text("主播")),
        (6, Field::Varint(1800)),
        (8, text("节目")),
        (15, text("com.apple.podcasts")),
    ]);
    let notification = encode(&[
        (2, seconds(700_002_200.0)),
        (3, Field::Varint(1)),
        (4, text("com.example.chat")),
        (8, text("张三")),
    ]);
    let wifi = encode(&[(1, text("Cafe")), (2, Field::Varint(1))]);
    let log = |entries: &[(f64, &[u8])]| segb::log(entries);
    device
        .file(
            &format!("{streams}/restricted/App.InFocus/local/1000"),
            log(&[
                (700_001_000.0, &focus(1, 700_001_000.0, "com.example.mail")),
                (700_001_050.0, &focus(0, 700_001_050.0, "com.example.mail")),
                (700_001_060.0, &focus(1, 700_001_060.0, "com.example.web")),
            ]),
        )
        .file(
            &format!("{streams}/restricted/App.InFocus/remote/IPAD/1000"),
            log(&[(700_001_100.0, &focus(1, 700_001_100.0, "com.example.book"))]),
        )
        .file(
            &format!("{streams}/restricted/_DKEvent.App.InFocus/local/1000"),
            log(&[(700_002_000.0, &event)]),
        )
        .file(
            &format!("{streams}/restricted/Device.ScreenLocked/local/1000"),
            log(&[(700_001_000.0, &encode(&[(1, Field::Varint(0))]))]),
        )
        .file(
            &format!("{streams}/restricted/Device.Wireless.WiFi/local/1000"),
            log(&[(700_001_000.0, &wifi)]),
        )
        .file(
            &format!("{streams}/public/Media.NowPlaying/local/1000"),
            log(&[(700_002_100.0, &playing)]),
        )
        .file(
            &format!("{streams}/public/Notification/local/1000"),
            log(&[(700_002_200.0, &notification)]),
        )
}

fn people(device: Device) -> Device {
    device
        .database(
            &format!("{LIBRARY}/CoreDuet/People/interactionC.db"),
            "CREATE TABLE ZINTERACTIONS(Z_PK INTEGER PRIMARY KEY, ZSTARTDATE, ZENDDATE, ZDIRECTION, ZBUNDLEID, ZSENDER);
             CREATE TABLE ZCONTACTS(Z_PK INTEGER PRIMARY KEY, ZDISPLAYNAME, ZIDENTIFIER);
             CREATE TABLE Z_2INTERACTIONRECIPIENT(Z_2RECIPIENTS, Z_3INTERACTIONRECIPIENT);
             INSERT INTO ZCONTACTS VALUES (1, '张三', '+8613800138000'), (2, NULL, 'ann@example.com');
             INSERT INTO ZINTERACTIONS VALUES (1, 700000000, 700000000, 1, 'com.apple.MobileSMS', NULL),
                 (2, 700000100, 700000100, 0, 'com.apple.mobilephone', 1);
             INSERT INTO Z_2INTERACTIONRECIPIENT VALUES (1, 1), (2, 1);",
        )
        .plist(
            &format!("{LIBRARY}/UserNotifications/Library.plist"),
            "<dict><key>com.example.chat</key><string>DIRECTORY</string></dict>",
        )
        .plist(
            &format!("{LIBRARY}/UserNotifications/DIRECTORY/DeliveredNotifications.plist"),
            "<dict><key>$archiver</key><string>NSKeyedArchiver</string><key>$version</key><integer>100000</integer>
             <key>$top</key><dict><key>root</key><dict><key>CF$UID</key><integer>1</integer></dict></dict>
             <key>$objects</key><array><string>$null</string>
               <dict><key>$class</key><dict><key>CF$UID</key><integer>3</integer></dict>
                 <key>NS.objects</key><array><dict><key>CF$UID</key><integer>2</integer></dict></array></dict>
               <dict><key>$class</key><dict><key>CF$UID</key><integer>4</integer></dict>
                 <key>NS.keys</key><array><dict><key>CF$UID</key><integer>5</integer></dict>
                   <dict><key>CF$UID</key><integer>6</integer></dict><dict><key>CF$UID</key><integer>7</integer></dict></array>
                 <key>NS.objects</key><array><dict><key>CF$UID</key><integer>8</integer></dict>
                   <dict><key>CF$UID</key><integer>9</integer></dict><dict><key>CF$UID</key><integer>10</integer></dict></array></dict>
               <dict><key>$classname</key><string>NSArray</string></dict>
               <dict><key>$classname</key><string>NSDictionary</string></dict>
               <string>AppNotificationTitle</string><string>AppNotificationMessage</string>
               <string>AppNotificationCreationDate</string>
               <string>李四</string><string>在吗</string>
               <dict><key>$class</key><dict><key>CF$UID</key><integer>11</integer></dict>
                 <key>NS.time</key><real>700000000</real></dict>
               <dict><key>$classname</key><string>NSDate</string></dict>
             </array></dict>",
        )
}

fn stores(device: Device) -> Device {
    device
        .database(
            "private/var/containers/Data/System/STORE/Documents/Persistence/storeSystem.db",
            "CREATE TABLE app_install(timestamp, install_finished_timestamp, bundle_id, bundle_name, bundle_version, store_metadata);
             INSERT INTO app_install VALUES (700000000, 700000010, 'com.example.chat', 'Chat', '12',
                 CAST('<plist version=\"1.0\"><dict><key>itemName</key><string>聊天</string><key>appleID</key>
                 <string>me@example.com</string><key>purchaseDate</key><string>2023-03-08T20:26:40Z</string></dict></plist>' AS BLOB));",
        )
        .database(
            "private/var/mobile/Containers/Data/PluginKitPlugin/STORE/Documents/AMDSQLite.db.0",
            "CREATE TABLE AMDAppStoreUsageEvents(time, type, adamId, appVersion);
             INSERT INTO AMDAppStoreUsageEvents VALUES (1700000000, 0, 77, '1.0'), (1700000060, 1, 77, '1.0'), (1700000070, 2, 77, '1.0');",
        )
        .database(
            &format!("{LIBRARY}/Caches/com.apple.appstored/storeUser.db"),
            "CREATE TABLE purchase_history_apps(store_item_id, title, bundle_id);
             CREATE TABLE current_apps(item_id, bundle_id, item_name);
             INSERT INTO purchase_history_apps VALUES (77, '阅后即焚', 'com.example.burn');",
        )
        .database(
            &format!("{LIBRARY}/Application Support/com.apple.remotemanagementd/RMAdminStore-Local.sqlite"),
            "CREATE TABLE ZUSAGETIMEDITEM(Z_PK INTEGER PRIMARY KEY, ZBUNDLEIDENTIFIER, ZDOMAIN, ZTOTALTIMEINSECONDS, ZCATEGORY);
             CREATE TABLE ZUSAGECOUNTEDITEM(Z_PK INTEGER PRIMARY KEY, ZBUNDLEIDENTIFIER, ZNUMBEROFPICKUPS, ZNUMBEROFNOTIFICATIONS, ZBLOCK);
             CREATE TABLE ZUSAGECATEGORY(Z_PK INTEGER PRIMARY KEY, ZIDENTIFIER, ZBLOCK);
             CREATE TABLE ZUSAGEBLOCK(Z_PK INTEGER PRIMARY KEY, ZSTARTDATE, ZUSAGE);
             CREATE TABLE ZUSAGE(Z_PK INTEGER PRIMARY KEY, ZDEVICE, ZUSER);
             CREATE TABLE ZCOREDEVICE(Z_PK INTEGER PRIMARY KEY, ZNAME);
             CREATE TABLE ZCOREUSER(Z_PK INTEGER PRIMARY KEY, ZGIVENNAME, ZFAMILYNAME);
             INSERT INTO ZCOREDEVICE VALUES (1, 'iPhone'); INSERT INTO ZCOREUSER VALUES (1, 'Ann', 'Lee');
             INSERT INTO ZUSAGE VALUES (1, 1, 1); INSERT INTO ZUSAGEBLOCK VALUES (1, 700000000, 1);
             INSERT INTO ZUSAGECATEGORY VALUES (1, 'social', 1);
             INSERT INTO ZUSAGETIMEDITEM VALUES (1, 'com.example.chat', NULL, 600, 1);
             INSERT INTO ZUSAGECOUNTEDITEM VALUES (1, 'com.example.chat', 3, 8, 1);",
        )
}

/// Every record of every analyzer, values and sources included: a change to what
/// the plugin reports shows up as a reviewed snapshot diff.
#[test]
fn every_analyzer_matches_its_snapshot() {
    let device = [knowledge, habits, biome, streams, people, stores]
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
