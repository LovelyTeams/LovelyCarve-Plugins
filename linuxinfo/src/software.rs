//! 软件信息: dpkg `status` paragraphs and the RPM `rpmdb.sqlite` database,
//! read through the host's SQLite service (`sqlite@1`, with its `-wal`).

use std::collections::HashMap;

use lovelycarve_plugin::{text::split_lines, LogLevel, Result, View};

use crate::{
    records::{present, present_optional, timestamp, Found, Origin, Software},
    text::{clean_optional, rfc3339, strip},
};

const RPM_DATABASE: &str = "var/lib/rpm/rpmdb.sqlite";
const RPM_HEADER_MAGIC: [u8; 3] = [0x8e, 0xad, 0xe8];
const RPM_TYPE_INT32: u32 = 4;
const RPM_TYPE_STRING: u32 = 6;
const RPM_TYPE_I18NSTRING: u32 = 9;
/// Header tags kept, by attribute name.
const RPM_HEADER_TAGS: [(u32, &str); 8] = [
    (1000, "linux.software"),
    (1001, "linux.version"),
    (1002, "linux.release"),
    (1004, "linux.summary"),
    (1008, "linux.install_time"),
    (1009, "linux.size"),
    (1011, "linux.vendor"),
    (1022, "linux.arch"),
];

pub fn parse_dpkg_status(text: Option<&str>) -> Vec<Software> {
    let mut packages = Vec::new();
    let Some(text) = text.filter(|text| !text.is_empty()) else {
        return packages;
    };
    // Field order matters for continuation lines; the first value of a
    // repeated field wins.
    let mut paragraph: Vec<(String, String)> = Vec::new();
    let mut lines = split_lines(text);
    lines.push("");
    for line in lines {
        if !strip(line).is_empty() {
            if let Some((key, value)) = line.split_once(':') {
                let key = strip(key);
                if !paragraph.iter().any(|(existing, _)| existing == key) {
                    paragraph.push((key.to_owned(), strip(value).to_owned()));
                }
            } else if let Some((_, last)) = paragraph.last_mut() {
                last.push(' ');
                last.push_str(strip(line));
            }
            continue;
        }
        let field = |name: &str| {
            paragraph
                .iter()
                .find_map(|(key, value)| (key == name).then_some(value.as_str()))
        };
        if let Some(package) = field("Package").filter(|package| !package.is_empty()) {
            let status = field("Status").unwrap_or_default();
            packages.push(Software {
                name: present(package),
                version: clean_optional(field("Version"), 200),
                release: None,
                arch: present_optional(field("Architecture")),
                vendor: None,
                summary: None,
                size: None,
                install_time: None,
                status: if status.contains("installed") {
                    Some("已安装".to_owned())
                } else {
                    present(status)
                },
                manager: "dpkg".to_owned(),
            });
        }
        paragraph.clear();
    }
    packages
}

#[derive(Clone, Debug, PartialEq)]
pub enum RpmValue {
    Text(String),
    Number(u32),
}

/// Minimal RPM header parse (string and single int32 tags). Accepts the
/// on-disk header with its magic and the bare `headerExport` blob stored
/// in rpmdb.sqlite.
pub fn parse_rpm_header(blob: &[u8]) -> Option<HashMap<&'static str, RpmValue>> {
    let base = if blob.len() >= 32 && blob[..3] == RPM_HEADER_MAGIC {
        8
    } else {
        0
    };
    let index_count = u64::from(be_u32(blob, base)?);
    let data_size = u64::from(be_u32(blob, base + 4)?);
    let index_base = base as u64 + 8;
    let data_base = index_base.checked_add(index_count.checked_mul(16)?)?;
    let end = data_base.checked_add(data_size)?;
    let length = blob.len() as u64;
    // A bare blob must be exactly one header; with the magic, trailing
    // bytes are allowed as before.
    if end > length || (base == 0 && (end != length || index_count == 0)) {
        return None;
    }
    let mut values = HashMap::new();
    for slot in 0..index_count {
        let entry = usize::try_from(index_base + slot * 16).ok()?;
        let (Some(tag), Some(kind), Some(offset), Some(count)) = (
            be_u32(blob, entry),
            be_u32(blob, entry + 4),
            be_u32(blob, entry + 8),
            be_u32(blob, entry + 12),
        ) else {
            return None;
        };
        let Some(name) = RPM_HEADER_TAGS
            .iter()
            .find_map(|(known, name)| (*known == tag).then_some(*name))
        else {
            continue;
        };
        let Ok(position) = usize::try_from(data_base + u64::from(offset)) else {
            continue;
        };
        match kind {
            RPM_TYPE_STRING | RPM_TYPE_I18NSTRING => {
                let Some(tail) = blob.get(position..) else {
                    continue;
                };
                let Some(length) = tail.iter().position(|byte| *byte == 0) else {
                    continue;
                };
                values.insert(
                    name,
                    RpmValue::Text(String::from_utf8_lossy(&tail[..length]).into_owned()),
                );
            }
            RPM_TYPE_INT32 if count == 1 => {
                if let Some(number) = be_u32(blob, position) {
                    values.insert(name, RpmValue::Number(number));
                }
            }
            _ => {}
        }
    }
    (!values.is_empty()).then_some(values)
}

