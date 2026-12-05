//! Runs analyzers against local directories, without LovelyCarve
//! (feature `testing`). The harness plays the host side through the real
//! C ABI entry point, so a test exercises exactly what the plugin library
//! does in production: the descriptor is validated as the host validates
//! it, the analyzer's declared inputs are resolved, and every emitted
//! record must be of a type the analyzer declares and match its schema.
//!
//! ```ignore
//! let run = Harness::new(plugin)
//!     .run("users", Fixture::system("linux", "tests/fixtures/rootfs"))
//!     .expect("run");
//! assert_eq!(run.count("linux.user"), 2);
//! ```

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    ffi::c_void,
    fs,
    mem::MaybeUninit,
    panic::{catch_unwind, AssertUnwindSafe},
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError},
};

use rmpv::Value;

use crate::{
    abi::{self, Buffer, Bytes, HostApiV1, PluginApiV1},
    descriptor::{system_kind, Descriptor, ReadDescriptor, EVIDENCE_TARGET, FILE_TARGET},
    detector::DirectoryTree,
    glob::Glob,
    protocol::{
        self, method, EmitAck, EmitBatch, FileHandleId, FileInfo, FileRead, FileReadv, FindPage,
        Hello, Lease, MountInfo, NodeAddress, NodeInfo, NodePage, RunFinish, RunProgress, RunStart,
        RunWarn, SystemInfo, TargetInfo, Timestamps, ViewFind, ViewInfo, ViewList, ViewPath,
    },
    record::{Severity, SourceRef},
    schema::{FieldKind, RecordSchema},
    value, Error, PackageInfo, Plugin, Result,
};

#[cfg(test)]
mod reads_tests;
mod records;
mod services;
pub use records::TestBlob;

/// What a test run looks at.
#[derive(Clone, Debug)]
pub enum Fixture {
    /// One operating system: `root` is `/`, `mounts` add directories at
    /// view paths (`("home", dir)`).
    System {
        family: String,
        root: PathBuf,
        mounts: Vec<(String, PathBuf)>,
    },
    /// Volumes of an evidence item: `(volume key, directory)`.
    Evidence(Vec<(String, PathBuf)>),
    /// A target of `kind` found in a system or evidence fixture, at the
    /// view path `root` ([`Fixture::target`]).
    Target {
        kind: String,
        on: Box<Fixture>,
        root: String,
    },
    /// Local files as the run's inputs.
    Files(Vec<PathBuf>),
}

impl Fixture {
    pub fn system(family: &str, root: impl Into<PathBuf>) -> Self {
        Self::System {
            family: family.to_owned(),
            root: root.into(),
            mounts: Vec::new(),
        }
    }

    /// Adds a mount to a system fixture.
    pub fn mount(mut self, path: &str, directory: impl Into<PathBuf>) -> Self {
        if let Self::System { mounts, .. } = &mut self {
            mounts.push((path.trim_matches('/').to_owned(), directory.into()));
        }
        self
    }

    pub fn evidence(volumes: &[(&str, &Path)]) -> Self {
        Self::Evidence(
            volumes
                .iter()
                .map(|(key, path)| ((*key).to_owned(), path.to_path_buf()))
                .collect(),
        )
    }

    pub fn files(paths: &[&Path]) -> Self {
        Self::Files(paths.iter().map(|path| path.to_path_buf()).collect())
    }

    /// A target of `kind` (`app.chrome`) in this system or evidence
    /// fixture, at the view path `root`: what a detector would find there
    /// ([`Harness::detect`]).
    pub fn target(self, kind: &str, root: &str) -> Self {
        Self::Target {
            kind: kind.to_owned(),
            on: Box::new(self),
            root: root.trim_matches('/').to_owned(),
        }
    }

    /// The kind of target the fixture is (`os.linux`, `evidence`,
    /// `app.chrome`, `file`).
    pub fn kind(&self) -> String {
        match self {
            Self::System { family, .. } => system_kind(family),
            Self::Evidence(_) => EVIDENCE_TARGET.to_owned(),
            Self::Target { kind, .. } => kind.clone(),
            Self::Files(_) => FILE_TARGET.to_owned(),
        }
    }
}

/// A target one of the plugin's detectors found in a fixture.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FoundTarget {
    pub kind: String,
    /// Its directory in the fixture's view.
    pub root: String,
    pub label: String,
}

/// One emitted record, with values by field id.
#[derive(Clone, Debug, PartialEq)]
pub struct TestRecord {
    pub record_type: String,
    pub title: String,
    pub values: BTreeMap<String, Value>,
    pub severity: Option<Severity>,
    pub sources: Vec<SourceRef>,
}

impl TestRecord {
    pub fn get(&self, field: &str) -> Option<&Value> {
        self.values.get(field).filter(|value| !value.is_nil())
    }

    pub fn text(&self, field: &str) -> Option<&str> {
        self.get(field).and_then(Value::as_str)
    }

    pub fn int(&self, field: &str) -> Option<i64> {
        self.get(field).and_then(Value::as_i64)
    }
}

/// Everything a test run produced.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TestRun {
    pub records: Vec<TestRecord>,
    /// `(code, message, input file name)`.
    pub warnings: Vec<(String, String, Option<String>)>,
    pub summary: Option<String>,
    pub progress: Vec<u64>,
    /// The bytes the run uploaded for `blob` fields, by blob id.
    pub blobs: BTreeMap<String, TestBlob>,
}

impl TestRun {
    pub fn of_type(&self, record_type: &str) -> Vec<&TestRecord> {
        self.records
            .iter()
            .filter(|record| record.record_type == record_type)
            .collect()
    }

    pub fn count(&self, record_type: &str) -> usize {
        self.of_type(record_type).len()
    }

    /// Record counts by type.
    pub fn counts(&self) -> BTreeMap<String, usize> {
        let mut counts = BTreeMap::new();
        for record in &self.records {
            *counts.entry(record.record_type.clone()).or_insert(0) += 1;
        }
        counts
    }

