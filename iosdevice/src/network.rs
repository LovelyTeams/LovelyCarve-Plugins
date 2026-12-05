//! Addresses the device had, the traffic of its apps and the computers it
//! trusts.

use lovelycarve_ios::{dictionary::hardware_address, property_list, Database, Dictionary};
use lovelycarve_plugin::{Record, Result, Run, TimeConversion, Timestamp};

#[derive(Record)]
#[record(
    id = "ios.ip_lease",
    label = "IP 地址租约",
    title = "{address} ({ssid})",
    icon = "icons/lease.svg"
)]
pub struct Lease {
    #[field(label = "IP 地址", kind = "ip", key)]
    address: Option<String>,
    #[field(label = "网络名称", key)]
    ssid: Option<String>,
    #[field(label = "开始时间", timeline = "connected", key)]
    started: Option<Timestamp>,
    #[field(label = "时长", kind = "duration")]
    length: Option<i64>,
    #[field(label = "路由器地址", kind = "ip")]
    router: Option<String>,
    #[field(label = "路由器硬件地址", kind = "hash")]
    router_hardware: Option<String>,
    #[field(label = "接口")]
    interface: String,
}

pub fn leases(run: &Run) -> Result<()> {
    let view = run.require_view()?;
    for path in view.find(&["private/var/db/dhcpclient/leases/*"])? {
        let Some(plist) = property_list(run, &path)? else {
            continue;
        };
        let Some(lease) = Dictionary::of(plist.value()) else {
            continue;
        };
        let name = path.rsplit('/').next().unwrap_or(&path);
        run.record(&Lease {
            address: lease.text("IPAddress"),
            ssid: lease.text("SSID"),
            started: lease.time("LeaseStartDate"),
            length: lease.int("LeaseLength"),
            router: lease.text("RouterIPAddress"),
            router_hardware: lease
                .get("RouterHardwareAddress")
                .and_then(hardware_address),
            // `en0.plist`, or `en0-1,<hardware address>` of earlier versions.
            interface: name.split(['.', '-']).next().unwrap_or(name).to_owned(),
        })
        .source(plist.source().clone())
        .emit()?;
    }
    Ok(())
}

#[derive(Record)]
#[record(
    id = "ios.data_usage",
    label = "应用流量",
    title = "{bundle}",
    icon = "icons/usage.svg"
)]
pub struct Usage {
    #[field(label = "应用", key)]
    bundle: Option<String>,
    #[field(label = "进程", key)]
    process: Option<String>,
    #[field(label = "Wi-Fi 接收", kind = "size")]
    wifi_in: Option<u64>,
    #[field(label = "Wi-Fi 发送", kind = "size")]
    wifi_out: Option<u64>,
    #[field(label = "蜂窝接收", kind = "size")]
    cellular_in: Option<u64>,
    #[field(label = "蜂窝发送", kind = "size")]
    cellular_out: Option<u64>,
    #[field(label = "首次使用", timeline = "created")]
    first: Option<Timestamp>,
    #[field(label = "最后使用", timeline = "used")]
    last: Option<Timestamp>,
    #[field(label = "统计时间", hidden)]
    counted: Option<Timestamp>,
}

pub fn usage(run: &Run) -> Result<()> {
    let path = "private/var/wireless/Library/Databases/DataUsage.sqlite";
    let Some(database) = Database::open(run, path)? else {
        return Ok(());
    };
    // Rows of kind 257 repeat the totals of the others.
    let sql =
        "SELECT u.Z_PK, u.ZTIMESTAMP AS counted, u.ZWIFIIN, u.ZWIFIOUT, u.ZWWANIN, u.ZWWANOUT,
                      p.ZFIRSTTIMESTAMP AS first, p.ZTIMESTAMP AS last, p.ZBUNDLENAME, p.ZPROCNAME
               FROM ZLIVEUSAGE u LEFT JOIN ZPROCESS p ON p.Z_PK = u.ZHASPROCESS
               WHERE coalesce(u.ZKIND, 0) != 257";
    database.rows(run, sql, |row| {
        let bytes = |column: &str| {
            row.read::<f64>(column)
                .filter(|bytes| *bytes >= 0.0)
                .map(|bytes| bytes as u64)
        };
        run.record(&Usage {
            bundle: row.read("ZBUNDLENAME"),
            process: row.read("ZPROCNAME"),
            wifi_in: bytes("ZWIFIIN"),
            wifi_out: bytes("ZWIFIOUT"),
            cellular_in: bytes("ZWWANIN"),
            cellular_out: bytes("ZWWANOUT"),
            first: row.time("first", TimeConversion::MacAbsolute),
            last: row.time("last", TimeConversion::MacAbsolute),
            counted: row.time("counted", TimeConversion::MacAbsolute),
        })
        .source(database.row("ZLIVEUSAGE", row.read("Z_PK")))
        .emit()
    })
}

#[derive(Record)]
#[record(
    id = "ios.pairing",
    label = "配对的电脑",
    title = "{host}",
    icon = "icons/pairing.svg"
)]
pub struct Pairing {
    #[field(label = "电脑名称")]
    host: Option<String>,
    #[field(label = "电脑型号")]
    model: Option<String>,
    #[field(label = "电脑序列号")]
    serial: Option<String>,
    #[field(label = "配对时间", timeline = "created")]
    created: Option<Timestamp>,
    #[field(label = "主机 ID", key)]
    host_id: Option<String>,
    #[field(label = "系统 BUID", hidden)]
    system: Option<String>,
    #[field(label = "已移走的记录")]
    moved_aside: bool,
}

pub fn pairings(run: &Run) -> Result<()> {
    let view = run.require_view()?;
    for path in view.find(&[
        "private/var/root/Library/Lockdown/pair_records/*.plist",
        "private/var/root/Library/Lockdown/pair_records.movedaside/*.plist",
    ])? {
        let Some(plist) = property_list(run, &path)? else {
            continue;
        };
        let Some(record) = Dictionary::of(plist.value()) else {
            continue;
        };
        run.record(&Pairing {
            host: record.text("HostName"),
            model: record.text("MarketingName"),
            serial: record.text("SerialNumber"),
            created: record
                .int("WallTimeWhenCreated")
                .and_then(|seconds| TimeConversion::Unix.read(seconds)),
            host_id: record.text("HostID"),
            system: record.text("SystemBUID"),
            moved_aside: path.contains("/pair_records.movedaside/"),
        })
        .source(plist.source().clone())
        .emit()?;
    }
    Ok(())
}
