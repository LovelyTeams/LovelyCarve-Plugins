use lovelycarve_ios::testing::{self, Device};

use super::plugin;

const HOME: &str = "private/var/mobile";
const APPS: &str = "private/var/mobile/Containers/Data/Application";

fn safari(device: Device) -> Device {
    let directory = format!("{APPS}/SAFARI/Library/Safari");
    device
        .database(
            &format!("{HOME}/Library/Safari/History.db"),
            "CREATE TABLE history_items(id INTEGER PRIMARY KEY, url, visit_count);
             CREATE TABLE history_visits(id INTEGER PRIMARY KEY, history_item, visit_time, title, origin);
             INSERT INTO history_items VALUES (1, 'https://www.google.com/search?q=ios+%E5%A4%87%E4%BB%BD', 2),
                 (2, 'https://example.com/', 1);
             INSERT INTO history_visits VALUES (1, 1, 700000000.25, 'ios 备份 - Google 搜索', 0),
                 (2, 2, 700000010, 'Example', 1), (3, 1, 700000000.25, 'ios 备份 - Google 搜索', 0);",
        )
        .database(
            &format!("{HOME}/Library/Safari/Profiles/P1/History.db"),
            "CREATE TABLE history_items(id INTEGER PRIMARY KEY, url);
             CREATE TABLE history_visits(id INTEGER PRIMARY KEY, history_item, visit_time);
             INSERT INTO history_items VALUES (1, 'https://example.com/work');
             INSERT INTO history_visits VALUES (1, 1, 1678307200);",
        )
        .database(
            &format!("{HOME}/Library/Safari/Bookmarks.db"),
            "CREATE TABLE bookmarks(id INTEGER PRIMARY KEY, parent, title, url);
             INSERT INTO bookmarks VALUES (1, 0, 'BookmarksBar', NULL), (2, 1, 'Example', 'https://example.com/');",
        )
        .database(
            &format!("{directory}/BrowserState.db"),
            "CREATE TABLE tabs(uuid, title, url, last_viewed_time, private_browsing);
             INSERT INTO tabs VALUES ('T1', 'Example', 'https://example.com/', 700000000, 1);",
        )
        .database(
            &format!("{directory}/CloudTabs.db"),
            "CREATE TABLE cloud_tabs(tab_uuid, device_uuid, title, url);
             CREATE TABLE cloud_tab_devices(device_uuid, device_name);
             INSERT INTO cloud_tabs VALUES ('T2', 'D1', 'Example', 'https://example.com/mac');
             INSERT INTO cloud_tab_devices VALUES ('D1', 'MacBook');",
        )
        .database(
            &format!("{directory}/SafariTabs.db"),
            "CREATE TABLE bookmarks(id INTEGER PRIMARY KEY, parent, title, url, external_uuid, date_closed, deleted, extra_attributes);
             INSERT INTO bookmarks VALUES (1, 0, 'Private', '', NULL, NULL, 0, NULL), (2, 1, '旅行', '', NULL, NULL, 0, NULL),
                 (3, 2, 'Example', 'https://example.com/trip', 'T3', 700000200, 0,
                  CAST('<plist version=\"1.0\"><dict><key>DateLastViewed</key><date>2023-03-08T20:26:40Z</date></dict></plist>' AS BLOB)),
                 (4, 2, 'Gone', 'https://example.com/gone', 'T4', NULL, 1, NULL);",
        )
        .plist(
            &format!("{directory}/Downloads/Downloads.plist"),
            "<dict><key>DownloadHistory</key><array><dict>
               <key>DownloadEntryURL</key><string>https://example.com/a.zip</string>
               <key>DownloadEntryPath</key><string>/private/var/mobile/Downloads/a.zip</string>
               <key>DownloadEntryDateAddedKey</key><date>2023-03-08T20:26:40Z</date>
               <key>DownloadEntryProgressTotalToLoad</key><integer>10</integer>
               <key>DownloadEntryProgressBytesSoFar</key><integer>4</integer>
             </dict></array></dict>",
        )
        .plist(
            &format!("{HOME}/Library/Preferences/com.apple.mobilesafari.plist"),
            "<dict><key>RecentWebSearches</key><array><dict><key>SearchString</key><string>天气</string>
             <key>Date</key><date>2023-03-08T20:26:40Z</date></dict></array></dict>",
        )
}

