//! The typed records of every Linux result type, and the evidence each was
//! read from. Collectors build these structs directly; [`emit`] sends them
//! with their sources.

use lovelycarve_plugin::{Record, Result, Run, SourceRef, Timestamp, View};

/// Where a record was read: a view path, optionally narrowed to a byte
/// range or to the lines that hold the record.
#[derive(Clone, Debug, PartialEq)]
pub struct Origin {
    pub path: String,
    pub range: Option<(u64, u64)>,
    /// First and last line (1-based).
    pub lines: Option<(u64, u64)>,
}

impl Origin {
    pub fn file(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            range: None,
            lines: None,
        }
    }

    pub fn line(path: impl Into<String>, line: u64) -> Self {
        Self::lines(path, line, line)
    }

    pub fn lines(path: impl Into<String>, first: u64, last: u64) -> Self {
        Self {
            lines: Some((first, last.max(first))),
            ..Self::file(path)
        }
    }

    pub fn range(path: impl Into<String>, offset: u64, length: u64) -> Self {
        Self {
            range: Some((offset, length)),
            ..Self::file(path)
        }
    }

    fn source(&self, view: &View) -> SourceRef {
        let mut source = view.source(&self.path);
        if let Some((offset, length)) = self.range {
            source = source.at(offset, length);
        }
        match self.lines {
            Some((first, last)) if last > first => source.note(format!("第 {first}–{last} 行")),
            Some((first, _)) => source.note(format!("第 {first} 行")),
            None => source,
        }
    }
}

/// A record and the evidence it was read from.
#[derive(Clone, Debug, PartialEq)]
pub struct Found<R> {
    pub record: R,
    pub origins: Vec<Origin>,
}

impl<R> Found<R> {
    pub fn new(record: R, origins: Vec<Origin>) -> Self {
        Self { record, origins }
    }
}

/// Emits every record with its sources.
pub fn emit<R: Record>(run: &Run, view: &View, found: &[Found<R>]) -> Result<()> {
    for item in found {
        item.origins
            .iter()
            .fold(run.record(&item.record), |emit, origin| {
                emit.source(origin.source(view))
            })
            .emit()?;
    }
    Ok(())
}

/// `Some` for text with content (blank text is no value), kept as read.
pub fn present(text: impl Into<String>) -> Option<String> {
    let text = text.into();
    (!text.trim().is_empty()).then_some(text)
}

/// [`present`] of an optional text.
pub fn present_optional(text: Option<impl Into<String>>) -> Option<String> {
    text.and_then(present)
}

/// An integer read as text (`"1000"`); `None` when it is not one.
pub fn integer(text: &str) -> Option<i64> {
    let text = text.trim();
    text.parse::<i64>().ok()
}

/// A timestamp read as RFC 3339 or local `YYYY-MM-DDTHH:MM:SS` text.
pub fn timestamp(text: Option<&str>) -> Option<Timestamp> {
    text.and_then(Timestamp::parse)
}

#[derive(Clone, Debug, PartialEq, Record)]
#[record(
    id = "linux.systeminfo",
    label = "系统信息",
    title = "{name}",
    icon = "icons/systeminfo.svg",
    properties(value = "value", label = "name", secondary = "key")
)]
pub struct SystemInfo {
    #[field(label = "名称", key)]
    pub name: String,
    #[field(label = "英文名称")]
    pub key: String,
    #[field(label = "值")]
    pub value: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Record)]
#[record(
    id = "linux.timezone",
    label = "时区信息",
    title = "{timezone}",
    icon = "icons/timezone.svg",
    properties(value = "timezone")
)]
pub struct Timezone {
    #[field(label = "时区", key)]
    pub timezone: String,
}

#[derive(Clone, Debug, PartialEq, Record)]
#[record(
    id = "linux.host",
    label = "Hosts",
    title = "{hostname}",
    icon = "icons/host.svg"
)]
pub struct Host {
    #[field(label = "主机名", key)]
    pub hostname: String,
    #[field(label = "IP", kind = "ip")]
    pub address: String,
    #[field(label = "别名")]
    pub aliases: Option<String>,
    #[field(label = "行号")]
    pub line: u64,
}

