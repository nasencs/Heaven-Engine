//! Effects compiled to WebAssembly, run by the `wasmi` interpreter inside the mixer callback:
//! no worker thread, so no added latency, and no garbage collector.
//!
//! A module is sandboxed: it may import nothing, its linear memory may not grow past
//! [`MAX_WASM_MEMORY_BYTES`], and each call gets a fuel budget (about one unit per executed
//! instruction) of [`WASM_FUEL_PER_FRAME`] per frame plus [`WASM_FUEL_BASE`]. A module that runs
//! out of fuel or traps is disabled: from then on its target plays dry, and the game reports the
//! reason once.
//!
//! The module's contract (all numbers little-endian, samples interleaved `f32`):
//! - `memory`: its exported linear memory;
//! - `buffer() -> i32`: address of a buffer of at least [`WASM_BUFFER_SAMPLES`] floats; asked once;
//! - `process(frames: i32, channels: i32)`: processes `frames * channels` samples in the buffer
//!   in place (`frames` is at most [`MAX_BLOCK_FRAMES`]; it is 0 once at load);
//! - `init(rate: f32)` (optional): called once at load with the sample rate in Hz;
//! - `set_param(index: i32, value: f32)` (optional): called at load with every parameter's
//!   value, then before a block whenever a value changed. Indices follow the declaration order.

use std::sync::Arc;

use wasmi::{
    Config, Engine, Instance, Linker, Memory, Module, Store, StoreLimits, StoreLimitsBuilder,
    TypedFunc,
};

use super::bus::MAX_BLOCK_FRAMES;
use super::dsp::{Effect, FX_CHANNELS};
use super::param::ParamSet;
use super::script::ScriptFxStatus;

/// Largest linear memory a module may have or grow to, in bytes (64 pages).
pub const MAX_WASM_MEMORY_BYTES: usize = 4 * 1024 * 1024;
/// Fuel a call gets per frame it processes.
pub const WASM_FUEL_PER_FRAME: u64 = 400;
/// Fuel every call gets on top of the per-frame budget.
pub const WASM_FUEL_BASE: u64 = 20_000;
/// Floats the module's buffer must hold: the largest block, in stereo.
pub const WASM_BUFFER_SAMPLES: usize = MAX_BLOCK_FRAMES * FX_CHANNELS;

/// The audio-thread side of a WebAssembly effect.
pub struct WasmEffect {
    store: Store<StoreLimits>,
    memory: Memory,
    process: TypedFunc<(i32, i32), ()>,
    set_param: Option<TypedFunc<(i32, f32), ()>>,
    /// Byte offset of the sample buffer in the module's memory.
    buffer: usize,
    params: Arc<ParamSet>,
    /// Last value sent to `set_param`, per parameter.
    sent: Vec<f32>,
    status: Arc<ScriptFxStatus>,
}

fn fuel_for(frames: usize) -> u64 {
    WASM_FUEL_BASE + WASM_FUEL_PER_FRAME * frames as u64
}

fn describe(err: &wasmi::Error, frames: usize) -> String {
    match err.as_trap_code() {
        Some(wasmi::TrapCode::OutOfFuel) => format!(
            "used more than its budget of {} instructions for {frames} frames; disabled",
            fuel_for(frames)
        ),
        Some(code) => format!("trapped ({code}); disabled"),
        None => format!("failed: {err}; disabled"),
    }
}

