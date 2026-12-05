//! The Health database: what watch and phone measured, sleep and workouts.

use lovelycarve_ios::{dictionary, property_list, Database, Dictionary, HOME};
use lovelycarve_plugin::{Record, Result, Run, TimeConversion, Timestamp, Value};

fn database(run: &Run) -> Result<Option<Database>> {
    Database::open(
        run,
        &format!("{HOME}/Library/Health/healthdb_secure.sqlite"),
    )
}

/// Every sample and the device it came from.
const SAMPLES: &str = "FROM samples s
    LEFT JOIN objects o ON o.data_id = s.data_id
    LEFT JOIN data_provenances p ON p.ROWID = o.provenance";

#[derive(Record)]
#[record(
    id = "ios.health_sample",
    label = "健康数据",
    title = "{kind} {value} {unit}",
    icon = "icons/sample.svg",
    group = "kind"
)]
pub struct Sample {
    #[field(label = "开始时间", key)]
    start: Option<Timestamp>,
    #[field(label = "结束时间")]
    end: Option<Timestamp>,
    #[field(
        label = "项目",
        key,
        kind = "enum",
        choices = "steps=步数,distance=步行与跑步距离,flights=已爬楼层,heart_rate=心率,resting_heart_rate=静息心率,height=身高,weight=体重,headphones=耳机音量,temperature=手腕温度"
    )]
    kind: &'static str,
    #[field(label = "数值")]
    value: Option<f64>,
    #[field(label = "单位")]
    unit: Option<&'static str>,
    #[field(label = "设备")]
    device: Option<String>,
}

pub fn samples(run: &Run) -> Result<()> {
    let Some(database) = database(run)? else {
        return Ok(());
    };
    let sql = format!(
        "SELECT s.data_id AS pk, s.data_type, s.start_date, s.end_date, q.quantity,
                p.origin_product_type AS device
         {SAMPLES} LEFT JOIN quantity_samples q ON q.data_id = s.data_id
         WHERE s.data_type IN (2, 3, 5, 7, 8, 12, 118, 173, 256) ORDER BY s.start_date, s.data_id"
    );
    database.records(run, "samples", &sql, |row| {
        // Frequencies are counts per second.
        let (kind, unit, factor) = match row.read::<i64>("data_type") {
            Some(2) => ("height", Some("m"), 1.0),
            Some(3) => ("weight", Some("kg"), 1.0),
            Some(5) => ("heart_rate", Some("bpm"), 60.0),
            Some(7) => ("steps", None, 1.0),
            Some(8) => ("distance", Some("m"), 1.0),
            Some(12) => ("flights", None, 1.0),
            Some(118) => ("resting_heart_rate", Some("bpm"), 60.0),
            Some(173) => ("headphones", Some("dB"), 1.0),
            Some(256) => ("temperature", Some("°C"), 1.0),
            _ => return Ok(None),
        };
        let value = row.read::<f64>("quantity");
        Ok(Some(Sample {
            start: row.time("start_date", TimeConversion::MacAbsolute),
            end: row.time("end_date", TimeConversion::MacAbsolute),
            kind,
            value: value.map(|value| (value * factor * 1000.0).round() / 1000.0),
            unit,
            device: row.read("device"),
        }))
    })
}

#[derive(Record)]
#[record(
    id = "ios.sleep",
    label = "睡眠",
    title = "{stage}",
    icon = "icons/sleep.svg"
)]
pub struct Sleep {
    #[field(label = "开始时间", timeline = "sleep", key)]
    start: Option<Timestamp>,
    #[field(label = "结束时间")]
    end: Option<Timestamp>,
    #[field(label = "时长", kind = "duration")]
    duration: Option<f64>,
    #[field(
        label = "阶段",
        kind = "enum",
        choices = "in_bed=卧床,asleep=睡眠,awake=清醒,core=核心睡眠,deep=深度睡眠,rem=快速眼动睡眠"
    )]
    stage: Option<&'static str>,
    #[field(label = "设备")]
    device: Option<String>,
}

pub fn sleep(run: &Run) -> Result<()> {
    let Some(database) = database(run)? else {
        return Ok(());
    };
    let sql = format!(
        "SELECT s.data_id AS pk, s.start_date, s.end_date, s.end_date - s.start_date AS duration, c.value,
                p.origin_product_type AS device
         {SAMPLES} LEFT JOIN category_samples c ON c.data_id = s.data_id
         WHERE s.data_type = 63 ORDER BY s.start_date, s.data_id"
    );
    database.records(run, "samples", &sql, |row| {
        let stages = ["in_bed", "asleep", "awake", "core", "deep", "rem"];
        let stage = row.read::<u64>("value").unwrap_or(u64::MAX);
        Ok(Some(Sleep {
            start: row.time("start_date", TimeConversion::MacAbsolute),
            end: row.time("end_date", TimeConversion::MacAbsolute),
            duration: row.read("duration"),
            stage: stages.get(stage as usize).copied(),
            device: row.read("device"),
        }))
    })
}

