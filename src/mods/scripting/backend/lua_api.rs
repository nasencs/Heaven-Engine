use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use mlua::{Lua, Table, Value, Variadic};

use crate::scripting::api::{LogLevel, ScriptCommand};
use crate::scripting::events::ScriptEvent;
use crate::scripting::value::ScriptValue;

use super::api::ScriptApiEntry;
use super::context::try_with_ctx;

const MAX_LUA_VALUE_DEPTH: usize = 32;
const MAX_EXACT_LUA_INT_F64: f64 = 9_007_199_254_740_992.0; // 2^53

/// Safe subset of LuaJIT globals exposed to every sandboxed script environment.
/// Explicitly excludes `io`, `os`, `debug`, `ffi`, `package`, `dofile`, `loadfile`,
/// `load`, `loadstring`, `setfenv`, `getfenv`, and `collectgarbage`.
const SAFE_LUA_GLOBALS: &[&str] = &[
    "assert",
    "error",
    "ipairs",
    "next",
    "pairs",
    "pcall",
    "select",
    "tonumber",
    "tostring",
    "type",
    "unpack",
    "xpcall",
    "rawequal",
    "rawget",
    "rawset",
    "getmetatable",
    "setmetatable",
    "_VERSION",
    "math",
    "string",
    "table",
    "coroutine",
    "bit",
];

pub(super) fn script_value_from_lua(val: &Value) -> ScriptValue {
    script_value_from_lua_depth(val, 0)
}

fn script_value_from_lua_depth(val: &Value, depth: usize) -> ScriptValue {
    if depth >= MAX_LUA_VALUE_DEPTH {
        return ScriptValue::Null;
    }
    match val {
        Value::Nil => ScriptValue::Null,
        Value::Boolean(b) => ScriptValue::Bool(*b),
        Value::Integer(i) => ScriptValue::Int(*i),
        Value::Number(f) => {
            if f.is_finite()
                && f.fract() == 0.0
                && *f >= -MAX_EXACT_LUA_INT_F64
                && *f <= MAX_EXACT_LUA_INT_F64
            {
                ScriptValue::Int(*f as i64)
            } else {
                ScriptValue::Float(*f)
            }
        }
        Value::String(s) => ScriptValue::String(s.to_string_lossy()),
        Value::Table(table) => table_to_script_value(table, depth + 1),
        other => ScriptValue::String(format!("{other:?}")),
    }
}

fn table_to_script_value(table: &Table, depth: usize) -> ScriptValue {
    let mut seq_entries: Vec<(i64, ScriptValue)> = Vec::new();
    let mut is_sequence = true;
    let mut map: BTreeMap<String, ScriptValue> = BTreeMap::new();

    for pair in table.pairs::<Value, Value>() {
        let Ok((k, v)) = pair else {
            break;
        };
        let converted_v = script_value_from_lua_depth(&v, depth);
        if is_sequence {
            match &k {
                Value::Integer(i) if *i >= 1 => {
                    seq_entries.push((*i, converted_v));
                    continue;
                }
                Value::Number(f)
                    if f.is_finite()
                        && f.fract() == 0.0
                        && *f >= 1.0
                        && *f <= MAX_EXACT_LUA_INT_F64 =>
                {
                    seq_entries.push((*f as i64, converted_v));
                    continue;
                }
                _ => {
                    is_sequence = false;
                    for (idx, item) in seq_entries.drain(..) {
                        map.insert(idx.to_string(), item);
                    }
                }
            }
        }
        let key_str = match k {
            Value::String(s) => s.to_string_lossy(),
            Value::Integer(i) => i.to_string(),
            Value::Number(f) => f.to_string(),
            Value::Boolean(b) => b.to_string(),
            other => format!("{other:?}"),
        };
        map.insert(key_str, converted_v);
    }

    if is_sequence && !seq_entries.is_empty() {
        seq_entries.sort_by_key(|(idx, _)| *idx);
        let contiguous_1_based = seq_entries
            .iter()
            .enumerate()
            .all(|(pos, (idx, _))| *idx == (pos as i64) + 1);
        if contiguous_1_based {
            return ScriptValue::List(seq_entries.into_iter().map(|(_, v)| v).collect());
        }
        for (idx, item) in seq_entries {
            map.insert(idx.to_string(), item);
        }
    }

    ScriptValue::Map(map)
}

