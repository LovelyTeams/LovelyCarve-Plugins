use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use crate::{
    analyzer::Analyzer,
    descriptor::{
        Descriptor, FilesystemDescriptor, Permission, PluginRequirement, Requirements, FORMAT,
    },
    detector::Detector,
    record::{profile_fact_schema, Record},
    schema::RecordSchema,
    FileSystemParser,
};

/// SDK version written into every descriptor.
pub const SDK_VERSION: &str = env!("CARGO_PKG_VERSION");

/// What the plugin crate's `Cargo.toml` says about the package;
/// [`crate::export_plugin!`] reads it at compile time.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PackageInfo {
    pub version: &'static str,
    pub license: Option<&'static str>,
}

impl PackageInfo {
    /// The package information of tests that build a plugin by hand.
    pub const TEST: Self = Self {
        version: "0.0.0",
        license: None,
    };
}

/// A plugin: its identity, its analyzers and the record types they emit.
/// The constructor passed to [`crate::export_plugin!`] builds one per
/// instance; [`Plugin::descriptor`] turns it into the package descriptor
/// (`plugin.json`). The plugin and each of its record types carry an SVG
/// icon compiled into the library ([`crate::icon`]).
pub struct Plugin {
    pub(crate) id: String,
    name: String,
    description: Option<String>,
    publisher: Option<String>,
    memory: Option<String>,
    permissions: Vec<Permission>,
    requires_host: Option<String>,
    services: Vec<String>,
    pub(crate) icon: String,
    pub(crate) records: Vec<RecordSchema>,
    pub(crate) analyzers: Vec<Analyzer>,
    detectors: Vec<Detector>,
    pub(crate) parsers: Vec<Box<dyn FileSystemParser>>,
    /// Record types registered twice with different schemas.
    conflicts: Vec<String>,
    /// The SDK a declarative package was built with, which the shared
    /// executor reports instead of its own ([`crate::declarative`]).
    pub(crate) sdk: Option<String>,
}

impl Plugin {
    pub fn new(id: impl Into<String>) -> Self {
        let id = id.into();
        Self {
            name: id.clone(),
            id,
            description: None,
            publisher: None,
            memory: None,
            permissions: Vec::new(),
            requires_host: None,
            services: Vec::new(),
            icon: String::new(),
            records: vec![profile_fact_schema()],
            analyzers: Vec::new(),
            detectors: Vec::new(),
            parsers: Vec::new(),
            conflicts: Vec::new(),
            sdk: None,
        }
    }

    /// The default (Chinese) display name; `plugin.name` in a locale file
    /// translates it.
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    /// One line on what the plugin does (`plugin.description` translates
    /// it).
    pub fn description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    pub fn publisher(mut self, publisher: impl Into<String>) -> Self {
        self.publisher = Some(publisher.into());
        self
    }

    /// The memory limit of the plugin process (`512MiB`, `1GiB`; 2 GiB by
    /// default).
    pub fn memory(mut self, memory: impl Into<String>) -> Self {
        self.memory = Some(memory.into());
        self
    }

    pub fn permission(mut self, permission: Permission) -> Self {
        if !self.permissions.contains(&permission) {
            self.permissions.push(permission);
        }
        self
    }

    /// A semantic version requirement on LovelyCarve (`>=1.7.0`), for a
    /// plugin that needs something a newer release added.
    pub fn requires_host(mut self, requirement: impl Into<String>) -> Self {
        self.requires_host = Some(requirement.into());
        self
    }

    /// Declares a host service the plugin calls (`sqlite@1`, `text@1`,
    /// `plist@1`, `registry@1`); the host serves only the declared ones.
    pub fn uses(mut self, service: impl Into<String>) -> Self {
        let service = service.into();
        if !self.services.contains(&service) {
            self.services.push(service);
        }
        self
    }

    /// Sets the plugin's icon, an SVG document compiled into the library:
    /// `.icon(include_str!("../icons/plugin.svg"))`. Required.
    pub fn icon(mut self, svg: impl Into<String>) -> Self {
        self.icon = svg.into();
        self
    }

    /// Registers a record type no analyzer names with
    /// [`Analyzer::emits`].
    pub fn record<R: Record>(self) -> Self {
        self.schema(R::schema())
    }

    /// Registers a run-time schema (for [`crate::DynamicRecord`]); analyzers
    /// declare it with [`Analyzer::emits_type`].
    pub fn schema(mut self, schema: RecordSchema) -> Self {
        self.register(schema);
        self
    }

    /// Adds an analyzer and the record types it emits.
    pub fn analyzer(mut self, analyzer: Analyzer) -> Self {
        for schema in analyzer.schemas.clone() {
            self.register(schema);
        }
        self.analyzers.push(analyzer);
        self
    }