#[derive(Record)]
#[record(
    id = "ios.medical",
    label = "医疗急救卡",
    title = "{name}",
    icon = "icons/medical.svg",
    properties(value = "value", label = "name")
)]
pub struct Medical {
    #[field(label = "项目", key)]
    name: String,
    #[field(label = "内容")]
    value: String,
}

pub fn medical(run: &Run) -> Result<()> {
    let path = format!("{HOME}/Library/MedicalID/MedicalIDData.archive");
    let Some(archive) = property_list(run, &path)? else {
        return Ok(());
    };
    let card = archive.unarchive();
    let Some(card) = card.as_ref().and_then(Dictionary::of) else {
        return Ok(());
    };
    for (key, value) in card.entries() {
        let name = key.trim_start_matches("HKMedicalIDData");
        let name = name.trim_end_matches("Key").to_owned();
        if let Some(value) = shown(value) {
            run.record(&Medical { name, value })
                .source(archive.source().clone())
                .emit()?;
        }
    }
    Ok(())
}
/// A value of the card as text: quantities with their unit, lists in lines.
fn shown(value: &Value) -> Option<String> {
    if let Some(items) = value.as_array() {
        let items: Vec<String> = items.iter().filter_map(shown).collect();
        return (!items.is_empty()).then(|| items.join("\n"));
    }
    let Some(entries) = Dictionary::of(value) else {
        return dictionary::text(value).filter(|text| !text.trim().is_empty());
    };
    if let Some(quantity) = entries.text("ValueKey") {
        let unit = entries.dictionary("UnitKey");
        let unit = unit.and_then(|unit| unit.text("HKUnitStringKey"));
        return Some(match unit {
            Some(unit) => format!("{quantity} {unit}"),
            None => quantity,
        });
    }
    let parts: Vec<String> = entries
        .entries()
        .filter_map(|(_, value)| shown(value))
        .collect();
    (!parts.is_empty()).then(|| parts.join(" "))
}

#[derive(Record)]
#[record(
    id = "ios.workout",
    label = "运动记录",
    title = "{kind}",
    icon = "icons/workout.svg",
    group = "kind"
)]
pub struct Workout {
    #[field(label = "开始时间", timeline = "workout", key)]
    start: Option<Timestamp>,
    #[field(label = "结束时间")]
    end: Option<Timestamp>,
    #[field(label = "时长", kind = "duration")]
    duration: Option<f64>,
    #[field(
        label = "运动",
        kind = "enum",
        choices = "badminton=羽毛球,basketball=篮球,climbing=攀岩,cycling=骑行,dance=舞蹈,elliptical=椭圆机,golf=高尔夫,hiking=徒步,rowing=划船,running=跑步,soccer=足球,stairs=爬楼,strength=力量训练,swimming=游泳,table_tennis=乒乓球,tennis=网球,walking=步行,yoga=瑜伽,intervals=高强度间歇训练,other=其他"
    )]
    kind: &'static str,
}

pub fn workouts(run: &Run) -> Result<()> {
    let Some(database) = database(run)? else {
        return Ok(());
    };
    // Earlier versions keep the activity with the workout itself.
    let (table, sql) = if database.has_table("workout_activities")? {
        (
            "workout_activities",
            "SELECT ROWID AS id, activity_type, start_date, end_date, duration
             FROM workout_activities ORDER BY start_date, ROWID",
        )
    } else {
        (
            "workouts",
            "SELECT w.data_id AS id, w.activity_type, w.duration, s.start_date, s.end_date
             FROM workouts w LEFT JOIN samples s ON s.data_id = w.data_id
             ORDER BY s.start_date, w.data_id",
        )
    };
    database.rows(run, sql, |row| {
        run.record(&Workout {
            start: row.time("start_date", TimeConversion::MacAbsolute),
            end: row.time("end_date", TimeConversion::MacAbsolute),
            duration: row.read("duration"),
            kind: match row.read::<i64>("activity_type") {
                Some(4) => "badminton",
                Some(6) => "basketball",
                Some(9) => "climbing",
                Some(13) => "cycling",
                Some(14) => "dance",
                Some(16) => "elliptical",
                Some(20 | 50) => "strength",
                Some(21) => "golf",
                Some(24) => "hiking",
                Some(35) => "rowing",
                Some(37) => "running",
                Some(41) => "soccer",
                Some(44) => "stairs",
                Some(46) => "swimming",
                Some(47) => "table_tennis",
                Some(48) => "tennis",
                Some(52) => "walking",
                Some(57) => "yoga",
                Some(63) => "intervals",
                _ => "other",
            },
        })
        .source(database.row(table, row.read("id")))
        .emit()
    })
}
