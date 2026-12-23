use std::collections::BTreeMap;

use serde_json::json;

use crate::core::preferences::{CORE_PREFERENCE_KEYS, ModPrefDef, ModPrefKind};
use crate::scripting::value::ScriptValue;

use super::bindings::{
    ScriptApiEntry, arg, arg_bool, arg_f64, arg_i64, arg_list, arg_map, arg_str,
};
use super::context::ScriptContext;

fn current_mod_ns(ctx: &ScriptContext) -> &str {
    if ctx.current_mod_id.trim().is_empty() {
        "global"
    } else {
        ctx.current_mod_id.as_str()
    }
}

fn api_pref_get(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let key = arg_str(args, 0)?;
    Ok(ctx
        .preferences
        .get(key)
        .map(|v| ScriptValue::from_json(&v))
        .unwrap_or(ScriptValue::Null))
}

fn api_pref_get_saved(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
) -> Result<ScriptValue, String> {
    let key = arg_str(args, 0)?;
    Ok(ctx
        .preferences
        .get_saved(key)
        .map(|v| ScriptValue::from_json(&v))
        .unwrap_or(ScriptValue::Null))
}

fn api_pref_override(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let key = arg_str(args, 0)?;
    let val = arg(args, 1)?.to_json();
    let applied = ctx.preferences.set_override(key, val)?;
    Ok(ScriptValue::from_json(&applied))
}

fn api_pref_set_saved(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
) -> Result<ScriptValue, String> {
    let key = arg_str(args, 0)?;
    let val = arg(args, 1)?.to_json();
    let applied = ctx.preferences.set_saved(key, val)?;
    Ok(ScriptValue::from_json(&applied))
}

fn api_pref_set(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let key = arg_str(args, 0)?;
    let val = arg(args, 1)?.to_json();
    let persist = args.get(2).and_then(ScriptValue::as_bool).unwrap_or(false);
    let applied = if persist {
        ctx.preferences.set_saved(key, val)?
    } else {
        ctx.preferences.set_override(key, val)?
    };
    Ok(ScriptValue::from_json(&applied))
}

fn api_pref_clear_override(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
) -> Result<ScriptValue, String> {
    let key = arg_str(args, 0)?;
    Ok(ScriptValue::Bool(ctx.preferences.clear_override(key)))
}

fn api_pref_clear_overrides(
    ctx: &mut ScriptContext,
    _: &[ScriptValue],
) -> Result<ScriptValue, String> {
    ctx.preferences.clear_all_overrides();
    Ok(ScriptValue::Null)
}

fn api_pref_is_overridden(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
) -> Result<ScriptValue, String> {
    let key = arg_str(args, 0)?;
    Ok(ScriptValue::Bool(ctx.preferences.is_overridden(key)))
}

fn api_pref_keys(_: &mut ScriptContext, _: &[ScriptValue]) -> Result<ScriptValue, String> {
    Ok(ScriptValue::List(
        CORE_PREFERENCE_KEYS
            .iter()
            .map(|k| ScriptValue::String((*k).to_string()))
            .collect(),
    ))
}

fn api_pref_all(ctx: &mut ScriptContext, _: &[ScriptValue]) -> Result<ScriptValue, String> {
    let map: BTreeMap<String, ScriptValue> = ctx
        .preferences
        .all_effective_map()
        .into_iter()
        .map(|(k, v)| (k, ScriptValue::from_json(&v)))
        .collect();
    Ok(ScriptValue::Map(map))
}

