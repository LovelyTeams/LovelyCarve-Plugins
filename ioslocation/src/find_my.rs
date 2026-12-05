//! Find My: where devices and items of the account, its family and friends were.

use lovelycarve_ios::{json, position, present, unreadable, Dictionary, HOME};
use lovelycarve_plugin::{Geo, Record, Result, Run, TimeConversion, Timestamp};

#[derive(Record)]
#[record(
    id = "ios.find_my",
    label = "查找",
    title = "{name}",
    icon = "icons/find_my.svg",
    group = "kind",
    location(position = "position", time = "time")
)]
pub struct Found {
    #[field(label = "名称", key)]
    name: Option<String>,
    #[field(
        label = "类型",
        key,
        kind = "enum",
        choices = "device=设备,item=物品,crowd=他人设备上报,safe=安全位置,friend=联系人"
    )]
    kind: &'static str,
    #[field(label = "时间", timeline = "location", key)]
    time: Option<Timestamp>,
    #[field(label = "位置")]
    position: Option<Geo>,
    #[field(label = "地址")]
    address: Option<String>,
    #[field(label = "型号")]
    model: Option<String>,
    #[field(label = "所有者")]
    owner: Option<String>,
    #[field(label = "标识", hidden)]
    id: Option<String>,
}

const MAX_CACHE: u64 = 64 << 20;

/// Later versions of iOS encrypt these caches; they are no JSON then.
pub fn found(run: &Run) -> Result<()> {
    let view = run.require_view()?;
    for (path, kind) in [
        ("com.apple.findmy.fmipcore/Devices.data", "device"),
        ("com.apple.findmy.fmipcore/Items.data", "item"),
        ("com.apple.findmy.fmfcore/FriendCacheData.data", "friend"),
    ] {
        let path = format!("{HOME}/Library/Caches/{path}");
        let Some(file) = view.open(&path)? else {
            continue;
        };
        let bytes = match file.read_all(MAX_CACHE) {
            Ok(bytes) => bytes,
            Err(error) => {
                unreadable(run, &path, error)?;
                continue;
            }
        };
        let Some(cache) = json(&bytes) else {
            let message = format!("{path}：缓存已加密或已损坏");
            run.warn_file(&file, "INPUT_UNREADABLE", message)?;
            continue;
        };
        let mut entries = Vec::new();
        collect(&cache, &mut entries);
        for entry in entries {
            for (place, kind) in [("location", kind), ("crowdSourcedLocation", "crowd")] {
                if let Some(location) = entry.dictionary(place) {
                    run.emit_from(&file, &record(entry, location, kind))?;
                }
            }
            for safe in entry.dictionaries("safeLocations") {
                if let Some(location) = safe.dictionary("location") {
                    let mut found = record(safe, location, "safe");
                    found.owner = present(entry.text("name"));
                    run.emit_from(&file, &found)?;
                }
            }
        }
    }
    Ok(())
}

/// The things with a location in `value`, however the cache nests them.
fn collect<'a>(value: &'a lovelycarve_plugin::Value, entries: &mut Vec<Dictionary<'a>>) {
    if let Some(items) = value.as_array() {
        for item in items {
            collect(item, entries);
        }
    } else if let Some(entry) = Dictionary::of(value) {
        if entry.dictionary("location").is_some() || entry.get("crowdSourcedLocation").is_some() {
            entries.push(entry);
            return;
        }
        for (_, value) in entry.entries() {
            collect(value, entries);
        }
    }
}

fn record(entry: Dictionary<'_>, location: Dictionary<'_>, kind: &'static str) -> Found {
    let text = |key| present(entry.text(key));
    let coordinate = |key| {
        location
            .float(key)
            .or_else(|| Some(location.int(key)? as f64))
    };
    let address = entry.dictionary("address");
    let address = address.or_else(|| location.dictionary("address"));
    let owner = entry.dictionary("owner");
    let owner = owner.and_then(|owner| {
        lovelycarve_ios::joined([owner.text("firstName"), owner.text("lastName")], " ")
    });
    Found {
        name: text("name")
            .or_else(|| lovelycarve_ios::joined([text("firstName"), text("lastName")], " "))
            .or_else(|| text("label")),
        kind,
        time: location
            .int("timeStamp")
            .or_else(|| location.int("timestamp"))
            .and_then(|time| TimeConversion::UnixMs.read(time)),
        position: position(
            coordinate("latitude"),
            coordinate("longitude"),
            coordinate("horizontalAccuracy"),
        ),
        address: address.and_then(|address| {
            present(address.text("mapItemFullAddress")).or_else(|| {
                let lines = address.get("formattedAddressLines")?.as_array()?;
                let lines = lines.iter().map(|line| line.as_str().map(str::to_owned));
                lovelycarve_ios::joined(lines, " ")
            })
        }),
        model: text("deviceDisplayName").or_else(|| text("deviceModel")),
        owner: owner.or_else(|| text("owner")),
        id: text("identifier").or_else(|| text("id")),
    }
}