#[derive(Clone, Debug, PartialEq, Record)]
#[record(
    id = "linux.user",
    label = "用户列表",
    title = "{username}",
    icon = "icons/user.svg",
    group = "user_class"
)]
pub struct User {
    #[field(label = "用户名", key)]
    pub username: Option<String>,
    #[field(label = "UID")]
    pub uid: Option<i64>,
    #[field(label = "用户类型")]
    pub user_class: String,
    #[field(label = "GID")]
    pub gid: Option<i64>,
    #[field(label = "描述")]
    pub gecos: Option<String>,
    #[field(label = "主目录", kind = "path")]
    pub home: Option<String>,
    #[field(label = "Shell", kind = "path")]
    pub shell: Option<String>,
    #[field(label = "口令状态")]
    pub password_status: Option<String>,
    #[field(label = "口令算法")]
    pub password_algo: Option<String>,
    #[field(label = "口令最后修改", timeline = "password_changed")]
    pub password_last_change: Option<Timestamp>,
    #[field(label = "最短使用天数")]
    pub password_min_days: Option<i64>,
    #[field(label = "最长使用天数")]
    pub password_max_days: Option<i64>,
    #[field(label = "到期提醒天数")]
    pub password_warn_days: Option<i64>,
    #[field(label = "口令哈希", kind = "hash", hidden)]
    pub password_hash: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Record)]
#[record(
    id = "linux.group",
    label = "用户组",
    title = "{group}",
    icon = "icons/group.svg"
)]
pub struct Group {
    #[field(label = "组名", key)]
    pub group: Option<String>,
    #[field(label = "GID")]
    pub gid: Option<i64>,
    #[field(label = "成员")]
    pub members: String,
}

#[derive(Clone, Debug, PartialEq, Record)]
#[record(
    id = "linux.login",
    label = "登录信息",
    title = "{user} @ {terminal}",
    icon = "icons/login.svg",
    group = "user"
)]
pub struct Login {
    #[field(label = "用户", key)]
    pub user: String,
    #[field(label = "终端")]
    pub terminal: Option<String>,
    #[field(label = "来源主机")]
    pub remote_host: Option<String>,
    #[field(label = "登录时间", timeline = "login")]
    pub time: Option<Timestamp>,
    #[field(label = "登出时间", timeline = "logout")]
    pub logout_time: Option<Timestamp>,
    #[field(label = "在线时长", kind = "duration")]
    pub duration: Option<f64>,
    #[field(label = "记录序号", hidden)]
    pub record: u64,
}

#[derive(Clone, Debug, PartialEq, Record)]
#[record(
    id = "linux.loginfail",
    label = "登录失败",
    title = "{user} @ {terminal}",
    icon = "icons/loginfail.svg",
    group = "user"
)]
pub struct LoginFailure {
    #[field(label = "用户", key)]
    pub user: String,
    #[field(label = "终端")]
    pub terminal: Option<String>,
    #[field(label = "来源主机")]
    pub remote_host: Option<String>,
    #[field(label = "尝试时间", timeline = "login_failed")]
    pub time: Option<Timestamp>,
    #[field(label = "记录序号", hidden)]
    pub record: u64,
}

#[derive(Clone, Debug, PartialEq, Record)]
#[record(
    id = "linux.boot",
    label = "开机时间",
    title = "{event}",
    icon = "icons/boot.svg"
)]
pub struct Boot {
    #[field(label = "事件", key)]
    pub event: String,
    #[field(label = "时间", timeline = "boot")]
    pub time: Option<Timestamp>,
    #[field(label = "记录序号", hidden)]
    pub record: u64,
}

#[derive(Clone, Debug, PartialEq, Record)]
#[record(
    id = "linux.shutdown",
    label = "关机时间",
    title = "{event}",
    icon = "icons/shutdown.svg"
)]
pub struct Shutdown {
    #[field(label = "事件", key)]
    pub event: String,
    #[field(label = "时间", timeline = "shutdown")]
    pub time: Option<Timestamp>,
    #[field(label = "记录序号", hidden)]
    pub record: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Record)]
