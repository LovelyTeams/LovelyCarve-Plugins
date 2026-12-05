//! What the iOS plugins share: the places of a device's data, tolerant reading
//! of its databases and property lists, and the value formats inside them.
//!
//! Paths are those of the running device. LovelyCarve mounts the data volume at
//! `private/var` whatever the extraction looks like, the domains of a local
//! backup included, so an analyzer names each file once.
//!
//! iOS changes its databases from version to version. Readers therefore treat a
//! missing column as empty and a file they cannot read as a warning: neither
//! costs the run its other records.

pub mod activity;
pub mod containers;
pub mod database;
pub mod dictionary;
pub mod directories;
pub mod keychain;
pub mod protobuf;
pub mod segb;
#[cfg(feature = "testing")]
pub mod testing;
pub mod typedstream;
pub mod xml;

pub use containers::Containers;
pub use database::Database;
pub use dictionary::Dictionary;
pub use directories::{files_below, Directories};
pub use keychain::Keychain;

use lovelycarve_plugin::{
    plist, Analyzer, Error, Geo, Plist, Result, Run, SqliteRow, TimeConversion, Timestamp, Value,
};

/// The user's home directory.
pub const HOME: &str = "private/var/mobile";

/// The data containers of the apps.
pub const APPS: &str = "private/var/mobile/Containers/Data/Application";
/// The containers apps of one developer share.
pub const GROUPS: &str = "private/var/mobile/Containers/Shared/AppGroup";

/// Where an app of unknown habits may keep the file `name`: the usual directories
/// of its containers.
pub fn places(name: &str) -> Vec<String> {
    let directories = [
        "",
        "Documents/",
        "Documents/*/",
        "Library/",
        "Library/Application Support/",
        "Library/Application Support/*/",
    ];
    [APPS, GROUPS]
        .iter()
        .flat_map(|containers| directories.map(|inside| format!("{containers}/*/{inside}{name}")))
        .collect()
}

/// What an analyzer runs.
pub type Code = fn(&Run) -> Result<()>;

/// An analyzer of an iOS device.
pub fn analyzer(id: &str, label: &str, code: Code) -> Analyzer {
    Analyzer::new(id, code).label(label).target("os.ios")
}

/// The property list at `path`; `None` when the device has none, or with a
/// warning when it cannot be read.
pub fn property_list(run: &Run, path: &str) -> Result<Option<Plist>> {
    match run.require_view()?.plist(path) {
        Ok(plist) => Ok(plist),
        Err(error) => {
            unreadable(run, path, error)?;
            Ok(None)
        }
    }
}

/// What the property list in `bytes` holds: its value, or those archived in it.
pub fn decoded(bytes: &[u8]) -> Option<Value> {
    let list = plist::parse(bytes).ok()?;
    Some(plist::unarchive(&list).unwrap_or(list))
}

/// The JSON document in `bytes`.
pub fn json(bytes: &[u8]) -> Option<Value> {
    serde_json::from_slice(bytes).ok()
}

/// Keeps `error` as a warning about `path`. Cancellation still ends the run.
pub fn unreadable(run: &Run, path: &str, error: Error) -> Result<()> {
    if error.is_cancelled() {
        return Err(error);
    }
    run.warn("INPUT_UNREADABLE", format!("{path}：{}", error.message))
}

/// The view path of `path` as the device writes it: `~/Library/…`, `/var/…` or a
/// `file://` URL.
pub fn device_path(path: &str) -> String {
    let path = match path.strip_prefix("file://") {
        Some(path) => percent_decoded(path),
        None => path.to_owned(),
    };
    if let Some(inside) = path.strip_prefix("~/") {
        return format!("{HOME}/{inside}");
    }
    let path = path.trim_start_matches('/');
    match path.split('/').next() {
        Some("var" | "tmp" | "etc") => format!("private/{path}"),
        _ => path.to_owned(),
    }
}

/// The Unix time in `column`. Apps count it in seconds or smaller units and change
/// them between versions; what a number of today counts shows in its size. Text is a
/// date.
pub fn unix_time(row: &SqliteRow, column: &str) -> Option<Timestamp> {
    let Some(number) = row.read::<f64>(column) else {
        return Timestamp::parse(&row.read::<String>(column)?);
    };
    let conversion = match number.abs() {
        ..1.0e11 => TimeConversion::Unix,
        ..1.0e14 => TimeConversion::UnixMs,
        ..1.0e17 => TimeConversion::UnixUs,
        _ => TimeConversion::UnixNs,
    };
    row.time(column, conversion)
}

/// A position and its accuracy in meters. Databases write 0 for both coordinates,
/// or -180, when they know none.
pub fn position(
    latitude: Option<f64>,
    longitude: Option<f64>,
    accuracy: Option<f64>,
) -> Option<Geo> {
    let (latitude, longitude) = latitude.zip(longitude)?;
    if latitude <= -180.0 || (latitude, longitude) == (0.0, 0.0) {
        return None;
    }
    let position = Geo::new(latitude, longitude);
    Some(match accuracy.filter(|meters| *meters > 0.0) {
        Some(meters) => position.accuracy(meters),
        None => position,
    })
}

/// `text` with its percent escapes resolved.
pub fn percent_decoded(text: &str) -> String {
    percent_encoding::percent_decode_str(text)
        .decode_utf8_lossy()
        .into_owned()
}

/// The MIME type of the picture in `bytes`.
pub fn image_type(bytes: &[u8]) -> &'static str {
    match bytes {
        [0xff, 0xd8, 0xff, ..] => "image/jpeg",
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [b'G', b'I', b'F', b'8', ..] => "image/gif",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        [_, _, _, _, b'f', b't', b'y', b'p', b'h' | b'm', ..] => "image/heic",
        _ => "application/octet-stream",
    }
}

/// The texts among `parts` with content, as one; `None` when there are none.
pub fn joined(parts: impl IntoIterator<Item = Option<String>>, separator: &str) -> Option<String> {
    let parts: Vec<String> = parts.into_iter().filter_map(present).collect();
    (!parts.is_empty()).then(|| parts.join(separator))
}

/// Text with content; blank text is no value.
pub fn present(text: Option<String>) -> Option<String> {
    text.filter(|text| !text.trim().is_empty())
}
