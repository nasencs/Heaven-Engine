//! Effect scripts: `effects/<id>.rhai` or `effects/<id>.lua`, loaded on the game thread and
//! run block by block on their own worker thread (`core::audio::fx::script`).
//!
//! An effect script is separate from gameplay scripts: it sees only its audio block, its
//! parameters and its own state, never the game. Both languages share one contract:
//! - `params` (optional): parameter name → `[min, max, default]`; a function returning that map
//!   (Rhai: `fn params()`, Lua: a `params` table or function).
//! - `init(rate)` (optional): called once with the sample rate in Hz.
//! - `process(buf, p)`: called for every block. `buf` is the audio block, `p` maps parameter
//!   names to their current values. State lives in `this` (Rhai) or in script locals (Lua).
//!
//! The block offers `frames`, `channels`, `rate`, `get(frame, ch)`, `set(frame, ch, v)` (frames
//! and channels from 0 in Rhai, from 1 in Lua) and the native helpers `dsp_gain`,
//! `dsp_gain_ramp`, `dsp_drive`, `dsp_crush`, `dsp_mix`, `dsp_pan`, `dsp_clear`, `dsp_copy` and
//! `dsp_peak` (see [`DspBlock`]), callable as functions (`dsp_gain(buf, 0.5)`) or methods.

mod lua;
mod rhai;

use std::borrow::Cow;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::core::audio::fx::param::ParamSpec;
use crate::core::audio::fx::script::MAX_SCRIPT_PARAMS;
use crate::core::audio::fx::{DspBlock, DspProgram};
use crate::mods::ModRegistry;

/// Longest a script may spend on one block before it is stopped as stuck, in milliseconds.
/// A block lasts about 5 ms, so a script anywhere near this is already far too slow.
pub const EFFECT_SCRIPT_BLOCK_BUDGET_MS: u64 = 250;

/// An effect script ready to run: its program and declared parameters.
pub struct LoadedEffectScript {
    pub program: Box<dyn DspProgram>,
    pub params: Vec<ParamSpec>,
    /// Path of the script file, for messages.
    pub file: String,
}

/// Loads effect `id` from `effects/<id>.rhai` or `effects/<id>.lua` and runs its setup for
/// `sample_rate` Hz.
pub fn load_effect_script(
    mods: &ModRegistry,
    id: &str,
    sample_rate: u32,
) -> Result<LoadedEffectScript, String> {
    let id = id.trim();
    let valid = !id.is_empty()
        && id
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '/' | '.'));
    if !valid {
        return Err(format!("invalid effect id '{id}'"));
    }
    let path = mods
        .resolve_with_extensions(&format!("effects/{id}"), &[".rhai", ".lua"])
        .ok_or_else(|| format!("no effects/{id}.rhai or effects/{id}.lua"))?;
    let source = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let file = path.display().to_string();
    load_effect_source(&path, &source, sample_rate)
        .map(|(program, params)| LoadedEffectScript {
            program,
            params,
            file: file.clone(),
        })
        .map_err(|e| format!("{file}: {e}"))
}

/// Compiles an effect script by its extension (`rhai` or `lua`).
pub fn load_effect_source(
    path: &Path,
    source: &str,
    sample_rate: u32,
) -> Result<(Box<dyn DspProgram>, Vec<ParamSpec>), String> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match ext.as_str() {
        "rhai" => rhai::load(source, sample_rate),
        "lua" => lua::load(source, sample_rate),
        other => Err(format!("effect scripts are .rhai or .lua, not '.{other}'")),
    }
}

/// Builds the parameter list from `(name, [min, max, default])` entries.
fn param_specs(entries: Vec<(String, Vec<f64>)>) -> Result<Vec<ParamSpec>, String> {
    if entries.len() > MAX_SCRIPT_PARAMS {
        return Err(format!(
            "at most {MAX_SCRIPT_PARAMS} parameters, got {}",
            entries.len()
        ));
    }
    let mut specs: Vec<ParamSpec> = Vec::with_capacity(entries.len());
    for (name, range) in entries {
        let name = name.trim().to_string();
        let [min, max, default] = range.as_slice() else {
            return Err(format!(
                "parameter '{name}' must be [min, max, default], got {} numbers",
                range.len()
            ));
        };
        let (min, max, default) = (*min as f32, *max as f32, *default as f32);
        if name.is_empty() || !min.is_finite() || !max.is_finite() || min > max {
            return Err(format!("parameter '{name}': invalid range {min}..{max}"));
        }
        if specs.iter().any(|s| s.name.eq_ignore_ascii_case(&name)) {
            return Err(format!("parameter '{name}' declared twice"));
        }
        let default = if default.is_finite() {
            default.clamp(min, max)
        } else {
            min
        };
        specs.push(ParamSpec {
            name: Cow::Owned(name),
            min,
            max,
            default,
        });
    }
    // Declaration order of a map is not meaningful: keep a stable, sorted order.
    specs.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(specs)
}

/// The block as scripts hold it: a cheap handle, so a script's changes reach the block the
/// worker hands back.
#[derive(Clone)]
pub(crate) struct ScriptBlock(Arc<Mutex<DspBlock>>);

impl ScriptBlock {
    fn new(block: DspBlock) -> Self {
        Self(Arc::new(Mutex::new(block)))
    }

    fn lock(&self) -> MutexGuard<'_, DspBlock> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Swaps `block` in and out of the handle around one call.
    fn swap(&self, block: &mut DspBlock) {
        std::mem::swap(&mut *self.lock(), block);
    }

    fn copy(&self) -> Self {
        Self::new(self.lock().copy())
    }

    /// `self = dry + (self - dry) * wet`; mixing a block with itself changes nothing.
    fn mix(&self, dry: &ScriptBlock, wet: f32) {
        if Arc::ptr_eq(&self.0, &dry.0) {
            return;
        }
        let dry = dry.lock().clone();
        self.lock().mix(&dry, wet);
    }
}
