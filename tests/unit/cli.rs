use crate::utils::constants::{DEFAULT_DIFFICULTY, DEFAULT_VARIATION};
use bevy::prelude::KeyCode;
use heaven_app::RenderBackend;
use std::path::PathBuf;

use crate::cli::*;

#[test]
fn parses_compact_kb_flag() {
    let flags = LaunchFlags::parse(["--kb", "askl"]);
    assert_eq!(
        flags.keybinds,
        Some([KeyCode::KeyA, KeyCode::KeyS, KeyCode::KeyK, KeyCode::KeyL])
    );
}

#[test]
fn parses_inline_and_comma_kb_flags() {
    let flags = LaunchFlags::parse(["--kb:DFJK"]);
    assert_eq!(
        flags.keybinds,
        Some([KeyCode::KeyD, KeyCode::KeyF, KeyCode::KeyJ, KeyCode::KeyK])
    );

    let flags = LaunchFlags::parse(["--kb=lshift,z,slash,rshift"]);
    assert_eq!(
        flags.keybinds,
        Some([
            KeyCode::ShiftLeft,
            KeyCode::KeyZ,
            KeyCode::Slash,
            KeyCode::ShiftRight
        ])
    );

    let flags = LaunchFlags::parse(["--kb", "a,s,up,right"]);
    assert_eq!(
        flags.keybinds,
        Some([
            KeyCode::KeyA,
            KeyCode::KeyS,
            KeyCode::ArrowUp,
            KeyCode::ArrowRight
        ])
    );
}

#[test]
fn rejects_invalid_kb_flag() {
    assert!(parse_keybinds("asd").is_err());
    assert!(parse_keybinds("asdfg").is_err());
    assert!(parse_keybinds("a,s,unknown,l").is_err());
    let flags = LaunchFlags::parse(["--kb", "abc"]);
    assert_eq!(flags.keybinds, None);
}

#[test]
fn hot_reload_defaults_to_build_profile() {
    let flags = LaunchFlags::parse(Vec::<String>::new());
    assert_eq!(flags.hot_reload, None);
    assert_eq!(flags.hot_reload_enabled(), cfg!(debug_assertions));
}

#[test]
fn parses_hot_reload_flags() {
    let flags = LaunchFlags::parse(["--hot-reload"]);
    assert_eq!(flags.hot_reload, Some(true));
    assert!(flags.hot_reload_enabled());

    let flags = LaunchFlags::parse(["--no-hot-reload"]);
    assert_eq!(flags.hot_reload, Some(false));
    assert!(!flags.hot_reload_enabled());

    let flags = LaunchFlags::parse(["--hot-reload:off"]);
    assert_eq!(flags.hot_reload, Some(false));

    let flags = LaunchFlags::parse(["--hot-reload=1"]);
    assert_eq!(flags.hot_reload, Some(true));

    // The last flag wins.
    let flags = LaunchFlags::parse(["--no-hot-reload", "--hot-reload"]);
    assert_eq!(flags.hot_reload, Some(true));
}

#[test]
fn parses_skip_cutscenes_flag() {
    assert!(!LaunchFlags::parse(["--song:stress"]).skip_cutscenes);
    assert!(LaunchFlags::parse(["--skip-cutscenes"]).skip_cutscenes);
    assert!(LaunchFlags::parse(["--no-cutscenes"]).skip_cutscenes);
    assert!(!LaunchFlags::parse(["--skip-cutscenes:false"]).skip_cutscenes);
}
