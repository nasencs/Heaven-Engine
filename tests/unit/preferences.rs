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
    for key in [
        "ghostTap",
        "lazerScoring",
        "noShaders",
        "subtitleTemplate",
        "subtitleHighlight",
        "subtitleIdlePreset",
        "scoreHudMode",
    ] {
        assert!(written.get(key).is_some(), "missing {key}");
    }

    let reloaded = UserPreferences::load_from_path(&path);
    assert_eq!(reloaded.saved_snapshot(), prefs.saved_snapshot());

    let _ = fs::remove_file(&path);
    let _ = fs::remove_dir(&dir);
}
