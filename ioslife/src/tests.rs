use lovelycarve_ios::testing::{self, Device};

use super::plugin;

const HOME: &str = "private/var/mobile";

fn device() -> Device {
    Device::new()
        .database(
            &format!("{HOME}/Library/Health/healthdb_secure.sqlite"),
            "CREATE TABLE samples(data_id INTEGER PRIMARY KEY, data_type, start_date, end_date);
             CREATE TABLE quantity_samples(data_id, quantity);
             CREATE TABLE category_samples(data_id, value);
             CREATE TABLE objects(data_id, provenance);
             CREATE TABLE data_provenances(ROWID INTEGER PRIMARY KEY, origin_product_type);
             CREATE TABLE workout_activities(ROWID INTEGER PRIMARY KEY, activity_type, start_date, end_date, duration);
             INSERT INTO data_provenances VALUES (1, 'Watch6,1');
             INSERT INTO samples VALUES (1, 7, 700000000, 700000600), (2, 5, 700000010, 700000010),
                 (3, 63, 700040000, 700043600), (4, 999, 1, 1);
             INSERT INTO objects VALUES (1, 1), (2, 1), (3, 1);
             INSERT INTO quantity_samples VALUES (1, 812.0), (2, 1.2);
             INSERT INTO category_samples VALUES (3, 4);
             INSERT INTO workout_activities VALUES (1, 37, 700000000, 700001800, 1750.5);",
        )
        .plist(
            &format!("{HOME}/Library/MedicalID/MedicalIDData.archive"),
            "<dict><key>$archiver</key><string>NSKeyedArchiver</string><key>$version</key><integer>100000</integer>
             <key>$top</key><dict><key>root</key><dict><key>CF$UID</key><integer>1</integer></dict></dict>
             <key>$objects</key><array><string>$null</string>
             <dict><key>HKMedicalIDDataNameKey</key><string>李安</string>
             <key>HKMedicalIDDataBodyMassKey</key><dict><key>ValueKey</key><real>61</real>
             <key>UnitKey</key><dict><key>HKUnitStringKey</key><string>kg</string></dict></dict></dict></array></dict>",
        )
        .database(
            &format!("{HOME}/Library/Passes/passes23.sqlite"),
            "CREATE TABLE payment_transaction(transaction_date, merchant_name, locality, amount, currency_code,
                 location_latitude, location_longitude, peer_payment_memo, transaction_type, transaction_status);
             INSERT INTO payment_transaction VALUES (700000000, 'Coffee', 'Shenzhen', 285000, 'CNY', 22.5, 114.1, NULL, 0, 1);",
        )
        .file(
            &format!("{HOME}/Library/Passes/Cards/a.pkpass/pass.json"),
            r#"{"organizationName":"Air","description":"登机牌","serialNumber":"S1","passTypeIdentifier":"pass.air",
                "relevantDate":"2023-11-14T22:13:20Z","barcodes":[{"message":"M1LEE/AN"}],
                "boardingPass":{"primaryFields":[{"label":"深圳","value":"SZX"},{"value":"PEK"}]}}"#,
        )
        .database(
            &format!("{HOME}/Media/iTunes_Control/iTunes/MediaLibrary.sqlitedb"),
            "CREATE TABLE item(item_pid INTEGER PRIMARY KEY, album_pid, album_artist_pid, date_added);
             CREATE TABLE item_extra(item_pid, title, total_time_ms, location);
             CREATE TABLE item_store(item_pid, date_purchased, account_id);
             CREATE TABLE album(album_pid, album);
             CREATE TABLE album_artist(album_artist_pid, album_artist);
             INSERT INTO item VALUES (1, 2, 3, 690000000);
             INSERT INTO item_extra VALUES (1, 'Song', 181000, 'ABCD.m4a');
             INSERT INTO item_store VALUES (1, 0, 0);
             INSERT INTO album VALUES (2, 'Album');
             INSERT INTO album_artist VALUES (3, 'Band');",
        )
        .database(
            "private/var/mobile/Containers/Shared/AppGroup/PODCASTS/Documents/MTLibrary.sqlite",
            "CREATE TABLE ZMTEPISODE(Z_PK INTEGER PRIMARY KEY, ZPODCAST, ZTITLE, ZLASTDATEPLAYED, ZPLAYCOUNT, ZDURATION,
                 ZWEBPAGEURL, ZASSETURL);
             CREATE TABLE ZMTPODCAST(Z_PK INTEGER PRIMARY KEY, ZTITLE);
             INSERT INTO ZMTPODCAST VALUES (1, 'Show');
             INSERT INTO ZMTEPISODE VALUES (1, 1, 'Episode 1', 700000000, 2, 1800, 'https://example.com/1', 'https://example.com/1.mp3');",
        )
}

/// Every record of every analyzer, values and sources included: a change to what
/// the plugin reports shows up as a reviewed snapshot diff.
#[test]
fn every_analyzer_matches_its_snapshot() {
    insta::assert_snapshot!(device().snapshot(plugin));
}

/// Counts of records and warnings on real extractions.
#[test]
#[ignore = "needs LOVELYCARVE_IOS_CORPUS"]
fn corpus() {
    testing::run_corpus(plugin);
}