fn parse_mod_pref_def(
    mod_id: &str,
    key: &str,
    map: &BTreeMap<String, ScriptValue>,
) -> Result<ModPrefDef, String> {
    let trimmed_key = key.trim();
    if trimmed_key.is_empty() {
        return Err("mod preference key cannot be empty".to_string());
    }
    let label = map
        .get("label")
        .or_else(|| map.get("name"))
        .and_then(ScriptValue::as_str)
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(trimmed_key)
        .to_string();
    let description = map
        .get("description")
        .or_else(|| map.get("desc"))
        .and_then(ScriptValue::as_str)
        .unwrap_or("")
        .to_string();
    let default_sv = map
        .get("default")
        .or_else(|| map.get("default_value"))
        .or_else(|| map.get("defaultValue"))
        .or_else(|| map.get("initial"))
        .or_else(|| map.get("value"))
        .cloned()
        .unwrap_or(ScriptValue::Bool(false));
    let default_json = default_sv.to_json();

    let kind_str = map
        .get("type")
        .or_else(|| map.get("kind"))
        .and_then(ScriptValue::as_str)
        .map(|s| s.trim().to_ascii_lowercase());

    let kind = match kind_str.as_deref() {
        Some("bool" | "boolean" | "checkbox") => ModPrefKind::Bool,
        Some("int" | "integer") => ModPrefKind::Int {
            min: map.get("min").and_then(ScriptValue::as_i64).unwrap_or(0),
            max: map.get("max").and_then(ScriptValue::as_i64).unwrap_or(100),
            step: map
                .get("step")
                .and_then(ScriptValue::as_i64)
                .unwrap_or(1)
                .max(1),
        },
        Some("percentage" | "percent" | "pct") => ModPrefKind::Percentage {
            min: map.get("min").and_then(ScriptValue::as_i64).unwrap_or(0),
            max: map.get("max").and_then(ScriptValue::as_i64).unwrap_or(100),
            step: map
                .get("step")
                .and_then(ScriptValue::as_i64)
                .unwrap_or(10)
                .max(1),
        },
        Some("float" | "number" | "num") => ModPrefKind::Float {
            min: map.get("min").and_then(ScriptValue::as_f64).unwrap_or(0.0),
            max: map.get("max").and_then(ScriptValue::as_f64).unwrap_or(10.0),
            step: map
                .get("step")
                .and_then(ScriptValue::as_f64)
                .unwrap_or(0.1)
                .abs()
                .max(0.01),
        },
        Some("enum" | "choice" | "select") => {
            let (options, labels) = match map
                .get("options")
                .or_else(|| map.get("values"))
                .and_then(ScriptValue::as_list)
            {
                Some(list) => enum_options(list)?,
                None => (Vec::new(), Vec::new()),
            };
            ModPrefKind::Enum { options, labels }
        }
        Some("string" | "str" | "text") => ModPrefKind::String,
        Some("key") => ModPrefKind::Key,
        Some(other) => return Err(format!("unsupported mod preference type '{other}'")),
        None => match &default_sv {
            ScriptValue::Bool(_) => ModPrefKind::Bool,
            ScriptValue::Int(_) => ModPrefKind::Int {
                min: map.get("min").and_then(ScriptValue::as_i64).unwrap_or(0),
                max: map.get("max").and_then(ScriptValue::as_i64).unwrap_or(100),
                step: map
                    .get("step")
                    .and_then(ScriptValue::as_i64)
                    .unwrap_or(1)
                    .max(1),
            },
            ScriptValue::Float(_) => ModPrefKind::Float {
                min: map.get("min").and_then(ScriptValue::as_f64).unwrap_or(0.0),
                max: map.get("max").and_then(ScriptValue::as_f64).unwrap_or(10.0),
                step: map
                    .get("step")
                    .and_then(ScriptValue::as_f64)
                    .unwrap_or(0.1)
                    .abs()
                    .max(0.01),
            },
            _ => ModPrefKind::String,
        },
    };

    Ok(ModPrefDef {
        mod_id: mod_id.to_string(),
        key: trimmed_key.to_string(),
        label,
        description,
        kind,
        default_value: default_json,
    })
}

fn api_mod_pref_register(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
) -> Result<ScriptValue, String> {
    let (mod_id, key, def_map) = if args.len() == 2 {
        (
            current_mod_ns(ctx).to_string(),
            arg_str(args, 0)?,
            arg_map(args, 1)?,
        )
    } else {
        (
            arg_str(args, 0)?.to_string(),
            arg_str(args, 1)?,
            arg_map(args, 2)?,
        )
    };
    let def = parse_mod_pref_def(&mod_id, key, def_map)?;
    let key_owned = def.key.clone();
    let mod_owned = def.mod_id.clone();
    ctx.preferences.register_mod_pref(def);
    Ok(ctx
        .preferences
        .get_mod_pref(&mod_owned, &key_owned)
        .map(|v| ScriptValue::from_json(&v))
        .unwrap_or(ScriptValue::Null))
}

