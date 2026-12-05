//! Declarative analyzers: the rule a package without a library declares
//! for each analyzer, which the shared executor applies to the analyzer's
//! input files ([`crate::declarative`]). Such an analyzer has exactly one
//! engine and emits one record type; the engine reads the files the
//! analyzer's `inputs` resolve to.
//!
//! - `sqlite`: a read-only query over each input database (`sqlite@1`);
//!   every row is a record, its columns mapped to fields.
//! - `lines`: every line of each input text (`text@1`) that matches a
//!   regular expression is a record, its groups mapped to fields.
//! - `keyvalue`: `key=value` text, one record per file, or ini text, one
//!   record per section; keys mapped to fields.
//!
//! A field the rule does not list takes the column, named group or key of
//! its own id.

use std::collections::BTreeMap;

use regex::Regex;
use serde::{Deserialize, Serialize};

use super::{AnalyzerDescriptor, Descriptor};
use crate::record::PROFILE_FACT;
use crate::schema::{FieldKind, RecordSchema};

/// Most field rules one engine declares.
pub const MAX_RULE_FIELDS: usize = 128;
/// Longest query or regular expression.
pub const MAX_RULE_TEXT: usize = 16 * 1024;
/// Longest default text of a field rule.
pub const MAX_DEFAULT_TEXT: usize = 1024;
/// The `from` of an ini field that takes the section's name.
pub const SECTION: &str = "@section";

/// A number read as a time, in UTC.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TimeConversion {
    /// Seconds since 1970-01-01.
    Unix,
    /// Milliseconds since 1970-01-01.
    UnixMs,
    /// Microseconds since 1970-01-01.
    UnixUs,
    /// Nanoseconds since 1970-01-01.
    UnixNs,
    /// Microseconds since 1601-01-01 (Chrome, WebKit).
    Webkit,
    /// 100-nanosecond intervals since 1601-01-01 (Windows FILETIME).
    Filetime,
    /// Seconds since 2001-01-01 (Apple Cocoa, Core Data).
    MacAbsolute,
    /// Nanoseconds since 2001-01-01 (Apple Messages).
    MacAbsoluteNs,
}

/// How one field takes its value from what the engine read.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FieldRule {
    /// The query column, the group (`1`, or a group name) or the key the
    /// value comes from; the field's id when empty. An ini rule takes the
    /// section's name with [`SECTION`].
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub from: String,
    /// Reads a number as a time (timestamp fields only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub convert: Option<TimeConversion>,
    /// Collapses runs of whitespace into one space and trims the ends.
    #[serde(default, skip_serializing_if = "is_false")]
    pub collapse: bool,
    /// Keeps at most this many characters, the last one an ellipsis.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<u32>,
    /// The text that stands for a missing or blank value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
}

/// `sqlite`: one query per input database.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct SqliteRule {
    pub query: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fields: BTreeMap<String, FieldRule>,
}

/// Where a `lines` record says it was read.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LineSource {
    /// The file, with the line number as the note.
    #[default]
    Line,
    /// The file alone.
    File,
}

impl LineSource {
    fn is_line(&self) -> bool {
        *self == Self::Line
    }
}

/// `lines`: one record per matching line.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LinesRule {
    /// The regular expression a line must match (anywhere in the line;
    /// anchor it with `^` / `$`).
    pub pattern: String,
    /// Lines matching it are skipped (comments).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skip: Option<String>,
    /// The text encoding (`utf-8`, `gbk`, …); detected when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encoding: Option<String>,
    #[serde(default, skip_serializing_if = "LineSource::is_line")]
    pub source: LineSource,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fields: BTreeMap<String, FieldRule>,
}

/// The layout a `keyvalue` rule reads.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum KeyValueFormat {
    /// `key=value` lines; the file is one record.
    #[default]
    Keyvalue,
    /// `[section]` headers; every section is one record.
    Ini,
}

impl KeyValueFormat {
    fn is_keyvalue(&self) -> bool {
        *self == Self::Keyvalue
    }
}

