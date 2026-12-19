use crate::mods::loader::{
    DiscoveredScript, ScriptScope, default_script_extensions, discover_mod_scripts,
    sort_mods_by_priority_and_deps,
};
use crate::mods::manifest::{ModError, ModManifest, load_manifest_for_dir};
use crate::scripting::value::ScriptLanguage;
use crate::utils::constants::MOD_ASSET_SOURCE_ID;
use bevy::prelude::Resource;
use heaven_app::{resolve_assets_dir, resolve_mods_dir};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::mods::vfs::*;

#[test]
fn repeated_script_read_does_not_hit_disk_again_until_cleared() {
    let dir = std::env::temp_dir().join(format!("heaven-vfs-memo-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let file = dir.join("note.txt");
    fs::write(&file, "hello").unwrap();

    let reg = ModRegistry::discover(dir.clone(), dir.join("mods-missing"));
    assert_eq!(reg.read_to_string("note.txt").unwrap(), "hello");
    fs::remove_file(&file).unwrap();
    assert_eq!(reg.read_to_string("note.txt").unwrap(), "hello");
    reg.clear_script_io_memo();
    assert!(reg.read_to_string("note.txt").is_err());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn enforces_manifest_scripting_language_and_blocks_cross_scripting() {
    let base = std::env::temp_dir().join(format!("heaven-vfs-lang-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let assets = base.join("assets");
    let mods = base.join("mods");
    fs::create_dir_all(&assets).unwrap();

    // Mod 1: declares lua, has both .lua and .rhai -> only .lua allowed, .rhai rejected
    let mixed_lua = mods.join("mixed_lua");
    fs::create_dir_all(mixed_lua.join("scripts")).unwrap();
    fs::write(
        mixed_lua.join("mod.toml"),
        "id = \"mixed-lua\"\nscripting = \"lua\"\n",
    )
    .unwrap();
    fs::write(
        mixed_lua.join("scripts/main.lua"),
        "function on_create() end\n",
    )
    .unwrap();
    fs::write(
        mixed_lua.join("scripts/illegal.rhai"),
        "fn on_create() {}\n",
    )
    .unwrap();

    // Mod 2: declares rhai -> .rhai allowed
    let pure_rhai = mods.join("pure_rhai");
    fs::create_dir_all(pure_rhai.join("scripts")).unwrap();
    fs::write(
        pure_rhai.join("mod.toml"),
        "id = \"pure-rhai\"\nscripting = \"rhai\"\n",
    )
    .unwrap();
    fs::write(pure_rhai.join("scripts/main.rhai"), "fn on_create() {}\n").unwrap();

    // Mod 3: omits scripting declaration but contains scripts -> scripts rejected with warning
    let undeclared = mods.join("undeclared");
    fs::create_dir_all(undeclared.join("scripts")).unwrap();
    fs::write(undeclared.join("mod.toml"), "id = \"undeclared\"\n").unwrap();
    fs::write(
        undeclared.join("scripts/oops.lua"),
        "function on_create() end\n",
    )
    .unwrap();

    // Mod 4: pure asset mod with no scripts and no scripting declaration -> no warning
    let asset_only = mods.join("asset_only");
    fs::create_dir_all(&asset_only).unwrap();
    fs::write(asset_only.join("mod.toml"), "id = \"asset-only\"\n").unwrap();

    let reg = ModRegistry::discover(assets, mods);

    let mixed = reg
        .mods
        .iter()
        .find(|m| m.manifest.id == "mixed-lua")
        .unwrap();
    assert_eq!(mixed.scripts.len(), 1);
    assert_eq!(mixed.scripts[0].extension, "lua");
    assert!(reg.mod_allows_script_extension("mixed-lua", "lua").is_ok());
    assert!(
        reg.mod_allows_script_extension("mixed-lua", "rhai")
            .is_err()
    );

    let rhai = reg
        .mods
        .iter()
        .find(|m| m.manifest.id == "pure-rhai")
        .unwrap();
    assert_eq!(rhai.scripts.len(), 1);
    assert_eq!(rhai.scripts[0].extension, "rhai");
    assert!(reg.mod_allows_script_extension("pure-rhai", "rhai").is_ok());
    assert!(reg.mod_allows_script_extension("pure-rhai", "lua").is_err());

    let und = reg
        .mods
        .iter()
        .find(|m| m.manifest.id == "undeclared")
        .unwrap();
    assert!(und.scripts.is_empty());
    assert!(
        reg.mod_allows_script_extension("undeclared", "lua")
            .is_err()
    );

    assert!(
        reg.load_warnings
            .iter()
            .any(|w| w.contains("mixed-lua") && w.contains("cross-script")),
        "{:?}",
        reg.load_warnings
    );
    assert!(
        reg.load_warnings
            .iter()
            .any(|w| w.contains("undeclared") && w.contains("scripting")),
        "{:?}",
        reg.load_warnings
    );
    assert!(
        !reg.load_warnings.iter().any(|w| w.contains("asset-only")),
        "{:?}",
        reg.load_warnings
    );

    let _ = fs::remove_dir_all(&base);
}
