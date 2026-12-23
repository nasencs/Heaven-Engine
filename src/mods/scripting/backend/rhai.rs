use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rhai::{AST, CallFnOptions, Dynamic, Engine, EvalAltResult, ParseError, Scope};

use crate::mods::{ModRegistry, ScriptScope};
use crate::scripting::api::ScriptContext;
use crate::scripting::events::{HookKind, ScriptEvent};
use crate::scripting::value::{ScriptLanguage, ScriptValue};
use crate::utils::constants::{RHAI_MAX_CALL_LEVELS, RHAI_MAX_OPERATIONS, SCRIPT_EXT_RHAI};

use super::api::collect_api_entries;
use super::context::{
    RhaiEvent, register_event_type, script_value_from_rhai, script_value_into_rhai,
    with_tls_context,
};
use super::rhai_api::register_api_bindings;
use crate::scripting::diagnostics::split_rhai_position_suffix;

use super::rhai_resolver::{SharedVfsModuleResolver, VfsModuleResolver, vfs_rel_for_script};
use super::traits::{ScriptBackend, ScriptError, ScriptInstance, ScriptLoc, ScriptSource};

fn build_configured_engine(resolver: Option<Arc<VfsModuleResolver>>) -> Arc<Engine> {
    let mut engine = Engine::new();
    engine.set_max_operations(RHAI_MAX_OPERATIONS);
    engine.set_max_call_levels(RHAI_MAX_CALL_LEVELS);
    engine.set_max_expr_depths(128, 64);
    // No array, map or string size limits: with any of them set, Rhai measures the whole
    // value (walking every element) after each change, so growing a collection costs O(n²)
    // (building 200 000 elements took ~9 s instead of ~0.1 s). The operation limit still stops
    // runaway loops; like the Lua backend, there is no memory cap.

    if let Some(res) = resolver {
        engine.set_module_resolver(SharedVfsModuleResolver(res));
    }

    register_event_type(&mut engine);
    register_api_bindings(&mut engine, &collect_api_entries());

    Arc::new(engine)
}

pub struct RhaiBackend {
    engine: Arc<Engine>,
    registry: Option<ModRegistry>,
    resolver: Option<Arc<VfsModuleResolver>>,
}

impl Default for RhaiBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl RhaiBackend {
    pub fn new() -> Self {
        Self {
            engine: build_configured_engine(None),
            registry: None,
            resolver: None,
        }
    }

    pub fn with_registry(registry: ModRegistry) -> Self {
        let resolver = Arc::new(VfsModuleResolver::new(registry.clone()));
        Self {
            engine: build_configured_engine(Some(Arc::clone(&resolver))),
            registry: Some(registry),
            resolver: Some(resolver),
        }
    }
}

impl ScriptBackend for RhaiBackend {
    fn language(&self) -> ScriptLanguage {
        ScriptLanguage::Rhai
    }

    fn extensions(&self) -> &[&str] {
        &[SCRIPT_EXT_RHAI]
    }

    fn watched_module_paths(&self) -> Vec<PathBuf> {
        self.resolver
            .as_ref()
            .map(|r| r.cached_paths())
            .unwrap_or_default()
    }

    fn invalidate_caches(&self) {
        if let Some(res) = &self.resolver {
            res.clear_caches();
        }
        if let Some(reg) = &self.registry {
            reg.clear_script_io_memo();
        }
    }

