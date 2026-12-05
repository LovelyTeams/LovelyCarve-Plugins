//! What state the device was in, and what it played.

use lovelycarve_ios::{
    activity::{events, knowledge, log, Logged},
    joined, present,
};
use lovelycarve_plugin::{Record, Result, Run, SourceRef, TimeConversion, Timestamp};

#[derive(Default, Record)]
#[record(
    id = "ios.device_state",
    label = "设备状态",
    title = "{kind} {value}",
    icon = "icons/device_state.svg",
    group = "kind"
)]
pub struct DeviceState {
    #[field(label = "时间", timeline = "state", key)]
    time: Option<Timestamp>,
    #[field(label = "结束时间")]
    end: Option<Timestamp>,
    #[field(
        label = "状态",
        key,
        kind = "enum",
        choices = "locked=锁屏,keybag=密钥包锁定,lit=屏幕亮起,charging=接通电源,battery=电池电量,low_power=低电量模式,airplane=飞行模式,cellular=蜂窝数据,wifi=Wi-Fi,bluetooth=蓝牙,carplay=CarPlay,audio=音频线路,silent=静音模式,focus=专注模式,sleep=睡眠模式,driving=驾驶勿扰,siri=Siri 界面,boot=开机,time_zone=时区,stationary=静止,walking=步行,running=跑步,cycling=骑行,automotive=乘车"
    )]
    kind: &'static str,
    #[field(label = "开启")]
    on: Option<bool>,
    #[field(label = "详情")]
    value: Option<String>,
}

/// Streams of knowledgeC whose events are a state that lasts.
const LASTING: [(&str, &str); 11] = [
    ("locked", "/device/isLocked"),
    ("keybag", "/keybag/isLocked"),
    ("airplane", "/system/airplaneMode"),
    ("siri", "/siri/ui"),
    ("lit", "/display/isBacklit"),
    ("charging", "/device/isPluggedIn"),
    ("low_power", "/device/lowPowerMode"),
    ("focus", "/settings/doNotDisturb"),
    ("carplay", "/carplay/isConnected"),
    ("wifi", "/wifi/connection"),
    ("bluetooth", "/bluetooth/isConnected"),
];

/// Biome logs that note each change of a state in their first field.
const CHANGES: [(&str, &str); 11] = [
    ("locked", "Device.ScreenLocked"),
    ("keybag", "Device.KeybagLocked"),
    ("charging", "Device.Power.PluggedIn"),
    ("low_power", "Device.Power.LowPowerMode"),
    ("airplane", "Device.Wireless.AirplaneMode"),
    ("cellular", "Device.Wireless.CellularDataEnabled"),
    ("silent", "Device.SilentMode"),
    ("carplay", "CarPlay.Connected"),
    ("carplay", "CarPlay"),
    ("driving", "UserFocus.DoNotDisturbWhileDriving"),
    ("driving", "DoNotDisturbWhileDriving"),
];

