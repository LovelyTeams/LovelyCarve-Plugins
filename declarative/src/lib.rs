//! The shared executor of declarative plugin packages. LovelyCarve starts
//! `lc-plugin-host` with this library for a package that has none, naming
//! the package directory in `LOVELYCARVE_PLUGIN_PACKAGE`;
//! [`lovelycarve_plugin::declarative`] reads the package and turns its
//! engines into analyzers.

/// LovelyCarve plugin entry point (C ABI v1).
///
/// # Safety
///
/// Called by the LovelyCarve host with a valid host table that outlives the
/// instance and writable memory for the plugin table.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn lovelycarve_plugin_v1(
    host: *const lovelycarve_plugin::abi::HostApiV1,
    plugin: *mut lovelycarve_plugin::abi::PluginApiV1,
) -> i32 {
    unsafe { lovelycarve_plugin::declarative::entry(host, plugin) }
}
