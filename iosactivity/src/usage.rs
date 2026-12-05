//! Apps in use, installations and Screen Time.

use std::collections::{BTreeMap, HashMap, HashSet};

use lovelycarve_ios::{
    activity::{events, log},
    decoded, joined, present, unix_time, Database, Dictionary, HOME,
};
use lovelycarve_plugin::{Record, Result, Run, SourceRef, TimeConversion, Timestamp};

#[derive(Record)]
#[record(
    id = "ios.app_use",
    label = "应用使用",
    title = "{app}",
    icon = "icons/app_use.svg",
    group = "app"
)]
pub struct AppUse {
    #[field(label = "开始时间", timeline = "opened", key)]
    start: Option<Timestamp>,
    #[field(label = "结束时间")]
    end: Option<Timestamp>,
    #[field(label = "应用", key)]
    app: String,
    #[field(label = "启动方式")]
    reason: Option<String>,
    #[field(label = "来自其他设备")]
    remote: bool,
}

/// The apps in the foreground.
pub fn apps(run: &Run) -> Result<()> {
    // Versions that keep both the database and the logs note a use twice.
    let mut seen = HashSet::new();
    let mut emit = |app_use: AppUse, source: SourceRef| {
        let start = app_use.start.as_ref().map(second);
        if seen.insert((app_use.app.clone(), start)) {
            run.record(&app_use).source(source).emit()?;
        }
        Ok(())
    };
    for stream in ["/app/inFocus", "/app/usage"] {
        events(run, stream, |event| {
            let Some(app) = present(event.text) else {
                return Ok(());
            };
            let app_use = AppUse {
                start: event.start,
                end: event.end,
                app,
                reason: None,
                remote: event.remote,
            };
            emit(app_use, event.source)
        })?;
    }
    for stream in ["App.InFocus", "AppLaunch"] {
        // One entry tells that an app came to the front, another that it left.
        let mut open: HashMap<(String, bool), (AppUse, SourceRef)> = HashMap::new();
        log(run, stream, |entry| {
            let Some(app) = entry.message.text(6) else {
                return Ok(());
            };
            let time = entry.time(4);
            let key = (app.clone(), entry.remote);
            let left = open.remove(&key);
            if entry.message.int(3) == Some(1) {
                let app_use = AppUse {
                    start: time,
                    end: None,
                    app,
                    reason: present(entry.message.text(1)),
                    remote: entry.remote,
                };
                open.insert(key, (app_use, entry.source));
                return match left {
                    Some((app_use, source)) => emit(app_use, source),
                    None => Ok(()),
                };
            }
            match left {
                Some((app_use, source)) => emit(
                    AppUse {
                        end: time,
                        ..app_use
                    },
                    source,
                ),
                None => Ok(()),
            }
        })?;
        let mut open: Vec<_> = open.into_values().collect();
        open.sort_by(|(left, _), (right, _)| left.app.cmp(&right.app));
        for (app_use, source) in open {
            emit(app_use, source)?;
        }
    }
    Ok(())
}

/// A time without its fraction, which the sources round differently.
fn second(time: &Timestamp) -> String {
    time.as_str().chars().take(19).collect()
}

#[derive(Default, Record)]
#[record(
    id = "ios.install",
    label = "应用安装记录",
    title = "{app}",
    icon = "icons/install.svg"
)]
pub struct Install {
    #[field(label = "时间", timeline = "installed", key)]
    time: Option<Timestamp>,
    #[field(
        label = "事件",
        key,
        kind = "enum",
        choices = "installed=安装或更新,removed=卸载"
    )]
    event: &'static str,
    #[field(label = "应用", key)]
    app: String,
    #[field(label = "名称")]
    name: Option<String>,
    #[field(label = "版本")]
    version: Option<String>,
    #[field(label = "开发者")]
    developer: Option<String>,
    #[field(label = "Apple 账号")]
    account: Option<String>,
    #[field(label = "购买时间")]
    purchased: Option<Timestamp>,
}

