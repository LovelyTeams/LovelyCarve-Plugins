//! `package.toml`, the source of a declarative package:
//!
//! ```toml
//! id = "org.example.chrome"
//! name = "Chrome"
//! version = "1.0.0"
//! icon = "icons/plugin.svg"
//!
//! [[detector]]
//! kind = "app.chrome"
//! on = "os.windows"
//! roots = ["Users/*/AppData/Local/Google/Chrome/User Data/*"]
//! marker = "History"
//! label = "Chrome {1}/{2}"
//!
//! [[record]]
//! id = "chrome.visit"
//! label = "浏览记录"
//! icon = "icons/visit.svg"
//! web_visit = { url = "url", title = "title", time = "time" }
//! fields = [
//!   { id = "url", label = "网址", kind = "url", key = true },
//!   { id = "title", label = "标题", kind = "text" },
//!   { id = "time", label = "访问时间", kind = "timestamp", timeline = "visited" },
//! ]
//!
//! [[analyzer]]
//! id = "history"
//! label = "浏览记录"
//! target = "app.chrome"
//! emits = "chrome.visit"
//!
//! [analyzer.sqlite]
//! file = "History"
//! query = "SELECT u.url, u.title, v.visit_time AS time FROM visits v JOIN urls u ON u.id = v.url"
//! convert = { time = "webkit" }
//! ```
//!
//! Icons are files of the package, inlined into `plugin.json` with `\n` line
//! breaks ([`crate::icon::canonical_icon`]). An engine's
//! `file` (one pattern or a list) becomes the analyzer's `inputs`; its
//! `fields` map a field to a column, group or key (`members = 3`), or to a
//! full rule (`{ from = 3, collapse = true, max = 200, default = "无" }`);
//! `convert` is shorthand for the fields' time conversions. The services
//! the engines read through are added to `requires.services`.

use std::{
    collections::BTreeMap,
    path::{Component, Path, PathBuf},
    sync::Arc,
};

use serde::Deserialize;
use serde_json::{json, Map, Value as Json};

use super::engine::EngineCode;
use crate::{
    analyzer::Analyzer,
    descriptor::{AnalyzerDescriptor, Descriptor},
    detector::{Detector, DetectorDescriptor},
    icon::{canonical_icon, MAX_ICON_BYTES},
    schema::{
        Choice, FieldKind, FieldSchema, MediaLayout, MessageLayout, PropertyLayout, RecordSchema,
    },
    Plugin,
};

/// The source file of a declarative package.
pub const SOURCE_FILE: &str = "package.toml";
/// Largest `package.toml`.
const MAX_SOURCE_BYTES: u64 = 1024 * 1024;
/// The engines an analyzer table may hold.
const ENGINES: [&str; 3] = ["sqlite", "lines", "keyvalue"];
/// The traits a record table may implement.
const TRAITS: [&str; 5] = ["account", "contact", "location", "web_visit", "call"];

