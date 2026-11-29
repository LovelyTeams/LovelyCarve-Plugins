//! Reading the records other analyzers emitted.
//!
//! An analyzer declares each record type it reads, with the fields it uses,
//! and the host takes care of the rest: it finds the analyzers that emit
//! the type, runs those that have not run on the target yet before this
//! one, checks the fields against their schemas and pins the published runs
//! when this run starts. [`Run::read`] then serves their records.
//!
//! ```ignore
//! #[derive(Reads)]
//! #[reads(type = "wechat.key")]
//! struct Key {
//!     wxid: String,
//!     key: String,
//! }
//!
//! fn messages(run: &Run) -> Result<()> {
//!     for key in run.read::<Key>()? {
//!         let key = key?;
//!         // open the account's database with key.key …
//!     }
//!     Ok(())
//! }
//!
//! Analyzer::new("messages", messages)
//!     .target("app.wechat")
//!     .reads(Reads::of::<Key>().provided_by("org.lovelycarve.wechat-keys", ">=1.2"))
//!     .emits::<Message>()
//! ```
//!
//! A read sees the records of the run's target and of the targets it was
//! found on (an application's system, the evidence), or with
//! [`Reads::across_evidence`] those of every target. A trait read
//! (`#[reads(trait = "account")]`) sees every record type implementing the
//! trait, its fields named by role. A derived record keeps the upstream
//! record's sources with [`crate::Emit::from_record`].

use std::{
    collections::{BTreeMap, VecDeque},
    marker::PhantomData,
    ops::Deref,
};

use rmpv::Value;

use crate::{
    descriptor::{PluginRequirement, ReadDescriptor, ReadField, ReadScope},
    fields::{FileLocation, Geo, RecordRef, Url},
    protocol::{method, ReadItem, RecordsPage, RecordsRead, MAX_READ_PAGE},
    record::{FieldType, Json, SourceRef, Timestamp},
    schema::FieldKind,
    Error, Result, Run,
};

/// A record type, or a trait, an analyzer reads; `#[derive(Reads)]`
/// implements it.
pub trait ReadRecord: Sized {
    /// The record type (`wechat.key`), or `@` and a trait (`@account`).
    const SOURCE: &'static str;

    /// The fields the type uses, with the kinds the producers must store.
    fn fields() -> Vec<ReadField>;

    fn from_values(values: &mut ReadValues) -> Result<Self>;
}

/// A Rust type a read field converts to.
pub trait ReadValue: Sized {
    const KIND: FieldKind;

    /// Converts a present, non-empty value.
    fn from_value(value: Value) -> std::result::Result<Self, String>;

    /// The value of an empty field: `Some(None)` for `Option<T>`, an error
    /// otherwise.
    fn missing() -> Option<Self> {
        None
    }
}

/// The values of one upstream record, by field id (by role for a trait).
pub struct ReadValues {
    values: BTreeMap<String, Value>,
}

impl ReadValues {
    pub fn new(values: BTreeMap<String, Value>) -> Self {
        Self { values }
    }

    /// Takes field `field`.
    pub fn take<T: ReadValue>(&mut self, field: &str) -> Result<T> {
        match self.values.remove(field) {
            Some(value) if !value.is_nil() => T::from_value(value).map_err(|message| {
                Error::new("INVALID_RECORD", format!("field {field}: {message}"))
            }),
            _ => T::missing().ok_or_else(|| {
                Error::new(
                    "INVALID_RECORD",
                    format!("field {field} is empty; read it as an Option"),
                )
            }),
        }
    }
}

/// How an analyzer reads one record type or trait (see the module docs).
#[derive(Clone, Debug)]
pub struct Reads(ReadDescriptor);

impl Reads {
    pub fn of<T: ReadRecord>() -> Self {
        Self(ReadDescriptor {
            source: T::SOURCE.to_owned(),
            fields: T::fields(),
            optional: false,
            scope: ReadScope::Target,
            provided_by: None,
        })
    }

    /// Runs without the records when no producer is installed or one
    /// fails.
    pub fn optional(mut self) -> Self {
        self.0.optional = true;
        self
    }

    /// Reads the records of every target of the evidence.
    pub fn across_evidence(mut self) -> Self {
        self.0.scope = ReadScope::Evidence;
        self
    }

    /// The package expected to produce the records and the versions that
    /// will do (`>=1.2`); listed in the package's `requires.plugins`.
    pub fn provided_by(mut self, plugin: impl Into<String>, version: impl Into<String>) -> Self {
        self.0.provided_by = Some(PluginRequirement {
            id: plugin.into(),
            version: version.into(),
        });
        self
    }

    pub(crate) fn into_descriptor(self) -> ReadDescriptor {
        self.0
    }
}

/// A record read from an upstream run; dereferences to the read value.
#[derive(Clone, Debug)]
pub struct Upstream<T> {
    value: T,
    id: String,
    run_id: String,
    record_type: String,
    sources: Vec<SourceRef>,
}

impl<T> Upstream<T> {
    pub fn into_value(self) -> T {
        self.value
    }

    /// The record's id in its run.
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn run_id(&self) -> &str {
        &self.run_id
    }

