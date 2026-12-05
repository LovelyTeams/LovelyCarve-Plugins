use lovelycarve_ios::testing::{self, Device};

use super::plugin;

const VAR: &str = "private/var";

fn security(device: Device) -> Device {
    device
        .database(
            "private/var/containers/Data/System/S/history/installHistory.db",
            "CREATE TABLE logs(date, name, build); INSERT INTO logs VALUES (1700000000, 'iOS 17.1.1', '21B91');",
        )
        .plist(
            "extra/KeychainDump/backup_keychain_v2.plist",
            "<dict><key>genp</key><array>
             <dict><key>agrp</key><string>apple</string><key>svce</key><string>AirPort</string>
             <key>acct</key><string>Home</string><key>v_Data</key><data>cGFzc3dvcmQ=</data>
             <key>cdat</key><date>2023-11-14T22:13:20Z</date></dict>
             <dict><key>agrp</key><string>com.example.app</string><key>svce</key><string>token</string>
             <key>acct</key><string>me</string><key>v_Data</key><data>AP8=</data></dict></array>
             <key>inet</key><array><dict><key>agrp</key><string>com.apple.cfnetwork</string>
             <key>srvr</key><string>example.com</string><key>acct</key><string>ann</string>
             <key>v_Data</key><data>c2VjcmV0</data></dict></array></dict>",
        )
        .plist(
            "private/var/containers/Shared/SystemGroup/G/Library/ConfigurationProfiles/profile-1.stub",
            "<dict><key>PayloadDisplayName</key><string>公司设备管理</string>
             <key>PayloadIdentifier</key><string>com.example.mdm</string>
             <key>InstallDate</key><date>2023-11-14T22:13:20Z</date>
             <key>PayloadContent</key><array><dict><key>PayloadType</key><string>com.apple.mdm</string></dict></array></dict>",
        )
        .database(
            "private/var/mobile/Library/Application Support/com.apple.akd/devicelist.db",
            "CREATE TABLE device_list(name, model, os, os_version, serial_number, last_updated_date, mid);
             CREATE TABLE deleted_device_list(deleted_date, last_updated_date, mid);
             INSERT INTO device_list VALUES ('Mac', 'Mac14,2', 'macOS', '14.5', 'SERIAL', 1700000000, 'M1');
             INSERT INTO deleted_device_list VALUES (1700000001, 1600000000, 'M2');",
        )
}

fn identity(device: Device) -> Device {
    device
        .plist(
            "System/Library/CoreServices/SystemVersion.plist",
            "<dict><key>ProductName</key><string>iPhone OS</string><key>ProductVersion</key><string>17.5</string></dict>",
        )
        .plist(
            &format!("{VAR}/root/Library/Lockdown/data_ark.plist"),
            "<dict><key>-DeviceName</key><string>测试 iPhone</string><key>-TimeZone</key><string>Asia/Shanghai</string></dict>",
        )
        .plist(
            &format!("{VAR}/wireless/Library/Preferences/com.apple.commcenter.plist"),
            "<dict><key>ReportedPhoneNumber</key><string>+8613800138000</string><key>imeis</key><array>
             <dict><key>second</key><string>350000000000001</string></dict></array></dict>",
        )
        .plist(
            &format!("{VAR}/mobile/Library/Preferences/com.apple.mobile.ldbackup.plist"),
            "<dict><key>CloudBackupEnabled</key><true/><key>LastCloudBackupDate</key><real>700000000.5</real></dict>",
        )
        .database(
            &format!("{VAR}/root/Library/Caches/locationd/consolidated.db"),
            "CREATE TABLE TableInfo(SerialNumber); INSERT INTO TableInfo VALUES ('SERIAL'), ('SERIAL');",
        )
        .database(
            &format!("{VAR}/mobile/Library/Accounts/Accounts3.sqlite"),
            "CREATE TABLE ZACCOUNT(Z_PK INTEGER PRIMARY KEY, ZACCOUNTTYPE, ZDATE, ZUSERNAME, ZIDENTIFIER);
             CREATE TABLE ZACCOUNTTYPE(Z_PK INTEGER PRIMARY KEY, ZACCOUNTTYPEDESCRIPTION);
             INSERT INTO ZACCOUNTTYPE VALUES (1, 'iCloud');
             INSERT INTO ZACCOUNT VALUES (1, 1, 700000000, 'me@example.com', 'ID');",
        )
        .database(
            &format!("{VAR}/wireless/Library/Databases/CellularUsage.db"),
            "CREATE TABLE subscriber_info(subscriber_id, subscriber_mdn, slot_id, last_update_time);
             INSERT INTO subscriber_info VALUES ('8986000000000000001', '+8613800138000', 1, 700000000);",
        )
}

