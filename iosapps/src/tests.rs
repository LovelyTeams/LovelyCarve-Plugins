use lovelycarve_ios::{
    protobuf::{encode, Field},
    testing::{self, Device},
};

mod messengers;
mod more;
mod social;

use super::plugin;

const APPS: &str = "private/var/mobile/Containers/Data/Application";
const GROUPS: &str = "private/var/mobile/Containers/Shared/AppGroup";

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The account `wxid_me` (its directory is the MD5 of the name), a friend and a group.
fn wechat(device: Device) -> Device {
    let root = format!("{APPS}/WECHAT/Documents/{}", hash("wxid_me"));
    let names = |name: &str, alias: &str, remark: &str| {
        let text = |text: &str| Field::Bytes(text.to_owned().leak().as_bytes());
        hex(&encode(&[
            (1, text(name)),
            (2, text(alias)),
            (3, text(remark)),
        ]))
    };
    let room = hex(&encode(&[(1, Field::Bytes(b"wxid_ann;wxid_bob"))]));
    device
        .file(&format!("{root}/Img/{}/2.pic", hash("wxid_ann")), b"jpeg")
        .database(
            &format!("{root}/DB/WCDB_Contact.sqlite"),
            &format!(
                "CREATE TABLE Friend(userName TEXT PRIMARY KEY, dbContactRemark BLOB, dbContactChatRoom BLOB);
                 INSERT INTO Friend VALUES ('wxid_me', x'{}', NULL), ('wxid_ann', x'{}', NULL),
                     ('wxid_bob', x'{}', NULL), ('1@chatroom', x'{}', x'{room}');",
                names("我", "me2024", ""),
                names("Ann", "ann_lee", "李安"),
                names("Bob", "", ""),
                names("周末爬山", "", ""),
            ),
        )
        .database(
            &format!("{root}/DB/message_1.sqlite"),
            &format!(
                "CREATE TABLE \"Chat_{ann}\"(MesLocalID INTEGER PRIMARY KEY, MesSvrID, CreateTime, Des, Type, Message);
                 CREATE TABLE \"Chat_{room}\"(MesLocalID INTEGER PRIMARY KEY, MesSvrID, CreateTime, Des, Type, Message);
                 INSERT INTO \"Chat_{ann}\" VALUES
                     (1, 9001, 1700000000, 1, 1, '你好'),
                     (2, 9002, 1700000010, 0, 3, '<msg><img length=\"1\"/></msg>'),
                     (3, 9003, 1700000020, 1, 48, '<msg><location x=\"22.5\" y=\"114.1\" label=\"南山\"/></msg>'),
                     (4, 9004, 1700000030, 1, 10000, '\"Ann\" 撤回了一条消息');
                 INSERT INTO \"Chat_{room}\" VALUES (1, 9005, 1700000040, 1, 1, 'wxid_bob:\n走吗？');",
                ann = hash("wxid_ann"),
                room = hash("1@chatroom"),
            ),
        )
}

fn hash(account: &str) -> String {
    use md5::Digest;
    hex(&md5::Md5::digest(account.as_bytes()))
}

