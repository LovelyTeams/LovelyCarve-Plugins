use lovelycarve_ios::{
    protobuf::{encode, Field},
    segb,
    testing::{self, Device},
};

use super::plugin;

const LIBRARY: &str = "private/var/mobile/Library";

fn routine(device: Device) -> Device {
    let directory = format!("{LIBRARY}/Caches/com.apple.routined");
    let find_my = format!("{LIBRARY}/Caches/com.apple.findmy.fmipcore");
    device
        .file(
            &format!("{find_my}/Devices.data"),
            r#"[{"name":"Ann 的 iPad","deviceDisplayName":"iPad Air","identifier":"D1","location":{"latitude":22.5,
                "longitude":114.1,"horizontalAccuracy":35.5,"timeStamp":1700000000000},
                "address":{"mapItemFullAddress":"深圳市南山区"}}]"#,
        )
        .file(
            &format!("{find_my}/Items.data"),
            r#"[{"name":"钥匙","identifier":"I1","location":null,"crowdSourcedLocation":{"latitude":22.6,
                "longitude":114.2,"timeStamp":1700000001000},"safeLocations":[{"name":"家",
                "location":{"latitude":22.7,"longitude":114.3,"timeStamp":1600000000000}}]}]"#,
        )
        .file("private/var/mobile/Library/Caches/com.apple.findmy.fmfcore/FriendCacheData.data", b"bplist00")
        .database(
            "private/var/root/Library/Application Support/com.apple.wifianalyticsd/WiFiNetworkStoreModel.sqlite",
            "CREATE TABLE ZGEOTAG(Z_PK INTEGER PRIMARY KEY, ZDATE, ZLATITUDE, ZLONGITUDE, ZBSSID, ZHIGHERBANDNETWORK,
                 ZLOWERBANDNETWORK);
             CREATE TABLE ZNETWORK(Z_PK INTEGER PRIMARY KEY, ZSSID);
             INSERT INTO ZNETWORK VALUES (1, 'Home');
             INSERT INTO ZGEOTAG VALUES (1, 700000000, 22.5, 114.1, 'aa:bb:cc:dd:ee:ff', NULL, 1);",
        )
        .database(
            &format!("{directory}/Cache.sqlite"),
            "CREATE TABLE ZRTVISITMO(Z_PK INTEGER PRIMARY KEY, ZENTRYDATE, ZEXITDATE, ZLOCATIONLATITUDE,
                 ZLOCATIONLONGITUDE, ZLOCATIONUNCERTAINTY);
             CREATE TABLE ZRTCLLOCATIONMO(Z_PK INTEGER PRIMARY KEY, ZTIMESTAMP, ZLATITUDE, ZLONGITUDE,
                 ZHORIZONTALACCURACY, ZSPEED, ZALTITUDE);
             INSERT INTO ZRTVISITMO VALUES (1, 700000000, 700003600, 22.5, 114.1, 12.5);
             INSERT INTO ZRTCLLOCATIONMO VALUES (1, 700000000, 22.5, 114.1, 5, 1.5, 10), (2, 700000001, 22.6, 114.2, 5, -1, 10);",
        )
        .database(
            &format!("{directory}/Cloud-V2.sqlite"),
            "CREATE TABLE ZRTLEARNEDVISITMO(Z_PK INTEGER PRIMARY KEY, ZENTRYDATE, ZEXITDATE, ZLOCATIONLATITUDE,
                 ZLOCATIONLONGITUDE, ZPLACE, ZDEVICE);
             CREATE TABLE ZRTLEARNEDPLACEMO(Z_PK INTEGER PRIMARY KEY, ZMAPITEM, ZCUSTOMLABEL);
             CREATE TABLE ZRTMAPITEMMO(Z_PK INTEGER PRIMARY KEY, ZNAME);
             CREATE TABLE ZRTADDRESSMO(Z_PK INTEGER PRIMARY KEY, ZMAPITEM, ZTHOROUGHFARE, ZLOCALITY);
             CREATE TABLE ZRTDEVICEMO(Z_PK INTEGER PRIMARY KEY, ZDEVICENAME);
             INSERT INTO ZRTDEVICEMO VALUES (1, 'iPhone'); INSERT INTO ZRTMAPITEMMO VALUES (1, '图书馆');
             INSERT INTO ZRTLEARNEDPLACEMO VALUES (1, 1, NULL); INSERT INTO ZRTADDRESSMO VALUES (1, 1, '某路', '某市');
             INSERT INTO ZRTLEARNEDVISITMO VALUES (1, 700010000, 700013600, 22.7, 114.3, 1, 1);",
        )
        .database(
            &format!("{directory}/Local.sqlite"),
            "CREATE TABLE ZRTVEHICLEEVENTHISTORYMO(Z_PK INTEGER PRIMARY KEY, ZDATE, ZLOCLATITUDE, ZLOCLONGITUDE,
                 ZLOCUNCERTAINTY, ZNOTES, ZVEHICLEIDENTIFIER);
             CREATE TABLE ZRTVEHICLEMO(Z_PK INTEGER PRIMARY KEY, ZIDENTIFIER, ZVEHICLENAME);
             INSERT INTO ZRTVEHICLEMO VALUES (1, 'CAR', '我的车');
             INSERT INTO ZRTVEHICLEEVENTHISTORYMO VALUES (1, 700020000, 22.8, 114.4, 20, 'B2 层', 'CAR');",
        )
}