fn others(device: Device) -> Device {
    let chrome = format!("{APPS}/CHROME/Library/Application Support/Google/Chrome/Default");
    device
        .database(
            &format!("{chrome}/History"),
            "CREATE TABLE urls(id INTEGER PRIMARY KEY, url, title, visit_count);
             CREATE TABLE visits(id INTEGER PRIMARY KEY, url, visit_time, originator_cache_guid);
             CREATE TABLE downloads(id INTEGER PRIMARY KEY, start_time, target_path, total_bytes, received_bytes, tab_url);
             CREATE TABLE downloads_url_chains(id, chain_index, url);
             INSERT INTO urls VALUES (1, 'https://www.baidu.com/s?wd=%E5%9C%B0%E5%9B%BE', '地图_百度搜索', 1);
             INSERT INTO visits VALUES (1, 1, 13322780800000000, '');
             INSERT INTO downloads VALUES (1, 13322780800000000, '/tmp/b.pdf', 20, 20, 'https://example.com/');
             INSERT INTO downloads_url_chains VALUES (1, 0, 'https://example.com/b.pdf');",
        )
        .file(
            &format!("{chrome}/Bookmarks"),
            r#"{"roots": {"bookmark_bar": {"name": "移动设备书签", "type": "folder", "children": [
                {"name": "新闻", "type": "folder", "children": [
                  {"name": "Example", "type": "url", "url": "https://example.com/news", "date_added": "13322780800000000"}
                ]}]}, "sync_transaction_version": "1"}}"#,
        )
        .database(
            "private/var/mobile/Containers/Shared/AppGroup/FIREFOX/profile.profile/places.db",
            "CREATE TABLE moz_places(id INTEGER PRIMARY KEY, url, title, visit_count_local);
             CREATE TABLE moz_historyvisits(id INTEGER PRIMARY KEY, place_id, visit_date, is_local);
             CREATE TABLE moz_bookmarks(id INTEGER PRIMARY KEY, fk, type, parent, title, dateAdded);
             INSERT INTO moz_places VALUES (1, 'https://example.org/', 'Example', 3);
             INSERT INTO moz_historyvisits VALUES (1, 1, 1678307200000, 1);
             INSERT INTO moz_bookmarks VALUES (1, NULL, 2, 0, 'mobile', 0), (2, 1, 1, 1, '', 1678307200000);",
        )
        .database(
            &format!("{APPS}/DUCK/Library/Application Support/History.sqlite"),
            "CREATE TABLE ZBROWSINGHISTORYENTRYMANAGEDOBJECT(Z_PK INTEGER PRIMARY KEY, ZURL, ZTITLE, ZNUMBEROFTOTALVISITS);
             CREATE TABLE ZPAGEVISITMANAGEDOBJECT(Z_PK INTEGER PRIMARY KEY, ZDATE, ZHISTORYENTRY);
             INSERT INTO ZBROWSINGHISTORYENTRYMANAGEDOBJECT VALUES (1, 'https://example.net/', 'Example', 1);
             INSERT INTO ZPAGEVISITMANAGEDOBJECT VALUES (1, 700000000, 1);",
        )
}

