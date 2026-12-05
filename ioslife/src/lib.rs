//! Health, wallet and media of an iOS device.
//!
//! Analyzers and their sources (below `private/var/mobile`):
//!   health        Library/Health/healthdb_secure.sqlite
//!   sleep         the same
//!   workouts      the same
//!   medical       Library/MedicalID
//!   transactions  Library/Passes/passes23.sqlite
//!   passes        Library/Passes/Cards
//!   library       Media/iTunes_Control/iTunes/MediaLibrary.sqlitedb
//!   podcasts      MTLibrary.sqlite of Podcasts

mod health;
mod media;
mod wallet;

use lovelycarve_ios::analyzer;
use lovelycarve_plugin::{export_plugin, Analyzer, Plugin, Result, Run};

fn life(id: &str, label: &str, code: fn(&Run) -> Result<()>) -> Analyzer {
    analyzer(id, label, code).category("ioslife")
}

fn plugin() -> Plugin {
    Plugin::new("org.lovelycarve.ioslife")
        .name("iOS健康与生活")
        .description("iPhone 与 iPad 的健康数据、睡眠、运动、医疗急救卡、钱包、音乐与播客")
        .publisher("LovelyTeams")
        .memory("1GiB")
        .uses("plist@1")
        .uses("sqlite@1")
        .icon(include_str!("../icons/plugin.svg"))
        .analyzer(life("health", "健康数据", health::samples).emits::<health::Sample>())
        .analyzer(life("sleep", "睡眠", health::sleep).emits::<health::Sleep>())
        .analyzer(life("workouts", "运动记录", health::workouts).emits::<health::Workout>())
        .analyzer(life("medical", "医疗急救卡", health::medical).emits::<health::Medical>())
        .analyzer(
            life("transactions", "钱包交易", wallet::transactions).emits::<wallet::Transaction>(),
        )
        .analyzer(life("passes", "卡券", wallet::passes).emits::<wallet::Pass>())
        .analyzer(life("library", "媒体资料库", media::library).emits::<media::Item>())
        .analyzer(life("podcasts", "播客", media::podcasts).emits::<media::Podcast>())
}

export_plugin!(plugin);

#[cfg(test)]
mod tests;
