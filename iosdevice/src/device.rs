//! What identifies the device, collected from the property lists that name it.

use std::collections::HashSet;

use lovelycarve_ios::{
    dictionary::{hardware_address, text},
    joined, present, property_list, unix_time, Database, Dictionary,
};
use lovelycarve_plugin::{Record, Result, Run, SourceRef, TimeConversion, Timestamp};

#[derive(Record)]
#[record(
    id = "ios.device_info",
    label = "设备信息",
    title = "{name}",
    icon = "icons/info.svg",
    properties(value = "value", label = "name", secondary = "key")
)]
pub struct DeviceInfo {
    #[field(label = "名称", key)]
    name: String,
    #[field(label = "键")]
    key: String,
    #[field(label = "值", key)]
    value: String,
}

const SYSTEM: &[(&str, &str)] = &[
    ("ProductName", "系统"),
    ("ProductVersion", "系统版本"),
    ("ProductBuildVersion", "构建号"),
];

/// Property lists and their entries worth reading: a key (`/` descends into a
/// dictionary) and its name.
const ENTRIES: [(&str, &[(&str, &str)]); 10] = [
    (
        "private/var/installd/Library/MobileInstallation/LastBuildInfo.plist",
        SYSTEM,
    ),
    ("System/Library/CoreServices/SystemVersion.plist", SYSTEM),
    (
        "private/var/root/Library/Lockdown/data_ark.plist",
        &[
            ("-DeviceName", "设备名称"),
            ("-TimeZone", "时区"),
            ("com.apple.international-Language", "语言"),
            ("com.apple.international-Locale", "地区"),
            ("com.apple.purplebuddy-SetupState", "设置方式"),
            (
                "com.apple.iTunes.backup-LastBackupComputerName",
                "最近备份到的电脑",
            ),
            (
                "com.apple.iTunes.backup-LastBackupComputerType",
                "最近备份到的电脑类型",
            ),
        ],
    ),
    (
        "private/var/wireless/Library/Preferences/com.apple.commcenter.plist",
        &[
            ("ReportedPhoneNumber", "手机号码"),
            ("imei", "IMEI"),
            ("meid", "MEID"),
            ("LastKnownICCID", "ICCID"),
        ],
    ),
    (
        "private/var/wireless/Library/Preferences/com.apple.commcenter.device_specific_nobackup.plist",
        &[
            ("ReportedPhoneNumber", "手机号码"),
            ("meid", "MEID"),
            ("ReportedSubscriberIdentity", "ICCID"),
            ("kPostponementTicket/ActivationState", "激活状态"),
        ],
    ),
    (
        "private/var/preferences/SystemConfiguration/preferences.plist",
        &[
            ("System/System/ComputerName", "设备名称"),
            ("System/Network/HostNames/LocalHostName", "主机名"),
            ("Model", "型号代码"),
        ],
    ),
    (
        "private/var/preferences/SystemConfiguration/com.apple.wifi.plist",
        &[("hwMacAddressMacRandomisation", "Wi-Fi 硬件地址")],
    ),
    (
        "private/var/mobile/Library/Preferences/com.apple.mobile.ldbackup.plist",
        &[
            ("CloudBackupEnabled", "iCloud 备份已开启"),
            ("LastCloudBackupDate", "最近的 iCloud 备份"),
            ("LastiTunesBackupDate", "最近的电脑备份"),
        ],
    ),
    (
        "private/var/mobile/Library/Preferences/com.apple.sharingd.plist",
        &[
            ("AirDropID", "隔空投送标识"),
            ("DiscoverableMode", "隔空投送可见范围"),
        ],
    ),
    (
        "__backup/Info.plist",
        &[
            ("Device Name", "设备名称"),
            ("Product Name", "型号"),
            ("Product Type", "型号代码"),
            ("Product Version", "系统版本"),
            ("Build Version", "构建号"),
            ("Serial Number", "序列号"),
            ("Unique Identifier", "UDID"),
            ("IMEI", "IMEI"),
            ("IMEI 2", "IMEI"),
            ("MEID", "MEID"),
            ("ICCID", "ICCID"),
            ("Phone Number", "手机号码"),
            ("Last Backup Date", "备份时间"),
            ("iTunes Version", "备份所用的 iTunes 版本"),
        ],
    ),
];

struct Report<'a> {
    run: &'a Run,
    /// The names and values reported, in order: several files hold the same.
    seen: Vec<(String, String)>,
    known: HashSet<(String, String)>,
}

