//! The package descriptor, `plugin.json`: everything LovelyCarve knows about
//! a plugin before it runs it.
//!
//! A plugin declares itself once, in code ([`crate::Plugin`] and
//! [`crate::Analyzer`]). The build asks the library for its descriptor
//! (`lc-plugin-host --describe`) and writes it next to the library as
//! `plugin.json`; discovery, inspection and the plugin market read only that
//! file, so a package's code never runs before the user installs it. At
//! every start the library reports the same descriptor in `plugin.hello`,
//! and the host refuses a library whose descriptor hash differs from the
//! package's.
//!
//! Both sides validate with [`Descriptor::validate`]; the host adds what the
//! SDK cannot know (the operating-system families it detects, its own
//! version).

use std::collections::HashSet;
use std::path::{Component, Path};

use serde::{Deserialize, Serialize};

use crate::{
    detector::{DetectorDescriptor, MAX_DETECTORS},
    glob::Glob,
    icon::validate_plugin_icons,
    record::PROFILE_FACT,
    schema::{validate_identifier, Choice, RecordSchema, MAX_RECORD_TYPES},
};

mod engines;
mod reads;
pub use engines::{
    compile as compile_rule_pattern, engine_fills, Engine, FieldRule, KeyValueFormat, KeyValueRule,
    LineSource, LinesRule, SqliteRule, TimeConversion, MAX_RULE_FIELDS, MAX_RULE_TEXT, SECTION,
};
pub use reads::{
    kind_reads, PluginRequirement, ReadDescriptor, ReadField, ReadScope, MAX_READS, SERVICES,
};

/// Version of the descriptor format. Packages of another format are
/// refused: older ones must be rebuilt, newer ones need a newer
/// LovelyCarve.
pub const FORMAT: u16 = 3;

/// The descriptor's file name inside a package.
pub const FILE_NAME: &str = "plugin.json";

/// Smallest and largest memory limit a package may declare.
pub const MIN_MEMORY: u64 = 64 * 1024 * 1024;
pub const MAX_MEMORY: u64 = 64 * 1024 * 1024 * 1024;
/// Memory limit of a package that declares none.
pub const DEFAULT_MEMORY: u64 = 2 * 1024 * 1024 * 1024;

/// Longest `description`, and longest `publisher` / `license`.
pub const MAX_DESCRIPTION: usize = 1024;
pub const MAX_ATTRIBUTION: usize = 128;
/// Most analyzers one plugin declares.
pub const MAX_ANALYZERS: usize = 256;
/// Most input patterns one analyzer declares.
pub const MAX_INPUT_PATTERNS: usize = 64;

/// `plugin.json`.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Descriptor {
    /// [`FORMAT`].
    pub format: u16,
    /// 1–128 ASCII letters, digits, `.`, `-` or `_`.
    pub id: String,
    /// Default (Chinese) display name.
    pub name: String,
    /// A semantic version (the plugin crate's `Cargo.toml` version).
    pub version: String,
    /// One line on what the plugin does (Chinese default; the
    /// `plugin.description` key of a locale file translates it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    /// An SPDX expression (the crate's `license`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub license: Option<String>,
    /// The SDK the library was built with.
    pub sdk: String,
    #[serde(default, skip_serializing_if = "Requirements::is_empty")]
    pub requires: Requirements,
    /// The library inside the package directory, written by the build: a
    /// name without extension (`linuxinfo`) resolves to the platform file
    /// (`linuxinfo.dll`, `liblinuxinfo.so`, `liblinuxinfo.dylib`). Empty in
    /// the descriptor a library reports about itself.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub library: String,
    /// Memory limit of the plugin process (`512MiB`, `1GiB`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub permissions: Vec<Permission>,
    /// The plugin's icon, an SVG document compiled into the library
    /// ([`crate::icon`]).
    pub icon: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub analyzers: Vec<AnalyzerDescriptor>,
    /// Rules that find targets on the evidence ([`crate::detector`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub detectors: Vec<DetectorDescriptor>,
    /// Filesystems the library parses (the frozen `fs.*` methods).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filesystems: Vec<FilesystemDescriptor>,
    /// Every record type the analyzers emit.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub records: Vec<RecordSchema>,
    /// [`Descriptor::compute_hash`], written by the SDK.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub hash: String,
}

