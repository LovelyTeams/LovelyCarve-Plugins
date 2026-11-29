//! Values of the structured field kinds: [`RecordRef`] (`ref`),
//! [`FileLocation`] (`file`), [`Blob`] (`blob`), [`Geo`] (`geo`) and
//! [`Url`] (`url`).

use rmpv::Value;

use crate::{file::FileRef, record::FieldType, schema::FieldKind};

fn map(pairs: Vec<(&str, Value)>) -> Value {
    Value::Map(
        pairs
            .into_iter()
            .filter(|(_, value)| !value.is_nil())
            .map(|(key, value)| (Value::from(key), value))
            .collect(),
    )
}

/// Another record, named by the values of its key fields; the field's
/// schema names the record type ([`crate::schema::FieldSchema::references`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RecordRef {
    keys: Vec<(String, Value)>,
}

impl RecordRef {
    /// A reference by one key field.
    pub fn key(field: impl Into<String>, value: impl FieldType) -> Self {
        Self::default().and(field, value)
    }

    /// Adds another key field.
    pub fn and(mut self, field: impl Into<String>, value: impl FieldType) -> Self {
        self.keys.push((field.into(), value.to_value()));
        self
    }

    pub fn keys(&self) -> &[(String, Value)] {
        &self.keys
    }

    pub(crate) fn from_pairs(keys: Vec<(String, Value)>) -> Self {
        Self { keys }
    }
}

impl FieldType for RecordRef {
    const KIND: FieldKind = FieldKind::Ref;
    fn to_value(&self) -> Value {
        Value::Map(
            self.keys
                .iter()
                .map(|(key, value)| (Value::from(key.as_str()), value.clone()))
                .collect(),
        )
    }
}

/// A file of the evidence, or a byte range of one: the volume key, the
/// path inside the volume and optionally the offset, length, MIME type and
/// file node. The host shows, plays and exports it from the evidence; the
/// bytes are not copied into the results.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct FileLocation {
    pub root: String,
    pub path: String,
    pub offset: Option<u64>,
    pub length: Option<u64>,
    pub mime: Option<String>,
    pub node: Option<String>,
}

impl FileLocation {
    pub fn new(root: impl Into<String>, path: impl Into<String>) -> Self {
        Self {
            root: root.into(),
            path: path.into(),
            ..Self::default()
        }
    }

    /// The file behind a run handle: its volume, path, node and MIME type.
    /// `None` when the host could not place the file in a volume.
    pub fn of(file: &FileRef) -> Option<Self> {
        Some(Self {
            root: file.root()?.to_owned(),
            path: file.root_path()?.to_owned(),
            offset: None,
            length: None,
            mime: file.mime().map(str::to_owned),
            node: file.info().node_id.clone(),
        })
    }

    /// Narrows the location to `length` bytes at `offset`.
    pub fn range(mut self, offset: u64, length: u64) -> Self {
        self.offset = Some(offset);
        self.length = Some(length);
        self
    }

    pub fn mime(mut self, mime: impl Into<String>) -> Self {
        self.mime = Some(mime.into());
        self
    }
}

impl FieldType for FileLocation {
    const KIND: FieldKind = FieldKind::File;
    fn to_value(&self) -> Value {
        map(vec![
            ("root", Value::from(self.root.as_str())),
            ("path", Value::from(self.path.as_str())),
            ("offset", self.offset.map_or(Value::Nil, Value::from)),
            ("length", self.length.map_or(Value::Nil, Value::from)),
            ("mime", self.mime.as_deref().map_or(Value::Nil, Value::from)),
            ("node", self.node.as_deref().map_or(Value::Nil, Value::from)),
        ])
    }
}

/// Bytes a run uploaded with [`crate::Run::blob`]: decoded media such as a
/// decrypted picture or a voice note kept in a database. The host stores
/// them with the record, marked as decoded by the plugin.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Blob {
    pub(crate) id: String,
    pub(crate) mime: String,
    pub(crate) size: u64,
}

impl Blob {
    pub fn mime(&self) -> &str {
        &self.mime
    }

    pub fn size(&self) -> u64 {
        self.size
    }
}

impl FieldType for Blob {
    const KIND: FieldKind = FieldKind::Blob;
    fn to_value(&self) -> Value {
        map(vec![
            ("blob", Value::from(self.id.as_str())),
            ("mime", Value::from(self.mime.as_str())),
        ])
    }
}

/// A position in degrees, with an optional accuracy in meters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geo {
    pub lat: f64,
    pub lon: f64,
    pub accuracy: Option<f64>,
}

impl Geo {
    pub fn new(lat: f64, lon: f64) -> Self {
        Self {
            lat,
            lon,
            accuracy: None,
        }
    }

    pub fn accuracy(mut self, meters: f64) -> Self {
        self.accuracy = Some(meters);
        self
    }
}

impl FieldType for Geo {
    const KIND: FieldKind = FieldKind::Geo;
    fn to_value(&self) -> Value {
        map(vec![
            ("lat", Value::F64(self.lat)),
            ("lon", Value::F64(self.lon)),
            ("accuracy", self.accuracy.map_or(Value::Nil, Value::F64)),
        ])
    }
}

/// A URL (`https://…`, `file:///…`).
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct Url(pub String);

impl FieldType for Url {
    const KIND: FieldKind = FieldKind::Url;
    fn to_value(&self) -> Value {
        Value::from(self.0.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{validate_value, FieldSchema};

    #[test]
    fn structured_values_validate_against_their_kinds() {
        let check = |kind: FieldKind, value: Value| {
            let mut field = FieldSchema::new("field", "字段", kind);
            if kind == FieldKind::Ref {
                field = field.references("chat.session");
            }
            validate_value(&field, &value)
        };
        assert_eq!(
            check(
                FieldKind::Ref,
                RecordRef::key("id", "s1").and("account", 7_u64).to_value()
            ),
            Ok(())
        );
        assert_eq!(
            check(
                FieldKind::File,
                FileLocation::new("part:2", "DCIM/a.jpg")
                    .range(0, 10)
                    .mime("image/jpeg")
                    .to_value()
            ),
            Ok(())
        );
        let blob = Blob {
            id: "run.b1".to_owned(),
            mime: "audio/amr".to_owned(),
            size: 3,
        };
        assert_eq!(check(FieldKind::Blob, blob.to_value()), Ok(()));
        assert_eq!(
            check(
                FieldKind::Geo,
                Geo::new(31.23, 121.47).accuracy(5.0).to_value()
            ),
            Ok(())
        );
        assert_eq!(
            check(
                FieldKind::Url,
                Url("https://example.com".to_owned()).to_value()
            ),
            Ok(())
        );
        assert!(check(FieldKind::Geo, Geo::new(120.0, 0.0).to_value()).is_err());
    }
}
