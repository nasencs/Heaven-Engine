use crate::core::preferences::{ModPrefDef, ModPrefKind, UserPreferences};
use serde_json::json;
use std::fs;

#[test]
fn session_override_does_not_mutate_saved_or_disk() {
    let dir = std::env::temp_dir().join(format!("heaven_prefs_test_{}", std::process::id()));
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("preferences.json");
    let _ = fs::remove_file(&path);

    let prefs = UserPreferences::load_from_path(&path);
    assert_eq!(prefs.get("downscroll"), Some(json!(false)));

    // Apply session-only override.
    prefs.set_override("downscroll", json!(true)).unwrap();
    assert_eq!(prefs.get("downscroll"), Some(json!(true)));
    assert_eq!(prefs.get_saved("downscroll"), Some(json!(false)));
    assert!(prefs.is_overridden("downscroll"));

    // Persist an unrelated setting; disk file must keep downscroll=false.
    prefs.set_saved("zoom_camera", json!(false)).unwrap();
    let reloaded = UserPreferences::load_from_path(&path);
    assert_eq!(reloaded.get("downscroll"), Some(json!(false)));
    assert_eq!(reloaded.get("zoomCamera"), Some(json!(false)));

    // Clearing override restores saved value.
    assert!(prefs.clear_override("downscroll"));
    assert_eq!(prefs.get("downscroll"), Some(json!(false)));
    assert!(!prefs.is_overridden("downscroll"));

    let _ = fs::remove_file(&path);
    let _ = fs::remove_dir(&dir);
}

#[test]
fn accepts_vslice_camelcase_and_snake_case_with_clamping() {
    let prefs = UserPreferences::in_memory();
    assert_eq!(
        prefs.set_override("framerate", json!(9999)).unwrap(),
        json!(500)
    );
    assert_eq!(prefs.set_override("fps", json!(5)).unwrap(), json!(30));
    assert_eq!(
        prefs
            .set_override("debug_display", json!("simple"))
            .unwrap(),
        json!("Simple")
    );
    assert_eq!(prefs.get("debugDisplay"), Some(json!("Simple")));
    assert_eq!(
        prefs
            .set_override("strumlineBackgroundOpacity", json!(150))
            .unwrap(),
        json!(100)
    );
    assert_eq!(
        prefs
            .set_override("screenshot.shouldHideMouse", json!(false))
            .unwrap(),
        json!(false)
    );
    assert_eq!(prefs.get("shouldHideMouse"), Some(json!(false)));
}

#[test]
fn mod_custom_preferences_support_defaults_overrides_and_stepping() {
    let prefs = UserPreferences::in_memory();
    prefs.register_mod_pref(ModPrefDef {
        mod_id: "cool-mod".to_string(),
        key: "difficulty_mult".to_string(),
        label: "Difficulty Mult".to_string(),
        description: "Custom multiplier".to_string(),
        kind: ModPrefKind::Int {
            min: 1,
            max: 5,
            step: 1,
        },
        default_value: json!(2),
    });

    assert_eq!(
        prefs.get_mod_pref("cool-mod", "difficulty_mult"),
        Some(json!(2))
    );
    assert_eq!(
        prefs.set_mod_pref_override("cool-mod", "difficulty_mult", json!(99)),
        json!(5)
    );
    assert!(prefs.is_mod_pref_overridden("cool-mod", "difficulty_mult"));
    assert_eq!(
        prefs.get_mod_pref_saved("cool-mod", "difficulty_mult"),
        Some(json!(2))
    );

    assert!(prefs.clear_mod_pref_override("cool-mod", "difficulty_mult"));
    prefs.step_mod_pref("cool-mod", "difficulty_mult", 1);
    assert_eq!(
        prefs.get_mod_pref("cool-mod", "difficulty_mult"),
        Some(json!(3))
    );
}

#[test]
fn lazer_scoring_preference_defaults_false_and_supports_aliases() {
    let prefs = UserPreferences::in_memory();
    assert!(!prefs.snapshot().lazer_scoring);
    assert_eq!(prefs.get("lazerScoring"), Some(json!(false)));

    assert_eq!(
        prefs.set_override("lazer_scoring", json!(true)).unwrap(),
        json!(true)
    );
    assert!(prefs.snapshot().lazer_scoring);
    assert_eq!(prefs.get("lazerScoring"), Some(json!(true)));

    assert_eq!(
        prefs
            .set_override("osu_lazer_scoring", json!(false))
            .unwrap(),
        json!(false)
    );
    assert!(!prefs.snapshot().lazer_scoring);
}

