//! The power log: what used the battery, and so what the device was doing.

use lovelycarve_ios::{present, Database, HOME};
use lovelycarve_plugin::{Record, Result, Run, TimeConversion, Timestamp};

#[derive(Record)]
#[record(
    id = "ios.power_event",
    label = "电量日志",
    title = "{kind} {app} {detail}",
    icon = "icons/power_event.svg",
    group = "kind"
)]
pub struct Event {
    #[field(label = "时间", timeline = "state", key)]
    time: Option<Timestamp>,
    #[field(
        label = "事件",
        key,
        kind = "enum",
        choices = "app=应用状态,lock=锁屏,torch=手电筒,camera=相机,audio=音频输出,call=通话,timezone=时区"
    )]
    kind: &'static str,
    #[field(label = "应用", key)]
    app: Option<String>,
    #[field(label = "状态")]
    detail: Option<String>,
}

#[derive(Record)]
#[record(
    id = "ios.power_use",
    label = "应用耗电时间",
    title = "{app}",
    icon = "icons/power_use.svg",
    group = "app"
)]
pub struct Use {
    #[field(label = "时段", timeline = "app", key)]
    start: Option<Timestamp>,
    #[field(label = "应用", key)]
    app: Option<String>,
    #[field(label = "前台时间", kind = "duration")]
    screen: Option<f64>,
    #[field(label = "后台时间", kind = "duration")]
    background: Option<f64>,
}

/// Tables of events: what happened, the app and what is worth telling of it.
const EVENTS: [(&str, &str, &str, &str); 7] = [
    (
        "app",
        "PLApplicationAgent_EventForward_Application",
        "Identifier",
        "State",
    ),
    (
        "lock",
        "PLSpringBoardAgent_EventForward_SBLock",
        "NULL",
        "CASE Locked WHEN 0 THEN 'unlocked' ELSE 'locked' END",
    ),
    (
        "torch",
        "PLCameraAgent_EventForward_Torch",
        "BundleId",
        "Level",
    ),
    (
        "camera",
        "PLCameraAgent_EventForward_Camera",
        "BundleId",
        "CameraType || ' / ' || State",
    ),
    (
        "audio",
        "PLAudioAgent_EventForward_Routing",
        "NULL",
        "coalesce(ActiveRoute, OutputCategory)",
    ),
    (
        "call",
        "PLXPCAgent_EventForward_InCallService",
        "bundleID",
        "status",
    ),
    (
        "timezone",
        "PLLocaleAgent_EventForward_TimeZone",
        "NULL",
        "TimeZoneName",
    ),
];

pub fn events(run: &Run) -> Result<()> {
    let patterns = [
        "private/var/containers/Shared/SystemGroup/*/Library/BatteryLife/CurrentPowerlog.PLSQL"
            .to_owned(),
        format!("{HOME}/Library/BatteryLife/CurrentPowerlog.PLSQL"),
    ];
    for database in Database::open_all(run, &patterns)? {
        // The log counts by a clock of its own; its distance to the system's
        // changes when the latter is set.
        let mut offsets: Vec<(f64, f64)> = Vec::new();
        let sql = "SELECT timestamp, system FROM PLStorageOperator_EventForward_TimeOffset
                   WHERE timestamp IS NOT NULL AND system IS NOT NULL ORDER BY timestamp";
        database.rows(run, sql, |row| {
            offsets.extend(row.read("timestamp").zip(row.read("system")));
            Ok(())
        })?;
        let time = |stored: Option<f64>| {
            let stored = stored?;
            let later = offsets.partition_point(|(since, _)| *since <= stored);
            let offset = offsets.get(later.saturating_sub(1));
            TimeConversion::Unix.read(stored + offset.map_or(0.0, |(_, offset)| *offset))
        };
        for (kind, table, app, detail) in EVENTS {
            if !database.has_table(table)? {
                continue;
            }
            let sql = format!(
                "SELECT rowid AS pk, timestamp, {app} AS app, {detail} AS detail FROM {table} ORDER BY rowid"
            );
            database.records(run, table, &sql, |row| {
                Ok(Some(Event {
                    time: time(row.read("timestamp")),
                    kind,
                    app: present(row.read("app")),
                    detail: present(row.read("detail")),
                }))
            })?;
        }
        let table = "PLAppTimeService_Aggregate_AppRunTime";
        if database.has_table(table)? {
            let sql = format!(
                "SELECT rowid AS pk, timestamp, BundleID AS app, ScreenOnTime, BackgroundTime
                 FROM {table} ORDER BY rowid"
            );
            database.records(run, table, &sql, |row| {
                Ok(Some(Use {
                    start: time(row.read("timestamp")),
                    app: present(row.read("app")),
                    screen: row.read("ScreenOnTime"),
                    background: row.read("BackgroundTime"),
                }))
            })?;
        }
    }
    Ok(())
}
