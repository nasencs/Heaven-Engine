//! Settings registry: categories, key/alias resolution, get/set round-trips, stepping, and the
//! Options screen model built from it.

use std::collections::BTreeSet;

use serde_json::json;

use crate::core::preferences::registry::{
    DeviceCapabilities, PlatformClass, SettingApply, SettingCategory, SettingKind,
    SettingVisibility, normalize_key,
};
use crate::core::preferences::{
    CORE_PREFERENCE_KEYS, DeviceCapabilitiesPlugin, ModPrefDef, ModPrefKind, PreferencesData,
    TextureQuality, UserPreferences, canonical_core_key, setting_def,
};
use crate::ui::AppScene;
use crate::ui::main_menu::{OptionsAction, build_options_items, build_options_items_for_caps};

fn all_defs() -> Vec<&'static crate::core::preferences::registry::SettingDef> {
    SettingCategory::ALL
        .iter()
        .flat_map(|c| c.settings())
        .collect()
}

#[test]
fn every_core_key_belongs_to_exactly_one_category() {
    let defs = all_defs();
    assert_eq!(defs.len(), CORE_PREFERENCE_KEYS.len());
    let mut seen = BTreeSet::new();
    for key in CORE_PREFERENCE_KEYS {
        let owners: Vec<_> = SettingCategory::ALL
            .iter()
            .filter(|c| c.settings().any(|d| d.key == *key))
            .collect();
        assert_eq!(owners.len(), 1, "{key} must be in exactly one category");
        assert_ne!(*owners[0], SettingCategory::Mods, "{key} is a core setting");
        assert!(seen.insert(*key), "duplicate key {key}");
    }
}

#[test]
fn registry_covers_the_full_preferences_schema() {
    let expected = [
        "framerate",
        "unlockedFramerate",
        "vsyncMode",
        "naughtyness",
        "downscroll",
        "middlescroll",
        "flashingLights",
        "zoomCamera",
        "subtitles",
        "debugDisplay",
        "debugDisplayBGOpacity",
        "hapticsMode",
        "hapticsIntensityMultiplier",
        "autoPause",
        "autoFullscreen",
        "globalOffset",
        "audioVisualOffset",
        "audioBufferMs",
        "compensateOutputLatency",
        "strumlineBackgroundOpacity",
        "enabledDiscordRPC",
        "shouldHideMouse",
        "fancyPreview",
        "previewOnSave",
        "ghostTap",
        "noteSplashes",
        "lazerScoring",
        "noShaders",
        "textureQuality",
        "scoreHudMode",
        "freeplayMenu",
        "noteKeybinds",
    ];
    let have: BTreeSet<&str> = CORE_PREFERENCE_KEYS.iter().copied().collect();
    let want: BTreeSet<&str> = expected.into_iter().collect();
    assert_eq!(have, want);
}

#[test]
fn every_key_round_trips_through_get_and_set() {
    let mut data = PreferencesData::default();
    for def in all_defs() {
        let current = data.get_field(def.key).expect("registered key has a value");
        assert_eq!(current, def.default_value(), "{} default", def.key);
        let stored = data
            .set_field(def.key, &current)
            .expect("own value is valid");
        assert_eq!(stored, current, "{} set(get()) must be identity", def.key);
        assert_eq!(data.get_field(def.key), Some(current));

        // A stepped value is valid, stored verbatim and read back.
        if let Some(next) = def.step_value(&stored, 1) {
            let stored_next = data
                .set_field(def.key, &next)
                .expect("stepped value is valid");
            assert_eq!(data.get_field(def.key), Some(stored_next.clone()));
            if !matches!(def.kind, SettingKind::Float { .. }) {
                assert_eq!(stored_next, next, "{} step", def.key);
            }
        }
    }
    assert_eq!(
        PreferencesData::default().set_field("notAKey", &json!(1)),
        Err("unknown preference key 'notAKey'".to_string())
    );
}

#[test]
fn choice_options_match_stored_formats_and_enum_order() {
    let mut data = PreferencesData::default();
    for def in all_defs() {
        let SettingKind::Choice { options } = def.kind else {
            continue;
        };
        for opt in options {
            let stored = data.set_field(def.key, &opt.value.to_json()).unwrap();
            assert_eq!(
                stored,
                opt.value.to_json(),
                "{} option is canonical",
                def.key
            );
        }
    }
    // Stepping order equals the enums' own next() order.
    let vsync = setting_def("vsyncMode").unwrap();
    assert_eq!(vsync.step_value(&json!("On"), 1), Some(json!("Adaptive")));
    assert_eq!(vsync.step_value(&json!("Off"), -1), Some(json!("Adaptive")));
    let hud = setting_def("scoreHudMode").unwrap();
    assert_eq!(hud.step_value(&json!("detailed"), 1), Some(json!("vslice")));
}

