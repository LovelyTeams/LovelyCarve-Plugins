//! utmp / wtmp / btmp: 384-byte little-endian records.

use lovelycarve_plugin::{Result, View};

use crate::{
    records::{present, timestamp, Boot, Found, Login, LoginFailure, Origin, Shutdown},
    text::rfc3339,
    BINARY_DB_CAP,
};

pub const RECORD_SIZE: usize = 384;
const BOOT_TIME: i32 = 2;
const USER_PROCESS: i32 = 7;
const DEAD_PROCESS: i32 = 8;
const SHUTDOWN_TIME: i32 = 11;
pub const WTMP: &str = "var/log/wtmp";
pub const BTMP: &str = "var/log/btmp";

#[derive(Clone, Debug, PartialEq)]
pub struct UtmpRecord {
    pub kind: i32,
    pub pid: i32,
    pub line: String,
    pub user: String,
    pub host: String,
    pub timestamp: i32,
}

pub fn parse(data: &[u8]) -> Vec<UtmpRecord> {
    let (records, _) = data.as_chunks::<RECORD_SIZE>();
    records
        .iter()
        .map(|record| UtmpRecord {
            kind: le_i32(record, 0),
            pid: le_i32(record, 4),
            line: c_string(&record[8..40]),
            user: c_string(&record[44..76]),
            host: c_string(&record[76..332]),
            timestamp: le_i32(record, 340),
        })
        .collect()
}

fn le_i32(record: &[u8; RECORD_SIZE], offset: usize) -> i32 {
    i32::from_le_bytes([
        record[offset],
        record[offset + 1],
        record[offset + 2],
        record[offset + 3],
    ])
}

fn c_string(field: &[u8]) -> String {
    let end = field
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(field.len());
    String::from_utf8_lossy(&field[..end]).into_owned()
}

pub fn read(volume: &View, path: &str) -> Result<Vec<UtmpRecord>> {
    let Some(node) = volume.stat(path)? else {
        return Ok(Vec::new());
    };
    if !node.is_file() {
        return Ok(Vec::new());
    }
    let data = crate::evidence::read(volume, path, BINARY_DB_CAP)?.unwrap_or_default();
    if !data.len().is_multiple_of(RECORD_SIZE) {
        return Err(lovelycarve_plugin::Error::plugin(format!(
            "{path} 含不完整的 utmp 记录"
        )));
    }
    Ok(parse(&data))
}

fn origin(path: &str, index: usize) -> Vec<Origin> {
    vec![Origin::range(
        path,
        (index * RECORD_SIZE) as u64,
        RECORD_SIZE as u64,
    )]
}

fn time(seconds: i32) -> Option<lovelycarve_plugin::Timestamp> {
    timestamp(rfc3339(i64::from(seconds)).as_deref())
}

/// Logins of a wtmp; the login (and logout) times are their timeline
/// events.
pub fn logins(records: &[UtmpRecord]) -> Vec<Found<Login>> {
    let mut found = Vec::new();
    for (index, record) in records.iter().enumerate() {
        if record.kind != USER_PROCESS || record.user.is_empty() {
            continue;
        }
        // A reused terminal/PID or a reboot ends the search. Do not pair
        // this login with a later session's logout.
        let end = records[index + 1..]
            .iter()
            .find(|later| {
                later.kind == BOOT_TIME
                    || ((later.kind == USER_PROCESS || later.kind == DEAD_PROCESS)
                        && later.pid == record.pid
                        && later.line == record.line)
            })
            .filter(|later| later.kind == DEAD_PROCESS && later.timestamp >= record.timestamp);
        let seconds = end.map(|end| i64::from(end.timestamp) - i64::from(record.timestamp));
        found.push(Found::new(
            Login {
                user: record.user.clone(),
                terminal: present(record.line.as_str()),
                remote_host: present(record.host.as_str()),
                time: time(record.timestamp),
                logout_time: end.and_then(|end| time(end.timestamp)),
                duration: seconds
                    .filter(|seconds| *seconds != 0)
                    .map(|seconds| seconds as f64),
                record: index as u64,
            },
            origin(WTMP, index),
        ));
    }
    found
}

