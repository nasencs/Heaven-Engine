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
    assert_eq!(seen.len(), 608);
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