pub fn installs(run: &Run) -> Result<()> {
    let store = "private/var/containers/Data/System/*/Documents/Persistence/storeSystem.db";
    for database in Database::open_all(run, &[store])? {
        let sql =
            "SELECT rowid AS id, timestamp, install_finished_timestamp, bundle_id, bundle_name,
                          bundle_version, vendor_name, store_metadata
                   FROM app_install ORDER BY timestamp, rowid";
        database.rows(run, sql, |row| {
            let Some(app) = present(row.read("bundle_id")) else {
                return Ok(());
            };
            let metadata = row
                .read::<Vec<u8>>("store_metadata")
                .and_then(|metadata| decoded(&metadata));
            let metadata = metadata.as_ref().and_then(Dictionary::of);
            let text = |key| metadata.and_then(|metadata| metadata.text(key));
            let time = |column| row.time(column, TimeConversion::MacAbsolute);
            run.record(&Install {
                time: time("install_finished_timestamp").or_else(|| time("timestamp")),
                event: "installed",
                app,
                name: text("itemName").or_else(|| row.read("bundle_name")),
                version: text("bundleShortVersionString").or_else(|| row.read("bundle_version")),
                developer: text("artistName").or_else(|| row.read("vendor_name")),
                account: text("appleID"),
                purchased: metadata.and_then(|metadata| metadata.time("purchaseDate")),
            })
            .source(database.row("app_install", row.read("id")))
            .emit()
        })?;
    }
    events(run, "/app/install", |event| match present(event.text) {
        Some(app) => run
            .record(&Install {
                time: event.start,
                event: "installed",
                app,
                ..Install::default()
            })
            .source(event.source)
            .emit(),
        None => Ok(()),
    })?;
    log(run, "App.Install", |entry| {
        let event = match entry.message.int(5) {
            Some(0) => "removed",
            Some(_) => "installed",
            None => return Ok(()),
        };
        let install = Install {
            time: entry.written,
            event,
            app: entry.message.text(1).unwrap_or_default(),
            ..Install::default()
        };
        run.record(&install).source(entry.source).emit()
    })?;
    store_events(run)
}

/// What the App Store noted of its apps: they were installed or removed.
fn store_events(run: &Run) -> Result<()> {
    let pattern = format!("{HOME}/Containers/Data/PluginKitPlugin/*/Documents/AMDSQLite.db.0");
    let databases = Database::open_all(run, &[pattern])?;
    if databases.is_empty() {
        return Ok(());
    }
    // Their identifiers and names by the numbers the store gives them.
    let mut apps: HashMap<i64, (String, Option<String>)> = HashMap::new();
    let store = format!("{HOME}/Library/Caches/com.apple.appstored/storeUser.db");
    if let Some(store) = Database::open(run, &store)? {
        let sql = "SELECT store_item_id AS id, bundle_id, title FROM purchase_history_apps";
        for sql in [
            sql,
            "SELECT item_id AS id, bundle_id, item_name AS title FROM current_apps",
        ] {
            store.rows(run, sql, |row| {
                if let (Some(id), Some(app)) = (row.read("id"), present(row.read("bundle_id"))) {
                    apps.insert(id, (app, present(row.read("title"))));
                }
                Ok(())
            })?;
        }
    }
    for database in databases {
        let sql = "SELECT rowid AS pk, time, type, adamId, appVersion FROM AMDAppStoreUsageEvents
                   WHERE type IN (0, 1) ORDER BY rowid";
        database.records(run, "AMDAppStoreUsageEvents", sql, |row| {
            let id: i64 = row.read("adamId").unwrap_or_default();
            let (app, name) = apps
                .get(&id)
                .cloned()
                .unwrap_or_else(|| (id.to_string(), None));
            Ok(Some(Install {
                time: unix_time(row, "time"),
                event: if row.read("type") == Some(1_i64) {
                    "removed"
                } else {
                    "installed"
                },
                app,
                name,
                version: present(row.read("appVersion")),
                ..Install::default()
            }))
        })?;
    }
    Ok(())
}

