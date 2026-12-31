//! Sandboxed execution of plugin modules through `wasmi`.

use crate::abi::{encode_params, PluginError};
use crate::manifest::{Capability, Manifest};
use solis_image::Surface;
use std::path::Path;
use wasmi::{Config, Engine, Linker, Memory, Module, Store, StoreLimits, StoreLimitsBuilder};

/// Resource limits applied to a single plugin instance.
#[derive(Debug, Clone, Copy)]
pub struct SandboxLimits {
    pub fuel: u64,
    pub memory_bytes: usize,
    pub table_elements: usize,
}

impl Default for SandboxLimits {
    fn default() -> Self {
        Self {
            fuel: 2_000_000_000,
            memory_bytes: 64 * 1024 * 1024,
            table_elements: 10_000,
        }
    }
}

impl From<&Manifest> for SandboxLimits {
    fn from(m: &Manifest) -> Self {
        Self {
            fuel: m.fuel,
            memory_bytes: m.memory_limit,
            ..Default::default()
        }
    }
}

struct HostState {
    limits: StoreLimits,
}

/// A compiled, ready-to-run plugin. `Module` compilation happens once; each call
/// instantiates a fresh `Store` so state never leaks between invocations.
pub struct PluginInstance {
    engine: Engine,
    module: Module,
    manifest: Manifest,
    limits: SandboxLimits,
}

impl PluginInstance {
    pub fn load(manifest: Manifest, wasm_bytes: &[u8]) -> Result<Self, PluginError> {
        let mut config = Config::default();
        config
            .set_max_recursion_depth(256)
            .set_min_stack_height(64 * 1024)
            .set_max_stack_height(4 * 1024 * 1024)
            .consume_fuel(true);
        let engine = Engine::new(&config);
        let module =
            Module::new(&engine, wasm_bytes).map_err(|e| PluginError::Load(format!("{e}")))?;
        let limits = SandboxLimits::from(&manifest);
        Ok(Self {
            engine,
            module,
            manifest,
            limits,
        })
    }

    pub fn load_from_dir(dir: &Path) -> Result<Self, PluginError> {
        let manifest_path = dir.join("plugin.json");
        let json = std::fs::read_to_string(&manifest_path)
            .map_err(|e| PluginError::Manifest(format!("{}: {e}", manifest_path.display())))?;
        let manifest = Manifest::parse(&json).map_err(PluginError::Manifest)?;
        let wasm_path = dir.join(&manifest.wasm);
        let wasm = std::fs::read(&wasm_path)
            .map_err(|e| PluginError::Load(format!("{}: {e}", wasm_path.display())))?;
        Self::load(manifest, &wasm)
    }

    pub fn manifest(&self) -> &Manifest {
        &self.manifest
    }

    pub fn limits(&self) -> SandboxLimits {
        self.limits
    }

    /// Apply the plugin to an image. Returns a new surface (the input is not modified).
    pub fn apply_filter(&self, surface: &Surface, params: &[f32]) -> Result<Surface, PluginError> {
        if !self.manifest.has_capability(Capability::ImageFilter) {
            return Err(PluginError::CapabilityDenied("image_filter".into()));
        }
        let limits = StoreLimitsBuilder::new()
            .memory_size(self.limits.memory_bytes)
            .table_elements(self.limits.table_elements)
            .instances(1)
            .tables(4)
            .memories(2)
            .build();
        let mut store = Store::new(&self.engine, HostState { limits });
        store.limiter(|s| &mut s.limits);
        store
            .set_fuel(self.limits.fuel)
            .map_err(|e| PluginError::Sandbox(format!("{e}")))?;

        let linker = Linker::new(&self.engine);
        let instance = linker
            .instantiate_and_start(&mut store, &self.module)
            .map_err(|e| classify_wasmi(e, self.limits))?;

        let memory: Memory = instance
            .get_memory(&store, "memory")
            .ok_or_else(|| PluginError::MissingExport("memory".into()))?;

        let alloc = instance
            .get_typed_func::<i32, i32>(&store, "solis_alloc")
            .map_err(|_| PluginError::MissingExport("solis_alloc".into()))?;

        let filter = instance
            .get_typed_func::<(i32, i32, i32, i32, i32, i32), i32>(
                &store,
                &self.manifest.filter_export,
            )
            .map_err(|_| PluginError::MissingExport(self.manifest.filter_export.clone()))?;

        let pixels = surface.data.clone();
        let len = pixels.len() as i32;
        // Layout: [image pixels][params]
        let total = len as usize + encode_params(params).len();
        let ptr = alloc
            .call(&mut store, total as i32)
            .map_err(|e| classify_wasmi(e, self.limits))?;
        if ptr <= 0 {
            return Err(PluginError::Sandbox(
                "solis_alloc returned a null pointer".into(),
            ));
        }
        let ptr = ptr as usize;
        let end = ptr
            .checked_add(total)
            .ok_or_else(|| PluginError::BadBuffer("allocation overflow".into()))?;
        {
            let mem_data = memory.data_mut(&mut store);
            if end > mem_data.len() {
                return Err(PluginError::BadBuffer(format!(
                    "plugin allocated {total} bytes at {ptr}, memory is {} bytes",
                    mem_data.len()
                )));
            }
            mem_data[ptr..ptr + pixels.len()].copy_from_slice(&pixels);
            let pbytes = encode_params(params);
            mem_data[ptr + pixels.len()..end].copy_from_slice(&pbytes);
        }

        let params_ptr = (ptr + pixels.len()) as i32;
        let params_len = encode_params(params).len() as i32;
        let rc = filter
            .call(
                &mut store,
                (
                    ptr as i32,
                    len,
                    surface.width as i32,
                    surface.height as i32,
                    params_ptr,
                    params_len,
                ),
            )
            .map_err(|e| classify_wasmi(e, self.limits))?;
        if rc != 0 {
            return Err(PluginError::Sandbox(format!(
                "plugin returned error code {rc}"
            )));
        }

        let out = memory.data(&store)[ptr..ptr + pixels.len()].to_vec();
        Ok(Surface::from_rgba(surface.width, surface.height, out))
    }