#[test]
fn numeric_steps_match_previous_options_menu() {
    let fps = setting_def("framerate").unwrap();
    assert_eq!(fps.step_value(&json!(60), 1), Some(json!(65)));
    assert_eq!(fps.step_value(&json!(30), -1), Some(json!(30)));
    assert_eq!(fps.step_value(&json!(500), 1), Some(json!(500)));
    let opacity = setting_def("strumlineBackgroundOpacity").unwrap();
    assert_eq!(opacity.step_value(&json!(95), 1), Some(json!(100)));
    assert_eq!(opacity.format_value(&json!(40)), "40%");
    let offset = setting_def("globalOffset").unwrap();
    assert_eq!(offset.step_value(&json!(-500), -1), Some(json!(-500)));
    assert_eq!(offset.format_value(&json!(-15)), "-15 ms");
    let haptics = setting_def("hapticsIntensityMultiplier").unwrap();
    assert_eq!(haptics.step_value(&json!(1.0), 1), Some(json!(1.1)));
    assert_eq!(haptics.step_value(&json!(0.1), -1), Some(json!(0.1)));
    assert_eq!(haptics.format_value(&json!(1.0)), "1.0x");
    let shaders = setting_def("noShaders").unwrap();
    assert_eq!(shaders.format_value(&json!(false)), "ON");
    assert_eq!(shaders.format_value(&json!(true)), "OFF");
    assert_eq!(shaders.step_value(&json!(false), -1), Some(json!(true)));
    assert_eq!(
        setting_def("noteKeybinds")
            .unwrap()
            .step_value(&json!([]), 1),
        None
    );

    let prefs = UserPreferences::in_memory();
    assert_eq!(prefs.step_saved("framerate", 1), Ok(json!(65)));
    assert_eq!(prefs.snapshot().framerate, 65);
    assert!(prefs.step_saved("noteKeybinds", 1).is_err());
    assert!(prefs.step_saved("nope", 1).is_err());
}

#[test]
fn aliases_still_resolve() {
    let cases = [
        ("fps", "framerate"),
        ("unlock_fps", "unlockedFramerate"),
        ("vsync", "vsyncMode"),
        ("naughtiness", "naughtyness"),
        ("flashing", "flashingLights"),
        ("camera_zooms", "zoomCamera"),
        ("lyrics", "subtitles"),
        ("debug_display", "debugDisplay"),
        ("debug_display_bg_opacity", "debugDisplayBGOpacity"),
        ("haptics", "hapticsMode"),
        ("haptics_intensity", "hapticsIntensityMultiplier"),
        ("pause on unfocus", "autoPause"),
        ("launch-in-fullscreen", "autoFullscreen"),
        ("audio_offset", "globalOffset"),
        ("audio_visual_offset", "audioVisualOffset"),
        ("strumline_bg_opacity", "strumlineBackgroundOpacity"),
        ("discord_rpc", "enabledDiscordRPC"),
        ("screenshot.shouldHideMouse", "shouldHideMouse"),
        ("hide_mouse", "shouldHideMouse"),
        ("screenshot.fancyPreview", "fancyPreview"),
        ("screenshot.previewOnSave", "previewOnSave"),
        ("ghost_tapping", "ghostTap"),
        ("osu_lazer_scoring", "lazerScoring"),
        ("lazer", "lazerScoring"),
        ("no_shaders", "noShaders"),
        ("texture_compression", "textureQuality"),
        ("texture_quality", "textureQuality"),
        ("score_info", "scoreHudMode"),
        ("freeplay_view", "freeplayMenu"),
        ("score_display", "scoreHudMode"),
        ("keybinds", "noteKeybinds"),
        ("controls", "noteKeybinds"),
        ("  FRAMERATE  ", "framerate"),
    ];
    for (alias, canon) in cases {
        assert_eq!(canonical_core_key(alias), Some(canon), "alias {alias}");
    }
    for key in CORE_PREFERENCE_KEYS {
        assert_eq!(canonical_core_key(key), Some(*key));
    }
    for bad in ["", "   ", "_", "unknown", "screenshot"] {
        assert_eq!(canonical_core_key(bad), None, "{bad:?}");
    }
    // Aliases are stored normalized and never collide across settings.
    let mut seen = BTreeSet::new();
    for def in all_defs() {
        assert!(seen.insert(normalize_key(def.key)), "{}", def.key);
        for alias in def.aliases {
            assert_eq!(normalize_key(alias), *alias, "alias {alias} not normalized");
            assert!(seen.insert((*alias).to_string()), "alias {alias} collides");
        }
    }
}

