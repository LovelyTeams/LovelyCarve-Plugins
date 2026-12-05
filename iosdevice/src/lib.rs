//! What identifies an iOS device: the device, its accounts and SIM cards, apps
//! and permissions, networks and pairings.
//!
//! Analyzers and their sources (below `private/var`):
//!   device       installd LastBuildInfo, Lockdown data_ark, CommCenter, SystemConfiguration,
//!                locationd consolidated.db, Info.plist of a backup
//!   accounts     mobile/Library/Accounts/Accounts3.sqlite
//!   sim          wireless/Library/Databases/CellularUsage.db
//!   apps         mobile/Library/FrontBoard/applicationState.db, iTunesMetadata.plist and
//!                Info.plist of each app
//!   permissions  mobile/Library/TCC/TCC.db
//!   wifi         preferences/com.apple.wifi*.plist
//!   bluetooth    com.apple.MobileBluetooth property list and databases
//!   leases       db/dhcpclient/leases
//!   usage        wireless/Library/Databases/DataUsage.sqlite
//!   pairings     root/Library/Lockdown/pair_records
//!   history      installHistory.db, root/.obliterated
//!   credentials  the keychain, as the extraction tool read it
//!   profiles     ConfigurationProfiles of the system group
//!   devices      mobile/Library/Application Support/com.apple.akd/devicelist.db

mod accounts;
mod apps;
mod bluetooth;
mod device;
mod network;
mod permissions;
mod security;
mod wifi;

use lovelycarve_ios::analyzer;
use lovelycarve_plugin::{export_plugin, Analyzer, Plugin, Result, Run};

fn device(id: &str, label: &str, code: fn(&Run) -> Result<()>) -> Analyzer {
    analyzer(id, label, code).category("iosdevice")
}

fn network(id: &str, label: &str, code: fn(&Run) -> Result<()>) -> Analyzer {
    analyzer(id, label, code).category("iosnetwork")
}

fn plugin() -> Plugin {
    Plugin::new("org.lovelycarve.iosdevice")
        .name("iOS设备信息")
        .description(
            "iPhone 与 iPad 的设备、账号与密码、SIM 卡、应用与权限、Wi-Fi、蓝牙、流量与配对电脑",
        )
        .publisher("LovelyTeams")
        .memory("1GiB")
        .uses("sqlite@1")
        .uses("plist@1")
        .icon(include_str!("../icons/plugin.svg"))
        .analyzer(
            device("device", "设备信息", device::run)
                .emits::<device::DeviceInfo>()
                .provides(["hostname", "timezone"]),
        )
        .analyzer(
            device("history", "系统更新与抹掉", device::history).emits::<device::SystemEvent>(),
        )
        .analyzer(device("accounts", "账号", accounts::accounts).emits::<accounts::Account>())
        .analyzer(
            device("devices", "Apple 账户设备", accounts::devices)
                .emits::<accounts::AccountDevice>(),
        )
        .analyzer(device("sim", "SIM 卡", accounts::sims).emits::<accounts::Sim>())
        .analyzer(device("apps", "安装的应用", apps::run).emits::<apps::App>())
        .analyzer(
            device("permissions", "应用权限", permissions::run).emits::<permissions::Permission>(),
        )
        .analyzer(
            device("credentials", "钥匙串密码", security::credentials)
                .emits::<security::Credential>(),
        )
        .analyzer(
            device("profiles", "配置描述文件", security::profiles).emits::<security::Profile>(),
        )
        .analyzer(
            network("wifi", "Wi-Fi 网络", wifi::run)
                .emits::<wifi::Network>()
                .emits::<wifi::AccessPoint>(),
        )
        .analyzer(network("bluetooth", "蓝牙设备", bluetooth::run).emits::<bluetooth::Device>())
        .analyzer(network("leases", "IP 地址租约", network::leases).emits::<network::Lease>())
        .analyzer(network("usage", "应用流量", network::usage).emits::<network::Usage>())
        .analyzer(network("pairings", "配对的电脑", network::pairings).emits::<network::Pairing>())
}

export_plugin!(plugin);

#[cfg(test)]
mod tests;