fn be_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let field = bytes.get(offset..offset.checked_add(4)?)?;
    Some(u32::from_be_bytes([field[0], field[1], field[2], field[3]]))
}

/// The packages of the RPM database's `Packages` header blobs.
pub fn parse_rpm_blobs(blobs: impl IntoIterator<Item = Vec<u8>>) -> Vec<Software> {
    let mut packages = Vec::new();
    for blob in blobs {
        let Some(values) = parse_rpm_header(&blob) else {
            continue;
        };
        let text = |name: &str| match values.get(name) {
            Some(RpmValue::Text(text)) => Some(text.as_str()),
            Some(RpmValue::Number(_)) | None => None,
        };
        let number = |name: &str| match values.get(name) {
            Some(RpmValue::Number(number)) => Some(*number),
            Some(RpmValue::Text(_)) | None => None,
        };
        packages.push(Software {
            name: present_optional(text("linux.software")),
            version: present_optional(text("linux.version")),
            release: present_optional(text("linux.release")),
            arch: present_optional(text("linux.arch")),
            vendor: present_optional(text("linux.vendor")),
            summary: present_optional(text("linux.summary")),
            size: number("linux.size").map(u64::from),
            install_time: timestamp(
                number("linux.install_time")
                    .and_then(|seconds| rfc3339(i64::from(seconds)))
                    .as_deref(),
            ),
            status: None,
            manager: "rpm".to_owned(),
        });
    }
    packages
}

/// The packages of `rpmdb.sqlite`, when the system has one.
fn rpm_packages(volume: &View) -> Result<Vec<Software>> {
    let Some(database) = volume.sqlite(RPM_DATABASE)? else {
        return Ok(Vec::new());
    };
    let mut blobs = Vec::new();
    for row in database.query("SELECT blob FROM Packages", ())? {
        blobs.push(row?.get::<Vec<u8>>(0)?);
    }
    Ok(parse_rpm_blobs(blobs))
}

