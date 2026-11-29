//! The harness side of the host services: `sqlite@1` (SQLite over a copy
//! of the fixture database and its `-wal`), `text@1` (BOM or statistical
//! encoding detection, lines split on the encoding's line feed) and
//! `plist@1`. `registry@1` is served by LovelyCarve only.

use std::{collections::HashMap, path::PathBuf};

use rmpv::Value;

use super::{lock, FixtureHost};
use crate::{
    protocol,
    record::SourceRef,
    services::wire::{
        method, DeletedRows, PlistDocument, PlistRead, ServiceFile, ServiceHandle, SqliteOpen,
        SqliteOpened, SqliteQuery, SqliteRows, TextLine, TextLinePage, TextLines, TextOpen,
        TextOpened, MAX_QUERY_ROWS,
    },
    Error, Result,
};

/// What a harness service handle holds.
pub(super) enum Opened {
    Sqlite {
        connection: rusqlite::Connection,
        /// The copy the connection reads.
        _directory: tempfile::TempDir,
    },
    Text {
        lines: Vec<TextLine>,
        next: usize,
        had_errors: bool,
    },
}

#[derive(Default)]
pub(super) struct Services {
    next: u64,
    handles: HashMap<String, Opened>,
}

impl FixtureHost {
    /// The fixture file a service opens, with its source; `None` when the
    /// view has no such file.
    fn service_file(&self, file: &ServiceFile) -> Result<Option<(PathBuf, SourceRef)>> {
        if let Some(file_id) = &file.file_id {
            let (path, info) = lock(&self.files)
                .get(file_id)
                .cloned()
                .ok_or_else(|| Error::new("INVALID_FILE_HANDLE", "unknown file handle"))?;
            return Ok(Some((
                path,
                SourceRef {
                    root: info.root,
                    path: info.root_path,
                    node_id: info.node_id,
                    ..SourceRef::default()
                },
            )));
        }
        let view_path = file
            .path
            .as_deref()
            .ok_or_else(|| Error::invalid_params("a service opens a path or a file"))?;
        let Some(info) = self.open(view_path)? else {
            return Ok(None);
        };
        let path = lock(&self.files)
            .get(&info.file_id)
            .map(|(path, _)| path.clone())
            .ok_or_else(|| Error::new("INVALID_FILE_HANDLE", "unknown file handle"))?;
        Ok(Some((
            path,
            SourceRef {
                root: info.root,
                path: info.root_path,
                node_id: info.node_id,
                ..SourceRef::default()
            },
        )))
    }

    fn handle(&self, opened: Opened) -> String {
        let mut services = lock(&self.services);
        services.next += 1;
        let handle = format!("run-test.s{}", services.next);
        services.handles.insert(handle.clone(), opened);
        handle
    }

