//! Judgement windows, clear-rank labels and judgement popup style.

use std::collections::BTreeMap;

use crate::play::hud::grading::{ClearRule, GradeRule};
use crate::scripting::api::{ScriptCommand, ScriptJudgementTier, ScriptPopupStyle};
use crate::scripting::value::ScriptValue;

use super::bindings::{ScriptApiEntry, arg_f32, arg_f64, arg_str};
use super::context::ScriptContext;

const BASE_TIERS: [&str; 4] = ["sick", "good", "bad", "shit"];
const RANKS: [&str; 6] = ["marvelous", "perfect", "excellent", "great", "good", "loss"];

fn field<'a>(map: &'a BTreeMap<String, ScriptValue>, keys: &[&str]) -> Option<&'a ScriptValue> {
    keys.iter()
        .filter_map(|k| map.get(*k))
        .find(|v| !matches!(v, ScriptValue::Null))
}

fn opt_f64(
    map: &BTreeMap<String, ScriptValue>,
    keys: &[&str],
    ctx: &str,
) -> Result<Option<f64>, String> {
    match field(map, keys) {
        None => Ok(None),
        Some(v) => v
            .as_f64()
            .filter(|n| n.is_finite())
            .map(Some)
            .ok_or_else(|| format!("{ctx}: '{}' must be a number", keys[0])),
    }
}

fn opt_bool(
    map: &BTreeMap<String, ScriptValue>,
    keys: &[&str],
    ctx: &str,
) -> Result<Option<bool>, String> {
    match field(map, keys) {
        None => Ok(None),
        Some(v) => v
            .as_bool()
            .map(Some)
            .ok_or_else(|| format!("{ctx}: '{}' must be a boolean", keys[0])),
    }
}

/// Parses one `set_judgements` entry.
pub(crate) fn parse_tier(value: &ScriptValue) -> Result<ScriptJudgementTier, String> {
    let ctx = "set_judgements";
    let map = value.as_map().ok_or_else(|| {
        format!(
            "{ctx}: each judgement must be a map, got {}",
            value.type_name()
        )
    })?;
    let name = field(map, &["name"])
        .and_then(ScriptValue::as_str)
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("{ctx}: every judgement needs a 'name'"))?;
    let window_ms = opt_f64(map, &["window", "window_ms", "ms"], ctx)?
        .filter(|w| *w > 0.0)
        .ok_or_else(|| format!("{ctx}: '{name}' needs a positive 'window' in milliseconds"))?;
    let base = match field(map, &["base", "as"]).and_then(ScriptValue::as_str) {
        Some(b) => b.trim().to_ascii_lowercase(),
        None if BASE_TIERS.contains(&name.as_str()) => name.clone(),
        None => {
            return Err(format!(
                "{ctx}: '{name}' needs a 'base' (sick, good, bad or shit)"
            ));
        }
    };
    if !BASE_TIERS.contains(&base.as_str()) {
        return Err(format!(
            "{ctx}: '{name}' has base '{base}' (expected sick, good, bad or shit)"
        ));
    }
    Ok(ScriptJudgementTier {
        name,
        window_ms,
        base,
        health: opt_f64(map, &["health"], ctx)?,
        score: opt_f64(map, &["score"], ctx)?.map(|s| s.round() as i64),
        combo_break: opt_bool(map, &["combo_break", "comboBreak", "break_combo"], ctx)?,
        splash: opt_bool(map, &["splash", "splashes"], ctx)?,
    })
}

fn api_set_judgements(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
) -> Result<ScriptValue, String> {
    let list = args
        .first()
        .and_then(ScriptValue::as_list)
        .ok_or("set_judgements: expected a list of judgement maps")?;
    let tiers = list.iter().map(parse_tier).collect::<Result<Vec<_>, _>>()?;
    if tiers.is_empty() {
        return Err("set_judgements: the list is empty (use reset_judgements)".to_string());
    }
    ctx.commands.push(ScriptCommand::SetJudgements(tiers));
    Ok(ScriptValue::Null)
}

fn api_reset_judgements(ctx: &mut ScriptContext, _: &[ScriptValue]) -> Result<ScriptValue, String> {
    ctx.commands.push(ScriptCommand::SetJudgements(Vec::new()));
    Ok(ScriptValue::Null)
}

fn api_judgement_count(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
) -> Result<ScriptValue, String> {
    let name = arg_str(args, 0)?.trim().to_ascii_lowercase();
    let count = ctx
        .snapshot
        .judgement_counts
        .get(&name)
        .copied()
        .unwrap_or(0);
    Ok(ScriptValue::Int(i64::from(count)))
}

fn api_set_rank_name(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let rank = arg_str(args, 0)?.trim().to_ascii_lowercase();
    if !RANKS.contains(&rank.as_str()) {
        return Err(format!(
            "set_rank_name: unknown rank '{rank}' (expected {})",
            RANKS.join(", ")
        ));
    }
    let label = if args.len() >= 2 {
        let l = arg_str(args, 1)?;
        (!l.is_empty()).then(|| l.to_string())
    } else {
        None
    };
    ctx.commands
        .push(ScriptCommand::SetRankName { rank, label });
    Ok(ScriptValue::Null)
}