/// What a package needs from LovelyCarve.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Requirements {
    /// A semantic version requirement on LovelyCarve (`>=1.7.0`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    /// Packages whose analyzers produce records this package reads (from
    /// the reads' `provided_by`). Missing ones do not block installation;
    /// the analyzers that need them are unavailable.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plugins: Vec<PluginRequirement>,
    /// Host services the package calls ([`SERVICES`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub services: Vec<String>,
}

impl Requirements {
    pub fn is_empty(&self) -> bool {
        self.host.is_none() && self.plugins.is_empty() && self.services.is_empty()
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    /// `file.materialize`: host-owned temporary copies of files.
    FileMaterialize,
    /// The plugin process may use the network (`LOVELYCARVE_NETWORK_PERMISSION`).
    Network,
}

/// How tasks of an analyzer are created.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    /// Only when the user asks.
    #[default]
    Manual,
    /// When evidence comes online, or when the facts it requires are
    /// published.
    Auto,
}

/// One analyzer: a unit of analysis that runs on one target and emits the
/// record types it declares.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AnalyzerDescriptor {
    pub id: String,
    /// Default (Chinese) display name.
    pub label: String,
    /// What the analyzer runs on ([`TargetPattern`]): an identified system
    /// (`os.linux`, `os.*`), a kind a detector finds (`app.chrome`),
    /// `evidence` or `file`.
    pub target: String,
    /// Result tree category (`baseinfo`, …).
    #[serde(default = "default_category")]
    pub category: String,
    #[serde(default, skip_serializing_if = "is_manual")]
    pub trigger: Trigger,
    /// Record types the analyzer emits (`profile.fact` included when it
    /// provides facts). The host stores no other type.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub emits: Vec<String>,
    /// Profile facts a successful run publishes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub provides: Vec<String>,
    /// Profile facts an automatic run waits for.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requires: Vec<String>,
    /// Records of other analyzers the analyzer reads.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reads: Vec<ReadDescriptor>,
    /// System and evidence targets: view path patterns the host resolves
    /// into the run's inputs (evidence targets: under every volume).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inputs: Vec<String>,
    /// File targets: file name extensions the analyzer accepts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extensions: Vec<String>,
    /// File targets: MIME types the analyzer accepts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mime_types: Vec<String>,
    /// Hidden from the default task list.
    #[serde(default, skip_serializing_if = "is_false")]
    pub internal: bool,
    /// At most one unfinished task per target.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub single_instance: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<OptionDescriptor>,
    /// Declarative packages: the engine rule the shared executor applies
    /// to the inputs ([`engines`]); at most one of the three.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sqlite: Option<SqliteRule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lines: Option<LinesRule>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keyvalue: Option<KeyValueRule>,
}

fn default_category() -> String {
    "analysis".to_owned()
}

fn is_manual(trigger: &Trigger) -> bool {
    *trigger == Trigger::Manual
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn is_true(value: &bool) -> bool {
    *value
}

fn yes() -> bool {
    true
}

/// An option shown before a run and passed in `run.start`.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OptionDescriptor {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: OptionKind,
    pub label: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<Choice>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<OptionValue>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OptionKind {
    /// Any subset of the choices (empty = all).
    Multi,
    /// One of the choices.
    Choice,
    Flag,
    Text,
}

/// The value of an option: `flag` → a boolean, `text` and `choice` → text,
/// `multi` → a list of choice ids.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum OptionValue {
    Flag(bool),
    Text(String),
    List(Vec<String>),
}

/// A filesystem the library parses.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FilesystemDescriptor {
    pub id: String,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub priority: i32,
}

fn is_zero(value: &i32) -> bool {
    *value == 0
}

/// The target kind of the whole evidence item.
pub const EVIDENCE_TARGET: &str = "evidence";
/// The target kind of the files the user selected.
pub const FILE_TARGET: &str = "file";
/// The namespace of the operating systems the host identifies
/// (`os.linux`); detectors cannot produce targets in it.
pub const SYSTEM_NAMESPACE: &str = "os";

