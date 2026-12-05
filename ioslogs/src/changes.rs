//! The change log of the data volume: which paths were created, changed and
//! removed. It keeps no times; the file it is in was finished after its events.

use std::io::Read;

use flate2::read::GzDecoder;
use lovelycarve_ios::unreadable;
use lovelycarve_plugin::{Record, Result, Run, Timestamp};

#[derive(Record)]
#[record(
    id = "ios.file_event",
    label = "文件变动",
    title = "{path}",
    icon = "icons/file_event.svg",
    deleted = "removed"
)]
pub struct FileEvent {
    #[field(label = "路径", kind = "path", key)]
    path: String,
    #[field(label = "创建")]
    created: bool,
    #[field(label = "修改")]
    modified: bool,
    #[field(label = "移动或重命名")]
    renamed: bool,
    #[field(label = "删除")]
    removed: bool,
    #[field(label = "不晚于")]
    before: Option<Timestamp>,
    #[field(label = "事件编号", key, hidden)]
    event: i64,
}

const MAX_LOG: u64 = 256 << 20;

// Flags of an event.
const CREATED: u32 = 0x0000_0001;
const REMOVED: u32 = 0x0000_0002;
const RENAMED: u32 = 0x0000_0008;
const MODIFIED: u32 = 0x0000_0010;
const FOLDER_CREATED: u32 = 0x0000_0080;

pub fn events(run: &Run) -> Result<()> {
    let view = run.require_view()?;
    for directory in ["private/var/.fseventsd", ".fseventsd"] {
        for node in view.list_or_empty(directory)? {
            let path = format!("{directory}/{}", node.name);
            if !node.is_file() || node.name == "fseventsd-uuid" {
                continue;
            }
            let Some(file) = view.open(&path)? else {
                continue;
            };
            let before = node
                .timestamps
                .modified
                .as_deref()
                .and_then(Timestamp::parse);
            let mut log = Vec::new();
            let read = file.read_all(MAX_LOG).map(|bytes| {
                GzDecoder::new(bytes.as_slice())
                    .take(MAX_LOG)
                    .read_to_end(&mut log)
            });
            if let Err(error) = read {
                unreadable(run, &path, error)?;
                continue;
            }
            // A damaged end leaves the events before it.
            for (path, event, flags) in entries(&log) {
                let event = FileEvent {
                    path,
                    created: flags & (CREATED | FOLDER_CREATED) != 0,
                    modified: flags & MODIFIED != 0,
                    renamed: flags & RENAMED != 0,
                    removed: flags & REMOVED != 0,
                    before: before.clone(),
                    event,
                };
                run.emit_from(&file, &event)?;
            }
        }
    }
    Ok(())
}

/// The events of a log: path, number and flags. Pages start with their version and
/// length.
fn entries(mut log: &[u8]) -> Vec<(String, i64, u32)> {
    let mut entries = Vec::new();
    while let Some((header, rest)) = log.split_at_checked(12) {
        let length = u32::from_le_bytes([header[8], header[9], header[10], header[11]]);
        let trailer = match &header[..4] {
            b"1SLD" => 0,
            b"2SLD" => 8,
            b"3SLD" => 12,
            _ => break,
        };
        let length = (length as usize).saturating_sub(12).min(rest.len());
        let (mut page, after) = rest.split_at(length);
        while let Some(end) = page.iter().position(|byte| *byte == 0) {
            let (path, rest) = page.split_at(end);
            let Some((values, rest)) = rest[1..].split_at_checked(12 + trailer) else {
                break;
            };
            let number = |from: usize, to: usize| {
                let bytes = values[from..to].iter().rev();
                bytes.fold(0_u64, |number, byte| number << 8 | u64::from(*byte))
            };
            entries.push((
                String::from_utf8_lossy(path).into_owned(),
                number(0, 8) as i64,
                number(8, 12) as u32,
            ));
            page = rest;
        }
        log = after;
    }
    entries
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A page of version 2 with `events`.
    pub fn page(events: &[(&str, u64, u32)]) -> Vec<u8> {
        let mut content = Vec::new();
        for (path, event, flags) in events {
            content.extend(path.as_bytes());
            content.push(0);
            content.extend(event.to_le_bytes());
            content.extend(flags.to_le_bytes());
            content.extend([0; 8]);
        }
        let mut page = b"2SLD\0\0\0\0".to_vec();
        page.extend((content.len() as u32 + 12).to_le_bytes());
        page.extend(content);
        page
    }

    #[test]
    fn a_cut_page_keeps_its_whole_events() {
        let log = page(&[("a/b", 7, CREATED), ("c", 8, REMOVED)]);
        let first = ("a/b".to_owned(), 7, CREATED);
        assert_eq!(entries(&log), [first.clone(), ("c".to_owned(), 8, REMOVED)]);
        assert_eq!(entries(&log[..log.len() - 1]), [first]);
        assert!(entries(b"4SLD\0\0\0\0\x0c\0\0\0").is_empty());
    }
}
