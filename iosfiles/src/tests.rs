use lovelycarve_ios::testing::{self, Device};

use super::plugin;

const APPS: &str = "private/var/mobile/Containers/Data/Application";
const GROUPS: &str = "private/var/mobile/Containers/Shared/AppGroup";
const HOME: &str = "private/var/mobile";

fn device() -> Device {
    let icloud = format!("{HOME}/Library/Application Support/CloudDocs/session/db");
    Device::new()
        .file(
            &format!("{HOME}/Library/Mobile Documents/com~apple~CloudDocs/工作/报告.pdf"),
            b"%PDF",
        )
        .database(
            &format!("{icloud}/client.db"),
            "CREATE TABLE client_items(item_id BLOB, item_parent_id BLOB, item_filename, item_type, version_size,
                 item_birthtime, version_mtime, item_lastusedtime, item_sharing_options, item_trash_put_back_path,
                 version_device, app_library_rowid);
             CREATE TABLE app_libraries(app_library_name);
             INSERT INTO app_libraries VALUES ('com.apple.CloudDocs');
             INSERT INTO client_items VALUES (x'01', x'00', '工作', 0, NULL, 1, 1, NULL, 0, NULL, NULL, 1),
                 (x'02', x'01', '报告.pdf', 1, 4, 1600000000, 1700000000, 1700000001, 0, NULL, 7, 1),
                 (x'03', x'00', 'old.txt', 1, 9, 1600000000, 1600000001, NULL, 0, '/old.txt', NULL, 1);",
        )
        .database(
            &format!("{icloud}/server.db"),
            "CREATE TABLE devices(key, name); INSERT INTO devices VALUES (7, 'Mac');",
        )
        .database(
            &format!("{APPS}/DRIVE/Documents/drivekit/users/1/a-cello/cello.db"),
            "CREATE TABLE items(id, stable_id, title, is_folder, quota_bytes, created_date, modified_date, viewed_by_me_date,
                 shared_with_me_date, trashed);
             CREATE TABLE stable_parents(item_stable_id, parent_stable_id);
             INSERT INTO items VALUES ('r', 1, 'My Drive', 1, NULL, NULL, NULL, NULL, NULL, 0),
                 ('f', 2, 'plan.docx', 0, 100, 1600000000000, 1700000000000, NULL, NULL, 1);
             INSERT INTO stable_parents VALUES (2, 1);",
        )
        .database(
            &format!("{GROUPS}/ONEDRIVE/DatabaseQt/QTMetadata.db"),
            "CREATE TABLE items(resourceId, parentRid, name, extension, size, itemType, creationDate, modifiedDateOnClient);
             INSERT INTO items VALUES ('A', 'root', 'Docs', NULL, NULL, 32, 1, 1),
                 ('B', 'A', 'a', '.txt', 5, 1, 1600000000000, 1700000000000);",
        )
        .database(
            &format!("{GROUPS}/BOX/Documents/db/Item.db"),
            "CREATE TABLE items(modelID, parentID, name, type, jsonData);
             INSERT INTO items VALUES (1, 0, 'Team', 'folder', '{}'),
                 (2, 1, 'b.csv', 'file', '{\"size\":7,\"content_modified_at\":\"2023-11-14T22:13:20Z\",\"owned_by\":{\"name\":\"Ann\"}}');",
        )
        .database(
            &format!("{APPS}/BAIDU/Documents/netdisk.sqlite"),
            "CREATE TABLE cachefilelist(fid, file_name, server_full_path, file_size, ctime, mtime, isdir, is_shared);
             INSERT INTO cachefilelist VALUES (9, '照片.zip', '/备份/照片.zip', 1024, 1600000000, 1700000000, 0, 0);",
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
