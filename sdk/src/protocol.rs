//! Method names and payloads, shared by the SDK, `lc-plugin-host` and
//! LovelyCarve. Payloads are MessagePack maps with these field names
//! (`rmp_serde::to_vec_named`); unknown fields are ignored, so a later
//! revision can add optional fields without breaking either side.
//!
//! Host → plugin: `run.start`, `plugin.shutdown`, and the frozen `fs.*`
//! filesystem methods. Plugin → host: `run.*` (records, warnings,
//! progress), `file.*` (read-only file handles), `view.*` (path access to a
//! system or evidence view) and the frozen `source.*` methods.

use std::collections::BTreeMap;

use rmpv::Value;
use serde::{Deserialize, Serialize};

use crate::descriptor::Descriptor;
use crate::record::{Severity, SourceRef};

pub use crate::wire::PROTOCOL_VERSION;

/// Method names.
pub mod method {
    pub const HELLO: &str = "plugin.hello";
    pub const SHUTDOWN: &str = "plugin.shutdown";
    pub const RUN_START: &str = "run.start";
    pub const RUN_EMIT: &str = "run.emit";
    pub const RUN_WARN: &str = "run.warn";
    pub const RUN_PROGRESS: &str = "run.progress";
    pub const RUN_BLOB: &str = "run.blob";
    pub const FILE_READ: &str = "file.read";
    pub const FILE_READV: &str = "file.readv";
    pub const FILE_MATERIALIZE: &str = "file.materialize";
    pub const FILE_RELEASE: &str = "file.release";
    pub const VIEW_STAT: &str = "view.stat";
    pub const VIEW_LIST: &str = "view.list";
    pub const VIEW_OPEN: &str = "view.open";
    pub const VIEW_FIND: &str = "view.find";
    pub const RECORDS_READ: &str = "records.read";
}

/// Largest byte count one `file.read` returns.
pub const MAX_READ: u64 = 4 * 1024 * 1024;
/// Most ranges of one `file.readv`.
pub const MAX_READV_RANGES: usize = 64;
/// Most bytes of one `file.readv` (leaves room for framing in 8 MiB).
pub const MAX_READV_BYTES: u64 = 8 * 1024 * 1024 - 4096;
/// Most nodes of one `view.list` page.
pub const MAX_LIST_PAGE: u64 = 512;
/// Most records of one `run.emit` batch.
pub const MAX_BATCH_RECORDS: usize = 4096;
/// Most bytes of one `run.blob` chunk.
pub const MAX_BLOB_CHUNK: usize = 4 * 1024 * 1024;
/// Most records of one `records.read` page.
pub const MAX_READ_PAGE: u64 = 1000;

/// `plugin.hello`: the library's own descriptor, from its code. The host
/// refuses a library whose descriptor hash differs from its package's
/// `plugin.json`.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Hello {
    pub protocol: u16,
    pub descriptor: Descriptor,
}

/// The host's answer to `plugin.hello`.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct HostHello {
    pub protocol: u16,
    pub host: String,
    pub version: String,
}

/// `run.start`: run one analyzer to completion. The reply is [`RunFinish`].
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct RunStart {
    pub run_id: String,
    pub analyzer: String,
    /// What the run analyzes.
    pub target: TargetInfo,
    /// The view the target is read through: the system's view for a system
    /// and for a target found on one, the evidence view for the evidence and
    /// for a target found there; none for a file run.
    #[serde(default)]
    pub view: Option<ViewInfo>,
    /// Files the host resolved for the run: the selected file of a `file`
    /// run, or the matches of the analyzer's declared inputs (under the
    /// target's `root`).
    #[serde(default)]
    pub inputs: Vec<FileInfo>,
    #[serde(default)]
    pub options: BTreeMap<String, Value>,
    /// Evidence profile facts known before the run (`timezone`, …).
    #[serde(default)]
    pub profile: BTreeMap<String, Value>,
    /// UI locale (`zh-CN`, `en`) for text the analyzer writes itself.
    #[serde(default)]
    pub locale: String,
}

