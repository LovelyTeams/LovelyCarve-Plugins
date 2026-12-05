use std::io::Write;

use flate2::{write::GzEncoder, Compression};
use lovelycarve_ios::testing::{self, Device};

use super::{changes, plugin};

const VAR: &str = "private/var";

fn device() -> Device {
    let mut changes_log = GzEncoder::new(Vec::new(), Compression::fast());
    let page = changes::tests::page(&[
        ("mobile/Media/DCIM/100APPLE/IMG_0001.HEIC", 41, 1),
        ("mobile/Media/DCIM/100APPLE/IMG_0001.HEIC", 42, 2),
    ]);
    changes_log.write_all(&page).expect("log");
    Device::new()
        .database(
            &format!("{VAR}/containers/Shared/SystemGroup/G/Library/BatteryLife/CurrentPowerlog.PLSQL"),
            "CREATE TABLE PLStorageOperator_EventForward_TimeOffset(timestamp, system);
             CREATE TABLE PLApplicationAgent_EventForward_Application(timestamp, Identifier, State);
             CREATE TABLE PLSpringBoardAgent_EventForward_SBLock(timestamp, Locked);
             CREATE TABLE PLCameraAgent_EventForward_Camera(timestamp, BundleId, CameraType, State);
             CREATE TABLE PLAppTimeService_Aggregate_AppRunTime(timestamp, BundleID, ScreenOnTime, BackgroundTime);
             INSERT INTO PLStorageOperator_EventForward_TimeOffset VALUES (1000, 1699999000), (2000, 1699999010);
             INSERT INTO PLApplicationAgent_EventForward_Application VALUES (1500, 'com.apple.camera', 8);
             INSERT INTO PLSpringBoardAgent_EventForward_SBLock VALUES (2500, 1);
             INSERT INTO PLCameraAgent_EventForward_Camera VALUES (1501, 'com.apple.camera', 'Back', 1);
             INSERT INTO PLAppTimeService_Aggregate_AppRunTime VALUES (2000, 'com.apple.camera', 61.5, 3);",
        )
        .file(
            &format!("{VAR}/installd/Library/Logs/MobileInstallation/mobile_installation.log.0"),
            "Tue Nov 14 22:13:20 2023 [86] <notice> (0x1) -[MIInstaller a]: Install Successful for (Placeholder:com.example.app)\n\
             Tue Nov 14 22:14:20 2023 [86] <notice> (0x1) -[MIUninstaller b]: Uninstalling identifier com.example.app\n",
        )
        .plist(
            &format!("{VAR}/installd/Library/MobileInstallation/UninstalledApplications.plist"),
            "<dict><key>com.example.old</key><date>2023-11-14T22:13:20Z</date></dict>",
        )
        .file(
            &format!("{VAR}/mobile/Library/Logs/CrashReporter/App-2023-11-14-221320.ips"),
            "{\"app_name\":\"App\",\"timestamp\":\"2023-11-14 22:13:20.00 +0800\",\"app_version\":\"1.2\",\"bug_type\":\"309\",\
             \"bundleID\":\"com.example.app\",\"os_version\":\"iPhone OS 17.0 (21A329)\"}\n{\"more\": 1}\n",
        )
        .file(
            &format!("{VAR}/db/diagnostics/shutdown.log"),
            "After 1.26s, these clients are still here:\n\t\tremaining client pid: 98 (/private/var/db/x/agent)\nSIGTERM: [1700000000]\n",
        )
        .file(
            &format!("{VAR}/.fseventsd/0000000000000042"),
            changes_log.finish().expect("log"),
        )
}

/// Every record of every analyzer, values and sources included: a change to what
/// the plugin reports shows up as a reviewed snapshot diff.
#[test]
fn every_analyzer_matches_its_snapshot() {
    // The change log is dated by its file.
    let snapshot = device().snapshot(plugin);
    let lines: Vec<&str> = snapshot
        .lines()
        .filter(|line| !line.starts_with("  before"))
        .collect();
    insta::assert_snapshot!(lines.join("\n"));
}

/// Counts of records and warnings on real extractions.
#[test]
#[ignore = "needs LOVELYCARVE_IOS_CORPUS"]
fn corpus() {
    testing::run_corpus(plugin);
}
