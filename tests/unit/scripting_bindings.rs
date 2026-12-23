use std::collections::{BTreeMap, HashSet};

use crate::mods::scripting::backend::api::bindings::{
    collect_api_entries, val_f64, val_i64, val_usize,
};
use crate::scripting::value::ScriptValue;

#[test]
fn api_entries_have_unique_name_arity_pairs_and_supported_arities() {
    let entries = collect_api_entries();
    assert!(!entries.is_empty());

    let mut seen: HashSet<(&'static str, usize)> = HashSet::new();
    for entry in &entries {
        assert!(!entry.names.is_empty());
        assert!(!entry.arities.is_empty());
        for &name in entry.names {
            for &arity in entry.arities {
                assert!(
                    arity <= 12,
                    "arity {arity} for '{name}' exceeds Rhai binder limit 12"
                );
                assert!(
                    seen.insert((name, arity)),
                    "duplicate script API binding ({name}, {arity})"
                );
            }
        }
    }
    assert_eq!(seen.len(), 646);
}

#[test]
fn hooks_only_resolve_canonical_names() {
    use crate::mods::ModRegistry;
    use crate::mods::scripting::api::{ScriptCommand, ScriptStateSnapshot};
    use crate::mods::scripting::events::{HookKind, ScriptEvent};
    use crate::mods::scripting::{ScriptHost, ScriptSource};
    use crate::mods::store::ModStore;

    let cases = [
        (
            "rhai",
            r#"
fn onCreate() { log("bad"); }
fn create() { log("bad"); }
fn on_create() { log("ok-rhai"); }
"#,
            "ok-rhai",
        ),
        (
            "lua",
            r#"
function onCreate() log("bad") end
function create() log("bad") end
function on_create() log("ok-lua") end
"#,
            "ok-lua",
        ),
    ];

    for (ext, code, expected) in cases {
        let dir =
            std::env::temp_dir().join(format!("heaven-canon-hooks-{ext}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mods = ModRegistry::discover(dir.clone(), dir.join("mods-missing"));
        let mut host = ScriptHost::with_registry(mods.clone());
        host.load_source(
            ext,
            ScriptSource::inline(format!("legacy.{ext}"), format!("demo-{ext}"), code),
        )
        .unwrap();
        let mut store = ModStore::with_root(&dir);
        let mut ctx = host.make_context(ScriptStateSnapshot::default(), &mods, &mut store);
        let mut ev = ScriptEvent::new(HookKind::Create);
        host.dispatch(&HookKind::Create, &mut ev, &mut ctx);
        let ctx = host.finalize_context(ctx, &mut store);
        let messages: Vec<&str> = ctx
            .commands
            .iter()
            .filter_map(|c| match c {
                ScriptCommand::Log { message, .. } => Some(message.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(messages, vec![expected], "{ext}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn lua_definitions_file_matches_generator() {
    use crate::mods::scripting::backend::api::docs::generate_lua_definitions;

    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("docs/heaven_api.lua");
    let on_disk = std::fs::read_to_string(&path).unwrap_or_else(|err| {
        panic!(
            "failed to read {} ({err}); regenerate with `cargo run -- --dump-lua-defs:docs/heaven_api.lua`",
            path.display()
        )
    });
    let on_disk = on_disk.replace("\r\n", "\n");
    let generated = generate_lua_definitions();
    assert!(
        on_disk == generated,
        "docs/heaven_api.lua is out of sync with scripting bindings/catalog; regenerate with `cargo run -- --dump-lua-defs:docs/heaven_api.lua`"
    );
}

#[test]
fn script_value_coercion_and_display_match_backend_contract() {
    assert_eq!(ScriptValue::Null.to_display_string(), "");
    assert_eq!(ScriptValue::Bool(true).to_display_string(), "true");
    assert_eq!(ScriptValue::Int(42).to_display_string(), "42");
    assert_eq!(ScriptValue::String("ok".into()).to_display_string(), "ok");

    assert_eq!(val_f64(&ScriptValue::Int(7)).unwrap(), 7.0);
    assert_eq!(val_i64(&ScriptValue::Float(3.9)).unwrap(), 3);
    assert_eq!(val_usize(&ScriptValue::Int(2)).unwrap(), 2);
    assert!(val_usize(&ScriptValue::Int(-1)).is_err());

    let mut map = BTreeMap::new();
    map.insert(
        "k".to_string(),
        ScriptValue::List(vec![ScriptValue::Int(1)]),
    );
    let json = ScriptValue::Map(map).to_json();
    assert_eq!(ScriptValue::from_json(&json).to_json(), json);
}
