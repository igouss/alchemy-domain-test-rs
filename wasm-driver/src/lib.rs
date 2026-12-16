//! Wasmtime-backed [`WireTransport`] for `alchemy-domain-test`.
//!
//! Compiles a `.wasm` binary once ([`WasmConfig::from_file`] or
//! [`WasmConfig::from_bytes`]) and instantiates a fresh, isolated WebAssembly
//! sandbox for every story and [`Verify::driver`](alchemy_domain_test::Verify::driver)
//! sequence.
//!
//! Any language (Rust, `MoonBit`, OCaml, Go, Zig, C) that compiles to WebAssembly
//! and exports `memory`, `alloc(len: i32) -> i32`, `dealloc(ptr: i32, len: i32)`,
//! and `handle(ptr: i32, len: i32) -> i64` (packing `(out_ptr << 32) | out_len`)
//! speaking the `WireDriver` JSON protocol can be driven through [`WasmDriver`].

use alchemy_domain_test::Defect;
use alchemy_domain_test::driver::{WireDriver, WireTransport};
use std::fmt;
use std::future::{Future, ready};
use std::path::Path;
use wasmtime::{Engine, Instance, Memory, Module, Store, TypedFunc};

/// A [`WireDriver`] backed by [`WasmtimeTransport`].
pub type WasmDriver = WireDriver<WasmtimeTransport>;

/// Precompiled WebAssembly module shared across every run of a story or
/// driver verification.
#[derive(Clone)]
pub struct WasmConfig {
    engine: Engine,
    module: Module,
}

impl fmt::Debug for WasmConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WasmConfig").finish_non_exhaustive()
    }
}

impl WasmConfig {
    /// Read and compile a `.wasm` file once.
    ///
    /// # Errors
    /// Returns a [`Defect`] if the file cannot be read or compiled as WebAssembly.
    pub fn from_file(path: impl AsRef<Path>) -> Result<Self, Defect> {
        let path = path.as_ref();
        let engine = Engine::default();
        let module = Module::from_file(&engine, path)
            .map_err(|err| Defect::new(format!("load wasm {}: {err}", path.display())))?;
        Ok(Self { engine, module })
    }

    /// Compile raw `.wasm` (or WAT) bytes once.
    ///
    /// # Errors
    /// Returns a [`Defect`] if the bytes are not valid WebAssembly.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, Defect> {
        let engine = Engine::default();
        let module = Module::new(&engine, bytes)
            .map_err(|err| Defect::new(format!("compile wasm bytes: {err}")))?;
        Ok(Self { engine, module })
    }
}

/// One isolated WebAssembly instance serving a single story or verification run.
pub struct WasmtimeTransport {
    store: Store<()>,
    memory: Memory,
    alloc: TypedFunc<u32, u32>,
    dealloc: TypedFunc<(u32, u32), ()>,
    handle: TypedFunc<(u32, u32), u64>,
}

impl fmt::Debug for WasmtimeTransport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WasmtimeTransport").finish_non_exhaustive()
    }
}

impl WasmtimeTransport {
    fn instantiate(config: &WasmConfig) -> Result<Self, Defect> {
        let mut store = Store::new(&config.engine, ());
        let instance = Instance::new(&mut store, &config.module, &[])
            .map_err(|err| Defect::new(format!("wasm instantiate failed: {err}")))?;
        let memory = instance
            .get_memory(&mut store, "memory")
            .ok_or_else(|| Defect::new("wasm module missing `memory` export"))?;
        let alloc = instance
            .get_typed_func::<u32, u32>(&mut store, "alloc")
            .map_err(|err| Defect::new(format!("wasm module missing `alloc` export: {err}")))?;
        let dealloc = instance
            .get_typed_func::<(u32, u32), ()>(&mut store, "dealloc")
            .map_err(|err| Defect::new(format!("wasm module missing `dealloc` export: {err}")))?;
        let handle = instance
            .get_typed_func::<(u32, u32), u64>(&mut store, "handle")
            .map_err(|err| Defect::new(format!("wasm module missing `handle` export: {err}")))?;
        Ok(Self { store, memory, alloc, dealloc, handle })
    }

    fn exchange(&mut self, request: &[u8]) -> Result<Vec<u8>, Defect> {
        let len = u32::try_from(request.len())
            .map_err(|_| Defect::new("wire request exceeds u32::MAX bytes"))?;
        let ptr = self
            .alloc
            .call(&mut self.store, len)
            .map_err(|err| Defect::new(format!("wasm alloc trapped: {err}")))?;
        self.memory
            .write(&mut self.store, ptr as usize, request)
            .map_err(|err| Defect::new(format!("wasm memory write failed: {err}")))?;

        let packed = self
            .handle
            .call(&mut self.store, (ptr, len))
            .map_err(|err| Defect::new(format!("wasm handle trapped: {err}")))?;

        let _ = self.dealloc.call(&mut self.store, (ptr, len));

        let out_ptr = u32::try_from(packed >> 32).unwrap_or(0);
        let out_len = u32::try_from(packed & 0xFFFF_FFFF).unwrap_or(0);
        let mut out_bytes = vec![0_u8; out_len as usize];
        self.memory
            .read(&mut self.store, out_ptr as usize, &mut out_bytes)
            .map_err(|err| Defect::new(format!("wasm memory read failed: {err}")))?;
        let _ = self.dealloc.call(&mut self.store, (out_ptr, out_len));

        Ok(out_bytes)
    }
}

impl WireTransport for WasmtimeTransport {
    type Config = WasmConfig;

    fn start(config: &WasmConfig) -> impl Future<Output = Result<Self, Defect>> {
        ready(Self::instantiate(config))
    }

    fn call(&mut self, request: &[u8]) -> impl Future<Output = Result<Vec<u8>, Defect>> {
        ready(self.exchange(request))
    }
}
