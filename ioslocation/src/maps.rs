//! Searches, places and routes of Apple Maps.

use std::collections::HashMap;

use lovelycarve_ios::{
    joined, position, present, property_list,
    protobuf::{Field, Message},
    Database, Dictionary, GROUPS,
};
use lovelycarve_plugin::{Geo, Record, Result, Run, TimeConversion, Timestamp};

#[derive(Default, Record)]
#[record(
    id = "ios.map_place",
    label = "地图记录",
    title = "{name} {address}",
    icon = "icons/map_place.svg",
    group = "kind",
    location(position = "position", time = "time")
)]
pub struct MapPlace {
    #[field(label = "时间", timeline = "searched", key)]
    time: Option<Timestamp>,
    #[field(
        label = "类型",
        key,
        kind = "enum",
        choices = "search=搜索,place=查看地点,route=路线,favorite=收藏,guide=指南地点,weather=天气,other=其他"
    )]
    kind: &'static str,
    #[field(label = "名称", key)]
    name: Option<String>,
    #[field(label = "地址")]
    address: Option<String>,
    #[field(label = "位置")]
    position: Option<Geo>,
    #[field(label = "备注")]
    note: Option<String>,
    #[field(label = "修改时间", hidden)]
    modified: Option<Timestamp>,
}

/// Cities of the weather app, with the one the device was in last.
fn weather(run: &Run) -> Result<()> {
    let pattern = format!("{GROUPS}/*/Library/Preferences/group.com.apple.weather.plist");
    for path in run.require_view()?.find(&[&pattern])? {
        let Some(list) = property_list(run, &path)? else {
            continue;
        };
        let Some(weather) = Dictionary::of(list.value()) else {
            continue;
        };
        let last = weather
            .float("LastLocationUpdateTime")
            .and_then(|time| TimeConversion::Unix.read(time));
        let here = weather.dictionary("LocalWeather").map(|city| (city, last));
        let cities = weather.dictionaries("Cities").map(|city| (city, None));
        for (city, time) in here.into_iter().chain(cities) {
            let place = MapPlace {
                time,
                kind: "weather",
                name: present(city.text("Name")),
                address: present(city.text("Country")),
                position: position(city.float("Lat"), city.float("Lon"), None),
                note: None,
                modified: None,
            };
            run.record(&place).source(list.source().clone()).emit()?;
        }
    }
    Ok(())
}

pub fn places(run: &Run) -> Result<()> {
    weather(run)?;
    let place = format!("{GROUPS}/*/Maps/MapsSync_0.0.1");
    for database in Database::open_all(run, &[&place])? {
        history(run, &database)?;
        for (table, kind, columns) in [
            (
                "ZFAVORITEITEM",
                "favorite",
                "coalesce(nullif(i.ZCUSTOMNAME, ''), i.ZMAPITEMNAME) AS name,
                 coalesce(i.ZMAPITEMADDRESS, i.ZORIGINATINGADDRESSSTRING) AS address, NULL AS note",
            ),
            (
                "ZCOLLECTIONITEM",
                "guide",
                "coalesce(nullif(i.ZCUSTOMNAME, ''), i.ZMAPITEMNAME) AS name,
                 i.ZMAPITEMADDRESS AS address, i.ZPLACEITEMNOTE AS note",
            ),
        ] {
            if !database.has_table(table)? {
                continue;
            }
            let sql = format!(
                "SELECT i.Z_PK AS id, i.ZCREATETIME, i.ZMODIFICATIONTIME, {columns},
                        coalesce(i.ZLATITUDE, m.ZLATITUDE) AS latitude,
                        coalesce(i.ZLONGITUDE, m.ZLONGITUDE) AS longitude, m.ZMAPITEMSTORAGE AS item
                 FROM {table} i LEFT JOIN ZMIXINMAPITEM m ON m.Z_PK = i.ZMAPITEM ORDER BY i.Z_PK"
            );
            database.rows(run, &sql, |row| {
                let item = row.read::<Vec<u8>>("item");
                run.record(&MapPlace {
                    time: row.time("ZCREATETIME", TimeConversion::MacAbsolute),
                    kind,
                    name: present(row.read("name")).or_else(|| name(item.as_ref()?)),
                    address: item
                        .as_ref()
                        .and_then(|item| address(item))
                        .or_else(|| present(row.read("address"))),
                    position: position(row.read("latitude"), row.read("longitude"), None),
                    note: present(row.read("note")),
                    modified: row.time("ZMODIFICATIONTIME", TimeConversion::MacAbsolute),
                })
                .source(database.row(table, row.read("id")))
                .emit()
            })?;
        }
    }
    Ok(())
}