impl Report<'_> {
    fn add(&mut self, name: &str, key: &str, value: String, source: SourceRef) -> Result<()> {
        let Some(value) = present(Some(value)) else {
            return Ok(());
        };
        let pair = (name.to_owned(), value);
        if !self.known.insert(pair.clone()) {
            return Ok(());
        }
        self.run
            .record(&DeviceInfo {
                name: pair.0.clone(),
                key: key.to_owned(),
                value: pair.1.clone(),
            })
            .source(source)
            .emit()?;
        self.seen.push(pair);
        Ok(())
    }

    /// The first value reported as `name`.
    fn first(&self, name: &str) -> Option<String> {
        self.seen
            .iter()
            .find(|(known, _)| known == name)
            .map(|(_, value)| value.clone())
    }
}

/// The value at `path` (keys joined by `/`) as text.
fn entry(root: Dictionary<'_>, path: &str) -> Option<String> {
    let (directory, key) = match path.rsplit_once('/') {
        Some((directories, key)) => (
            directories
                .split('/')
                .try_fold(root, |current, key| current.dictionary(key))?,
            key,
        ),
        None => (root, path),
    };
    let value = directory.get(key)?;
    if key.ends_with("BackupDate") {
        let time = TimeConversion::MacAbsolute.read(value.as_f64()?)?;
        return Some(time.as_str().to_owned());
    }
    hardware_address(value).or_else(|| text(value))
}

pub fn run(run: &Run) -> Result<()> {
    let mut report = Report {
        run,
        seen: Vec::new(),
        known: HashSet::new(),
    };
    for (path, entries) in ENTRIES {
        let Some(plist) = property_list(run, path)? else {
            continue;
        };
        let Some(root) = Dictionary::of(plist.value()) else {
            continue;
        };
        for (key, name) in entries {
            if let Some(value) = entry(root, key) {
                report.add(name, key, value, plist.source().clone())?;
            }
        }
        // The IMEI of each SIM slot.
        for slot in root.dictionaries("imeis") {
            if let Some(imei) = slot.text("second") {
                report.add("IMEI", "imeis", imei, plist.source().clone())?;
            }
        }
    }
    let locations = "private/var/root/Library/Caches/locationd/consolidated.db";
    if let Some(database) = Database::open(run, locations)? {
        if database.has_table("TableInfo")? {
            let sql = "SELECT DISTINCT SerialNumber FROM TableInfo";
            database.rows(run, sql, |row| match row.read("SerialNumber") {
                Some(serial) => {
                    let source = database.row("TableInfo", None);
                    report.add("序列号", "SerialNumber", serial, source)
                }
                None => Ok(()),
            })?;
        }
    }
    let zone = match time_zone(run)? {
        Some(zone) => Some(zone),
        None => report.first("时区"),
    };
    if let Some(zone) = zone {
        run.provide("timezone", zone)?;
    }
    if let Some(name) = report.first("设备名称") {
        run.provide("hostname", name)?;
    }
    Ok(())
}

/// The time zone the device was set to: the zone file its clock links to.
fn time_zone(run: &Run) -> Result<Option<String>> {
    let nodes = run
        .require_view()?
        .list_or_empty("private/var/db/timezone")?;
    Ok(nodes
        .into_iter()
        .find(|node| node.name == "localtime")
        .and_then(|node| node.link_target)
        .and_then(|target| Some(target.split_once("zoneinfo/")?.1.to_owned())))
}

#[derive(Record)]
#[record(
    id = "ios.system_event",
    label = "系统更新与抹掉",
    title = "{kind} {detail}",
    icon = "icons/system_event.svg"
)]
pub struct SystemEvent {
    #[field(label = "时间", timeline = "install", key)]
    time: Option<Timestamp>,
    #[field(
        label = "事件",
        key,
        kind = "enum",
        choices = "update=系统更新,erase=抹掉设备"
    )]
    kind: &'static str,
    #[field(label = "版本")]
    detail: Option<String>,
}

/// When systems were installed, and when the device was last erased.
pub fn history(run: &Run) -> Result<()> {
    let view = run.require_view()?;
    let pattern = "private/var/containers/Data/System/*/history/installHistory.db";
    for database in Database::open_all(run, &[pattern])? {
        let sql = "SELECT rowid AS pk, date, name, build FROM logs ORDER BY date, rowid";
        database.records(run, "logs", sql, |row| {
            Ok(Some(SystemEvent {
                time: unix_time(row, "date"),
                kind: "update",
                detail: joined([row.read("name"), row.read("build")], " "),
            }))
        })?;
    }
    // Erasing leaves an empty file.
    let path = "private/var/root/.obliterated";
    if let Some(node) = view.stat(path)? {
        let times = node.timestamps;
        let time = times.created.or(times.birth).or(times.modified);
        let event = SystemEvent {
            time: time.as_deref().and_then(Timestamp::parse),
            kind: "erase",
            detail: None,
        };
        run.record(&event).source(view.source(path)).emit()?;
    }
    Ok(())
}