/// `keyvalue`: keys of `key=value` or ini text.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct KeyValueRule {
    #[serde(default, skip_serializing_if = "KeyValueFormat::is_keyvalue")]
    pub format: KeyValueFormat,
    /// Between a key and its value; `=` when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub separator: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encoding: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub fields: BTreeMap<String, FieldRule>,
}

/// An analyzer's engine, borrowed from its descriptor.
#[derive(Clone, Copy, Debug)]
pub enum Engine<'a> {
    Sqlite(&'a SqliteRule),
    Lines(&'a LinesRule),
    KeyValue(&'a KeyValueRule),
}

impl Engine<'_> {
    pub fn name(&self) -> &'static str {
        match self {
            Self::Sqlite(_) => "sqlite",
            Self::Lines(_) => "lines",
            Self::KeyValue(_) => "keyvalue",
        }
    }

    /// The host service the engine reads through.
    pub fn service(&self) -> &'static str {
        match self {
            Self::Sqlite(_) => "sqlite@1",
            Self::Lines(_) | Self::KeyValue(_) => "text@1",
        }
    }

    pub fn fields(&self) -> &BTreeMap<String, FieldRule> {
        match self {
            Self::Sqlite(rule) => &rule.fields,
            Self::Lines(rule) => &rule.fields,
            Self::KeyValue(rule) => &rule.fields,
        }
    }
}

impl AnalyzerDescriptor {
    /// The analyzer's engine; `None` for an analyzer of a library.
    pub fn engine(&self) -> Option<Engine<'_>> {
        self.sqlite
            .as_ref()
            .map(Engine::Sqlite)
            .or_else(|| self.lines.as_ref().map(Engine::Lines))
            .or_else(|| self.keyvalue.as_ref().map(Engine::KeyValue))
    }

    /// The one record type a declarative analyzer emits.
    pub fn engine_record_type(&self) -> Option<&str> {
        self.emits
            .iter()
            .map(String::as_str)
            .find(|record_type| *record_type != PROFILE_FACT)
    }
}

impl Descriptor {
    /// A package without a library: every analyzer has an engine that the
    /// shared executor runs.
    pub fn is_declarative(&self) -> bool {
        self.analyzers
            .iter()
            .any(|analyzer| analyzer.engine().is_some())
    }

    /// Checks the engines: a declarative package has no library code at
    /// all, and every engine fits the record type its analyzer emits.
    pub(super) fn validate_engines(&self) -> Result<(), String> {
        if !self.is_declarative() {
            return Ok(());
        }
        if !self.library.is_empty() {
            return Err("a declarative package has no library".to_owned());
        }
        for analyzer in &self.analyzers {
            validate_analyzer(self, analyzer)
                .map_err(|message| format!("analyzer {}: {message}", analyzer.id))?;
        }
        Ok(())
    }
}