    pub(super) fn answer_service(&self, method: &str, params: &[u8]) -> Result<Value> {
        match method {
            method::SQLITE_OPEN => {
                let request: SqliteOpen = protocol::decode(params)?;
                if request.key.is_some() {
                    return Err(Error::new(
                        "UNSUPPORTED",
                        "the test harness opens plaintext databases only",
                    ));
                }
                let Some((path, source)) = self.service_file(&request.file)? else {
                    return Ok(Value::Nil);
                };
                let directory = tempfile::tempdir()?;
                let copy = directory.path().join("database");
                std::fs::copy(&path, &copy)?;
                let wal = PathBuf::from(format!("{}-wal", path.display()));
                let with_wal = wal.is_file();
                if with_wal {
                    std::fs::copy(&wal, directory.path().join("database-wal"))?;
                }
                let connection = rusqlite::Connection::open(&copy).map_err(sql_error)?;
                connection
                    .execute_batch("PRAGMA query_only = ON;")
                    .map_err(sql_error)?;
                let size = std::fs::metadata(&path)?.len();
                let handle = self.handle(Opened::Sqlite {
                    connection,
                    _directory: directory,
                });
                protocol::to_value(&SqliteOpened {
                    handle,
                    encrypted: false,
                    wal: with_wal,
                    size,
                    source,
                })
            }
            method::SQLITE_QUERY => {
                let request: SqliteQuery = protocol::decode(params)?;
                let services = lock(&self.services);
                let Some(Opened::Sqlite { connection, .. }) = services.handles.get(&request.handle)
                else {
                    return Err(Error::invalid_params("unknown database handle"));
                };
                protocol::to_value(&query(connection, &request)?)
            }
            method::SQLITE_DELETED => protocol::to_value(&DeletedRows::default()),
            method::SQLITE_CLOSE | method::TEXT_CLOSE => {
                let request: ServiceHandle = protocol::decode(params)?;
                lock(&self.services).handles.remove(&request.handle);
                Ok(Value::Nil)
            }
            method::TEXT_OPEN => {
                let request: TextOpen = protocol::decode(params)?;
                let Some((path, source)) = self.service_file(&request.file)? else {
                    return Ok(Value::Nil);
                };
                let bytes = std::fs::read(&path)?;
                let (encoding, from_bom) = match request
                    .encoding
                    .as_deref()
                    .and_then(|label| encoding_rs::Encoding::for_label(label.as_bytes()))
                {
                    Some(encoding) => (encoding, false),
                    None => detect(&bytes),
                };
                let (lines, had_errors) = split_lines(&bytes, encoding);
                let handle = self.handle(Opened::Text {
                    lines,
                    next: 0,
                    had_errors,
                });
                protocol::to_value(&TextOpened {
                    handle,
                    encoding: encoding.name().to_owned(),
                    from_bom,
                    size: bytes.len() as u64,
                    source,
                })
            }
            method::TEXT_LINES => {
                let request: TextLines = protocol::decode(params)?;
                let mut services = lock(&self.services);
                let Some(Opened::Text {
                    lines,
                    next,
                    had_errors,
                }) = services.handles.get_mut(&request.handle)
                else {
                    return Err(Error::invalid_params("unknown text handle"));
                };
                let end = (*next + request.limit.max(1) as usize).min(lines.len());
                let page = TextLinePage {
                    lines: lines[*next..end].to_vec(),
                    done: end == lines.len(),
                    had_errors: *had_errors,
                };
                *next = end;
                protocol::to_value(&page)
            }
            method::PLIST_READ => {
                let request: PlistRead = protocol::decode(params)?;
                let Some((path, source)) = self.service_file(&request.file)? else {
                    return Ok(Value::Nil);
                };
                let bytes = std::fs::read(&path)?;
                let parsed = plist::Value::from_reader(std::io::Cursor::new(&bytes))
                    .map_err(|error| Error::new("CORRUPT", error.to_string()))?;
                protocol::to_value(&PlistDocument {
                    value: plist_value(parsed),
                    format: if bytes.starts_with(b"bplist") {
                        "binary"
                    } else {
                        "xml"
                    }
                    .to_owned(),
                    source,
                })
            }
            other => Err(Error::new(
                "METHOD_NOT_FOUND",
                format!("the test harness does not serve {other}"),
            )),
        }
    }
}

fn sql_error(error: rusqlite::Error) -> Error {
    Error::new("SQLITE_ERROR", error.to_string())
}

fn query(connection: &rusqlite::Connection, request: &SqliteQuery) -> Result<SqliteRows> {
    let mut statement = connection.prepare(&request.sql).map_err(sql_error)?;
    if !statement.readonly() {
        return Err(Error::new(
            "READ_ONLY",
            "the service runs read-only statements",
        ));
    }
    let columns: Vec<String> = statement
        .column_names()
        .into_iter()
        .map(str::to_owned)
        .collect();
    let parameters: Vec<rusqlite::types::Value> = request.params.iter().map(sql_param).collect();
    let mut rows = statement
        .query(rusqlite::params_from_iter(parameters))
        .map_err(sql_error)?;
    let limit = request.limit.clamp(1, MAX_QUERY_ROWS);
    let mut page = SqliteRows {
        columns,
        rows: Vec::new(),
        more: false,
    };
    let mut index = 0_u64;
    while let Some(row) = rows.next().map_err(sql_error)? {
        index += 1;
        if index <= request.offset {
            continue;
        }
        if page.rows.len() as u64 == limit {
            page.more = true;
            break;
        }
        let mut values = Vec::with_capacity(page.columns.len());
        for column in 0..page.columns.len() {
            values.push(match row.get_ref(column).map_err(sql_error)? {
                rusqlite::types::ValueRef::Null => Value::Nil,
                rusqlite::types::ValueRef::Integer(number) => Value::from(number),
                rusqlite::types::ValueRef::Real(number) => Value::F64(number),
                rusqlite::types::ValueRef::Text(text) => match std::str::from_utf8(text) {
                    Ok(text) => Value::from(text),
                    Err(_) => Value::Binary(text.to_vec()),
                },
                rusqlite::types::ValueRef::Blob(bytes) => Value::Binary(bytes.to_vec()),
            });
        }
        page.rows.push(values);
    }
    Ok(page)
}