    /// Call a pure numeric export `solis_auto(f32) -> f32` if present (automation plugins).
    pub fn call_automation(&self, func: &str, arg: f32) -> Result<f32, PluginError> {
        if !self.manifest.has_capability(Capability::Automation) {
            return Err(PluginError::CapabilityDenied("automation".into()));
        }
        let limits = StoreLimitsBuilder::new()
            .memory_size(self.limits.memory_bytes)
            .instances(1)
            .build();
        let mut store = Store::new(&self.engine, HostState { limits });
        store.limiter(|s| &mut s.limits);
        store
            .set_fuel(self.limits.fuel)
            .map_err(|e| PluginError::Sandbox(format!("{e}")))?;
        let linker = Linker::new(&self.engine);
        let instance = linker
            .instantiate_and_start(&mut store, &self.module)
            .map_err(|e| classify_wasmi(e, self.limits))?;
        let f = instance
            .get_typed_func::<f32, f32>(&store, func)
            .map_err(|_| PluginError::MissingExport(func.into()))?;
        f.call(&mut store, arg)
            .map_err(|e| classify_wasmi(e, self.limits))
    }
}

fn classify_wasmi(e: wasmi::Error, limits: SandboxLimits) -> PluginError {
    let msg = format!("{e}");
    let lower = msg.to_lowercase();
    if lower.contains("fuel") || lower.contains("out of fuel") {
        return PluginError::FuelExhausted;
    }
    if lower.contains("memory") || lower.contains("grow") {
        return PluginError::MemoryLimit;
    }
    let _ = limits;
    PluginError::Trap(msg)
}

/// Convenience: run a plugin file (manifest + wasm dir) over a surface.
pub fn run_filter(dir: &Path, surface: &Surface, params: &[f32]) -> Result<Surface, PluginError> {
    PluginInstance::load_from_dir(dir)?.apply_filter(surface, params)
}

/// Apply several plugins in order (an effect chain).
pub fn run_filter_chain(
    dir: &Path,
    surface: &Surface,
    plugins: &[(String, Vec<f32>)],
) -> Result<Surface, PluginError> {
    let mut current = surface.clone();
    for (name, params) in plugins {
        let p = PluginInstance::load_from_dir(&dir.join(name))?;
        current = p.apply_filter(&current, params)?;
    }
    Ok(current)
}

#[cfg(test)]
mod tests {
    use super::*;
    use solis_color::Rgba8;

    /// Minimal WAT plugin that inverts RGB channels.
    const INVERT_WAT: &str = r#"
(module
  (memory (export "memory") 4)
  (global $next (mut i32) (i32.const 65536))
  (func (export "solis_alloc") (param $size i32) (result i32)
    (local $ptr i32)
    (local.set $ptr (global.get $next))
    (global.set $next (i32.add (global.get $next) (local.get $size)))
    (local.get $ptr))
  (func (export "solis_filter")
    (param $ptr i32) (param $len i32) (param $w i32) (param $h i32)
    (param $pptr i32) (param $plen i32) (result i32)
    (local $i i32)
    (local.set $i (i32.const 0))
    (block $done
      (loop $loop
        (br_if $done (i32.ge_u (local.get $i) (local.get $len)))
        (i32.store8 (i32.add (local.get $ptr) (local.get $i))
          (i32.sub (i32.const 255)
            (i32.load8_u (i32.add (local.get $ptr) (local.get $i)))))
        (local.set $i (i32.add (local.get $i) (i32.const 1)))
        (br $loop)))
    (i32.const 0))
)
"#;

    fn invert_manifest() -> Manifest {
        Manifest::parse(
            r#"{"id":"org.solis.invert","name":"Invert","version":"1.0.0","wasm":"invert.wasm","capabilities":["image_filter"]}"#,
        )
        .unwrap()
    }

    fn wasm_from_wat() -> Vec<u8> {
        // Hand-assembled via `wat` crate would need a dependency; use wasmi's wat support
        // if available, otherwise compile through the `wat` fallback below.
        wat2wasm(INVERT_WAT)
    }

    fn wat2wasm(text: &str) -> Vec<u8> {
        // wasmi 2.x accepts WAT directly through `Module::new` only with the `wat`
        // feature. To stay dependency-light in tests we compile with `wat` lazily.
        match wat_compile(text) {
            Some(b) => b,
            None => panic!("wat compiler unavailable"),
        }
    }

    fn wat_compile(text: &str) -> Option<Vec<u8>> {
        // `wat` is an optional dev-dependency; see Cargo.toml.
        wat::parse_str(text).ok()
    }

    #[test]
    fn invert_plugin_runs_in_sandbox() {
        let wasm = wasm_from_wat();
        let plugin = PluginInstance::load(invert_manifest(), &wasm).unwrap();
        let s = Surface::filled(4, 4, Rgba8::new(10, 20, 30, 255));
        let out = plugin.apply_filter(&s, &[]).unwrap();
        assert_eq!(out.get(0, 0), Rgba8::new(245, 235, 225, 0));
    }

    #[test]
    fn denied_without_capability() {
        let mut m = invert_manifest();
        m.capabilities.clear();
        let plugin = PluginInstance::load(m, &wasm_from_wat()).unwrap();
        let s = Surface::new(2, 2);
        assert!(matches!(
            plugin.apply_filter(&s, &[]),
            Err(PluginError::CapabilityDenied(_))
        ));
    }
}
