//! Linux 基本信息：识别出的每个 Linux 系统上的 14 个分析器，各自运行、发布与重跑。
//!
//! 分析器与来源:
//!   system_info     etc/os-release → redhat-release → debian_version 三级回退;
//!                   叠加 hostname 与内核版本
//!   timezone        etc/timezone，或 etc/localtime 的链接目标
//!   users           etc/passwd + etc/shadow(口令策略)
//!   groups          etc/group
//!   history         各用户主目录的 .bash_history / .zsh_history
//!   logins          var/log/wtmp(utmp 384B 记录, ut_type==7)
//!   login_failures  var/log/btmp
//!   boot_times      var/log/wtmp(ut_type==2 boot / ==11 shutdown)
//!   network         NetworkManager system-connections / OpenWrt UCI / RedHat ifcfg-*、
//!                   syslog 里的 DHCP 与 Avahi 记录、etc/hosts
//!   usb             var/log 文本日志逐行匹配(usb-storage/udisks/Mounted...)
//!   services        usr/lib/systemd/system + etc/systemd/system + etc/init.d，
//!                   以及 *.wants 与 init.d Default-Start 的开机启动项
//!   software        var/lib/dpkg/status + var/lib/rpm/rpmdb.sqlite
//!   cron            etc/crontab + var/spool/cron/*(支持 @reboot)
//!   recent          各用户的 recently-used.xbel
//!
//! The host runs each analyzer on one detected Linux system, with the
//! system's volumes mounted in one view (a separate /home is found through
//! /etc/fstab). An analyzer that fails leaves the others' results alone.
//! The time zone, host name and user names are recorded as evidence
//! profile facts.

mod cron;
mod dhcp;
mod evidence;
mod history;
mod network;
mod recent;
mod records;
mod services;
mod software;
mod system;
mod text;
mod usb;
mod users;
mod utmp;

use lovelycarve_plugin::{export_plugin, Analyzer, Node, Plugin, Result, Run, View};

use records::{
    Autostart, Boot, Cron, Group, Host, Login, LoginFailure, Network, Recent, Service,
    ShellHistory, Shutdown, Software, SystemInfo, Timezone, Usb, User,
};

/// Largest binary log (wtmp, btmp) read into memory.
pub(crate) const BINARY_DB_CAP: u64 = 256 * 1024 * 1024;

/// Lists a directory that may be missing; cancellation still propagates.
pub(crate) fn list_or_empty(volume: &View, path: &str) -> Result<Vec<Node>> {
    volume.list_or_empty(path)
}

fn system_info(run: &Run) -> Result<()> {
    let view = run.require_view()?;
    let found = system::collect(view)?;
    records::emit(run, view, &found)?;
    if let Some(hostname) = system::hostname(&found).filter(|name| !name.is_empty()) {
        run.provide("hostname", hostname)?;
    }
    done(run)
}

fn timezone(run: &Run) -> Result<()> {
    let view = run.require_view()?;
    let found = system::timezone(view)?;
    records::emit(run, view, &found)?;
    if let Some(zone) = found.first() {
        run.provide("timezone", zone.record.timezone.as_str())?;
    }
    done(run)
}

fn users(run: &Run) -> Result<()> {
    let view = run.require_view()?;
    let found = users::collect(view)?;
    records::emit(run, view, &found)?;
    if let Some(names) = users::names_by_uid(&found) {
        run.provide("users", names)?;
    }
    done(run)
}

fn groups(run: &Run) -> Result<()> {
    let view = run.require_view()?;
    records::emit(run, view, &users::groups(view)?)?;
    done(run)
}

fn history(run: &Run) -> Result<()> {
    let view = run.require_view()?;
    records::emit(run, view, &history::collect(view)?)?;
    done(run)
}

fn logins(run: &Run) -> Result<()> {
    let view = run.require_view()?;
    records::emit(run, view, &utmp::logins(&utmp::read(view, utmp::WTMP)?))?;
    done(run)
}

