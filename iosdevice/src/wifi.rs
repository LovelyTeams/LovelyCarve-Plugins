//! Wi-Fi networks the device knows and the access points it met in them.

use std::collections::HashMap;

use lovelycarve_ios::{
    dictionary::{hardware_address, text},
    position, property_list, Dictionary,
};
use lovelycarve_plugin::{Geo, Record, Result, Run, SourceRef, Timestamp, Value};

#[derive(Default, Record)]
#[record(
    id = "ios.wifi",
    label = "Wi-Fi 网络",
    title = "{ssid}",
    icon = "icons/wifi.svg"
)]
pub struct Network {
    #[field(label = "网络名称", key)]
    ssid: Option<String>,
    #[field(label = "BSSID", kind = "hash")]
    bssid: Option<String>,
    #[field(label = "安全类型")]
    security: Option<String>,
    #[field(label = "添加时间", timeline = "created")]
    added: Option<Timestamp>,
    #[field(label = "用户连接时间", timeline = "connected")]
    joined_by_user: Option<Timestamp>,
    #[field(label = "自动连接时间", timeline = "connected")]
    joined_by_system: Option<Timestamp>,
    #[field(label = "再前一次连接", hidden)]
    joined_before: Option<Timestamp>,
    #[field(label = "最后发现", timeline = "seen")]
    discovered: Option<Timestamp>,
    #[field(label = "本机私有地址", kind = "hash")]
    private_address: Option<String>,
    #[field(label = "密码修改时间", hidden)]
    password_changed: Option<Timestamp>,
    #[field(label = "最后更新", hidden)]
    updated: Option<Timestamp>,
    #[field(label = "隐藏网络")]
    hidden: Option<bool>,
    #[field(label = "添加原因", hidden)]
    reason: Option<String>,
    #[field(label = "添加它的应用", hidden)]
    bundle: Option<String>,
    #[field(label = "认证页面", hidden)]
    portal: Option<String>,
}

#[derive(Record)]
#[record(
    id = "ios.wifi_access_point",
    label = "Wi-Fi 接入点",
    title = "{ssid} {bssid}",
    icon = "icons/access_point.svg",
    location(position = "position", time = "located")
)]
pub struct AccessPoint {
    #[field(label = "网络名称", key)]
    ssid: Option<String>,
    #[field(label = "BSSID", key, kind = "hash")]
    bssid: Option<String>,
    #[field(label = "最后连接", timeline = "connected")]
    connected: Option<Timestamp>,
    #[field(label = "位置")]
    position: Option<Geo>,
    #[field(label = "定位时间", timeline = "location")]
    located: Option<Timestamp>,
    #[field(label = "信道")]
    channel: Option<i64>,
}

/// Networks of iOS 14 and later, keyed by name.
const KNOWN: &str = "private/var/preferences/com.apple.wifi.known-networks.plist";
/// Networks of earlier versions.
const LISTED: [&str; 2] = [
    "private/var/preferences/SystemConfiguration/com.apple.wifi.plist",
    "private/var/preferences/SystemConfiguration/com.apple.wifi-networks.plist.backup",
];

/// The address the device shows each network instead of its own.
const PRIVATE: &str =
    "private/var/preferences/SystemConfiguration/com.apple.wifi-private-mac-networks.plist";

pub fn run(run: &Run) -> Result<()> {
    let addresses = private_addresses(run)?;
    if let Some(plist) = property_list(run, KNOWN)? {
        if let Some(networks) = Dictionary::of(plist.value()) {
            for (_, network) in networks.entries() {
                if let Some(network) = Dictionary::of(network) {
                    known(run, network, &addresses, plist.source())?;
                }
            }
        }
    }
    for path in LISTED {
        if let Some(plist) = property_list(run, path)? {
            if let Some(root) = Dictionary::of(plist.value()) {
                for network in root.dictionaries("List of known networks") {
                    listed(run, network, plist.source())?;
                }
            }
        }
    }
    Ok(())
}