/// Failed logins of a btmp.
pub fn login_failures(records: &[UtmpRecord]) -> Vec<Found<LoginFailure>> {
    let mut found = Vec::new();
    for (index, record) in records.iter().enumerate() {
        if record.kind != USER_PROCESS || record.user.is_empty() {
            continue;
        }
        found.push(Found::new(
            LoginFailure {
                user: record.user.clone(),
                terminal: present(record.line.as_str()),
                remote_host: present(record.host.as_str()),
                time: time(record.timestamp),
                record: index as u64,
            },
            origin(BTMP, index),
        ));
    }
    found
}

/// Boot and shutdown records of a wtmp; their times are their timeline
/// events.
pub fn boots(records: &[UtmpRecord]) -> (Vec<Found<Boot>>, Vec<Found<Shutdown>>) {
    let mut boots = Vec::new();
    let mut shutdowns = Vec::new();
    for (index, record) in records.iter().enumerate() {
        match record.kind {
            BOOT_TIME => boots.push(Found::new(
                Boot {
                    event: "开机".to_owned(),
                    time: time(record.timestamp),
                    record: index as u64,
                },
                origin(WTMP, index),
            )),
            SHUTDOWN_TIME => shutdowns.push(Found::new(
                Shutdown {
                    event: "关机".to_owned(),
                    time: time(record.timestamp),
                    record: index as u64,
                },
                origin(WTMP, index),
            )),
            _ => {}
        }
    }
    (boots, shutdowns)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn does_not_silently_drop_records_above_old_soft_cap() {
        let records = vec![
            UtmpRecord {
                kind: USER_PROCESS,
                pid: 1,
                line: "pts/0".into(),
                user: "user".into(),
                host: String::new(),
                timestamp: 1
            };
            4500
        ];
        let failures = login_failures(&records);
        assert_eq!(failures.len(), 4500);
        assert_eq!(failures.last().map(|found| found.record.record), Some(4499));
        assert_eq!(failures[1].origins, vec![Origin::range(BTMP, 384, 384)]);
    }

    fn record(kind: i32, user: &[u8], line: &[u8], host: &[u8], seconds: i32) -> Vec<u8> {
        let mut bytes = vec![0_u8; RECORD_SIZE];
        bytes[0..4].copy_from_slice(&kind.to_le_bytes());
        bytes[4..8].copy_from_slice(&1234_i32.to_le_bytes());
        bytes[8..8 + line.len()].copy_from_slice(line);
        bytes[40..42].copy_from_slice(b"~~");
        bytes[44..44 + user.len()].copy_from_slice(user);
        bytes[76..76 + host.len()].copy_from_slice(host);
        bytes[336..340].copy_from_slice(&7_i32.to_le_bytes());
        bytes[340..344].copy_from_slice(&seconds.to_le_bytes());
        bytes
    }

    #[test]
    fn filters_user_process_and_boot_records() {
        let blob = [
            record(7, b"kali", b"pts/0", b"10.0.0.5", 1_700_000_000),
            record(8, b"kali", b"pts/0", b"10.0.0.5", 1_700_000_600),
            record(2, b"reboot", b"~", b"", 1_699_999_000),
            record(11, b"shutdown", b"~", b"", 1_699_999_500),
            record(1, b"", b"", b"", 0),
        ]
        .concat();
        let records = parse(&blob);
        assert_eq!(
            records.iter().map(|record| record.kind).collect::<Vec<_>>(),
            vec![7, 8, 2, 11, 1]
        );
        let found = logins(&records);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].record.remote_host.as_deref(), Some("10.0.0.5"));
        assert_eq!(
            found[0]
                .record
                .logout_time
                .as_ref()
                .map(|time| time.as_str()),
            Some("2023-11-14T22:23:20+00:00")
        );
        assert_eq!(found[0].record.duration, Some(600.0));
        let (boots, shutdowns) = boots(&records);
        assert_eq!((boots.len(), shutdowns.len()), (1, 1));
        assert_eq!(shutdowns[0].record.record, 3);
    }
}
