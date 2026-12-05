//! Methods and payloads of the host services (`sqlite@1`, `text@1`,
//! `plist@1`, `registry@1`). A service opens a file of the run, by a path
//! of its view or by a file handle; what it opens joins the run's inputs,
//! and the bytes it had to read from bad sectors are kept with the run.
//! Handles belong to the run and end with it.

use rmpv::Value;
use serde::{Deserialize, Serialize};

use crate::record::SourceRef;

/// Method names.
pub mod method {
    pub const SQLITE_OPEN: &str = "sqlite.open";
    pub const SQLITE_QUERY: &str = "sqlite.query";
    pub const SQLITE_DELETED: &str = "sqlite.deleted";
    pub const SQLITE_CLOSE: &str = "sqlite.close";
    pub const TEXT_OPEN: &str = "text.open";
    pub const TEXT_LINES: &str = "text.lines";
    pub const TEXT_CLOSE: &str = "text.close";
    pub const PLIST_READ: &str = "plist.read";
    pub const REGISTRY_OPEN: &str = "registry.open";
    pub const REGISTRY_KEY: &str = "registry.key";
    pub const REGISTRY_CLOSE: &str = "registry.close";
}

/// The service of a method (`sqlite.query` → `sqlite@1`).
pub fn service_of(method: &str) -> Option<&'static str> {
    match method.split('.').next()? {
        "sqlite" => Some("sqlite@1"),
        "text" => Some("text@1"),
        "plist" => Some("plist@1"),
        "registry" => Some("registry@1"),
        _ => None,
    }
}

/// Rows one `sqlite.query` page returns at most.
pub const MAX_QUERY_ROWS: u64 = 1000;
/// Lines one `text.lines` page returns at most.
pub const MAX_TEXT_LINES: u64 = 1000;

/// The file a service opens: `path` in view `view_id`, or `file_id`. The
/// host finds the run by either id (both start with the run id).
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct ServiceFile {
    #[serde(default)]
    pub view_id: Option<String>,
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub file_id: Option<String>,
}

/// SQLCipher key material for `sqlite.open` (an upstream analyzer's
/// recovered key, passed on as a record).
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct SqliteKey {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub passphrase: Option<String>,
    /// A raw key (and salt) in hex.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub raw_key: Option<String>,
    /// SQLCipher major version (1–4) whose defaults apply.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compatibility: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page_size: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kdf_iter: Option<u32>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct SqliteOpen {
    pub file: ServiceFile,
    #[serde(default)]
    pub key: Option<SqliteKey>,
}

/// An opened database. `None` replies mean the path does not exist.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct SqliteOpened {
    pub handle: String,
    /// Decrypted with the key given.
    pub encrypted: bool,
    /// Its `-wal` was read with it.
    pub wal: bool,
    pub size: u64,
    /// The database file, as a record source.
    pub source: SourceRef,
}

/// `sqlite.query`: a read-only statement and its parameters. Rows from
/// `offset` on; a page ends at [`MAX_QUERY_ROWS`] or a byte budget.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct SqliteQuery {
    pub handle: String,
    pub sql: String,
    #[serde(default)]
    pub params: Vec<Value>,
    #[serde(default)]
    pub offset: u64,
    pub limit: u64,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct SqliteRows {
    pub columns: Vec<String>,
    /// Values: nil, integers, reals, text and binaries.
    pub rows: Vec<Vec<Value>>,
    /// More rows follow from `offset + rows.len()`.
    pub more: bool,
}

/// `sqlite.deleted`: rows recovered from free space, the WAL or the
/// rollback journal, optionally only those tied to `table`.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct SqliteDeleted {
    pub handle: String,
    #[serde(default)]
    pub table: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct DeletedRows {
    pub rows: Vec<DeletedRow>,
    /// Rows beyond the recovery limit that were not returned.
    pub omitted: u64,
}

/// One recovered row. Text may be shortened; a blob is `{size}`.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct DeletedRow {
    #[serde(default)]
    pub table: Option<String>,
    /// `freelist_page`, `in_page`, `wal_frame`, `journal_deleted`, …
    pub origin: String,
    #[serde(default)]
    pub page: Option<u32>,
    #[serde(default)]
    pub offset: Option<u64>,
    pub values: Vec<Value>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct ServiceHandle {
    pub handle: String,
}

/// `text.open`: decodes a text file, its encoding detected (a byte order
/// mark, else statistics) unless `encoding` names one.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct TextOpen {
    pub file: ServiceFile,
    #[serde(default)]
    pub encoding: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct TextOpened {
    pub handle: String,
    /// The WHATWG name of the encoding (`UTF-8`, `GBK`, `Big5`, …).
    pub encoding: String,
    pub from_bom: bool,
    pub size: u64,
    pub source: SourceRef,
}

/// `text.lines`: the next lines of an opened text, in order.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct TextLines {
    pub handle: String,
    pub limit: u64,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct TextLinePage {
    pub lines: Vec<TextLine>,
    /// The end of the file was reached.
    pub done: bool,
    /// Bytes the encoding cannot map were replaced (U+FFFD).
    pub had_errors: bool,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct TextLine {
    /// 1-based.
    pub number: u64,
    /// Byte offset of the line in the file.
    pub offset: u64,
    /// Without its line ending.
    pub text: String,
}

/// `plist.read`: an XML or binary property list.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct PlistRead {
    pub file: ServiceFile,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct PlistDocument {
    /// Dictionaries are maps, dates RFC 3339 text, data binaries, UIDs
    /// `{"CF$UID": n}` ([`crate::plist`]).
    pub value: Value,
    /// `xml` or `binary`.
    pub format: String,
    pub source: SourceRef,
}

/// `registry.open`: a registry hive (transaction logs beside it are
/// replayed when it was not flushed cleanly).
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct RegistryOpen {
    pub file: ServiceFile,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct RegistryOpened {
    pub handle: String,
    /// The root key's name.
    pub root: String,
    pub source: SourceRef,
}

/// `registry.key`: a key by its path below the root (`\`-separated,
/// case-insensitive; `""` is the root).
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct RegistryKeyRequest {
    pub handle: String,
    pub path: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct RegistryKey {
    pub name: String,
    #[serde(default)]
    pub last_written: Option<String>,
    pub subkeys: Vec<String>,
    pub values: Vec<RegistryValue>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct RegistryValue {
    /// Empty for the key's default value.
    pub name: String,
    /// `REG_SZ`, `REG_DWORD`, `REG_BINARY`, …
    pub kind: String,
    #[serde(default)]
    pub deleted: bool,
    /// Text, a list of text, an integer, a binary, or nil.
    pub data: Value,
}