fn maps(device: Device) -> Device {
    device.database(
        "private/var/mobile/Containers/Shared/AppGroup/GROUP/Maps/MapsSync_0.0.1",
        "CREATE TABLE Z_PRIMARYKEY(Z_ENT, Z_NAME);
         CREATE TABLE ZHISTORYITEM(Z_PK INTEGER PRIMARY KEY, Z_ENT, ZCREATETIME, ZMODIFICATIONTIME, ZQUERY,
             ZLOCATIONDISPLAY, ZLATITUDE, ZLONGITUDE, ZLATITUDE1, ZLONGITUDE1, ZROUTEREQUESTSTORAGE, ZMAPITEM);
         CREATE TABLE ZMIXINMAPITEM(Z_PK INTEGER PRIMARY KEY, ZMAPITEMSTORAGE, ZLATITUDE, ZLONGITUDE);
         CREATE TABLE ZFAVORITEITEM(Z_PK INTEGER PRIMARY KEY, ZCREATETIME, ZCUSTOMNAME, ZMAPITEM, ZORIGINATINGADDRESSSTRING);
         INSERT INTO Z_PRIMARYKEY VALUES (15, 'HistoryDirectionsItem'), (19, 'HistoryPlaceItem'), (22, 'HistorySearchItem');
         INSERT INTO ZMIXINMAPITEM VALUES (1, x'AA060912075A0531204D6169', 22.9, 114.5);
         INSERT INTO ZHISTORYITEM VALUES (1, 22, 700000000, 700000000, '咖啡', '某市', NULL, NULL, NULL, NULL, NULL, NULL),
             (2, 19, 700000100, 700000100, NULL, NULL, NULL, NULL, 22.9, 114.5, NULL, 1);
         INSERT INTO ZFAVORITEITEM VALUES (1, 700000200, '家', 1, '某路 1 号');",
    )
}

fn services(device: Device) -> Device {
    let directory = "private/var/root/Library/Caches/locationd";
    device
        .database(
            &format!("{directory}/cache_encryptedB.db"),
            "CREATE TABLE LteCellLocation(MCC, MNC, TAC, CI, Timestamp, Latitude, Longitude, HorizontalAccuracy);
             CREATE TABLE CdmaCellLocation(MCC, SID, NID, BSID, Timestamp, Latitude, Longitude, HorizontalAccuracy);
             CREATE TABLE WifiLocation(MAC, Channel, Timestamp, Latitude, Longitude, HorizontalAccuracy);
             INSERT INTO LteCellLocation VALUES (460, 0, 9000, 123456, 700000000, 22.5, 114.1, 500);
             INSERT INTO CdmaCellLocation VALUES (460, 13824, 1, 77, 700000000, 22.5, 114.1, 800);
             INSERT INTO WifiLocation VALUES (277284389696680, 6, 700000000, 22.5, 114.1, 40);",
        )
        .plist(
            &format!("{directory}/clients.plist"),
            "<dict><key>icom.example.map:</key><dict><key>BundleId</key><string>com.example.map</string>
             <key>Authorization</key><integer>4</integer><key>LocationTimeStopped</key><real>700000000.5</real></dict></dict>",
        )
        .database(
            &format!("{LIBRARY}/Health/healthdb_secure.sqlite"),
            "CREATE TABLE workout_activities(ROWID INTEGER PRIMARY KEY, activity_type, start_date, end_date, duration);
             CREATE TABLE location_series_data(timestamp, latitude, longitude, altitude, speed, horizontal_accuracy);
             INSERT INTO workout_activities VALUES (1, 37, 700000000, 700001800, 1750.5);
             INSERT INTO location_series_data VALUES (700000001, 22.5, 114.1, 8, 2.5, 3);",
        )
}

fn weather(device: Device) -> Device {
    device.plist(
        "private/var/mobile/Containers/Shared/AppGroup/WEATHER/Library/Preferences/group.com.apple.weather.plist",
        "<dict><key>LastLocationUpdateTime</key><real>1700000000.5</real>
         <key>LocalWeather</key><dict><key>Name</key><string>深圳</string><key>Country</key><string>中国</string>
         <key>Lat</key><real>22.5</real><key>Lon</key><real>114.1</real></dict>
         <key>Cities</key><array><dict><key>Name</key><string>东京</string><key>Lat</key><real>35.7</real>
         <key>Lon</key><real>139.7</real></dict></array></dict>",
    )
}

fn biome(device: Device) -> Device {
    let number = |number: f64| Field::Fixed64(number.to_bits());
    let spot = encode(&[(1, number(22.5)), (2, number(114.1)), (3, number(30.0))]);
    let details = encode(&[
        (2, Field::Bytes("公园".as_bytes())),
        (3, Field::Bytes("海滨路 1 号".as_bytes())),
    ]);
    let place = encode(&[(5, Field::Bytes(&details))]);
    let visit = encode(&[
        (3, Field::Bytes(&spot)),
        (4, number(1_700_000_000.0)),
        (5, number(1_700_003_600.0)),
        (8, Field::Bytes(&place)),
    ]);
    device.file(
        &format!("{LIBRARY}/Biome/streams/restricted/Location.Visit/local/1000"),
        segb::log(&[(700_000_000.0, &visit)]),
    )
}

/// Every record of every analyzer, values and sources included: a change to what
/// the plugin reports shows up as a reviewed snapshot diff.
#[test]
fn every_analyzer_matches_its_snapshot() {
    let device = [routine, maps, services, weather, biome]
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
