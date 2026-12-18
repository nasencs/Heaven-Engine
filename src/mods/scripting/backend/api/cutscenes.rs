//! Cutscene timelines for scripts (both backends): `start_cutscene(id)` plays
//! `gameplay/cutscenes/<id>.json`; `start_cutscene(map)` plays a timeline built by the script,
//! with the same fields as the file (`play::cutscene::timeline`). Cutscenes queue: one
//! starts when the one playing ends.

use std::sync::Arc;

use crate::play::cutscene::timeline::{CutsceneSource, parse_cutscene};
use crate::scripting::api::ScriptCommand;
use crate::scripting::value::ScriptValue;

use super::bindings::{ScriptApiEntry, arg};
use super::context::ScriptContext;

fn api_start_cutscene(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
) -> Result<ScriptValue, String> {
    let source = match arg(args, 0)? {
        ScriptValue::String(id) => {
            let id = id.trim();
            if id.is_empty() {
                return Err("start_cutscene: empty cutscene id".to_string());
            }
            CutsceneSource::Id(id.to_string())
        }
        value @ ScriptValue::Map(map) => {
            let id = map
                .get("id")
                .and_then(ScriptValue::as_str)
                .unwrap_or("script")
                .to_string();
            let cutscene = parse_cutscene(&id, &value.to_json()).map_err(|e| e.to_string())?;
            CutsceneSource::Ready(Arc::new(cutscene))
        }
        other => {
            return Err(format!(
                "start_cutscene: expected an id or a map, got {}",
                other.type_name()
            ));
        }
    };
    ctx.commands.push(ScriptCommand::StartCutscene(source));
    Ok(ScriptValue::Null)
}

fn api_skip_cutscene(ctx: &mut ScriptContext, _: &[ScriptValue]) -> Result<ScriptValue, String> {
    ctx.commands.push(ScriptCommand::SkipCutscene);
    Ok(ScriptValue::Null)
}

fn api_cutscene_id(ctx: &mut ScriptContext, _: &[ScriptValue]) -> Result<ScriptValue, String> {
    Ok(ScriptValue::String(ctx.snapshot.cutscene_id.clone()))
}

pub(crate) fn api_entries() -> Vec<ScriptApiEntry> {
    vec![
        ScriptApiEntry::new(&["start_cutscene"], &[1], api_start_cutscene),
        ScriptApiEntry::new(&["skip_cutscene"], &[0], api_skip_cutscene),
        ScriptApiEntry::new(&["cutscene_id"], &[0], api_cutscene_id),
    ]
}