    /// The record type (one of several for a trait read).
    pub fn record_type(&self) -> &str {
        &self.record_type
    }

    pub fn sources(&self) -> &[SourceRef] {
        &self.sources
    }
}

impl<T> Deref for Upstream<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.value
    }
}

/// The records of one read, fetched page by page ([`Run::read`]).
pub struct UpstreamRecords<'a, T> {
    run: &'a Run,
    filters: Vec<(String, Value)>,
    cursor: Option<String>,
    page: VecDeque<ReadItem>,
    started: bool,
    marker: PhantomData<fn() -> T>,
}

impl<'a, T: ReadRecord> UpstreamRecords<'a, T> {
    pub(crate) fn new(run: &'a Run) -> Self {
        Self {
            run,
            filters: Vec::new(),
            cursor: None,
            page: VecDeque::new(),
            started: false,
            marker: PhantomData,
        }
    }

    /// Keeps only the records whose field (role) `field` equals `value`.
    pub fn matching(mut self, field: &str, value: impl FieldType) -> Self {
        self.filters.push((field.to_owned(), value.to_value()));
        self
    }

    fn fetch(&mut self) -> Result<()> {
        let page: RecordsPage = self.run.context().call_typed(
            method::RECORDS_READ,
            &RecordsRead {
                run_id: self.run.id().to_owned(),
                source: T::SOURCE.to_owned(),
                filters: self.filters.clone(),
                cursor: self.cursor.take(),
                limit: MAX_READ_PAGE,
            },
        )?;
        self.started = true;
        self.cursor = page.cursor;
        self.page.extend(page.items);
        Ok(())
    }
}

impl<T: ReadRecord> Iterator for UpstreamRecords<'_, T> {
    type Item = Result<Upstream<T>>;

    fn next(&mut self) -> Option<Self::Item> {
        while self.page.is_empty() {
            if self.started && self.cursor.is_none() {
                return None;
            }
            if let Err(error) = self.fetch() {
                self.cursor = None;
                return Some(Err(error));
            }
        }
        let item = self.page.pop_front()?;
        let mut values = ReadValues::new(item.values);
        Some(T::from_values(&mut values).map(|value| Upstream {
            value,
            id: item.id,
            run_id: item.run_id,
            record_type: item.record_type,
            sources: item.sources,
        }))
    }
}

impl Run {
    /// The records of a declared read ([`crate::Analyzer::reads`]), page by
    /// page, from the upstream runs pinned when this run started.
    pub fn read<T: ReadRecord>(&self) -> Result<UpstreamRecords<'_, T>> {
        if !self.declares_read(T::SOURCE) {
            return Err(Error::new(
                "UNDECLARED_READ",
                format!(
                    "analyzer {} does not declare that it reads {} (Analyzer::reads)",
                    self.analyzer(),
                    T::SOURCE
                ),
            ));
        }
        Ok(UpstreamRecords::new(self))
    }
}

/// Blob metadata of a read `blob` field.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BlobInfo {
    pub mime: String,
    pub size: u64,
    pub sha256: String,
}

fn text(value: Value) -> std::result::Result<String, String> {
    match value {
        Value::String(text) => text
            .into_str()
            .ok_or_else(|| "text is not valid UTF-8".to_owned()),
        _ => Err("expected text".to_owned()),
    }
}

fn pairs(value: Value) -> std::result::Result<Vec<(String, Value)>, String> {
    match value {
        Value::Map(pairs) => pairs
            .into_iter()
            .map(|(key, item)| Ok((text(key)?, item)))
            .collect(),
        _ => Err("expected a map".to_owned()),
    }
}

impl ReadValue for String {
    const KIND: FieldKind = FieldKind::Text;
    fn from_value(value: Value) -> std::result::Result<Self, String> {
        text(value)
    }
}

macro_rules! integer_read {
    ($($ty:ty),*) => {$(
        impl ReadValue for $ty {
            const KIND: FieldKind = FieldKind::Int;
            fn from_value(value: Value) -> std::result::Result<Self, String> {
                let Value::Integer(number) = value else {
                    return Err("expected an integer".to_owned());
                };
                number
                    .as_i64()
                    .and_then(|signed| <$ty>::try_from(signed).ok())
                    .or_else(|| number.as_u64().and_then(|unsigned| <$ty>::try_from(unsigned).ok()))
                    .ok_or_else(|| format!("{number} does not fit {}", stringify!($ty)))
            }
        }
    )*};
}

integer_read!(i32, i64, u32, u64, usize);

impl ReadValue for f64 {
    const KIND: FieldKind = FieldKind::Float;
    fn from_value(value: Value) -> std::result::Result<Self, String> {
        match value {
            Value::F64(number) => Ok(number),
            Value::F32(number) => Ok(f64::from(number)),
            Value::Integer(number) => number
                .as_f64()
                .ok_or_else(|| "expected a number".to_owned()),
            _ => Err("expected a number".to_owned()),
        }
    }
}

impl ReadValue for bool {
    const KIND: FieldKind = FieldKind::Bool;
    fn from_value(value: Value) -> std::result::Result<Self, String> {
        value
            .as_bool()
            .ok_or_else(|| "expected a boolean".to_owned())
    }
}