fn api_mod_pref_checkbox(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
) -> Result<ScriptValue, String> {
    let key = arg_str(args, 0)?;
    let label = arg_str(args, 1)?;
    let description = arg_str(args, 2)?;
    let default_val = arg_bool(args, 3)?;
    let mod_id = current_mod_ns(ctx).to_string();
    ctx.preferences.register_mod_pref(ModPrefDef {
        mod_id: mod_id.clone(),
        key: key.to_string(),
        label: label.to_string(),
        description: description.to_string(),
        kind: ModPrefKind::Bool,
        default_value: json!(default_val),
    });
    Ok(ctx
        .preferences
        .get_mod_pref(&mod_id, key)
        .map(|v| ScriptValue::from_json(&v))
        .unwrap_or(ScriptValue::Bool(default_val)))
}

fn api_mod_pref_number(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
) -> Result<ScriptValue, String> {
    let key = arg_str(args, 0)?;
    let label = arg_str(args, 1)?;
    let description = arg_str(args, 2)?;
    let default_val = arg_f64(args, 3)?;
    let min = arg_f64(args, 4)?;
    let max = arg_f64(args, 5)?;
    let step = arg_f64(args, 6)?.abs().max(0.01);
    let mod_id = current_mod_ns(ctx).to_string();
    ctx.preferences.register_mod_pref(ModPrefDef {
        mod_id: mod_id.clone(),
        key: key.to_string(),
        label: label.to_string(),
        description: description.to_string(),
        kind: ModPrefKind::Float { min, max, step },
        default_value: json!(default_val),
    });
    Ok(ctx
        .preferences
        .get_mod_pref(&mod_id, key)
        .map(|v| ScriptValue::from_json(&v))
        .unwrap_or(ScriptValue::Float(default_val)))
}

fn api_mod_pref_percentage(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
) -> Result<ScriptValue, String> {
    let key = arg_str(args, 0)?;
    let label = arg_str(args, 1)?;
    let description = arg_str(args, 2)?;
    let default_val = arg_i64(args, 3)?.clamp(0, 100);
    let mod_id = current_mod_ns(ctx).to_string();
    ctx.preferences.register_mod_pref(ModPrefDef {
        mod_id: mod_id.clone(),
        key: key.to_string(),
        label: label.to_string(),
        description: description.to_string(),
        kind: ModPrefKind::Percentage {
            min: 0,
            max: 100,
            step: 10,
        },
        default_value: json!(default_val),
    });
    Ok(ctx
        .preferences
        .get_mod_pref(&mod_id, key)
        .map(|v| ScriptValue::from_json(&v))
        .unwrap_or(ScriptValue::Int(default_val)))
}

/// An enum preference's choices: plain values, or `{id, name}` maps whose `name` is what the
/// Options menu shows. Returns the values and their labels (empty when none is named).
fn enum_options(list: &[ScriptValue]) -> Result<(Vec<String>, Vec<String>), String> {
    let mut options = Vec::with_capacity(list.len());
    let mut labels = Vec::with_capacity(list.len());
    for item in list {
        match item {
            ScriptValue::Map(choice) => {
                let id = choice
                    .get("id")
                    .and_then(ScriptValue::as_str)
                    .ok_or("an enum choice map needs a string `id`")?;
                options.push(id.to_string());
                labels.push(
                    choice
                        .get("name")
                        .map(ScriptValue::to_display_string)
                        .unwrap_or_default(),
                );
            }
            other => {
                options.push(other.to_display_string());
                labels.push(String::new());
            }
        }
    }
    if labels.iter().all(String::is_empty) {
        labels.clear();
    }
    Ok((options, labels))
}