#[test]
fn texture_quality_parses_steps_and_lives_under_performance() {
    assert_eq!(
        TextureQuality::parse("compressed"),
        Some(TextureQuality::Compressed)
    );
    assert_eq!(TextureQuality::parse(" LOW "), Some(TextureQuality::Low));
    assert_eq!(TextureQuality::parse("high"), Some(TextureQuality::High));
    assert_eq!(TextureQuality::parse("ultra"), None);
    assert_eq!(TextureQuality::High.next(), TextureQuality::Compressed);
    assert_eq!(TextureQuality::Low.next(), TextureQuality::High);
    assert_eq!(TextureQuality::High.prev(), TextureQuality::Low);

    let def = setting_def("textureQuality").unwrap();
    assert_eq!(def.category, SettingCategory::Performance);
    assert_eq!(def.apply, SettingApply::NextLoad);
    assert_eq!(def.default_value(), json!("High"));
    let mut cur = def.default_value();
    let mut visited = Vec::new();
    for _ in 0..3 {
        cur = def.step_value(&cur, 1).unwrap();
        visited.push(cur.clone());
    }
    assert_eq!(
        visited,
        vec![json!("Compressed"), json!("Low"), json!("High")]
    );

    let prefs = UserPreferences::in_memory();
    assert_eq!(prefs.step_saved("textureQuality", -1), Ok(json!("Low")));
    assert_eq!(prefs.snapshot().texture_quality, TextureQuality::Low);
    assert_eq!(
        prefs.set_override("texture_quality", json!("bc")),
        Ok(json!("Compressed"))
    );
    assert!(
        prefs
            .set_override("textureQuality", json!("ultra"))
            .is_err()
    );
}

#[test]
fn options_screen_model_lists_every_setting() {
    let prefs = UserPreferences::in_memory();
    prefs.register_mod_pref(ModPrefDef {
        mod_id: "cool-mod".to_string(),
        key: "speed".to_string(),
        label: "Speed".to_string(),
        description: String::new(),
        kind: ModPrefKind::Bool,
        default_value: json!(false),
    });
    let items = build_options_items(&AppScene::default(), Some(&prefs));

    let default_caps = DeviceCapabilities::default();
    for key in CORE_PREFERENCE_KEYS {
        let def = setting_def(key).unwrap();
        let present = if *key == "noteKeybinds" {
            (0..4).all(|lane| {
                items
                    .iter()
                    .any(|i| i.action == OptionsAction::KeybindLane(lane))
            })
        } else {
            items
                .iter()
                .any(|i| i.action == OptionsAction::Setting(key))
        };
        if def.is_visible(default_caps) {
            assert!(present, "{key} missing from the Options screen");
        } else {
            assert!(
                !present,
                "{key} should be hidden for {default_caps:?} in the Options screen"
            );
        }
    }
    for action in [
        OptionsAction::ResetKeybinds,
        OptionsAction::SessionBotplay,
        OptionsAction::SessionPractice,
        OptionsAction::ModPref {
            mod_id: "cool-mod".into(),
            key: "speed".into(),
        },
    ] {
        assert!(items.iter().any(|i| i.action == action), "{action:?}");
    }

    // Rows are grouped: each category appears as one contiguous block, in ALL order.
    let mut order: Vec<SettingCategory> = Vec::new();
    for item in &items {
        if order.last() != Some(&item.category) {
            assert!(!order.contains(&item.category), "{:?} split", item.category);
            order.push(item.category);
        }
    }
    let expected: Vec<_> = SettingCategory::ALL
        .into_iter()
        .filter(|c| order.contains(c))
        .collect();
    assert_eq!(order, expected);
    assert_eq!(order.last(), Some(&SettingCategory::Mods));

    // Values render from the registry; session overrides keep the " *" marker.
    let shaders = items
        .iter()
        .find(|i| i.action == OptionsAction::Setting("noShaders"))
        .unwrap();
    assert_eq!(
        (shaders.label.as_str(), shaders.value.as_str()),
        ("Shaders", "ON")
    );
    prefs.set_override("fps", json!(120)).unwrap();
    let items = build_options_items(&AppScene::default(), Some(&prefs));
    let fps = items
        .iter()
        .find(|i| i.action == OptionsAction::Setting("framerate"))
        .unwrap();
    assert_eq!(fps.value, "120 *");
    let tq = items
        .iter()
        .find(|i| i.action == OptionsAction::Setting("textureQuality"))
        .unwrap();
    assert_eq!(tq.category, SettingCategory::Performance);
    assert_eq!(tq.value, "High");
    assert!(tq.description.contains("4x less video memory"));
}