impl ReadValue for Vec<String> {
    const KIND: FieldKind = FieldKind::List;
    fn from_value(value: Value) -> std::result::Result<Self, String> {
        match value {
            Value::Array(items) => items.into_iter().map(text).collect(),
            _ => Err("expected a list".to_owned()),
        }
    }
}

impl ReadValue for Timestamp {
    const KIND: FieldKind = FieldKind::Timestamp;
    fn from_value(value: Value) -> std::result::Result<Self, String> {
        let text = text(value)?;
        Timestamp::parse(&text).ok_or_else(|| format!("{text:?} is not a timestamp"))
    }
}

impl ReadValue for Json {
    const KIND: FieldKind = FieldKind::Json;
    fn from_value(value: Value) -> std::result::Result<Self, String> {
        Ok(Json(value))
    }
}

impl ReadValue for RecordRef {
    const KIND: FieldKind = FieldKind::Ref;
    fn from_value(value: Value) -> std::result::Result<Self, String> {
        Ok(RecordRef::from_pairs(pairs(value)?))
    }
}

impl ReadValue for FileLocation {
    const KIND: FieldKind = FieldKind::File;
    fn from_value(value: Value) -> std::result::Result<Self, String> {
        let mut location = FileLocation::default();
        for (key, item) in pairs(value)? {
            match key.as_str() {
                "root" => location.root = text(item)?,
                "path" => location.path = text(item)?,
                "offset" => location.offset = item.as_u64(),
                "length" => location.length = item.as_u64(),
                "mime" => location.mime = Some(text(item)?),
                "node" => location.node = Some(text(item)?),
                _ => {}
            }
        }
        Ok(location)
    }
}

impl ReadValue for Geo {
    const KIND: FieldKind = FieldKind::Geo;
    fn from_value(value: Value) -> std::result::Result<Self, String> {
        let mut geo = Geo::new(f64::NAN, f64::NAN);
        for (key, item) in pairs(value)? {
            match key.as_str() {
                "lat" => geo.lat = f64::from_value(item)?,
                "lon" => geo.lon = f64::from_value(item)?,
                "accuracy" if !item.is_nil() => geo.accuracy = Some(f64::from_value(item)?),
                _ => {}
            }
        }
        if geo.lat.is_finite() && geo.lon.is_finite() {
            Ok(geo)
        } else {
            Err("a position needs lat and lon".to_owned())
        }
    }
}

impl ReadValue for Url {
    const KIND: FieldKind = FieldKind::Url;
    fn from_value(value: Value) -> std::result::Result<Self, String> {
        text(value).map(Url)
    }
}

impl ReadValue for BlobInfo {
    const KIND: FieldKind = FieldKind::Blob;
    fn from_value(value: Value) -> std::result::Result<Self, String> {
        let mut info = BlobInfo {
            mime: String::new(),
            size: 0,
            sha256: String::new(),
        };
        for (key, item) in pairs(value)? {
            match key.as_str() {
                "mime" => info.mime = text(item)?,
                "size" => info.size = item.as_u64().unwrap_or_default(),
                "sha256" => info.sha256 = text(item)?,
                _ => {}
            }
        }
        Ok(info)
    }
}

impl<T: ReadValue> ReadValue for Option<T> {
    const KIND: FieldKind = T::KIND;
    fn from_value(value: Value) -> std::result::Result<Self, String> {
        T::from_value(value).map(Some)
    }
    fn missing() -> Option<Self> {
        Some(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Key {
        wxid: String,
        uin: Option<u64>,
    }

    impl ReadRecord for Key {
        const SOURCE: &'static str = "chat.key";
        fn fields() -> Vec<ReadField> {
            vec![
                ReadField {
                    id: "wxid".to_owned(),
                    kind: <String as ReadValue>::KIND,
                },
                ReadField {
                    id: "uin".to_owned(),
                    kind: <Option<u64> as ReadValue>::KIND,
                },
            ]
        }
        fn from_values(values: &mut ReadValues) -> Result<Self> {
            Ok(Self {
                wxid: values.take("wxid")?,
                uin: values.take("uin")?,
            })
        }
    }

    #[test]
    fn read_values_convert_and_report_empty_fields() {
        let mut values = ReadValues::new(BTreeMap::from([
            ("wxid".to_owned(), Value::from("wxid_a")),
            ("uin".to_owned(), Value::Nil),
        ]));
        let key = Key::from_values(&mut values).expect("key");
        assert_eq!((key.wxid.as_str(), key.uin), ("wxid_a", None));

        let mut empty = ReadValues::new(BTreeMap::new());
        let error = Key::from_values(&mut empty).err().expect("missing wxid");
        assert!(error.message.contains("wxid"));

        let reads = Reads::of::<Key>()
            .optional()
            .provided_by("org.example.keys", ">=1.2")
            .into_descriptor();
        assert_eq!(reads.source, "chat.key");
        assert!(reads.optional);
        assert_eq!(reads.field_kind("uin"), Some(FieldKind::Int));
    }
}
