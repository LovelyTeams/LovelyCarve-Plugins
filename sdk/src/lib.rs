//! LovelyCarve plugin SDK.
//!
//! A LovelyCarve plugin is a native library (`.dll` / `.so` / `.dylib`) that
//! exports one C ABI entry point ([`abi::ENTRY_SYMBOL`]) and runs inside the
//! out-of-process loader `lc-plugin-host`. The plugin declares itself in
//! code: its identity, its [`Analyzer`]s and the typed records they emit.
//! The build writes that declaration next to the library as `plugin.json`
//! ([`descriptor`]), which is all LovelyCarve reads before it runs the
//! plugin.
//!
//! An analyzer does one thing on one kind of target — an identified system
//! (`os.linux`), a kind a [`Detector`] finds (`app.chrome`), the evidence or
//! the selected files — and emits records as it goes. Declare each record
//! type with `#[derive(Record)]`; the plugin and
//! every record type carry an SVG icon compiled into the library
//! ([`icon`]):
//!
//! ```ignore
//! use lovelycarve_plugin::{Analyzer, Plugin, Record, Run, Result};
//!
//! #[derive(Record)]
//! #[record(id = "demo.user", label = "用户", icon = "icons/user.svg")]
//! struct User {
//!     #[field(label = "用户名", key)]
//!     name: String,
//! }
//!
//! fn users(run: &Run) -> Result<()> {
//!     let view = run.require_view()?;
//!     if let Some(passwd) = view.open("etc/passwd")? {
//!         for line in passwd.read_lines(1 << 20)? {
//!             let name = line.split(':').next().unwrap_or_default();
//!             run.emit_from(&passwd, &User { name: name.to_owned() })?;
//!         }
//!     }
//!     Ok(())
//! }
//!
//! fn plugin() -> Plugin {
//!     Plugin::new("org.example.demo")
//!         .name("示例插件")
//!         .icon(include_str!("../icons/demo.svg"))
//!         .analyzer(
//!             Analyzer::new("users", users)
//!                 .label("用户")
//!                 .target("os.linux")
//!                 .emits::<User>(),
//!         )
//! }
//!
//! lovelycarve_plugin::export_plugin!(plugin);
//! ```
//!
//! Plugin code runs on host worker threads and may block; all API calls are
//! synchronous. Instances must not rely on process-global state: the host
//! starts a fresh instance for every run.

// Lets `#[derive(Record)]` (which names `::lovelycarve_plugin`) work in
// this crate's own tests.
extern crate self as lovelycarve_plugin;

pub mod abi;
mod analyzer;
#[cfg(feature = "loader")]
pub mod bridge;
#[cfg(feature = "declarative")]
pub mod declarative;
pub mod descriptor;
pub mod detector;
mod error;
mod fields;
mod file;
mod filesystem;
pub mod glob;
mod host;
pub mod icon;
#[cfg(feature = "loader")]
pub mod loader;
mod plugin;
pub mod protocol;
pub mod reads;
pub mod record;
mod run;
pub mod runtime;
pub mod schema;
pub mod services;
mod source;
#[cfg(feature = "testing")]
pub mod testing;
pub mod text;
pub mod value;
mod view;
pub mod wire;

pub use analyzer::{Analyze, Analyzer, AnalyzerOption};
pub use descriptor::{OptionValue, Permission};
pub use detector::Detector;
pub use error::{Error, Result};
pub use fields::{Blob, FileLocation, Geo, RecordRef, Url};
pub use file::{FileReader, FileRef, MaterializedFile};
pub use filesystem::{
    Attributes, FileSystemParser, FsNode, FsStat, NodeKind as FsNodeKind, NodePage, Probe,
    Timestamps as FsTimestamps, Volume,
};
pub use host::{Context, LogLevel};
#[cfg(feature = "derive")]
pub use lovelycarve_plugin_derive::{Reads, Record};
pub use plugin::{PackageInfo, Plugin, SDK_VERSION};
pub use protocol::{MountInfo, SystemInfo, TargetInfo, Timestamps};
pub use reads::{BlobInfo, ReadRecord, ReadValue, Reads, Upstream, UpstreamRecords};
pub use record::{DynamicRecord, FieldType, Json, Record, Severity, SourceRef, Timestamp};
pub use rmpv::Value;
pub use run::{Emit, Options, Profile, Run};
pub use schema::{
    FieldKind, FieldSchema, MediaLayout, MessageLayout, PropertyLayout, RecordSchema,
};
pub use services::{FromSqlValue, Params, Plist, Registry, Sqlite, SqliteRow, TextReader};
pub use source::{Source, MAX_HOST_READ};
pub use view::{Node, NodeKind, View};
