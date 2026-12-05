//! Bluetooth devices the device paired with or met.

use lovelycarve_ios::{property_list, Database, Dictionary};
use lovelycarve_plugin::{Record, Result, Run, TimeConversion, Timestamp};

#[derive(Record)]
#[record(
    id = "ios.bluetooth",
    label = "蓝牙设备",
    title = "{name} {address}",
    icon = "icons/bluetooth.svg",
    group = "relation"
)]
pub struct Device {
    #[field(label = "名称")]
    name: Option<String>,
    #[field(label = "地址", key)]
    address: Option<String>,
    #[field(
        label = "关系",
        kind = "enum",
        choices = "paired=已配对,paired_le=已配对（低功耗）,seen_le=附近出现过（低功耗）"
    )]
    relation: &'static str,
    #[field(label = "最后出现", timeline = "seen")]
    last_seen: Option<Timestamp>,
    #[field(label = "最后出现（原始值）", hidden)]
    last_seen_raw: Option<i64>,
    #[field(label = "UUID", key, hidden)]
    uuid: Option<String>,
}

/// Databases of Bluetooth Low Energy devices: file, table and relation.
const DATABASES: [(&str, &str, &str); 2] = [
    (
        "com.apple.MobileBluetooth.ledevices.paired.db",
        "PairedDevices",
        "paired_le",
    ),
    (
        "com.apple.MobileBluetooth.ledevices.other.db",
        "OtherDevices",
        "seen_le",
    ),
];

/// The files called `name`, among the databases and preferences of a system
/// container, or of the user before iOS 12.
fn find(run: &Run, name: &str) -> Result<Vec<String>> {
    run.require_view()?.find(&[
        &format!("private/var/containers/Shared/SystemGroup/*/Library/*/{name}"),
        &format!("private/var/mobile/Library/*/{name}"),
    ])
}

pub fn run(run: &Run) -> Result<()> {
    for path in find(run, "com.apple.MobileBluetooth.devices.plist")? {
        let Some(plist) = property_list(run, &path)? else {
            continue;
        };
        let Some(devices) = Dictionary::of(plist.value()) else {
            continue;
        };
        for (address, device) in devices.entries() {
            let Some(device) = Dictionary::of(device) else {
                continue;
            };
            run.record(&Device {
                name: device
                    .text("UserNameKey")
                    .or_else(|| device.text("Name"))
                    .or_else(|| device.text("DefaultName")),
                address: Some(address.to_owned()),
                relation: "paired",
                last_seen: device
                    .float("LastSeenTime")
                    .and_then(|seconds| TimeConversion::Unix.read(seconds)),
                last_seen_raw: None,
                uuid: None,
            })
            .source(plist.source().clone())
            .emit()?;
        }
    }
    for (name, table, relation) in DATABASES {
        for path in find(run, name)? {
            let Some(database) = Database::open(run, &path)? else {
                continue;
            };
            let sql = format!(
                "SELECT rowid AS id, Uuid, Name, Address, ResolvedAddress, LastSeenTime FROM {table}"
            );
            database.rows(run, &sql, |row| {
                let resolved: Option<String> = row.read("ResolvedAddress");
                run.record(&Device {
                    name: row.read("Name"),
                    address: resolved
                        .filter(|address| !address.is_empty())
                        .or_else(|| row.read("Address")),
                    relation,
                    // What these databases count from is not known.
                    last_seen: None,
                    last_seen_raw: row.read("LastSeenTime"),
                    uuid: row.read("Uuid"),
                })
                .source(database.row(table, row.read("id")))
                .emit()
            })?;
        }
    }
    Ok(())
}