/// A parsed `package.toml` and the directory its icons are read from.
#[derive(Debug)]
pub struct Source {
    directory: PathBuf,
    package: Package,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Package {
    id: String,
    name: String,
    version: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    publisher: Option<String>,
    #[serde(default)]
    license: Option<String>,
    icon: String,
    #[serde(default)]
    memory: Option<String>,
    #[serde(default)]
    requires: Requires,
    #[serde(default, rename = "detector")]
    detectors: Vec<SourceDetector>,
    #[serde(default, rename = "record")]
    records: Vec<SourceRecord>,
    #[serde(default, rename = "analyzer")]
    analyzers: Vec<toml::Table>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Requires {
    #[serde(default)]
    host: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum OneOrMany {
    One(String),
    Many(Vec<String>),
}

impl OneOrMany {
    fn to_vec(&self) -> Vec<String> {
        match self {
            Self::One(one) => vec![one.clone()],
            Self::Many(many) => many.clone(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceDetector {
    kind: String,
    on: String,
    roots: OneOrMany,
    #[serde(default)]
    marker: Option<OneOrMany>,
    #[serde(default)]
    label: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceField {
    id: String,
    label: String,
    kind: FieldKind,
    #[serde(default)]
    key: bool,
    #[serde(default)]
    hidden: bool,
    #[serde(default)]
    timeline: Option<String>,
    #[serde(default)]
    choices: Vec<Choice>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct SourceRecord {
    id: String,
    label: String,
    icon: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    group: Option<String>,
    #[serde(default)]
    deleted: Option<String>,
    #[serde(default)]
    properties: Option<PropertyLayout>,
    #[serde(default)]
    messages: Option<MessageLayout>,
    #[serde(default)]
    media: Option<MediaLayout>,
    #[serde(default)]
    account: Option<BTreeMap<String, String>>,
    #[serde(default)]
    contact: Option<BTreeMap<String, String>>,
    #[serde(default)]
    location: Option<BTreeMap<String, String>>,
    #[serde(default)]
    web_visit: Option<BTreeMap<String, String>>,
    #[serde(default)]
    call: Option<BTreeMap<String, String>>,
    fields: Vec<SourceField>,
}

impl Source {
    /// Reads `package.toml` in `directory`.
    pub fn load(directory: &Path) -> Result<Self, String> {
        let path = directory.join(SOURCE_FILE);
        let metadata =
            std::fs::metadata(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        if metadata.len() > MAX_SOURCE_BYTES {
            return Err(format!(
                "{} is larger than {MAX_SOURCE_BYTES} bytes",
                path.display()
            ));
        }
        let text = std::fs::read_to_string(&path)
            .map_err(|error| format!("{}: {error}", path.display()))?;
        Self::parse(directory, &text).map_err(|message| format!("{}: {message}", path.display()))
    }

    /// Parses `package.toml` text; icons are read from `directory`.
    pub fn parse(directory: &Path, text: &str) -> Result<Self, String> {
        let package: Package = toml::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|error| error.to_string())?;
        Ok(Self {
            directory: directory.to_owned(),
            package,
        })
    }

    /// The package's descriptor, as `plugin.json` holds it (without a
    /// library) and as the shared executor reports it.
    pub fn descriptor(&self) -> Result<Descriptor, String> {
        let package = &self.package;
        let mut plugin = Plugin::new(package.id.clone())
            .name(package.name.clone())
            .icon(self.icon(&package.icon)?);
        if let Some(description) = &package.description {
            plugin = plugin.description(description.clone());
        }
        if let Some(publisher) = &package.publisher {
            plugin = plugin.publisher(publisher.clone());
        }
        if let Some(memory) = &package.memory {
            plugin = plugin.memory(memory.clone());
        }
        if let Some(host) = &package.requires.host {
            plugin = plugin.requires_host(host.clone());
        }
        for detector in &package.detectors {
            plugin = plugin.detector(Detector(DetectorDescriptor {
                kind: detector.kind.clone(),
                on: detector.on.clone(),
                roots: detector.roots.to_vec(),
                markers: detector
                    .marker
                    .as_ref()
                    .map(OneOrMany::to_vec)
                    .unwrap_or_default(),
                label: detector
                    .label
                    .clone()
                    .unwrap_or_else(|| detector.kind.clone()),
            }));
        }
        for record in &package.records {
            plugin = plugin.schema(self.record(record)?);
        }
        let mut services: Vec<&str> = Vec::new();
        let mut analyzers = Vec::new();
        for table in &package.analyzers {
            let analyzer = analyzer(table)?;
            if let Some(engine) = analyzer.engine() {
                if !services.contains(&engine.service()) {
                    services.push(engine.service());
                }
            }
            analyzers.push(analyzer);
        }
        services.sort_unstable();
        for service in services {
            plugin = plugin.uses(service);
        }
        for descriptor in analyzers {
            let record_type = descriptor
                .engine_record_type()
                .ok_or_else(|| format!("analyzer {} emits no record type", descriptor.id))?;
            let schema = plugin
                .records
                .iter()
                .find(|schema| schema.record_type == record_type)
                .cloned()
                .ok_or_else(|| {
                    format!(
                        "analyzer {}: record type {record_type} is not described",
                        descriptor.id
                    )
                })?;
            let code = EngineCode::new(&descriptor, Arc::new(schema))
                .map_err(|message| format!("analyzer {}: {message}", descriptor.id))?;
            plugin.analyzers.push(Analyzer {
                descriptor,
                schemas: Vec::new(),
                code: Box::new(code),
            });
        }
        let descriptor = plugin.descriptor_of(&package.version, package.license.as_deref());
        descriptor.validate()?;
        if !descriptor.is_declarative() {
            return Err("a declarative package declares at least one analyzer".to_owned());
        }
        Ok(descriptor)
    }

    /// An icon file of the package.
    fn icon(&self, path: &str) -> Result<String, String> {
        let relative = Path::new(path);
        if path.is_empty()
            || relative
                .components()
                .any(|component| !matches!(component, Component::Normal(_)))
        {
            return Err(format!(
                "icon {path:?} must be a relative path inside the package"
            ));
        }
        let file = self.directory.join(relative);
        let metadata = std::fs::metadata(&file).map_err(|error| format!("icon {path}: {error}"))?;
        if metadata.len() > MAX_ICON_BYTES as u64 {
            return Err(format!("icon {path} is larger than {MAX_ICON_BYTES} bytes"));
        }
        std::fs::read_to_string(&file)
            .map(canonical_icon)
            .map_err(|error| format!("icon {path}: {error}"))
    }

    fn record(&self, record: &SourceRecord) -> Result<RecordSchema, String> {
        let mut traits = BTreeMap::new();
        for (name, roles) in TRAITS.iter().zip([
            &record.account,
            &record.contact,
            &record.location,
            &record.web_visit,
            &record.call,
        ]) {
            if let Some(roles) = roles {
                traits.insert((*name).to_owned(), roles.clone());
            }
        }
        Ok(RecordSchema {
            record_type: record.id.clone(),
            label: record.label.clone(),
            title: record.title.clone(),
            category: record.category.clone(),
            icon: Some(self.icon(&record.icon)?),
            properties: record.properties.clone(),
            messages: record.messages.clone(),
            group: record.group.clone(),
            deleted: record.deleted.clone(),
            media: record.media.clone(),
            traits,
            fields: record
                .fields
                .iter()
                .map(|field| FieldSchema {
                    id: field.id.clone(),
                    label: field.label.clone(),
                    kind: field.kind,
                    key: field.key,
                    hidden: field.hidden,
                    timeline: field.timeline.clone(),
                    choices: field.choices.clone(),
                    references: None,
                })
                .collect(),
        })
    }
}

/// An `[[analyzer]]` table as the descriptor holds it: `emits` as a list,
/// `automatic` as the trigger, the engine's files as inputs and its field
/// rules in full.
fn analyzer(table: &toml::Table) -> Result<AnalyzerDescriptor, String> {
    let id = table
        .get("id")
        .and_then(toml::Value::as_str)
        .unwrap_or("?")
        .to_owned();
    let mut analyzer = match serde_json::to_value(table).map_err(|error| error.to_string())? {
        Json::Object(map) => map,
        _ => return Err(format!("analyzer {id} is not a table")),
    };
    if let Some(Json::String(emits)) = analyzer.get("emits").cloned() {
        analyzer.insert("emits".to_owned(), json!([emits]));
    }
    if let Some(automatic) = analyzer.remove("automatic") {
        if automatic == Json::Bool(true) {
            analyzer.insert("trigger".to_owned(), json!("auto"));
        }
    }
    for engine in ENGINES {
        let Some(Json::Object(mut rule)) = analyzer.remove(engine) else {
            continue;
        };
        let files = match rule.remove("file") {
            Some(Json::String(file)) => vec![Json::String(file)],
            Some(Json::Array(files)) => files,
            Some(_) => {
                return Err(format!(
                    "analyzer {id}: {engine}.file is a path or a list of paths"
                ))
            }
            None => Vec::new(),
        };
        let inputs = analyzer
            .entry("inputs".to_owned())
            .or_insert_with(|| Json::Array(Vec::new()));
        if let Json::Array(inputs) = inputs {
            inputs.extend(files);
        }
        let mut fields = match rule.remove("fields") {
            Some(Json::Object(fields)) => fields,
            Some(_) => return Err(format!("analyzer {id}: {engine}.fields is a table")),
            None => Map::new(),
        };
        for (field, rule) in fields.iter_mut() {
            *rule = match std::mem::take(rule) {
                Json::String(from) => json!({ "from": from }),
                Json::Number(group) => json!({ "from": group.to_string() }),
                Json::Object(mut full) => {
                    if let Some(Json::Number(group)) = full.get("from").cloned() {
                        full.insert("from".to_owned(), Json::String(group.to_string()));
                    }
                    Json::Object(full)
                }
                _ => {
                    return Err(format!(
                        "analyzer {id}: {engine}.fields.{field} is a name, a group or a table"
                    ))
                }
            };
        }
        match rule.remove("convert") {
            Some(Json::Object(conversions)) => {
                for (field, conversion) in conversions {
                    let entry = fields.entry(field).or_insert_with(|| json!({}));
                    if let Json::Object(entry) = entry {
                        entry.insert("convert".to_owned(), conversion);
                    }
                }
            }
            Some(_) => return Err(format!("analyzer {id}: {engine}.convert is a table")),
            None => {}
        }
        if !fields.is_empty() {
            rule.insert("fields".to_owned(), Json::Object(fields));
        }
        analyzer.insert(engine.to_owned(), Json::Object(rule));
    }
    serde_json::from_value(Json::Object(analyzer))
        .map_err(|error| format!("analyzer {id}: {error}"))
}

#[cfg(test)]
mod tests;