/// The target kind of an operating system of `family` (`os.linux`).
pub fn system_kind(family: &str) -> String {
    format!("{SYSTEM_NAMESPACE}.{family}")
}

/// What an analyzer's `target` (or a detector's `on`) names.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TargetPattern<'a> {
    /// The whole evidence item, every volume as a top-level directory.
    Evidence,
    /// The files the user selected.
    File,
    /// Targets of one kind (`os.linux`, `app.chrome`), or of every kind in a
    /// namespace (`os.*`, `name: None`).
    Kind {
        namespace: &'a str,
        name: Option<&'a str>,
    },
}

impl<'a> TargetPattern<'a> {
    pub fn parse(target: &'a str) -> Result<Self, String> {
        match target {
            EVIDENCE_TARGET => Ok(Self::Evidence),
            FILE_TARGET => Ok(Self::File),
            _ => {
                let Some((namespace, name)) = target.split_once('.') else {
                    return Err(format!(
                        "target {target:?} is not evidence, file or <namespace>.<kind> \
                         (os.linux, os.*, app.chrome)"
                    ));
                };
                validate_identifier("target namespace", namespace)?;
                if name == "*" {
                    return Ok(Self::Kind {
                        namespace,
                        name: None,
                    });
                }
                validate_identifier("target kind", name)?;
                Ok(Self::Kind {
                    namespace,
                    name: Some(name),
                })
            }
        }
    }

    /// Whether a target of `kind` (`os.linux`, `app.chrome`, `evidence`,
    /// `file`) matches.
    pub fn matches(&self, kind: &str) -> bool {
        match *self {
            Self::Evidence => kind == EVIDENCE_TARGET,
            Self::File => kind == FILE_TARGET,
            Self::Kind {
                namespace,
                name: None,
            } => kind
                .split_once('.')
                .is_some_and(|(found, _)| found == namespace),
            Self::Kind {
                namespace,
                name: Some(name),
            } => kind.split_once('.') == Some((namespace, name)),
        }
    }
}