/// `popup_style("classic" | "pulse")` or `popup_style(#{ mode, x, y, scale, duration, hide,
/// combo_y, combo_spacing })`.
/// An easing name (`quadOut`, `sineInOut`, `linear`, …) for a bop or pulse curve.
pub(crate) fn parse_ease_arg(
    value: &ScriptValue,
    ctx: &str,
) -> Result<crate::utils::easing::EaseKind, String> {
    let name = value
        .as_str()
        .ok_or_else(|| format!("{ctx}: ease must be a name such as \"quadOut\""))?;
    crate::utils::easing::EaseKind::from_name(name, "").ok_or_else(|| {
        format!("{ctx}: '{name}' is not a curve (use e.g. linear, quadOut, sineInOut)")
    })
}

pub(crate) fn parse_popup_style(value: &ScriptValue) -> Result<ScriptPopupStyle, String> {
    let ctx = "popup_style";
    let mode_of = |s: &str| match s.trim().to_ascii_lowercase().as_str() {
        "classic" | "vslice" | "default" => Ok(false),
        "pulse" | "fixed" => Ok(true),
        other => Err(format!(
            "{ctx}: unknown mode '{other}' (expected classic or pulse)"
        )),
    };
    if let Some(mode) = value.as_str() {
        return Ok(ScriptPopupStyle {
            pulse: mode_of(mode)?,
            ..ScriptPopupStyle::default()
        });
    }
    let map = value.as_map().ok_or_else(|| {
        format!(
            "{ctx}: expected a mode name or a map, got {}",
            value.type_name()
        )
    })?;
    let pulse = match field(map, &["mode"]).and_then(ScriptValue::as_str) {
        Some(m) => mode_of(m)?,
        None => true,
    };
    let f = |keys: &[&str]| opt_f64(map, keys, ctx).map(|v| v.map(|n| n as f32));
    Ok(ScriptPopupStyle {
        pulse,
        x: f(&["x"])?,
        y: f(&["y"])?,
        pulse_scale: f(&["scale", "pulse_scale"])?,
        pulse_s: f(&["duration", "pulse", "pulse_s"])?,
        pulse_ease: field(map, &["ease", "pulse_ease"])
            .map(|v| parse_ease_arg(v, ctx))
            .transpose()?,
        hide_after_s: f(&["hide", "hide_after", "hide_after_s"])?,
        combo_offset_y: f(&["combo_y", "combo_offset_y"])?,
        combo_spacing: f(&["combo_spacing", "spacing"])?,
    })
}

fn api_popup_style(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let value = args.first().ok_or("popup_style: missing argument")?;
    let style = parse_popup_style(value)?;
    ctx.commands.push(ScriptCommand::SetPopupStyle(style));
    Ok(ScriptValue::Null)
}

fn list_arg<'a>(args: &'a [ScriptValue], name: &str) -> Result<&'a [ScriptValue], String> {
    args.first()
        .and_then(ScriptValue::as_list)
        .ok_or_else(|| format!("{name}: expected a list of rule maps"))
}

fn none_label_arg(args: &[ScriptValue], name: &str) -> Result<String, String> {
    match args.get(1) {
        None | Some(ScriptValue::Null) => Ok(String::new()),
        Some(v) => v
            .as_str()
            .map(str::to_string)
            .ok_or_else(|| format!("{name}: the label before the first note must be a string")),
    }
}

fn rule_map<'a>(
    value: &'a ScriptValue,
    ctx: &str,
) -> Result<(&'a BTreeMap<String, ScriptValue>, String), String> {
    let map = value
        .as_map()
        .ok_or_else(|| format!("{ctx}: each rule must be a map, got {}", value.type_name()))?;
    let name = field(map, &["name"])
        .and_then(ScriptValue::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| format!("{ctx}: every rule needs a 'name'"))?
        .to_string();
    Ok((map, name))
}

/// Parses one `set_clear_types` rule: `#{name, only: [judgements], max_breaks}`.
pub(crate) fn parse_clear_rule(value: &ScriptValue) -> Result<ClearRule, String> {
    let ctx = "set_clear_types";
    let (map, name) = rule_map(value, ctx)?;
    let only = match field(map, &["only"]) {
        None => Vec::new(),
        Some(v) => v
            .as_list()
            .ok_or_else(|| format!("{ctx}: '{name}'.only must be a list of judgement names"))?
            .iter()
            .map(|j| {
                j.as_str()
                    .map(|s| s.trim().to_ascii_lowercase())
                    .ok_or_else(|| format!("{ctx}: '{name}'.only must hold strings"))
            })
            .collect::<Result<_, _>>()?,
    };
    let max_breaks = opt_f64(map, &["max_breaks", "breaks", "maxBreaks"], ctx)?
        .map(|n| {
            if n < 0.0 {
                Err(format!("{ctx}: '{name}'.max_breaks cannot be negative"))
            } else {
                Ok(n.min(f64::from(u32::MAX)) as u32)
            }
        })
        .transpose()?;
    Ok(ClearRule {
        name,
        only,
        max_breaks,
    })
}

