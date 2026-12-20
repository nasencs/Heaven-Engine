//! Native modchart API: StepMania-style modifiers on a beat timeline.

use crate::play::notes::modchart::{LANE_SLOTS, ModTarget, Modifier};
use crate::scripting::api::ScriptCommand;
use crate::scripting::value::ScriptValue;
use crate::utils::easing::EaseKind;

use super::bindings::{ScriptApiEntry, arg_f32, arg_f64, arg_str, arg_str_or_i64};
use super::context::ScriptContext;

fn arg_modifier(args: &[ScriptValue], idx: usize) -> Result<Modifier, String> {
    let name = arg_str(args, idx)?;
    Modifier::from_name(name).ok_or_else(|| format!("unknown modifier '{name}'"))
}

/// Optional target at `idx`: `"both"` (default), `"player"`, `"opponent"` or a lane `0..8`.
fn arg_target(args: &[ScriptValue], idx: usize) -> Result<ModTarget, String> {
    if args.len() <= idx || matches!(args[idx], ScriptValue::Null) {
        return Ok(ModTarget::Both);
    }
    let raw = arg_str_or_i64(args, idx)?;
    ModTarget::parse(&raw).ok_or_else(|| {
        format!("unknown modifier target '{raw}' (use \"both\", \"player\", \"opponent\" or 0-7)")
    })
}

/// `None` for `"instant"`, otherwise the easing curve (unknown names are linear, as in
/// `tween`).
fn arg_ease(args: &[ScriptValue], idx: usize) -> Result<Option<EaseKind>, String> {
    Ok(EaseKind::from_name(arg_str(args, idx)?, ""))
}

fn arg_beat(args: &[ScriptValue], idx: usize, what: &str) -> Result<f64, String> {
    let v = arg_f64(args, idx)?;
    if v.is_finite() {
        Ok(v)
    } else {
        Err(format!("{what} must be a finite number"))
    }
}

fn push_mod(
    ctx: &mut ScriptContext,
    modifier: Modifier,
    target: ModTarget,
    start_beat: Option<f64>,
    len_beats: f64,
    value: f32,
    ease: Option<EaseKind>,
) {
    ctx.commands.push(ScriptCommand::ScheduleMod {
        modifier,
        target,
        start_beat,
        len_beats: len_beats.max(0.0),
        value,
        ease,
    });
}

/// `set_mod(name, value[, target])`
fn api_set_mod(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let m = arg_modifier(args, 0)?;
    let value = arg_f32(args, 1)?;
    let target = arg_target(args, 2)?;
    push_mod(ctx, m, target, None, 0.0, value, None);
    Ok(ScriptValue::Null)
}

/// `ease_mod(name, value, beats, ease[, target])`
fn api_ease_mod(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let m = arg_modifier(args, 0)?;
    let value = arg_f32(args, 1)?;
    let beats = arg_beat(args, 2, "beats")?;
    let ease = arg_ease(args, 3)?;
    let target = arg_target(args, 4)?;
    push_mod(ctx, m, target, None, beats, value, ease);
    Ok(ScriptValue::Null)
}

/// `set_mod_at(beat, name, value[, target])`
fn api_set_mod_at(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let beat = arg_beat(args, 0, "beat")?;
    let m = arg_modifier(args, 1)?;
    let value = arg_f32(args, 2)?;
    let target = arg_target(args, 3)?;
    push_mod(ctx, m, target, Some(beat), 0.0, value, None);
    Ok(ScriptValue::Null)
}

/// `ease_mod_at(beat, name, value, beats, ease[, target])`
fn api_ease_mod_at(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let beat = arg_beat(args, 0, "beat")?;
    let m = arg_modifier(args, 1)?;
    let value = arg_f32(args, 2)?;
    let beats = arg_beat(args, 3, "beats")?;
    let ease = arg_ease(args, 4)?;
    let target = arg_target(args, 5)?;
    push_mod(ctx, m, target, Some(beat), beats, value, ease);
    Ok(ScriptValue::Null)
}

/// `get_mod(name[, target])`: this frame's value (of the first lane of `target`).
fn api_get_mod(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let m = arg_modifier(args, 0)?;
    let target = arg_target(args, 1)?;
    let slot = target.slots().start.min(LANE_SLOTS - 1);
    let value = ctx
        .snapshot
        .mod_values
        .as_ref()
        .and_then(|v| v.get(slot))
        .map_or(m.neutral(), |lane| lane[m.index()]);
    Ok(ScriptValue::Float(f64::from(value)))
}

/// `clear_mods([target])`
fn api_clear_mods(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let target = arg_target(args, 0)?;
    ctx.commands.push(ScriptCommand::ClearMods { target });
    Ok(ScriptValue::Null)
}

pub(crate) fn api_entries() -> Vec<ScriptApiEntry> {
    vec![
        ScriptApiEntry::new(&["set_mod"], &[2, 3], api_set_mod),
        ScriptApiEntry::new(&["ease_mod"], &[4, 5], api_ease_mod),
        ScriptApiEntry::new(&["set_mod_at"], &[3, 4], api_set_mod_at),
        ScriptApiEntry::new(&["ease_mod_at"], &[5, 6], api_ease_mod_at),
        ScriptApiEntry::new(&["get_mod"], &[1, 2], api_get_mod),
        ScriptApiEntry::new(&["clear_mods"], &[0, 1], api_clear_mods),
    ]
}