impl AnalyzerDescriptor {
    pub fn target_pattern(&self) -> Result<TargetPattern<'_>, String> {
        TargetPattern::parse(&self.target)
    }

    /// Whether the analyzer runs on targets of `kind` (`os.linux`,
    /// `app.chrome`).
    pub fn applies_to(&self, kind: &str) -> bool {
        self.target_pattern()
            .is_ok_and(|pattern| pattern.matches(kind))
    }

    /// Whether a file analyzer accepts a file by name or MIME type.
    pub fn accepts_file(&self, name: &str, mime: Option<&str>) -> bool {
        if self.extensions.is_empty() && self.mime_types.is_empty() {
            return true;
        }
        let extension = Path::new(name)
            .extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_ascii_lowercase);
        extension.is_some_and(|extension| self.extensions.contains(&extension))
            || mime.is_some_and(|mime| {
                self.mime_types
                    .iter()
                    .any(|accepted| accepted.eq_ignore_ascii_case(mime))
            })
    }

    /// The record types the analyzer emits, as stored results show them
    /// (the built-in profile facts left out).
    pub fn result_types(&self) -> impl Iterator<Item = &str> {
        self.emits
            .iter()
            .map(String::as_str)
            .filter(|record_type| *record_type != PROFILE_FACT)
    }

    fn validate(&self, records: &HashSet<&str>) -> Result<(), String> {
        validate_identifier("analyzer id", &self.id)?;
        if self.label.trim().is_empty() || self.label.len() > 256 {
            return Err("label must be 1..=256 bytes".to_owned());
        }
        validate_identifier("category", &self.category)?;
        for fact in self.provides.iter().chain(&self.requires) {
            validate_identifier("fact", fact)?;
        }
        let target = self.target_pattern()?;
        match target {
            TargetPattern::File => {
                if !self.inputs.is_empty() {
                    return Err("file analyzers take the selected files, not inputs".to_owned());
                }
                if !self.requires.is_empty() {
                    return Err("file analyzers cannot require facts".to_owned());
                }
                if !self.reads.is_empty() {
                    return Err("file analyzers cannot read other analyzers' records".to_owned());
                }
                if self.trigger == Trigger::Auto {
                    return Err("file analyzers run only when the user selects files".to_owned());
                }
            }
            TargetPattern::Evidence | TargetPattern::Kind { .. } => {
                if !self.extensions.is_empty() || !self.mime_types.is_empty() {
                    return Err("extensions and mime_types apply to file analyzers only".to_owned());
                }
            }
        }
        if self.inputs.len() > MAX_INPUT_PATTERNS {
            return Err(format!(
                "an analyzer declares at most {MAX_INPUT_PATTERNS} input patterns"
            ));
        }
        for pattern in &self.inputs {
            Glob::new(pattern).map_err(|error| format!("input {pattern:?}: {error}"))?;
        }
        for extension in &self.extensions {
            if extension.is_empty()
                || !extension.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'-' | b'_')
                })
            {
                return Err("extensions must be lowercase without a leading dot".to_owned());
            }
        }
        for mime in &self.mime_types {
            if !mime.contains('/') || !mime.is_ascii() || mime.contains(char::is_whitespace) {
                return Err("MIME types must be ASCII type/subtype values".to_owned());
            }
        }
        if self.emits.is_empty() {
            return Err("the analyzer declares no record type it emits".to_owned());
        }
        let mut emitted = HashSet::new();
        for record_type in &self.emits {
            if !emitted.insert(record_type.as_str()) {
                return Err(format!("emits {record_type} twice"));
            }
            if !records.contains(record_type.as_str()) {
                return Err(format!(
                    "emits {record_type}, which the plugin does not describe"
                ));
            }
        }
        if !self.provides.is_empty() && !emitted.contains(PROFILE_FACT) {
            return Err(format!("provides facts but does not emit {PROFILE_FACT}"));
        }
        if self.reads.len() > MAX_READS {
            return Err(format!("an analyzer declares at most {MAX_READS} reads"));
        }
        let mut sources = HashSet::new();
        for read in &self.reads {
            read.validate()?;
            if !sources.insert(read.source.as_str()) {
                return Err(format!("reads {} twice", read.source));
            }
            if emitted.contains(read.source.as_str()) {
                return Err(format!("reads {}, which it emits itself", read.source));
            }
        }
        let mut options = HashSet::new();
        for option in &self.options {
            if !options.insert(option.id.as_str()) {
                return Err(format!("option {} is declared more than once", option.id));
            }
            option.validate()?;
        }
        Ok(())
    }
}

impl OptionDescriptor {
    fn validate(&self) -> Result<(), String> {
        validate_identifier("option id", &self.id)?;
        if self.label.trim().is_empty() {
            return Err(format!("option {} needs a label", self.id));
        }
        let mut choices = HashSet::new();
        for choice in &self.choices {
            validate_identifier("choice id", &choice.id)?;
            if !choices.insert(choice.id.as_str()) {
                return Err(format!("choice {} is declared more than once", choice.id));
            }
        }
        match self.kind {
            OptionKind::Multi | OptionKind::Choice if self.choices.is_empty() => {
                return Err(format!("option {} needs choices", self.id));
            }
            OptionKind::Flag | OptionKind::Text if !self.choices.is_empty() => {
                return Err(format!("option {} takes no choices", self.id));
            }
            OptionKind::Multi | OptionKind::Choice | OptionKind::Flag | OptionKind::Text => {}
        }
        if let Some(default) = &self.default {
            if !self.accepts(default) {
                return Err(format!(
                    "option {} has a default of the wrong type",
                    self.id
                ));
            }
        }
        Ok(())
    }

    /// Whether `value` is a valid value of this option.
    pub fn accepts(&self, value: &OptionValue) -> bool {
        let known = |choice: &str| self.choices.iter().any(|item| item.id == choice);
        match (self.kind, value) {
            (OptionKind::Flag, OptionValue::Flag(_)) => true,
            (OptionKind::Text, OptionValue::Text(text)) => text.len() <= 4096,
            (OptionKind::Choice, OptionValue::Text(choice)) => known(choice),
            (OptionKind::Multi, OptionValue::List(items)) => items.iter().all(|item| known(item)),
            _ => false,
        }
    }