    fn compile(&self, source: ScriptSource) -> Result<Box<dyn ScriptInstance>, ScriptError> {
        let vfs_rel =
            vfs_rel_for_script(self.registry.as_ref(), source.path.as_deref(), &source.id);
        let file = display_script_file(&source.mod_id, &vfs_rel, source.path.is_some());
        let mut ast = self
            .engine
            .compile(&source.code)
            .map_err(|err| compile_failure(&source, file.clone(), err))?;
        // `./` imports resolve against this path. It must stay the VFS path, without the mod id prefix.
        ast.set_source(vfs_rel.as_str());

        let mut fn_arities = HashMap::new();
        for fn_meta in ast.iter_functions() {
            fn_arities.insert(fn_meta.name.to_string(), fn_meta.params.len());
        }

        Ok(Box::new(RhaiScriptInstance {
            engine: Arc::clone(&self.engine),
            id: source.id,
            mod_id: source.mod_id,
            scope_filter: source.scope,
            priority: source.priority,
            path: source.path,
            file_label: file,
            ast,
            rhai_scope: Scope::new(),
            script_state: Dynamic::from_map(rhai::Map::new()),
            fn_arities,
            initialized: false,
        }))
    }
}

fn display_script_file(mod_id: &str, rel: &str, had_path: bool) -> String {
    let rooted = rel.starts_with('/') || rel.contains(':');
    if had_path && !mod_id.is_empty() && !rooted {
        format!("{mod_id}/{rel}")
    } else {
        rel.to_string()
    }
}

fn compile_failure(source: &ScriptSource, file: String, err: ParseError) -> ScriptError {
    let pos = err.position();
    ScriptError::Compile {
        script_id: source.id.clone(),
        loc: ScriptLoc {
            file,
            line: pos.line().map(|n| n as u32),
            column: pos.position().map(|n| n as u32),
        },
        message: err.err_type().to_string(),
    }
}

fn runtime_failure(
    script_id: &str,
    file: &str,
    hook: &str,
    err: &EvalAltResult,
    scope: &Scope,
) -> ScriptError {
    let (mut message, parsed_line, parsed_column) = split_rhai_position_suffix(&err.to_string());
    if let EvalAltResult::ErrorVariableNotFound(name, _) = err.unwrap_inner()
        && scope.contains(name)
    {
        message.push_str(&format!(
            "\nhint: only the hook itself sees the top-level variable '{name}'; keep shared state \
             in `this.{name}` and call helpers as `this.helper()`"
        ));
    }
    let pos = err.position();
    ScriptError::Runtime {
        script_id: script_id.to_string(),
        loc: ScriptLoc {
            file: file.to_string(),
            line: pos.line().map(|n| n as u32).or(parsed_line),
            column: pos.position().map(|n| n as u32).or(parsed_column),
        },
        hook: hook.to_string(),
        message,
    }
}

pub struct RhaiScriptInstance {
    engine: Arc<Engine>,
    id: String,
    mod_id: String,
    scope_filter: ScriptScope,
    priority: i32,
    path: Option<PathBuf>,
    file_label: String,
    ast: AST,
    rhai_scope: Scope<'static>,
    script_state: Dynamic,
    fn_arities: HashMap<String, usize>,
    initialized: bool,
}

impl RhaiScriptInstance {
    fn ensure_initialized(&mut self, ctx: &mut ScriptContext) -> Result<(), ScriptError> {
        if self.initialized {
            return Ok(());
        }
        self.initialized = true;
        ctx.current_script_id = self.id.clone();
        ctx.current_mod_id = self.mod_id.clone();

        let placeholder = ctx.empty_placeholder();
        let owned_ctx = std::mem::replace(ctx, placeholder);
        let engine = &self.engine;
        let ast = &self.ast;
        let rhai_scope = &mut self.rhai_scope;
        let (returned_ctx, res) =
            with_tls_context(owned_ctx, || engine.run_ast_with_scope(rhai_scope, ast));
        *ctx = returned_ctx;
        res.map_err(|err| {
            runtime_failure(
                &self.id,
                &self.file_label,
                "top-level",
                &err,
                &self.rhai_scope,
            )
        })
    }

    fn resolve_hook_target(&self, hook: &HookKind) -> Option<(String, usize)> {
        let name = hook.canonical_name();
        self.fn_arities
            .get(name)
            .map(|&arity| (name.to_string(), arity))
    }
}

impl ScriptInstance for RhaiScriptInstance {
    fn id(&self) -> &str {
        &self.id
    }

