//! Packages without a library. `package.toml` declares the plugin, its
//! detectors, its record types and analyzers that each apply one engine
//! rule ([`crate::descriptor::Engine`]) to their input files. The build
//! turns it into `plugin.json` ([`Source::descriptor`], run by
//! `lc-plugin-host --declare`), and the shared executor library
//! `lovelycarve_declarative` runs it: [`entry`] reads the package the host
//! names in [`PACKAGE_ENV`] and turns every engine into the code of its
//! analyzer ([`plugin_of`]). A declarative package therefore goes through
//! the handshake, views, staging, publication and audit of any library,
//! and one package serves every platform.

use std::{
    path::Path,
    sync::{Arc, Mutex, OnceLock, PoisonError},
};

use crate::{
    abi::{self, HostApiV1, PluginApiV1},
    analyzer::Analyzer,
    descriptor::{self, Descriptor},
    detector::Detector,
    plugin::PackageInfo,
    Plugin,
};

mod engine;
mod source;
mod values;

pub use source::{Source, SOURCE_FILE};

/// The environment variable naming the package directory the shared
/// executor runs (set by the host when it starts `lc-plugin-host`).
pub const PACKAGE_ENV: &str = "LOVELYCARVE_PLUGIN_PACKAGE";

/// The descriptor of the package in `directory`: its built `plugin.json`,
/// or else its `package.toml`, built in memory.
pub fn load(directory: &Path) -> Result<Descriptor, String> {
    let built = directory.join(descriptor::FILE_NAME);
    if built.is_file() {
        let text = std::fs::read_to_string(&built)
            .map_err(|error| format!("{}: {error}", built.display()))?;
        let descriptor: Descriptor = serde_json::from_str(text.trim_start_matches('\u{feff}'))
            .map_err(|error| format!("{}: {error}", built.display()))?;
        return Ok(descriptor);
    }
    Source::load(directory)?.descriptor()
}

/// The plugin `descriptor` describes, every engine turned into the code of
/// its analyzer. It reports exactly `descriptor` (the hash is checked), so
/// the host's handshake accepts it.
pub fn plugin_of(descriptor: &Descriptor) -> Result<Plugin, String> {
    descriptor.validate()?;
    if !descriptor.is_declarative() {
        return Err(format!(
            "{} names a library: it is not a declarative package",
            descriptor.id
        ));
    }
    let mut plugin = Plugin::new(descriptor.id.clone()).name(descriptor.name.clone());
    // The icon as the package has it, like the records below: the builder
    // would rewrite the line breaks of a package an earlier SDK built from a
    // CRLF checkout, and its hash would no longer match.
    plugin.icon = descriptor.icon.clone();
    if let Some(description) = &descriptor.description {
        plugin = plugin.description(description.clone());
    }
    if let Some(publisher) = &descriptor.publisher {
        plugin = plugin.publisher(publisher.clone());
    }
    if let Some(memory) = &descriptor.memory {
        plugin = plugin.memory(memory.clone());
    }
    if let Some(host) = &descriptor.requires.host {
        plugin = plugin.requires_host(host.clone());
    }
    for permission in &descriptor.permissions {
        plugin = plugin.permission(*permission);
    }
    for service in &descriptor.requires.services {
        plugin = plugin.uses(service.clone());
    }
    for detector in &descriptor.detectors {
        plugin = plugin.detector(Detector(detector.clone()));
    }
    plugin.records = descriptor.records.clone();
    for analyzer in &descriptor.analyzers {
        let record_type = analyzer
            .engine_record_type()
            .ok_or_else(|| format!("analyzer {} emits no record type", analyzer.id))?;
        let schema = descriptor
            .record(record_type)
            .cloned()
            .ok_or_else(|| format!("record type {record_type} is not described"))?;
        let code = engine::EngineCode::new(analyzer, Arc::new(schema))
            .map_err(|message| format!("analyzer {}: {message}", analyzer.id))?;
        plugin.analyzers.push(Analyzer {
            descriptor: analyzer.clone(),
            schemas: Vec::new(),
            code: Box::new(code),
        });
    }
    plugin.sdk = Some(descriptor.sdk.clone());
    let described = plugin.descriptor_of(&descriptor.version, descriptor.license.as_deref());
    if !descriptor.hash.is_empty() && described.hash != descriptor.hash {
        return Err(format!(
            "{} was built for another executor; rebuild the package",
            descriptor.id
        ));
    }
    Ok(plugin)
}

/// The package [`plugin`] builds: loaded from [`PACKAGE_ENV`] by [`entry`],
/// or set by [`install`] (tests that run a package in the harness).
static CURRENT: Mutex<Option<Arc<Descriptor>>> = Mutex::new(None);

/// Makes `descriptor` the package [`plugin`] builds.
pub fn install(descriptor: Descriptor) {
    *CURRENT.lock().unwrap_or_else(PoisonError::into_inner) = Some(Arc::new(descriptor));
}

/// The plugin of the current package ([`install`]); an empty plugin, which
/// fails validation, when there is none or it is invalid.
pub fn plugin() -> Plugin {
    let current = CURRENT
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    match current.as_deref().map(plugin_of) {
        Some(Ok(plugin)) => plugin,
        Some(Err(message)) => {
            eprintln!("ERROR {message}");
            Plugin::new("invalid")
        }
        None => Plugin::new("invalid"),
    }
}

/// The package information the executor reports: the package's version
/// and license, kept for the life of the process.
static PACKAGE: OnceLock<Result<PackageInfo, String>> = OnceLock::new();

/// The package of this process: the one [`install`]ed (a host serving the
/// executor in process, in tests), else the one [`PACKAGE_ENV`] names.
fn load_package() -> Result<PackageInfo, String> {
    let installed = CURRENT
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone();
    let descriptor = match installed {
        Some(descriptor) => (*descriptor).clone(),
        None => {
            let directory = std::env::var_os(PACKAGE_ENV)
                .ok_or_else(|| format!("{PACKAGE_ENV} names no package directory"))?;
            load(Path::new(&directory))?
        }
    };
    plugin_of(&descriptor)?;
    let version: &'static str = Box::leak(descriptor.version.clone().into_boxed_str());
    let license: Option<&'static str> = descriptor
        .license
        .clone()
        .map(|license| &*Box::leak(license.into_boxed_str()));
    install(descriptor);
    Ok(PackageInfo { version, license })
}

/// The C entry point of the shared executor
/// ([`crate::abi::ENTRY_SYMBOL`]): the plugin of the package in
/// [`PACKAGE_ENV`].
///
/// # Safety
///
/// As [`crate::runtime::entry`]: `host` points to a valid host table that
/// outlives the instance and `plugin` to writable memory for the plugin
/// table.
pub unsafe extern "C" fn entry(host: *const HostApiV1, plugin: *mut PluginApiV1) -> i32 {
    match PACKAGE.get_or_init(load_package) {
        Ok(package) => unsafe { crate::runtime::entry(host, plugin, self::plugin, *package) },
        Err(message) => {
            eprintln!("ERROR {message}");
            abi::STATUS_INVALID_ARGUMENT
        }
    }
}
