//! HUD element visibility, runtime noteskin swaps, character preloading and menu scripting,
//! in both backends.

use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;

use crate::animations::AnimationController;
use crate::mods::{ModRegistry, ModStore};
use crate::play::characters::schema::CharacterData;
use crate::play::characters::{CharacterPreloadCache, CharacterRole, LoadedCharacter};
use crate::play::hud::elements::{HudElement, HudElementVisibility};
use crate::play::playlist::PlayStatePlaylist;
use crate::play::scene::PlayState;
use crate::play::stage::schema::StageCharacterSlot;
use crate::play::types::PlayStateParams;
use crate::scripting::api::{ScriptCommand, ScriptStateSnapshot};
use crate::scripting::events::{HookKind, ScriptEvent};
use crate::scripting::{ScriptHost, ScriptSource};
use crate::ui::menu_scripts::{MenuFrame, MenuScriptLook, run_menu_hooks};

fn temp_registry(tag: &str) -> (PathBuf, ModRegistry) {
    let dir = std::env::temp_dir().join(format!("heaven-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let mods = ModRegistry::discover(dir.clone(), dir.join("mods-missing"));
    (dir, mods)
}

/// Loads `code` as `<name>.<ext>`, runs its `create` hook and returns the queued commands.
pub(super) fn run_create(
    ext: &str,
    code: &str,
    snapshot: ScriptStateSnapshot,
) -> Vec<ScriptCommand> {
    let (dir, mods) = temp_registry(&format!("rt-api-{ext}"));
    let mut host = ScriptHost::with_registry(mods.clone());
    host.load_source(
        ext,
        ScriptSource::inline(format!("api.{ext}"), format!("demo-{ext}"), code),
    )
    .unwrap();
    let mut store = ModStore::with_root(&dir);
    let mut ctx = host.make_context(snapshot, &mods, &mut store);
    let mut ev = ScriptEvent::new(HookKind::Create);
    host.dispatch(&HookKind::Create, &mut ev, &mut ctx);
    assert!(
        host.runtime_errors.is_empty(),
        "{ext}: {:?}",
        host.runtime_errors
    );
    let ctx = host.finalize_context(ctx, &mut store);
    let _ = fs::remove_dir_all(&dir);
    ctx.commands
}

fn logged(cmds: &[ScriptCommand]) -> Vec<String> {
    cmds.iter()
        .filter_map(|c| match c {
            ScriptCommand::Log { message, .. } => Some(message.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn hud_element_names_accept_vslice_and_snake_case() {
    assert_eq!(HudElement::parse("healthBar"), Some(HudElement::HealthBar));
    assert_eq!(
        HudElement::parse("health_bar_bg"),
        Some(HudElement::HealthBarBg)
    );
    assert_eq!(
        HudElement::parse("healthBarBG"),
        Some(HudElement::HealthBarBg)
    );
    assert_eq!(HudElement::parse("scoreText"), Some(HudElement::ScoreText));
    assert_eq!(HudElement::parse("iconP1"), Some(HudElement::IconPlayer));
    assert_eq!(HudElement::parse("icon_p2"), Some(HudElement::IconOpponent));
    assert_eq!(HudElement::parse("comboPopUps"), Some(HudElement::Popups));
    assert_eq!(HudElement::parse("timeBar"), None);
    for element in HudElement::ALL {
        assert_eq!(HudElement::parse(element.key()), Some(element));
    }
}

#[test]
fn hud_element_visible_works_in_rhai_and_lua() {
    let rhai = r#"
fn on_create() {
    log(hud_element_visible("scoreText"));
    hud_element_visible("healthBar", false);
    hud_element_visible("comboPopUps", false);
    log(hud_element_visible("health_bar"));
    log(hud_element_visible("popups"));
}
"#;
    let lua = r#"
function on_create()
    log(hud_element_visible("scoreText"))
    hud_element_visible("healthBar", false)
    hud_element_visible("comboPopUps", false)
    log(hud_element_visible("health_bar"))
    log(hud_element_visible("popups"))
end
"#;
    for (ext, code) in [("rhai", rhai), ("lua", lua)] {
        let cmds = run_create(ext, code, ScriptStateSnapshot::default());
        assert_eq!(logged(&cmds), ["true", "false", "false"], "{ext}");
        let set: Vec<_> = cmds
            .iter()
            .filter_map(|c| match c {
                ScriptCommand::SetHudElementVisible { element, visible } => {
                    Some((*element, *visible))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            set,
            [(HudElement::HealthBar, false), (HudElement::Popups, false)],
            "{ext}"
        );
    }
}

#[test]
fn hud_element_visibility_survives_retry_and_feeds_the_snapshot() {
    let mut state = PlayState::new(PlayStateParams::default());
    let mut playlist = PlayStatePlaylist::default();
    for (element, handled) in [
        (HudElement::HealthBar, true),
        (HudElement::ScoreText, true),
        (HudElement::Popups, true),
        // Icons also need the ECS `HealthIcon` updated.
        (HudElement::IconOpponent, false),
    ] {
        let cmd = ScriptCommand::SetHudElementVisible {
            element,
            visible: false,
        };
        assert_eq!(
            state.apply_state_script_command(&cmd, &mut playlist),
            handled,
            "{element:?}"
        );
    }
    state.reset_song();
    let expected = HudElementVisibility {
        health_bar: false,
        score_text: false,
        icon_p2: false,
        ..HudElementVisibility::default()
    };
    assert_eq!(state.hud_elements, expected);
    let snap = state.snapshot_for_scripts(0.0);
    assert_eq!(snap.hud_elements, expected);
    assert_eq!(snap.menu_state, "play");
}

#[test]
fn noteskin_and_popup_skin_swaps_work_in_rhai_and_lua() {
    let rhai = r#"
fn on_create() {
    set_noteskin("opponent", "pixel");
    log(noteskin("opponent"));
    log(noteskin());
    set_popup_skin("pixel");
    log(popup_skin());
}
"#;
    let lua = r#"
function on_create()
    set_noteskin("opponent", "pixel")
    log(noteskin("opponent"))
    log(noteskin())
    set_popup_skin("pixel")
    log(popup_skin())
end
"#;
    let snapshot = ScriptStateSnapshot {
        player_noteskin: "funkin".into(),
        opponent_noteskin: "funkin".into(),
        popup_skin: "funkin".into(),
        ..ScriptStateSnapshot::default()
    };
    for (ext, code) in [("rhai", rhai), ("lua", lua)] {
        let cmds = run_create(ext, code, snapshot.clone());
        assert_eq!(logged(&cmds), ["pixel", "funkin", "pixel"], "{ext}");
        assert!(cmds.iter().any(|c| matches!(
            c,
            ScriptCommand::SetStrumSkin { player: false, opponent: true, skin_id } if skin_id == "pixel"
        )));
        assert!(
            cmds.iter()
                .any(|c| matches!(c, ScriptCommand::SetPopupSkin(id) if id == "pixel"))
        );
    }
}

#[test]
fn noteskin_swap_rejects_bad_sides_and_ids() {
    for call in [
        r#"set_noteskin("middle", "pixel")"#,
        r#"set_noteskin("player", "../secret")"#,
        r#"set_popup_skin("a/b")"#,
    ] {
        let (dir, mods) = temp_registry("rt-api-bad");
        let mut host = ScriptHost::with_registry(mods.clone());
        host.load_source(
            "rhai",
            ScriptSource::inline("bad.rhai", "demo", format!("fn on_create() {{ {call}; }}")),
        )
        .unwrap();
        let mut store = ModStore::with_root(&dir);
        let mut ctx = host.make_context(ScriptStateSnapshot::default(), &mods, &mut store);
        let mut ev = ScriptEvent::new(HookKind::Create);
        host.dispatch(&HookKind::Create, &mut ev, &mut ctx);
        assert_eq!(host.runtime_errors.len(), 1, "{call}");
        let ctx = host.finalize_context(ctx, &mut store);
        assert!(
            !ctx.commands.iter().any(|c| matches!(
                c,
                ScriptCommand::SetStrumSkin { .. } | ScriptCommand::SetPopupSkin(_)
            )),
            "{call}"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}

#[test]
fn preload_char_accepts_one_id_or_a_list_in_rhai_and_lua() {
    let rhai = r#"
fn on_create() {
    preload_char("pico");
    preload_char(["nene", " ", "darnell"]);
}
"#;
    let lua = r#"
function on_create()
    preload_char("pico")
    preload_char({"nene", " ", "darnell"})
end
"#;
    for (ext, code) in [("rhai", rhai), ("lua", lua)] {
        let cmds = run_create(ext, code, ScriptStateSnapshot::default());
        let preloads: Vec<Vec<String>> = cmds
            .iter()
            .filter_map(|c| match c {
                ScriptCommand::PreloadChars(ids) => Some(ids.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(
            preloads,
            [
                vec!["pico".to_string()],
                vec!["nene".into(), "darnell".into()]
            ],
            "{ext}"
        );
    }
}

fn fake_character(id: &str, flip_x: bool) -> LoadedCharacter {
    LoadedCharacter {
        id: id.to_string(),
        role: CharacterRole::Other,
        slot: StageCharacterSlot::default(),
        json_path: PathBuf::from(format!("gameplay/characters/{id}/{id}.json")),
        data: CharacterData {
            flip_x,
            ..CharacterData::default()
        },
        controller: AnimationController::default(),
        sources: Vec::new(),
        clips: HashMap::new(),
        deferred_gameover_anims: Vec::new(),
        idle_size: [100.0, 200.0],
        max_composite_pieces: 0,
        facing_flip_x: flip_x,
    }
}

#[test]
fn preloaded_characters_are_retargeted_to_the_swap_role_and_slot() {
    let mut cache = CharacterPreloadCache::default();
    cache.insert(fake_character("Pico", false));
    assert!(cache.contains("pico"));

    let slot = StageCharacterSlot {
        layer: 7,
        ..StageCharacterSlot::default()
    };
    let as_player = cache
        .instantiate("PICO", CharacterRole::Player, slot.clone())
        .expect("cached");
    assert_eq!(as_player.role, CharacterRole::Player);
    assert_eq!(as_player.slot.layer, 7);
    // Player characters face the other way, exactly as `load_single_character` does.
    assert!(as_player.facing_flip_x);
    let as_opponent = cache
        .instantiate("pico", CharacterRole::Opponent, slot)
        .expect("cached");
    assert!(!as_opponent.facing_flip_x);

    cache.remove("Pico");
    assert!(!cache.contains("pico"));
    cache.insert(fake_character("nene", true));
    cache.clear();
    assert!(
        cache
            .instantiate("nene", CharacterRole::Other, StageCharacterSlot::default())
            .is_none()
    );
}

#[test]
fn menu_look_picks_the_most_specific_story_difficulty_image() {
    let mut look = MenuScriptLook::default();
    assert_eq!(look.story_diff_image("week1", "hard"), None);
    assert_eq!(
        look.watermark_text(false),
        crate::ui::menu_scripts::DEFAULT_WATERMARK
    );
    assert_eq!(look.watermark_text(true), "");

    let set = |level: &str, difficulty: &str, path: &str| ScriptCommand::SetStoryDiffImage {
        level: level.into(),
        difficulty: difficulty.into(),
        path: path.into(),
    };
    let before = look.generation;
    assert!(look.apply(&set("*", "*", "ui/any/{diff}.png")));
    assert!(look.apply(&set("Week1", "*", "ui/week1/{diff}.png")));
    assert!(look.apply(&set("week1", "hard", "ui/week1/HARD.png")));
    assert!(look.generation > before);
    assert_eq!(
        look.story_diff_image("week1", "hard").as_deref(),
        Some("ui/week1/HARD.png")
    );
    assert_eq!(
        look.story_diff_image("WEEK1", "Easy").as_deref(),
        Some("ui/week1/easy.png")
    );
    assert_eq!(
        look.story_diff_image("week2", "normal").as_deref(),
        Some("ui/any/normal.png")
    );
    assert!(look.apply(&set("*", "*", "")));
    assert_eq!(look.story_diff_image("week2", "normal"), None);

    assert!(look.apply(&ScriptCommand::SetMenuBg {
        flash: true,
        path: "images/bg.png".into(),
        scale: 1.3,
    }));
    assert_eq!(look.menu_bg(true), Some(("images/bg.png", 1.3)));
    assert_eq!(look.menu_bg(false), None);
    assert!(!look.apply(&ScriptCommand::SetHudVisible(false)));
}

#[test]
fn menu_hooks_run_global_scripts_in_rhai_and_lua() {
    let rhai = r#"
fn on_state_change_end(ev) {
    if ev.state == "main_menu" {
        set_watermark_text(watermark_text() + "\nMod v1");
        set_watermark_text("right", menu_state());
        set_menu_bg("images/menu-blue", 1.3);
        set_menu_flash_bg("images/menu-red");
    }
}
fn on_story_change(ev) {
    if ev.level == "week9" {
        set_story_diff_image("ui/week9/" + story_diff());
    }
    set_story_diff_image("week8", "*", "ui/week8/{diff}");
}
fn on_menu_update(ev) {
    log(ev.state);
}
"#;
    let lua = r#"
function on_state_change_end(ev)
    if ev.state == "main_menu" then
        set_watermark_text(watermark_text() .. "\nMod v1")
        set_watermark_text("right", menu_state())
        set_menu_bg("images/menu-blue", 1.3)
        set_menu_flash_bg("images/menu-red")
    end
end
function on_story_change(ev)
    if ev.level == "week9" then
        set_story_diff_image("ui/week9/" .. story_diff())
    end
    set_story_diff_image("week8", "*", "ui/week8/{diff}")
end
function on_menu_update(ev)
    log(ev.state)
end
"#;
    for (ext, code) in [("rhai", rhai), ("lua", lua)] {
        let (dir, mods) = temp_registry(&format!("menu-hooks-{ext}"));
        let mut host = ScriptHost::with_registry(mods.clone());
        host.load_source(
            ext,
            ScriptSource::inline(format!("menu.{ext}"), format!("menu-{ext}"), code),
        )
        .unwrap();
        // A gameplay-only script never runs on menu screens.
        let gameplay = if ext == "rhai" {
            "fn on_create() { set_watermark_text(\"gameplay\"); }\nfn update() { set_watermark_text(\"gameplay\"); }"
        } else {
            "function on_create() set_watermark_text(\"gameplay\") end\nfunction update() set_watermark_text(\"gameplay\") end"
        };
        host.load_source(
            ext,
            ScriptSource::inline(format!("play.{ext}"), format!("menu-{ext}"), gameplay),
        )
        .unwrap();
        let mut store = ModStore::with_root(&dir);
        let mut look = MenuScriptLook::default();

        let frame = MenuFrame {
            state: "main_menu",
            entered: true,
            story: None,
            story_variation: "default",
            story_changed: false,
            dt_s: 1.0 / 60.0,
            results: None,
        };
        let cmds = run_menu_hooks(&mut host, &mods, &mut store, &look, frame);
        assert!(
            host.runtime_errors.is_empty(),
            "{ext}: {:?}",
            host.runtime_errors
        );
        assert_eq!(logged(&cmds), ["main_menu"], "{ext}");
        for cmd in &cmds {
            look.apply(cmd);
        }
        assert_eq!(
            look.watermark_text(false),
            format!("{}\nMod v1", crate::ui::menu_scripts::DEFAULT_WATERMARK),
            "{ext}"
        );
        assert_eq!(look.watermark_text(true), "main_menu", "{ext}");
        assert_eq!(
            look.menu_bg(false),
            Some(("images/menu-blue.png", 1.3)),
            "{ext}"
        );
        assert_eq!(
            look.menu_bg(true),
            Some(("images/menu-red.png", 1.2)),
            "{ext}"
        );

        let frame = MenuFrame {
            state: "story_menu",
            entered: true,
            story: Some(("week9", "hard")),
            story_variation: "default",
            story_changed: true,
            dt_s: 1.0 / 60.0,
            results: None,
        };
        for cmd in run_menu_hooks(&mut host, &mods, &mut store, &look, frame) {
            look.apply(&cmd);
        }
        assert!(
            host.runtime_errors.is_empty(),
            "{ext}: {:?}",
            host.runtime_errors
        );
        assert_eq!(
            look.story_diff_image("week9", "hard").as_deref(),
            Some("ui/week9/hard.png"),
            "{ext}"
        );
        assert_eq!(look.story_diff_image("week9", "easy"), None, "{ext}");
        assert_eq!(
            look.story_diff_image("week8", "easy").as_deref(),
            Some("ui/week8/easy.png"),
            "{ext}"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}

#[test]
fn menu_image_paths_must_stay_inside_the_asset_tree() {
    let (dir, mods) = temp_registry("menu-paths");
    let mut host = ScriptHost::with_registry(mods.clone());
    host.load_source(
        "rhai",
        ScriptSource::inline(
            "bad.rhai",
            "demo",
            "fn on_state_change_end() { set_menu_bg(\"../../outside\"); }",
        ),
    )
    .unwrap();
    let mut store = ModStore::with_root(&dir);
    let frame = MenuFrame {
        state: "main_menu",
        entered: true,
        story: None,
        story_variation: "default",
        story_changed: false,
        dt_s: 0.0,
        results: None,
    };
    let cmds = run_menu_hooks(
        &mut host,
        &mods,
        &mut store,
        &MenuScriptLook::default(),
        frame,
    );
    assert_eq!(host.runtime_errors.len(), 1, "{:?}", host.runtime_errors);
    assert!(
        !cmds
            .iter()
            .any(|c| matches!(c, ScriptCommand::SetMenuBg { .. }))
    );
    let _ = fs::remove_dir_all(&dir);
}

/// `char_id(role)` reports the character now in the slot (after `swap_char` / ChangeCharacter),
/// like V-Slice's `getDad().characterId`, and the chart's character before the first tick.
#[test]
fn char_id_follows_live_role_character() {
    let mut state = PlayState::new(PlayStateParams::default());
    state.chart.characters.opponents = vec!["nothing".to_string()];
    state.chart.characters.players = Vec::new();
    assert_eq!(state.snapshot_for_scripts(0.0).dad_id, "nothing");
    assert_eq!(state.snapshot_for_scripts(0.0).bf_id, "bf");

    state.script_char_role_ids[1] = "teto chef".to_string();
    let snap = state.snapshot_for_scripts(0.0);
    assert_eq!(snap.dad_id, "teto chef");
    assert_eq!(snap.bf_id, "bf");
}

#[test]
fn cam_follow_and_target_offset_work_in_rhai_and_lua() {
    let rhai = r#"
fn on_create() {
    let f0 = cam_follow();
    log("" + f0[0] + "," + f0[1]);
    set_cam_follow(320.0, -40.0);
    let f1 = cam_follow();
    log("" + f1[0] + "," + f1[1]);
    set_cam_target_offset(30.0, -15.0);
    let o1 = cam_target_offset();
    log("" + o1[0] + "," + o1[1]);
    reset_cam();
    let o2 = cam_target_offset();
    log("" + o2[0] + "," + o2[1]);
}
"#;
    let lua = r#"
function on_create()
    local f0 = cam_follow()
    log(tostring(f0[1]) .. "," .. tostring(f0[2]))
    set_cam_follow(320.0, -40.0)
    local f1 = cam_follow()
    log(tostring(f1[1]) .. "," .. tostring(f1[2]))
    set_cam_target_offset(30.0, -15.0)
    local o1 = cam_target_offset()
    log(tostring(o1[1]) .. "," .. tostring(o1[2]))
    reset_cam()
    local o2 = cam_target_offset()
    log(tostring(o2[1]) .. "," .. tostring(o2[2]))
end
"#;
    let snapshot = ScriptStateSnapshot {
        cam_x: 10.0,
        cam_y: 20.0,
        cam_follow: [10.0, 20.0],
        ..ScriptStateSnapshot::default()
    };
    for (ext, code) in [("rhai", rhai), ("lua", lua)] {
        let cmds = run_create(ext, code, snapshot.clone());
        let expected_lines = if ext == "lua" {
            ["10,20", "320,-40", "30,-15", "0,0"]
        } else {
            ["10.0,20.0", "320.0,-40.0", "30.0,-15.0", "0.0,0.0"]
        };
        assert_eq!(logged(&cmds), expected_lines, "{ext}");
        assert!(cmds.iter().any(|c| matches!(
            c,
            ScriptCommand::SetCameraFollow { x, y } if (*x - 320.0).abs() < 1e-6 && (*y + 40.0).abs() < 1e-6
        )));
        assert!(cmds.iter().any(|c| matches!(
            c,
            ScriptCommand::SetCameraTargetOffset { x, y } if (*x - 30.0).abs() < 1e-6 && (*y + 15.0).abs() < 1e-6
        )));
    }
}

#[test]
fn cam_follow_lerps_with_target_offset_and_resets_cleanly() {
    let mut state = PlayState::new(PlayStateParams::default());
    let mut playlist = PlayStatePlaylist::default();
    state.camera.follow_point = [0.0, 0.0];
    state.camera.focus_points[1] = Some([400.0, 200.0]);

    // Start a tween, then override with set_cam_follow: cancels tween and lerps toward target.
    state.tween_camera_to_position(999.0, 999.0, 2.0);
    assert!(state.camera.follow_x_tween.is_some());
    assert!(state.apply_state_script_command(
        &ScriptCommand::SetCameraFollow { x: 100.0, y: 50.0 },
        &mut playlist
    ));
    assert!(state.camera.follow_x_tween.is_none());
    assert_eq!(state.snapshot_for_scripts(0.0).cam_follow, [100.0, 50.0]);

    // Target offset shifts the lerp destination without mutating follow_target.
    assert!(state.apply_state_script_command(
        &ScriptCommand::SetCameraTargetOffset { x: 30.0, y: -20.0 },
        &mut playlist
    ));
    assert_eq!(state.camera.follow_target, Some([100.0, 50.0]));
    assert_eq!(
        state.snapshot_for_scripts(0.0).cam_target_offset,
        [30.0, -20.0]
    );
    for _ in 0..300 {
        state.advance_tweens(1.0 / 60.0);
    }
    assert!((state.camera.follow_point[0] - 130.0).abs() < 1e-2);
    assert!((state.camera.follow_point[1] - 30.0).abs() < 1e-2);

    // Offset also applies when following a character via `focus("dad")`.
    assert!(state.apply_state_script_command(
        &ScriptCommand::FocusCameraTarget("dad".to_string()),
        &mut playlist
    ));
    for _ in 0..300 {
        state.advance_tweens(1.0 / 60.0);
    }
    assert!((state.camera.follow_point[0] - 430.0).abs() < 1e-2);
    assert!((state.camera.follow_point[1] - 180.0).abs() < 1e-2);

    // Clearing target_offset returns to the character's focus point.
    assert!(state.apply_state_script_command(
        &ScriptCommand::SetCameraTargetOffset { x: 0.0, y: 0.0 },
        &mut playlist
    ));
    for _ in 0..300 {
        state.advance_tweens(1.0 / 60.0);
    }
    assert!((state.camera.follow_point[0] - 400.0).abs() < 1e-2);
    assert!((state.camera.follow_point[1] - 200.0).abs() < 1e-2);

    // ResetCamera clears both follow_target and target_offset; cam_follow falls back to follow_point.
    state.set_camera_target_offset(25.0, -10.0);
    assert!(state.apply_state_script_command(
        &ScriptCommand::ResetCamera {
            zoom: true,
            tweens: true,
            snap: true,
        },
        &mut playlist
    ));
    assert_eq!(state.camera.follow_target, None);
    assert_eq!(state.camera.target_offset, [0.0, 0.0]);
    let snap = state.snapshot_for_scripts(0.0);
    assert_eq!(snap.cam_follow, state.camera.follow_point);
    assert_eq!(snap.cam_target_offset, [0.0, 0.0]);

    // Song retry also clears both.
    state.set_camera_follow_target(123.0, 456.0);
    state.set_camera_target_offset(10.0, -10.0);
    state.reset_song();
    assert_eq!(state.camera.follow_target, None);
    assert_eq!(state.camera.target_offset, [0.0, 0.0]);
}

#[test]
fn preload_noteskin_works_in_rhai_and_lua_and_rejects_bad_ids() {
    let rhai = r#"
fn on_create() {
    preload_noteskin("pixel");
    preload_noteskin(["funkin", " ", "miku"]);
}
"#;
    let lua = r#"
function on_create()
    preload_noteskin("pixel")
    preload_noteskin({"funkin", " ", "miku"})
end
"#;
    for (ext, code) in [("rhai", rhai), ("lua", lua)] {
        let cmds = run_create(ext, code, ScriptStateSnapshot::default());
        let preloads: Vec<Vec<String>> = cmds
            .iter()
            .filter_map(|c| match c {
                ScriptCommand::PreloadNoteskins(ids) => Some(ids.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(
            preloads,
            [
                vec!["pixel".to_string()],
                vec!["funkin".into(), "miku".into()]
            ],
            "{ext}"
        );
    }

    for bad in [
        r#"preload_noteskin("../secret")"#,
        r#"preload_noteskin(["ok", "a/b"])"#,
    ] {
        let (dir, mods) = temp_registry("rt-api-bad-skin");
        let mut host = ScriptHost::with_registry(mods.clone());
        host.load_source(
            "rhai",
            ScriptSource::inline("bad.rhai", "demo", format!("fn on_create() {{ {bad}; }}")),
        )
        .unwrap();
        let mut store = ModStore::with_root(&dir);
        let mut ctx = host.make_context(ScriptStateSnapshot::default(), &mods, &mut store);
        let mut ev = ScriptEvent::new(HookKind::Create);
        host.dispatch(&HookKind::Create, &mut ev, &mut ctx);
        assert_eq!(host.runtime_errors.len(), 1, "{bad}");
        let ctx = host.finalize_context(ctx, &mut store);
        assert!(
            !ctx.commands
                .iter()
                .any(|c| matches!(c, ScriptCommand::PreloadNoteskins(_))),
            "{bad}"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}

#[test]
fn preloaded_noteskin_cache_stores_and_clears_case_insensitively() {
    use crate::play::hud::popups::PopupAssets;
    use crate::play::notes::NoteskinPreloadCache;
    use crate::play::notes::render::NoteskinAssets;
    use crate::play::notes::skin::NoteStyle;
    use crate::play::notes::skin_swap::PreloadedNoteskin;

    let mut cache = NoteskinPreloadCache::default();
    let entry = PreloadedNoteskin {
        style: NoteStyle::default(),
        assets: NoteskinAssets::default(),
        popups: PopupAssets::default(),
        miss_sounds: Vec::new(),
    };
    cache.insert("Miku", entry);
    assert!(cache.contains("miku"));
    assert!(cache.get("MIKU").is_some());
    cache.clear();
    assert!(!cache.contains("miku"));
}

#[test]
fn hud_camera_zoom_and_bop_apply_to_hud_render_layer() {
    use bevy::camera::visibility::RenderLayers;
    use bevy::prelude::*;

    use crate::play::camera::hud::{
        HudCamera, hud_render_layer, spawn_hud_camera, sync_hud_camera,
    };

    let mut app = App::new();
    let mut state = PlayState::new(PlayStateParams::default());
    state.camera.default_hud_zoom = 1.0;
    state.camera.hud_zoom = 1.05;
    app.insert_resource(state);
    app.add_systems(Startup, |mut commands: Commands| {
        spawn_hud_camera(&mut commands);
    });
    app.add_systems(Update, sync_hud_camera);
    app.update();

    let mut q = app
        .world_mut()
        .query_filtered::<(&Projection, &RenderLayers), With<HudCamera>>();
    let (proj, layers) = q.single(app.world()).expect("HudCamera spawned");
    assert_eq!(*layers, hud_render_layer());
    match proj {
        Projection::Orthographic(ortho) => {
            assert!((ortho.scale - (1.0 / 1.05)).abs() < 1e-4);
        }
        other => panic!("expected orthographic HudCamera projection, got {other:?}"),
    }
}

#[test]
fn prop_idle_suffix_and_pixel_sparrow_spawn_work_in_rhai_and_lua() {
    let rhai = r#"
fn on_create() {
    prop_idle_suffix("freaks", "-scared");
    prop_idle_suffix("freaks", "");
    spawn_sparrow("a", "img/a", 1.0, 2.0, 3.0, [#{ name: "idle", prefix: "idle" }], true, true);
    spawn_sparrow("b", "img/b", 1.0, 2.0, 3.0, [#{ name: "idle", prefix: "idle" }], true);
}
"#;
    let lua = r#"
function on_create()
    prop_idle_suffix("freaks", "-scared")
    prop_idle_suffix("freaks", "")
    spawn_sparrow("a", "img/a", 1.0, 2.0, 3.0, { { name = "idle", prefix = "idle" } }, true, true)
    spawn_sparrow("b", "img/b", 1.0, 2.0, 3.0, { { name = "idle", prefix = "idle" } }, true)
end
"#;
    for (ext, code) in [("rhai", rhai), ("lua", lua)] {
        let cmds = run_create(ext, code, ScriptStateSnapshot::default());
        let suffixes: Vec<_> = cmds
            .iter()
            .filter_map(|c| match c {
                ScriptCommand::SetPropIdleSuffix { id, suffix } => {
                    Some((id.as_str(), suffix.as_str()))
                }
                _ => None,
            })
            .collect();
        assert_eq!(suffixes, [("freaks", "-scared"), ("freaks", "")], "{ext}");
        let spawns: Vec<_> = cmds
            .iter()
            .filter_map(|c| match c {
                ScriptCommand::SpawnAnimatedProp { id, pixel, hud, .. } => {
                    Some((id.as_str(), *pixel, *hud))
                }
                _ => None,
            })
            .collect();
        assert_eq!(spawns, [("a", true, true), ("b", false, true)], "{ext}");
    }
}

#[test]
fn snd_playing_is_true_from_the_play_snd_call() {
    let rhai = r#"
fn on_create() {
    log(snd_playing("cut"));
    play_snd("cut", "sounds/cut.ogg");
    log(snd_playing("cut"));
    stop_snd("cut");
    log(snd_playing("cut"));
}
"#;
    let lua = r#"
function on_create()
    log(snd_playing("cut"))
    play_snd("cut", "sounds/cut.ogg")
    log(snd_playing("cut"))
    stop_snd("cut")
    log(snd_playing("cut"))
end
"#;
    for (ext, code) in [("rhai", rhai), ("lua", lua)] {
        let cmds = run_create(ext, code, ScriptStateSnapshot::default());
        assert_eq!(logged(&cmds), ["false", "true", "false"], "{ext}");
    }
}

#[test]
fn judgement_rank_popup_and_strum_apis_work_in_rhai_and_lua() {
    use crate::play::hud::judgement::ClearRank;
    use crate::play::hud::popups::PopupMode;

    let rhai = r#"
fn on_create() {
    set_judgements([
        #{ name: "Marvelous", window: 22.5, base: "sick", splash: true },
        #{ name: "sick", window: 45 },
        #{ name: "shit", window: 135, health: -0.01, combo_break: false },
    ]);
    set_rank_name("perfect", "SDCB");
    set_rank_name("loss");
    popup_style(#{ x: 640, y: 120, scale: 1.3, hide: 1.0, ease: "linear" });
    strum_bop("both", 0.05, 1, 0.25, "sineOut");
    holds_behind("opponent", true);
    log(`${judgement_count("sick")}`);
}
"#;
    let lua = r#"
function on_create()
    set_judgements({
        { name = "Marvelous", window = 22.5, base = "sick", splash = true },
        { name = "sick", window = 45 },
        { name = "shit", window = 135, health = -0.01, combo_break = false },
    })
    set_rank_name("perfect", "SDCB")
    set_rank_name("loss")
    popup_style({ x = 640, y = 120, scale = 1.3, hide = 1.0, ease = "linear" })
    strum_bop("both", 0.05, 1, 0.25, "sineOut")
    holds_behind("opponent", true)
    log(tostring(judgement_count("sick")))
end
"#;
    for (ext, code) in [("rhai", rhai), ("lua", lua)] {
        let mut snapshot = ScriptStateSnapshot::default();
        snapshot.judgement_counts.insert("sick".to_string(), 7);
        let cmds = run_create(ext, code, snapshot);
        assert_eq!(logged(&cmds), ["7"], "{ext}");
        let mut state = PlayState::new(PlayStateParams::default());
        let mut playlist = PlayStatePlaylist::default();
        for cmd in &cmds {
            if !matches!(cmd, ScriptCommand::Log { .. }) {
                assert!(
                    state.apply_state_script_command(cmd, &mut playlist),
                    "{ext}: {cmd:?}"
                );
            }
        }
        let names: Vec<_> = state
            .judgement_tiers
            .iter()
            .map(|t| t.name.as_str())
            .collect();
        assert_eq!(names, ["marvelous", "sick", "shit"], "{ext}");
        assert!(state.judgement_tiers[0].spawns_splash(), "{ext}");
        assert!(!state.judgement_tiers[2].is_combo_break(), "{ext}");
        assert_eq!(state.judgement_tiers[2].health_change(), -0.01, "{ext}");
        assert_eq!(
            state.rank_labels[ClearRank::Perfect.index()].as_deref(),
            Some("SDCB"),
            "{ext}"
        );
        assert_eq!(state.rank_labels[ClearRank::Loss.index()], None, "{ext}");
        assert_eq!(state.popup_style.mode, PopupMode::Pulse, "{ext}");
        assert_eq!(state.popup_style.pos, [640.0, 120.0], "{ext}");
        assert_eq!(state.popup_style.pulse_scale, 1.3, "{ext}");
        assert_eq!(state.player_strumline.bop.amount, 0.05, "{ext}");
        assert_eq!(state.opponent_strumline.bop.duration_beats, 0.25, "{ext}");
        assert_eq!(
            state.player_strumline.bop.ease,
            crate::utils::easing::EaseKind::SineOut,
            "{ext}"
        );
        assert_eq!(
            state.popup_style.pulse_ease,
            crate::utils::easing::EaseKind::Linear,
            "{ext}"
        );
        assert!(state.opponent_strumline.holds_behind_strums, "{ext}");
        assert!(!state.player_strumline.holds_behind_strums, "{ext}");
    }
}

#[test]
fn judgement_and_popup_apis_reject_bad_input() {
    use crate::scripting::api::scoring::{parse_popup_style, parse_tier};
    use crate::scripting::value::ScriptValue;
    use std::collections::BTreeMap;

    let map = |pairs: &[(&str, ScriptValue)]| {
        ScriptValue::Map(
            pairs
                .iter()
                .map(|(k, v)| (k.to_string(), v.clone()))
                .collect::<BTreeMap<_, _>>(),
        )
    };
    let s = |v: &str| ScriptValue::String(v.to_string());
    // A new tier name needs a base; a window must be positive.
    assert!(
        parse_tier(&map(&[
            ("name", s("marv")),
            ("window", ScriptValue::Float(20.0))
        ]))
        .is_err()
    );
    assert!(
        parse_tier(&map(&[
            ("name", s("sick")),
            ("window", ScriptValue::Int(0))
        ]))
        .is_err()
    );
    assert!(
        parse_tier(&map(&[
            ("name", s("marv")),
            ("window", ScriptValue::Int(20)),
            ("base", s("great")),
        ]))
        .is_err()
    );
    assert!(parse_popup_style(&s("bounce")).is_err());
    assert!(crate::scripting::api::scoring::parse_ease_arg(&s("instant"), "t").is_err());
    assert!(crate::scripting::api::scoring::parse_ease_arg(&ScriptValue::Int(3), "t").is_err());
    assert!(!parse_popup_style(&s("classic")).unwrap().pulse);
}

#[test]
fn grade_and_clear_type_apis_work_in_rhai_and_lua() {
    let rhai = r#"
fn on_create() {
    set_judgements([#{ name: "marvelous", window: 22.5, base: "sick" }, #{ name: "sick", window: 45 }]);
    set_clear_types([#{ name: "MFC", only: ["marvelous"] }, #{ name: "FC", max_breaks: 0 }, #{ name: "Clear" }], "N/A");
    set_grades([#{ name: "SS", clear: "MFC" }, #{ name: "S", accuracy: 95 }, #{ name: "D" }], "?");
    log(grade() + "|" + clear_type());
}
"#;
    let lua = r#"
function on_create()
    set_judgements({ { name = "marvelous", window = 22.5, base = "sick" }, { name = "sick", window = 45 } })
    set_clear_types({ { name = "MFC", only = { "marvelous" } }, { name = "FC", max_breaks = 0 }, { name = "Clear" } }, "N/A")
    set_grades({ { name = "SS", clear = "MFC" }, { name = "S", accuracy = 95 }, { name = "D" } }, "?")
    log(grade() .. "|" .. clear_type())
end
"#;
    for (ext, code) in [("rhai", rhai), ("lua", lua)] {
        let snapshot = ScriptStateSnapshot {
            grade: "S".to_string(),
            clear_type: "FC".to_string(),
            ..Default::default()
        };
        let cmds = run_create(ext, code, snapshot);
        assert_eq!(logged(&cmds), ["S|FC"], "{ext}");
        let mut state = PlayState::new(PlayStateParams::default());
        let mut playlist = PlayStatePlaylist::default();
        for cmd in &cmds {
            if !matches!(cmd, ScriptCommand::Log { .. }) {
                assert!(
                    state.apply_state_script_command(cmd, &mut playlist),
                    "{ext}: {cmd:?}"
                );
            }
        }
        assert_eq!(
            state.grade_and_clear_type(),
            ("?".into(), "N/A".into()),
            "{ext}"
        );
        state.judgement_counts.insert("marvelous".into(), 3);
        state.tallies.sick = 3;
        assert_eq!(
            state.grade_and_clear_type(),
            ("SS".into(), "MFC".into()),
            "{ext}"
        );
        state.judgement_counts.insert("sick".into(), 1);
        state.tallies.sick = 4;
        assert_eq!(
            state.grade_and_clear_type(),
            ("S".into(), "FC".into()),
            "{ext}"
        );
    }
}

#[test]
fn hud_bop_and_botplay_text_apis_work_in_rhai_and_lua_and_survive_retry() {
    use crate::play::scene::{BotplayTextPlace, TextAlignX};

    let rhai = r#"
fn on_create() {
    set_hud_bop(0);
    botplay_text_pos(1262, 706, "right");
}
"#;
    let lua = r#"
function on_create()
    set_hud_bop(0)
    botplay_text_pos(1262, 706, "right")
end
"#;
    for (ext, code) in [("rhai", rhai), ("lua", lua)] {
        let cmds = run_create(ext, code, ScriptStateSnapshot::default());
        let mut state = PlayState::new(PlayStateParams::default());
        let mut playlist = PlayStatePlaylist::default();
        for cmd in &cmds {
            assert!(
                state.apply_state_script_command(cmd, &mut playlist),
                "{ext}: {cmd:?}"
            );
        }
        assert_eq!(state.camera.hud_zoom_intensity, 0.0, "{ext}");
        assert_eq!(
            state.botplay_text_place,
            Some(BotplayTextPlace {
                pos: [1262.0, 706.0],
                align: TextAlignX::Right,
            }),
            "{ext}"
        );
        state.reset_song();
        assert_eq!(state.camera.hud_zoom_intensity, 0.0, "{ext}");
        assert!(state.apply_state_script_command(&ScriptCommand::SetHudBop(None), &mut playlist));
        assert!(state.camera.hud_zoom_intensity > 0.0, "{ext}");
    }
}

#[test]
fn botplay_text_layout_maps_screen_pixels_to_the_hud() {
    use crate::play::plugin::botplay_text_layout;
    use crate::play::scene::{BotplayTextPlace, TextAlignX};
    use bevy::sprite::Anchor;

    let (pos, anchor) = botplay_text_layout(None);
    assert_eq!(anchor, Anchor::BOTTOM_LEFT);
    assert_eq!(pos, [-622.0, -346.0]);
    let (pos, anchor) = botplay_text_layout(Some(BotplayTextPlace {
        pos: [1262.0, 706.0],
        align: TextAlignX::Right,
    }));
    assert_eq!(anchor, Anchor::BOTTOM_RIGHT);
    assert_eq!(pos, [622.0, -346.0]);
}

#[test]
fn sprite_filters_work_in_rhai_and_lua() {
    use crate::play::shaders::defs::SpriteFilter;

    let calls = [
        r#"set_grayscale("capsule")"#,
        r#"set_grayscale("capsule", 0.8)"#,
        r#"set_hsv("notes", 1.0, 0.2, 1.0)"#,
        r#"set_mosaic("nametag", 4)"#,
        r#"set_mosaic("nametag", 4, 8)"#,
        r#"set_gaussian_blur("rank", 1.2)"#,
        r#"set_inverse_dots("selected")"#,
    ];
    let rhai = format!("fn on_create() {{\n{};\n}}", calls.join(";\n"));
    let lua = format!("function on_create()\n{}\nend", calls.join("\n"));
    let expected = [
        ("capsule", SpriteFilter::Grayscale { amount: 1.0 }),
        ("capsule", SpriteFilter::Grayscale { amount: 0.8 }),
        (
            "notes",
            SpriteFilter::Hsv {
                hue: 1.0,
                saturation: 0.2,
                value: 1.0,
            },
        ),
        (
            "nametag",
            SpriteFilter::Mosaic {
                block_px: [4.0, 4.0],
            },
        ),
        (
            "nametag",
            SpriteFilter::Mosaic {
                block_px: [4.0, 8.0],
            },
        ),
        ("rank", SpriteFilter::GaussianBlur { amount: 1.2 }),
        ("selected", SpriteFilter::InverseDots { amount: 1.0 }),
    ];
    for (ext, code) in [("rhai", rhai.as_str()), ("lua", lua.as_str())] {
        let cmds = run_create(ext, code, ScriptStateSnapshot::default());
        let filters: Vec<(String, SpriteFilter)> = cmds
            .iter()
            .filter_map(|c| match c {
                ScriptCommand::SetShaderFilter { target, filter } => {
                    Some((target.clone(), *filter))
                }
                _ => None,
            })
            .collect();
        let expected: Vec<(String, SpriteFilter)> = expected
            .iter()
            .map(|(t, f)| ((*t).to_string(), *f))
            .collect();
        assert_eq!(filters, expected, "{ext}");
    }
}

#[test]
fn sprite_filter_config_sets_one_mode_and_safe_params() {
    use crate::play::shaders::defs::{
        SHADER_MODE_GRAYSCALE, SHADER_MODE_MOSAIC, SpriteFilter, SpriteShaderConfig,
    };
    use crate::play::shaders::material::FunkinSpriteUniform;

    let gray = SpriteShaderConfig::filter(SpriteFilter::Grayscale { amount: 0.8 });
    assert_eq!(gray.mode_flags, SHADER_MODE_GRAYSCALE);
    let uniform = FunkinSpriteUniform::from_config(&gray, 0.0, false, false);
    assert_eq!(uniform.flags.x, SHADER_MODE_GRAYSCALE);
    assert_eq!(uniform.filter_0.x, 0.8);
    // Untouched filters keep neutral values (HSV x1, 1-texel mosaic blocks).
    assert_eq!(uniform.filter_1.truncate(), bevy::math::Vec3::ONE);

    // A zero block size would divide by zero in the shader: it is raised to one texel.
    let mosaic = SpriteShaderConfig::filter(SpriteFilter::Mosaic {
        block_px: [0.0, 6.0],
    });
    assert_eq!(mosaic.mode_flags, SHADER_MODE_MOSAIC);
    assert_eq!(mosaic.filter.mosaic_block_px, [1.0, 6.0]);
}

#[test]
fn discord_rpc_script_api_works_in_both_rhai_and_lua() {
    let rhai = r#"
fn on_create() {
    set_discord_presence("Custom Song", "Phase 2", "mod_logo", "My Mod", "icon_sm", "Hard");
    set_discord_presence("Short Status");
    clear_discord_presence();
}
"#;
    let lua = r#"
function on_create()
    set_discord_presence("Custom Song", "Phase 2", "mod_logo", "My Mod", "icon_sm", "Hard")
    set_discord_presence("Short Status")
    clear_discord_presence()
end
"#;

    for (ext, code) in [("rhai", rhai), ("lua", lua)] {
        let cmds = run_create(ext, code, ScriptStateSnapshot::default());
        let rpc_cmds: Vec<_> = cmds
            .into_iter()
            .filter(|c| {
                matches!(
                    c,
                    ScriptCommand::SetDiscordPresence { .. } | ScriptCommand::ClearDiscordPresence
                )
            })
            .collect();
        assert_eq!(rpc_cmds.len(), 3, "{ext}");
        assert!(matches!(
            &rpc_cmds[0],
            ScriptCommand::SetDiscordPresence {
                details,
                state,
                large_image: Some(li),
                large_text: Some(lt),
                small_image: Some(si),
                small_text: Some(st),
            } if details == "Custom Song"
                && state == "Phase 2"
                && li == "mod_logo"
                && lt == "My Mod"
                && si == "icon_sm"
                && st == "Hard"
        ));
        assert!(matches!(
            &rpc_cmds[1],
            ScriptCommand::SetDiscordPresence {
                details,
                state,
                large_image: None,
                ..
            } if details == "Short Status" && state.is_empty()
        ));
        assert!(matches!(rpc_cmds[2], ScriptCommand::ClearDiscordPresence));
    }
}

#[test]
fn play_anim_supports_optional_force_in_both_rhai_and_lua() {
    let rhai = r#"
fn on_create() {
    play_anim("bf", "hey");
    play_anim("bf", "idle", false);
    play_anim_frame("dad", "singUP", 2);
    play_anim_frame("dad", "singUP", 2, false);
}
"#;
    let lua = r#"
function on_create()
    play_anim("bf", "hey")
    play_anim("bf", "idle", false)
    play_anim_frame("dad", "singUP", 2)
    play_anim_frame("dad", "singUP", 2, false)
end
"#;

    for (ext, code) in [("rhai", rhai), ("lua", lua)] {
        let cmds = run_create(ext, code, ScriptStateSnapshot::default());
        let anim_cmds: Vec<_> = cmds
            .into_iter()
            .filter(|c| {
                matches!(
                    c,
                    ScriptCommand::PlayAnim { .. } | ScriptCommand::PlayAnimFrame { .. }
                )
            })
            .collect();
        assert_eq!(anim_cmds.len(), 4, "{ext}");
        assert!(matches!(
            &anim_cmds[0],
            ScriptCommand::PlayAnim { target, anim, force }
                if target == "bf" && anim == "hey" && *force
        ));
        assert!(matches!(
            &anim_cmds[1],
            ScriptCommand::PlayAnim { target, anim, force }
                if target == "bf" && anim == "idle" && !*force
        ));
        assert!(matches!(
            &anim_cmds[2],
            ScriptCommand::PlayAnimFrame { target, anim, frame, force }
                if target == "dad" && anim == "singUP" && *frame == 2 && *force
        ));
        assert!(matches!(
            &anim_cmds[3],
            ScriptCommand::PlayAnimFrame { target, anim, frame, force }
                if target == "dad" && anim == "singUP" && *frame == 2 && !*force
        ));
    }
}

#[test]
fn cutscenes_enabled_reflects_skip_cutscenes_in_rhai_and_lua() {
    let rhai = r#"
fn on_create() {
    log("cutscenes=" + cutscenes_enabled());
}
"#;
    let lua = r#"
function on_create()
    log("cutscenes=" .. tostring(cutscenes_enabled()))
end
"#;
    for (ext, code) in [("rhai", rhai), ("lua", lua)] {
        for enabled in [true, false] {
            let snapshot = ScriptStateSnapshot {
                cutscenes_enabled: enabled,
                ..Default::default()
            };
            let cmds = run_create(ext, code, snapshot);
            assert_eq!(logged(&cmds), vec![format!("cutscenes={enabled}")], "{ext}");
        }
    }
    // Scripts see cutscenes unless the game was started with `--skip-cutscenes`.
    assert!(ScriptStateSnapshot::default().cutscenes_enabled);
}

/// Runs `code`'s `on_create` and one `on_update` frame through the play bridge.
fn run_play_frame(ext: &str, code: &str, state: &mut PlayState) {
    let (dir, mods) = temp_registry(&format!("play-frame-{ext}"));
    let mut host = ScriptHost::with_registry(mods.clone());
    host.load_source(
        ext,
        ScriptSource::inline(format!("frame.{ext}"), format!("demo-{ext}"), code),
    )
    .unwrap();
    let mut store = ModStore::with_root(&dir);
    let mut playlist = PlayStatePlaylist::default();
    let cmds = state.run_script_hooks(
        vec![(HookKind::Create, ScriptEvent::new(HookKind::Create))],
        true,
        0.25,
        &mut playlist,
        &mut host,
        &mods,
        &mut store,
    );
    for cmd in &cmds {
        state.apply_state_script_command(cmd, &mut playlist);
    }
    assert!(
        host.runtime_errors.is_empty(),
        "{ext}: {:?}",
        host.runtime_errors
    );
    let _ = fs::remove_dir_all(&dir);
}

fn state_with_player_note() -> PlayState {
    use crate::play::notes::data::{NoteSprite, SongNoteData};
    let mut state = PlayState::new(PlayStateParams::default());
    let data = SongNoteData {
        id: 7,
        time_ms: 900.0,
        direction: 2,
        sustain_length_ms: 0.0,
        kind: None,
        low_priority: false,
        scoreable: true,
        params: None,
    };
    state.player_strumline.notes = vec![NoteSprite::from_data(data).expect("lane 2")];
    state.player_strumline.next_note_index = 1;
    state
}

#[test]
fn hud_pos_lane_home_note_alpha_and_update_elapsed_in_rhai_and_lua() {
    let rhai = r#"
        fn on_create() {
            this.frames = 0;
            set_hud_pos(30, -12);
            let home = lane_home(1);
            let base = lane_home(0);
            lane_pos(1, -(home[0] - base[0]), 0);
        }
        fn on_update(e) {
            if this.frames == 0 {
                for n in notes() {
                    if n.alpha == 1.0 { set_note(n.id, #{ alpha: e.elapsed }); }
                }
                tween("cam", "hud_x", 0, 0.5, "linear");
            }
            this.frames += 1;
        }
    "#;
    let lua = r#"
        local frames = 0
        function on_create()
            set_hud_pos(30, -12)
            local home = lane_home(1)
            local base = lane_home(0)
            lane_pos(1, -(home[1] - base[1]), 0)
        end
        function on_update(e)
            if frames == 0 then
                for _, n in ipairs(notes()) do
                    if n.alpha == 1.0 then set_note(n.id, { alpha = e.elapsed }) end
                end
                tween("cam", "hud_x", 0, 0.5, "linear")
            end
            frames = frames + 1
        end
    "#;
    for (ext, code) in [("rhai", rhai), ("lua", lua)] {
        let mut state = state_with_player_note();
        let home0 = state.player_strumline.lane_x(0);
        run_play_frame(ext, code, &mut state);
        // The tween started this frame: the HUD x is halfway between 30 and 0.
        assert_eq!(state.camera.hud_offset[1], -12.0, "{ext}");
        assert!(
            (state.camera.hud_offset[0] - 15.0).abs() < 1e-3,
            "{ext}: {:?}",
            state.camera.hud_offset
        );
        // lane_home ignores offsets: lane 1 now sits on lane 0's home.
        assert!(
            (state.player_strumline.lane_x(1) - home0).abs() < 1e-3,
            "{ext}"
        );
        // `e.elapsed` (0.25 s) reached the note's script alpha.
        assert_eq!(state.player_strumline.notes[0].script_alpha, 0.25, "{ext}");
        let snap = state.snapshot_for_scripts(0.0);
        assert_eq!(snap.active_notes[0].alpha, 0.25, "{ext}");
        assert_eq!(snap.hud_pos, [15.0, -12.0], "{ext}");
    }
}

#[test]
fn set_note_alpha_is_clamped_and_reset_on_seek() {
    let mut state = state_with_player_note();
    let mut playlist = PlayStatePlaylist::default();
    state.apply_state_script_command(
        &ScriptCommand::ModifyNote {
            id: 7,
            time_ms: None,
            dir: None,
            length_ms: None,
            kind: None,
            scoreable: None,
            alpha: Some(3.0),
        },
        &mut playlist,
    );
    assert_eq!(state.player_strumline.notes[0].script_alpha, 1.0);
    state.apply_state_script_command(
        &ScriptCommand::ModifyNote {
            id: 7,
            time_ms: None,
            dir: None,
            length_ms: None,
            kind: None,
            scoreable: None,
            alpha: Some(0.2),
        },
        &mut playlist,
    );
    assert_eq!(state.player_strumline.notes[0].script_alpha, 0.2);
    state.player_strumline.seek_to(0.0);
    assert_eq!(state.player_strumline.notes[0].script_alpha, 1.0);
}

#[test]
fn countdown_skip_during_loading_waits_for_the_load_to_finish() {
    let mut state = PlayState::new(PlayStateParams::default());
    let mut playlist = PlayStatePlaylist::default();
    state.enter_loading_phase();
    let skip = ScriptCommand::ControlCountdown {
        action: "skip".into(),
    };
    state.apply_state_script_command(&skip, &mut playlist);
    // Still loading: the load pipeline hides the loading screen when it leaves this phase.
    assert_eq!(state.phase, crate::play::types::PlayPhase::Loading);
    assert!(state.skip_countdown);

    state.start_countdown();
    assert_eq!(state.phase, crate::play::types::PlayPhase::Playing);
    assert!(!state.is_in_countdown);
    // Like Psych's skipCountdown, the receptors show at once instead of fading in.
    assert!(
        state
            .player_strumline
            .receptors
            .iter()
            .all(|r| r.alpha == 1.0 && r.fade_tween.is_none())
    );

    // A new load forgets the request.
    state.enter_loading_phase();
    assert!(!state.skip_countdown);
    state.start_countdown();
    assert_eq!(state.phase, crate::play::types::PlayPhase::Countdown);
}

#[test]
fn qt_port_apis_queue_their_commands_in_rhai_and_lua() {
    use crate::scripting::ScriptValue;
    use crate::ui::menu_shared::MenuReturnScreen;

    let rhai = r##"
fn on_create() {
    add_note(1000, 5, 0, "multi", #{ cg5Sing: 1 });
    char_attach_pose("dad", "lip", 1, 2, 0);
    char_attach_pose("dad", "lip", 1, 2, 0, 1.06);
    char_attach_pose("dad", "lip", 1, 2, 0, 2, 0.5);
    play_snd("intro", "gameplay/intro", 1, false, 1, 1500);
    set_hud_element_alpha("healthBar", 0.25);
    log(`${hud_element_alpha("health_bar")}`);
    set_hud_element_alpha("iconP2", 0, 0.5, "quadOut");
    set_pause_music_suffix("-qt");
    add_pause_credit("Arrangement: CheeseWithCake");
    set_text_spans("kade", [["Score: 0", "#ffffff"], [" | Misses: 1", "#ff0000"]]);
    log(get_text("kade"));
    vibrate(0.1, 0.5);
    popup("dodged");
    exit_song("freeplay");
}
"##;
    let lua = r##"
function on_create()
    add_note(1000, 5, 0, "multi", { cg5Sing = 1 })
    char_attach_pose("dad", "lip", 1, 2, 0)
    char_attach_pose("dad", "lip", 1, 2, 0, 1.06)
    char_attach_pose("dad", "lip", 1, 2, 0, 2, 0.5)
    play_snd("intro", "gameplay/intro", 1, false, 1, 1500)
    set_hud_element_alpha("healthBar", 0.25)
    log(tostring(hud_element_alpha("health_bar")))
    set_hud_element_alpha("iconP2", 0, 0.5, "quadOut")
    set_pause_music_suffix("-qt")
    add_pause_credit("Arrangement: CheeseWithCake")
    set_text_spans("kade", { { "Score: 0", "#ffffff" }, { " | Misses: 1", "#ff0000" } })
    log(get_text("kade"))
    vibrate(0.1, 0.5)
    popup("dodged")
    exit_song("freeplay")
end
"##;
    for (ext, code) in [("rhai", rhai), ("lua", lua)] {
        let cmds = run_create(ext, code, ScriptStateSnapshot::default());
        assert_eq!(logged(&cmds), ["0.25", "Score: 0 | Misses: 1"], "{ext}");

        let params = cmds.iter().find_map(|c| match c {
            ScriptCommand::AddNote { params, dir: 5, .. } => Some(params.clone()),
            _ => None,
        });
        assert_eq!(
            params.and_then(|p| p.get("cg5Sing").cloned()),
            Some(ScriptValue::Int(1)),
            "{ext}"
        );
        let scales: Vec<_> = cmds
            .iter()
            .filter_map(|c| match c {
                ScriptCommand::SetCharAttachPose { scale, .. } => Some(*scale),
                _ => None,
            })
            .collect();
        assert_eq!(
            scales,
            [None, Some([1.06, 1.06]), Some([2.0, 0.5])],
            "{ext}"
        );
        assert!(cmds.iter().any(|c| matches!(
            c,
            ScriptCommand::PlaySound { start_ms, .. } if *start_ms == 1500.0
        )));
        assert!(cmds.iter().any(|c| matches!(
            c,
            ScriptCommand::SetHudElementAlpha { element: HudElement::IconOpponent, alpha, duration_s, ease }
                if *alpha == 0.0 && *duration_s == 0.5 && ease == "quadOut"
        )));
        assert!(cmds.iter().any(|c| matches!(
            c,
            ScriptCommand::SetPauseMusicSuffix(Some(s)) if s == "-qt"
        )));
        assert!(cmds.iter().any(
            |c| matches!(c, ScriptCommand::AddPauseCredit(s) if s.starts_with("Arrangement"))
        ));
        let spans = cmds.iter().find_map(|c| match c {
            ScriptCommand::SetTextSpans { spans, .. } => Some(spans.clone()),
            _ => None,
        });
        assert_eq!(
            spans,
            Some(vec![
                ("Score: 0".to_string(), [1.0; 4]),
                (" | Misses: 1".to_string(), [1.0, 0.0, 0.0, 1.0]),
            ]),
            "{ext}"
        );
        assert!(cmds.iter().any(|c| matches!(
            c,
            ScriptCommand::Vibrate { duration_s, amplitude } if *duration_s == 0.1 && *amplitude == 0.5
        )));
        assert!(cmds.iter().any(|c| matches!(
            c,
            ScriptCommand::SpawnPopup { judgement, .. } if judgement == "dodged"
        )));
        assert!(
            cmds.iter()
                .any(|c| matches!(c, ScriptCommand::ExitSong(MenuReturnScreen::FreeplaySelect)))
        );
    }
}

#[test]
fn qt_port_apis_reject_bad_arguments() {
    for code in [
        r#"fn on_create() { set_hud_element_alpha("popups", 0.5); }"#,
        r#"fn on_create() { exit_song("options"); }"#,
        r#"fn on_create() { set_text_spans("t", "plain"); }"#,
        r#"fn on_create() { add_note(0, 0, 0, "", 5); }"#,
    ] {
        let (dir, mods) = temp_registry("rt-api-bad");
        let mut host = ScriptHost::with_registry(mods.clone());
        host.load_source("rhai", ScriptSource::inline("bad.rhai", "demo-bad", code))
            .unwrap();
        let mut store = ModStore::with_root(&dir);
        let mut ctx = host.make_context(ScriptStateSnapshot::default(), &mods, &mut store);
        let mut ev = ScriptEvent::new(HookKind::Create);
        host.dispatch(&HookKind::Create, &mut ev, &mut ctx);
        assert!(!host.runtime_errors.is_empty(), "{code}");
        let _ = fs::remove_dir_all(&dir);
    }
}

#[test]
fn hud_element_alpha_fades_and_feeds_the_snapshot() {
    use crate::utils::easing::EaseKind;

    let mut state = PlayState::new(PlayStateParams::default());
    let mut playlist = PlayStatePlaylist::default();
    state.apply_state_script_command(
        &ScriptCommand::SetHudElementAlpha {
            element: HudElement::ScoreText,
            alpha: 0.0,
            duration_s: 1.0,
            ease: "linear".to_string(),
        },
        &mut playlist,
    );
    state.hud_element_alpha.update(0.5);
    let half = state.hud_element_alpha.get(HudElement::ScoreText).unwrap();
    assert!((half - 0.5).abs() < 1e-4, "{half}");
    state.hud_element_alpha.update(1.0);
    assert_eq!(
        state.hud_element_alpha.get(HudElement::ScoreText),
        Some(0.0)
    );
    // The popups keep their own switch.
    assert!(
        !state
            .hud_element_alpha
            .set(HudElement::Popups, 0.0, 0.0, EaseKind::Linear)
    );
    // Survives a retry, like the visibility flags.
    state.reset_song();
    assert_eq!(state.snapshot_for_scripts(0.0).hud_element_alpha[2], 0.0);
}

#[test]
fn pause_credits_and_music_suffix_come_from_scripts() {
    let mut state = PlayState::new(PlayStateParams::default());
    let mut playlist = PlayStatePlaylist::default();
    for cmd in [
        ScriptCommand::SetPauseMusicSuffix(Some("-qt".to_string())),
        ScriptCommand::AddPauseCredit("Arrangement: CheeseWithCake".to_string()),
        ScriptCommand::AddPauseCredit("Arrangement: CheeseWithCake".to_string()),
    ] {
        assert!(state.apply_state_script_command(&cmd, &mut playlist));
    }
    assert_eq!(state.pause_music_suffix.as_deref(), Some("-qt"));
    assert_eq!(state.pause_credits, ["Arrangement: CheeseWithCake"]);
}

#[test]
fn script_vibration_follows_the_haptics_preference() {
    use crate::core::input::gamepad::{RumbleRequest, script_rumble_strength};
    use crate::core::preferences::HapticsMode;

    let req = RumbleRequest {
        duration_s: 0.1,
        amplitude: 0.5,
    };
    assert_eq!(
        script_rumble_strength(HapticsMode::All, 1.0, req),
        Some(0.5)
    );
    assert_eq!(
        script_rumble_strength(HapticsMode::All, 4.0, req),
        Some(1.0)
    );
    assert_eq!(
        script_rumble_strength(HapticsMode::NotesOnly, 1.0, req),
        None
    );
    assert_eq!(script_rumble_strength(HapticsMode::None, 1.0, req), None);
    assert_eq!(script_rumble_strength(HapticsMode::All, 0.0, req), None);
}

#[test]
fn progress_apis_read_the_save_in_rhai_and_lua() {
    use std::sync::Arc;

    use crate::core::save::{GameSave, ScoreRecord};
    use crate::play::hud::judgement::Tallies;

    let mut save = GameSave::default();
    let clear = |score| ScoreRecord::new(score, &Tallies::default(), None);
    save.record_song("blissful", "hard", clear(900));
    save.record_song("blissful", "pico-easy", clear(10));
    save.record_level("QTWeek", "normal", clear(5));
    let scores = Arc::new(save.scores().clone());

    let rhai = r##"
fn on_create() {
    log(`${song_beaten("blissful")}`);
    log(`${song_beaten("blissful", "easy")}`);
    log(`${song_beaten("blissful", ["easy"], "pico")}`);
    log(`${song_beaten("blissful", (), "pico")}`);
    log(`${level_beaten("QTWeek")}`);
    log(`${level_beaten("QTWeek", ["hard"])}`);
    let d = date();
    log(`${d.month >= 1 && d.month <= 12 && d.day >= 1 && d.weekday < 7 && d.year > 2000}`);
    load_song("blissful-2021", (), (), "legacy");
}
"##;
    let lua = r##"
function on_create()
    log(tostring(song_beaten("blissful")))
    log(tostring(song_beaten("blissful", "easy")))
    log(tostring(song_beaten("blissful", { "easy" }, "pico")))
    log(tostring(song_beaten("blissful", nil, "pico")))
    log(tostring(level_beaten("QTWeek")))
    log(tostring(level_beaten("QTWeek", { "hard" })))
    local d = date()
    log(tostring(d.month >= 1 and d.month <= 12 and d.day >= 1 and d.weekday < 7 and d.year > 2000))
    load_song("blissful-2021", nil, nil, "legacy")
end
"##;
    for (ext, code) in [("rhai", rhai), ("lua", lua)] {
        let (dir, mods) = temp_registry(&format!("progress-{ext}"));
        let mut host = ScriptHost::with_registry(mods.clone());
        host.set_save_scores(Arc::clone(&scores));
        host.load_source(
            ext,
            ScriptSource::inline(format!("api.{ext}"), format!("demo-{ext}"), code),
        )
        .unwrap();
        let mut store = ModStore::with_root(&dir);
        let mut ctx = host.make_context(ScriptStateSnapshot::default(), &mods, &mut store);
        let mut ev = ScriptEvent::new(HookKind::Create);
        host.dispatch(&HookKind::Create, &mut ev, &mut ctx);
        assert!(
            host.runtime_errors.is_empty(),
            "{ext}: {:?}",
            host.runtime_errors
        );
        let ctx = host.finalize_context(ctx, &mut store);
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(
            logged(&ctx.commands),
            ["true", "false", "true", "true", "true", "false", "true"],
            "{ext}"
        );
        assert!(
            ctx.commands.iter().any(|c| matches!(
                c,
                ScriptCommand::LoadSong {
                    song_id,
                    difficulty: None,
                    variation: None,
                    instrumental: Some(inst),
                } if song_id == "blissful-2021" && inst == "legacy"
            )),
            "{ext}"
        );
    }
}

#[test]
fn progress_apis_reject_bad_arguments() {
    for code in [
        r#"fn on_create() { song_beaten("a", 3); }"#,
        r#"fn on_create() { level_beaten("a", [1]); }"#,
    ] {
        let (dir, mods) = temp_registry("progress-bad");
        let mut host = ScriptHost::with_registry(mods.clone());
        host.load_source("rhai", ScriptSource::inline("bad.rhai", "demo-bad", code))
            .unwrap();
        let mut store = ModStore::with_root(&dir);
        let mut ctx = host.make_context(ScriptStateSnapshot::default(), &mods, &mut store);
        let mut ev = ScriptEvent::new(HookKind::Create);
        host.dispatch(&HookKind::Create, &mut ev, &mut ctx);
        let _ = host.finalize_context(ctx, &mut store);
        let _ = fs::remove_dir_all(&dir);
        assert!(!host.runtime_errors.is_empty(), "{code}");
    }
}

#[test]
fn mod_key_preferences_feed_key_checks_in_rhai_and_lua() {
    let rhai = r##"
fn on_create() {
    let keys = mod_pref_key("dodge", "Dodge", "Dodge the saw", ["space"]);
    log(`${keys[0]}|${keys[1]}`);
    log(`${key_hit(mod_pref("dodge"))}`);
    log(`${key_down(mod_pref("dodge"))}`);
    log(`${key_hit(["D", ""])}`);
    log(`${key_hit("Space")}`);
    log(`${key_hit([])}`);
}
"##;
    let lua = r##"
function on_create()
    local keys = mod_pref_key("dodge", "Dodge", "Dodge the saw", { "space" })
    log(keys[1] .. "|" .. keys[2])
    log(tostring(key_hit(mod_pref("dodge"))))
    log(tostring(key_down(mod_pref("dodge"))))
    log(tostring(key_hit({ "D", "" })))
    log(tostring(key_hit("Space")))
    log(tostring(key_hit({})))
end
"##;
    for (ext, code) in [("rhai", rhai), ("lua", lua)] {
        let snapshot = ScriptStateSnapshot {
            keys_hit: vec!["Space".to_string()],
            ..ScriptStateSnapshot::default()
        };
        let cmds = run_create(ext, code, snapshot);
        assert_eq!(
            logged(&cmds),
            ["Space|", "true", "false", "false", "true", "false"],
            "{ext}"
        );
    }
}

#[test]
fn mod_key_preferences_reject_a_default_that_is_not_key_names() {
    for (ext, code) in [
        (
            "rhai",
            "fn on_create() { mod_pref_key(\"dodge\", \"Dodge\", \"\", 32); }",
        ),
        (
            "lua",
            "function on_create() mod_pref_key(\"dodge\", \"Dodge\", \"\", 32) end",
        ),
    ] {
        let (dir, mods) = temp_registry(&format!("mod-key-bad-{ext}"));
        let mut host = ScriptHost::with_registry(mods.clone());
        host.load_source(
            ext,
            ScriptSource::inline(format!("api.{ext}"), format!("demo-{ext}"), code),
        )
        .unwrap();
        let mut store = ModStore::with_root(&dir);
        let mut ctx = host.make_context(ScriptStateSnapshot::default(), &mods, &mut store);
        let mut ev = ScriptEvent::new(HookKind::Create);
        host.dispatch(&HookKind::Create, &mut ev, &mut ctx);
        let _ = host.finalize_context(ctx, &mut store);
        let _ = fs::remove_dir_all(&dir);
        assert!(
            host.runtime_errors.iter().any(|e| e.contains("key name")),
            "{ext}: {:?}",
            host.runtime_errors
        );
    }
}

#[test]
fn mod_enum_preferences_take_named_choices_in_rhai_and_lua() {
    use crate::core::preferences::{ModPrefKind, UserPreferences};

    let rhai = r##"
fn on_create() {
    let lang = mod_pref_enum("lang", "Language", "", [#{ id: "english", name: "English" }, #{ id: "spanish", name: "Spanish" }], "english");
    log(lang);
    mod_pref_register("saw", #{ type: "enum", options: ["default", #{ id: "disabled", name: "Off" }], default_value: "default" });
}
"##;
    let lua = r##"
function on_create()
    local lang = mod_pref_enum("lang", "Language", "", { { id = "english", name = "English" }, { id = "spanish", name = "Spanish" } }, "english")
    log(lang)
    mod_pref_register("saw", { type = "enum", options = { "default", { id = "disabled", name = "Off" } }, default_value = "default" })
end
"##;
    for (ext, code) in [("rhai", rhai), ("lua", lua)] {
        let (dir, mods) = temp_registry(&format!("mod-enum-{ext}"));
        let prefs = UserPreferences::in_memory();
        let mut host = ScriptHost::with_registry_and_preferences(mods.clone(), prefs.clone());
        host.load_source(
            ext,
            ScriptSource::inline(format!("api.{ext}"), format!("demo-{ext}"), code),
        )
        .unwrap();
        let mut store = ModStore::with_root(&dir);
        let mut ctx = host.make_context(ScriptStateSnapshot::default(), &mods, &mut store);
        let mut ev = ScriptEvent::new(HookKind::Create);
        host.dispatch(&HookKind::Create, &mut ev, &mut ctx);
        let ctx = host.finalize_context(ctx, &mut store);
        let _ = fs::remove_dir_all(&dir);
        assert!(
            host.runtime_errors.is_empty(),
            "{ext}: {:?}",
            host.runtime_errors
        );
        assert_eq!(logged(&ctx.commands), ["english"], "{ext}");
        let kinds: Vec<ModPrefKind> = prefs.mod_pref_defs().into_iter().map(|d| d.kind).collect();
        assert_eq!(
            kinds,
            [
                ModPrefKind::Enum {
                    options: vec!["english".into(), "spanish".into()],
                    labels: vec!["English".into(), "Spanish".into()],
                },
                ModPrefKind::Enum {
                    options: vec!["default".into(), "disabled".into()],
                    labels: vec![String::new(), "Off".into()],
                },
            ],
            "{ext}"
        );
    }
}
