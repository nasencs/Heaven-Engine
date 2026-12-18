//! Rhai host for effect scripts.

use rhai::{AST, CallFnOptions, Dynamic, Engine, FLOAT, INT, Map, Scope};

use crate::core::audio::fx::param::ParamSpec;
use crate::core::audio::fx::{DspBlock, DspProgram};

use super::{ScriptBlock, param_specs};

/// Operations one `process` call may run (a runaway loop errors out instead of hanging the
/// worker). Generous: a per-sample loop over a 256-frame stereo block needs a few tens of
/// thousands.
const MAX_OPERATIONS: u64 = 5_000_000;

fn num(v: &Dynamic) -> f32 {
    if let Some(f) = v.clone().try_cast::<FLOAT>() {
        f as f32
    } else if let Some(i) = v.clone().try_cast::<INT>() {
        i as f32
    } else {
        f32::NAN
    }
}

fn engine() -> Engine {
    let mut engine = Engine::new();
    engine.set_max_operations(MAX_OPERATIONS);
    engine.set_max_call_levels(32);
    engine.set_max_expr_depths(128, 64);
    engine.set_max_array_size(65_536);
    engine.set_max_map_size(4_096);
    engine.set_max_string_size(65_536);
    engine
        .register_type_with_name::<ScriptBlock>("AudioBlock")
        .register_get("frames", |b: &mut ScriptBlock| b.lock().frames() as INT)
        .register_get("channels", |b: &mut ScriptBlock| b.lock().channels() as INT)
        .register_get("rate", |b: &mut ScriptBlock| {
            FLOAT::from(b.lock().sample_rate())
        })
        .register_fn("get", |b: &mut ScriptBlock, f: INT, c: INT| {
            FLOAT::from(b.lock().get(f, c))
        })
        .register_fn("set", |b: &mut ScriptBlock, f: INT, c: INT, v: Dynamic| {
            b.lock().set(f, c, num(&v));
        })
        .register_fn("dsp_gain", |b: &mut ScriptBlock, g: Dynamic| {
            b.lock().gain(num(&g));
        })
        .register_fn(
            "dsp_gain_ramp",
            |b: &mut ScriptBlock, from: Dynamic, to: Dynamic| {
                b.lock().gain_ramp(num(&from), num(&to));
            },
        )
        .register_fn("dsp_drive", |b: &mut ScriptBlock, k: Dynamic| {
            b.lock().drive(num(&k));
        })
        .register_fn("dsp_crush", |b: &mut ScriptBlock, bits: Dynamic| {
            b.lock().crush(num(&bits));
        })
        .register_fn(
            "dsp_mix",
            |b: &mut ScriptBlock, dry: ScriptBlock, wet: Dynamic| {
                b.mix(&dry, num(&wet));
            },
        )
        .register_fn("dsp_pan", |b: &mut ScriptBlock, pan: Dynamic| {
            b.lock().pan(num(&pan));
        })
        .register_fn("dsp_clear", |b: &mut ScriptBlock| b.lock().clear())
        .register_fn("dsp_copy", |b: &mut ScriptBlock| b.copy())
        .register_fn("dsp_peak", |b: &mut ScriptBlock| {
            FLOAT::from(b.lock().peak())
        });
    engine
}

struct RhaiEffect {
    engine: Engine,
    ast: AST,
    /// `this` of every call: the script's state between blocks.
    state: Dynamic,
    names: Vec<String>,
    block: ScriptBlock,
}

fn has_fn(ast: &AST, name: &str) -> bool {
    ast.iter_functions().any(|f| f.name == name)
}

fn declared_params(engine: &Engine, ast: &AST) -> Result<Vec<ParamSpec>, String> {
    if !has_fn(ast, "params") {
        return Ok(Vec::new());
    }
    let map: Map = engine
        .call_fn(&mut Scope::new(), ast, "params", ())
        .map_err(|e| format!("params(): {e}"))?;
    let mut entries = Vec::with_capacity(map.len());
    for (name, range) in map {
        let range = range
            .try_cast::<rhai::Array>()
            .ok_or_else(|| format!("parameter '{name}' must be [min, max, default]"))?;
        entries.push((
            name.to_string(),
            range.iter().map(|v| f64::from(num(v))).collect(),
        ));
    }
    param_specs(entries)
}

pub(super) fn load(
    source: &str,
    sample_rate: u32,
) -> Result<(Box<dyn DspProgram>, Vec<ParamSpec>), String> {
    let engine = engine();
    let ast = engine.compile(source).map_err(|e| e.to_string())?;
    if !has_fn(&ast, "process") {
        return Err("an effect script needs fn process(buf, p)".to_string());
    }
    // Top-level statements run once, like a gameplay script's.
    engine
        .run_ast_with_scope(&mut Scope::new(), &ast)
        .map_err(|e| e.to_string())?;
    let params = declared_params(&engine, &ast)?;
    let mut state = Dynamic::from_map(Map::new());
    if has_fn(&ast, "init") {
        let options = CallFnOptions::new()
            .eval_ast(false)
            .bind_this_ptr(&mut state);
        engine
            .call_fn_with_options::<Dynamic>(
                options,
                &mut Scope::new(),
                &ast,
                "init",
                (FLOAT::from(sample_rate),),
            )
            .map(drop)
            .map_err(|e| format!("init(): {e}"))?;
    }
    let names = params.iter().map(|p| p.name.to_string()).collect();
    let effect = RhaiEffect {
        engine,
        ast,
        state,
        names,
        block: ScriptBlock::new(DspBlock::new(0, 1, sample_rate as f32)),
    };
    Ok((Box::new(effect), params))
}

impl DspProgram for RhaiEffect {
    fn process(&mut self, block: &mut DspBlock, params: &[f32]) -> Result<(), String> {
        let mut p = Map::new();
        for (name, value) in self.names.iter().zip(params) {
            p.insert(
                name.as_str().into(),
                Dynamic::from_float(FLOAT::from(*value)),
            );
        }
        self.block.swap(block);
        let options = CallFnOptions::new()
            .eval_ast(false)
            .bind_this_ptr(&mut self.state);
        let result = self.engine.call_fn_with_options::<Dynamic>(
            options,
            &mut Scope::new(),
            &self.ast,
            "process",
            (self.block.clone(), p),
        );
        self.block.swap(block);
        result.map(|_| ()).map_err(|e| format!("process(): {e}"))
    }
}
