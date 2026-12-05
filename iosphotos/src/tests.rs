use lovelycarve_ios::testing::{self, Device};

use super::plugin;

const HOME: &str = "private/var/mobile";

/// A library of iOS 14 and later: assets, an album and a person.
fn library(device: Device) -> Device {
    let media = format!("{HOME}/Media");
    let thumbnails = format!("{media}/PhotoData/Thumbnails/V2/DCIM/100APPLE/IMG_0001.HEIC");
    device
        .file(&format!("{media}/DCIM/100APPLE/IMG_0001.HEIC"), b"heic")
        .file(&format!("{thumbnails}/5003.JPG"), b"small")
        .file(&format!("{thumbnails}/5005.JPG"), b"larger")
        .file(&format!("{media}/DCIM/100APPLE/IMG_0002.MOV"), b"video")
        .database(
            &format!("{media}/PhotoData/Photos.sqlite"),
            "CREATE TABLE ZASSET(Z_PK INTEGER PRIMARY KEY, ZDIRECTORY, ZFILENAME, ZKIND, ZKINDSUBTYPE,
                 ZDATECREATED, ZADDEDDATE, ZLATITUDE, ZLONGITUDE, ZDURATION, ZWIDTH, ZHEIGHT, ZHIDDEN,
                 ZTRASHEDSTATE, ZTRASHEDDATE, ZUUID, ZADDITIONALATTRIBUTES, ZEXTENDEDATTRIBUTES);
             CREATE TABLE ZADDITIONALASSETATTRIBUTES(Z_PK INTEGER PRIMARY KEY, ZORIGINALFILENAME,
                 ZORIGINALFILESIZE, ZTIMEZONENAME, ZIMPORTEDBYBUNDLEIDENTIFIER, ZTITLE, ZGPSHORIZONTALACCURACY);
             CREATE TABLE ZEXTENDEDATTRIBUTES(Z_PK INTEGER PRIMARY KEY, ZCAMERAMAKE, ZCAMERAMODEL);
             CREATE TABLE ZGENERICALBUM(Z_PK INTEGER PRIMARY KEY, ZTITLE, ZKIND, ZCREATIONDATE, ZCACHEDCOUNT,
                 ZCLOUDOWNERFULLNAME);
             CREATE TABLE ZCLOUDSHAREDALBUMINVITATIONRECORD(Z_PK INTEGER PRIMARY KEY, ZALBUM, ZINVITEEFULLNAME,
                 ZINVITEEEMAILKEY);
             CREATE TABLE Z_28ASSETS(Z_28ALBUMS, Z_3ASSETS);
             CREATE TABLE ZPERSON(Z_PK INTEGER PRIMARY KEY, ZFULLNAME, ZDISPLAYNAME, ZPERSONUUID);
             CREATE TABLE ZDETECTEDFACE(Z_PK INTEGER PRIMARY KEY, ZASSETFORFACE, ZPERSONFORFACE);
             INSERT INTO ZADDITIONALASSETATTRIBUTES
                 VALUES (1, 'IMG_0001.HEIC', 4, 'Asia/Shanghai', 'com.apple.camera', '海边', 8.5);
             INSERT INTO ZEXTENDEDATTRIBUTES VALUES (1, 'Apple', 'iPhone 13');
             INSERT INTO ZASSET VALUES
                 (1, 'DCIM/100APPLE', 'IMG_0001.HEIC', 0, 2, 700000000.5, 700000001, 22.5, 114.1, 0, 4032, 3024, 0,
                  0, NULL, 'U1', 1, 1),
                 (2, 'DCIM/100APPLE', 'IMG_0002.MOV', 1, 100, 700000100, 700000101, -180, -180, 12.5, 1920, 1080, 1,
                  1, 700000200, 'U2', NULL, NULL);
             INSERT INTO ZGENERICALBUM VALUES (1, '旅行', 1505, 700000000, 1, 'Ann Lee'), (2, NULL, 3571, NULL, 0, NULL);
             INSERT INTO ZCLOUDSHAREDALBUMINVITATIONRECORD VALUES (1, 1, NULL, 'bob@example.com');
             INSERT INTO Z_28ASSETS VALUES (1, 1);
             INSERT INTO ZPERSON VALUES (1, '', 'Ann', 'P1'), (2, '', '', 'P2');
             INSERT INTO ZDETECTEDFACE VALUES (1, 1, 1), (2, 2, 2);",
        )
}

/// A library of iOS 13, kept beside the user's.
fn earlier(device: Device) -> Device {
    let library = format!("{HOME}/Library/Photos/Libraries/Syndication.photoslibrary");
    device
        .file(&format!("{library}/originals/A/shared.jpg"), b"jpeg")
        .database(
            &format!("{library}/database/Photos.sqlite"),
            "CREATE TABLE ZGENERICASSET(Z_PK INTEGER PRIMARY KEY, ZDIRECTORY, ZFILENAME, ZKIND, ZKINDSUBTYPE, ZUUID);
             CREATE TABLE ZGENERICALBUM(Z_PK INTEGER PRIMARY KEY, ZTITLE, ZKIND);
             INSERT INTO ZGENERICASSET VALUES (1, 'A', 'shared.jpg', 0, 0, 'U3');",
        )
}

fn recordings(device: Device) -> Device {
    let directory = format!("{HOME}/Containers/Shared/AppGroup/GROUP/Recordings");
    device
        .file(&format!("{directory}/20230308.m4a"), b"audio")
        .database(
            &format!("{directory}/CloudRecordings.db"),
            "CREATE TABLE ZCLOUDRECORDING(Z_PK INTEGER PRIMARY KEY, ZDATE, ZDURATION, ZPATH, ZENCRYPTEDTITLE,
                 ZFOLDER, ZEVICTIONDATE);
             CREATE TABLE ZFOLDER(Z_PK INTEGER PRIMARY KEY, ZENCRYPTEDNAME);
             INSERT INTO ZFOLDER VALUES (1, '会议');
             INSERT INTO ZCLOUDRECORDING VALUES (1, 700000000, 61.5, '20230308.m4a', '周会', 1, NULL),
                 (2, 700000100, 3, 'gone.m4a', '新录音', NULL, 700000200);",
        )
}

/// Every record of every analyzer, values and sources included: a change to what
/// the plugin reports shows up as a reviewed snapshot diff.
#[test]
fn every_analyzer_matches_its_snapshot() {
    let device = [library, earlier, recordings]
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