#[test]
fn options_model_without_preferences_still_lists_session_rows() {
    let items = build_options_items(&AppScene::default(), None);
    assert!(
        items
            .iter()
            .any(|i| i.action == OptionsAction::SessionBotplay)
    );
    assert!(
        items
            .iter()
            .all(|i| !matches!(i.action, OptionsAction::ModPref { .. }))
    );
}

#[test]
fn capability_visibility_adapts_to_connected_gamepad_mouse_and_keyboard() {
    let prefs = UserPreferences::in_memory();
    let scene = AppScene::default();
    let has = |items: &[crate::ui::main_menu::OptionsItem], key: &'static str| {
        items
            .iter()
            .any(|i| i.action == OptionsAction::Setting(key))
    };
    let has_keybinds = |items: &[crate::ui::main_menu::OptionsItem]| {
        (0..4).all(|lane| {
            items
                .iter()
                .any(|i| i.action == OptionsAction::KeybindLane(lane))
        }) && items
            .iter()
            .any(|i| i.action == OptionsAction::ResetKeybinds)
    };
    let has_controller_setup = |items: &[crate::ui::main_menu::OptionsItem]| {
        items
            .iter()
            .any(|i| i.action == OptionsAction::ControllerSetup)
    };

    // 1. Desktop without controller: haptics hidden; mouse/keyboard/window/Discord shown.
    let desktop_plain = DeviceCapabilities::for_platform(PlatformClass::Desktop);
    let items = build_options_items_for_caps(&scene, Some(&prefs), desktop_plain);
    assert!(!has(&items, "hapticsMode"));
    assert!(!has(&items, "hapticsIntensityMultiplier"));
    assert!(has(&items, "shouldHideMouse"));
    assert!(has(&items, "autoFullscreen"));
    assert!(has(&items, "enabledDiscordRPC"));
    assert!(has_keybinds(&items));
    assert!(has_controller_setup(&items));

    // 2. Desktop WITH a controller plugged in: haptics appear because gamepads rumble.
    let desktop_gamepad = DeviceCapabilities {
        has_gamepad: true,
        ..desktop_plain
    };
    let items = build_options_items_for_caps(&scene, Some(&prefs), desktop_gamepad);
    assert_eq!(
        setting_def("hapticsMode").unwrap().visibility,
        SettingVisibility::RequiresHaptics
    );
    assert!(has(&items, "hapticsMode"));
    assert!(has(&items, "hapticsIntensityMultiplier"));

    // 3. Mobile touch-only: haptics and Controller Setup shown; mouse/keyboard/fullscreen/Discord hidden.
    let mobile_touch = DeviceCapabilities::for_platform(PlatformClass::Mobile);
    let items = build_options_items_for_caps(&scene, Some(&prefs), mobile_touch);
    assert!(has(&items, "hapticsMode"));
    assert!(has(&items, "hapticsIntensityMultiplier"));
    assert!(has_controller_setup(&items));
    assert!(!has(&items, "shouldHideMouse"));
    assert!(!has_keybinds(&items));
    assert!(!has(&items, "autoFullscreen"));
    assert!(!has(&items, "enabledDiscordRPC"));

    // 4. Mobile WITH external mouse connected: `shouldHideMouse` becomes visible.
    let mobile_mouse = DeviceCapabilities {
        has_mouse: true,
        ..mobile_touch
    };
    let items = build_options_items_for_caps(&scene, Some(&prefs), mobile_mouse);
    assert!(has(&items, "shouldHideMouse"));
    assert!(!has_keybinds(&items));
    assert!(!has(&items, "autoFullscreen"));

    // 5. Mobile WITH physical keyboard connected: note keybinds + reset become visible.
    let mobile_keyboard = DeviceCapabilities {
        has_keyboard: true,
        ..mobile_touch
    };
    let items = build_options_items_for_caps(&scene, Some(&prefs), mobile_keyboard);
    assert!(has_keybinds(&items));
    assert!(!has(&items, "shouldHideMouse"));
    assert!(!has(&items, "autoFullscreen"));

    // 6. Mobile desktop-mode (Samsung DeX / ChromeOS: mouse + keyboard): fullscreen also appears,
    //    while Discord RPC stays desktop-only.
    let mobile_dex = DeviceCapabilities {
        has_mouse: true,
        has_keyboard: true,
        ..mobile_touch
    };
    let items = build_options_items_for_caps(&scene, Some(&prefs), mobile_dex);
    assert!(has(&items, "shouldHideMouse"));
    assert!(has_keybinds(&items));
    assert!(has(&items, "autoFullscreen"));
    assert!(!has(&items, "enabledDiscordRPC"));

    // Schema and scripting access remain intact on every platform.
    for key in [
        "hapticsMode",
        "hapticsIntensityMultiplier",
        "shouldHideMouse",
        "autoFullscreen",
        "enabledDiscordRPC",
    ] {
        assert!(prefs.get(key).is_some(), "{key} missing from prefs schema");
    }
}