pub fn collect(volume: &View) -> Result<Vec<Found<Software>>> {
    let mut found = Vec::new();
    let status = crate::evidence::text(volume, "var/lib/dpkg/status", 64 * 1024 * 1024)?;
    for package in parse_dpkg_status(status.as_deref()) {
        found.push(Found::new(
            package,
            vec![Origin::file("var/lib/dpkg/status")],
        ));
    }
    if volume
        .stat(RPM_DATABASE)?
        .is_some_and(|node| node.is_file())
    {
        // A broken RPM database must not hide the dpkg packages.
        match rpm_packages(volume) {
            Ok(packages) => found.extend(
                packages
                    .into_iter()
                    .map(|package| Found::new(package, vec![Origin::file(RPM_DATABASE)])),
            ),
            Err(error) if error.code == "CANCELLED" => return Err(error),
            Err(error) => volume.context().log(
                LogLevel::Warn,
                &format!("rpmdb.sqlite parse failed: {error}"),
            ),
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpkg_paragraphs_and_installed_status() {
        let packages = parse_dpkg_status(Some(
            "Package: kali-linux\nStatus: install ok installed\nVersion: 2026.2\n\
             Architecture: amd64\nDescription: Kali Linux base\n metapackage\n\n\
             Package: removed-pkg\nStatus: deinstall ok config-files\nVersion: 1.0\n\
             Architecture: all\n",
        ));
        assert_eq!(packages.len(), 2);
        assert_eq!(packages[0].name.as_deref(), Some("kali-linux"));
        assert_eq!(packages[0].status.as_deref(), Some("已安装"));
        assert_eq!(packages[0].version.as_deref(), Some("2026.2"));
        assert_eq!(
            packages[1].status.as_deref(),
            Some("deinstall ok config-files")
        );
    }

    /// `(tag, type, offset, count)` of one header index entry.
    type IndexEntry = (u32, u32, u32, u32);

    fn header(entries: &[IndexEntry], data: &[u8]) -> Vec<u8> {
        let mut blob = Vec::new();
        blob.extend_from_slice(&(entries.len() as u32).to_be_bytes());
        blob.extend_from_slice(&(data.len() as u32).to_be_bytes());
        for (tag, kind, offset, count) in entries {
            for field in [tag, kind, offset, count] {
                blob.extend_from_slice(&field.to_be_bytes());
            }
        }
        blob.extend_from_slice(data);
        blob
    }

    fn sample() -> (Vec<IndexEntry>, Vec<u8>) {
        let entries = vec![
            (1000, 6, 0, 1),
            (1001, 6, 4, 1),
            (1002, 6, 8, 1),
            (1022, 6, 14, 1),
            (1009, 4, 21, 1),
        ];
        let mut data = b"zsh\x005.9\x001.el9\x00x86_64\x00".to_vec();
        data.extend_from_slice(&2_345_678_u32.to_be_bytes());
        data.push(0);
        (entries, data)
    }

    #[test]
    fn rpm_header_with_magic() {
        let (entries, data) = sample();
        let mut blob = vec![0x8e, 0xad, 0xe8, 0x01, 0, 0, 0, 0];
        blob.extend(header(&entries, &data));
        let values = parse_rpm_header(&blob).expect("header");
        assert_eq!(values["linux.software"], RpmValue::Text("zsh".to_owned()));
        assert_eq!(values["linux.release"], RpmValue::Text("1.el9".to_owned()));
        assert_eq!(values["linux.arch"], RpmValue::Text("x86_64".to_owned()));
        assert_eq!(values["linux.size"], RpmValue::Number(2_345_678));
        assert_eq!(parse_rpm_header(&[0; 64]), None);
    }

    #[test]
    fn rpm_header_export_blob_from_sqlite() {
        let (entries, data) = sample();
        let blob = header(&entries, &data);
        let values = parse_rpm_header(&blob).expect("bare header");
        assert_eq!(values["linux.version"], RpmValue::Text("5.9".to_owned()));
        let mut padded = blob.clone();
        padded.push(0);
        assert_eq!(parse_rpm_header(&padded), None);
    }

    /// rpm keeps its database in WAL mode; a package only the `-wal` holds
    /// comes through the SQLite service too.
    #[test]
    fn rpm_packages_come_from_the_sqlite_service_with_the_wal() {
        use lovelycarve_plugin::testing::{Fixture, Harness};

        let (entries, data) = sample();
        let blob = header(&entries, &data);
        let root = tempfile::tempdir().expect("root");
        let directory = root.path().join("var/lib/rpm");
        std::fs::create_dir_all(&directory).expect("rpm directory");
        let connection =
            rusqlite::Connection::open(directory.join("rpmdb.sqlite")).expect("database");
        connection
            .execute_batch(
                "PRAGMA journal_mode = WAL; PRAGMA wal_autocheckpoint = 0;
                 CREATE TABLE Packages (hnum INTEGER PRIMARY KEY AUTOINCREMENT, blob BLOB NOT NULL);
                 PRAGMA wal_checkpoint(TRUNCATE);",
            )
            .expect("schema");
        connection
            .execute("INSERT INTO Packages (blob) VALUES (?1)", [&blob])
            .expect("row in the wal");
        // Closing would checkpoint the row into the database file.
        let run = Harness::new(crate::plugin)
            .run("software", Fixture::system("linux", root.path()))
            .expect("software");
        drop(connection);
        let packages: Vec<_> = run
            .of_type("linux.software")
            .into_iter()
            .filter(|record| record.text("manager") == Some("rpm"))
            .map(|record| (record.text("name"), record.int("size")))
            .collect();
        assert_eq!(packages, vec![(Some("zsh"), Some(2_345_678))]);
    }
}
