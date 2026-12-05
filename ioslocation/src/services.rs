//! Location services: the networks they locate the device by, and the apps that
//! use them.

use lovelycarve_ios::{position, present, property_list, Database, Dictionary};
use lovelycarve_plugin::{Geo, Record, Result, Run, TimeConversion, Timestamp};

/// What location services keep.
const SERVICES: &str = "private/var/root/Library/Caches/locationd";

#[derive(Record)]
#[record(
    id = "ios.cell",
    label = "附近基站",
    title = "{network} {area}-{cell}",
    icon = "icons/cell.svg",
    group = "radio",
    location(position = "position", time = "time")
)]
pub struct Cell {
    #[field(label = "时间", timeline = "located")]
    time: Option<Timestamp>,
    #[field(label = "制式", key)]
    radio: &'static str,
    #[field(label = "运营商", key)]
    network: Option<String>,
    #[field(label = "位置区", key)]
    area: Option<i64>,
    #[field(label = "小区", key)]
    cell: Option<i64>,
    #[field(label = "基站位置")]
    position: Option<Geo>,
}

#[derive(Record)]
#[record(
    id = "ios.nearby_access_point",
    label = "附近 Wi-Fi",
    title = "{bssid}",
    icon = "icons/access_point.svg",
    location(position = "position", time = "time")
)]
pub struct AccessPoint {
    #[field(label = "时间", timeline = "located")]
    time: Option<Timestamp>,
    #[field(label = "BSSID", key, kind = "hash")]
    bssid: Option<String>,
    #[field(label = "位置")]
    position: Option<Geo>,
    #[field(label = "信道")]
    channel: Option<i64>,
    #[field(label = "信号强度")]
    signal: Option<i64>,
}

/// Tables of cells with their radio, and their columns for area and cell.
const CELLS: [(&str, &str, &str, &str); 8] = [
    ("CellLocation", "GSM / UMTS", "LAC", "CI"),
    ("CellLocationLocal", "GSM / UMTS", "LAC", "CI"),
    ("ScdmaCellLocation", "TD-SCDMA", "LAC", "CI"),
    ("LteCellLocation", "LTE", "TAC", "CI"),
    ("LteCellLocationLocal", "LTE", "TAC", "CI"),
    ("NrCellLocation", "5G", "TAC", "CI"),
    ("CdmaCellLocation", "CDMA", "NID", "BSID"),
    ("CdmaCellLocationLocal", "CDMA", "NID", "BSID"),
];

pub fn networks(run: &Run) -> Result<()> {
    let Some(database) = Database::open(run, &format!("{SERVICES}/cache_encryptedB.db"))? else {
        return Ok(());
    };
    for (table, radio, area, cell) in CELLS {
        if !database.has_table(table)? {
            continue;
        }
        // CDMA numbers systems instead of networks.
        let sql = format!(
            "SELECT rowid AS id, Timestamp, MCC, coalesce(MNC, SID) AS network, {area} AS area,
                    {cell} AS cell, Latitude, Longitude, HorizontalAccuracy
             FROM {table} ORDER BY Timestamp, rowid"
        );
        database.rows(run, &sql, |row| {
            let country: Option<i64> = row.read("MCC");
            run.record(&Cell {
                time: row.time("Timestamp", TimeConversion::MacAbsolute),
                radio,
                network: country
                    .zip(row.read::<i64>("network"))
                    .map(|(country, network)| format!("{country}-{network:02}")),
                area: row.read("area"),
                cell: row.read("cell"),
                position: position(
                    row.read("Latitude"),
                    row.read("Longitude"),
                    row.read("HorizontalAccuracy"),
                ),
            })
            .source(database.row(table, row.read("id")))
            .emit()
        })?;
    }
    for table in ["WifiLocation", "WifiAssociatedApHarvestTable"] {
        if !database.has_table(table)? {
            continue;
        }
        let sql = format!(
            "SELECT rowid AS id, Timestamp, MAC, Channel, Rssi, Latitude, Longitude,
                    HorizontalAccuracy
             FROM {table} ORDER BY Timestamp, rowid"
        );
        database.rows(run, &sql, |row| {
            run.record(&AccessPoint {
                time: row.time("Timestamp", TimeConversion::MacAbsolute),
                bssid: row.read::<i64>("MAC").map(hardware_address),
                position: position(
                    row.read("Latitude"),
                    row.read("Longitude"),
                    row.read("HorizontalAccuracy"),
                ),
                channel: row.read("Channel"),
                signal: row.read("Rssi"),
            })
            .source(database.row(table, row.read("id")))
            .emit()
        })?;
    }
    Ok(())
}