/// What a run analyzes.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct TargetInfo {
    /// `os.linux`, `app.chrome`, `evidence` or `file`.
    pub kind: String,
    /// Stable within the evidence: `linux@part:2` for a system,
    /// `app.chrome@part:3/Users/alice/…/Default` for a target a detector
    /// found, the node id of a file; empty for the evidence.
    pub id: String,
    pub label: String,
    /// The target this one was found on (a found target's system).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    /// The target's directory in the view; empty for the view root.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub root: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct ViewInfo {
    pub view_id: String,
    pub label: String,
    #[serde(default)]
    pub system: Option<SystemInfo>,
    /// How the view's top-level paths map to volumes.
    #[serde(default)]
    pub mounts: Vec<MountInfo>,
}

/// A detected operating-system installation.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct SystemInfo {
    /// Stable id inside the evidence (`linux@part:2`).
    pub id: String,
    /// `linux`, `windows`, `macos`, `esxi`, `mikrotik`, `openwrt`, `dingtalk`.
    pub family: String,
    pub product: String,
    #[serde(default)]
    pub version: Option<String>,
    /// Volume key of the root (system) volume.
    pub root: String,
}

/// One mount of a view: `path` (`""` for the root, `home`, `C:`) shows
/// volume `root`.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct MountInfo {
    pub path: String,
    pub root: String,
    /// Where the mapping came from: `root`, `fstab`, `drive_letter`, `volume`.
    pub source: String,
}

/// A read-only file handle issued for one run.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct FileInfo {
    pub file_id: String,
    pub name: String,
    pub size: u64,
    #[serde(default)]
    pub mime: Option<String>,
    /// Path inside the run's view (for files opened through one).
    #[serde(default)]
    pub view_path: Option<String>,
    /// Volume key the file lives on.
    #[serde(default)]
    pub root: Option<String>,
    /// Path inside that volume.
    #[serde(default)]
    pub root_path: Option<String>,
    #[serde(default)]
    pub node_id: Option<String>,
    #[serde(default)]
    pub deleted: bool,
    #[serde(default)]
    pub timestamps: Timestamps,
}

/// File system timestamps (RFC 3339) as the file system records them.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
pub struct Timestamps {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accessed: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub created: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changed: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub birth: Option<String>,
}

/// The reply to `run.start`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct RunFinish {
    #[serde(default)]
    pub summary: Option<String>,
}

/// `run.emit`: one batch of records, answered with [`EmitAck`] once the
/// host stored it (the batch is the plugin's backpressure).
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct EmitBatch {
    pub run_id: String,
    pub records: Vec<WireRecord>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct WireRecord {
    #[serde(rename = "type")]
    pub record_type: String,
    /// Values in schema field order.
    pub values: Vec<Value>,
    /// Overrides the schema's title.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub severity: Option<Severity>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<SourceRef>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct EmitAck {
    pub accepted: u64,
}

/// `run.blob`: one chunk of bytes a record will carry in a `blob` field.
/// The first chunk (no `blob_id`) declares the MIME type and the total
/// size; the host refuses a value over [`crate::schema::MAX_BLOB_BYTES`] or
/// past the run's budget before any bytes travel. Chunks arrive in order;
/// the value is complete when `offset + data.len() == size`.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct BlobPut {
    pub run_id: String,
    #[serde(default)]
    pub blob_id: Option<String>,
    pub mime: String,
    pub size: u64,
    pub offset: u64,
    pub data: ByteData,
}

/// The reply to `run.blob`: the value's id, or why the host refused it
/// (the host also keeps a run warning).
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct BlobAck {
    #[serde(default)]
    pub blob_id: Option<String>,
    #[serde(default)]
    pub refused: Option<String>,
}

