use crate::scripting::value::ScriptLanguage;
use crate::utils::constants::{
    DEFAULT_MOD_API_VERSION, DEFAULT_MOD_DESCRIPTION, DEFAULT_MOD_PRIORITY, DEFAULT_MOD_VERSION,
    MOD_MANIFEST_JSON, MOD_MANIFEST_TOML, POLYMOD_META_JSON, SCRIPT_EXT_DISABLED,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

use crate::mods::manifest::*;

#[test]
fn parses_scripting_language_from_toml_and_json_manifests() {
    let base = std::env::temp_dir().join(format!("heaven-manifest-lang-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);

    let lua_dir = base.join("lua_mod");
    fs::create_dir_all(&lua_dir).unwrap();
    fs::write(
        lua_dir.join("mod.toml"),
        "id = \"lua-mod\"\nscripting = \"lua\"\n",
    )
    .unwrap();
    let (lua_manifest, _) = load_manifest_for_dir(&lua_dir).unwrap();
    assert_eq!(lua_manifest.scripting, Some(ScriptLanguage::Lua));

    let rhai_dir = base.join("rhai_mod");
    fs::create_dir_all(&rhai_dir).unwrap();
    fs::write(
        rhai_dir.join("mod.json"),
        r#"{"id":"rhai-mod","scriptLanguage":"rhai"}"#,
    )
    .unwrap();
    let (rhai_manifest, _) = load_manifest_for_dir(&rhai_dir).unwrap();
    assert_eq!(rhai_manifest.scripting, Some(ScriptLanguage::Rhai));

    let future_dir = base.join("future_mod");
    fs::create_dir_all(&future_dir).unwrap();
    fs::write(
        future_dir.join("mod.toml"),
        "id = \"future-mod\"\nscripting = \"wasm\"\n",
    )
    .unwrap();
    let (future_manifest, _) = load_manifest_for_dir(&future_dir).unwrap();
    assert_eq!(future_manifest.scripting, Some(ScriptLanguage::Wasm));

    let bad_dir = base.join("bad_mod");
    fs::create_dir_all(&bad_dir).unwrap();
    fs::write(
        bad_dir.join("mod.toml"),
        "id = \"bad-mod\"\nscripting = \"   \"\n",
    )
    .unwrap();
    assert!(matches!(
        load_manifest_for_dir(&bad_dir),
        Err(ModError::InvalidScriptingLanguage { .. })
    ));

    let _ = fs::remove_dir_all(&base);
}