#[test]
fn device_capabilities_plugin_detects_gamepad_mouse_and_physical_keyboard_live() {
    use bevy::input::ButtonState;
    use bevy::input::gamepad::Gamepad;
    use bevy::input::keyboard::{Key, KeyboardInput};
    use bevy::input::mouse::{MouseButtonInput, MouseMotion, MouseWheel};
    use bevy::prelude::*;

    let mut app = App::new();
    app.add_message::<MouseMotion>()
        .add_message::<MouseButtonInput>()
        .add_message::<MouseWheel>()
        .add_message::<KeyboardInput>()
        .add_plugins(DeviceCapabilitiesPlugin);

    // Simulate a mobile start (no mouse, no keyboard, no gamepad).
    app.insert_resource(DeviceCapabilities::for_platform(PlatformClass::Mobile));
    app.update();
    let caps = *app.world().resource::<DeviceCapabilities>();
    assert!(!caps.has_gamepad && !caps.has_mouse && !caps.has_keyboard);

    // Connecting a gamepad flips `has_gamepad` on; disconnecting flips it back off.
    let pad_entity = app.world_mut().spawn(Gamepad::default()).id();
    app.update();
    assert!(app.world().resource::<DeviceCapabilities>().has_gamepad);
    app.world_mut().despawn(pad_entity);
    app.update();
    assert!(!app.world().resource::<DeviceCapabilities>().has_gamepad);

    // System Back button on Android does NOT mark a physical keyboard as connected.
    let dummy_window = app.world_mut().spawn_empty().id();
    app.world_mut().write_message(KeyboardInput {
        key_code: KeyCode::BrowserBack,
        logical_key: Key::GoBack,
        state: ButtonState::Pressed,
        text: None,
        repeat: false,
        window: dummy_window,
    });
    app.update();
    assert!(!app.world().resource::<DeviceCapabilities>().has_keyboard);

    // Pressing a real physical key flips `has_keyboard` on.
    app.world_mut().write_message(KeyboardInput {
        key_code: KeyCode::KeyA,
        logical_key: Key::Character("a".into()),
        state: ButtonState::Pressed,
        text: None,
        repeat: false,
        window: dummy_window,
    });
    app.update();
    assert!(app.world().resource::<DeviceCapabilities>().has_keyboard);

    // Moving a mouse flips `has_mouse` on.
    app.world_mut()
        .write_message(MouseMotion { delta: Vec2::X });
    app.update();
    assert!(app.world().resource::<DeviceCapabilities>().has_mouse);
}

#[test]
fn lyric_styling_is_left_to_mods_not_preferences() {
    for key in [
        "subtitleTemplate",
        "subtitleHighlight",
        "subtitleIdlePreset",
        "lyricsstyle",
        "lyricsfill",
        "lyricsgap",
    ] {
        assert!(setting_def(key).is_none(), "{key} should not be a setting");
    }
    let subtitles = setting_def("subtitles").expect("the subtitles toggle stays");
    assert_eq!(subtitles.category, SettingCategory::Subtitles);
    assert_eq!(SettingCategory::Subtitles.label(), "Subtitles");
}