impl WasmEffect {
    /// Compiles and instantiates `wasm`, then runs its `init`, `set_param` and an empty
    /// `process` (so the call stack is allocated here, on the game thread, not on the audio
    /// thread). `params` are the declared parameters.
    pub fn new(
        wasm: &[u8],
        params: Arc<ParamSet>,
        sample_rate: u32,
    ) -> Result<(Self, Arc<ScriptFxStatus>), String> {
        let mut config = Config::default();
        config.consume_fuel(true);
        let engine = Engine::new(&config);
        let module = Module::new(&engine, wasm).map_err(|e| format!("invalid module: {e}"))?;
        let imports: Vec<String> = module
            .imports()
            .map(|i| format!("{}.{}", i.module(), i.name()))
            .collect();
        if !imports.is_empty() {
            return Err(format!(
                "effect modules may not import anything, it imports {}",
                imports.join(", ")
            ));
        }
        let limits = StoreLimitsBuilder::new()
            .memory_size(MAX_WASM_MEMORY_BYTES)
            .memories(1)
            .instances(1)
            .build();
        let mut store = Store::new(&engine, limits);
        store.limiter(|limits| limits);
        store
            .set_fuel(fuel_for(MAX_BLOCK_FRAMES))
            .map_err(|e| e.to_string())?;
        let linker = Linker::<StoreLimits>::new(&engine);
        let instance: Instance = linker
            .instantiate_and_start(&mut store, &module)
            .map_err(|e| format!("cannot instantiate: {e}"))?;

        let memory = instance
            .get_memory(&store, "memory")
            .ok_or("missing export 'memory'")?;
        if memory.data_size(&store) > MAX_WASM_MEMORY_BYTES {
            return Err(format!(
                "memory of {} bytes is over the limit of {MAX_WASM_MEMORY_BYTES}",
                memory.data_size(&store)
            ));
        }
        let typed = |name: &str| format!("missing or mistyped export '{name}'");
        let buffer_fn = instance
            .get_typed_func::<(), i32>(&store, "buffer")
            .map_err(|_| typed("buffer: () -> i32"))?;
        let process = instance
            .get_typed_func::<(i32, i32), ()>(&store, "process")
            .map_err(|_| typed("process: (i32, i32) -> ()"))?;
        let init = match instance.get_export(&store, "init") {
            None => None,
            Some(_) => Some(
                instance
                    .get_typed_func::<f32, ()>(&store, "init")
                    .map_err(|_| typed("init: (f32) -> ()"))?,
            ),
        };
        let set_param = match instance.get_export(&store, "set_param") {
            None => None,
            Some(_) => Some(
                instance
                    .get_typed_func::<(i32, f32), ()>(&store, "set_param")
                    .map_err(|_| typed("set_param: (i32, f32) -> ()"))?,
            ),
        };

        let buffer = buffer_fn
            .call(&mut store, ())
            .map_err(|e| format!("buffer() {}", describe(&e, 0)))?;
        let buffer = usize::try_from(buffer).map_err(|_| "buffer() is negative".to_string())?;
        let end = buffer.checked_add(WASM_BUFFER_SAMPLES * 4);
        if end.is_none_or(|end| end > memory.data_size(&store)) {
            return Err(format!(
                "buffer() at {buffer} does not fit {WASM_BUFFER_SAMPLES} floats in its memory of {} bytes",
                memory.data_size(&store)
            ));
        }

        if let Some(init) = init {
            store
                .set_fuel(fuel_for(MAX_BLOCK_FRAMES))
                .map_err(|e| e.to_string())?;
            init.call(&mut store, sample_rate as f32)
                .map_err(|e| format!("init() {}", describe(&e, 0)))?;
        }
        let sent: Vec<f32> = (0..params.len()).map(|i| params.value(i)).collect();
        if let Some(set) = set_param {
            for (i, value) in sent.iter().enumerate() {
                store.set_fuel(WASM_FUEL_BASE).map_err(|e| e.to_string())?;
                set.call(&mut store, (i as i32, *value))
                    .map_err(|e| format!("set_param() {}", describe(&e, 0)))?;
            }
        }
        store.set_fuel(WASM_FUEL_BASE).map_err(|e| e.to_string())?;
        process
            .call(&mut store, (0, FX_CHANNELS as i32))
            .map_err(|e| format!("process() {}", describe(&e, 0)))?;

        let status = Arc::new(ScriptFxStatus::default());
        Ok((
            Self {
                store,
                memory,
                process,
                set_param,
                buffer,
                params,
                sent,
                status: Arc::clone(&status),
            },
            status,
        ))
    }

    /// Sends changed parameter values; `false` if the module failed.
    fn send_params(&mut self) -> bool {
        let Some(set) = self.set_param else {
            return true;
        };
        for (i, sent) in self.sent.iter_mut().enumerate() {
            let value = self.params.value(i);
            if value == *sent {
                continue;
            }
            *sent = value;
            let result = self
                .store
                .set_fuel(WASM_FUEL_BASE)
                .and_then(|()| set.call(&mut self.store, (i as i32, value)));
            if let Err(e) = result {
                self.status.fail(format!("set_param() {}", describe(&e, 0)));
                return false;
            }
        }
        true
    }

    /// Runs `process` over one chunk that fits the buffer; the chunk stays dry on failure.
    fn process_chunk(&mut self, chunk: &mut [f32], channels: usize) {
        let frames = chunk.len() / channels;
        let start = self.buffer;
        let bytes = chunk.len() * 4;
        {
            let data = self.memory.data_mut(&mut self.store);
            let Some(dst) = data.get_mut(start..start + bytes) else {
                self.status
                    .fail("its buffer no longer fits its memory; disabled".to_string());
                return;
            };
            for (d, s) in dst.as_chunks_mut::<4>().0.iter_mut().zip(chunk.iter()) {
                *d = s.to_le_bytes();
            }
        }
        let result = self.store.set_fuel(fuel_for(frames)).and_then(|()| {
            self.process
                .call(&mut self.store, (frames as i32, channels as i32))
        });
        if let Err(e) = result {
            self.status
                .fail(format!("process() {}", describe(&e, frames)));
            return;
        }
        let data = self.memory.data(&self.store);
        let Some(src) = data.get(start..start + bytes) else {
            self.status
                .fail("its buffer no longer fits its memory; disabled".to_string());
            return;
        };
        for (s, b) in chunk.iter_mut().zip(src.as_chunks::<4>().0) {
            let v = f32::from_le_bytes(*b);
            // NaN or infinity must never reach the mix.
            *s = if v.is_finite() { v } else { 0.0 };
        }
        self.status.count_processed();
    }
}

impl Effect for WasmEffect {
    fn process(&mut self, buf: &mut [f32], channels: usize, _sample_rate: f32) {
        if channels == 0 || channels > WASM_BUFFER_SAMPLES || self.status.failed() {
            return;
        }
        if !self.send_params() {
            return;
        }
        let chunk_samples = (WASM_BUFFER_SAMPLES / channels) * channels;
        for chunk in buf.chunks_mut(chunk_samples) {
            if self.status.failed() {
                return;
            }
            let whole = chunk.len() - chunk.len() % channels;
            if let Some(chunk) = chunk.get_mut(..whole) {
                self.process_chunk(chunk, channels);
            }
        }
    }
}