#[derive(Record)]
#[record(
    id = "ios.screen_time",
    label = "屏幕使用时间",
    title = "{app}{site}",
    icon = "icons/screen_time.svg",
    group = "device"
)]
pub struct ScreenTime {
    #[field(label = "统计时段", timeline = "used", key)]
    start: Option<Timestamp>,
    #[field(label = "应用", key)]
    app: Option<String>,
    #[field(label = "网站", key)]
    site: Option<String>,
    #[field(label = "使用时长", kind = "duration")]
    duration: Option<f64>,
    #[field(label = "拿起次数")]
    pickups: Option<i64>,
    #[field(label = "通知数")]
    notifications: Option<i64>,
    #[field(label = "类别")]
    category: Option<String>,
    #[field(label = "设备")]
    device: Option<String>,
    #[field(label = "用户")]
    user: Option<String>,
}

pub fn screen_time(run: &Run) -> Result<()> {
    let directory = "Library/Application Support/com.apple.remotemanagementd";
    let places = [
        format!("{HOME}/{directory}/RMAdminStore-Local.sqlite"),
        format!("{HOME}/{directory}/RMAdminStore-Cloud.sqlite"),
    ];
    let usage = "b.Z_PK AS block, b.ZSTARTDATE, d.ZNAME AS device, p.ZGIVENNAME, p.ZFAMILYNAME,
                 p.ZAPPLEID";
    let owner = "LEFT JOIN ZUSAGE u ON u.Z_PK = b.ZUSAGE
                 LEFT JOIN ZCOREDEVICE d ON d.Z_PK = u.ZDEVICE
                 LEFT JOIN ZCOREUSER p ON p.Z_PK = u.ZUSER";
    let timed = format!(
        "SELECT t.Z_PK AS id, t.ZBUNDLEIDENTIFIER, t.ZDOMAIN, t.ZTOTALTIMEINSECONDS,
                c.ZIDENTIFIER AS category, {usage}
         FROM ZUSAGETIMEDITEM t
         JOIN ZUSAGECATEGORY c ON c.Z_PK = t.ZCATEGORY
         JOIN ZUSAGEBLOCK b ON b.Z_PK = c.ZBLOCK {owner} ORDER BY t.Z_PK"
    );
    let counted = format!(
        "SELECT t.Z_PK AS id, t.ZBUNDLEIDENTIFIER, t.ZNUMBEROFPICKUPS, t.ZNUMBEROFNOTIFICATIONS,
                {usage}
         FROM ZUSAGECOUNTEDITEM t JOIN ZUSAGEBLOCK b ON b.Z_PK = t.ZBLOCK {owner} ORDER BY t.Z_PK"
    );
    for database in Database::open_all(run, &places.each_ref().map(String::as_str))? {
        if !database.has_table("ZUSAGEBLOCK")? {
            continue;
        }
        // The time and the pickups of an app are in tables of their own.
        let mut counts: BTreeMap<(Option<i64>, Option<String>), (ScreenTime, SourceRef)> =
            BTreeMap::new();
        for (table, sql) in [("ZUSAGECOUNTEDITEM", &counted), ("ZUSAGETIMEDITEM", &timed)] {
            database.rows(run, sql, |row| {
                let app: Option<String> = row.read("ZBUNDLEIDENTIFIER");
                let name = joined([row.read("ZGIVENNAME"), row.read("ZFAMILYNAME")], " ");
                let used = ScreenTime {
                    start: row.time("ZSTARTDATE", TimeConversion::MacAbsolute),
                    app: app.clone(),
                    site: present(row.read("ZDOMAIN")),
                    duration: row.read("ZTOTALTIMEINSECONDS"),
                    pickups: row.read("ZNUMBEROFPICKUPS"),
                    notifications: row.read("ZNUMBEROFNOTIFICATIONS"),
                    category: row.read("category"),
                    device: row.read("device"),
                    user: name.or_else(|| present(row.read("ZAPPLEID"))),
                };
                let source = database.row(table, row.read("id"));
                let key = (row.read("block"), app);
                if table == "ZUSAGECOUNTEDITEM" {
                    counts.insert(key, (used, source));
                    return Ok(());
                }
                let Some((count, counted)) = counts.remove(&key) else {
                    return run.record(&used).source(source).emit();
                };
                let used = ScreenTime {
                    pickups: count.pickups,
                    notifications: count.notifications,
                    ..used
                };
                run.record(&used).source(source).source(counted).emit()
            })?;
        }
        for (count, source) in counts.into_values() {
            run.record(&count).source(source).emit()?;
        }
    }
    Ok(())
}