#[test]
fn pause_on_unfocus_defaults_off_and_keeps_a_saved_choice() {
    let prefs = UserPreferences::in_memory();
    assert!(!prefs.snapshot().auto_pause);
    assert_eq!(prefs.get("autoPause"), Some(json!(false)));

    assert_eq!(
        prefs.set_override("pauseOnUnfocus", json!(true)).unwrap(),
        json!(true)
    );
    assert!(prefs.snapshot().auto_pause);
}

#[test]
fn vslice_preferences_json_round_trips_with_unknown_fields() {
    let raw = r#"{
        "version": "2.1.1",
        "framerate": 144,
        "unlockedFramerate": false,
        "vsyncMode": "Adaptive",
        "naughtyness": false,
        "downscroll": true,
        "flashingLights": false,
        "zoomCamera": true,
        "subtitles": true,
        "debugDisplay": "Simple",
        "debugDisplayBGOpacity": 40,
        "hapticsMode": "Notes Only",
        "hapticsIntensityMultiplier": 1.5,
        "autoPause": false,
        "autoFullscreen": true,
        "globalOffset": -25,
        "audioVisualOffset": 10,
        "strumlineBackgroundOpacity": 30,
        "enabledDiscordRPC": false,
        "screenshot": {
            "shouldHideMouse": false,
            "fancyPreview": true,
            "previewOnSave": false
        },
        "textureQuality": "Compressed",
        "noteKeybinds": [["KeyD", "ArrowLeft"], ["KeyF"], ["KeyJ"], ["KeyK", "ArrowRight"]],
        "modOptions": { "cool-mod": { "speed": 3 } },
        "unknownFutureField": { "nested": [1, 2, 3] },
        "legacyFlag": "keep me"
    }"#;
    let dir = std::env::temp_dir().join(format!("heaven_prefs_rt_{}", std::process::id()));
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("preferences.json");
    fs::write(&path, raw).unwrap();

    let prefs = UserPreferences::load_from_path(&path);
    let snap = prefs.snapshot();
    assert_eq!(snap.framerate, 144);
    assert_eq!(
        snap.vsync_mode,
        crate::core::preferences::VSyncMode::Adaptive
    );
    assert_eq!(
        snap.texture_quality,
        crate::core::preferences::TextureQuality::Compressed
    );
    assert_eq!(prefs.get("hapticsMode"), Some(json!("Notes Only")));
    assert_eq!(prefs.get("screenshot.previewOnSave"), Some(json!(false)));
    assert_eq!(prefs.get_mod_pref("cool-mod", "speed"), Some(json!(3)));

    // Saving through the registry rewrites the file; every key and value keeps its wire format
    // and unknown fields survive.
    prefs.set_saved("downscroll", json!(false)).unwrap();
    let written: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    let mut expected: serde_json::Value = serde_json::from_str(raw).unwrap();
    expected["downscroll"] = json!(false);
    for (key, want) in expected.as_object().unwrap() {
        assert_eq!(written.get(key), Some(want), "key {key}");
    }
    assert_eq!(written["version"], json!("2.1.1"));
    // Keys absent from the input are written with their defaults, under the same names.
    for key in ["ghostTap", "lazerScoring", "noShaders", "scoreHudMode"] {
        assert!(written.get(key).is_some(), "missing {key}");
    }

    let reloaded = UserPreferences::load_from_path(&path);
    assert_eq!(reloaded.saved_snapshot(), prefs.saved_snapshot());

    let _ = fs::remove_file(&path);
    let _ = fs::remove_dir(&dir);
}