fn history(run: &Run, database: &Database) -> Result<()> {
    let mut entities: HashMap<i64, String> = HashMap::new();
    database.rows(run, "SELECT Z_ENT, Z_NAME FROM Z_PRIMARYKEY", |row| {
        entities.extend(row.read("Z_ENT").zip(row.read("Z_NAME")));
        Ok(())
    })?;
    // Kinds of items have columns of their own for the same thing.
    let sql = "SELECT h.Z_PK AS id, h.Z_ENT AS entity, h.ZCREATETIME, h.ZMODIFICATIONTIME, h.ZQUERY,
                      h.ZLOCATIONDISPLAY, h.ZCUSTOMNAME, m.ZNAME,
                      coalesce(h.ZLATITUDE, h.ZLATITUDE1, m.ZLATITUDE) AS latitude,
                      coalesce(h.ZLONGITUDE, h.ZLONGITUDE1, m.ZLONGITUDE) AS longitude,
                      coalesce(h.ZROUTEREQUESTSTORAGE, h.ZROUTEREQUESTSTORAGE1) AS route,
                      coalesce(m.ZMAPITEMSTORAGE, h.ZMAPITEMSTORAGE) AS item
               FROM ZHISTORYITEM h LEFT JOIN ZMIXINMAPITEM m ON m.Z_PK = h.ZMAPITEM ORDER BY h.Z_PK";
    database.rows(run, sql, |row| {
        let entity = row
            .read::<i64>("entity")
            .and_then(|entity| entities.get(&entity));
        let stored = [row.read::<Vec<u8>>("item"), row.read("route")];
        let names = ["ZQUERY", "ZLOCATIONDISPLAY", "ZCUSTOMNAME", "ZNAME"];
        run.record(&MapPlace {
            time: row.time("ZCREATETIME", TimeConversion::MacAbsolute),
            kind: match entity.map(String::as_str) {
                Some("HistorySearchItem") => "search",
                Some("HistoryPlaceItem") => "place",
                Some("HistoryDirectionsItem") => "route",
                _ => "other",
            },
            name: joined(names.map(|column| row.read(column)), " ")
                .or_else(|| stored.iter().flatten().find_map(|item| name(item))),
            address: stored.iter().flatten().find_map(|item| address(item)),
            position: position(row.read("latitude"), row.read("longitude"), None),
            modified: row.time("ZMODIFICATIONTIME", TimeConversion::MacAbsolute),
            ..MapPlace::default()
        })
        .source(database.row("ZHISTORYITEM", row.read("id")))
        .emit()
    })
}

/// The name of a stored place, or those of the stops of a route.
fn name(stored: &[u8]) -> Option<String> {
    const PLACE: [u32; 5] = [4, 8, 1, 10, 3];
    let stored = Message(stored);
    let place = stored.messages(1).find_map(|place| place.text_at(&PLACE));
    place.or_else(|| {
        let stops = stored.messages(1).filter_map(|stop| {
            stop.message(2)?
                .messages(1)
                .find_map(|place| place.text_at(&PLACE))
        });
        let stops: Vec<String> = stops.collect();
        (!stops.is_empty()).then(|| stops.join(" → "))
    })
}

/// The addresses in a stored place or route, in order.
fn address(stored: &[u8]) -> Option<String> {
    let mut addresses = Vec::new();
    collect_addresses(Message(stored), 0, &mut addresses);
    addresses.dedup();
    (!addresses.is_empty()).then(|| addresses.join(" → "))
}

/// A place keeps its address as lines of text: field 11 of field 2 of field 101,
/// as deep in the message as the kind of place demands.
fn collect_addresses(message: Message<'_>, depth: u8, addresses: &mut Vec<String>) {
    if depth > 24 {
        return;
    }
    for (number, field) in message.fields() {
        let Field::Bytes(bytes) = field else {
            continue;
        };
        if number != 101 {
            collect_addresses(Message(bytes), depth + 1, addresses);
            continue;
        }
        let Some(place) = Message(bytes).message(2) else {
            continue;
        };
        let lines: Vec<&str> = place
            .fields()
            .filter_map(|(number, field)| match field {
                Field::Bytes(line) if number == 11 => std::str::from_utf8(line).ok(),
                _ => None,
            })
            .collect();
        addresses.extend(present(Some(lines.join(" "))));
    }
}

#[cfg(test)]
mod tests {
    use lovelycarve_ios::protobuf::encode;

    use super::*;

    #[test]
    fn addresses_are_found_wherever_they_are_nested() {
        let place = |lines: [&str; 2]| {
            let text = lines.map(|line| (11, Field::Bytes(line.as_bytes())));
            encode(&[(
                101,
                Field::Bytes(&encode(&[(2, Field::Bytes(&encode(&text)))])),
            )])
        };
        let (start, end) = (place(["1 Main St", "Town"]), place(["2 High St", "City"]));
        let waypoint = encode(&[(31, Field::Bytes(&end))]);
        let route = encode(&[(1, Field::Bytes(&start)), (2, Field::Bytes(&waypoint))]);
        assert_eq!(
            address(&route).as_deref(),
            Some("1 Main St Town → 2 High St City")
        );
        assert_eq!(address(b"no message"), None);
    }
}