pub(super) fn script_value_into_lua(lua: &Lua, val: ScriptValue) -> mlua::Result<Value> {
    match val {
        ScriptValue::Null => Ok(Value::Nil),
        ScriptValue::Bool(b) => Ok(Value::Boolean(b)),
        ScriptValue::Int(i) => Ok(Value::Integer(i)),
        ScriptValue::Float(f) => Ok(Value::Number(f)),
        ScriptValue::String(s) => Ok(Value::String(lua.create_string(&s)?)),
        ScriptValue::List(items) => {
            let table = lua.create_table_with_capacity(items.len(), 0)?;
            for (idx, item) in items.into_iter().enumerate() {
                table.raw_set(idx + 1, script_value_into_lua(lua, item)?)?;
            }
            Ok(Value::Table(table))
        }
        ScriptValue::Map(map) => {
            let table = lua.create_table_with_capacity(0, map.len())?;
            for (k, v) in map {
                table.raw_set(k, script_value_into_lua(lua, v)?)?;
            }
            Ok(Value::Table(table))
        }
    }
}

/// Lua wrapper around `ScriptEvent` preserving full mutation and cancellation parity with
/// `RhaiEvent`. Exposed to Lua as a proxy table with `__index` / `__newindex` metamethods
/// supporting both colon calls (`ev:cancel()`) and dot calls (`ev.cancel()`), as well as
/// direct field read/write (`ev.score`, `ev.canceled`, `ev.note_data`).
#[derive(Clone)]
pub(super) struct LuaEvent {
    inner: Arc<Mutex<ScriptEvent>>,
}

impl LuaEvent {
    pub(super) fn from_event(event: ScriptEvent) -> Self {
        Self {
            inner: Arc::new(Mutex::new(event)),
        }
    }

    pub(super) fn snapshot_into(&self, target: &mut ScriptEvent) {
        if let Ok(guard) = self.inner.lock() {
            *target = guard.clone();
        }
    }

    fn with_inner<R>(&self, f: impl FnOnce(&mut ScriptEvent) -> R) -> R {
        match self.inner.lock() {
            Ok(mut guard) => f(&mut guard),
            Err(poisoned) => {
                let mut guard = poisoned.into_inner();
                f(&mut guard)
            }
        }
    }

    pub(super) fn to_lua_table(&self, lua: &Lua) -> mlua::Result<Table> {
        let proxy = lua.create_table()?;
        let meta = lua.create_table()?;

        let shared_index = self.clone();
        let index_fn = lua.create_function(move |lua, (_tbl, key): (Table, String)| {
            let shared = shared_index.clone();
            match key.as_str() {
                "cancel" => {
                    let func = lua.create_function(move |_, _: Variadic<Value>| {
                        shared.with_inner(ScriptEvent::cancel);
                        Ok(())
                    })?;
                    Ok(Value::Function(func))
                }
                "stop" | "stop_propagation" => {
                    let func = lua.create_function(move |_, _: Variadic<Value>| {
                        shared.with_inner(ScriptEvent::stop_propagation);
                        Ok(())
                    })?;
                    Ok(Value::Function(func))
                }
                "is_canceled" | "is_cancelled" => {
                    let func = lua.create_function(move |_, _: Variadic<Value>| {
                        Ok(shared.with_inner(|e| e.canceled))
                    })?;
                    Ok(Value::Function(func))
                }
                "has" => {
                    let func = lua.create_function(move |_, args: Variadic<Value>| {
                        let args = strip_optional_self(&args);
                        let key = match args.first() {
                            Some(Value::String(s)) => s.to_string_lossy(),
                            _ => return Ok(false),
                        };
                        Ok(shared.with_inner(|e| e.has_aliased(&key)))
                    })?;
                    Ok(Value::Function(func))
                }
                "get" => {
                    let func = lua.create_function(move |lua, args: Variadic<Value>| {
                        let args = strip_optional_self(&args);
                        let key = match args.first() {
                            Some(Value::String(s)) => s.to_string_lossy(),
                            _ => return Ok(Value::Nil),
                        };
                        let val = shared.with_inner(|e| e.get_aliased(&key).cloned());
                        match val {
                            Some(v) => script_value_into_lua(lua, v),
                            None => Ok(Value::Nil),
                        }
                    })?;
                    Ok(Value::Function(func))
                }
                "set" => {
                    let func = lua.create_function(move |_, args: Variadic<Value>| {
                        let args = strip_optional_self(&args);
                        let Some(Value::String(key)) = args.first() else {
                            return Err(mlua::Error::runtime(
                                "event.set(key, value) requires a string key",
                            ));
                        };
                        let val = args
                            .get(1)
                            .map(script_value_from_lua)
                            .unwrap_or(ScriptValue::Null);
                        let key_str = key.to_string_lossy();
                        shared.with_inner(|e| e.set_aliased(&key_str, val));
                        Ok(())
                    })?;
                    Ok(Value::Function(func))
                }
                "canceled" | "cancelled" => {
                    Ok(Value::Boolean(shared_index.with_inner(|e| e.canceled)))
                }
                "kind" => script_value_into_lua(lua, shared_index.with_inner(|e| e.kind_value())),
                other => {
                    let val = shared_index.with_inner(|e| e.get_aliased(other).cloned());
                    match val {
                        Some(v) => script_value_into_lua(lua, v),
                        None => Ok(Value::Nil),
                    }
                }
            }
        })?;

        let shared_newindex = self.clone();
        let newindex_fn =
            lua.create_function(move |_, (_tbl, key, val): (Table, String, Value)| {
                match key.as_str() {
                    "canceled" | "cancelled" => {
                        if let Value::Boolean(flag) = val {
                            shared_newindex.with_inner(|e| e.canceled = flag);
                        }
                    }
                    other => {
                        let converted = script_value_from_lua(&val);
                        shared_newindex.with_inner(|e| e.set_aliased(other, converted));
                    }
                }
                Ok(())
            })?;

        meta.raw_set("__index", index_fn)?;
        meta.raw_set("__newindex", newindex_fn)?;
        proxy.set_metatable(Some(meta))?;
        Ok(proxy)
    }
}