#[test]
fn load_from_path_creates_default_file_when_missing_and_preserves_corrupt_file() {
    let dir = std::env::temp_dir().join(format!("heaven_prefs_create_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let nested_path = dir.join("nested").join("preferences.json");

    // Missing file: parent dirs and default JSON file are created automatically.
    let prefs = UserPreferences::load_from_path(&nested_path);
    assert!(nested_path.is_file(), "preferences.json should be created");
    let raw = fs::read_to_string(&nested_path).unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(parsed["version"], json!("2.1.1"));
    assert_eq!(parsed["framerate"], json!(prefs.snapshot().framerate));

    // Existing corrupt file: falls back to defaults in memory without overwriting the user's file.
    let corrupt_path = dir.join("corrupt.json");
    fs::write(&corrupt_path, "{ not valid json").unwrap();
    let corrupt_prefs = UserPreferences::load_from_path(&corrupt_path);
    assert_eq!(corrupt_prefs.snapshot().framerate, 60);
    assert_eq!(
        fs::read_to_string(&corrupt_path).unwrap(),
        "{ not valid json"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn audio_buffer_and_latency_compensation_preferences() {
    let prefs = UserPreferences::in_memory();
    let snap = prefs.snapshot();
    assert_eq!(snap.audio_buffer_ms, 0, "the system chooses by default");
    assert!(
        snap.compensate_output_latency,
        "compensation is on by default"
    );

    for ms in [5, 10, 20, 0] {
        assert_eq!(
            prefs.set_override("audioBufferMs", json!(ms)).unwrap(),
            json!(ms)
        );
        assert_eq!(prefs.snapshot().audio_buffer_ms, ms);
    }
    assert!(prefs.set_override("audio_buffer", json!(7)).is_err());
    assert_eq!(
        prefs.snapshot().audio_buffer_ms,
        0,
        "a refused value changes nothing"
    );

    prefs
        .set_override("compensateOutputLatency", json!(false))
        .unwrap();
    assert!(!prefs.snapshot().compensate_output_latency);

    // A hand-edited file with an unknown buffer falls back to the default.
    let mut data: crate::core::preferences::PreferencesData =
        serde_json::from_value(json!({ "audioBufferMs": 13 })).unwrap();
    data.sanitize();
    assert_eq!(data.audio_buffer_ms, 0);
}

#[test]
fn mod_key_preferences_keep_two_slots_and_rebind_like_note_keys() {
    use bevy::prelude::KeyCode;

    let prefs = UserPreferences::in_memory();
    let def = |default_value| ModPrefDef {
        mod_id: "qt-rewired".to_string(),
        key: "dodge".to_string(),
        label: "Dodge".to_string(),
        description: String::new(),
        kind: ModPrefKind::Key,
        default_value,
    };
    // A single name, any case, becomes the primary slot under its canonical name.
    prefs.register_mod_pref(def(json!("space")));
    assert_eq!(
        prefs.get_mod_pref("qt-rewired", "dodge"),
        Some(json!(["Space", ""]))
    );
    assert!(prefs.is_mod_key_pref("qt-rewired", "dodge"));

    prefs.set_mod_pref_key("qt-rewired", "dodge", 1, Some(KeyCode::KeyD));
    assert_eq!(
        prefs.get_mod_pref_saved("qt-rewired", "dodge"),
        Some(json!(["Space", "D"]))
    );
    // Binding a key already in the other slot moves it.
    prefs.set_mod_pref_key("qt-rewired", "dodge", 0, Some(KeyCode::KeyD));
    assert_eq!(
        prefs.get_mod_pref("qt-rewired", "dodge"),
        Some(json!(["D", ""]))
    );
    prefs.set_mod_pref_key("qt-rewired", "dodge", 1, Some(KeyCode::ArrowUp));
    prefs.set_mod_pref_key("qt-rewired", "dodge", 1, None);
    assert_eq!(
        prefs.get_mod_pref("qt-rewired", "dodge"),
        Some(json!(["D", ""]))
    );
    // Steps leave a binding alone; slots past the alternate are ignored.
    prefs.step_mod_pref("qt-rewired", "dodge", 1);
    prefs.set_mod_pref_key("qt-rewired", "dodge", 2, Some(KeyCode::KeyQ));
    assert_eq!(
        prefs.get_mod_pref("qt-rewired", "dodge"),
        Some(json!(["D", ""]))
    );

    // Unknown names are unbound slots; values that are not names fall back to the default.
    let bound = def(json!(["Space", "NotAKey"]));
    assert_eq!(
        bound.sanitize_value(&json!(["q", "nope"])),
        json!(["Q", ""])
    );
    assert_eq!(bound.sanitize_value(&json!(32)), json!(["Space", ""]));
    assert_eq!(bound.format_display(&json!(["Space", ""])), "SPACE / ---");

    // Only key preferences are rebound.
    prefs.register_mod_pref(ModPrefDef {
        kind: ModPrefKind::String,
        key: "lang".to_string(),
        ..def(json!("english"))
    });
    prefs.set_mod_pref_key("qt-rewired", "lang", 0, Some(KeyCode::KeyQ));
    assert!(!prefs.is_mod_key_pref("qt-rewired", "lang"));
    assert_eq!(
        prefs.get_mod_pref("qt-rewired", "lang"),
        Some(json!("english"))
    );
}

#[test]
fn mod_enum_preferences_show_their_choice_names() {
    let def = ModPrefDef {
        mod_id: "qt-rewired".to_string(),
        key: "lang".to_string(),
        label: "Language".to_string(),
        description: String::new(),
        kind: ModPrefKind::Enum {
            options: vec!["english".into(), "spanish".into()],
            labels: vec!["English".into(), String::new()],
        },
        default_value: json!("english"),
    };
    assert_eq!(def.format_display(&json!("english")), "English");
    assert_eq!(def.format_display(&json!("ENGLISH")), "English");
    // A choice without a name shows its value.
    assert_eq!(def.format_display(&json!("spanish")), "spanish");
    // The stored value stays the id.
    assert_eq!(def.sanitize_value(&json!("English")), json!("english"));
}
