//! Where the device was: what iOS learns about the user's routine, and workouts.

use lovelycarve_ios::{activity::log, joined, position, present, Database, HOME};
use lovelycarve_plugin::{Geo, Record, Result, Run, TimeConversion, Timestamp};

/// The databases of the routine daemon.
const ROUTINE: &str = "private/var/mobile/Library/Caches/com.apple.routined";

#[derive(Default, Record)]
#[record(
    id = "ios.visit",
    label = "到访地点",
    title = "{place} {address}",
    icon = "icons/visit.svg",
    location(position = "position", time = "arrived")
)]
pub struct Visit {
    #[field(label = "到达时间", timeline = "visited", key)]
    arrived: Option<Timestamp>,
    #[field(label = "离开时间")]
    left: Option<Timestamp>,
    #[field(label = "位置", key)]
    position: Option<Geo>,
    #[field(label = "地点")]
    place: Option<String>,
    #[field(label = "地址")]
    address: Option<String>,
    #[field(label = "所在设备")]
    device: Option<String>,
}

pub fn visits(run: &Run) -> Result<()> {
    if let Some(database) = Database::open(run, &format!("{ROUTINE}/Cache.sqlite"))? {
        let sql = "SELECT Z_PK AS id, ZENTRYDATE, ZEXITDATE, ZLOCATIONLATITUDE, ZLOCATIONLONGITUDE,
                          ZLOCATIONUNCERTAINTY
                   FROM ZRTVISITMO ORDER BY ZENTRYDATE, Z_PK";
        visits_of(run, &database, "ZRTVISITMO", sql)?;
    }
    if let Some(database) = Database::open(run, &format!("{ROUTINE}/Cloud-V2.sqlite"))? {
        let sql = "SELECT v.Z_PK AS id, v.ZENTRYDATE, v.ZEXITDATE, v.ZLOCATIONLATITUDE,
                          v.ZLOCATIONLONGITUDE, v.ZLOCATIONUNCERTAINTY, m.ZNAME, p.ZCUSTOMLABEL,
                          a.ZSUBTHOROUGHFARE, a.ZTHOROUGHFARE, a.ZLOCALITY, a.ZADMINISTRATIVEAREA,
                          a.ZCOUNTRY, d.ZDEVICENAME
                   FROM ZRTLEARNEDVISITMO v
                   LEFT JOIN ZRTLEARNEDPLACEMO p ON p.Z_PK = v.ZPLACE
                   LEFT JOIN ZRTMAPITEMMO m ON m.Z_PK = p.ZMAPITEM
                   LEFT JOIN ZRTADDRESSMO a ON a.ZMAPITEM = m.Z_PK
                   LEFT JOIN ZRTDEVICEMO d ON d.Z_PK = v.ZDEVICE
                   ORDER BY v.ZENTRYDATE, v.Z_PK";
        visits_of(run, &database, "ZRTLEARNEDVISITMO", sql)?;
    }
    if let Some(database) = Database::open(run, &format!("{ROUTINE}/Local.sqlite"))? {
        // iOS 11 and 12.
        let table = "ZRTLEARNEDLOCATIONOFINTERESTVISITMO";
        if database.has_table(table)? {
            let sql = format!(
                "SELECT v.Z_PK AS id, v.ZENTRYDATE, v.ZEXITDATE, l.ZLOCATIONLATITUDE,
                        l.ZLOCATIONLONGITUDE, l.ZLOCATIONUNCERTAINTY
                 FROM {table} v
                 LEFT JOIN ZRTLEARNEDLOCATIONOFINTERESTMO l ON l.Z_PK = v.ZLOCATIONOFINTEREST
                 ORDER BY v.ZENTRYDATE, v.Z_PK"
            );
            visits_of(run, &database, table, &sql)?;
        }
    }
    log(run, "Location.Visit", |entry| {
        let time = |field| TimeConversion::Unix.read(entry.message.float(field)?);
        let spot = entry.message.message(3);
        let spot = spot.map(|spot| [1, 2, 3].map(|field| spot.float(field)));
        let place = entry.message.message(8).and_then(|place| place.message(5));
        let text = |field| place.and_then(|place| present(place.text(field)));
        let visit = Visit {
            arrived: time(4),
            left: time(5),
            position: spot.and_then(|[latitude, longitude, accuracy]| {
                position(latitude, longitude, accuracy)
            }),
            place: text(2),
            address: text(3),
            device: None,
        };
        run.record(&visit).source(entry.source).emit()
    })
}