fn api_mod_pref_enum(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let key = arg_str(args, 0)?;
    let label = arg_str(args, 1)?;
    let description = arg_str(args, 2)?;
    let (options, labels) = enum_options(arg_list(args, 3)?)?;
    let default_val = arg_str(args, 4)?;
    let mod_id = current_mod_ns(ctx).to_string();
    ctx.preferences.register_mod_pref(ModPrefDef {
        mod_id: mod_id.clone(),
        key: key.to_string(),
        label: label.to_string(),
        description: description.to_string(),
        kind: ModPrefKind::Enum { options, labels },
        default_value: json!(default_val),
    });
    Ok(ctx
        .preferences
        .get_mod_pref(&mod_id, key)
        .map(|v| ScriptValue::from_json(&v))
        .unwrap_or_else(|| ScriptValue::String(default_val.to_string())))
}

fn api_mod_pref_key(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let key = arg_str(args, 0)?;
    let label = arg_str(args, 1)?;
    let description = arg_str(args, 2)?;
    let default_json = match arg(args, 3)? {
        ScriptValue::String(name) => json!(name),
        ScriptValue::List(items) => json!(
            items
                .iter()
                .map(|item| item.as_str().map(str::to_string).ok_or_else(|| {
                    format!("expected key names in argument 4, got {}", item.type_name())
                }))
                .collect::<Result<Vec<_>, _>>()?
        ),
        other => {
            return Err(format!(
                "expected a key name or an array of them for argument 4, got {}",
                other.type_name()
            ));
        }
    };
    let mod_id = current_mod_ns(ctx).to_string();
    ctx.preferences.register_mod_pref(ModPrefDef {
        mod_id: mod_id.clone(),
        key: key.to_string(),
        label: label.to_string(),
        description: description.to_string(),
        kind: ModPrefKind::Key,
        default_value: default_json,
    });
    Ok(ctx
        .preferences
        .get_mod_pref(&mod_id, key)
        .map(|v| ScriptValue::from_json(&v))
        .unwrap_or(ScriptValue::Null))
}

fn api_mod_pref_get(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let (mod_id, key) = if args.len() == 1 {
        (current_mod_ns(ctx), arg_str(args, 0)?)
    } else {
        (arg_str(args, 0)?, arg_str(args, 1)?)
    };
    Ok(ctx
        .preferences
        .get_mod_pref(mod_id, key)
        .map(|v| ScriptValue::from_json(&v))
        .unwrap_or(ScriptValue::Null))
}

fn api_mod_pref_get_saved(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
) -> Result<ScriptValue, String> {
    let (mod_id, key) = if args.len() == 1 {
        (current_mod_ns(ctx), arg_str(args, 0)?)
    } else {
        (arg_str(args, 0)?, arg_str(args, 1)?)
    };
    Ok(ctx
        .preferences
        .get_mod_pref_saved(mod_id, key)
        .map(|v| ScriptValue::from_json(&v))
        .unwrap_or(ScriptValue::Null))
}

fn api_mod_pref_set(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let (mod_id, key, val, persist) = match args.len() {
        2 => (
            current_mod_ns(ctx).to_string(),
            arg_str(args, 0)?,
            arg(args, 1)?.to_json(),
            true,
        ),
        3 => (
            current_mod_ns(ctx).to_string(),
            arg_str(args, 0)?,
            arg(args, 1)?.to_json(),
            arg_bool(args, 2)?,
        ),
        _ => (
            arg_str(args, 0)?.to_string(),
            arg_str(args, 1)?,
            arg(args, 2)?.to_json(),
            arg_bool(args, 3)?,
        ),
    };
    let applied = if persist {
        ctx.preferences.set_mod_pref_saved(&mod_id, key, val)
    } else {
        ctx.preferences.set_mod_pref_override(&mod_id, key, val)
    };
    Ok(ScriptValue::from_json(&applied))
}

fn api_mod_pref_override(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
) -> Result<ScriptValue, String> {
    let (mod_id, key, val) = if args.len() == 2 {
        (
            current_mod_ns(ctx).to_string(),
            arg_str(args, 0)?,
            arg(args, 1)?.to_json(),
        )
    } else {
        (
            arg_str(args, 0)?.to_string(),
            arg_str(args, 1)?,
            arg(args, 2)?.to_json(),
        )
    };
    let applied = ctx.preferences.set_mod_pref_override(&mod_id, key, val);
    Ok(ScriptValue::from_json(&applied))
}