pub fn states(run: &Run) -> Result<()> {
    let emit = |state: DeviceState, source: SourceRef| run.record(&state).source(source).emit();
    for (kind, stream) in LASTING {
        events(run, stream, |event| {
            // A device keeps the states of the others for suggestions only.
            if event.remote {
                return Ok(());
            }
            let state = DeviceState {
                time: event.start,
                end: event.end,
                kind,
                on: event.number.map(|number| number != 0),
                value: present(event.text),
            };
            emit(state, event.source)
        })?;
    }
    events(run, "/device/batteryPercentage", |event| {
        if event.remote {
            return Ok(());
        }
        let state = DeviceState {
            time: event.start,
            end: event.end,
            kind: "battery",
            value: event.number.map(|percent| format!("{percent}%")),
            ..DeviceState::default()
        };
        emit(state, event.source)
    })?;
    let changes = |name: &str, read: &dyn Fn(&Logged<'_>) -> DeviceState| {
        log(run, name, |entry| {
            let mut state = read(&entry);
            if entry.remote || state.kind.is_empty() {
                return Ok(());
            }
            state.time = state.time.or_else(|| entry.written.clone());
            emit(state, entry.source)
        })
    };
    let flag = |entry: &Logged<'_>, field| entry.message.int(field).map(|value| value != 0);
    for (kind, name) in CHANGES {
        changes(name, &|entry| DeviceState {
            kind,
            on: flag(entry, 1),
            ..DeviceState::default()
        })?;
    }
    for name in ["Device.Display.Backlight", "Backlight"] {
        changes(name, &|entry| DeviceState {
            time: entry.time(1),
            kind: "lit",
            on: flag(entry, 2),
            ..DeviceState::default()
        })?;
    }
    changes("Device.Power.BatteryLevel", &|entry| DeviceState {
        kind: "battery",
        value: entry.message.float(1).map(|level| format!("{level:.0}%")),
        ..DeviceState::default()
    })?;
    changes("Device.Wireless.WiFi", &|entry| DeviceState {
        kind: "wifi",
        on: flag(entry, 2),
        value: entry.message.text(1),
        ..DeviceState::default()
    })?;
    changes("Device.Wireless.Bluetooth", &|entry| DeviceState {
        kind: "bluetooth",
        on: flag(entry, 4),
        value: joined([entry.message.text(2), entry.message.text(1)], " "),
        ..DeviceState::default()
    })?;
    changes("Device.BootSession", &|entry| DeviceState {
        kind: "boot",
        on: flag(entry, 2),
        ..DeviceState::default()
    })?;
    changes("Device.TimeZone", &|entry| DeviceState {
        kind: "time_zone",
        value: entry.message.text(2),
        ..DeviceState::default()
    })?;
    changes("Audio.Route", &|entry| DeviceState {
        kind: "audio",
        value: joined([entry.message.text(4), entry.message.text(3)], " "),
        ..DeviceState::default()
    })?;
    for name in ["Siri.UI", "SiriUI"] {
        changes(name, &|entry| DeviceState {
            time: entry.time(6),
            kind: "siri",
            on: flag(entry, 5),
            ..DeviceState::default()
        })?;
    }
    for name in ["UserFocus.InferredMode", "InferredMode"] {
        changes(name, &|entry| DeviceState {
            time: entry.time(1),
            kind: "focus",
            on: flag(entry, 6),
            value: present(entry.message.text(14)).or_else(|| entry.message.text(2)),
            ..DeviceState::default()
        })?;
    }
    for name in ["UserFocus.SleepMode", "SleepMode"] {
        changes(name, &|entry| DeviceState {
            kind: "sleep",
            // Off comes first; later versions put an unknown state before it.
            on: entry
                .message
                .int(1)
                .map(|state| state > i64::from(entry.version >= 3)),
            ..DeviceState::default()
        })?;
    }
    changes("Motion.Activity", &|entry| {
        // A flag for each.
        let kinds = ["stationary", "walking", "running", "automotive", "cycling"];
        let kind = (1..)
            .zip(kinds)
            .find(|(field, _)| flag(entry, *field) == Some(true));
        DeviceState {
            time: entry
                .message
                .float(7)
                .and_then(|start| TimeConversion::Unix.read(start)),
            kind: kind.map(|(_, kind)| kind).unwrap_or_default(),
            ..DeviceState::default()
        }
    })
}
#[derive(Record)]
#[record(
    id = "ios.playback",
    label = "媒体播放",
    title = "{title} {artist}",
    icon = "icons/media.svg",
    group = "app"
)]
pub struct Playback {
    #[field(label = "播放时间", timeline = "played", key)]
    start: Option<Timestamp>,
    #[field(label = "结束时间")]
    end: Option<Timestamp>,
    #[field(label = "标题", key)]
    title: Option<String>,
    #[field(label = "作者")]
    artist: Option<String>,
    #[field(label = "专辑")]
    album: Option<String>,
    #[field(label = "全长", kind = "duration")]
    length: Option<f64>,
    #[field(label = "应用")]
    app: Option<String>,
}

pub fn playbacks(run: &Run) -> Result<()> {
    if let Some(database) = knowledge(run)? {
        let sql = "SELECT o.Z_PK AS id, o.ZSTARTDATE, o.ZENDDATE, o.ZVALUESTRING,
                          m.Z_DKNOWPLAYINGMETADATAKEY__TITLE AS title,
                          m.Z_DKNOWPLAYINGMETADATAKEY__ARTIST AS artist,
                          m.Z_DKNOWPLAYINGMETADATAKEY__ALBUM AS album,
                          m.Z_DKNOWPLAYINGMETADATAKEY__DURATION AS length
                   FROM ZOBJECT o
                   LEFT JOIN ZSTRUCTUREDMETADATA m ON m.Z_PK = o.ZSTRUCTUREDMETADATA
                   WHERE o.ZSTREAMNAME = '/media/nowPlaying' ORDER BY o.Z_PK";
        database.rows(run, sql, |row| {
            run.record(&Playback {
                start: row.time("ZSTARTDATE", TimeConversion::MacAbsolute),
                end: row.time("ZENDDATE", TimeConversion::MacAbsolute),
                title: present(row.read("title")),
                artist: present(row.read("artist")),
                album: present(row.read("album")),
                length: row.read("length"),
                app: row.read("ZVALUESTRING"),
            })
            .source(database.row("ZOBJECT", row.read("id")))
            .emit()
        })?;
    }
    for name in ["Media.NowPlaying", "NowPlaying"] {
        log(run, name, |entry| {
            let message = entry.message;
            // Every change is logged; playing is what counts.
            if message.int(3) != Some(1) {
                return Ok(());
            }
            run.record(&Playback {
                start: entry.time(2).or_else(|| entry.written.clone()),
                end: None,
                title: present(message.text(8)),
                artist: present(message.text(5)),
                album: present(message.text(4)),
                length: message
                    .int(6)
                    .filter(|seconds| *seconds > 0)
                    .map(|seconds| seconds as f64),
                app: message.text(15),
            })
            .source(entry.source)
            .emit()
        })?;
    }
    Ok(())
}