    fn mod_id(&self) -> &str {
        &self.mod_id
    }

    fn scope(&self) -> &ScriptScope {
        &self.scope_filter
    }

    fn priority(&self) -> i32 {
        self.priority
    }

    fn language(&self) -> &ScriptLanguage {
        &ScriptLanguage::Rhai
    }

    fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    fn has_hook(&self, hook: &HookKind) -> bool {
        self.resolve_hook_target(hook).is_some()
    }

    fn call_hook(
        &mut self,
        hook: &HookKind,
        event: &mut ScriptEvent,
        ctx: &mut ScriptContext,
    ) -> Result<ScriptValue, ScriptError> {
        if matches!(hook, HookKind::Create) {
            self.ensure_initialized(ctx)?;
        }

        let Some((fn_name, arity)) = self.resolve_hook_target(hook) else {
            return Ok(ScriptValue::Null);
        };
        self.ensure_initialized(ctx)?;

        ctx.current_script_id = self.id.clone();
        ctx.current_mod_id = self.mod_id.clone();

        let shared_event = RhaiEvent::from_event(event.clone());
        let placeholder = ctx.empty_placeholder();
        let owned_ctx = std::mem::replace(ctx, placeholder);

        let engine = &self.engine;
        let ast = &self.ast;
        let scope = &mut self.rhai_scope;
        let state = &mut self.script_state;
        let ev_clone = shared_event.clone();

        let (returned_ctx, call_res) = with_tls_context(owned_ctx, || {
            let options = CallFnOptions::new().eval_ast(false).bind_this_ptr(state);
            if arity == 0 {
                engine.call_fn_with_options::<Dynamic>(options, scope, ast, &fn_name, ())
            } else {
                engine.call_fn_with_options::<Dynamic>(options, scope, ast, &fn_name, (ev_clone,))
            }
        });
        *ctx = returned_ctx;
        shared_event.snapshot_into(event);

        match call_res {
            Ok(val) => Ok(script_value_from_rhai(&val)),
            Err(err) => Err(runtime_failure(
                &self.id,
                &self.file_label,
                &fn_name,
                &err,
                &self.rhai_scope,
            )),
        }
    }

    fn call_fn(
        &mut self,
        fn_name: &str,
        args: &[ScriptValue],
        ctx: &mut ScriptContext,
    ) -> Result<ScriptValue, ScriptError> {
        let Some(&arity) = self.fn_arities.get(fn_name) else {
            return Ok(ScriptValue::Null);
        };
        self.ensure_initialized(ctx)?;

        ctx.current_script_id = self.id.clone();
        ctx.current_mod_id = self.mod_id.clone();

        let placeholder = ctx.empty_placeholder();
        let owned_ctx = std::mem::replace(ctx, placeholder);

        let engine = &self.engine;
        let ast = &self.ast;
        let scope = &mut self.rhai_scope;
        let state = &mut self.script_state;
        let dyn_args: Vec<Dynamic> = args.iter().cloned().map(script_value_into_rhai).collect();

        let (returned_ctx, call_res) = with_tls_context(owned_ctx, || {
            let options = CallFnOptions::new().eval_ast(false).bind_this_ptr(state);
            if arity == 0 || dyn_args.is_empty() {
                engine.call_fn_with_options::<Dynamic>(options, scope, ast, fn_name, ())
            } else if dyn_args.len() == 1 {
                engine.call_fn_with_options::<Dynamic>(
                    options,
                    scope,
                    ast,
                    fn_name,
                    (dyn_args[0].clone(),),
                )
            } else {
                engine.call_fn_with_options::<Dynamic>(options, scope, ast, fn_name, (dyn_args,))
            }
        });
        *ctx = returned_ctx;

        match call_res {
            Ok(val) => Ok(script_value_from_rhai(&val)),
            Err(err) => Err(runtime_failure(
                &self.id,
                &self.file_label,
                fn_name,
                &err,
                &self.rhai_scope,
            )),
        }
    }
}