/// The private address used in each network, by its name.
fn private_addresses(run: &Run) -> Result<HashMap<String, String>> {
    let mut addresses = HashMap::new();
    if let Some(plist) = property_list(run, PRIVATE)? {
        if let Some(root) = Dictionary::of(plist.value()) {
            for network in root.dictionaries("List of scanned networks with private mac") {
                let address = network
                    .dictionary("PRIVATE_MAC_ADDRESS")
                    .and_then(|address| address.get("PRIVATE_MAC_ADDRESS_IN_USE"))
                    .and_then(hardware_address);
                addresses.extend(network.text("SSID_STR").zip(address));
            }
        }
    }
    Ok(addresses)
}

fn known(
    run: &Run,
    network: Dictionary<'_>,
    addresses: &HashMap<String, String>,
    source: &SourceRef,
) -> Result<()> {
    let ssid = network.get("SSID").and_then(name);
    let details = network.dictionary("__OSSpecific__");
    let captive = network.dictionary("CaptiveProfile");
    run.record(&Network {
        ssid: ssid.clone(),
        bssid: details
            .and_then(|details| details.text("BSSID"))
            .map(padded),
        security: network.text("SupportedSecurityTypes"),
        added: network.time("AddedAt"),
        joined_by_user: network.time("JoinedByUserAt"),
        joined_by_system: network.time("JoinedBySystemAt"),
        joined_before: details.and_then(|details| details.time("prevJoined")),
        private_address: ssid.as_ref().and_then(|ssid| addresses.get(ssid).cloned()),
        discovered: network.time("LastDiscoveredAt"),
        password_changed: details
            .and_then(|details| details.time("WiFiNetworkPasswordModificationDate")),
        updated: network.time("UpdatedAt"),
        hidden: network.flag("Hidden"),
        reason: network.text("AddReason"),
        bundle: network.text("BundleID"),
        portal: captive.and_then(|captive| captive.text("UserPortalURL")),
    })
    .source(source.clone())
    .emit()?;
    for point in network.dictionaries("BSSList") {
        let position = position(
            point.float("LocationLatitude"),
            point.float("LocationLongitude"),
            point.float("LocationAccuracy"),
        );
        run.record(&AccessPoint {
            ssid: ssid.clone(),
            bssid: point.text("BSSID").map(padded),
            connected: point.time("LastAssociatedAt"),
            located: point
                .time("LocationTimestamp")
                .filter(|_| position.is_some()),
            position,
            channel: point.int("Channel"),
        })
        .source(source.clone())
        .emit()?;
    }
    Ok(())
}

fn listed(run: &Run, network: Dictionary<'_>, source: &SourceRef) -> Result<()> {
    let ssid = network.get("SSID_STR").and_then(name);
    let captive = network.dictionary("CaptiveProfile");
    run.record(&Network {
        ssid: ssid.clone(),
        bssid: network.text("BSSID").map(padded),
        added: network.time("addedAt"),
        joined_by_user: network.time("lastJoined"),
        joined_by_system: network.time("lastAutoJoined"),
        joined_before: network.time("prevJoined"),
        password_changed: network.time("WiFiNetworkPasswordModificationDate"),
        updated: network.time("lastUpdated"),
        hidden: network.flag("Hidden"),
        portal: captive.and_then(|captive| captive.text("UserPortalURL")),
        ..Network::default()
    })
    .source(source.clone())
    .emit()?;
    for point in network.dictionaries("networkKnownBSSListKey") {
        run.record(&AccessPoint {
            ssid: ssid.clone(),
            bssid: point.text("BSSID").map(padded),
            connected: point.time("lastRoamed"),
            position: None,
            located: None,
            channel: point.int("CHANNEL"),
        })
        .source(source.clone())
        .emit()?;
    }
    Ok(())
}

/// A network name: text, or bytes in no known encoding.
fn name(value: &Value) -> Option<String> {
    text(value).or_else(|| {
        value
            .as_slice()
            .map(|bytes| String::from_utf8_lossy(bytes).into_owned())
    })
}

/// A hardware address with both digits of each byte.
fn padded(address: String) -> String {
    address
        .split(':')
        .map(|byte| format!("{byte:0>2}"))
        .collect::<Vec<_>>()
        .join(":")
}
