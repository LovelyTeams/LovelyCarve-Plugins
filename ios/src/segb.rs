//! SEGB, the log files of Biome.

use lovelycarve_plugin::{TimeConversion, Timestamp};

/// An entry of a log.
#[derive(Debug, PartialEq)]
pub struct Entry<'a> {
    /// Where its data starts in the file.
    pub offset: usize,
    pub written: Option<Timestamp>,
    /// The version of its stream that wrote it; some number things differently.
    pub version: u32,
    pub data: &'a [u8],
}

const MAGIC: &[u8] = b"SEGB";
/// The state of an entry whose data is there. Deleted ones are overwritten.
const WRITTEN: u32 = 1;

/// The entries of a log in order; `None` for another file. A truncated log ends
/// at its last complete entry.
pub fn entries(file: &[u8]) -> Option<Vec<Entry<'_>>> {
    if file.get(52..56)? == MAGIC {
        Some(first_version(file))
    } else if file.starts_with(MAGIC) {
        Some(second_version(file))
    } else {
        None
    }
}

/// Every entry follows its own header.
fn first_version(file: &[u8]) -> Vec<Entry<'_>> {
    let mut entries = Vec::new();
    let end = u32_at(file, 0).unwrap_or_default() as usize;
    let mut start = 56;
    while start < end {
        let data = start + 32;
        let (Some(length), Some(state)) = (u32_at(file, start), u32_at(file, start + 4)) else {
            break;
        };
        let next = data.saturating_add(length as usize);
        let Some(bytes) = file.get(data..next) else {
            break;
        };
        if state == WRITTEN {
            entries.push(Entry {
                offset: data,
                written: time_at(file, start + 8),
                version: u32_at(file, start + 28).unwrap_or_default(),
                data: bytes,
            });
        }
        start = next.next_multiple_of(8);
    }
    entries
}

/// A table at the end of the file says where each entry ends, counted from the
/// end of the file's header.
fn second_version(file: &[u8]) -> Vec<Entry<'_>> {
    const HEADER: usize = 32;
    let count = u32_at(file, 4).unwrap_or_default() as usize;
    let Some(table) = count
        .checked_mul(16)
        .and_then(|length| file.len().checked_sub(length))
    else {
        return Vec::new();
    };
    let mut ends: Vec<(usize, usize)> = (0..count)
        .map(|index| table + index * 16)
        .filter_map(|row| Some((u32_at(file, row)? as usize, row)))
        .collect();
    ends.sort_unstable();
    let mut entries = Vec::new();
    let mut start = HEADER;
    for (end, row) in ends {
        let state = u32_at(file, row + 4);
        // Space set aside, or a second row of the last entry.
        if state == Some(4) || HEADER + end <= start {
            continue;
        }
        // A checksum and the version precede the data.
        let data = start + 8;
        let Some(bytes) = file.get(data..HEADER + end) else {
            break;
        };
        if state == Some(WRITTEN) {
            entries.push(Entry {
                offset: data,
                written: time_at(file, row + 8),
                version: u32_at(file, start + 4).unwrap_or_default(),
                data: bytes,
            });
        }
        start = HEADER + end.next_multiple_of(4);
    }
    entries
}

fn u32_at(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*bytes.get(offset..)?.first_chunk()?))
}

fn time_at(bytes: &[u8], offset: usize) -> Option<Timestamp> {
    let seconds = f64::from_le_bytes(*bytes.get(offset..)?.first_chunk()?);
    TimeConversion::MacAbsolute.read(seconds)
}

/// A log of the second version with an entry for each of `entries`: the seconds
/// since 2001 and the data.
#[cfg(any(test, feature = "testing"))]
pub fn log(entries: &[(f64, &[u8])]) -> Vec<u8> {
    let mut file = MAGIC.to_vec();
    file.extend((entries.len() as u32).to_le_bytes());
    file.resize(32, 0);
    let mut table = Vec::new();
    for (seconds, data) in entries {
        file.extend([0; 8]);
        file.extend(*data);
        table.extend((file.len() as u32 - 32).to_le_bytes());
        table.extend(WRITTEN.to_le_bytes());
        table.extend(seconds.to_le_bytes());
        file.resize(32 + (file.len() - 32).next_multiple_of(4), 0);
    }
    file.extend(table);
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(file: &[u8]) -> Option<Vec<(usize, &[u8])>> {
        let entries = entries(file)?;
        Some(
            entries
                .iter()
                .map(|entry| (entry.offset, entry.data))
                .collect(),
        )
    }

    #[test]
    fn the_first_version_puts_headers_between_entries() {
        let mut file = vec![0; 52];
        file.extend(MAGIC);
        for (state, data) in [(1_u32, b"first".as_slice()), (3, b"\0\0"), (1, b"third")] {
            file.extend((data.len() as u32).to_le_bytes());
            file.extend(state.to_le_bytes());
            file.extend(700_000_000_f64.to_le_bytes());
            file.extend([0; 16]);
            file.extend(data);
            file.resize(file.len().next_multiple_of(8), 0);
        }
        let end = file.len() as u32;
        file[..4].copy_from_slice(&end.to_le_bytes());
        assert_eq!(
            found(&file),
            Some(vec![(88, b"first".as_slice()), (168, b"third")])
        );
        assert_eq!(
            entries(&file).expect("log")[0].written,
            Timestamp::parse("2023-03-08T20:26:40Z")
        );
        file.truncate(170);
        assert_eq!(found(&file), Some(vec![(88, b"first".as_slice())]));
    }

    #[test]
    fn the_second_version_ends_with_a_table() {
        let file = log(&[(700_000_000.0, b"first"), (700_000_001.0, b"second")]);
        assert_eq!(
            found(&file),
            Some(vec![(40, b"first".as_slice()), (56, b"second")])
        );
        assert_eq!(found(&file[..30]), None);
        assert_eq!(found(&[0; 64]), None);
    }
}