    /// Adds a detector: the rule that finds targets of its kind for
    /// analyzers ([`crate::detector`]).
    pub fn detector(mut self, detector: Detector) -> Self {
        self.detectors.push(detector);
        self
    }

    pub fn filesystem(mut self, parser: impl FileSystemParser + 'static) -> Self {
        self.parsers.push(Box::new(parser));
        self
    }

    fn register(&mut self, schema: RecordSchema) {
        match self
            .records
            .iter()
            .find(|known| known.record_type == schema.record_type)
        {
            Some(known) if *known == schema => {}
            Some(_) => self.conflicts.push(schema.record_type),
            None => self.records.push(schema),
        }
    }

    /// The package descriptor of this plugin, its hash included. The
    /// `library` is left for the build to fill in.
    pub fn descriptor(&self, package: &PackageInfo) -> Descriptor {
        self.descriptor_of(package.version, package.license)
    }

    /// [`Plugin::descriptor`] of a package whose version and license are
    /// only known at run time (a declarative package).
    pub fn descriptor_of(&self, version: &str, license: Option<&str>) -> Descriptor {
        let mut descriptor = Descriptor {
            format: FORMAT,
            id: self.id.clone(),
            name: self.name.clone(),
            version: version.to_owned(),
            description: self.description.clone(),
            publisher: self.publisher.clone(),
            license: license.map(str::to_owned),
            sdk: self.sdk.clone().unwrap_or_else(|| SDK_VERSION.to_owned()),
            requires: Requirements {
                host: self.requires_host.clone(),
                plugins: self.required_plugins(),
                services: self.services.clone(),
            },
            library: String::new(),
            memory: self.memory.clone(),
            permissions: self.permissions.clone(),
            icon: self.icon.clone(),
            analyzers: self
                .analyzers
                .iter()
                .map(|analyzer| analyzer.descriptor.clone())
                .collect(),
            detectors: self
                .detectors
                .iter()
                .map(|detector| detector.descriptor().clone())
                .collect(),
            filesystems: self
                .parsers
                .iter()
                .map(|parser| FilesystemDescriptor {
                    id: parser.filesystem().to_owned(),
                    priority: parser.priority(),
                })
                .collect(),
            records: self.records.clone(),
            hash: String::new(),
        };
        descriptor.hash = descriptor.compute_hash();
        descriptor
    }

    /// The packages the analyzers' reads name as providers, each once;
    /// requirements of one package from several reads are joined.
    fn required_plugins(&self) -> Vec<PluginRequirement> {
        let mut required: Vec<PluginRequirement> = Vec::new();
        for provider in self
            .analyzers
            .iter()
            .flat_map(|analyzer| &analyzer.descriptor.reads)
            .filter_map(|read| read.provided_by.as_ref())
            .filter(|provider| provider.id != self.id)
        {
            match required.iter_mut().find(|known| known.id == provider.id) {
                Some(known) if known.version != provider.version => {
                    known.version = format!("{}, {}", known.version, provider.version);
                }
                Some(_) => {}
                None => required.push(provider.clone()),
            }
        }
        required
    }

    /// Checks the descriptor ([`Descriptor::validate`]) and what only the
    /// builder sees (a record type registered twice with different
    /// schemas); a plugin that fails is refused at the handshake.
    pub fn validate(&self, package: &PackageInfo) -> Result<(), String> {
        if let Some(record_type) = self.conflicts.first() {
            return Err(format!(
                "record type {record_type} is registered twice with different schemas"
            ));
        }
        self.descriptor(package).validate()
    }

    pub(crate) fn schema_map(&self) -> Arc<HashMap<String, RecordSchema>> {
        Arc::new(
            self.records
                .iter()
                .map(|schema| (schema.record_type.clone(), schema.clone()))
                .collect(),
        )
    }

    /// The sources each analyzer reads, by analyzer id.
    pub(crate) fn read_sources(&self) -> HashMap<String, Arc<HashSet<String>>> {
        self.analyzers
            .iter()
            .map(|analyzer| {
                (
                    analyzer.descriptor.id.clone(),
                    Arc::new(
                        analyzer
                            .descriptor
                            .reads
                            .iter()
                            .map(|read| read.source.clone())
                            .collect(),
                    ),
                )
            })
            .collect()
    }

    /// The record types each analyzer may emit, by analyzer id.
    pub(crate) fn emitted_types(&self) -> HashMap<String, Arc<HashSet<String>>> {
        self.analyzers
            .iter()
            .map(|analyzer| {
                (
                    analyzer.descriptor.id.clone(),
                    Arc::new(analyzer.descriptor.emits.iter().cloned().collect()),
                )
            })
            .collect()
    }
}
