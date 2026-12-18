//! Lua (LuaJIT) host for effect scripts. Frames and channels count from 1, as is usual in Lua.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use mlua::{Function, HookTriggers, Lua, LuaOptions, StdLib, Table, Value, VmState};

use crate::core::audio::fx::param::ParamSpec;
use crate::core::audio::fx::{DspBlock, DspProgram};

use super::{EFFECT_SCRIPT_BLOCK_BUDGET_MS, param_specs};

/// Instructions between two checks of the time budget.
const HOOK_INSTRUCTIONS: u32 = 20_000;

/// Blocks a call can see: slot 0 is the block being processed, further slots are copies made
/// with `dsp_copy` during the call (dropped after it).
type BlockStore = Arc<Mutex<Vec<DspBlock>>>;

const BLOCK_META_KEY: &str = "__heaven_dsp_block_meta";
const SLOT_KEY: &str = "__slot";

fn lock_store(store: &BlockStore) -> MutexGuard<'_, Vec<DspBlock>> {
    store.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Runs `f` on the block a Lua block table stands for.
fn with_block<R>(
    store: &BlockStore,
    table: &Table,
    f: impl FnOnce(&mut DspBlock) -> R,
) -> mlua::Result<R> {
    let slot: usize = table.raw_get(SLOT_KEY)?;
    let mut blocks = lock_store(store);
    let block = blocks
        .get_mut(slot)
        .ok_or_else(|| mlua::Error::runtime("this audio block is no longer valid"))?;
    Ok(f(block))
}

/// A Lua table standing for block `slot`. Plain tables, not userdata: the engine's Lua build
/// does not finalise Rust userdata reliably.
fn block_table(lua: &Lua, slot: usize, block: &DspBlock) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    t.raw_set(SLOT_KEY, slot)?;
    t.raw_set("frames", block.frames())?;
    t.raw_set("channels", block.channels())?;
    t.raw_set("rate", f64::from(block.sample_rate()))?;
    let meta: Table = lua.named_registry_value(BLOCK_META_KEY)?;
    t.set_metatable(Some(meta))?;
    Ok(t)
}

/// Registers the block methods (frames and channels from 1).
fn register_block_methods(lua: &Lua, store: &BlockStore) -> mlua::Result<()> {
    let methods = lua.create_table()?;
    macro_rules! method {
        ($name:literal, |$b:ident, $args:ident : $ty:ty| $body:expr) => {{
            let store = Arc::clone(store);
            methods.raw_set(
                $name,
                lua.create_function(move |_, (t, $args): (Table, $ty)| {
                    with_block(&store, &t, |$b| $body)
                })?,
            )?;
        }};
    }
    method!("get", |b, a: (i64, i64)| f64::from(b.get(a.0 - 1, a.1 - 1)));
    method!("set", |b, a: (i64, i64, f64)| b.set(
        a.0 - 1,
        a.1 - 1,
        a.2 as f32
    ));
    method!("dsp_gain", |b, g: f64| b.gain(g as f32));
    method!("dsp_gain_ramp", |b, a: (f64, f64)| b
        .gain_ramp(a.0 as f32, a.1 as f32));
    method!("dsp_drive", |b, k: f64| b.drive(k as f32));
    method!("dsp_crush", |b, bits: f64| b.crush(bits as f32));
    method!("dsp_pan", |b, pan: f64| b.pan(pan as f32));
    method!("dsp_clear", |b, _a: ()| b.clear());
    method!("dsp_peak", |b, _a: ()| f64::from(b.peak()));
    {
        let store = Arc::clone(store);
        methods.raw_set(
            "dsp_mix",
            lua.create_function(move |_, (t, dry, wet): (Table, Table, f64)| {
                let a: usize = t.raw_get(SLOT_KEY)?;
                let b: usize = dry.raw_get(SLOT_KEY)?;
                let mut blocks = lock_store(&store);
                let dry = blocks.get(b).cloned();
                if let (Some(dry), Some(block), true) = (dry, blocks.get_mut(a), a != b) {
                    block.mix(&dry, wet as f32);
                }
                Ok(())
            })?,
        )?;
    }
    {
        let store = Arc::clone(store);
        methods.raw_set(
            "dsp_copy",
            lua.create_function(move |lua, t: Table| {
                let copy = with_block(&store, &t, |b| b.copy())?;
                let slot = {
                    let mut blocks = lock_store(&store);
                    blocks.push(copy.clone());
                    blocks.len() - 1
                };
                block_table(lua, slot, &copy)
            })?,
        )?;
    }
    let meta = lua.create_table()?;
    meta.raw_set("__index", methods)?;
    lua.set_named_registry_value(BLOCK_META_KEY, meta)
}

/// Global `dsp_*` functions that forward to the block's methods, so `dsp_gain(buf, 0.5)` works
/// as in Rhai.
const GLOBAL_HELPERS: &str = r#"
for _, name in ipairs({"dsp_gain", "dsp_gain_ramp", "dsp_drive", "dsp_crush", "dsp_mix",
                       "dsp_pan", "dsp_clear", "dsp_copy", "dsp_peak"}) do
  _G[name] = function(buf, ...) return buf[name](buf, ...) end