fn validate_analyzer(descriptor: &Descriptor, analyzer: &AnalyzerDescriptor) -> Result<(), String> {
    let engines = [
        analyzer.sqlite.is_some(),
        analyzer.lines.is_some(),
        analyzer.keyvalue.is_some(),
    ];
    let Some(engine) = analyzer.engine() else {
        return Err("every analyzer of a declarative package has an engine".to_owned());
    };
    if engines.iter().filter(|present| **present).count() > 1 {
        return Err("an analyzer has one engine".to_owned());
    }
    if analyzer.target == "file" {
        return Err(
            "a declarative analyzer runs on a system, a found target or the evidence".to_owned(),
        );
    }
    if analyzer.inputs.is_empty() {
        return Err(format!("the {} engine reads no file", engine.name()));
    }
    if !analyzer.provides.is_empty() || !analyzer.reads.is_empty() || !analyzer.options.is_empty() {
        return Err(
            "a declarative analyzer provides no facts, reads no records and has no options"
                .to_owned(),
        );
    }
    let mut emitted = analyzer.emits.iter().filter(|kind| *kind != PROFILE_FACT);
    let (Some(record_type), None) = (emitted.next(), emitted.next()) else {
        return Err("a declarative analyzer emits exactly one record type".to_owned());
    };
    let schema = descriptor
        .record(record_type)
        .ok_or_else(|| format!("record type {record_type} is not described"))?;
    if !descriptor
        .requires
        .services
        .iter()
        .any(|service| service == engine.service())
    {
        return Err(format!(
            "the {} engine needs {} in requires.services",
            engine.name(),
            engine.service()
        ));
    }
    validate_fields(schema, engine)?;
    match engine {
        Engine::Sqlite(rule) => {
            if rule.query.trim().is_empty() || rule.query.len() > MAX_RULE_TEXT {
                return Err(format!("query must be 1..={MAX_RULE_TEXT} bytes"));
            }
        }
        Engine::Lines(rule) => {
            let pattern = compile(&rule.pattern, "pattern")?;
            if let Some(skip) = &rule.skip {
                compile(skip, "skip")?;
            }
            for (field, rule) in &rule.fields {
                if rule.from.is_empty() {
                    continue;
                }
                let known = match rule.from.parse::<usize>() {
                    Ok(index) => index < pattern.captures_len(),
                    Err(_) => pattern
                        .capture_names()
                        .flatten()
                        .any(|name| name == rule.from),
                };
                if !known {
                    return Err(format!(
                        "field {field} takes group {}, which the pattern does not have",
                        rule.from
                    ));
                }
            }
        }
        Engine::KeyValue(rule) => {
            if rule
                .separator
                .as_ref()
                .is_some_and(|separator| separator.is_empty() || separator.contains('\n'))
            {
                return Err("separator must be non-empty text on one line".to_owned());
            }
            if rule.format == KeyValueFormat::Keyvalue
                && rule.fields.values().any(|field| field.from == SECTION)
            {
                return Err(format!("{SECTION} names an ini section"));
            }
        }
    }
    Ok(())
}

/// The kinds an engine fills: scalars and text.
pub fn engine_fills(kind: FieldKind) -> bool {
    matches!(
        kind,
        FieldKind::Text
            | FieldKind::Int
            | FieldKind::Float
            | FieldKind::Bool
            | FieldKind::Timestamp
            | FieldKind::Size
            | FieldKind::Duration
            | FieldKind::Path
            | FieldKind::Hash
            | FieldKind::Ip
            | FieldKind::Enum
            | FieldKind::Url
    )
}

fn validate_fields(schema: &RecordSchema, engine: Engine<'_>) -> Result<(), String> {
    if let Some(field) = schema.fields.iter().find(|field| !engine_fills(field.kind)) {
        return Err(format!(
            "field {} of {} is a {:?} field, which no engine fills",
            field.id, schema.record_type, field.kind
        ));
    }
    let rules = engine.fields();
    if rules.len() > MAX_RULE_FIELDS {
        return Err(format!("an engine maps at most {MAX_RULE_FIELDS} fields"));
    }
    for (id, rule) in rules {
        let field = schema
            .fields
            .iter()
            .find(|field| field.id == *id)
            .ok_or_else(|| format!("{} has no field {id}", schema.record_type))?;
        if rule.convert.is_some() && field.kind != FieldKind::Timestamp {
            return Err(format!("field {id} converts a time but is not a timestamp"));
        }
        if rule.max == Some(0) {
            return Err(format!("field {id} keeps at least one character"));
        }
        if rule
            .default
            .as_ref()
            .is_some_and(|default| default.len() > MAX_DEFAULT_TEXT)
        {
            return Err(format!(
                "the default of {id} is longer than {MAX_DEFAULT_TEXT} bytes"
            ));
        }
    }
    Ok(())
}

/// A rule's regular expression, size-limited.
pub fn compile(pattern: &str, what: &str) -> Result<Regex, String> {
    if pattern.is_empty() || pattern.len() > MAX_RULE_TEXT {
        return Err(format!("{what} must be 1..={MAX_RULE_TEXT} bytes"));
    }
    regex::RegexBuilder::new(pattern)
        .size_limit(1 << 20)
        .build()
        .map_err(|error| format!("{what} is not a regular expression: {error}"))
}

fn is_false(value: &bool) -> bool {
    !*value
}