    /// The value a run gets when the user picked none: the declared
    /// default, else no choices (= all), `false`, the first choice or
    /// empty text.
    pub fn default_value(&self) -> OptionValue {
        match (&self.default, self.kind) {
            (Some(value), _) => value.clone(),
            (None, OptionKind::Multi) => OptionValue::List(Vec::new()),
            (None, OptionKind::Flag) => OptionValue::Flag(false),
            (None, OptionKind::Choice) => OptionValue::Text(
                self.choices
                    .first()
                    .map(|choice| choice.id.clone())
                    .unwrap_or_default(),
            ),
            (None, OptionKind::Text) => OptionValue::Text(String::new()),
        }
    }
}

impl Descriptor {
    /// The descriptor's identity: an FNV-1a 64 digest (`fnv1a64:<hex>`) of
    /// its MessagePack encoding without `library` and `hash`. A library and
    /// the package built from it report the same hash.
    pub fn compute_hash(&self) -> String {
        let canonical = Self {
            library: String::new(),
            hash: String::new(),
            ..self.clone()
        };
        let encoded = rmp_serde::to_vec_named(&canonical).unwrap_or_default();
        format!("fnv1a64:{:016x}", fnv1a64(&encoded))
    }

    pub fn analyzer(&self, id: &str) -> Option<&AnalyzerDescriptor> {
        self.analyzers.iter().find(|analyzer| analyzer.id == id)
    }

    pub fn record(&self, record_type: &str) -> Option<&RecordSchema> {
        self.records
            .iter()
            .find(|schema| schema.record_type == record_type)
    }

    /// The memory limit of the plugin process in bytes.
    pub fn memory_limit(&self) -> Result<u64, String> {
        let Some(text) = &self.memory else {
            return Ok(DEFAULT_MEMORY);
        };
        let bytes = parse_size(text)
            .ok_or_else(|| format!("memory {text:?} must be a size such as 512MiB or 2GiB"))?;
        if !(MIN_MEMORY..=MAX_MEMORY).contains(&bytes) {
            return Err(format!("memory {text:?} must be between 64MiB and 64GiB"));
        }
        Ok(bytes)
    }

    /// Checks identifiers, limits, icons and the analyzers' declarations
    /// against the described record types (see the module docs).
    pub fn validate(&self) -> Result<(), String> {
        if self.format != FORMAT {
            return Err(format!(
                "descriptor format {} is not supported; this build reads format {FORMAT}",
                self.format
            ));
        }
        validate_plugin_id(&self.id)?;
        if self.name.trim().is_empty() || self.name.chars().count() > 256 {
            return Err("name must be 1..=256 characters".to_owned());
        }
        if self.version.trim().is_empty() {
            return Err("version must not be empty".to_owned());
        }
        for (field, value, limit) in [
            ("description", &self.description, MAX_DESCRIPTION),
            ("publisher", &self.publisher, MAX_ATTRIBUTION),
            ("license", &self.license, MAX_ATTRIBUTION),
        ] {
            if let Some(value) = value {
                if value.trim().is_empty()
                    || value.chars().count() > limit
                    || value.chars().any(char::is_control)
                {
                    return Err(format!(
                        "{field} must be one line of at most {limit} characters"
                    ));
                }
            }
        }
        if !self.library.is_empty()
            && Path::new(&self.library)
                .components()
                .any(|component| !matches!(component, Component::Normal(_)))
        {
            return Err("library must be a relative path inside the package directory".to_owned());
        }
        self.memory_limit()?;
        reads::validate_requirements(&self.id, &self.requires.plugins, &self.requires.services)?;
        let mut permissions = HashSet::new();
        if let Some(permission) = self
            .permissions
            .iter()
            .find(|permission| !permissions.insert(**permission))
        {
            return Err(format!(
                "permission {permission:?} is declared more than once"
            ));
        }
        if self.records.len() > MAX_RECORD_TYPES {
            return Err(format!(
                "a plugin describes at most {MAX_RECORD_TYPES} record types"
            ));
        }
        let mut records = HashSet::new();
        for schema in &self.records {
            schema
                .validate()
                .map_err(|message| format!("record schema {}: {message}", schema.record_type))?;
            if !records.insert(schema.record_type.as_str()) {
                return Err(format!(
                    "record type {} is described twice",
                    schema.record_type
                ));
            }
        }
        validate_plugin_icons(&self.icon, &self.records)?;
        if self.analyzers.len() > MAX_ANALYZERS {
            return Err(format!(
                "a plugin declares at most {MAX_ANALYZERS} analyzers"
            ));
        }
        let mut analyzers = HashSet::new();
        for analyzer in &self.analyzers {
            if !analyzers.insert(analyzer.id.as_str()) {
                return Err(format!(
                    "analyzer {} is declared more than once",
                    analyzer.id
                ));
            }
            analyzer
                .validate(&records)
                .map_err(|message| format!("analyzer {}: {message}", analyzer.id))?;
        }
        self.validate_engines()?;
        if self.detectors.len() > MAX_DETECTORS {
            return Err(format!(
                "a plugin declares at most {MAX_DETECTORS} detectors"
            ));
        }
        for detector in &self.detectors {
            detector
                .validate()
                .map_err(|message| format!("detector {}: {message}", detector.kind))?;
        }
        let mut filesystems = HashSet::new();
        for filesystem in &self.filesystems {
            if filesystem.id.is_empty()
                || !filesystem.id.bytes().all(|byte| {
                    byte.is_ascii_lowercase()
                        || byte.is_ascii_digit()
                        || matches!(byte, b'-' | b'_' | b'.')
                })
            {
                return Err(
                    "filesystem ids must be non-empty lowercase ASCII identifiers".to_owned(),
                );
            }
            if !filesystems.insert(filesystem.id.as_str()) {
                return Err(format!(
                    "filesystem {} is declared more than once",
                    filesystem.id
                ));
            }
        }
        if !self.hash.is_empty() && self.hash != self.compute_hash() {
            return Err(
                "the descriptor hash does not match its content; rebuild the package".to_owned(),
            );
        }
        Ok(())
    }
}