end
"#;

/// Fields drop in order: every handle into the VM must go before the VM itself.
struct LuaEffect {
    process: Function,
    names: Vec<String>,
    store: BlockStore,
    /// Milliseconds since `epoch` after which the running call is stopped (0: no call running).
    deadline_ms: Arc<AtomicU64>,
    epoch: Instant,
    lua: Lua,
}

fn declared_params(lua: &Lua) -> Result<Vec<ParamSpec>, String> {
    let value: Value = lua.globals().get("params").map_err(|e| e.to_string())?;
    let table: Table = match value {
        Value::Nil => return Ok(Vec::new()),
        Value::Table(t) => t,
        Value::Function(f) => f.call(()).map_err(|e| format!("params(): {e}"))?,
        _ => return Err("params must be a table or a function returning one".to_string()),
    };
    let mut entries = Vec::new();
    for pair in table.pairs::<String, Vec<f64>>() {
        let (name, range) =
            pair.map_err(|e| format!("params: each entry is name = {{min, max, default}}: {e}"))?;
        entries.push((name, range));
    }
    param_specs(entries)
}

pub(super) fn load(
    source: &str,
    sample_rate: u32,
) -> Result<(Box<dyn DspProgram>, Vec<ParamSpec>), String> {
    let libs = StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::BIT;
    let lua = Lua::new_with(libs, LuaOptions::default()).map_err(|e| e.to_string())?;
    let epoch = Instant::now();
    let deadline_ms = Arc::new(AtomicU64::new(0));
    let hook_deadline = Arc::clone(&deadline_ms);
    lua.set_hook(
        HookTriggers::new().every_nth_instruction(HOOK_INSTRUCTIONS),
        move |_, _| {
            let deadline = hook_deadline.load(Ordering::Relaxed);
            let now = epoch.elapsed().as_millis() as u64;
            if deadline != 0 && now > deadline {
                return Err(mlua::Error::runtime(format!(
                    "a block took longer than {EFFECT_SCRIPT_BLOCK_BUDGET_MS} ms"
                )));
            }
            Ok(VmState::Continue)
        },
    )
    .map_err(|e| e.to_string())?;
    let store: BlockStore = Arc::new(Mutex::new(Vec::new()));
    register_block_methods(&lua, &store).map_err(|e| e.to_string())?;
    lua.load(GLOBAL_HELPERS).exec().map_err(|e| e.to_string())?;
    // The top-level chunk gets the same time budget as a block.
    let budget = Duration::from_millis(EFFECT_SCRIPT_BLOCK_BUDGET_MS);
    deadline_ms.store(
        (epoch.elapsed() + budget).as_millis() as u64,
        Ordering::Relaxed,
    );
    let loaded = lua.load(source).set_name("effect").exec();
    deadline_ms.store(0, Ordering::Relaxed);
    loaded.map_err(|e| e.to_string())?;
    let process: Function = match lua.globals().get::<Value>("process") {
        Ok(Value::Function(f)) => f,
        _ => return Err("an effect script needs function process(buf, p)".to_string()),
    };
    let params = declared_params(&lua)?;
    if let Ok(Value::Function(init)) = lua.globals().get::<Value>("init") {
        init.call::<()>(f64::from(sample_rate))
            .map_err(|e| format!("init(): {e}"))?;
    }
    let names = params.iter().map(|p| p.name.to_string()).collect();
    let effect = LuaEffect {
        process,
        names,
        store,
        deadline_ms,
        epoch,
        lua,
    };
    Ok((Box::new(effect), params))
}

impl DspProgram for LuaEffect {
    fn process(&mut self, block: &mut DspBlock, params: &[f32]) -> Result<(), String> {
        let p = self.lua.create_table().map_err(|e| e.to_string())?;
        for (name, value) in self.names.iter().zip(params) {
            p.set(name.as_str(), f64::from(*value))
                .map_err(|e| e.to_string())?;
        }
        let budget = Duration::from_millis(EFFECT_SCRIPT_BLOCK_BUDGET_MS);
        self.deadline_ms.store(
            (self.epoch.elapsed() + budget).as_millis() as u64,
            Ordering::Relaxed,
        );
        let table = block_table(&self.lua, 0, block);
        {
            let mut blocks = lock_store(&self.store);
            blocks.clear();
            blocks.push(std::mem::replace(block, DspBlock::new(0, 1, 0.0)));
        }
        let result = table.and_then(|t| self.process.call::<()>((t, p)));
        {
            let mut blocks = lock_store(&self.store);
            if !blocks.is_empty() {
                *block = blocks.swap_remove(0);
            }
            blocks.clear();
        }
        self.deadline_ms.store(0, Ordering::Relaxed);
        result.map_err(|e| format!("process(): {e}"))
    }
}
