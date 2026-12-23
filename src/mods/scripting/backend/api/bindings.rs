use std::collections::BTreeMap;

use crate::scripting::value::ScriptValue;

use super::context::ScriptContext;
use super::{
    audio_fx, camera_hud, core, cutscenes, gameplay, menus, modchart, notes, preferences, progress,
    scoring, shaders, stage, text_tweens,
};

/// Language-agnostic signature for every scripting API function.
pub type ScriptApiFn = fn(&mut ScriptContext, &[ScriptValue]) -> Result<ScriptValue, String>;

/// Authoritative runtime binding descriptor shared by all scripting backends.
#[derive(Clone, Copy)]
pub struct ScriptApiEntry {
    pub names: &'static [&'static str],
    pub arities: &'static [usize],
    pub handler: ScriptApiFn,
}

impl ScriptApiEntry {
    pub const fn new(
        names: &'static [&'static str],
        arities: &'static [usize],
        handler: ScriptApiFn,
    ) -> Self {
        Self {
            names,
            arities,
            handler,
        }
    }
}

/// Collects every scripting API binding across all engine domains.
/// Backends iterate this single list instead of duplicating function implementations.
pub fn collect_api_entries() -> Vec<ScriptApiEntry> {
    let mut entries = Vec::with_capacity(280);
    entries.extend(core::api_entries());
    entries.extend(gameplay::api_entries());
    entries.extend(camera_hud::api_entries());
    entries.extend(stage::api_entries());
    entries.extend(notes::api_entries());
    entries.extend(modchart::api_entries());
    entries.extend(scoring::api_entries());
    entries.extend(text_tweens::api_entries());
    entries.extend(shaders::api_entries());
    entries.extend(preferences::api_entries());
    entries.extend(menus::api_entries());
    entries.extend(progress::api_entries());
    entries.extend(audio_fx::api_entries());
    entries.extend(cutscenes::api_entries());
    entries
}

/// The API function called `name` (any of its aliases), for callers outside a script such as
/// cutscene steps.
pub fn find_api_entry(name: &str) -> Option<&'static ScriptApiEntry> {
    static ENTRIES: std::sync::OnceLock<std::collections::HashMap<&'static str, ScriptApiEntry>> =
        std::sync::OnceLock::new();
    ENTRIES
        .get_or_init(|| {
            let mut map = std::collections::HashMap::new();
            for entry in collect_api_entries() {
                for name in entry.names {
                    map.entry(*name).or_insert(entry);
                }
            }
            map
        })
        .get(name)
}

pub(crate) fn arg(args: &[ScriptValue], idx: usize) -> Result<&ScriptValue, String> {
    args.get(idx)
        .ok_or_else(|| format!("missing argument {}", idx + 1))
}

pub(crate) fn arg_str(args: &[ScriptValue], idx: usize) -> Result<&str, String> {
    let val = arg(args, idx)?;
    val.as_str().ok_or_else(|| {
        format!(
            "expected string for argument {}, got {}",
            idx + 1,
            val.type_name()
        )
    })
}

pub(crate) fn arg_bool(args: &[ScriptValue], idx: usize) -> Result<bool, String> {
    let val = arg(args, idx)?;
    val.as_bool().ok_or_else(|| {
        format!(
            "expected bool for argument {}, got {}",
            idx + 1,
            val.type_name()
        )
    })
}

pub(crate) fn val_f64(val: &ScriptValue) -> Result<f64, String> {
    val.as_f64()
        .ok_or_else(|| format!("expected numeric value, got {}", val.type_name()))
}

pub(crate) fn arg_f64(args: &[ScriptValue], idx: usize) -> Result<f64, String> {
    val_f64(arg(args, idx)?)
}

pub(crate) fn arg_f32(args: &[ScriptValue], idx: usize) -> Result<f32, String> {
    Ok(arg_f64(args, idx)? as f32)
}

pub(crate) fn val_i64(val: &ScriptValue) -> Result<i64, String> {
    val.as_i64()
        .ok_or_else(|| format!("expected integer value, got {}", val.type_name()))
}

pub(crate) fn arg_i64(args: &[ScriptValue], idx: usize) -> Result<i64, String> {
    val_i64(arg(args, idx)?)
}

pub(crate) fn val_usize(val: &ScriptValue) -> Result<usize, String> {
    let i = val_i64(val)?;
    usize::try_from(i).map_err(|_| format!("expected non-negative index, got {i}"))
}

pub(crate) fn arg_usize(args: &[ScriptValue], idx: usize) -> Result<usize, String> {
    val_usize(arg(args, idx)?)
}

pub(crate) fn arg_str_or_i64(args: &[ScriptValue], idx: usize) -> Result<String, String> {
    let val = arg(args, idx)?;
    if let Some(s) = val.as_str() {
        Ok(s.to_string())
    } else {
        Ok(val_i64(val)?.to_string())
    }
}

pub(crate) fn arg_list(args: &[ScriptValue], idx: usize) -> Result<&[ScriptValue], String> {
    let val = arg(args, idx)?;
    match val {
        ScriptValue::List(items) => Ok(items.as_slice()),
        // Lua uses `{}` for both empty tables and empty arrays.
        ScriptValue::Map(map) if map.is_empty() => Ok(&[]),
        _ => Err(format!(
            "expected array for argument {}, got {}",
            idx + 1,
            val.type_name()
        )),
    }
}

pub(crate) fn arg_map(
    args: &[ScriptValue],
    idx: usize,
) -> Result<&BTreeMap<String, ScriptValue>, String> {
    let val = arg(args, idx)?;
    val.as_map().ok_or_else(|| {
        format!(
            "expected object map for argument {}, got {}",
            idx + 1,
            val.type_name()
        )
    })
}

pub(crate) fn vec2_f32_list(pair: [f32; 2]) -> ScriptValue {
    ScriptValue::List(vec![
        ScriptValue::Float(f64::from(pair[0])),
        ScriptValue::Float(f64::from(pair[1])),
    ])
}

pub(crate) fn vec2_f64_list(pair: [f64; 2]) -> ScriptValue {
    ScriptValue::List(vec![
        ScriptValue::Float(pair[0]),
        ScriptValue::Float(pair[1]),
    ])
}

pub(crate) fn vec2_bool_list(pair: [bool; 2]) -> ScriptValue {
    ScriptValue::List(vec![ScriptValue::Bool(pair[0]), ScriptValue::Bool(pair[1])])
}