/// Strips an optional leading `self` table argument so both `ev:fn(...)` and `ev.fn(...)`
/// work identically in Lua scripts.
fn strip_optional_self(args: &[Value]) -> &[Value] {
    if matches!(args.first(), Some(Value::Table(_))) {
        &args[1..]
    } else {
        args
    }
}

/// Builds the shared sandboxed base environment table containing safe Lua stdlib symbols,
/// `print(...)` routed to `ScriptContext::log`, and all language-agnostic engine API bindings.
pub(super) fn build_base_env(lua: &Lua, entries: &[ScriptApiEntry]) -> mlua::Result<Table> {
    let base_env = lua.create_table()?;
    let raw_globals = lua.globals();

    for &global_name in SAFE_LUA_GLOBALS {
        let val: Value = raw_globals.get(global_name)?;
        if !matches!(val, Value::Nil) {
            base_env.raw_set(global_name, val)?;
        }
    }

    let print_fn = lua.create_function(|_, args: Variadic<Value>| {
        let parts: Vec<String> = args
            .iter()
            .map(|v| match v {
                Value::Nil => "nil".to_string(),
                Value::Boolean(b) => b.to_string(),
                Value::Integer(i) => i.to_string(),
                Value::Number(f) => f.to_string(),
                Value::String(s) => s.to_string_lossy(),
                other => script_value_from_lua(other).to_display_string(),
            })
            .collect();
        let line = parts.join("\t");
        if try_with_ctx(|ctx| {
            ctx.commands.push(ScriptCommand::Log {
                level: LogLevel::Info,
                mod_id: ctx.current_mod_id.clone(),
                message: line.clone(),
            });
        })
        .is_err()
        {
            bevy::log::info!("[lua] {line}");
        }
        Ok(())
    })?;
    base_env.raw_set("print", print_fn)?;

    register_api_bindings(lua, &base_env, entries)?;
    Ok(base_env)
}

/// Thin Lua adapter binding all language-agnostic engine API entries into `target`.
/// Mirrors `rhai_api::register_api_bindings` without duplicating or hardcoding any API logic.
pub(super) fn register_api_bindings(
    lua: &Lua,
    target: &Table,
    entries: &[ScriptApiEntry],
) -> mlua::Result<()> {
    let clock = super::lua_budget::host_clock(lua);
    for entry in entries {
        let handler = entry.handler;
        let clock = clock.clone();
        let arities = entry.arities;
        let canonical_name = entry.names.first().copied().unwrap_or("<api>");

        let func = lua.create_function(move |lua, raw_args: Variadic<Value>| {
            let mut converted: Vec<ScriptValue> =
                raw_args.iter().map(script_value_from_lua).collect();

            if !arities.contains(&converted.len()) {
                // Lua callers commonly pass explicit trailing `nil` for optional parameters.
                while converted
                    .last()
                    .is_some_and(|v| matches!(v, ScriptValue::Null))
                    && !arities.contains(&converted.len())
                {
                    converted.pop();
                }
            }

            if !arities.contains(&converted.len()) {
                let expected: Vec<String> = arities.iter().map(usize::to_string).collect();
                return Err(mlua::Error::runtime(format!(
                    "wrong number of arguments to '{canonical_name}': got {}, expected {}",
                    raw_args.len(),
                    expected.join(" or ")
                )));
            }

            // Engine work does not count against the script's time budget.
            let out = clock
                .paused(|| try_with_ctx(|ctx| handler(ctx, &converted)))
                .map_err(mlua::Error::runtime)?
                .map_err(mlua::Error::runtime)?;
            script_value_into_lua(lua, out)
        })?;

        for &name in entry.names {
            target.raw_set(name, func.clone())?;
        }
    }
    Ok(())
}