/// `records.read`: one page of the records a declared read sees, from the
/// upstream runs the host pinned when the run started. Fails with
/// `SOURCE_CHANGED` once one of them is replaced.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct RecordsRead {
    pub run_id: String,
    /// The read's `type`: a record type or `@trait`.
    pub source: String,
    /// Field (role) equality filters, all of which must hold.
    #[serde(default)]
    pub filters: Vec<(String, Value)>,
    #[serde(default)]
    pub cursor: Option<String>,
    pub limit: u64,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
pub struct RecordsPage {
    pub items: Vec<ReadItem>,
    /// Continues the read; none after the last page.
    #[serde(default)]
    pub cursor: Option<String>,
}

/// One upstream record: the declared fields (for a trait read, its roles)
/// and the record's sources.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct ReadItem {
    pub id: String,
    pub run_id: String,
    #[serde(rename = "type")]
    pub record_type: String,
    pub values: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<SourceRef>,
}

/// Bytes encoded as a MessagePack binary.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ByteData(pub Vec<u8>);

impl Serialize for ByteData {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bytes(&self.0)
    }
}

impl<'de> Deserialize<'de> for ByteData {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct BytesVisitor;
        impl<'de> serde::de::Visitor<'de> for BytesVisitor {
            type Value = ByteData;
            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("bytes")
            }
            fn visit_bytes<E: serde::de::Error>(self, bytes: &[u8]) -> Result<ByteData, E> {
                Ok(ByteData(bytes.to_vec()))
            }
            fn visit_byte_buf<E: serde::de::Error>(self, bytes: Vec<u8>) -> Result<ByteData, E> {
                Ok(ByteData(bytes))
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut items: A,
            ) -> Result<ByteData, A::Error> {
                let mut bytes = Vec::new();
                while let Some(byte) = items.next_element::<u8>()? {
                    bytes.push(byte);
                }
                Ok(ByteData(bytes))
            }
        }
        deserializer.deserialize_byte_buf(BytesVisitor)
    }
}

