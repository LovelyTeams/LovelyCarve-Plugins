//! The plugin side of the C ABI: one [`Instance`] per entry-point call turns
//! host calls into trait calls. Plugin crates reach it through
//! [`crate::export_plugin!`].

use std::{
    any::Any,
    collections::{HashMap, HashSet},
    ffi::c_void,
    panic::{catch_unwind, AssertUnwindSafe},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, MutexGuard, PoisonError,
    },
};

use rmpv::Value;

use crate::{
    abi::{self, Buffer, Bytes, HostApiV1, PluginApiV1},
    host::{Context, HostConnection, LogLevel},
    plugin::PackageInfo,
    protocol::{self, method, Hello, RunStart},
    run::Run,
    schema::RecordSchema,
    value, Error, Plugin, Result,
};

/// Exports `$constructor: fn() -> Plugin` as the plugin entry point
/// [`crate::abi::ENTRY_SYMBOL`]. Use it once per plugin library. The
/// package version and license come from the plugin crate's `Cargo.toml`.
#[macro_export]
macro_rules! export_plugin {
    ($constructor:path) => {
        /// LovelyCarve plugin entry point (C ABI v1).
        ///
        /// # Safety
        ///
        /// Called by the LovelyCarve host with a valid host table that
        /// outlives the instance and writable memory for the plugin table.
        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn lovelycarve_plugin_v1(
            host: *const $crate::abi::HostApiV1,
            plugin: *mut $crate::abi::PluginApiV1,
        ) -> i32 {
            const PACKAGE: $crate::PackageInfo = $crate::PackageInfo {
                version: env!("CARGO_PKG_VERSION"),
                license: option_env!("CARGO_PKG_LICENSE"),
            };
            unsafe { $crate::runtime::entry(host, plugin, $constructor, PACKAGE) }
        }
    };
}

/// Creates an instance of the plugin built by `constructor`.
///
/// # Safety
///
/// `host` must point to a valid [`HostApiV1`] whose functions and context
/// outlive the instance, and `plugin` to writable memory for a
/// [`PluginApiV1`].
pub unsafe fn entry(
    host: *const HostApiV1,
    plugin: *mut PluginApiV1,
    constructor: fn() -> Plugin,
    package: PackageInfo,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if host.is_null() || plugin.is_null() {
            return abi::STATUS_INVALID_ARGUMENT;
        }
        let (version, size) = unsafe { ((*host).abi_version, (*host).struct_size) };
        if version != abi::ABI_VERSION || size < abi::HOST_API_SIZE {
            return abi::STATUS_ABI_MISMATCH;
        }
        let host = HostConnection::new(unsafe { *host });
        let instance = Box::new(Instance::new(constructor(), package, host));
        unsafe {
            plugin.write(PluginApiV1 {
                abi_version: abi::ABI_VERSION,
                struct_size: abi::PLUGIN_API_SIZE,
                instance: Box::into_raw(instance).cast(),
                describe,
                call,
                cancel,
                free_buffer,
                destroy,
            });
        }
        abi::STATUS_OK
    }))
    .unwrap_or(abi::STATUS_PANIC)
}

#[derive(Clone, Copy)]
enum Method {
    Shutdown,
    RunStart,
}

impl Method {
    fn parse(name: &str) -> Option<Self> {
        Some(match name {
            method::SHUTDOWN => Self::Shutdown,
            method::RUN_START => Self::RunStart,
            _ => return None,
        })
    }
}

struct Instance {
    plugin: Plugin,
    package: PackageInfo,
    schemas: Arc<HashMap<String, RecordSchema>>,
    /// The record types each analyzer declares, by analyzer id.
    emits: HashMap<String, Arc<HashSet<String>>>,
    /// The sources each analyzer reads, by analyzer id.
    reads: HashMap<String, Arc<HashSet<String>>>,
    host: HostConnection,
    calls: Mutex<HashMap<u64, Arc<AtomicBool>>>,
}

impl Instance {
    fn new(plugin: Plugin, package: PackageInfo, host: HostConnection) -> Self {
        Self {
            schemas: plugin.schema_map(),
            emits: plugin.emitted_types(),
            reads: plugin.read_sources(),
            plugin,
            package,
            host,
            calls: Mutex::default(),
        }
    }

    fn handle(&self, call_id: u64, method: &str, params: &[u8]) -> Result<Value> {
        let Some(method) = Method::parse(method) else {
            return Err(Error::new(
                "METHOD_NOT_FOUND",
                format!("plugin method {method} is not available"),
            ));
        };
        let cancelled = Arc::new(AtomicBool::new(false));
        lock(&self.calls).insert(call_id, Arc::clone(&cancelled));
        let _registration = CallRegistration {
            calls: &self.calls,
            call_id,
        };
        let context = Context::new(self.host, cancelled);
        match method {
            Method::RunStart => self.run(&context, protocol::decode(params)?),
            Method::Shutdown => Ok(Value::Nil),
        }
    }