    /// Everything the run produced as stable text, for snapshot tests
    /// (`insta::assert_snapshot!(run.snapshot())`): the summary, the
    /// warnings, then every record in emission order with its title,
    /// severity, values by field id and sources. Progress reports and the
    /// fixture's node ids are left out, so the text only changes when what
    /// the plugin reports changes.
    pub fn snapshot(&self) -> String {
        let mut out = String::new();
        if let Some(summary) = &self.summary {
            out.push_str(&format!("summary: {summary:?}\n"));
        }
        for (code, message, file) in &self.warnings {
            match file {
                Some(file) => out.push_str(&format!("warning {code} {file:?}: {message:?}\n")),
                None => out.push_str(&format!("warning {code}: {message:?}\n")),
            }
        }
        for record in &self.records {
            out.push_str(&format!("{} {:?}", record.record_type, record.title));
            if let Some(severity) = &record.severity {
                out.push_str(&format!(" [{severity:?}]"));
            }
            out.push('\n');
            for (field, value) in &record.values {
                if !value.is_nil() {
                    out.push_str(&format!("  {field} = {}\n", snapshot_value(value)));
                }
            }
            for source in &record.sources {
                let place = [source.root.as_deref(), source.path.as_deref()]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join("/");
                out.push_str(&format!("  from {place:?}"));
                if let (Some(offset), Some(length)) = (source.offset, source.length) {
                    out.push_str(&format!(" @{offset}+{length}"));
                }
                if let Some(note) = &source.note {
                    out.push_str(&format!(" ({note:?})"));
                }
                out.push('\n');
            }
        }
        out
    }
}