#[record(
    id = "linux.network",
    label = "网络信息",
    title = "{iface}",
    icon = "icons/network.svg",
    group = "origin"
)]
pub struct Network {
    #[field(label = "接口", key)]
    pub iface: Option<String>,
    #[field(label = "来源")]
    pub origin: Option<String>,
    #[field(label = "连接")]
    pub connection: Option<String>,
    #[field(label = "类型", rename = "type")]
    pub kind: Option<String>,
    #[field(label = "MAC")]
    pub mac: Option<String>,
    #[field(label = "IPv4 方式")]
    pub method: Option<String>,
    #[field(label = "协议")]
    pub proto: Option<String>,
    #[field(label = "启动协议")]
    pub bootproto: Option<String>,
    #[field(label = "自动连接")]
    pub autoconnect: Option<String>,
    #[field(label = "开机启用")]
    pub onboot: Option<String>,
    #[field(label = "IPv4", kind = "ip")]
    pub ipv4: Option<String>,
    #[field(label = "掩码")]
    pub mask: Option<String>,
    #[field(label = "网关", kind = "ip")]
    pub gateway: Option<String>,
    #[field(label = "DNS")]
    pub dns: Option<String>,
    #[field(label = "IPv6", kind = "ip")]
    pub ipv6: Option<String>,
    #[field(label = "域名")]
    pub domain: Option<String>,
    #[field(label = "DHCP 服务器", kind = "ip")]
    pub dhcp_server: Option<String>,
    #[field(label = "租约观测时间", timeline = "lease_observed")]
    pub lease_observed: Option<Timestamp>,
    #[field(label = "租约过期时间")]
    pub lease_expiry: Option<Timestamp>,
    #[field(label = "租期", kind = "duration")]
    pub lease_seconds: Option<f64>,
    #[field(label = "日志本地时间")]
    pub local_time_raw: Option<String>,
    #[field(label = "租约过期（原值）", hidden)]
    pub lease_expiry_raw: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Record)]
#[record(
    id = "linux.usb",
    label = "USB使用记录",
    title = "{detail}",
    icon = "icons/usb.svg"
)]
pub struct Usb {
    #[field(label = "日志文件", key)]
    pub log: String,
    #[field(label = "详情")]
    pub detail: String,
    #[field(label = "时间")]
    pub time: Option<Timestamp>,
    #[field(label = "本地时间")]
    pub local_time: Option<Timestamp>,
    #[field(label = "时间依据")]
    pub time_basis: Option<String>,
    #[field(label = "时间线时间", hidden, timeline = "usb")]
    pub event_time: Option<Timestamp>,
}

#[derive(Clone, Debug, Default, PartialEq, Record)]
#[record(
    id = "linux.service",
    label = "服务列表",
    title = "{name}",
    icon = "icons/service.svg"
)]
pub struct Service {
    #[field(label = "服务名", key)]
    pub name: String,
    #[field(label = "单元文件", kind = "path")]
    pub unit: String,
    #[field(label = "描述")]
    pub description: Option<String>,
    #[field(label = "服务类型")]
    pub service_type: Option<String>,
    #[field(label = "启动命令")]
    pub exec_start: Option<String>,
    #[field(label = "重启策略")]
    pub restart: Option<String>,
    #[field(label = "已启用")]
    pub enabled: String,
    #[field(label = "运行用户")]
    pub user: Option<String>,
    #[field(label = "所属目标")]
    pub wanted_by: Option<String>,
    #[field(label = "文档", hidden)]
    pub documentation: Option<String>,
    #[field(label = "启动顺序（After）", hidden)]
    pub after: Option<String>,
    #[field(label = "强依赖（Requires）", hidden)]
    pub requires: Option<String>,
    #[field(label = "弱依赖（Wants）", hidden)]
    pub wants: Option<String>,
    #[field(label = "环境文件", hidden)]
    pub environment_file: Option<String>,
    #[field(label = "停止命令", hidden)]
    pub exec_stop: Option<String>,
    #[field(label = "别名", hidden)]
    pub alias: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Record)]
#[record(
    id = "linux.autostart",
    label = "开机启动项",
    title = "{name}",
    icon = "icons/autostart.svg"
)]
pub struct Autostart {
    #[field(label = "名称", key)]
    pub name: String,
    #[field(label = "来源")]
    pub origin: String,
    #[field(label = "运行级别")]
    pub runlevels: Option<String>,
    #[field(label = "启动目标")]
    pub target: Option<String>,
    #[field(label = "描述")]
    pub description: Option<String>,
    #[field(label = "启动命令")]
    pub exec_start: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Record)]