fn whatsapp(device: Device) -> Device {
    let group = format!("{GROUPS}/WHATSAPP");
    device
        .file(&format!("{group}/Message/Media/1@s.whatsapp.net/a/photo.jpg"), b"jpeg")
        .database(
            &format!("{group}/ChatStorage.sqlite"),
            "CREATE TABLE ZWAMESSAGE(Z_PK INTEGER PRIMARY KEY, ZSTANZAID, ZMESSAGEDATE, ZISFROMME, ZFROMJID, ZTEXT,
                 ZMESSAGETYPE, ZCHATSESSION, ZGROUPMEMBER, ZMEDIAITEM);
             CREATE TABLE ZWACHATSESSION(Z_PK INTEGER PRIMARY KEY, ZPARTNERNAME, ZCONTACTJID, ZGROUPINFO);
             CREATE TABLE ZWAGROUPINFO(Z_PK INTEGER PRIMARY KEY, ZCREATIONDATE, ZCREATORJID);
             CREATE TABLE ZWAGROUPMEMBER(Z_PK INTEGER PRIMARY KEY, ZCHATSESSION, ZMEMBERJID);
             CREATE TABLE ZWAMEDIAITEM(Z_PK INTEGER PRIMARY KEY, ZMEDIALOCALPATH, ZLATITUDE, ZLONGITUDE);
             CREATE TABLE ZWAPROFILEPUSHNAME(ZJID, ZPUSHNAME);
             INSERT INTO ZWACHATSESSION VALUES (1, 'Ann Lee', '8613800138000@s.whatsapp.net', NULL), (2, '周末', '1@g.us', 1);
             INSERT INTO ZWAGROUPINFO VALUES (1, 690000000, '15550100001@s.whatsapp.net');
             INSERT INTO ZWAGROUPMEMBER VALUES (1, 2, '15550100001@s.whatsapp.net');
             INSERT INTO ZWAPROFILEPUSHNAME VALUES ('15550100001@s.whatsapp.net', 'Bob');
             INSERT INTO ZWAMEDIAITEM VALUES (1, 'Media/1@s.whatsapp.net/a/photo.jpg', 600, 800), (2, NULL, 22.5, 114.1);
             INSERT INTO ZWAMESSAGE VALUES
                 (1, 'M1', 700000000, 0, '8613800138000@s.whatsapp.net', '你好', 0, 1, NULL, NULL),
                 (2, 'M2', 700000010, 1, NULL, NULL, 1, 1, NULL, 1),
                 (3, 'M3', 700000020, 0, '1@g.us', NULL, 5, 2, 1, 2),
                 (4, 'M4', 700000030, 0, '8613800138000@s.whatsapp.net', NULL, 14, 1, NULL, NULL);",
        )
        .database(
            &format!("{group}/ContactsV2.sqlite"),
            "CREATE TABLE ZWAADDRESSBOOKCONTACT(Z_PK INTEGER PRIMARY KEY, ZFULLNAME, ZPHONENUMBER, ZABOUTTEXT,
                 ZABOUTTIMESTAMP, ZWHATSAPPID);
             INSERT INTO ZWAADDRESSBOOKCONTACT VALUES
                 (1, 'Ann Lee', '+86 138 0013 8000', '忙', 700000000, '8613800138000@s.whatsapp.net');",
        )
        .database(
            &format!("{group}/CallHistory.sqlite"),
            "CREATE TABLE ZWACDCALLEVENT(Z_PK INTEGER PRIMARY KEY, Z1CALLEVENTS, ZDATE, ZDURATION, ZOUTCOME,
                 ZGROUPCALLCREATORUSERJIDSTRING);
             CREATE TABLE ZWACDCALLEVENTPARTICIPANT(Z_PK INTEGER PRIMARY KEY, Z1PARTICIPANTS, ZJIDSTRING);
             INSERT INTO ZWACDCALLEVENT VALUES (1, 1, 700000100, 60.5, 0, '8613800138000@s.whatsapp.net');
             INSERT INTO ZWACDCALLEVENTPARTICIPANT VALUES (1, 1, '8613800138000@s.whatsapp.net');",
        )
}

/// Every record of every app, values and sources included: a change to what the
/// plugin reports shows up as a reviewed snapshot diff.
#[test]
fn every_app_matches_its_snapshot() {
    let device = [
        wechat,
        whatsapp,
        messengers::encrypted,
        messengers::google,
        messengers::groupme,
        messengers::kik,
        messengers::line,
        messengers::others,
        messengers::potato,
        messengers::slack,
        messengers::viber,
        more::apps,
        social::discord,
        social::instagram,
        social::messenger,
        social::others,
        social::snapchat,
        social::telegram,
        social::tiktok,
    ]
    .iter()
    .fold(Device::new(), |device, app| app(device));
    insta::assert_snapshot!(device.snapshot(plugin));
}

/// Counts of records and warnings on real extractions.
#[test]
#[ignore = "needs LOVELYCARVE_IOS_CORPUS"]
fn corpus() {
    testing::run_corpus(plugin);
}
