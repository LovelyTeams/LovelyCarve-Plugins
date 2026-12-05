//! Where an iOS device was.
//!
//! Analyzers and their sources:
//!   visits    routined Cache.sqlite, Cloud-V2.sqlite, Local.sqlite, Biome
//!   points    routined Cache.sqlite, the workout routes of Health
//!   cars      routined Local.sqlite
//!   maps      MapsSync_0.0.1 of Apple Maps
//!   networks  locationd cache_encryptedB.db
//!   wifi      WiFiNetworkStoreModel.sqlite
//!   clients   locationd clients.plist
//!   find_my   the caches of Find My

mod find_my;
mod maps;
mod routine;
mod services;

use lovelycarve_ios::analyzer;
use lovelycarve_plugin::{export_plugin, Analyzer, Plugin, Result, Run};

fn place(id: &str, label: &str, code: fn(&Run) -> Result<()>) -> Analyzer {
    analyzer(id, label, code).category("ioslocation")
}

fn plugin() -> Plugin {
    Plugin::new("org.lovelycarve.ioslocation")
        .name("iOS位置")
        .description("iPhone 与 iPad 到访的地点、位置轨迹、停车位置、地图记录、附近基站与 Wi-Fi，以及「查找」中的设备与物品")
        .publisher("LovelyTeams")
        .memory("1GiB")
        .uses("sqlite@1")
        .uses("plist@1")
        .icon(include_str!("../icons/plugin.svg"))
        .analyzer(place("visits", "到访地点", routine::visits).emits::<routine::Visit>())
        .analyzer(place("points", "位置轨迹", routine::locations).emits::<routine::Location>())
        .analyzer(place("cars", "停车位置", routine::parked_cars).emits::<routine::ParkedCar>())
        .analyzer(place("find_my", "查找", find_my::found).emits::<find_my::Found>())
        .analyzer(place("maps", "地图记录", maps::places).emits::<maps::MapPlace>())
        .analyzer(
            place("networks", "附近基站与 Wi-Fi", services::networks)
                .emits::<services::Cell>()
                .emits::<services::AccessPoint>(),
        )
        .analyzer(
            place("wifi", "Wi-Fi 连接位置", services::wifi_places).emits::<services::WifiPlace>(),
        )
        .analyzer(place("clients", "使用定位的应用", services::clients).emits::<services::Client>())
}

export_plugin!(plugin);

#[cfg(test)]
mod tests;
