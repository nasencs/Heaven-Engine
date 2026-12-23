//! The player's progress and the date: saved scores (V-Slice `Save.hasBeatenSong` and
//! `hasBeatenLevel`), which mods use to unlock songs and instrumentals, and the local date for
//! dated events.

use std::collections::BTreeMap;

use crate::core::local_time;
use crate::core::save::DEFAULT_BEATEN_DIFFICULTIES;
use crate::scripting::value::ScriptValue;

use super::bindings::{ScriptApiEntry, arg_str};
use super::context::ScriptContext;

/// Difficulty list argument `idx`: a string, an array of strings, or nothing / `nil` for
/// easy, normal and hard.
fn difficulties_arg(args: &[ScriptValue], idx: usize) -> Result<Vec<String>, String> {
    let to_ids = |items: &[ScriptValue]| {
        items
            .iter()
            .map(|item| {
                item.as_str().map(str::to_string).ok_or_else(|| {
                    format!(
                        "expected difficulty names in argument {}, got {}",
                        idx + 1,
                        item.type_name()
                    )
                })
            })
            .collect()
    };
    match args.get(idx) {
        None | Some(ScriptValue::Null) => Ok(DEFAULT_BEATEN_DIFFICULTIES
            .iter()
            .map(|d| (*d).to_string())
            .collect()),
        Some(ScriptValue::String(id)) => Ok(vec![id.to_string()]),
        Some(ScriptValue::List(items)) => to_ids(items),
        // Lua's empty table.
        Some(ScriptValue::Map(map)) if map.is_empty() => Ok(Vec::new()),
        Some(other) => Err(format!(
            "expected a difficulty or an array of them for argument {}, got {}",
            idx + 1,
            other.type_name()
        )),
    }
}

/// Optional variation argument `idx`; nothing or `nil` is the default variation.
fn variation_arg(args: &[ScriptValue], idx: usize) -> Result<String, String> {
    match args.get(idx) {
        None | Some(ScriptValue::Null) => Ok(String::new()),
        Some(_) => Ok(arg_str(args, idx)?.to_string()),
    }
}

fn api_song_beaten(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let song_id = arg_str(args, 0)?.trim();
    let difficulties = difficulties_arg(args, 1)?;
    let variation = variation_arg(args, 2)?;
    Ok(ScriptValue::Bool(ctx.save_scores.has_beaten_song(
        song_id,
        &difficulties,
        &variation,
    )))
}

fn api_level_beaten(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let level_id = arg_str(args, 0)?.trim();
    let difficulties = difficulties_arg(args, 1)?;
    let variation = variation_arg(args, 2)?;
    Ok(ScriptValue::Bool(ctx.save_scores.has_beaten_level(
        level_id,
        &difficulties,
        &variation,
    )))
}

fn api_date(_ctx: &mut ScriptContext, _args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let now = local_time::now_local();
    let mut map = BTreeMap::new();
    map.insert("year".to_string(), ScriptValue::Int(now.year));
    for (key, value) in [
        ("month", now.month),
        ("day", now.day),
        ("hour", now.hour),
        ("minute", now.minute),
        ("second", now.second),
        ("weekday", now.weekday),
    ] {
        map.insert(key.to_string(), ScriptValue::Int(i64::from(value)));
    }
    Ok(ScriptValue::Map(map))
}

pub(crate) fn api_entries() -> Vec<ScriptApiEntry> {
    vec![
        ScriptApiEntry::new(&["song_beaten"], &[1, 2, 3], api_song_beaten),
        ScriptApiEntry::new(&["level_beaten"], &[1, 2, 3], api_level_beaten),
        ScriptApiEntry::new(&["date"], &[0], api_date),
    ]
}