fn login_failures(run: &Run) -> Result<()> {
    let view = run.require_view()?;
    let failures = utmp::login_failures(&utmp::read(view, utmp::BTMP)?);
    records::emit(run, view, &failures)?;
    done(run)
}

fn boot_times(run: &Run) -> Result<()> {
    let view = run.require_view()?;
    let (boots, shutdowns) = utmp::boots(&utmp::read(view, utmp::WTMP)?);
    records::emit(run, view, &boots)?;
    records::emit(run, view, &shutdowns)?;
    done(run)
}

fn network(run: &Run) -> Result<()> {
    let view = run.require_view()?;
    records::emit(run, view, &network::collect(view)?)?;
    records::emit(run, view, &dhcp::collect(view)?)?;
    records::emit(run, view, &network::hosts(view)?)?;
    done(run)
}

fn usb(run: &Run) -> Result<()> {
    let view = run.require_view()?;
    records::emit(run, view, &usb::collect(view)?)?;
    done(run)
}

fn services(run: &Run) -> Result<()> {
    let view = run.require_view()?;
    let collected = services::collect(view)?;
    records::emit(run, view, &collected.services)?;
    records::emit(run, view, &collected.autostart)?;
    done(run)
}

fn software(run: &Run) -> Result<()> {
    let view = run.require_view()?;
    records::emit(run, view, &software::collect(view)?)?;
    done(run)
}

fn cron(run: &Run) -> Result<()> {
    let view = run.require_view()?;
    records::emit(run, view, &cron::collect(view)?)?;
    done(run)
}

fn recent(run: &Run) -> Result<()> {
    let view = run.require_view()?;
    records::emit(run, view, &recent::collect(view)?)?;
    done(run)
}

fn done(run: &Run) -> Result<()> {
    run.progress(1, Some(1), None)
}

/// An analyzer of a detected Linux system.
fn linux(id: &str, label: &str, code: fn(&Run) -> Result<()>) -> Analyzer {
    Analyzer::new(id, code)
        .label(label)
        .target("os.linux")
        .category("baseinfo")
}

fn plugin() -> Plugin {
    Plugin::new("org.lovelycarve.linuxinfo")
        .name("Linux信息")
        .description("识别出的 Linux 系统的基本信息：系统、用户、登录、网络、服务、软件与用户痕迹")
        .publisher("LovelyTeams")
        .memory("1GiB")
        .uses("sqlite@1")
        .icon(include_str!("../icons/plugin.svg"))
        .analyzer(
            linux("system_info", "系统信息", system_info)
                .emits::<SystemInfo>()
                .provides(["hostname"]),
        )
        .analyzer(
            linux("timezone", "时区信息", timezone)
                .emits::<Timezone>()
                .provides(["timezone"]),
        )
        .analyzer(
            linux("users", "用户列表", users)
                .emits::<User>()
                .provides(["users"]),
        )
        .analyzer(linux("groups", "用户组", groups).emits::<Group>())
        .analyzer(linux("history", "历史命令", history).emits::<ShellHistory>())
        .analyzer(linux("logins", "登录信息", logins).emits::<Login>())
        .analyzer(linux("login_failures", "登录失败", login_failures).emits::<LoginFailure>())
        .analyzer(
            linux("boot_times", "开关机时间", boot_times)
                .emits::<Boot>()
                .emits::<Shutdown>(),
        )
        .analyzer(
            linux("network", "网络信息", network)
                .emits::<Network>()
                .emits::<Host>(),
        )
        .analyzer(linux("usb", "USB使用记录", usb).emits::<Usb>())
        .analyzer(
            linux("services", "服务与开机启动项", services)
                .emits::<Service>()
                .emits::<Autostart>(),
        )
        .analyzer(linux("software", "软件信息", software).emits::<Software>())
        .analyzer(linux("cron", "定时任务", cron).emits::<Cron>())
        .analyzer(linux("recent", "用户痕迹", recent).emits::<Recent>())
}

export_plugin!(plugin);

#[cfg(test)]
mod tests;