/// One value in [`TestRun::snapshot`]: strings escaped, bytes as hex, maps
/// in their own order.
fn snapshot_value(value: &Value) -> String {
    match value {
        Value::Nil => "nil".to_owned(),
        Value::Boolean(flag) => flag.to_string(),
        Value::Integer(number) => number.to_string(),
        Value::F32(number) => number.to_string(),
        Value::F64(number) => number.to_string(),
        Value::String(text) => format!("{:?}", text.as_str().unwrap_or_default()),
        Value::Binary(bytes) => format!(
            "0x{}",
            bytes
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        ),
        Value::Array(items) => format!(
            "[{}]",
            items
                .iter()
                .map(snapshot_value)
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Value::Map(entries) => format!(
            "{{{}}}",
            entries
                .iter()
                .map(|(key, item)| format!("{}: {}", snapshot_value(key), snapshot_value(item)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
        Value::Ext(kind, bytes) => format!(
            "ext({kind}, 0x{})",
            bytes
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect::<String>()
        ),
    }
}

/// A plugin instance served by an in-memory host.
pub struct Harness {
    api: PluginApiV1,
    host: Box<FixtureHost>,
    _table: Box<HostApiV1>,
    hello: Hello,
}

// SAFETY: the C ABI makes both tables callable from any thread.
unsafe impl Send for Harness {}

impl Harness {
    pub fn new(constructor: fn() -> Plugin) -> Self {
        let host = Box::new(FixtureHost::default());
        let table = Box::new(HostApiV1 {
            abi_version: abi::ABI_VERSION,
            struct_size: abi::HOST_API_SIZE,
            context: (&*host as *const FixtureHost).cast_mut().cast(),
            call: host_call,
            free_buffer: host_free,
            log: host_log,
        });
        let mut api = MaybeUninit::<PluginApiV1>::uninit();
        let status = unsafe {
            crate::runtime::entry(&*table, api.as_mut_ptr(), constructor, PackageInfo::TEST)
        };
        assert_eq!(status, abi::STATUS_OK, "plugin entry point failed");
        let api = unsafe { api.assume_init() };
        let mut out = Buffer::empty();
        let status = unsafe { (api.describe)(api.instance, &mut out) };
        let described = value::decode(unsafe { out.as_slice() });
        unsafe { (api.free_buffer)(api.instance, &mut out) };
        let described = described.expect("describe reply");
        assert_eq!(
            status,
            abi::STATUS_OK,
            "describe failed: {}",
            Error::from_value(&described)
        );
        let hello: Hello = protocol::from_value(described).expect("plugin.hello");
        if let Err(message) = hello.descriptor.validate() {
            panic!("the plugin's descriptor is invalid: {message}");
        }
        *lock(&host.schemas) = hello
            .descriptor
            .records
            .iter()
            .map(|schema| (schema.record_type.clone(), schema.clone()))
            .collect();
        Self {
            api,
            host,
            _table: table,
            hello,
        }
    }

    /// What the plugin reports in `plugin.hello`.
    pub fn hello(&self) -> &Hello {
        &self.hello
    }

    /// The plugin's descriptor, as the build writes it to `plugin.json`.
    pub fn descriptor(&self) -> &Descriptor {
        &self.hello.descriptor
    }

    pub fn run(&self, analyzer: &str, fixture: Fixture) -> Result<TestRun> {
        self.run_with(analyzer, fixture, BTreeMap::new(), BTreeMap::new())
    }

    /// Runs `analyzer` with options and profile facts. Its declared inputs
    /// are resolved in the fixture as the host resolves them (under every
    /// volume of an evidence fixture).
    pub fn run_with(
        &self,
        analyzer: &str,
        fixture: Fixture,
        options: BTreeMap<String, Value>,
        profile: BTreeMap<String, Value>,
    ) -> Result<TestRun> {
        let declared = self
            .descriptor()
            .analyzer(analyzer)
            .map(|analyzer| analyzer.inputs.clone())
            .unwrap_or_default();
        let patterns: Vec<String> = match &fixture {
            Fixture::Evidence(_) => declared
                .iter()
                .map(|pattern| format!("*/{pattern}"))
                .collect(),
            Fixture::Target { root, .. } => declared
                .iter()
                .map(|pattern| format!("{root}/{pattern}"))
                .collect(),
            Fixture::System { .. } | Fixture::Files(_) => declared,
        };
        let patterns: Vec<&str> = patterns.iter().map(String::as_str).collect();
        self.run_with_inputs(analyzer, fixture, &patterns, options, profile)
    }

    /// Runs `analyzer` with the files of a view fixture matching `inputs`
    /// instead of its declared input patterns.
    pub fn run_with_inputs(
        &self,
        analyzer: &str,
        fixture: Fixture,
        inputs: &[&str],
        options: BTreeMap<String, Value>,
        profile: BTreeMap<String, Value>,
    ) -> Result<TestRun> {
        let host = &self.host;
        *lock(&host.output) = TestRun::default();
        *lock(&host.blobs) = records::Blobs::default();
        *lock(&host.emits) = self
            .descriptor()
            .analyzer(analyzer)
            .map(|analyzer| analyzer.emits.iter().cloned().collect())
            .unwrap_or_default();
        *lock(&host.reads) = self
            .descriptor()
            .analyzer(analyzer)
            .map(|analyzer| analyzer.reads.clone())
            .unwrap_or_default();
        let prepared = host.prepare(&fixture, inputs)?;
        let start = RunStart {
            run_id: "run-test".to_owned(),
            analyzer: analyzer.to_owned(),
            target: prepared.target,
            view: prepared.view,
            inputs: prepared.inputs,
            options,
            profile,
            locale: "zh-CN".to_owned(),
        };
        let params = protocol::encode(&start)?;
        let mut out = Buffer::empty();
        let status = unsafe {
            (self.api.call)(
                self.api.instance,
                1,
                Bytes::from_slice(method::RUN_START.as_bytes()),
                Bytes::from_slice(&params),
                &mut out,
            )
        };
        let reply = value::decode(unsafe { out.as_slice() });
        unsafe { (self.api.free_buffer)(self.api.instance, &mut out) };
        let reply = reply?;
        if status != abi::STATUS_OK {
            return Err(Error::from_value(&reply));
        }
        let finish: RunFinish = protocol::from_value(reply)?;
        let mut output = std::mem::take(&mut *lock(&host.output));
        output.summary = finish.summary;
        output.blobs = lock(&host.blobs).complete();
        Ok(output)
    }

    /// Hands later runs' reads the records of `run`, which `producer` (this
    /// harness or another plugin's) emitted, as LovelyCarve hands a reader
    /// the records of the producers' published runs.
    pub fn upstream(&self, producer: &Harness, run: &TestRun) {
        let mut upstream = lock(&self.host.upstream);
        for record in &run.records {
            if let Some(schema) = producer.descriptor().record(&record.record_type) {
                upstream.push(records::UpstreamRecord {
                    record: record.clone(),
                    schema: schema.clone(),
                });
            }
        }
    }

    /// The targets the plugin's detectors find in a system or evidence
    /// fixture, by the rules the host applies
    /// ([`crate::detector::DetectorDescriptor::find`]), in detector order.
    pub fn detect(&self, fixture: &Fixture) -> Result<Vec<FoundTarget>> {
        let (parent, _) = self.host.mount(fixture)?;
        let mut found = Vec::new();
        for detector in &self.descriptor().detectors {
            if !detector.looks_in(&parent.kind) {
                continue;
            }
            for target in detector.find(&*self.host).found {
                found.push(FoundTarget {
                    kind: detector.kind.clone(),
                    root: target.path,
                    label: target.label,
                });
            }
        }
        Ok(found)
    }
}

impl DirectoryTree for FixtureHost {
    fn directories(&self, path: &str) -> Vec<String> {
        self.list(path)
            .unwrap_or_default()
            .into_iter()
            .filter(|node| node.kind == "dir")
            .map(|node| node.name)
            .collect()
    }

    fn exists(&self, path: &str) -> bool {
        self.stat(path).is_ok_and(|node| node.is_some())
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        unsafe { (self.api.destroy)(self.api.instance) };
    }
}

#[derive(Clone)]
struct ViewMount {
    path: String,
    root: String,
    directory: PathBuf,
}

#[derive(Default)]
struct FixtureHost {
    schemas: Mutex<HashMap<String, RecordSchema>>,
    /// The record types the running analyzer declares.
    emits: Mutex<HashSet<String>>,
    /// The reads the running analyzer declares.
    reads: Mutex<Vec<ReadDescriptor>>,
    /// The records reads see ([`Harness::upstream`]).
    upstream: Mutex<Vec<records::UpstreamRecord>>,
    blobs: Mutex<records::Blobs>,
    services: Mutex<services::Services>,
    mounts: Mutex<Vec<ViewMount>>,
    files: Mutex<HashMap<String, (PathBuf, FileInfo)>>,
    output: Mutex<TestRun>,
}

/// What one fixture run looks at.
struct Prepared {
    target: TargetInfo,
    view: Option<ViewInfo>,
    inputs: Vec<FileInfo>,
}

impl FixtureHost {
    /// Mounts the fixture's view and names its target.
    fn mount(&self, fixture: &Fixture) -> Result<(TargetInfo, Option<ViewInfo>)> {
        let (mounts, target, view) = match fixture {
            Fixture::System {
                family,
                root,
                mounts,
            } => {
                let mut table = vec![ViewMount {
                    path: String::new(),
                    root: "part:0".to_owned(),
                    directory: root.clone(),
                }];
                for (index, (path, directory)) in mounts.iter().enumerate() {
                    table.push(ViewMount {
                        path: path.clone(),
                        root: format!("part:{}", index + 1),
                        directory: directory.clone(),
                    });
                }
                let id = format!("{family}@part:0");
                let label = format!("{family} fixture");
                let view = ViewInfo {
                    view_id: "view-test".to_owned(),
                    label: label.clone(),
                    system: Some(SystemInfo {
                        id: id.clone(),
                        family: family.clone(),
                        product: label.clone(),
                        version: None,
                        root: "part:0".to_owned(),
                    }),
                    mounts: table.iter().map(mount_info).collect(),
                };
                let target = TargetInfo {
                    kind: system_kind(family),
                    id,
                    label,
                    parent: None,
                    root: String::new(),
                };
                (table, target, view)
            }
            Fixture::Evidence(volumes) => {
                let table: Vec<ViewMount> = volumes
                    .iter()
                    .map(|(key, directory)| ViewMount {
                        path: key.clone(),
                        root: key.clone(),
                        directory: directory.clone(),
                    })
                    .collect();
                let view = ViewInfo {
                    view_id: "view-test".to_owned(),
                    label: "evidence fixture".to_owned(),
                    system: None,
                    mounts: table.iter().map(mount_info).collect(),
                };
                let target = TargetInfo {
                    kind: EVIDENCE_TARGET.to_owned(),
                    id: String::new(),
                    label: view.label.clone(),
                    parent: None,
                    root: String::new(),
                };
                (table, target, view)
            }
            Fixture::Target { kind, on, root } => {
                let (parent, view) = self.mount(on)?;
                let Some((_, mount, relative)) = self.resolve(root)? else {
                    return Err(Error::not_found(root.clone()));
                };
                let target = TargetInfo {
                    kind: kind.clone(),
                    id: format!("{kind}@{}/{relative}", mount.root),
                    label: format!("{kind} {root}"),
                    parent: (!parent.id.is_empty()).then_some(parent.id),
                    root: root.clone(),
                };
                return Ok((target, view));
            }
            Fixture::Files(paths) => {
                let label = paths
                    .first()
                    .map(|path| path_name(path))
                    .unwrap_or_default();
                let target = TargetInfo {
                    kind: FILE_TARGET.to_owned(),
                    id: format!("file:{label}"),
                    label,
                    parent: None,
                    root: String::new(),
                };
                return Ok((target, None));
            }
        };
        *lock(&self.mounts) = mounts;
        Ok((target, Some(view)))
    }

    fn prepare(&self, fixture: &Fixture, inputs: &[&str]) -> Result<Prepared> {
        lock(&self.files).clear();
        let (target, view) = self.mount(fixture)?;
        if let Fixture::Files(paths) = fixture {
            let inputs = paths
                .iter()
                .map(|path| self.register(path, None, "files", path_name(path)))
                .collect::<Result<Vec<_>>>()?;
            return Ok(Prepared {
                target,
                view,
                inputs,
            });
        }
        let mut files = Vec::new();
        if !inputs.is_empty() {
            let globs = inputs
                .iter()
                .map(|pattern| Glob::new(pattern).map_err(Error::invalid_params))
                .collect::<Result<Vec<_>>>()?;
            for path in self.walk("", &globs)? {
                files.push(self.open(&path)?.ok_or_else(|| Error::not_found(path))?);
            }
        }
        Ok(Prepared {
            target,
            view,
            inputs: files,
        })
    }

    /// The local path and owning mount of a view path.
    fn resolve(&self, path: &str) -> Result<Option<(PathBuf, ViewMount, String)>> {
        let parts: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
        if parts.iter().any(|part| *part == ".." || *part == ".") {
            return Err(Error::new(
                "VIEW_PATH_INVALID",
                "paths must stay inside the view",
            ));
        }
        let mounts = lock(&self.mounts).clone();
        let best = mounts
            .iter()
            .filter(|mount| {
                let prefix: Vec<&str> = mount
                    .path
                    .split('/')
                    .filter(|part| !part.is_empty())
                    .collect();
                parts.len() >= prefix.len()
                    && prefix.iter().zip(&parts).all(|(left, right)| left == right)
            })
            .max_by_key(|mount| {
                mount
                    .path
                    .split('/')
                    .filter(|part| !part.is_empty())
                    .count()
            });
        let Some(mount) = best else {
            return Ok(None);
        };
        let depth = mount
            .path
            .split('/')
            .filter(|part| !part.is_empty())
            .count();
        let relative = parts[depth..].join("/");
        let local = parts[depth..]
            .iter()
            .fold(mount.directory.clone(), |path, part| path.join(part));
        Ok(Some((local, mount.clone(), relative)))
    }

    /// The names below `path` that lead to mounts, whether the directory exists
    /// or only mounts make it one.
    fn mount_names(&self, path: &str) -> BTreeSet<String> {
        let path = path.trim_matches('/');
        lock(&self.mounts)
            .iter()
            .filter_map(|mount| {
                let below = match path {
                    "" => mount.path.as_str(),
                    path => mount.path.strip_prefix(path)?.strip_prefix('/')?,
                };
                below.split('/').next().map(str::to_owned)
            })
            .filter(|name| !name.is_empty())
            .collect()
    }

    fn stat(&self, path: &str) -> Result<Option<NodeInfo>> {
        if let Some((local, mount, relative)) = self.resolve(path)? {
            if let Ok(metadata) = fs::metadata(&local) {
                return Ok(Some(NodeInfo {
                    address: Some(NodeAddress {
                        root: mount.root,
                        path: relative,
                        node_id: None,
                    }),
                    ..node_info(path_name(&local), &metadata)
                }));
            }
        }
        let name = path.trim_matches('/').rsplit('/').next();
        Ok((!self.mount_names(path).is_empty()).then(|| dir_node(name.unwrap_or_default())))
    }

    fn list(&self, path: &str) -> Result<Vec<NodeInfo>> {
        let mounts = self.mount_names(path);
        let entries = self
            .resolve(path)?
            .and_then(|(local, _, _)| fs::read_dir(local).ok());
        if entries.is_none() && mounts.is_empty() {
            return Err(Error::new(
                "VIEW_PATH_NOT_FOUND",
                format!("{path} is not a directory"),
            ));
        }
        let mut nodes = Vec::new();
        for entry in entries.into_iter().flatten() {
            let entry = entry?;
            nodes.push(node_info(
                entry.file_name().to_string_lossy().into_owned(),
                &entry.metadata()?,
            ));
        }
        for name in mounts {
            if !nodes.iter().any(|node| node.name == name) {
                nodes.push(dir_node(&name));
            }
        }
        nodes.sort_by(|left, right| left.name.cmp(&right.name));
        Ok(nodes)
    }

    fn open(&self, path: &str) -> Result<Option<FileInfo>> {
        let Some((local, mount, relative)) = self.resolve(path)? else {
            return Ok(None);
        };
        match fs::metadata(&local) {
            Ok(metadata) if metadata.is_file() => {
                let info = self.register(&local, Some(path), &mount.root, path_name(&local))?;
                let mut files = lock(&self.files);
                if let Some((_, registered)) = files.get_mut(&info.file_id) {
                    registered.root_path = Some(relative.clone());
                }
                Ok(Some(FileInfo {
                    root_path: Some(relative),
                    ..info
                }))
            }
            Ok(_) => Err(Error::new(
                "VIEW_NOT_A_FILE",
                format!("{path} is not a file"),
            )),
            Err(_) => Ok(None),
        }
    }

    fn register(
        &self,
        local: &Path,
        view_path: Option<&str>,
        root: &str,
        name: String,
    ) -> Result<FileInfo> {
        let metadata = fs::metadata(local)?;
        let mut files = lock(&self.files);
        let file_id = format!("file-{}", files.len() + 1);
        let info = FileInfo {
            file_id: file_id.clone(),
            name,
            size: metadata.len(),
            mime: None,
            view_path: view_path.map(str::to_owned),
            root: Some(root.to_owned()),
            root_path: view_path.map(str::to_owned),
            node_id: None,
            deleted: false,
            timestamps: Timestamps::default(),
        };
        files.insert(file_id, (local.to_path_buf(), info.clone()));
        Ok(info)
    }

    fn walk(&self, start: &str, globs: &[Glob]) -> Result<Vec<String>> {
        let mut found = Vec::new();
        let mut stack = vec![start.trim_matches('/').to_owned()];
        while let Some(directory) = stack.pop() {
            for node in self.list(&directory)? {
                let path = if directory.is_empty() {
                    node.name.clone()
                } else {
                    format!("{directory}/{}", node.name)
                };
                match node.kind.as_str() {
                    "dir" if globs.iter().any(|glob| glob.may_match_below(&path)) => {
                        stack.push(path)
                    }
                    "file" if globs.iter().any(|glob| glob.matches(&path)) => found.push(path),
                    _ => {}
                }
            }
        }
        found.sort();
        Ok(found)
    }

    fn read(&self, file_id: &str, offset: u64, length: u64) -> Result<Vec<u8>> {
        use std::io::{Read, Seek, SeekFrom};
        let (path, info) = lock(&self.files)
            .get(file_id)
            .cloned()
            .ok_or_else(|| Error::new("INVALID_FILE_HANDLE", "unknown file handle"))?;
        if length > protocol::MAX_READ {
            return Err(Error::new("RESOURCE_LIMIT", "read exceeds 4 MiB"));
        }
        let available = info.size.saturating_sub(offset).min(length);
        let mut file = fs::File::open(path)?;
        file.seek(SeekFrom::Start(offset))?;
        let mut bytes = vec![0; available as usize];
        file.read_exact(&mut bytes)?;
        Ok(bytes)
    }

    fn emit(&self, batch: EmitBatch) -> Result<EmitAck> {
        let schemas = lock(&self.schemas);
        let emits = lock(&self.emits);
        let mut output = lock(&self.output);
        let count = batch.records.len() as u64;
        for record in batch.records {
            if !emits.contains(&record.record_type) {
                return Err(Error::new(
                    "UNDECLARED_RECORD_TYPE",
                    record.record_type.clone(),
                ));
            }
            let schema = schemas
                .get(&record.record_type)
                .ok_or_else(|| Error::new("UNKNOWN_RECORD_TYPE", record.record_type.clone()))?;
            schema
                .validate_values(&record.values)
                .map_err(|message| Error::new("INVALID_RECORD", message))?;
            let blobs = lock(&self.blobs);
            for (field, value) in schema.fields.iter().zip(&record.values) {
                if field.kind != FieldKind::Blob || value.is_nil() {
                    continue;
                }
                let id = value
                    .as_map()
                    .and_then(|pairs| {
                        pairs
                            .iter()
                            .find_map(|(key, item)| (key.as_str() == Some("blob")).then_some(item))
                    })
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if !blobs.is_complete(id) {
                    return Err(Error::new(
                        "INVALID_RECORD",
                        format!(
                            "{}.{} names no complete blob of this run",
                            record.record_type, field.id
                        ),
                    ));
                }
            }
            drop(blobs);
            output.records.push(TestRecord {
                title: record
                    .title
                    .clone()
                    .unwrap_or_else(|| schema.render_title(&record.values)),
                values: schema
                    .fields
                    .iter()
                    .zip(record.values)
                    .map(|(field, value)| (field.id.clone(), value))
                    .collect(),
                record_type: record.record_type,
                severity: record.severity,
                sources: record.sources,
            });
        }
        Ok(EmitAck { accepted: count })
    }

    fn answer(&self, method: &str, params: &[u8]) -> Result<Value> {
        match method {
            method::RUN_EMIT => protocol::to_value(&self.emit(protocol::decode(params)?)?),
            method::RUN_WARN => {
                let warning: RunWarn = protocol::decode(params)?;
                let file = warning.file_id.and_then(|file_id| {
                    lock(&self.files)
                        .get(&file_id)
                        .map(|(_, info)| info.name.clone())
                });
                lock(&self.output)
                    .warnings
                    .push((warning.code, warning.message, file));
                Ok(Value::Nil)
            }
            method::RUN_PROGRESS => {
                let progress: RunProgress = protocol::decode(params)?;
                lock(&self.output).progress.push(progress.current);
                Ok(Value::Nil)
            }
            method::RUN_BLOB => protocol::to_value(&self.put_blob(protocol::decode(params)?)?),
            method::RECORDS_READ => protocol::to_value(&self.read_page(protocol::decode(params)?)?),
            method::FILE_READ => {
                let read: FileRead = protocol::decode(params)?;
                Ok(Value::Binary(self.read(
                    &read.file_id,
                    read.offset,
                    read.length,
                )?))
            }
            method::FILE_READV => {
                let read: FileReadv = protocol::decode(params)?;
                Ok(Value::Array(
                    read.ranges
                        .iter()
                        .map(|(offset, length)| {
                            self.read(&read.file_id, *offset, *length)
                                .map(Value::Binary)
                        })
                        .collect::<Result<Vec<_>>>()?,
                ))
            }
            method::FILE_MATERIALIZE => {
                let handle: FileHandleId = protocol::decode(params)?;
                let (path, info) = lock(&self.files)
                    .get(&handle.file_id)
                    .cloned()
                    .ok_or_else(|| Error::new("INVALID_FILE_HANDLE", "unknown file handle"))?;
                protocol::to_value(&Lease {
                    lease_id: format!("lease-{}", handle.file_id),
                    path: path.to_string_lossy().into_owned(),
                    size: info.size,
                })
            }
            method::FILE_RELEASE => Ok(Value::Nil),
            method::VIEW_STAT => {
                let request: ViewPath = protocol::decode(params)?;
                protocol::to_value(&self.stat(&request.path)?)
            }
            method::VIEW_LIST => {
                let request: ViewList = protocol::decode(params)?;
                let nodes = self.list(&request.path)?;
                let total = nodes.len() as u64;
                protocol::to_value(&NodePage {
                    nodes: nodes
                        .into_iter()
                        .skip(request.skip as usize)
                        .take(request.limit.min(protocol::MAX_LIST_PAGE) as usize)
                        .collect(),
                    total,
                })
            }
            method::VIEW_OPEN => {
                let request: ViewPath = protocol::decode(params)?;
                protocol::to_value(&self.open(&request.path)?)
            }
            method::VIEW_FIND => {
                let request: ViewFind = protocol::decode(params)?;
                let globs = request
                    .patterns
                    .iter()
                    .map(|pattern| Glob::new(pattern).map_err(Error::invalid_params))
                    .collect::<Result<Vec<_>>>()?;
                let paths = self.walk("", &globs)?;
                protocol::to_value(&FindPage {
                    visited: paths.len() as u64,
                    paths,
                    cursor: None,
                })
            }
            other if crate::services::wire::service_of(other).is_some() => {
                self.answer_service(other, params)
            }
            other => Err(Error::new("METHOD_NOT_FOUND", other)),
        }
    }
}

fn mount_info(mount: &ViewMount) -> MountInfo {
    MountInfo {
        path: mount.path.clone(),
        root: mount.root.clone(),
        source: "fixture".to_owned(),
    }
}

fn path_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn dir_node(name: &str) -> NodeInfo {
    NodeInfo {
        name: name.to_owned(),
        kind: "dir".to_owned(),
        size: 0,
        deleted: false,
        link_target: None,
        timestamps: Timestamps::default(),
        address: None,
    }
}

fn node_info(name: String, metadata: &fs::Metadata) -> NodeInfo {
    NodeInfo {
        name,
        kind: if metadata.is_dir() {
            "dir"
        } else if metadata.is_file() {
            "file"
        } else {
            "other"
        }
        .to_owned(),
        size: if metadata.is_file() {
            metadata.len()
        } else {
            0
        },
        deleted: false,
        link_target: None,
        timestamps: Timestamps::default(),
        address: None,
    }
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

unsafe extern "C" fn host_call(
    context: *mut c_void,
    method: Bytes,
    params: Bytes,
    out: *mut Buffer,
) -> i32 {
    let host = unsafe { &*context.cast::<FixtureHost>() };
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        let method = std::str::from_utf8(unsafe { method.as_slice() })
            .map_err(|_| Error::invalid_params("method name is not UTF-8"))?;
        host.answer(method, unsafe { params.as_slice() })
    }));
    unsafe { crate::runtime::reply(out, outcome) }
}

unsafe extern "C" fn host_free(_context: *mut c_void, buffer: *mut Buffer) {
    if !buffer.is_null() {
        unsafe { (*buffer).free_vec() };
    }
}

unsafe extern "C" fn host_log(_context: *mut c_void, _level: u32, message: Bytes) {
    let message = String::from_utf8_lossy(unsafe { message.as_slice() });
    eprintln!("plugin log: {message}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Analyzer, Record, Run};

    #[derive(Record)]
    #[record(
        id = "test.user",
        label = "用户",
        title = "{name} ({uid})",
        icon = "icons/example.svg"
    )]
    struct User {
        #[field(label = "用户名", key)]
        name: String,
        #[field(label = "UID")]
        uid: i64,
        #[field(label = "主目录", kind = "path")]
        home: Option<String>,
    }

    #[derive(Record)]
    #[record(
        id = "test.history",
        label = "历史命令",
        icon = "icons/example.svg",
        group = "user"
    )]
    struct History {
        #[field(label = "用户", key)]
        user: String,
        #[field(label = "命令")]
        command: String,
        #[field(label = "行号")]
        line: u64,
    }

    #[derive(Record)]
    #[record(id = "test.undeclared", label = "未注册")]
    struct Undeclared {
        #[field(label = "值")]
        value: String,
    }

    #[derive(Record)]
    #[record(
        id = "test.message",
        label = "短信",
        icon = "icons/example.svg",
        group = "folder",
        deleted = "removed",
        messages(body = "content", time = "time", sender = "number", outgoing = "sent")
    )]
    #[allow(dead_code)]
    struct Message {
        #[field(label = "号码")]
        number: String,
        #[field(label = "内容")]
        content: String,
        #[field(label = "时间")]
        time: Option<crate::Timestamp>,
        #[field(label = "发出", hidden)]
        sent: bool,
        #[field(label = "文件夹")]
        folder: String,
        #[field(label = "已删除", hidden)]
        removed: bool,
    }

    #[test]
    fn derived_records_carry_their_icon_and_presentation_roles() {
        let schema = Message::schema();
        schema.validate().expect("valid schema");
        assert_eq!(
            (
                schema.icon.as_deref(),
                schema.group.as_deref(),
                schema.deleted.as_deref(),
                schema.messages
            ),
            (
                Some(crate::icon::EXAMPLE_ICON),
                Some("folder"),
                Some("removed"),
                Some(
                    crate::MessageLayout::new("content")
                        .time("time")
                        .sender("number")
                        .outgoing("sent")
                )
            )
        );
        assert!(Undeclared::schema().icon.is_none());
    }

    fn users(run: &Run) -> Result<()> {
        let view = run.require_view()?;
        let passwd = view
            .open("etc/passwd")?
            .ok_or_else(|| Error::not_found("etc/passwd"))?;
        for (index, line) in passwd.read_lines(1 << 20)?.iter().enumerate() {
            let parts: Vec<&str> = line.split(':').collect();
            if parts.len() < 7 {
                run.warn_file(
                    &passwd,
                    "MALFORMED_LINE",
                    format!("第 {} 行字段不足", index + 1),
                )?;
                continue;
            }
            let home = parts[5].trim_start_matches('/');
            run.record(&User {
                name: parts[0].to_owned(),
                uid: parts[2].parse().unwrap_or(-1),
                home: Some(parts[5].to_owned()),
            })
            .from(&passwd)
            .note(format!("第 {} 行", index + 1))
            .emit()?;
            if let Some(history) = view.open(&format!("{home}/.bash_history"))? {
                for (number, command) in history.read_lines(1 << 20)?.iter().enumerate() {
                    run.emit_from(
                        &history,
                        &History {
                            user: parts[0].to_owned(),
                            command: command.clone(),
                            line: number as u64 + 1,
                        },
                    )?;
                }
            }
        }
        let hostname = view.read_text("etc/hostname", 256)?.unwrap_or_default();
        run.provide("hostname", hostname.trim())?;
        run.progress(1, Some(1), None)?;
        run.set_summary(format!("{} records", run.emitted()));
        Ok(())
    }

    fn inputs(run: &Run) -> Result<()> {
        for input in run.inputs() {
            run.record(&History {
                user: input.name().to_owned(),
                command: input.read_text(64)?,
                line: 1,
            })
            .from(input)
            .at(0, input.size())
            .emit()?;
        }
        Ok(())
    }

    fn undeclared(run: &Run) -> Result<()> {
        run.emit(&Undeclared {
            value: "x".to_owned(),
        })
    }

    fn test_plugin() -> Plugin {
        Plugin::new("org.test.harness")
            .name("测试")
            .icon(crate::icon::EXAMPLE_ICON)
            .analyzer(
                Analyzer::new("users", users)
                    .label("用户")
                    .target("os.linux")
                    .emits::<User>()
                    .emits::<History>()
                    .provides(["hostname"]),
            )
            .analyzer(
                Analyzer::new("inputs", inputs)
                    .label("输入")
                    .target("evidence")
                    .inputs(["**/*_can.asc"])
                    .emits::<History>(),
            )
            .analyzer(
                Analyzer::new("undeclared", undeclared)
                    .label("未声明")
                    .target("file")
                    .emits::<User>(),
            )
    }

    fn write(path: &Path, content: &str) {
        fs::create_dir_all(path.parent().expect("parent")).expect("directories");
        fs::write(path, content).expect("fixture file");
    }

    #[test]
    fn the_descriptor_lists_analyzers_and_what_they_emit() {
        let harness = Harness::new(test_plugin);
        let descriptor = harness.descriptor();
        assert_eq!(descriptor.id, "org.test.harness");
        assert_eq!(
            descriptor
                .analyzers
                .iter()
                .map(|analyzer| (analyzer.id.as_str(), analyzer.emits.join(",")))
                .collect::<Vec<_>>(),
            vec![
                ("users", "test.user,test.history,profile.fact".to_owned()),
                ("inputs", "test.history".to_owned()),
                ("undeclared", "test.user".to_owned()),
            ]
        );
        assert_eq!(
            descriptor
                .records
                .iter()
                .map(|schema| schema.record_type.as_str())
                .collect::<Vec<_>>(),
            vec!["profile.fact", "test.user", "test.history"]
        );
        assert_eq!(descriptor.hash, descriptor.compute_hash());
        assert_eq!(
            User::schema().fields[2].kind,
            crate::schema::FieldKind::Path
        );
    }

    #[test]
    fn snapshots_are_stable_text_of_what_a_run_reported() {
        let root = tempfile::tempdir().expect("root");
        write(
            &root.path().join("etc/passwd"),
            "root:x:0:0:root:/root:/bin/bash\nbroken\n",
        );
        write(&root.path().join("etc/hostname"), "forensic-box\n");
        write(&root.path().join("root/.bash_history"), "echo \"hi\"\n");
        let snapshot = || {
            Harness::new(test_plugin)
                .run("users", Fixture::system("linux", root.path()))
                .expect("run")
                .snapshot()
        };
        let first = snapshot();
        assert_eq!(first, snapshot(), "the same run gives the same text");
        for line in [
            "warning MALFORMED_LINE \"passwd\": \"第 2 行字段不足\"\n",
            "test.user \"root (0)\"\n  home = \"/root\"\n  name = \"root\"\n  uid = 0\n  from \"part:0/etc/passwd\" (\"第 1 行\")\n",
            "  command = \"echo \\\"hi\\\"\"\n",
        ] {
            assert!(first.contains(line), "{line:?} in\n{first}");
        }
        assert!(!first.contains("progress"), "{first}");
    }

    #[test]
    fn system_runs_read_through_mounts_and_keep_provenance() {
        let root = tempfile::tempdir().expect("root");
        let home = tempfile::tempdir().expect("home");
        write(
            &root.path().join("etc/passwd"),
            "root:x:0:0:root:/root:/bin/bash\nbroken\nkali:x:1000:1000::/home/kali:/bin/zsh\n",
        );
        write(&root.path().join("etc/hostname"), "forensic-box\n");
        write(&root.path().join("root/.bash_history"), "id\n");
        write(&home.path().join("kali/.bash_history"), "ls\nsudo -i\n");
        let harness = Harness::new(test_plugin);
        let run = harness
            .run(
                "users",
                Fixture::system("linux", root.path()).mount("home", home.path()),
            )
            .expect("run");
        assert_eq!(
            run.counts(),
            BTreeMap::from([
                ("profile.fact".to_owned(), 1),
                ("test.history".to_owned(), 3),
                ("test.user".to_owned(), 2),
            ])
        );
        let kali = &run.of_type("test.user")[1];
        assert_eq!(kali.title, "kali (1000)");
        assert_eq!(kali.sources[0].root.as_deref(), Some("part:0"));
        assert_eq!(kali.sources[0].path.as_deref(), Some("etc/passwd"));
        assert_eq!(kali.sources[0].note.as_deref(), Some("第 3 行"));
        let sudo = run
            .of_type("test.history")
            .into_iter()
            .find(|record| record.text("command") == Some("sudo -i"))
            .expect("history from the mounted /home");
        assert_eq!(sudo.sources[0].root.as_deref(), Some("part:1"));
        assert_eq!(sudo.sources[0].path.as_deref(), Some("kali/.bash_history"));
        assert_eq!(sudo.int("line"), Some(2));
        assert_eq!(
            run.of_type("profile.fact")[0].text("value"),
            Some("forensic-box")
        );
        assert_eq!(
            run.warnings,
            vec![(
                "MALFORMED_LINE".to_owned(),
                "第 2 行字段不足".to_owned(),
                Some("passwd".to_owned())
            )]
        );
        assert_eq!(run.progress, vec![1]);
        assert_eq!(run.summary.as_deref(), Some("6 records"));
    }

    #[test]
    fn mounts_show_below_directories_the_system_volume_lacks() {
        let root = tempfile::tempdir().expect("root");
        let home = tempfile::tempdir().expect("home");
        write(&root.path().join("etc/hostname"), "box\n");
        write(&home.path().join("kali/notes"), "");
        let harness = Harness::new(test_plugin);
        harness
            .host
            .mount(&Fixture::system("linux", root.path()).mount("srv/home", home.path()))
            .expect("view");
        let names = |path| -> Vec<String> {
            let nodes = harness.host.list(path).expect("directory");
            nodes.into_iter().map(|node| node.name).collect()
        };
        assert_eq!(names(""), vec!["etc", "srv"]);
        assert_eq!(names("srv"), vec!["home"]);
        let srv = harness.host.stat("srv").expect("stat").expect("node");
        assert_eq!(srv.kind, "dir");
        let notes = [Glob::new("srv/*/kali/*").expect("pattern")];
        assert_eq!(
            harness.host.walk("", &notes).expect("paths"),
            vec!["srv/home/kali/notes"]
        );
        assert!(harness.host.list("srv/other").is_err());
        assert_eq!(harness.host.stat("srv/other").expect("stat"), None);
    }

    #[test]
    fn declared_inputs_and_file_runs_attach_their_files() {
        let volume = tempfile::tempdir().expect("volume");
        write(
            &volume.path().join("data/log/canbus/adas_can.asc"),
            "base hex",
        );
        write(&volume.path().join("data/log/other.txt"), "ignored");
        let harness = Harness::new(test_plugin);
        let run = harness
            .run("inputs", Fixture::evidence(&[("part:1", volume.path())]))
            .expect("run");
        assert_eq!(run.count("test.history"), 1);
        let record = &run.records[0];
        assert_eq!(record.text("command"), Some("base hex"));
        assert_eq!(
            record.sources[0],
            SourceRef {
                root: Some("part:1".to_owned()),
                path: Some("data/log/canbus/adas_can.asc".to_owned()),
                node_id: None,
                offset: Some(0),
                length: Some(8),
                note: None,
            }
        );

        let file = volume.path().join("data/log/other.txt");
        let run = harness
            .run("inputs", Fixture::files(&[file.as_path()]))
            .expect("file run");
        assert_eq!(run.records[0].text("user"), Some("other.txt"));
    }

    #[test]
    fn undeclared_record_types_fail_the_run() {
        let harness = Harness::new(test_plugin);
        let error = harness
            .run("undeclared", Fixture::files(&[]))
            .expect_err("undeclared type");
        assert_eq!(error.code, "UNDECLARED_RECORD_TYPE");
        let error = harness
            .run("missing", Fixture::files(&[]))
            .expect_err("unknown analyzer");
        assert_eq!(error.code, "INVALID_ANALYZER");
    }

    #[derive(Record)]
    #[record(id = "test.profile", label = "配置", icon = "icons/example.svg")]
    struct DemoProfile {
        #[field(label = "名称", key)]
        name: String,
        #[field(label = "目标")]
        target: String,
    }

    fn profile(run: &Run) -> Result<()> {
        let view = run.require_view()?;
        let prefs = run.target_path("prefs.json");
        if !view.exists(&prefs)? {
            return Err(Error::not_found(prefs));
        }
        for input in run.inputs() {
            run.record(&DemoProfile {
                name: input.read_text(64)?.trim().to_owned(),
                target: run.target().kind.clone(),
            })
            .from(input)
            .emit()?;
        }
        Ok(())
    }

    fn detecting_plugin() -> Plugin {
        Plugin::new("org.test.detecting")
            .name("探测")
            .icon(crate::icon::EXAMPLE_ICON)
            .detector(
                crate::Detector::new("app.demo")
                    .on("os.linux")
                    .roots(["home/*/.demo/*"])
                    .marker("prefs.json")
                    .label("Demo {1}/{2}"),
            )
            .detector(
                crate::Detector::new("app.windows_only")
                    .on("os.windows")
                    .roots(["Users/*"])
                    .label("Windows {1}"),
            )
            .analyzer(
                Analyzer::new("profile", profile)
                    .label("配置")
                    .target("app.demo")
                    .inputs(["prefs.json"])
                    .emits::<DemoProfile>(),
            )
    }

    #[test]
    fn detectors_find_targets_and_analyzers_run_under_their_root() {
        let root = tempfile::tempdir().expect("root");
        write(
            &root.path().join("home/kali/.demo/main/prefs.json"),
            "main\n",
        );
        write(
            &root.path().join("home/kali/.demo/old/notes.txt"),
            "no marker",
        );
        write(
            &root.path().join("home/root/.demo/work/prefs.json"),
            "work\n",
        );
        let harness = Harness::new(detecting_plugin);
        assert_eq!(harness.descriptor().detectors.len(), 2);
        let system = Fixture::system("linux", root.path());
        let found = harness.detect(&system).expect("detect");
        assert_eq!(
            found,
            vec![
                FoundTarget {
                    kind: "app.demo".to_owned(),
                    root: "home/kali/.demo/main".to_owned(),
                    label: "Demo kali/main".to_owned(),
                },
                FoundTarget {
                    kind: "app.demo".to_owned(),
                    root: "home/root/.demo/work".to_owned(),
                    label: "Demo root/work".to_owned(),
                },
            ]
        );
        let target = system.target("app.demo", &found[0].root);
        assert_eq!(target.kind(), "app.demo");
        let run = harness.run("profile", target).expect("run");
        assert_eq!(
            run.of_type("test.profile")
                .iter()
                .map(|record| (record.text("name"), record.text("target")))
                .collect::<Vec<_>>(),
            vec![(Some("main"), Some("app.demo"))]
        );
    }
}