#[record(
    id = "linux.software",
    label = "软件信息",
    title = "{name}",
    icon = "icons/software.svg",
    group = "manager"
)]
pub struct Software {
    #[field(label = "包名", key)]
    pub name: Option<String>,
    #[field(label = "版本")]
    pub version: Option<String>,
    #[field(label = "发行号")]
    pub release: Option<String>,
    #[field(label = "架构")]
    pub arch: Option<String>,
    #[field(label = "厂商")]
    pub vendor: Option<String>,
    #[field(label = "摘要")]
    pub summary: Option<String>,
    #[field(label = "大小", kind = "size")]
    pub size: Option<u64>,
    #[field(label = "安装时间", timeline = "installed")]
    pub install_time: Option<Timestamp>,
    #[field(label = "状态")]
    pub status: Option<String>,
    #[field(label = "包管理器")]
    pub manager: String,
}

#[derive(Clone, Debug, PartialEq, Record)]
#[record(
    id = "linux.cron",
    label = "定时任务",
    title = "{command}",
    icon = "icons/cron.svg",
    group = "user"
)]
pub struct Cron {
    #[field(label = "用户")]
    pub user: Option<String>,
    #[field(label = "调度")]
    pub schedule: String,
    #[field(label = "命令", key)]
    pub command: String,
}

#[derive(Clone, Debug, PartialEq, Record)]
#[record(
    id = "linux.shellhistory",
    label = "命令历史",
    title = "{command}",
    icon = "icons/shellhistory.svg",
    group = "user"
)]
pub struct ShellHistory {
    #[field(label = "用户")]
    pub user: Option<String>,
    #[field(label = "Shell")]
    pub shell: String,
    #[field(label = "命令", key)]
    pub command: Option<String>,
    #[field(label = "时间", timeline = "command")]
    pub time: Option<Timestamp>,
    #[field(label = "行号")]
    pub line: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Record)]
#[record(
    id = "linux.recent",
    label = "应用程序最近访问",
    title = "{application}",
    icon = "icons/recent.svg",
    group = "user"
)]
pub struct Recent {
    #[field(label = "用户")]
    pub user: Option<String>,
    #[field(label = "应用", key)]
    pub application: Option<String>,
    #[field(label = "文件 URI")]
    pub href: Option<String>,
    #[field(label = "文件类型")]
    pub mime: Option<String>,
    #[field(label = "文件记录修改时间")]
    pub modified: Option<Timestamp>,
    #[field(label = "应用访问时间", timeline = "recent_access")]
    pub application_modified: Option<Timestamp>,
    #[field(label = "访问次数")]
    pub application_count: Option<i64>,
    #[field(label = "应用命令")]
    pub application_exec: Option<String>,
    #[field(label = "加入时间")]
    pub added: Option<Timestamp>,
    #[field(label = "访问时间（原值）")]
    pub visited: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_record_type_has_a_valid_schema_and_its_own_icon() {
        let schemas = [
            SystemInfo::schema(),
            Timezone::schema(),
            Host::schema(),
            User::schema(),
            Group::schema(),
            Login::schema(),
            LoginFailure::schema(),
            Boot::schema(),
            Shutdown::schema(),
            Network::schema(),
            Usb::schema(),
            Service::schema(),
            Autostart::schema(),
            Software::schema(),
            Cron::schema(),
            ShellHistory::schema(),
            Recent::schema(),
        ];
        let mut icons = std::collections::HashSet::new();
        for schema in &schemas {
            schema
                .validate()
                .unwrap_or_else(|error| panic!("{}: {error}", schema.record_type));
            assert!(
                icons.insert(schema.icon.clone()),
                "{} shares its icon with another record type",
                schema.record_type
            );
        }
        let properties: Vec<_> = schemas
            .iter()
            .filter(|schema| schema.properties.is_some())
            .map(|schema| schema.record_type.as_str())
            .collect();
        assert_eq!(properties, ["linux.systeminfo", "linux.timezone"]);
    }

    #[test]
    fn origins_note_lines_and_ranges() {
        assert_eq!(Origin::line("a", 3).lines, Some((3, 3)));
        assert_eq!(Origin::lines("a", 5, 2).lines, Some((5, 5)));
        assert_eq!(Origin::range("a", 384, 384).range, Some((384, 384)));
        assert_eq!(present("  "), None);
        assert_eq!(present(" x ").as_deref(), Some(" x "));
        assert_eq!(integer(" 1000 "), Some(1000));
        assert_eq!(integer("x1"), None);
    }
}