/// Parses one `set_grades` rule: `#{name, accuracy, clear}`.
pub(crate) fn parse_grade_rule(value: &ScriptValue) -> Result<GradeRule, String> {
    let ctx = "set_grades";
    let (map, name) = rule_map(value, ctx)?;
    let clear = match field(map, &["clear"]) {
        None => None,
        Some(v) => Some(
            v.as_str()
                .ok_or_else(|| format!("{ctx}: '{name}'.clear must be a clear-type name"))?
                .to_string(),
        ),
    };
    Ok(GradeRule {
        name,
        min_accuracy: opt_f64(map, &["accuracy", "min_accuracy", "acc"], ctx)?,
        clear,
    })
}

fn api_set_grades(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let rules = list_arg(args, "set_grades")?
        .iter()
        .map(parse_grade_rule)
        .collect::<Result<Vec<_>, _>>()?;
    ctx.commands.push(ScriptCommand::SetGrades {
        rules,
        none_label: none_label_arg(args, "set_grades")?,
    });
    Ok(ScriptValue::Null)
}

fn api_set_clear_types(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
) -> Result<ScriptValue, String> {
    let rules = list_arg(args, "set_clear_types")?
        .iter()
        .map(parse_clear_rule)
        .collect::<Result<Vec<_>, _>>()?;
    ctx.commands.push(ScriptCommand::SetClearTypes {
        rules,
        none_label: none_label_arg(args, "set_clear_types")?,
    });
    Ok(ScriptValue::Null)
}

fn api_grade(ctx: &mut ScriptContext, _: &[ScriptValue]) -> Result<ScriptValue, String> {
    Ok(ScriptValue::String(ctx.snapshot.grade.clone()))
}

fn api_clear_type(ctx: &mut ScriptContext, _: &[ScriptValue]) -> Result<ScriptValue, String> {
    Ok(ScriptValue::String(ctx.snapshot.clear_type.clone()))
}

/// `set_hud_bop(amount)`: HUD zoom added on each camera bop (V-Slice: 0.03; 0 turns it off).
fn api_set_hud_bop(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let amount = arg_f64(args, 0)?;
    if !amount.is_finite() || amount < 0.0 {
        return Err("set_hud_bop: amount must be a number >= 0".to_string());
    }
    ctx.commands.push(ScriptCommand::SetHudBop(Some(amount)));
    Ok(ScriptValue::Null)
}

fn api_reset_hud_bop(ctx: &mut ScriptContext, _: &[ScriptValue]) -> Result<ScriptValue, String> {
    ctx.commands.push(ScriptCommand::SetHudBop(None));
    Ok(ScriptValue::Null)
}

/// `botplay_text_pos(x, y[, align])`: bottom point of the botplay text in screen pixels.
fn api_botplay_text_pos(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
) -> Result<ScriptValue, String> {
    let align = if args.len() >= 3 {
        arg_str(args, 2)?.trim().to_ascii_lowercase()
    } else {
        "left".to_string()
    };
    if !["left", "center", "centre", "right"].contains(&align.as_str()) {
        return Err(format!(
            "botplay_text_pos: unknown align '{align}' (expected left, center or right)"
        ));
    }
    ctx.commands.push(ScriptCommand::SetBotplayTextPos {
        pos: [arg_f32(args, 0)?, arg_f32(args, 1)?],
        align,
    });
    Ok(ScriptValue::Null)
}

pub(crate) fn api_entries() -> Vec<ScriptApiEntry> {
    vec![
        ScriptApiEntry::new(&["set_judgements"], &[1], api_set_judgements),
        ScriptApiEntry::new(&["reset_judgements"], &[0], api_reset_judgements),
        ScriptApiEntry::new(&["judgement_count"], &[1], api_judgement_count),
        ScriptApiEntry::new(&["set_rank_name"], &[1, 2], api_set_rank_name),
        ScriptApiEntry::new(&["popup_style"], &[1], api_popup_style),
        ScriptApiEntry::new(&["set_grades"], &[1, 2], api_set_grades),
        ScriptApiEntry::new(&["set_clear_types"], &[1, 2], api_set_clear_types),
        ScriptApiEntry::new(&["grade"], &[0], api_grade),
        ScriptApiEntry::new(&["set_hud_bop"], &[1], api_set_hud_bop),
        ScriptApiEntry::new(&["reset_hud_bop"], &[0], api_reset_hud_bop),
        ScriptApiEntry::new(&["botplay_text_pos"], &[2, 3], api_botplay_text_pos),
        ScriptApiEntry::new(&["clear_type"], &[0], api_clear_type),
    ]
}