fn visits_of(run: &Run, database: &Database, table: &str, sql: &str) -> Result<()> {
    database.rows(run, sql, |row| {
        let place = [row.read("ZNAME"), row.read("ZCUSTOMLABEL")];
        let address = [
            "ZSUBTHOROUGHFARE",
            "ZTHOROUGHFARE",
            "ZLOCALITY",
            "ZADMINISTRATIVEAREA",
            "ZCOUNTRY",
        ];
        run.record(&Visit {
            arrived: row.time("ZENTRYDATE", TimeConversion::MacAbsolute),
            left: row.time("ZEXITDATE", TimeConversion::MacAbsolute),
            position: position(
                row.read("ZLOCATIONLATITUDE"),
                row.read("ZLOCATIONLONGITUDE"),
                row.read("ZLOCATIONUNCERTAINTY"),
            ),
            place: joined(place, " "),
            address: joined(address.map(|column| row.read(column)), " "),
            device: present(row.read("ZDEVICENAME")),
        })
        .source(database.row(table, row.read("id")))
        .emit()
    })
}

#[derive(Record)]
#[record(
    id = "ios.parked_car",
    label = "停车位置",
    title = "{vehicle}",
    icon = "icons/parked_car.svg",
    location(position = "position", time = "time")
)]
pub struct ParkedCar {
    #[field(label = "停车时间", timeline = "parked", key)]
    time: Option<Timestamp>,
    #[field(label = "位置", key)]
    position: Option<Geo>,
    #[field(label = "车辆")]
    vehicle: Option<String>,
    #[field(label = "备注")]
    note: Option<String>,
}

pub fn parked_cars(run: &Run) -> Result<()> {
    let Some(database) = Database::open(run, &format!("{ROUTINE}/Local.sqlite"))? else {
        return Ok(());
    };
    for table in ["ZRTVEHICLEEVENTMO", "ZRTVEHICLEEVENTHISTORYMO"] {
        if !database.has_table(table)? {
            continue;
        }
        let sql = format!(
            "SELECT e.Z_PK AS id, e.ZDATE, e.ZLOCLATITUDE, e.ZLOCLONGITUDE, e.ZLOCUNCERTAINTY,
                    e.ZNOTES, v.ZVEHICLENAME, v.ZVEHICLEMODELNAME
             FROM {table} e LEFT JOIN ZRTVEHICLEMO v ON v.ZIDENTIFIER = e.ZVEHICLEIDENTIFIER
             ORDER BY e.ZDATE, e.Z_PK"
        );
        database.rows(run, &sql, |row| {
            run.record(&ParkedCar {
                time: row.time("ZDATE", TimeConversion::MacAbsolute),
                position: position(
                    row.read("ZLOCLATITUDE"),
                    row.read("ZLOCLONGITUDE"),
                    row.read("ZLOCUNCERTAINTY"),
                ),
                vehicle: joined(
                    [row.read("ZVEHICLENAME"), row.read("ZVEHICLEMODELNAME")],
                    " ",
                ),
                note: present(row.read("ZNOTES")),
            })
            .source(database.row(table, row.read("id")))
            .emit()
        })?;
    }
    Ok(())
}

#[derive(Record)]
#[record(
    id = "ios.location",
    label = "位置轨迹",
    title = "{position}",
    icon = "icons/point.svg",
    group = "kind",
    location(position = "position", time = "time")
)]
pub struct Location {
    #[field(label = "时间", timeline = "located", key)]
    time: Option<Timestamp>,
    #[field(label = "位置", key)]
    position: Option<Geo>,
    #[field(label = "速度（米/秒）")]
    speed: Option<f64>,
    #[field(label = "海拔（米）", hidden)]
    altitude: Option<f64>,
    #[field(
        label = "来源",
        kind = "enum",
        choices = "system=系统定位,workout=运动轨迹"
    )]
    kind: &'static str,
}

/// The points iOS keeps for about a week, and the routes of workouts.
pub fn locations(run: &Run) -> Result<()> {
    let stores = [
        (
            format!("{ROUTINE}/Cache.sqlite"),
            "system",
            "ZRTCLLOCATIONMO",
            "SELECT Z_PK AS id, ZTIMESTAMP AS time, ZLATITUDE AS latitude, ZLONGITUDE AS longitude,
                    ZHORIZONTALACCURACY AS accuracy, ZSPEED AS speed, ZALTITUDE AS altitude
             FROM ZRTCLLOCATIONMO ORDER BY ZTIMESTAMP, Z_PK",
        ),
        (
            format!("{HOME}/Library/Health/healthdb_secure.sqlite"),
            "workout",
            "location_series_data",
            "SELECT rowid AS id, timestamp AS time, latitude, longitude,
                    horizontal_accuracy AS accuracy, speed, altitude
             FROM location_series_data ORDER BY timestamp, rowid",
        ),
    ];
    for (path, kind, table, sql) in stores {
        let Some(database) = Database::open(run, &path)? else {
            continue;
        };
        database.rows(run, sql, |row| {
            run.record(&Location {
                time: row.time("time", TimeConversion::MacAbsolute),
                position: position(
                    row.read("latitude"),
                    row.read("longitude"),
                    row.read("accuracy"),
                ),
                // -1 when it is not known.
                speed: row.read("speed").filter(|speed| *speed >= 0.0),
                altitude: row.read("altitude"),
                kind,
            })
            .source(database.row(table, row.read("id")))
            .emit()
        })?;
    }
    Ok(())
}
