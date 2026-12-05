//! How an iOS device was used: apps, states, media, people and notifications.
//!
//! Analyzers and their sources (below `private/var/mobile/Library`):
//!   apps           CoreDuet/Knowledge/knowledgeC.db, Biome
//!   installs       storeSystem.db and AMDSQLite.db of the App Store, knowledgeC.db, Biome
//!   screentime     Application Support/com.apple.remotemanagementd
//!   states         knowledgeC.db, Biome
//!   playbacks      knowledgeC.db, Biome
//!   interactions   CoreDuet/People/interactionC.db
//!   notifications  UserNotifications, knowledgeC.db, Biome
//!   kept           Biome
//!   activities     knowledgeC.db, Biome
//!   intents        knowledgeC.db, Biome
//!   actions        Biome
//!   privacy        PrivacyAccounting
//!   shortcuts      Shortcuts/Shortcuts.sqlite
//!   alarms         Preferences/com.apple.mobiletimerd.plist
//!   recents        Recents/Recents
//!   replacements   KeyboardServices/TextReplacements.db
//!   searches       Spotlight, Photos, Music, Biome
//!   words          Keyboard/*-dynamic.lm, Biome

mod actions;
mod contents;
mod device;
mod habits;
mod people;
mod usage;

use lovelycarve_ios::analyzer;
use lovelycarve_plugin::{export_plugin, Analyzer, Plugin, Result, Run};

fn trace(id: &str, label: &str, code: fn(&Run) -> Result<()>) -> Analyzer {
    analyzer(id, label, code).category("iosactivity")
}

fn plugin() -> Plugin {
    Plugin::new("org.lovelycarve.iosactivity")
        .name("iOS使用痕迹")
        .description("iPhone 与 iPad 的应用使用、安装、屏幕使用时间、设备状态、媒体播放、联系人往来、通知、系统留存的信息与邮件、应用内活动、快捷指令、闹钟与键盘学习的词")
        .publisher("LovelyTeams")
        .memory("1GiB")
        .uses("sqlite@1")
        .uses("plist@1")
        .icon(include_str!("../icons/plugin.svg"))
        .analyzer(trace("apps", "应用使用", usage::apps).emits::<usage::AppUse>())
        .analyzer(trace("installs", "应用安装记录", usage::installs).emits::<usage::Install>())
        .analyzer(
            trace("screentime", "屏幕使用时间", usage::screen_time).emits::<usage::ScreenTime>(),
        )
        .analyzer(trace("states", "设备状态", device::states).emits::<device::DeviceState>())
        .analyzer(trace("playbacks", "媒体播放", device::playbacks).emits::<device::Playback>())
        .analyzer(
            trace("interactions", "联系人往来", people::interactions)
                .emits::<people::Interaction>(),
        )
        .analyzer(
            trace("notifications", "通知", people::notifications).emits::<people::Notification>(),
        )
        .analyzer(trace("kept", "系统留存内容", contents::kept).emits::<contents::Kept>())
        .analyzer(
            trace("activities", "应用内活动", contents::activities)
                .emits::<contents::Activity>(),
        )
        .analyzer(trace("intents", "应用意图", actions::intents).emits::<actions::Intent>())
        .analyzer(trace("actions", "操作记录", actions::actions).emits::<actions::Action>())
        .analyzer(trace("privacy", "隐私访问记录", actions::accesses).emits::<actions::Access>())
        .analyzer(
            trace("shortcuts", "快捷指令", habits::shortcuts)
                .emits::<habits::Shortcut>()
                .emits::<habits::ShortcutRun>(),
        )
        .analyzer(trace("alarms", "闹钟", habits::alarms).emits::<habits::Alarm>())
        .analyzer(trace("recents", "最近使用的地址", habits::recents).emits::<habits::Recent>())
        .analyzer(
            trace("replacements", "文本替换", habits::replacements).emits::<habits::Replacement>(),
        )
        .analyzer(trace("searches", "系统搜索", habits::searches).emits::<habits::Search>())
        .analyzer(trace("words", "键盘学习的词", habits::words).emits::<habits::Word>())
}

export_plugin!(plugin);

#[cfg(test)]
mod tests;
