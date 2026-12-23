use std::fs;

use crate::core::preferences::UserPreferences;
use crate::mods::{DiscoveredScript, ModRegistry, ModStore, ScriptScope};
use crate::scripting::api::{ScriptCommand, ScriptStateSnapshot};
use crate::scripting::diagnostics::ScriptDiagKind;
use crate::scripting::events::{HookKind, ScriptEvent};
use crate::scripting::{ScriptHost, ScriptSource, ScriptValue, TweenProp, TweenTarget};

#[test]
fn script_failures_keep_file_and_line() {
    let dir = std::env::temp_dir().join(format!("heaven-script-err-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("bad.rhai");
    fs::write(&path, "fn on_create() {\n    let x = ;\n}\n").unwrap();

    let mods = ModRegistry::discover(dir.clone(), dir.join("mods-missing"));
    let mut host = ScriptHost::with_registry(mods.clone());
    let discovered = DiscoveredScript {
        id: "demo:bad.rhai".into(),
        mod_id: "demo".into(),
        name: "bad".into(),
        extension: "rhai".into(),
        rel_path: "bad.rhai".into(),
        path,
        scope: ScriptScope::Global,
        priority: 0,
    };
    host.load_discovered(std::slice::from_ref(&discovered));
    assert_eq!(host.diagnostics.len(), 1, "{:?}", host.compile_errors);
    assert_eq!(host.diagnostics[0].kind, ScriptDiagKind::Compile);
    assert_eq!(host.diagnostics[0].file, "demo/bad.rhai");
    assert_eq!(host.diagnostics[0].line, Some(2));

    let source = ScriptSource::inline(
        "runtime.rhai",
        "demo",
        "fn on_create() {\n    missing;\n}\n",
    );
    host.load_source("rhai", source).unwrap();
    let mut store = ModStore::with_root(&dir);
    let mut ctx = host.make_context(ScriptStateSnapshot::empty_placeholder(), &mods, &mut store);
    let mut event = ScriptEvent::new(HookKind::Create);
    host.dispatch(&HookKind::Create, &mut event, &mut ctx);
    host.dispatch(&HookKind::Create, &mut event, &mut ctx);

    let runtime: Vec<_> = host
        .diagnostics
        .iter()
        .filter(|diag| diag.kind == ScriptDiagKind::Runtime)
        .collect();
    assert_eq!(runtime.len(), 1, "{:?}", host.runtime_errors);
    assert_eq!(runtime[0].file, "runtime.rhai");
    assert_eq!(runtime[0].line, Some(2));
    assert!(runtime[0].repeats >= 2, "repeats {}", runtime[0].repeats);
    assert_eq!(host.runtime_errors.len(), 1, "{:?}", host.runtime_errors);
    assert!(
        runtime[0].message.to_lowercase().contains("not found"),
        "{}",
        runtime[0].message
    );

    let import = ScriptSource::inline(
        "import-miss.rhai",
        "demo",
        "fn on_create() {\n    import \"./MissingWeekendModule\" as missing_mod;\n}\n",
    );
    host.load_source("rhai", import).unwrap();
    let mut event = ScriptEvent::new(HookKind::Create);
    host.dispatch(&HookKind::Create, &mut event, &mut ctx);
    let before = host.runtime_errors.len();
    host.dispatch(&HookKind::Create, &mut event, &mut ctx);
    assert_eq!(host.runtime_errors.len(), before);
    let import_err = host
        .diagnostics
        .iter()
        .find(|diag| diag.file == "import-miss.rhai")
        .expect("import miss");
    assert!(import_err.repeats >= 2, "repeats {}", import_err.repeats);
    assert!(
        import_err.message.to_lowercase().contains("module"),
        "{}",
        import_err.message
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn relative_import_resolves_next_to_the_script() {
    let dir = std::env::temp_dir().join(format!("heaven-rel-import-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let nene = dir.join("gameplay/characters/nene");
    fs::create_dir_all(&nene).unwrap();
    fs::write(nene.join("ABotAtlasSprite.rhai"), "fn marker() { 1 }\n").unwrap();
    let script_path = nene.join("nene.rhai");
    let code = "fn on_create() {\n    import \"./ABotAtlasSprite\" as abot_mod;\n}\n";
    fs::write(&script_path, code).unwrap();

    let mods = ModRegistry::discover(dir.clone(), dir.join("mods-missing"));
    let mut host = ScriptHost::with_registry(mods.clone());
    let source = ScriptSource {
        id: "assets:gameplay/characters/nene/nene.rhai".into(),
        mod_id: "assets".into(),
        name: "nene".into(),
        scope: ScriptScope::Global,
        priority: 0,
        path: Some(script_path),
        code: code.into(),
    };
    host.load_source("rhai", source).unwrap();
    let mut store = ModStore::with_root(&dir);
    let mut ctx = host.make_context(ScriptStateSnapshot::empty_placeholder(), &mods, &mut store);
    let mut event = ScriptEvent::new(HookKind::Create);
    host.dispatch(&HookKind::Create, &mut event, &mut ctx);
    assert!(host.runtime_errors.is_empty(), "{:?}", host.runtime_errors);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn language_agnostic_api_preserves_overloads_aliases_events_and_errors() {
    let dir = std::env::temp_dir().join(format!("heaven-script-abi-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();

    let code = r##"
fn on_create() {
log(42);
this.ticks = 0;
this.pong = 0;
fade("#FF000000", 0.5, true);
fade("#FFFFFFFF", 1.0, false, false);
hud_visible(false);
hud_visible(true, 0.25);
hud_fade(0.5, 0.3);
hud_fade(1.0, 0.2, "quadOut");
play_snd("a", "sounds/a.ogg");
play_snd("b", "sounds/b.ogg", 0.7, true, 1.25);
play_video("vids/intro.mp4");
play_video("vids/outro.mp4", "ending");
start_dialogue("senpai");
set_drop_shadow("bf", "#FFFF0000", 45, 10, 1.0, 0.5);
set_drop_shadow("dad", "#FF00FF00", 90, 5, 0.8, 0.4, 1.0, 2.0, 3.0, 4.0, "mask.png", 0.25);
set_wiggle("stage_bg", "dreamy", 1.0, 2.0, 3.0);
set_wiggle("stage_bg", 1, 1.0, 2.0, 3.0);
set_rain(1.0, 0.3, "#FF8899AA");
set_rain(1.0, 0.2, 0.5, "#FF8899AA", true);
spawn_sparrow("sp", "path/sp", 10, 20, 5, [#{ name: "idle", prefix: "idle0", fps: 24, offsets: [1, -2], indices: [0, 1] }]);
spawn_sparrow("sp_hud", "path/sp2", 10, 20, 5, [#{ name: "idle", prefix: "idle0", start: 2, end: 0 }], true);
char_spawn("extra", "bf", 100, 200, 3);
char_spawn("extra2", "dad", 100, 200, 3, 0.5, 0.5);
char_underlay("bf", "gf");
char_underlay("bf", "gf", 10, 20, -2);
register_notekind("customA");
register_notekind("customB", #{ description: "b", style: "pixel", no_anim: true, suffix: "-alt", scoreable: false, low_priority: true });
set_note(1, #{ time: 1500.0, dir: 2, len: 250.0, kind: "customB", scoreable: false });
let parsed = from_json("{\"v\":9}");
save_set("k", parsed.v);
global_set("gk", to_json(#{ ok: true }));
tween("cam", "zoom", 1.2, 0.5);
tween("cam", "zoom", 1.5, 0.1, "linear", "on_done");
after(0.05, "on_tick_arg", 99);
every(0.05, "on_tick_plain", 1);
emit("custom_ping", #{ count: 3 });
}

fn on_done() {
this.ticks += 10;
}

fn on_tick_arg(v) {
this.ticks += v;
}

fn on_tick_plain() {
this.ticks += 1;
}

fn custom_ping(ev) {
this.pong = ev.data.count;
}

fn on_hit(ev) {
ev.lane = 2;
if ev.dir == 2 && ev.note_kind == "alt" {
    ev.cancel();
}
}

fn trigger_errors() {
lane_x(-1, 5.0);
}

fn trigger_type_error() {
set_hp("oops");
}
"##;

    let mods = ModRegistry::discover(dir.clone(), dir.join("mods-missing"));
    let mut host = ScriptHost::with_registry(mods.clone());
    let source = ScriptSource::inline("abi.rhai", "demo", code);
    host.load_source("rhai", source).unwrap();

    let mut store = ModStore::with_root(&dir);
    let mut ctx = host.make_context(ScriptStateSnapshot::empty_placeholder(), &mods, &mut store);
    let mut create_ev = ScriptEvent::new(HookKind::Create);
    host.dispatch(&HookKind::Create, &mut create_ev, &mut ctx);
    assert!(host.runtime_errors.is_empty(), "{:?}", host.runtime_errors);

    let mut hit_ev = ScriptEvent::new(HookKind::NoteHit).with_field("kind", "alt");
    host.dispatch(&HookKind::NoteHit, &mut hit_ev, &mut ctx);
    assert!(hit_ev.canceled);
    assert_eq!(hit_ev.get_i64("dir"), Some(2));
    assert_eq!(hit_ev.get_i64("lane"), Some(2));

    host.tick_timers_and_tweens(0.2, &mut ctx);
    let finalized = host.finalize_context(ctx, &mut store);
    assert!(host.runtime_errors.is_empty(), "{:?}", host.runtime_errors);
    assert_eq!(store.get("demo", "k"), Some(&serde_json::json!(9)));
    assert!(store.has("global", "gk"));
    assert!(finalized.commands.iter().any(|c| matches!(
        c,
        ScriptCommand::PlayVideo {
            is_ending: true,
            ..
        }
    )));
    assert!(
        finalized
            .commands
            .iter()
            .any(|c| matches!(c, ScriptCommand::StartDialogue(id) if id == "senpai"))
    );

    let mut err_ctx =
        host.make_context(ScriptStateSnapshot::empty_placeholder(), &mods, &mut store);
    host.call_fn_on_script("abi.rhai", "trigger_errors", &[], &mut err_ctx);
    host.call_fn_on_script("abi.rhai", "trigger_type_error", &[], &mut err_ctx);
    assert_eq!(host.runtime_errors.len(), 2, "{:?}", host.runtime_errors);
    assert_eq!(host.diagnostics.len(), 2);
    assert_eq!(host.diagnostics[0].kind, ScriptDiagKind::Runtime);
    assert_eq!(host.diagnostics[1].kind, ScriptDiagKind::Runtime);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn preferences_api_supports_session_overrides_saved_prefs_and_mod_custom_prefs() {
    let dir = std::env::temp_dir().join(format!("heaven-prefs-api-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let prefs_path = dir.join("preferences.json");
    let prefs = UserPreferences::load_from_path(&prefs_path);
    let code = r#"
fn on_create() {
if pref("downscroll") != false { throw "expected default downscroll false"; }
if pref("flashingLights") != true { throw "expected default flashingLights true"; }

// Session-only override does not touch saved preference
pref_override("downscroll", true);
if pref("downscroll") != true { throw "expected overridden downscroll true"; }
if pref_saved("downscroll") != false { throw "expected saved downscroll still false"; }
if !pref_is_overridden("downscroll") { throw "expected downscroll marked overridden"; }

// Persistent write updates saved preference
pref_set("zoomCamera", false, true);
if pref_saved("zoomCamera") != false { throw "expected saved zoomCamera false"; }

// Register & mutate mod custom preferences
let init = mod_pref_checkbox("spicy_mode", "Spicy Mode", "Extra heat", true);
if init != true { throw "expected spicy_mode default true"; }
mod_pref_override("spicy_mode", false);
if mod_pref("spicy_mode") != false { throw "expected spicy_mode session override false"; }
if mod_pref_saved("spicy_mode") != true { throw "expected spicy_mode saved default true"; }

mod_pref_register("intensity", #{
    kind: "percentage",
    label: "Intensity",
    description: "Effect intensity",
    default_value: 50,
    min: 0,
    max: 100,
    step: 10,
});
mod_pref_set("intensity", 80, true);
if mod_pref("intensity") != 80 { throw "expected intensity 80"; }
}
"#;

    let mods = ModRegistry::discover(dir.clone(), dir.join("mods-missing"));
    let mut host = ScriptHost::with_registry_and_preferences(mods.clone(), prefs.clone());
    let source = ScriptSource::inline("prefs.rhai", "my-mod", code);
    host.load_source("rhai", source).unwrap();

    let mut store = ModStore::with_root(&dir);
    let mut ctx = host.make_context(ScriptStateSnapshot::empty_placeholder(), &mods, &mut store);
    let mut create_ev = ScriptEvent::new(HookKind::Create);
    host.dispatch(&HookKind::Create, &mut create_ev, &mut ctx);
    let _ = host.finalize_context(ctx, &mut store);
    assert!(host.runtime_errors.is_empty(), "{:?}", host.runtime_errors);

    // Verify disk persistence excludes session overrides
    let reloaded = UserPreferences::load_from_path(&prefs_path);
    assert_eq!(reloaded.get("downscroll"), Some(serde_json::json!(false)));
    assert_eq!(reloaded.get("zoomCamera"), Some(serde_json::json!(false)));
    assert_eq!(
        reloaded.get_mod_pref("my-mod", "intensity"),
        Some(serde_json::json!(80))
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn lua_backend_runs_hooks_api_require_events_sandbox_and_reports_gc_memory() {
    let base = std::env::temp_dir().join(format!("heaven-lua-e2e-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let assets = base.join("assets");
    let mods_dir = base.join("mods");
    let lua_mod = mods_dir.join("lua_demo");
    fs::create_dir_all(&assets).unwrap();
    fs::create_dir_all(lua_mod.join("scripts")).unwrap();
    fs::create_dir_all(lua_mod.join("lib")).unwrap();
    fs::write(
        lua_mod.join("mod.toml"),
        "id = \"lua-demo\"\nscripting = \"lua\"\n",
    )
    .unwrap();
    fs::write(
        lua_mod.join("lib/helper.lua"),
        r#"
local M = {}
function M.double(n)
return n * 2
end
return M
"#,
    )
    .unwrap();

    let main_script_path = lua_mod.join("scripts/main.lua");
    fs::write(
        &main_script_path,
        r#"
local helper = require("lib.helper")

function on_create()
assert(os == nil, "os must be sandboxed out")
assert(io == nil, "io must be sandboxed out")
assert(debug == nil, "debug must be sandboxed out")
assert(ffi == nil, "ffi must be sandboxed out")

this.hits = helper.double(3)
save_set("count", this.hits)
pref_override("downscroll", true)
assert(pref("downscroll") == true, "expected downscroll override true")

local enabled = mod_pref_checkbox("lua_flag", "Lua Flag", "Toggle from Lua", true)
assert(enabled == true, "expected default lua_flag true")
mod_pref_set("lua_flag", false, true)
assert(mod_pref("lua_flag") == false, "expected updated lua_flag false")

set_hp(1.75)
after(0.1, "on_delayed", 5)
end

function on_delayed(delta)
this.hits = this.hits + delta
save_set("count", this.hits)
end

function on_hit(ev)
ev.lane = 3
if ev.dir == 3 and ev.note_kind == "alt" then
    ev:cancel()
end
end
"#,
    )
    .unwrap();

    let prefs_path = base.join("preferences.json");
    let prefs = UserPreferences::load_from_path(&prefs_path);
    let mods = ModRegistry::discover(assets, mods_dir);
    let mut host = ScriptHost::with_registry_and_preferences(mods.clone(), prefs.clone());

    // Lua VM must be lazy: 0 bytes / None before any Lua script is compiled.
    assert_eq!(host.lua_gc_memory_bytes(), None);

    let discovered = mods.scripts_for_context("bopeebo", None, &[], &[], &[]);
    assert_eq!(discovered.len(), 1);
    assert_eq!(discovered[0].extension, "lua");
    host.load_discovered(&discovered);
    assert!(host.compile_errors.is_empty(), "{:?}", host.compile_errors);

    // Once Lua is active, Lua GC memory must be reported.
    assert!(
        host.lua_gc_memory_bytes().is_some_and(|b| b > 0),
        "expected active Lua GC memory > 0"
    );

    let mut store = ModStore::with_root(&base);
    let mut ctx = host.make_context(ScriptStateSnapshot::empty_placeholder(), &mods, &mut store);
    let mut create_ev = ScriptEvent::new(HookKind::Create);
    host.dispatch(&HookKind::Create, &mut create_ev, &mut ctx);
    assert!(host.runtime_errors.is_empty(), "{:?}", host.runtime_errors);

    let mut hit_ev = ScriptEvent::new(HookKind::NoteHit).with_field("kind", "alt");
    host.dispatch(&HookKind::NoteHit, &mut hit_ev, &mut ctx);
    assert!(hit_ev.canceled);
    assert_eq!(hit_ev.get_i64("lane"), Some(3));
    assert_eq!(hit_ev.get_i64("dir"), Some(3));

    host.tick_timers_and_tweens(0.2, &mut ctx);
    let finalized = host.finalize_context(ctx, &mut store);
    assert!(host.runtime_errors.is_empty(), "{:?}", host.runtime_errors);
    assert_eq!(store.get("lua-demo", "count"), Some(&serde_json::json!(11)));
    assert!(
        (finalized.mutable.health - 1.75).abs() < 1e-6,
        "health={}",
        finalized.mutable.health
    );
    assert_eq!(
        prefs.get_mod_pref("lua-demo", "lua_flag"),
        Some(serde_json::json!(false))
    );

    // Clearing scripts tears down the idle Lua VM so GC memory returns to None.
    host.clear_scripts();
    assert_eq!(host.lua_gc_memory_bytes(), None);

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn script_host_forbids_cross_scripting_and_reports_lua_line_errors() {
    let base = std::env::temp_dir().join(format!("heaven-lua-guard-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let assets = base.join("assets");
    let mods_dir = base.join("mods");
    let lua_mod = mods_dir.join("strict_lua");
    fs::create_dir_all(&assets).unwrap();
    fs::create_dir_all(&lua_mod).unwrap();
    fs::write(
        lua_mod.join("mod.toml"),
        "id = \"strict-lua\"\nscripting = \"lua\"\n",
    )
    .unwrap();

    let mods = ModRegistry::discover(assets, mods_dir);
    let mut host = ScriptHost::with_registry(mods.clone());

    // Attempting to load a .rhai script under a mod declaring scripting = "lua" fails.
    let wrong_lang = ScriptSource::inline("bad.rhai", "strict-lua", "fn on_create() {}");
    assert!(matches!(
        host.load_source("rhai", wrong_lang),
        Err(crate::scripting::backend::ScriptError::CrossScriptingDisallowed { .. })
    ));

    // Even for an inline unregistered mod id, mixing .rhai and .lua fails.
    host.load_source(
        "rhai",
        ScriptSource::inline("inline.rhai", "inline-mod", "fn on_create() {}"),
    )
    .unwrap();
    let mixed_inline = ScriptSource::inline("inline.lua", "inline-mod", "function on_create() end");
    assert!(matches!(
        host.load_source("lua", mixed_inline),
        Err(crate::scripting::backend::ScriptError::CrossScriptingDisallowed { .. })
    ));

    // Lua compile error preserves file and line number.
    let bad_syntax = ScriptSource::inline(
        "broken.lua",
        "strict-lua",
        "function on_create()\n    local x = \nend\n",
    );
    let err = host.load_source("lua", bad_syntax).unwrap_err();
    match err {
        crate::scripting::backend::ScriptError::Compile { loc, .. } => {
            assert_eq!(loc.file, "broken.lua");
            assert!(
                loc.line.is_some(),
                "expected line number in Lua syntax error"
            );
        }
        other => panic!("expected compile error, got {other:?}"),
    }

    // Lua runtime error preserves file and line number.
    host.load_source(
        "lua",
        ScriptSource::inline(
            "boom.lua",
            "strict-lua",
            "function on_create()\n    error(\"boom from lua\")\nend\n",
        ),
    )
    .unwrap();
    let mut store = ModStore::with_root(&base);
    let mut ctx = host.make_context(ScriptStateSnapshot::empty_placeholder(), &mods, &mut store);
    let mut ev = ScriptEvent::new(HookKind::Create);
    host.dispatch(&HookKind::Create, &mut ev, &mut ctx);
    let rt_diag = host
        .diagnostics
        .iter()
        .find(|d| d.file == "boom.lua")
        .expect("expected Lua runtime diagnostic");
    assert_eq!(rt_diag.kind, ScriptDiagKind::Runtime);
    assert_eq!(rt_diag.line, Some(2));
    assert!(
        rt_diag.message.contains("boom from lua"),
        "{}",
        rt_diag.message
    );

    let _ = fs::remove_dir_all(&base);
}

#[test]
fn variable_scroll_velocity_api_works_across_lua_and_playstate() {
    use crate::play::playlist::PlayStatePlaylist;
    use crate::play::scene::PlayState;
    use crate::play::types::PlayStateParams;

    let dir = std::env::temp_dir().join(format!("heaven-sv-api-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let script_path = dir.join("sv_test.lua");
    let code = r#"
function on_create()
set_scroll_speed(2.4, "player")
set_scroll_speed(1.2, "opponent")
set_scroll_velocities({
    { time = 1000, velocity = 2.0 },
    { time = 2000, velocity = -1.0 },
    { 3000, 1.0 }
}, "player")
add_scroll_vel(1500, 0.0, "opponent", 4.0, "sine", 1.0)
scroll_teleport(250, 3000, "player")
tween_scroll_vel(1.5, 0.5, "quadOut", "opponent")
trigger_event("ScrollVelocity", { velocity = 0.5, duration = 0, strumline = "opponent" })
end

function on_update()
local v = scroll_vel("player")
local p = scroll_pos(3000, "player")
local ov = scroll_vel_at(1500, "opponent")
set_score(p + v + ov)
end
"#;
    fs::write(&script_path, code).unwrap();

    let mods = ModRegistry::discover(dir.clone(), dir.join("mods-missing"));
    let mut host = ScriptHost::with_registry(mods.clone());
    let source = ScriptSource {
        id: "assets:scripts/sv_test.lua".into(),
        mod_id: "assets".into(),
        name: "sv_test".into(),
        scope: ScriptScope::Global,
        priority: 0,
        path: Some(script_path),
        code: code.into(),
    };
    host.load_source("lua", source).unwrap();

    let mut store = ModStore::with_root(&dir);
    let mut play_state = PlayState::new(PlayStateParams::default());
    let mut playlist = PlayStatePlaylist::default();

    let mut ctx = host.make_context(play_state.snapshot_for_scripts(0.016), &mods, &mut store);
    let mut ev = ScriptEvent::new(HookKind::Create);
    host.dispatch(&HookKind::Create, &mut ev, &mut ctx);
    let cmds = ctx.commands.clone();
    let _ = host.finalize_context(ctx, &mut store);
    assert!(host.runtime_errors.is_empty(), "{:?}", host.runtime_errors);

    for cmd in &cmds {
        play_state.apply_state_script_command(cmd, &mut playlist);
    }
    assert!((play_state.player_strumline.scroll_speed - 2.4).abs() < 1e-6);
    assert!((play_state.opponent_strumline.scroll_speed - 1.2).abs() < 1e-6);
    let p_sv = play_state
        .player_strumline
        .scroll_velocity
        .as_ref()
        .expect("player sv");
    // [0,1000)=1.0 (1000), [1000,2000)=2.0 (+2000), [2000,3000)=-1.0 (-1000) + teleport 250 = 2250
    assert!((p_sv.scroll_position_at(3000.0) - 2250.0).abs() < 1e-6);

    play_state.conductor.update(1500.0);
    let mut ctx2 = host.make_context(play_state.snapshot_for_scripts(0.016), &mods, &mut store);
    let mut upd = ScriptEvent::new(HookKind::Update);
    host.dispatch(&HookKind::Update, &mut upd, &mut ctx2);
    let score_out = ctx2.mutable.score;
    let _ = host.finalize_context(ctx2, &mut store);
    assert!(host.runtime_errors.is_empty(), "{:?}", host.runtime_errors);
    assert!(score_out > 2250.0);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn pico_and_erect_cutscenes_play_outside_story_mode() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/gameplay/songs");
    let dir = std::env::temp_dir().join(format!("heaven-variant-cutscenes-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let mods = ModRegistry::discover(dir.clone(), dir.join("mods-missing"));
    let mut store = ModStore::with_root(&dir);

    for (file, hook) in [
        ("stress/stress-pico.rhai", HookKind::CountdownStart),
        ("stress/stress-pico.rhai", HookKind::SongEnd),
        ("eggnog/eggnog-erect.rhai", HookKind::SongEnd),
    ] {
        let code = fs::read_to_string(root.join(file)).unwrap();
        let mut host = ScriptHost::with_registry(mods.clone());
        host.load_source("rhai", ScriptSource::inline(file, "base", &code))
            .unwrap();
        // Freeplay: story mode off.
        let snapshot = ScriptStateSnapshot::empty_placeholder();
        assert!(!snapshot.story_mode);
        let mut ctx = host.make_context(snapshot, &mods, &mut store);
        let mut create = ScriptEvent::new(HookKind::Create);
        host.dispatch(&HookKind::Create, &mut create, &mut ctx);
        let mut ev = ScriptEvent::new(hook.clone());
        host.dispatch(&hook, &mut ev, &mut ctx);
        assert!(
            host.runtime_errors.is_empty(),
            "{file}: {:?}",
            host.runtime_errors
        );
        assert!(
            ev.canceled,
            "{file} {hook:?}: the cutscene should start from Freeplay"
        );
        let _ = host.finalize_context(ctx, &mut store);
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn skip_cutscenes_keeps_song_scripts_from_starting_cutscenes() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/gameplay");
    let dir = std::env::temp_dir().join(format!("heaven-skip-cutscenes-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let mods = ModRegistry::discover(dir.clone(), dir.join("mods-missing"));
    let mut store = ModStore::with_root(&dir);

    for (file, hook) in [
        ("songs/stress/stress.rhai", HookKind::CountdownStart),
        ("songs/stress/stress-pico.rhai", HookKind::CountdownStart),
        ("songs/stress/stress-pico.rhai", HookKind::SongEnd),
        ("songs/eggnog/eggnog-erect.rhai", HookKind::SongEnd),
        ("songs/senpai/senpai.rhai", HookKind::CountdownStart),
        ("songs/senpai/senpai-pico.rhai", HookKind::CountdownStart),
        ("songs/roses/roses.rhai", HookKind::CountdownStart),
        ("songs/roses/roses-pico.rhai", HookKind::CountdownStart),
        ("songs/thorns/thorns.rhai", HookKind::CountdownStart),
        ("songs/ugh/ugh.rhai", HookKind::CountdownStart),
        ("songs/guns/guns.rhai", HookKind::CountdownStart),
        (
            "songs/winter-horrorland/winter-horrorland.rhai",
            HookKind::CountdownStart,
        ),
        ("songs/darnell/darnell.rhai", HookKind::CountdownStart),
        ("songs/2hot/2hot.rhai", HookKind::SongEnd),
        ("songs/blazin/blazin.rhai", HookKind::SongEnd),
        (
            "stages/phillyTrainErect/phillyTrainErect.rhai",
            HookKind::CountdownStart,
        ),
    ] {
        let code = fs::read_to_string(root.join(file)).unwrap();
        for enabled in [true, false] {
            let mut host = ScriptHost::with_registry(mods.clone());
            host.load_source("rhai", ScriptSource::inline(file, "base", &code))
                .unwrap();
            // Story mode and a Pico player so every one of them would play its cutscene.
            let snapshot = ScriptStateSnapshot {
                story_mode: true,
                bf_id: "pico-playable".to_string(),
                cutscenes_enabled: enabled,
                ..Default::default()
            };
            let mut ctx = host.make_context(snapshot, &mods, &mut store);
            let mut create = ScriptEvent::new(HookKind::Create);
            host.dispatch(&HookKind::Create, &mut create, &mut ctx);
            let mut ev = ScriptEvent::new(hook.clone());
            host.dispatch(&hook, &mut ev, &mut ctx);
            assert!(
                host.runtime_errors.is_empty(),
                "{file}: {:?}",
                host.runtime_errors
            );
            assert_eq!(ev.canceled, enabled, "{file} {hook:?} cutscenes={enabled}");
            let _ = host.finalize_context(ctx, &mut store);
        }
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn philly_train_erect_doppelganger_cutscene_cancels_countdown_only_for_pico_playable() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let script_path = root.join("assets/gameplay/stages/phillyTrainErect/phillyTrainErect.rhai");
    let code = fs::read_to_string(&script_path).unwrap();
    let dir = std::env::temp_dir().join(format!("heaven-philly-cutscene-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let mods = ModRegistry::discover(dir.clone(), dir.join("mods-missing"));
    let mut store = ModStore::with_root(&dir);

    for (bf_id, expect_cancel) in [("pico-playable", true), ("bf", false)] {
        let mut host = ScriptHost::with_registry(mods.clone());
        host.load_source(
            "rhai",
            ScriptSource::inline("phillyTrainErect.rhai", "base", &code),
        )
        .unwrap();
        let snap = ScriptStateSnapshot {
            bf_id: bf_id.to_string(),
            dad_id: "pico".to_string(),
            gf_id: "nene".to_string(),
            stage_id: "phillyTrainErect".to_string(),
            ..Default::default()
        };

        let mut ctx = host.make_context(snap, &mods, &mut store);
        let mut create_ev = ScriptEvent::new(HookKind::Create);
        host.dispatch(&HookKind::Create, &mut create_ev, &mut ctx);
        assert!(
            host.runtime_errors.is_empty(),
            "{bf_id}: {:?}",
            host.runtime_errors
        );

        let mut cd_ev = ScriptEvent::new(HookKind::CountdownStart);
        host.dispatch(&HookKind::CountdownStart, &mut cd_ev, &mut ctx);
        assert_eq!(cd_ev.canceled, expect_cancel, "{bf_id}");
        assert!(
            host.runtime_errors.is_empty(),
            "{bf_id}: {:?}",
            host.runtime_errors
        );
        if expect_cancel {
            // Let the whole cutscene (and its timers/callbacks) run without runtime errors.
            for _ in 0..70 {
                host.tick_timers_and_tweens(0.25, &mut ctx);
                let mut update = ScriptEvent::new(HookKind::Update).with_field("elapsed", 0.25);
                host.dispatch(&HookKind::Update, &mut update, &mut ctx);
            }
            assert!(
                host.runtime_errors.is_empty(),
                "{bf_id}: {:?}",
                host.runtime_errors
            );
        }
        let finalized = host.finalize_context(ctx, &mut store);
        let spawned: Vec<_> = finalized
            .commands
            .iter()
            .filter_map(|cmd| match cmd {
                ScriptCommand::SpawnAnimatedProp { id, .. } => Some(id.as_str()),
                _ => None,
            })
            .collect();
        if expect_cancel {
            assert!(spawned.contains(&"philly_pico_player"), "{spawned:?}");
            assert!(spawned.contains(&"philly_pico_opponent"), "{spawned:?}");
            assert!(spawned.contains(&"philly_blood_pool"), "{spawned:?}");
            assert!(spawned.contains(&"philly_cigarette"), "{spawned:?}");
        } else {
            assert!(spawned.is_empty(), "{spawned:?}");
        }
    }
    let _ = fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "needs the local, unversioned mods/spaghetti-lua; run with `cargo test-all`"]
fn spaghetti_lua_external_mod_executes_without_errors() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mod_root = root.join("mods/spaghetti-lua");
    assert!(
        mod_root.join("mod.toml").is_file(),
        "missing local mod {}",
        mod_root.display()
    );
    let mods = ModRegistry::discover(root.join("assets"), root.join("mods"));
    assert!(
        mods.mods.iter().any(|m| m.manifest.id == "spaghetti-lua"),
        "spaghetti-lua mod should be active"
    );
    assert!(
        !mods
            .load_warnings
            .iter()
            .any(|w| w.contains("spaghetti-lua")),
        "{:?}",
        mods.load_warnings
    );

    let chart = crate::play::song::load_song_chart_in(&mods, "spaghetti-lua", "hard", "default")
        .expect("spaghetti-lua chart should load cleanly");
    assert_eq!(chart.stage_id, "sserafim-lua");

    let mut host = ScriptHost::with_registry(mods.clone());
    let supported = host.supported_extensions();
    let mut discovered = mods.scripts_for_context(
        "spaghetti-lua",
        Some("sserafim-lua"),
        &[
            "sserafim-sakura-lua",
            "sserafim-kazuha-lua",
            "sserafim-gf-lua",
        ],
        &["sakura-joint", "sakura-bf1", "sakura-bf2"],
        &[],
    );
    let stage_json = mods
        .resolve_file("gameplay/stages/sserafim-lua/sserafim-lua.json")
        .unwrap();
    crate::play::stage::append_stage_sidecar_scripts(
        &mods,
        "sserafim-lua",
        &stage_json,
        &supported,
        &mut discovered,
    );
    for char_id in [
        "sserafim-sakura-lua",
        "sserafim-kazuha-lua",
        "sserafim-gf-lua",
        "sserafim-chaewon-lua",
        "sserafim-eunchae-lua",
        "sserafim-yunjin-lua",
    ] {
        let char_json = mods
            .resolve_file(&format!("gameplay/characters/{char_id}/{char_id}.json"))
            .unwrap();
        crate::play::characters::append_character_sidecar_scripts(
            &mods,
            char_id,
            &char_json,
            &supported,
            &mut discovered,
        );
    }
    crate::play::song::append_song_sidecar_scripts(&mods, &chart, &supported, &mut discovered);

    host.load_discovered(&discovered);
    assert!(host.compile_errors.is_empty(), "{:?}", host.compile_errors);
    assert!(host.script_count() >= 5, "count={}", host.script_count());
    assert!(
        host.lua_gc_memory_bytes().is_some_and(|b| b > 0),
        "Lua GC memory should be active"
    );

    let mut snap = ScriptStateSnapshot::empty_placeholder();
    snap.song_id = "spaghetti-lua".to_string();
    snap.stage_id = "sserafim-lua".to_string();
    snap.bf_id = "sserafim-sakura-lua".to_string();
    snap.dad_id = "sserafim-kazuha-lua".to_string();
    snap.gf_id = "sserafim-gf-lua".to_string();
    snap.dt_s = 1.0 / 60.0;
    snap.song_position_ms = 0.0;

    let mut store = ModStore::with_root(&mod_root);
    let mut ctx = host.make_context(snap.clone(), &mods, &mut store);
    let mut create_ev = ScriptEvent::new(HookKind::Create);
    host.dispatch(&HookKind::Create, &mut create_ev, &mut ctx);
    assert!(host.runtime_errors.is_empty(), "{:?}", host.runtime_errors);

    let mut cd_ev = ScriptEvent::new(HookKind::CountdownStart);
    host.dispatch(&HookKind::CountdownStart, &mut cd_ev, &mut ctx);
    assert!(
        cd_ev.canceled,
        "sserafim-lua should cancel initial countdown for intro cutscene"
    );

    let dispatch_custom =
        |host: &mut ScriptHost, ctx: &mut _, name: &str, params: serde_json::Value| {
            let mut ev = ScriptEvent::new(HookKind::SongEvent).with_field(
                "value",
                crate::scripting::value::ScriptValue::from_json(&serde_json::json!({
                    "name": name,
                    "params": params,
                })),
            );
            ev.set_aliased("kind", "CustomEvent".into());
            host.dispatch(&HookKind::SongEvent, &mut ev, ctx);
        };

    dispatch_custom(
        &mut host,
        &mut ctx,
        "sserafimPulseLights",
        serde_json::json!([
            { "name": "enabled", "value": "true" },
            { "name": "colors", "value": "#FF0000,#00FF00" },
            { "name": "durations", "value": "0.5,0.5" },
            { "name": "intensities", "value": "1.0,0.8" }
        ]),
    );
    dispatch_custom(
        &mut host,
        &mut ctx,
        "sserafimShow",
        serde_json::json!([{ "name": "visible", "value": "true, true, true, true, true" }]),
    );
    dispatch_custom(
        &mut host,
        &mut ctx,
        "sserafimSing",
        serde_json::json!([{ "name": "singing", "value": "true, true, true, true, true, false" }]),
    );
    dispatch_custom(
        &mut host,
        &mut ctx,
        "sserafimDark",
        serde_json::json!([{ "name": "amount", "value": "0.3" }, { "name": "duration", "value": "0.5" }]),
    );
    dispatch_custom(
        &mut host,
        &mut ctx,
        "sserafimLights",
        serde_json::json!([{ "name": "amount", "value": "0.8" }, { "name": "duration", "value": "0.5" }]),
    );
    dispatch_custom(
        &mut host,
        &mut ctx,
        "sserafimKick",
        serde_json::json!([{ "name": "final", "value": "false" }]),
    );
    dispatch_custom(
        &mut host,
        &mut ctx,
        "sserafimKick",
        serde_json::json!([{ "name": "final", "value": "true" }]),
    );
    dispatch_custom(
        &mut host,
        &mut ctx,
        "sserafimBeautiful",
        serde_json::json!([{ "name": "beautiful", "value": "true" }]),
    );
    dispatch_custom(
        &mut host,
        &mut ctx,
        "sserafimCover",
        serde_json::json!([{ "name": "visible", "value": "true" }]),
    );
    dispatch_custom(
        &mut host,
        &mut ctx,
        "sserafimFlash",
        serde_json::json!([{ "name": "duration", "value": "0.8" }]),
    );
    dispatch_custom(
        &mut host,
        &mut ctx,
        "sserafimGuitarVibration",
        serde_json::json!([{ "name": "duration", "value": "0.55" }]),
    );
    dispatch_custom(&mut host, &mut ctx, "sserafimEnd", serde_json::json!([]));

    let mut beat_ev = ScriptEvent::new(HookKind::BeatHit);
    host.dispatch(&HookKind::BeatHit, &mut beat_ev, &mut ctx);
    // Advance song time > 0 so character lipsync scripts compute a non-zero mouth frame.
    ctx.snapshot.song_position_ms = 5_250.0;
    let mut upd_ev = ScriptEvent::new(HookKind::Update);
    host.dispatch(&HookKind::Update, &mut upd_ev, &mut ctx);

    for target in [
        "sserafim-yunjin",
        "dad",
        "sserafim-chaewon",
        "sserafim-eunchae",
        "bf",
    ] {
        assert!(
            ctx.commands.iter().any(|cmd| matches!(
                cmd,
                ScriptCommand::SetCharAttachFrame {
                    target: t,
                    attach_id,
                    frame,
                } if t == target && attach_id == "lipsync" && *frame > 0
            )),
            "expected active lipsync frame update for {target}, commands: {:?}",
            ctx.commands
        );
    }

    let mut song_end_ev = ScriptEvent::new(HookKind::SongEnd);
    host.dispatch(&HookKind::SongEnd, &mut song_end_ev, &mut ctx);
    assert!(
        song_end_ev.canceled,
        "sserafim-lua should cancel SongEnd during end sequence"
    );

    let mut miss_ev = ScriptEvent::new(HookKind::NoteMiss)
        .with_field("kind", "sakura-joint")
        .with_field("dir", 1_i64);
    host.dispatch(&HookKind::NoteMiss, &mut miss_ev, &mut ctx);

    let mut go_ev = ScriptEvent::new(HookKind::GameOver);
    host.dispatch(&HookKind::GameOver, &mut go_ev, &mut ctx);
    let mut retry_ev = ScriptEvent::new(HookKind::SongRetry);
    host.dispatch(&HookKind::SongRetry, &mut retry_ev, &mut ctx);
    let mut destroy_ev = ScriptEvent::new(HookKind::Destroy);
    host.dispatch(&HookKind::Destroy, &mut destroy_ev, &mut ctx);

    let _ = host.finalize_context(ctx, &mut store);
    assert!(host.runtime_errors.is_empty(), "{:?}", host.runtime_errors);

    let freeplay = mods.list_dir("gameplay/songs");
    assert!(freeplay.iter().any(|s| s == "spaghetti"), "{freeplay:?}");
    assert!(
        freeplay.iter().any(|s| s == "spaghetti-lua"),
        "{freeplay:?}"
    );
    let weeks = mods.list_dir("ui/story-mode/levels");
    assert!(weeks.iter().any(|w| w == "sserafim.json"), "{weeks:?}");
    assert!(weeks.iter().any(|w| w == "sserafim-lua.json"), "{weeks:?}");
}

#[test]
fn replays_can_reseed_the_script_rng_and_fingerprint_loaded_scripts() {
    let dir = std::env::temp_dir().join(format!("heaven-script-fp-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let mods = ModRegistry::discover(dir.clone(), dir.join("mods-missing"));
    let source = |code: &str| ScriptSource {
        id: "assets:scripts/a.rhai".into(),
        mod_id: "assets".into(),
        name: "a".into(),
        scope: ScriptScope::Global,
        priority: 0,
        path: None,
        code: code.into(),
    };

    let mut host = ScriptHost::with_registry(mods.clone());
    let (empty, empty_mods) = host.script_fingerprint();
    assert!(empty_mods.is_empty());
    host.load_source("rhai", source("fn on_create() { 1 }"))
        .unwrap();
    let (first, first_mods) = host.script_fingerprint();
    assert_ne!(first, empty);
    assert_eq!(first_mods, vec!["assets".to_string()]);

    host.clear_scripts();
    host.load_source("rhai", source("fn on_create() { 2 }"))
        .unwrap();
    assert_ne!(host.script_fingerprint().0, first);
    host.clear_scripts();
    host.load_source("rhai", source("fn on_create() { 1 }"))
        .unwrap();
    assert_eq!(host.script_fingerprint().0, first);

    let mut store = ModStore::with_root(&dir);
    host.reseed_rng(42);
    let ctx = host.make_context(ScriptStateSnapshot::empty_placeholder(), &mods, &mut store);
    assert_eq!(ctx.rng_state, 42);
    let _ = fs::remove_dir_all(&dir);
}

/// Loads one inline script and returns the host plus what is needed to dispatch hooks to it.
fn inline_host(name: &str, ext: &str, code: &str) -> (ScriptHost, ModRegistry, ModStore) {
    let dir = std::env::temp_dir().join(format!("heaven-{name}-{ext}-{}", std::process::id()));
    let mods = ModRegistry::discover(dir.clone(), dir.join("mods-missing"));
    let mut host = ScriptHost::with_registry(mods.clone());
    host.load_source(
        ext,
        ScriptSource::inline(format!("{name}.{ext}"), "demo", code),
    )
    .unwrap();
    (host, mods, ModStore::with_root(&dir))
}

#[test]
fn event_kind_is_the_note_kind_in_both_languages() {
    let rhai = r#"
fn on_hit(e) { if e.kind == "alt" && e.judgement == "sick" { e.kind = "seen"; e.cancel(); } }
fn on_pause(e) { if e.kind == "on_pause" { e.cancel(); } }
"#;
    let lua = r#"
function on_hit(e) if e.kind == "alt" and e.judgement == "sick" then e.kind = "seen" e.cancel() end end
function on_pause(e) if e.kind == "on_pause" then e.cancel() end end
"#;
    for (ext, code) in [("rhai", rhai), ("lua", lua)] {
        let (mut host, mods, mut store) = inline_host("event-kind", ext, code);
        let mut ctx =
            host.make_context(ScriptStateSnapshot::empty_placeholder(), &mods, &mut store);
        let mut hit = ScriptEvent::new(HookKind::NoteHit)
            .with_field("kind", "alt")
            .with_field("judgement", "sick");
        host.dispatch(&HookKind::NoteHit, &mut hit, &mut ctx);
        assert!(hit.canceled, "{ext}: {:?}", host.runtime_errors);
        assert_eq!(hit.get_str("kind"), Some("seen"), "{ext}");

        // Events without a kind of their own still report the hook name.
        let mut pause = ScriptEvent::new(HookKind::Pause);
        host.dispatch(&HookKind::Pause, &mut pause, &mut ctx);
        assert!(pause.canceled, "{ext}: {:?}", host.runtime_errors);
    }
}

#[test]
fn note_params_reach_hooks_in_both_languages() {
    let rhai = r#"
fn on_hit(e) { if e.params.cg5Sing == 1 && e.params.qtSing == () { e.cancel(); } }
fn on_miss(e) { if e.params.len() == 0 { e.cancel(); } }
"#;
    let lua = r#"
function on_hit(e) if e.params.cg5Sing == 1 and e.params.qtSing == nil then e.cancel() end end
function on_miss(e) if next(e.params) == nil then e.cancel() end end
"#;
    for (ext, code) in [("rhai", rhai), ("lua", lua)] {
        let (mut host, mods, mut store) = inline_host("note-params", ext, code);
        let mut ctx =
            host.make_context(ScriptStateSnapshot::empty_placeholder(), &mods, &mut store);
        let mut params = std::collections::BTreeMap::new();
        params.insert("cg5Sing".to_string(), ScriptValue::Int(1));
        let mut hit =
            ScriptEvent::new(HookKind::NoteHit).with_field("params", ScriptValue::Map(params));
        host.dispatch(&HookKind::NoteHit, &mut hit, &mut ctx);
        assert!(hit.canceled, "{ext}: {:?}", host.runtime_errors);

        let mut miss = ScriptEvent::new(HookKind::NoteMiss)
            .with_field("params", ScriptValue::Map(Default::default()));
        host.dispatch(&HookKind::NoteMiss, &mut miss, &mut ctx);
        assert!(miss.canceled, "{ext}: {:?}", host.runtime_errors);
    }
}

#[test]
fn runaway_lua_is_stopped_and_the_next_call_works() {
    let loops = [
        "while true do end",
        "while true do pcall(function() while true do end end) end",
        "coroutine.wrap(function() while true do end end)()",
        "while true do coroutine.resume(coroutine.create(function() while true do end end)) end",
    ];
    for body in loops {
        let code = format!(
            "function on_beat() {body} end\n\
             function on_step(e) local n = 0 for i = 1, 100000 do n = n + 1 end \
             if n == 100000 then e.cancel() end end"
        );
        let (mut host, mods, mut store) = inline_host("runaway", "lua", &code);
        let mut ctx =
            host.make_context(ScriptStateSnapshot::empty_placeholder(), &mods, &mut store);
        let mut beat = ScriptEvent::new(HookKind::BeatHit);
        host.dispatch(&HookKind::BeatHit, &mut beat, &mut ctx);
        assert!(
            host.runtime_errors
                .iter()
                .any(|e| e.contains("infinite loop")),
            "{body}: {:?}",
            host.runtime_errors
        );

        let errors = host.runtime_errors.len();
        let mut step = ScriptEvent::new(HookKind::StepHit);
        host.dispatch(&HookKind::StepHit, &mut step, &mut ctx);
        assert!(step.canceled, "{body}: {:?}", host.runtime_errors);
        assert_eq!(host.runtime_errors.len(), errors, "{body}");
    }
}

#[test]
fn lua_runs_without_the_jit_and_idle_time_is_not_counted() {
    // The watchdog relies on the interpreter: compiled traces never call hooks.
    let code = "function on_beat(e) if jit == nil then e.cancel() end end\n\
                function on_step(e) local n = 0 for i = 1, 100000 do n = n + 1 end \
                if n == 100000 then e.cancel() end end";
    let (mut host, mods, mut store) = inline_host("watchdog-idle", "lua", code);
    let mut ctx = host.make_context(ScriptStateSnapshot::empty_placeholder(), &mods, &mut store);
    let mut beat = ScriptEvent::new(HookKind::BeatHit);
    host.dispatch(&HookKind::BeatHit, &mut beat, &mut ctx);
    assert!(beat.canceled, "{:?}", host.runtime_errors);

    // Longer than the per-call limit between calls: the next call still gets its full time.
    std::thread::sleep(std::time::Duration::from_millis(
        crate::utils::constants::LUA_MAX_CALL_MS
            + 4 * crate::utils::constants::LUA_WATCHDOG_POLL_MS,
    ));
    let mut step = ScriptEvent::new(HookKind::StepHit);
    host.dispatch(&HookKind::StepHit, &mut step, &mut ctx);
    assert!(step.canceled, "{:?}", host.runtime_errors);
    assert!(host.runtime_errors.is_empty(), "{:?}", host.runtime_errors);
}

#[test]
fn rhai_collections_and_strings_grow_past_the_old_size_limits() {
    // The old limits were 65 536 array items, 32 768 map entries and 1 MiB strings.
    let code = r#"
fn on_beat(e) {
    let a = [];
    for i in 0..100000 { a.push(i); }
    let m = #{};
    for i in 0..40000 { m["k" + i] = i; }
    let s = "x";
    for i in 0..21 { s += s; }
    if a.len() == 100000 && m.len() == 40000 && s.len() == 2097152 { e.cancel(); }
}
"#;
    let (mut host, mods, mut store) = inline_host("rhai-big", "rhai", code);
    let mut ctx = host.make_context(ScriptStateSnapshot::empty_placeholder(), &mods, &mut store);
    let mut beat = ScriptEvent::new(HookKind::BeatHit);
    host.dispatch(&HookKind::BeatHit, &mut beat, &mut ctx);
    assert!(beat.canceled, "{:?}", host.runtime_errors);
}

#[test]
fn rhai_helpers_share_state_through_this() {
    let code = r#"
let t = 0;
fn on_create() { this.t = 0; }
fn bump() { this.t += 1; }
fn on_beat(e) { this.bump(); if this.t == 2 { e.cancel(); } }
fn broken() { t += 1; }
fn on_step(e) { broken(); }
"#;
    let (mut host, mods, mut store) = inline_host("rhai-state", "rhai", code);
    let mut ctx = host.make_context(ScriptStateSnapshot::empty_placeholder(), &mods, &mut store);
    let mut create = ScriptEvent::new(HookKind::Create);
    host.dispatch(&HookKind::Create, &mut create, &mut ctx);
    for expected in [false, true] {
        let mut beat = ScriptEvent::new(HookKind::BeatHit);
        host.dispatch(&HookKind::BeatHit, &mut beat, &mut ctx);
        assert_eq!(beat.canceled, expected, "{:?}", host.runtime_errors);
    }

    let mut step = ScriptEvent::new(HookKind::StepHit);
    host.dispatch(&HookKind::StepHit, &mut step, &mut ctx);
    assert!(
        host.runtime_errors
            .iter()
            .any(|e| e.contains("Variable not found: t") && e.contains("`this.t`")),
        "{:?}",
        host.runtime_errors
    );
}

#[test]
fn vanilla_erect_and_nightmare_scripts_drain_health_and_slow_recovery() {
    use crate::play::song::{append_song_sidecar_scripts, load_song_chart_in};
    use crate::scripting::api::ScriptNoteSnapshot;

    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mods = ModRegistry::discover(root.join("assets"), root.join("__no_mods__"));
    let supported = vec!["rhai".to_string()];
    let store_dir =
        std::env::temp_dir().join(format!("heaven-erect-health-{}", std::process::id()));
    let _ = fs::remove_dir_all(&store_dir);
    fs::create_dir_all(&store_dir).unwrap();
    let mut store = ModStore::with_root(&store_dir);

    let songs = [
        "blammed",
        "bopeebo",
        "cocoa",
        "dadbattle",
        "darnell",
        "eggnog",
        "fresh",
        "high",
        "philly-nice",
        "pico",
        "roses",
        "satin-panties",
        "senpai",
        "south",
        "spookeez",
        "thorns",
        "ugh",
    ];

    for song in songs {
        let expected = format!("{song}-erect.rhai");
        for diff in ["erect", "nightmare"] {
            let chart = load_song_chart_in(&mods, song, diff, "default")
                .unwrap_or_else(|err| panic!("{song} {diff}: {err}"));
            let mut discovered = Vec::new();
            append_song_sidecar_scripts(&mods, &chart, &supported, &mut discovered);
            assert!(
                discovered.iter().any(|s| s.rel_path.ends_with(&expected)),
                "{song} {diff}: expected {expected} in {:?}",
                discovered.iter().map(|s| &s.rel_path).collect::<Vec<_>>()
            );

            let mut host = ScriptHost::with_registry(mods.clone());
            host.load_discovered(&discovered);
            assert!(
                host.compile_errors.is_empty(),
                "{song} {diff}: {:?}",
                host.compile_errors
            );
        }

        let hard_chart = load_song_chart_in(&mods, song, "hard", "default")
            .unwrap_or_else(|err| panic!("{song} hard: {err}"));
        let mut hard_scripts = Vec::new();
        append_song_sidecar_scripts(&mods, &hard_chart, &supported, &mut hard_scripts);
        assert!(
            !hard_scripts.iter().any(|s| s.rel_path.ends_with(&expected)),
            "{song} hard should not load {expected}"
        );
    }

    for song in ["bopeebo", "eggnog"] {
        for (diff, expected_drain, expected_mult) in
            [("erect", 0.015, 0.80), ("nightmare", 0.025, 0.65)]
        {
            let chart = load_song_chart_in(&mods, song, diff, "default").unwrap();
            let mut discovered = Vec::new();
            append_song_sidecar_scripts(&mods, &chart, &supported, &mut discovered);
            let mut host = ScriptHost::with_registry(mods.clone());
            host.load_discovered(&discovered);

            let make_snap = |hp: f64, dt_s: f64, holding: bool| {
                let mut snap = ScriptStateSnapshot::empty_placeholder();
                snap.song_id = song.to_string();
                snap.difficulty = diff.to_string();
                snap.variation = "erect".to_string();
                snap.health = hp;
                snap.dt_s = dt_s;
                if holding {
                    snap.active_notes.push(ScriptNoteSnapshot {
                        id: 1,
                        time_ms: 0.0,
                        dir: 0,
                        length_ms: 1000.0,
                        kind: String::new(),
                        is_player: true,
                        hit: true,
                        missed: false,
                        holding: true,
                        rem_ms: 500.0,
                        alpha: 1.0,
                        params: None,
                    });
                }
                snap
            };

            // Opponent hit drains and respects 0.05 floor without healing below 0.05.
            for (start_hp, want_hp, canceled) in [
                (1.0, 1.0 - expected_drain, false),
                (0.06, 0.05, false),
                (0.03, 0.03, false),
                (1.0, 1.0, true),
            ] {
                let mut ctx = host.make_context(make_snap(start_hp, 0.0, false), &mods, &mut store);
                let mut ev = ScriptEvent::new(HookKind::OpponentNoteHit);
                ev.canceled = canceled;
                host.dispatch(&HookKind::OpponentNoteHit, &mut ev, &mut ctx);
                assert!(
                    host.runtime_errors.is_empty(),
                    "{song} {diff}: {:?}",
                    host.runtime_errors
                );
                assert!(
                    (ctx.mutable.health - want_hp).abs() < 1e-9,
                    "{song} {diff} opp start={start_hp} canceled={canceled}: got {}, want {want_hp}",
                    ctx.mutable.health
                );
            }

            // Player hit slows positive recovery and leaves negative/canceled health changes untouched.
            for (start_hp, hd, want_hp, canceled) in [
                (1.03, 0.03, 1.0 + 0.03 * expected_mult, false),
                (0.98, -0.02, 0.98, false),
                (1.03, 0.03, 1.03, true),
            ] {
                let mut ctx = host.make_context(make_snap(start_hp, 0.0, false), &mods, &mut store);
                let mut ev = ScriptEvent::new(HookKind::NoteHit).with_field("health_change", hd);
                ev.canceled = canceled;
                host.dispatch(&HookKind::NoteHit, &mut ev, &mut ctx);
                assert!(
                    host.runtime_errors.is_empty(),
                    "{song} {diff}: {:?}",
                    host.runtime_errors
                );
                assert!(
                    (ctx.mutable.health - want_hp).abs() < 1e-9,
                    "{song} {diff} hit hd={hd} canceled={canceled}: got {}, want {want_hp}",
                    ctx.mutable.health
                );
            }

            // Active hold recovery is slowed while below max HP and left alone at 2.0.
            let dt_s = 0.5;
            let engine_hold_gain = 0.12 * dt_s;
            let want_hold_hp = 1.0 + engine_hold_gain * expected_mult;
            let mut ctx = host.make_context(
                make_snap(1.0 + engine_hold_gain, dt_s, true),
                &mods,
                &mut store,
            );
            let mut upd = ScriptEvent::new(HookKind::Update);
            host.dispatch(&HookKind::Update, &mut upd, &mut ctx);
            assert!(
                host.runtime_errors.is_empty(),
                "{song} {diff}: {:?}",
                host.runtime_errors
            );
            assert!(
                (ctx.mutable.health - want_hold_hp).abs() < 1e-9,
                "{song} {diff} hold: got {}, want {want_hold_hp}",
                ctx.mutable.health
            );

            let mut full_ctx = host.make_context(make_snap(2.0, dt_s, true), &mods, &mut store);
            let mut full_upd = ScriptEvent::new(HookKind::Update);
            host.dispatch(&HookKind::Update, &mut full_upd, &mut full_ctx);
            assert!(
                (full_ctx.mutable.health - 2.0).abs() < 1e-9,
                "{song} {diff} hold at full HP: got {}",
                full_ctx.mutable.health
            );
        }
    }

    let _ = fs::remove_dir_all(&store_dir);
}
