//! The photo library of iOS and Voice Memos.
//!
//! Analyzers and their sources (below `private/var/mobile`):
//!   photos      Media/PhotoData/Photos.sqlite and the libraries beside it
//!   albums      the same
//!   people      the same
//!   recordings  Containers/Shared/AppGroup/*/Recordings/CloudRecordings.db

mod library;
mod recordings;

use lovelycarve_ios::analyzer;
use lovelycarve_plugin::{export_plugin, Analyzer, Plugin, Result, Run};

fn media(id: &str, label: &str, code: fn(&Run) -> Result<()>) -> Analyzer {
    analyzer(id, label, code).category("iosphotos")
}

fn plugin() -> Plugin {
    Plugin::new("org.lovelycarve.iosphotos")
        .name("iOS照片")
        .description("iPhone 与 iPad 的照片、视频、相簿与人物，以及语音备忘录")
        .publisher("LovelyTeams")
        .memory("1GiB")
        .uses("sqlite@1")
        .icon(include_str!("../icons/plugin.svg"))
        .analyzer(media("photos", "照片与视频", library::photos).emits::<library::Photo>())
        .analyzer(media("albums", "相簿", library::albums).emits::<library::Album>())
        .analyzer(media("people", "照片中的人物", library::people).emits::<library::Person>())
        .analyzer(
            media("recordings", "语音备忘录", recordings::run).emits::<recordings::Recording>(),
        )
}

export_plugin!(plugin);

#[cfg(test)]
mod tests;