/// A hardware address kept as a number.
fn hardware_address(number: i64) -> String {
    number.to_be_bytes()[2..]
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .join(":")
}

#[derive(Record)]
#[record(
    id = "ios.location_client",
    label = "使用定位的应用",
    title = "{app}",
    icon = "icons/client.svg"
)]
pub struct Client {
    #[field(label = "应用", key)]
    app: String,
    #[field(label = "最后使用定位", timeline = "located")]
    used: Option<Timestamp>,
    #[field(label = "开始使用定位", hidden)]
    started: Option<Timestamp>,
    #[field(label = "授权代码", hidden)]
    authorization: Option<i64>,
}

pub fn clients(run: &Run) -> Result<()> {
    for directory in [SERVICES, "private/var/mobile/Library/Caches/locationd"] {
        let Some(plist) = property_list(run, &format!("{directory}/clients.plist"))? else {
            continue;
        };
        let Some(root) = Dictionary::of(plist.value()) else {
            continue;
        };
        for (key, client) in root.entries() {
            let Some(client) = Dictionary::of(client) else {
                continue;
            };
            // Seconds since 2001, where other lists have dates.
            let time = |key| TimeConversion::MacAbsolute.read(client.float(key)?);
            run.record(&Client {
                app: client.text("BundleId").unwrap_or_else(|| key.to_owned()),
                used: time("LocationTimeStopped")
                    .or_else(|| time("ReceivingLocationInformationTimeStopped")),
                started: time("LocationTimeStarted").or_else(|| time("FenceTimeStarted")),
                authorization: client.int("Authorization"),
            })
            .source(plist.source().clone())
            .emit()?;
        }
    }
    Ok(())
}

#[derive(Record)]
#[record(
    id = "ios.wifi_place",
    label = "Wi-Fi 连接位置",
    title = "{network}",
    icon = "icons/wifi_place.svg",
    group = "network",
    location(position = "position", time = "time")
)]
pub struct WifiPlace {
    #[field(label = "时间", timeline = "location", key)]
    time: Option<Timestamp>,
    #[field(label = "网络", key)]
    network: Option<String>,
    #[field(label = "位置")]
    position: Option<Geo>,
    #[field(label = "BSSID")]
    bssid: Option<String>,
}

/// Where the device was when it used a network.
pub fn wifi_places(run: &Run) -> Result<()> {
    let name = "WiFiNetworkStoreModel.sqlite";
    let patterns = [
        format!("private/var/*/Library/Application Support/{name}"),
        format!("private/var/*/Library/Application Support/com.apple.wifianalyticsd/{name}"),
    ];
    for database in Database::open_all(run, &patterns)? {
        let sql = "SELECT g.Z_PK AS pk, g.ZDATE, g.ZLATITUDE, g.ZLONGITUDE, g.ZBSSID,
                          coalesce(h.ZSSID, l.ZSSID) AS network
                   FROM ZGEOTAG g
                   LEFT JOIN ZNETWORK h ON h.Z_PK = g.ZHIGHERBANDNETWORK
                   LEFT JOIN ZNETWORK l ON l.Z_PK = g.ZLOWERBANDNETWORK
                   ORDER BY g.ZDATE, g.Z_PK";
        database.records(run, "ZGEOTAG", sql, |row| {
            Ok(Some(WifiPlace {
                time: row.time("ZDATE", TimeConversion::MacAbsolute),
                network: present(row.read("network")),
                position: position(row.read("ZLATITUDE"), row.read("ZLONGITUDE"), None),
                bssid: present(row.read("ZBSSID")),
            }))
        })?;
    }
    Ok(())
}
