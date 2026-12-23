//! Scripting APIs for cameras, camera shaders, stage swaps, strumline alpha, atlas symbols,
//! menu overrides and the Game Over screen, checked in both backends: the commands they queue,
//! and for menu overrides what `MenuScriptLook` keeps.

use std::fs;

use crate::mods::{ModRegistry, ModStore};
use crate::scripting::api::{ScriptCommand, ScriptStateSnapshot};
use crate::scripting::events::{HookKind, ScriptEvent};
use crate::scripting::{ScriptHost, ScriptSource};
use crate::ui::menu_scripts::MenuScriptLook;

use super::scripting_runtime_apis::run_create;

/// Runs `code`'s create hook and returns the runtime error messages it produced.
fn create_errors(ext: &str, code: &str) -> Vec<String> {
    let dir = std::env::temp_dir().join(format!(
        "heaven-mod-apis-{ext}-{}-{}",
        std::process::id(),
        code.len()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("temp dir");
    let mods = ModRegistry::discover(dir.clone(), dir.join("mods-missing"));
    let mut host = ScriptHost::with_registry(mods.clone());
    host.load_source(
        ext,
        ScriptSource::inline(format!("bad.{ext}"), format!("bad-{ext}"), code),
    )
    .expect("script loads");
    let mut store = ModStore::with_root(&dir);
    let mut ctx = host.make_context(ScriptStateSnapshot::default(), &mods, &mut store);
    let mut ev = ScriptEvent::new(HookKind::Create);
    host.dispatch(&HookKind::Create, &mut ev, &mut ctx);
    let _ = host.finalize_context(ctx, &mut store);
    let _ = fs::remove_dir_all(&dir);
    host.runtime_errors
        .iter()
        .map(|e| format!("{e:?}"))
        .collect()
}

/// The same body as a Rhai and a Lua `on_create`.
fn both(body_rhai: &str, body_lua: &str) -> [(&'static str, String); 2] {
    [
        ("rhai", format!("fn on_create() {{\n{body_rhai}\n}}\n")),
        ("lua", format!("function on_create()\n{body_lua}\nend\n")),
    ]
}

#[test]
fn sub_camera_calls_queue_their_commands() {
    let body = r#"
    create_cam("pip", 900, 20, 320, 180);
    create_cam("hud2", 0, 0, 640, 360, 2, 1, 3);
    set_cam_viewport("pip", 10, 20, 300, 170);
    set_cam_pos_id("pip", 400, 300);
    set_cam_zoom_id("pip", 1.5);
    set_cam_angle_id("pip", 45);
    destroy_cam("hud2");
"#;
    for (ext, code) in both(body, &body.replace(';', "")) {
        let cmds = run_create(ext, &code, ScriptStateSnapshot::default());
        assert_eq!(cmds.len(), 7, "{ext}: {cmds:?}");
        assert!(
            matches!(&cmds[0], ScriptCommand::CreateCam { id, rect, zoom, layer: 0, order: 1, .. }
                if id == "pip" && *rect == [900.0, 20.0, 320.0, 180.0] && *zoom == 1.0),
            "{ext}: {:?}",
            cmds[0]
        );
        assert!(
            matches!(&cmds[1], ScriptCommand::CreateCam { zoom, layer: 1, order: 3, .. }
                if *zoom == 2.0),
            "{ext}: {:?}",
            cmds[1]
        );
        assert!(
            matches!(&cmds[2], ScriptCommand::SetCamViewport { rect, .. }
            if *rect == [10.0, 20.0, 300.0, 170.0])
        );
        assert!(matches!(&cmds[3], ScriptCommand::SetCamPosId { x, y, .. }
            if *x == 400.0 && *y == 300.0));
        assert!(matches!(&cmds[4], ScriptCommand::SetCamZoomId { zoom, .. } if *zoom == 1.5));
        assert!(
            matches!(&cmds[5], ScriptCommand::SetCamAngleId { angle_deg, .. } if *angle_deg == 45.0)
        );
        assert!(matches!(&cmds[6], ScriptCommand::DestroyCam { id } if id == "hud2"));
    }
}

#[test]
fn camera_shader_calls_queue_their_commands() {
    let body = r#"
    set_cam_shader("game", "shaders/chromatic");
    set_cam_shader_val("game", "rOffset", 1);
    set_cam_shader_vec("hud", "tint", 0.5, 0.25);
    set_cam_shader_vec("hud", "tint", 1, 2, 3, 4);
    clear_cam_shader("hud");
    clear_cam_shader();
"#;
    for (ext, code) in both(body, &body.replace(';', "")) {
        let cmds = run_create(ext, &code, ScriptStateSnapshot::default());
        assert_eq!(cmds.len(), 6, "{ext}: {cmds:?}");
        assert!(
            matches!(&cmds[0], ScriptCommand::SetCamShader { camera, path }
            if camera == "game" && path == "shaders/chromatic")
        );
        assert!(
            matches!(&cmds[1], ScriptCommand::SetCamShaderVal { key, values, .. }
            if key == "rOffset" && *values == [1.0, 0.0, 0.0, 0.0])
        );
        assert!(
            matches!(&cmds[2], ScriptCommand::SetCamShaderVal { camera, values, .. }
            if camera == "hud" && *values == [0.5, 0.25, 0.0, 0.0])
        );
        assert!(
            matches!(&cmds[3], ScriptCommand::SetCamShaderVal { values, .. }
            if *values == [1.0, 2.0, 3.0, 4.0])
        );
        assert!(matches!(&cmds[4], ScriptCommand::ClearCamShader { camera } if camera == "hud"));
        assert!(matches!(&cmds[5], ScriptCommand::ClearCamShader { camera } if camera == "game"));
    }
}

#[test]
fn stage_prop_and_strumline_calls_queue_their_commands() {
    let body = r#"
    set_prop_clip("bar", 0, 0, 120.5, 10);
    set_prop_clip("bar", 0, 0, 0, 10);
    clear_prop_clip("bar");
    set_atlas_symbol_frame("bf", "mouth", 3);
    swap_stage("limo");
    set_strum_alpha("opponent", 0.25);
"#;
    for (ext, code) in both(body, &body.replace(';', "")) {
        let cmds = run_create(ext, &code, ScriptStateSnapshot::default());
        assert!(
            matches!(&cmds[0], ScriptCommand::SetPropClip { id, rect: Some(r) }
            if id == "bar" && *r == [0.0, 0.0, 120.5, 10.0]),
            "{ext}: {cmds:?}"
        );
        // An empty rectangle and `clear_prop_clip` both remove the clip.
        assert!(matches!(
            &cmds[1],
            ScriptCommand::SetPropClip { rect: None, .. }
        ));
        assert!(matches!(
            &cmds[2],
            ScriptCommand::SetPropClip { rect: None, .. }
        ));
        assert!(
            matches!(&cmds[3], ScriptCommand::SetAtlasSymbolFrame { target, symbol, frame: 3 }
            if target == "bf" && symbol == "mouth")
        );
        assert!(matches!(&cmds[4], ScriptCommand::SwapStage { stage_id } if stage_id == "limo"));
        let lanes: Vec<usize> = cmds[5..]
            .iter()
            .map(|c| match c {
                ScriptCommand::SetLaneAlpha { lane, alpha } => {
                    assert_eq!(*alpha, 0.25, "{ext}");
                    *lane
                }
                other => panic!("{ext}: unexpected {other:?}"),
            })
            .collect();
        let keys = crate::utils::constants::KEY_COUNT;
        assert_eq!(lanes, (keys..keys * 2).collect::<Vec<_>>(), "{ext}");
    }
}

#[test]
fn menu_override_calls_reach_the_menu_look() {
    let rhai = r##"
    set_freeplay_locked("tutorial", true);
    set_freeplay_order("bopeebo", -5);
    set_story_level_order("CG5Collab", 3);
    set_title_bg("menus/title-bg", 1.2);
    add_intro_texts([["hello", "world"], ["second", "pair"]]);
    add_intro_texts([["hello", "world"]]);
    set_story_level_name("week1", " Daddy Dearest ");
    set_story_level_songs("week1", ["bopeebo", " ", "fresh"]);
    set_story_level_tracks("week1", ["Bopeebo", "(feat. Dad)"]);
    set_story_level_title("week1", "titles/week1");
    set_story_level_bg("week1", "#F9CF51");
    set_story_level_prop("week1", 1, "props/bf");
    set_story_level_variations("week1", ["default", "pico"]);
    set_story_selector_arrows("week1", "ui/arrows", "idle", "push");
    set_story_variation_nametag("week1", "Pico", "ui/pico-tag", 0.8, 0.8, 10, -4);
"##;
    let lua = rhai
        .replace(';', "")
        .replace("[[", "{{")
        .replace("]]", "}}")
        .replace("], [", "}, {")
        .replace("[\"", "{\"")
        .replace("\"]", "\"}");
    for (ext, code) in both(rhai, &lua) {
        let cmds = run_create(ext, &code, ScriptStateSnapshot::default());
        let mut look = MenuScriptLook::default();
        for cmd in &cmds {
            look.apply(cmd);
        }
        assert!(look.is_freeplay_locked("tutorial"), "{ext}");
        assert!(!look.is_freeplay_locked("bopeebo"), "{ext}");
        assert_eq!(look.freeplay_priority("bopeebo"), -5, "{ext}");
        assert_eq!(look.story_level_priority("cg5collab"), 3, "{ext}");
        assert_eq!(look.story_level_priority("week1"), 0, "{ext}");
        assert_eq!(
            look.title_bg,
            Some(("menus/title-bg.png".to_string(), 1.2)),
            "{ext}"
        );
        // The repeated pair is kept once.
        assert_eq!(
            look.extra_intro_texts,
            [
                ["hello".to_string(), "world".to_string()],
                ["second".to_string(), "pair".to_string()],
            ],
            "{ext}"
        );
        let level = look.story_level_override("WEEK1").expect("week1 override");
        assert_eq!(level.name.as_deref(), Some("Daddy Dearest"), "{ext}");
        assert_eq!(
            level.songs.as_deref(),
            Some(&["bopeebo".to_string(), "fresh".to_string()][..]),
            "{ext}"
        );
        // Track names are display-only: the playlist above is unchanged.
        assert_eq!(
            level.tracks.as_deref(),
            Some(&["Bopeebo".to_string(), "(feat. Dad)".to_string()][..]),
            "{ext}"
        );
        assert_eq!(level.title.as_deref(), Some("titles/week1.png"), "{ext}");
        assert_eq!(level.bg.as_deref(), Some("#F9CF51"), "{ext}");
        assert_eq!(
            level.prop_assets.get(&1).map(String::as_str),
            Some("props/bf"),
            "{ext}"
        );
        assert_eq!(
            level.selector_arrows,
            Some((
                "ui/arrows".to_string(),
                "idle".to_string(),
                "push".to_string()
            )),
            "{ext}"
        );
        assert_eq!(
            look.story_level_variations("week1"),
            Some(&["default".to_string(), "pico".to_string()][..]),
            "{ext}"
        );
        let tag = look
            .story_variation_nametag("week1", "pico")
            .expect("pico nametag");
        assert_eq!(tag.asset_path, "ui/pico-tag.png", "{ext}");
        assert_eq!(tag.scale, [0.8, 0.8], "{ext}");
        assert_eq!(tag.offsets, [10.0, -4.0], "{ext}");
    }
}

#[test]
fn story_variation_reads_the_snapshot() {
    let snapshot = ScriptStateSnapshot {
        story_variation: "pico".to_string(),
        ..ScriptStateSnapshot::default()
    };
    for (ext, code) in both("    log(story_variation());", "    log(story_variation())") {
        let cmds = run_create(ext, &code, snapshot.clone());
        assert!(
            cmds.iter()
                .any(|c| matches!(c, ScriptCommand::Log { message, .. } if message == "pico")),
            "{ext}: {cmds:?}"
        );
    }
}

#[test]
fn bad_menu_and_strumline_arguments_are_script_errors() {
    for (ext, call) in [
        ("rhai", r#"add_intro_texts([["only one"]]);"#),
        ("lua", r#"add_intro_texts({{"only one"}})"#),
        ("rhai", r#"add_intro_texts([["a", 2]]);"#),
        ("lua", r#"add_intro_texts({{"a", 2}})"#),
        ("rhai", r#"set_story_level_songs("week1", ["a", 3]);"#),
        ("lua", r#"set_story_level_songs("week1", {"a", 3})"#),
        ("rhai", r#"set_story_level_variations("week1", [true]);"#),
        ("lua", r#"set_story_level_variations("week1", {true})"#),
        ("rhai", r#"set_strum_alpha("left", 0.5);"#),
        ("lua", r#"set_strum_alpha("left", 0.5)"#),
        ("rhai", r#"set_story_level_prop("week1", 0, "../outside");"#),
        ("lua", r#"set_story_level_prop("week1", 0, "../outside")"#),
    ] {
        let code = if ext == "rhai" {
            format!("fn on_create() {{\n    {call}\n}}\n")
        } else {
            format!("function on_create()\n    {call}\nend\n")
        };
        let errors = create_errors(ext, &code);
        assert_eq!(errors.len(), 1, "{ext} `{call}`: {errors:?}");
    }
}

#[test]
fn game_over_calls_queue_their_commands() {
    let body = r##"
    set_gameover_suffix("-pico");
    set_gameover_suffix("-pico", "-pico-gutpunch");
    set_gameover_suffix("-pico-explode", "-pico-explode", "-explosion");
    set_gameover_quote("sounds/line-1");
    set_gameover_quote("");
    set_gameover_char("bf-pear");
    set_gameover_bg("#FFFFFF");
    set_gameover_bg("");
"##;
    for (ext, code) in both(body, &body.replace(';', "")) {
        let cmds = run_create(ext, &code, ScriptStateSnapshot::default());
        assert_eq!(cmds.len(), 8, "{ext}: {cmds:?}");
        let suffixes: Vec<_> = cmds[..3]
            .iter()
            .map(|c| match c {
                ScriptCommand::SetGameOverSuffix { music, sfx, anim } => {
                    (music.as_str(), sfx.as_str(), anim.as_str())
                }
                other => panic!("{ext}: {other:?}"),
            })
            .collect();
        assert_eq!(
            suffixes,
            [
                ("-pico", "-pico", ""),
                ("-pico", "-pico-gutpunch", ""),
                ("-pico-explode", "-pico-explode", "-explosion"),
            ],
            "{ext}"
        );
        assert!(
            matches!(&cmds[3], ScriptCommand::SetGameOverQuote { path: Some(p), subtitles: None, delay_s } if p == "sounds/line-1" && *delay_s == 0.0),
            "{ext}: {:?}",
            cmds[3]
        );
        assert!(
            matches!(&cmds[4], ScriptCommand::SetGameOverQuote { path: None, .. }),
            "{ext}"
        );
        assert!(
            matches!(&cmds[5], ScriptCommand::SetGameOverChar(Some(c)) if c == "bf-pear"),
            "{ext}"
        );
        assert!(
            matches!(&cmds[6], ScriptCommand::SetGameOverBg(c) if *c == [1.0, 1.0, 1.0, 1.0]),
            "{ext}: {:?}",
            cmds[6]
        );
        assert!(
            matches!(&cmds[7], ScriptCommand::SetGameOverBg(c) if *c == [0.0, 0.0, 0.0, 1.0]),
            "{ext}: {:?}",
            cmds[7]
        );
    }
}

#[test]
fn game_over_quote_subtitles_retry_and_camera_calls_queue_their_commands() {
    let body = r##"
    set_gameover_quote("qtgameover/english/qt/cg5/CG5Gameover-1", "subtitles/english/gameover/qt/cg5/gameover-line-1", 0.9);
    set_gameover_quote("sounds/line-2", "");
    set_gameover_can_retry(false);
    set_gameover_follow(false);
"##;
    for (ext, code) in both(body, &body.replace(';', "")) {
        let cmds = run_create(ext, &code, ScriptStateSnapshot::default());
        assert_eq!(cmds.len(), 4, "{ext}: {cmds:?}");
        assert!(
            matches!(
                &cmds[0],
                ScriptCommand::SetGameOverQuote { path: Some(p), subtitles: Some(s), delay_s }
                    if p == "qtgameover/english/qt/cg5/CG5Gameover-1"
                        && s == "subtitles/english/gameover/qt/cg5/gameover-line-1"
                        && (*delay_s - 0.9).abs() < 1e-9
            ),
            "{ext}: {:?}",
            cmds[0]
        );
        assert!(
            matches!(
                &cmds[1],
                ScriptCommand::SetGameOverQuote { path: Some(p), subtitles: None, delay_s }
                    if p == "sounds/line-2" && *delay_s == 0.0
            ),
            "{ext}: {:?}",
            cmds[1]
        );
        assert!(
            matches!(cmds[2], ScriptCommand::SetGameOverCanRetry(false)),
            "{ext}"
        );
        assert!(
            matches!(cmds[3], ScriptCommand::SetGameOverFollow(false)),
            "{ext}"
        );
    }
    for (ext, code) in [
        (
            "rhai",
            "fn on_create() { set_gameover_quote(\"a\", \"\", -1); }",
        ),
        (
            "lua",
            "function on_create() set_gameover_quote(\"a\", \"\", -1) end",
        ),
    ] {
        let errors = create_errors(ext, code);
        assert_eq!(errors.len(), 1, "{ext}: {errors:?}");
    }
}

#[test]
fn dance_suffix_alternation_and_anim_pause_calls_queue_their_commands() {
    let rhai = r#"
    set_idle_suffix("dad", "-alt");
    set_dance_alternate("dad", true);
    set_dance_alternate("gf", ());
    pause_anim("dad");
    resume_anim("saw");
"#;
    let lua = rhai.replace(';', "").replace("()", "nil");
    for (ext, code) in both(rhai, &lua) {
        let cmds = run_create(ext, &code, ScriptStateSnapshot::default());
        assert_eq!(cmds.len(), 5, "{ext}: {cmds:?}");
        assert!(
            matches!(&cmds[0], ScriptCommand::SetCharIdleSuffix { target, suffix }
            if target == "dad" && suffix == "-alt"),
            "{ext}"
        );
        assert!(
            matches!(&cmds[1], ScriptCommand::SetCharDanceAlternate { target, alternate: Some(true) }
            if target == "dad"),
            "{ext}"
        );
        assert!(
            matches!(&cmds[2], ScriptCommand::SetCharDanceAlternate { target, alternate: None }
            if target == "gf"),
            "{ext}: {:?}",
            cmds[2]
        );
        assert!(
            matches!(&cmds[3], ScriptCommand::SetAnimPaused { target, paused: true }
            if target == "dad"),
            "{ext}"
        );
        assert!(
            matches!(&cmds[4], ScriptCommand::SetAnimPaused { target, paused: false }
            if target == "saw"),
            "{ext}"
        );
    }
}

#[test]
fn char_attach_atlas_can_hide_the_placeholder_drawing() {
    let body = r#"
    char_attach_atlas("dad", "lips", "mouth placeholder", "characters/lips");
    char_attach_atlas("dad", "lips", "mouth placeholder", "characters/lips", true);
"#;
    for (ext, code) in both(body, &body.replace(';', "")) {
        let cmds = run_create(ext, &code, ScriptStateSnapshot::default());
        let hides: Vec<bool> = cmds
            .iter()
            .filter_map(|c| match c {
                ScriptCommand::AttachCharAtlas {
                    symbol_keyword,
                    hide_placeholder,
                    ..
                } if symbol_keyword == "mouth placeholder" => Some(*hide_placeholder),
                _ => None,
            })
            .collect();
        assert_eq!(hides, vec![false, true], "{ext}: {cmds:?}");
    }
}

#[test]
fn copy_shader_queues_its_command() {
    let body = r#"
    copy_shader("dad", "sawBlade");
"#;
    for (ext, code) in both(body, &body.replace(';', "")) {
        let cmds = run_create(ext, &code, ScriptStateSnapshot::default());
        assert_eq!(cmds.len(), 1, "{ext}: {cmds:?}");
        assert!(
            matches!(&cmds[0], ScriptCommand::CopyShader { from, to }
                if from == "dad" && to == "sawBlade"),
            "{ext}: {:?}",
            cmds[0]
        );
    }
}