fn sql_param(value: &Value) -> rusqlite::types::Value {
    match value {
        Value::Nil => rusqlite::types::Value::Null,
        Value::Boolean(flag) => rusqlite::types::Value::Integer(i64::from(*flag)),
        Value::Integer(number) => number.as_i64().map_or(
            rusqlite::types::Value::Null,
            rusqlite::types::Value::Integer,
        ),
        Value::F32(number) => rusqlite::types::Value::Real(f64::from(*number)),
        Value::F64(number) => rusqlite::types::Value::Real(*number),
        Value::String(text) => {
            rusqlite::types::Value::Text(text.as_str().unwrap_or_default().to_owned())
        }
        Value::Binary(bytes) => rusqlite::types::Value::Blob(bytes.clone()),
        Value::Array(_) | Value::Map(_) | Value::Ext(..) => rusqlite::types::Value::Null,
    }
}

fn detect(bytes: &[u8]) -> (&'static encoding_rs::Encoding, bool) {
    if let Some((encoding, _)) = encoding_rs::Encoding::for_bom(bytes) {
        return (encoding, true);
    }
    let mut detector = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Allow);
    detector.feed(bytes, true);
    (detector.guess(None, chardetng::Utf8Detection::Allow), false)
}

/// The lines of `bytes` in `encoding`, split on its line feed (`0x0A`, or
/// the `0x000A` code unit of UTF-16), without line endings.
fn split_lines(bytes: &[u8], encoding: &'static encoding_rs::Encoding) -> (Vec<TextLine>, bool) {
    let (unit, newline): (usize, &[u8]) = if encoding == encoding_rs::UTF_16LE {
        (2, b"\n\0")
    } else if encoding == encoding_rs::UTF_16BE {
        (2, b"\0\n")
    } else {
        (1, b"\n")
    };
    let mut start = match encoding_rs::Encoding::for_bom(bytes) {
        Some((_, length)) => length,
        None => 0,
    };
    let mut lines = Vec::new();
    let mut had_errors = false;
    let mut position = start;
    while start < bytes.len() {
        let end = loop {
            if position + unit > bytes.len() {
                break bytes.len();
            }
            if &bytes[position..position + unit] == newline {
                break position;
            }
            position += unit;
        };
        let mut raw = &bytes[start..end];
        let carriage: &[u8] = if unit == 2 {
            if encoding == encoding_rs::UTF_16LE {
                b"\r\0"
            } else {
                b"\0\r"
            }
        } else {
            b"\r"
        };
        if raw.ends_with(carriage) {
            raw = &raw[..raw.len() - carriage.len()];
        }
        let (text, errors) = encoding.decode_without_bom_handling(raw);
        had_errors |= errors;
        lines.push(TextLine {
            number: lines.len() as u64 + 1,
            offset: start as u64,
            text: text.into_owned(),
        });
        start = end + unit;
        position = start;
    }
    (lines, had_errors)
}

fn plist_value(value: plist::Value) -> Value {
    match value {
        plist::Value::Array(items) => Value::Array(items.into_iter().map(plist_value).collect()),
        plist::Value::Dictionary(entries) => Value::Map(
            entries
                .into_iter()
                .map(|(key, item)| (Value::from(key), plist_value(item)))
                .collect(),
        ),
        plist::Value::Boolean(flag) => Value::Boolean(flag),
        plist::Value::Data(bytes) => Value::Binary(bytes),
        plist::Value::Date(date) => Value::from(date.to_xml_format()),
        plist::Value::Real(number) => Value::F64(number),
        plist::Value::Integer(number) => number
            .as_signed()
            .map(Value::from)
            .or_else(|| number.as_unsigned().map(Value::from))
            .unwrap_or(Value::Nil),
        plist::Value::String(text) => Value::from(text),
        plist::Value::Uid(uid) => Value::from(uid.get()),
        _ => Value::Nil,
    }
}
