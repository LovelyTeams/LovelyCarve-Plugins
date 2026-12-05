//! What the system of an iOS device logs.
//!
//! Analyzers and their sources (below `private/var`):
//!   power      CurrentPowerlog.PLSQL
//!   installs   installd mobile_installation.log, UninstalledApplications.plist
//!   crashes    mobile/Library/Logs/CrashReporter
//!   shutdowns  db/diagnostics/shutdown.log
//!   changes    .fseventsd

mod changes;
mod logs;
mod power;

use lovelycarve_ios::analyzer;
use lovelycarve_plugin::{export_plugin, Analyzer, Plugin, Result, Run};

fn log(id: &str, label: &str, code: fn(&Run) -> Result<()>) -> Analyzer {
    analyzer(id, label, code).category("ioslogs")
}

fn plugin() -> Plugin {
    Plugin::new("org.lovelycarve.ioslogs")
        .name("iOS系统日志")
        .description("iPhone 与 iPad 的电量日志、安装与卸载日志、诊断报告、关机记录和文件变动")
        .publisher("LovelyTeams")
        .memory("1GiB")
        .uses("plist@1")
        .uses("sqlite@1")
        .icon(include_str!("../icons/plugin.svg"))
        .analyzer(
            log("power", "电量日志", power::events)
                .emits::<power::Event>()
                .emits::<power::Use>(),
        )
        .analyzer(log("installs", "安装日志", logs::installs).emits::<logs::InstallEvent>())
        .analyzer(log("crashes", "诊断报告", logs::crashes).emits::<logs::Crash>())
        .analyzer(log("shutdowns", "关机记录", logs::shutdowns).emits::<logs::Shutdown>())
        .analyzer(log("changes", "文件变动", changes::events).emits::<changes::FileEvent>())
}

export_plugin!(plugin);

#[cfg(test)]
mod tests;