/// A cookie file with one cookie.
fn forms(device: Device) -> Device {
    let chrome = format!("{APPS}/CHROME/Library/Application Support/Google/Chrome/Default");
    device
        .database(
            &format!("{chrome}/Login Data"),
            "CREATE TABLE logins(origin_url, username_value, date_created, date_last_used, times_used, blacklisted_by_user);
             INSERT INTO logins VALUES ('https://example.com/', 'ann', 13344473600000000, 0, 3, 0);",
        )
        .database(
            &format!("{chrome}/Web Data"),
            "CREATE TABLE autofill(name, value, date_created, date_last_used, count);
             INSERT INTO autofill VALUES ('address', '南山大道 1 号', 1600000000, 1700000000, 2);",
        )
        .database(
            &format!("{APPS}/com.example.reader/Library/WebKit/WebsiteData/ResourceLoadStatistics/observations.db"),
            "CREATE TABLE ObservedDomains(domainID INTEGER PRIMARY KEY, registrableDomain, lastSeen, mostRecentUserInteractionTime);
             INSERT INTO ObservedDomains VALUES (1, 'example.org', 1700000000.5, -1), (2, 'example.com', 1700000001, 1700000000);",
        )
}

fn cookie_file() -> Vec<u8> {
    let texts = b"example.com\0id\0/\0value\0";
    let cookie: Vec<u8> = [
        (56 + texts.len() as u32).to_le_bytes().as_slice(),
        &[0; 12],
        &56_u32.to_le_bytes(),
        &68_u32.to_le_bytes(),
        &71_u32.to_le_bytes(),
        &73_u32.to_le_bytes(),
        &[0; 8],
        &700_086_400_f64.to_le_bytes(),
        &700_000_000_f64.to_le_bytes(),
        texts,
    ]
    .concat();
    let page = [
        &[0, 0, 1, 0],
        1_u32.to_le_bytes().as_slice(),
        &16_u32.to_le_bytes(),
        &[0; 4],
        &cookie,
    ]
    .concat();
    [
        b"cook".as_slice(),
        &1_u32.to_be_bytes(),
        &(page.len() as u32).to_be_bytes(),
        &page,
    ]
    .concat()
}

fn apps(device: Device) -> Device {
    let container = format!("{APPS}/NEWS");
    let cache = format!("{container}/Library/Caches/com.example.news");
    device
        .plist(
            &format!("{container}/.com.apple.mobile_container_manager.metadata.plist"),
            "<dict><key>MCMMetadataIdentifier</key><string>com.example.news</string></dict>",
        )
        .file(
            &format!("{container}/Library/Cookies/Cookies.binarycookies"),
            cookie_file(),
        )
        .database(
            &format!("{cache}/Cache.db"),
            "CREATE TABLE cfurl_cache_response(entry_ID INTEGER PRIMARY KEY, request_key, time_stamp);
             CREATE TABLE cfurl_cache_receiver_data(entry_ID, isDataOnFS, receiver_data);
             CREATE TABLE cfurl_cache_blob_data(entry_ID, response_object);
             INSERT INTO cfurl_cache_response VALUES (1, 'https://example.com/a.json', '2023-03-08 20:26:40'),
                 (2, 'https://example.com/b.json', '2023-03-08 20:26:41');
             INSERT INTO cfurl_cache_receiver_data VALUES (1, 1, 'BODY'), (2, 0, x'7b7d');
             INSERT INTO cfurl_cache_blob_data VALUES (1, CAST('<plist version=\"1.0\"><dict><key>Array</key><array>
                 <dict><key>_CFURLString</key><string>https://example.com/a.json</string></dict><real>700000000.5</real>
                 <integer>0</integer><integer>200</integer><string>application/json</string></array></dict></plist>' AS BLOB));",
        )
        .file(&format!("{cache}/fsCachedData/BODY"), "{}")
        .plist(
            "private/var/mobile/Library/WebClips/A.webclip/Info.plist",
            "<dict><key>Title</key><string>论坛</string><key>URL</key><string>https://example.com/forum</string></dict>",
        )
}

/// Every record of every analyzer, values and sources included: a change to what
/// the plugin reports shows up as a reviewed snapshot diff.
#[test]
fn every_analyzer_matches_its_snapshot() {
    let device = [safari, others, forms, apps]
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