    fn run(&self, context: &Context, start: RunStart) -> Result<Value> {
        let analyzer = self
            .plugin
            .analyzers
            .iter()
            .find(|analyzer| analyzer.descriptor.id == start.analyzer)
            .ok_or_else(|| {
                Error::new(
                    "INVALID_ANALYZER",
                    format!("analyzer {} is not registered", start.analyzer),
                )
            })?;
        let emits = self.emits.get(&start.analyzer).cloned().unwrap_or_default();
        let reads = self.reads.get(&start.analyzer).cloned().unwrap_or_default();
        let run = Run::new(
            context.clone(),
            start,
            Arc::clone(&self.schemas),
            emits,
            reads,
        );
        analyzer.code.run(&run)?;
        protocol::to_value(&run.finish()?)
    }

    /// `plugin.hello`: the validated descriptor.
    fn hello(&self) -> Result<Hello> {
        self.plugin
            .validate(&self.package)
            .map_err(|message| Error::new("PLUGIN_INVALID", message))?;
        Ok(Hello {
            protocol: protocol::PROTOCOL_VERSION,
            descriptor: self.plugin.descriptor(&self.package),
        })
    }

    fn cancel(&self, call_id: u64) {
        if let Some(cancelled) = lock(&self.calls).get(&call_id) {
            cancelled.store(true, Ordering::Release);
        }
    }
}

/// Removes a call's cancellation flag when the call ends, even by panic.
struct CallRegistration<'a> {
    calls: &'a Mutex<HashMap<u64, Arc<AtomicBool>>>,
    call_id: u64,
}

impl Drop for CallRegistration<'_> {
    fn drop(&mut self) {
        lock(self.calls).remove(&self.call_id);
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// # Safety
///
/// `instance` must be null or a pointer produced by [`entry`] that has not
/// been destroyed.
unsafe fn instance_ref<'a>(instance: *mut c_void) -> Result<&'a Instance> {
    if instance.is_null() {
        Err(Error::invalid_params("null plugin instance"))
    } else {
        Ok(unsafe { &*instance.cast::<Instance>() })
    }
}

unsafe extern "C" fn describe(instance: *mut c_void, out: *mut Buffer) -> i32 {
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        let instance = unsafe { instance_ref(instance) }?;
        protocol::to_value(&instance.hello()?)
    }));
    unsafe { reply(out, outcome) }
}

unsafe extern "C" fn call(
    instance: *mut c_void,
    call_id: u64,
    method: Bytes,
    params: Bytes,
    out: *mut Buffer,
) -> i32 {
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        let instance = unsafe { instance_ref(instance) }?;
        let method = std::str::from_utf8(unsafe { method.as_slice() })
            .map_err(|_| Error::invalid_params("method name is not UTF-8"))?;
        instance.handle(call_id, method, unsafe { params.as_slice() })
    }));
    unsafe { reply(out, outcome) }
}

unsafe extern "C" fn cancel(instance: *mut c_void, call_id: u64) {
    if let Ok(instance) = unsafe { instance_ref(instance) } {
        instance.cancel(call_id);
    }
}

unsafe extern "C" fn free_buffer(_instance: *mut c_void, buffer: *mut Buffer) {
    if !buffer.is_null() {
        unsafe { (*buffer).free_vec() };
    }
}

unsafe extern "C" fn destroy(instance: *mut c_void) {
    if instance.is_null() {
        return;
    }
    let instance = unsafe { Box::from_raw(instance.cast::<Instance>()) };
    let host = instance.host;
    if let Err(panic) = catch_unwind(AssertUnwindSafe(move || drop(instance))) {
        host.log(
            LogLevel::Error,
            &format!(
                "plugin instance teardown panicked: {}",
                panic_message(panic.as_ref())
            ),
        );
    }
}

/// Writes a reply buffer and returns its status.
///
/// # Safety
///
/// `out` must be null or point to a writable [`Buffer`].
pub(crate) unsafe fn reply(out: *mut Buffer, outcome: std::thread::Result<Result<Value>>) -> i32 {
    if out.is_null() {
        return abi::STATUS_INVALID_ARGUMENT;
    }
    let (status, payload) = match outcome {
        Ok(Ok(result)) => (abi::STATUS_OK, result),
        Ok(Err(error)) => (abi::STATUS_ERROR, error.to_value()),
        Err(panic) => (
            abi::STATUS_ERROR,
            Error::new("PLUGIN_PANIC", panic_message(panic.as_ref())).to_value(),
        ),
    };
    let (status, bytes) = match value::encode(&payload) {
        Ok(bytes) => (status, bytes),
        Err(error) => (
            abi::STATUS_ERROR,
            value::encode(&error.to_value()).unwrap_or_default(),
        ),
    };
    unsafe { out.write(Buffer::from_vec(bytes)) };
    status
}

pub(crate) fn panic_message(panic: &(dyn Any + Send)) -> String {
    if let Some(message) = panic.downcast_ref::<&str>() {
        (*message).to_owned()
    } else if let Some(message) = panic.downcast_ref::<String>() {
        message.clone()
    } else {
        "plugin panicked".to_owned()
    }
}