/// A plugin id: 1–128 ASCII letters, digits, `.`, `-` or `_`.
pub fn validate_plugin_id(id: &str) -> Result<(), String> {
    let valid = !id.is_empty()
        && id.len() <= 128
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'));
    if valid {
        Ok(())
    } else {
        Err(format!(
            "plugin id {id:?} must be 1..=128 ASCII letters, digits, '.', '-' or '_'"
        ))
    }
}

/// `512MiB`, `1GiB`, `2048MB`, `1073741824`.
pub fn parse_size(text: &str) -> Option<u64> {
    let text = text.trim();
    let split = text
        .find(|character: char| !character.is_ascii_digit())
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    let number: u64 = number.parse().ok()?;
    let multiplier: u64 = match unit.trim().to_ascii_lowercase().as_str() {
        "" | "b" => 1,
        "kib" | "k" => 1 << 10,
        "mib" | "m" => 1 << 20,
        "gib" | "g" => 1 << 30,
        "kb" => 1_000,
        "mb" => 1_000_000,
        "gb" => 1_000_000_000,
        _ => return None,
    };
    number.checked_mul(multiplier)
}

pub(crate) fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::{FieldKind, FieldSchema};

    fn descriptor() -> Descriptor {
        Descriptor {
            format: FORMAT,
            id: "org.test.demo".to_owned(),
            name: "示例".to_owned(),
            version: "1.0.0".to_owned(),
            description: None,
            publisher: None,
            license: None,
            sdk: "0.4.0".to_owned(),
            requires: Requirements::default(),
            library: String::new(),
            memory: None,
            permissions: Vec::new(),
            icon: crate::icon::EXAMPLE_ICON.to_owned(),
            analyzers: vec![AnalyzerDescriptor {
                id: "users".to_owned(),
                label: "用户".to_owned(),
                target: "os.linux".to_owned(),
                category: default_category(),
                trigger: Trigger::Manual,
                emits: vec!["demo.user".to_owned()],
                provides: Vec::new(),
                requires: Vec::new(),
                reads: Vec::new(),
                inputs: Vec::new(),
                extensions: Vec::new(),
                mime_types: Vec::new(),
                internal: false,
                single_instance: true,
                options: Vec::new(),
                sqlite: None,
                lines: None,
                keyvalue: None,
            }],
            detectors: Vec::new(),
            filesystems: Vec::new(),
            records: vec![RecordSchema::new("demo.user", "用户")
                .icon(crate::icon::EXAMPLE_ICON)
                .field(FieldSchema::new("name", "用户名", FieldKind::Text).key())],
            hash: String::new(),
        }
    }

    #[test]
    fn descriptors_validate_and_hash_without_library() {
        let mut described = descriptor();
        described.validate().expect("valid");
        described.hash = described.compute_hash();
        described.validate().expect("hash matches");
        let packaged = Descriptor {
            library: "demo".to_owned(),
            ..described.clone()
        };
        assert_eq!(packaged.compute_hash(), described.hash);
        let json = serde_json_like(&packaged);
        assert!(json.contains("\"library\""), "{json}");

        let mut edited = packaged.clone();
        edited.name = "改过".to_owned();
        assert!(edited.validate().is_err(), "a hand edit breaks the hash");
    }

    #[test]
    fn analyzers_must_emit_described_types_and_targets_must_parse() {
        let mut undeclared = descriptor();
        undeclared.analyzers[0].emits = vec!["demo.other".to_owned()];
        assert!(undeclared
            .validate()
            .unwrap_err()
            .contains("does not describe"));

        let mut facts = descriptor();
        facts.analyzers[0].provides = vec!["hostname".to_owned()];
        assert!(facts.validate().unwrap_err().contains(PROFILE_FACT));

        let mut target = descriptor();
        target.analyzers[0].target = "linux".to_owned();
        assert!(target.validate().is_err());
        assert_eq!(
            TargetPattern::parse("os.*"),
            Ok(TargetPattern::Kind {
                namespace: "os",
                name: None
            })
        );
        assert!(TargetPattern::parse("os.Linux").is_err());
        assert!(TargetPattern::parse("app.").is_err());
        assert!(descriptor().analyzers[0].applies_to("os.linux"));
        assert!(!descriptor().analyzers[0].applies_to("os.windows"));
        // Any family the host identifies, without an allowlist.
        let mut ios = descriptor();
        ios.analyzers[0].target = "os.ios".to_owned();
        ios.validate().expect("os.ios");
        assert!(ios.analyzers[0].applies_to("os.ios"));
        // Kinds a detector finds, one kind or a whole namespace.
        let mut app = descriptor();
        app.analyzers[0].target = "app.*".to_owned();
        app.validate().expect("app.*");
        assert!(app.analyzers[0].applies_to("app.chrome"));
        assert!(!app.analyzers[0].applies_to("os.linux"));
        assert!(!app.analyzers[0].applies_to("evidence"));

        let mut file = descriptor();
        file.analyzers[0].target = "file".to_owned();
        file.analyzers[0].trigger = Trigger::Auto;
        assert!(file.validate().is_err());
    }

    #[test]
    fn options_check_their_values_and_defaults() {
        let option = OptionDescriptor {
            id: "items".to_owned(),
            kind: OptionKind::Multi,
            label: "子项".to_owned(),
            choices: vec![Choice {
                id: "users".to_owned(),
                label: "用户".to_owned(),
            }],
            default: None,
        };
        option.validate().expect("valid");
        assert!(option.accepts(&OptionValue::List(vec!["users".to_owned()])));
        assert!(!option.accepts(&OptionValue::List(vec!["groups".to_owned()])));
        assert_eq!(option.default_value(), OptionValue::List(Vec::new()));
        let wrong = OptionDescriptor {
            default: Some(OptionValue::Flag(true)),
            ..option
        };
        assert!(wrong.validate().is_err());
    }

    #[test]
    fn sizes_parse_with_binary_and_decimal_units() {
        assert_eq!(parse_size("1GiB"), Some(1 << 30));
        assert_eq!(parse_size("512 MiB"), Some(512 << 20));
        assert_eq!(parse_size("2048MB"), Some(2_048_000_000));
        assert_eq!(parse_size("lots"), None);
    }

    /// The descriptor as the build writes it, without a JSON dependency in
    /// the SDK: the named MessagePack keys stand in for JSON members.
    fn serde_json_like(descriptor: &Descriptor) -> String {
        let value = crate::protocol::to_value(descriptor).expect("value");
        value.to_string()
    }
}