/// `run.warn`: something the run could not do, kept with its results.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct RunWarn {
    pub run_id: String,
    pub code: String,
    pub message: String,
    /// The input the warning is about.
    #[serde(default)]
    pub file_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct RunProgress {
    pub run_id: String,
    pub current: u64,
    #[serde(default)]
    pub total: Option<u64>,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct FileRead {
    pub file_id: String,
    pub offset: u64,
    pub length: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct FileReadv {
    pub file_id: String,
    /// `[offset, length]` pairs.
    pub ranges: Vec<(u64, u64)>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct FileHandleId {
    pub file_id: String,
}

/// A host-owned temporary copy of a file (`file.materialize`).
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Lease {
    pub lease_id: String,
    pub path: String,
    pub size: u64,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct LeaseId {
    pub lease_id: String,
}

/// `view.stat` / `view.open`: a path inside a view.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct ViewPath {
    pub view_id: String,
    pub path: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct ViewList {
    pub view_id: String,
    pub path: String,
    pub skip: u64,
    pub limit: u64,
}

/// A directory entry or path lookup result.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct NodeInfo {
    pub name: String,
    /// `file`, `dir`, `link` or `other`.
    pub kind: String,
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub deleted: bool,
    #[serde(default)]
    pub link_target: Option<String>,
    #[serde(default)]
    pub timestamps: Timestamps,
    /// Where `view.stat` found the node; entries of `view.list` carry none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub address: Option<NodeAddress>,
}

/// The place of a node in the evidence, whichever path shows it.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct NodeAddress {
    /// Volume key.
    pub root: String,
    /// Path inside that volume.
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct NodePage {
    pub nodes: Vec<NodeInfo>,
    pub total: u64,
}

/// `view.find`: paths matching glob patterns (`**` crosses directories,
/// `*` and `?` stay inside one name; ASCII case-insensitive).
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct ViewFind {
    pub view_id: String,
    pub patterns: Vec<String>,
    #[serde(default)]
    pub cursor: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct FindPage {
    pub paths: Vec<String>,
    pub visited: u64,
    #[serde(default)]
    pub cursor: Option<String>,
}

/// Encodes a payload as a named MessagePack map.
pub fn encode<T: Serialize>(payload: &T) -> crate::Result<Vec<u8>> {
    rmp_serde::to_vec_named(payload)
        .map_err(|error| crate::Error::plugin(format!("MessagePack encoding failed: {error}")))
}

/// Decodes a payload.
pub fn decode<T: for<'de> Deserialize<'de>>(bytes: &[u8]) -> crate::Result<T> {
    rmp_serde::from_slice(bytes)
        .map_err(|error| crate::Error::invalid_params(format!("invalid payload: {error}")))
}

/// Converts a payload to a MessagePack value (frames carry values). Goes
/// through the named encoding: `rmpv::ext::to_value` writes structs as
/// positional arrays, which skipped optional fields would shift.
pub fn to_value<T: Serialize>(payload: &T) -> crate::Result<Value> {
    let bytes = encode(payload)?;
    rmpv::decode::read_value(&mut bytes.as_slice())
        .map_err(|error| crate::Error::plugin(format!("MessagePack encoding failed: {error}")))
}

/// Reads a payload from a MessagePack value, through the same decoder as
/// [`decode`] (`rmpv::ext::from_value` does not accept unit enum variants
/// written as names).
pub fn from_value<T: for<'de> Deserialize<'de>>(value: Value) -> crate::Result<T> {
    decode(&crate::value::encode(&value)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payloads_round_trip_through_bytes_and_values() {
        let start = RunStart {
            run_id: "run-1".to_owned(),
            analyzer: "history".to_owned(),
            target: TargetInfo {
                kind: "app.chrome".to_owned(),
                id: "app.chrome@part:0/home/kali/.config/google-chrome/Default".to_owned(),
                label: "Chrome kali/Default".to_owned(),
                parent: Some("linux@part:0".to_owned()),
                root: "home/kali/.config/google-chrome/Default".to_owned(),
            },
            view: Some(ViewInfo {
                view_id: "view-1".to_owned(),
                label: "Kali".to_owned(),
                system: Some(SystemInfo {
                    id: "linux@part:0".to_owned(),
                    family: "linux".to_owned(),
                    product: "Kali GNU/Linux".to_owned(),
                    version: Some("2024.1".to_owned()),
                    root: "part:0".to_owned(),
                }),
                mounts: vec![MountInfo {
                    path: String::new(),
                    root: "part:0".to_owned(),
                    source: "root".to_owned(),
                }],
            }),
            inputs: Vec::new(),
            options: BTreeMap::from([(
                "items".to_owned(),
                Value::Array(vec![Value::from("users")]),
            )]),
            profile: BTreeMap::new(),
            locale: "zh-CN".to_owned(),
        };
        let bytes = encode(&start).expect("encode");
        assert_eq!(decode::<RunStart>(&bytes).expect("decode"), start);
        let value = to_value(&start).expect("value");
        assert_eq!(from_value::<RunStart>(value).expect("from value"), start);
        let files = RunStart {
            target: TargetInfo {
                kind: "file".to_owned(),
                id: "ntfs:part:0:42".to_owned(),
                label: "mail.eml".to_owned(),
                parent: None,
                root: String::new(),
            },
            view: None,
            ..start
        };
        let bytes = encode(&files).expect("files");
        assert_eq!(decode::<RunStart>(&bytes).expect("files"), files);
    }

    #[test]
    fn missing_optional_fields_default() {
        let value = rmpv::Value::Map(vec![
            (Value::from("file_id"), Value::from("f1")),
            (Value::from("name"), Value::from("a.bin")),
            (Value::from("size"), Value::from(3_u64)),
            (Value::from("future_field"), Value::from(true)),
        ]);
        let info: FileInfo = from_value(value).expect("file info");
        assert_eq!(info.root, None);
        assert_eq!(info.timestamps, Timestamps::default());
    }
}