fn apps(device: Device) -> Device {
    let bundle = format!("{VAR}/containers/Bundle/Application/APP");
    device
        .database(
            &format!("{VAR}/mobile/Library/FrontBoard/applicationState.db"),
            "CREATE TABLE key_tab(id INTEGER PRIMARY KEY, key);
             CREATE TABLE kvs(application_identifier, key, value);
             INSERT INTO key_tab VALUES (1, 'compatibilityInfo'), (2, 'XBApplicationSnapshotManifest');
             INSERT INTO kvs VALUES (1, 1, CAST('<plist version=\"1.0\"><dict><key>bundleIdentifier</key>
                 <string>com.apple.Maps</string><key>bundlePath</key><string>/Applications/Maps.app</string></dict></plist>' AS BLOB)),
                 (1, 2, x'00');",
        )
        .plist(
            "Applications/Maps.app/Info.plist",
            "<dict><key>CFBundleDisplayName</key><string>地图</string><key>CFBundleShortVersionString</key><string>3.0</string></dict>",
        )
        .plist(
            &format!("{bundle}/iTunesMetadata.plist"),
            "<dict><key>softwareVersionBundleId</key><string>com.example.chat</string><key>itemName</key><string>聊天</string>
             <key>bundleShortVersionString</key><string>8.0</string><key>artistName</key><string>Example</string>
             <key>com.apple.iTunesStore.downloadInfo</key><dict><key>purchaseDate</key><string>2023-03-08T20:26:40Z</string>
               <key>accountInfo</key><dict><key>AppleID</key><string>me@example.com</string></dict></dict></dict>",
        )
        .database(
            &format!("{VAR}/mobile/Library/TCC/TCC.db"),
            "CREATE TABLE access(service, client, auth_value, last_modified);
             INSERT INTO access VALUES ('kTCCServiceCamera', 'com.example.chat', 2, 1678307200),
                 ('kTCCServicePhotos', 'com.example.chat', 3, 1678307200);",
        )
}

fn network(device: Device) -> Device {
    let settings = format!("{VAR}/preferences");
    let bluetooth = format!("{VAR}/containers/Shared/SystemGroup/GROUP/Library");
    device
        .plist(
            &format!("{settings}/com.apple.wifi.known-networks.plist"),
            "<dict><key>wifi.network.ssid.Cafe</key><dict><key>SSID</key><data>Q2FmZQ==</data>
               <key>SupportedSecurityTypes</key><string>WPA2 Personal</string>
               <key>JoinedByUserAt</key><date>2023-03-08T20:26:40Z</date>
               <key>BSSList</key><array><dict><key>BSSID</key><string>0:11:22:33:44:5</string>
                 <key>LastAssociatedAt</key><date>2023-03-08T20:26:40Z</date>
                 <key>LocationLatitude</key><real>22.5</real><key>LocationLongitude</key><real>114.1</real>
                 <key>LocationTimestamp</key><date>2023-03-08T20:26:41Z</date></dict></array></dict></dict>",
        )
        .plist(
            &format!("{settings}/SystemConfiguration/com.apple.wifi-private-mac-networks.plist"),
            "<dict><key>List of scanned networks with private mac</key><array><dict><key>SSID_STR</key><string>Cafe</string>
               <key>PRIVATE_MAC_ADDRESS</key><dict><key>PRIVATE_MAC_ADDRESS_IN_USE</key><data>NlbuUIOX</data></dict>
             </dict></array></dict>",
        )
        .plist(
            &format!("{settings}/SystemConfiguration/com.apple.wifi.plist"),
            "<dict><key>List of known networks</key><array><dict><key>SSID_STR</key><string>Home</string>
               <key>lastJoined</key><date>2023-03-08T20:26:40Z</date></dict></array></dict>",
        )
        .plist(
            &format!("{bluetooth}/Preferences/com.apple.MobileBluetooth.devices.plist"),
            "<dict><key>00:11:22:33:44:55</key><dict><key>Name</key><string>耳机</string>
               <key>LastSeenTime</key><integer>1678307200</integer></dict></dict>",
        )
        .database(
            &format!("{bluetooth}/Database/com.apple.MobileBluetooth.ledevices.other.db"),
            "CREATE TABLE OtherDevices(Uuid, Name, Address, LastSeenTime);
             INSERT INTO OtherDevices VALUES ('UUID', '手环', 'Random 55:44:33:22:11:00', 12345);",
        )
        .plist(
            &format!("{VAR}/db/dhcpclient/leases/en0.plist"),
            "<dict><key>IPAddress</key><string>192.168.1.5</string><key>SSID</key><string>Cafe</string>
               <key>LeaseStartDate</key><date>2023-03-08T20:26:40Z</date><key>LeaseLength</key><integer>86400</integer>
               <key>RouterHardwareAddress</key><data>ABEiM0RV</data></dict>",
        )
        .database(
            &format!("{VAR}/wireless/Library/Databases/DataUsage.sqlite"),
            "CREATE TABLE ZLIVEUSAGE(Z_PK INTEGER PRIMARY KEY, ZKIND, ZHASPROCESS, ZTIMESTAMP, ZWIFIIN, ZWIFIOUT, ZWWANIN, ZWWANOUT);
             CREATE TABLE ZPROCESS(Z_PK INTEGER PRIMARY KEY, ZFIRSTTIMESTAMP, ZTIMESTAMP, ZBUNDLENAME, ZPROCNAME);
             INSERT INTO ZPROCESS VALUES (1, 700000000, 700000100, 'com.example.chat', 'Chat');
             INSERT INTO ZLIVEUSAGE VALUES (1, 0, 1, 700000100, 1000, 200, 30, 4), (2, 257, 1, 700000100, 1000, 200, 30, 4);",
        )
        .plist(
            &format!("{VAR}/root/Library/Lockdown/pair_records/HOST.plist"),
            "<dict><key>HostName</key><string>WORK-PC</string><key>HostID</key><string>HOST</string>
               <key>WallTimeWhenCreated</key><integer>1678307200</integer></dict>",
        )
}

/// Every record of every analyzer, values and sources included: a change to what
/// the plugin reports shows up as a reviewed snapshot diff.
#[test]
fn every_analyzer_matches_its_snapshot() {
    let device = [identity, security, apps, network]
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