fn api_mod_pref_clear_override(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
) -> Result<ScriptValue, String> {
    let (mod_id, key) = if args.len() == 1 {
        (current_mod_ns(ctx), arg_str(args, 0)?)
    } else {
        (arg_str(args, 0)?, arg_str(args, 1)?)
    };
    Ok(ScriptValue::Bool(
        ctx.preferences.clear_mod_pref_override(mod_id, key),
    ))
}

fn api_mod_pref_is_overridden(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
) -> Result<ScriptValue, String> {
    let (mod_id, key) = if args.len() == 1 {
        (current_mod_ns(ctx), arg_str(args, 0)?)
    } else {
        (arg_str(args, 0)?, arg_str(args, 1)?)
    };
    Ok(ScriptValue::Bool(
        ctx.preferences.is_mod_pref_overridden(mod_id, key),
    ))
}

fn api_mod_pref_keys(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let mod_id = if args.is_empty() {
        current_mod_ns(ctx)
    } else {
        arg_str(args, 0)?
    };
    Ok(ScriptValue::List(
        ctx.preferences
            .mod_pref_keys(mod_id)
            .into_iter()
            .map(ScriptValue::String)
            .collect(),
    ))
}

fn api_mod_pref_all(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let mod_id = if args.is_empty() {
        current_mod_ns(ctx)
    } else {
        arg_str(args, 0)?
    };
    let map = ctx
        .preferences
        .all_mod_prefs(mod_id)
        .into_iter()
        .map(|(k, v)| (k, ScriptValue::from_json(&v)))
        .collect();
    Ok(ScriptValue::Map(map))
}

pub(super) fn api_entries() -> &'static [ScriptApiEntry] {
    const ENTRIES: &[ScriptApiEntry] = &[
        ScriptApiEntry::new(&["pref"], &[1], api_pref_get),
        ScriptApiEntry::new(&["pref_saved"], &[1], api_pref_get_saved),
        ScriptApiEntry::new(&["pref_override"], &[2], api_pref_override),
        ScriptApiEntry::new(&["pref_set_saved"], &[2], api_pref_set_saved),
        ScriptApiEntry::new(&["pref_set"], &[2, 3], api_pref_set),
        ScriptApiEntry::new(&["pref_clear_override"], &[1], api_pref_clear_override),
        ScriptApiEntry::new(&["pref_clear_overrides"], &[0], api_pref_clear_overrides),
        ScriptApiEntry::new(&["pref_is_overridden"], &[1], api_pref_is_overridden),
        ScriptApiEntry::new(&["pref_keys"], &[0], api_pref_keys),
        ScriptApiEntry::new(&["pref_all"], &[0], api_pref_all),
        ScriptApiEntry::new(&["mod_pref_register"], &[2, 3], api_mod_pref_register),
        ScriptApiEntry::new(&["mod_pref_checkbox"], &[4], api_mod_pref_checkbox),
        ScriptApiEntry::new(&["mod_pref_number"], &[7], api_mod_pref_number),
        ScriptApiEntry::new(&["mod_pref_percentage"], &[4], api_mod_pref_percentage),
        ScriptApiEntry::new(&["mod_pref_enum"], &[5], api_mod_pref_enum),
        ScriptApiEntry::new(&["mod_pref_key"], &[4], api_mod_pref_key),
        ScriptApiEntry::new(&["mod_pref"], &[1, 2], api_mod_pref_get),
        ScriptApiEntry::new(&["mod_pref_saved"], &[1, 2], api_mod_pref_get_saved),
        ScriptApiEntry::new(&["mod_pref_set"], &[2, 3, 4], api_mod_pref_set),
        ScriptApiEntry::new(&["mod_pref_override"], &[2, 3], api_mod_pref_override),
        ScriptApiEntry::new(
            &["mod_pref_clear_override"],
            &[1, 2],
            api_mod_pref_clear_override,
        ),
        ScriptApiEntry::new(
            &["mod_pref_is_overridden"],
            &[1, 2],
            api_mod_pref_is_overridden,
        ),
        ScriptApiEntry::new(&["mod_pref_keys"], &[0, 1], api_mod_pref_keys),
        ScriptApiEntry::new(&["mod_pref_all"], &[0, 1], api_mod_pref_all),
    ];
    ENTRIES
}
