use serde_json::json;

use crate::play::types::PlayStateParams;

use crate::play::camera::events::{load_song_events, parse_raw_song_event};
use crate::play::scene::PlayState;
use crate::play::types::SongEventData;
use crate::scripting::ScriptCommand;
use std::path::Path;

#[test]
fn set_health_icon_maps_native_char_indices_and_scale() {
    let mut state = PlayState::new(PlayStateParams::default());
    let ev_dad = parse_raw_song_event(
        1000.0,
        "SetHealthIcon".to_string(),
        json!({ "char": 1, "id": "tankman-bloody", "scale": 1.25 }),
    );
    state.apply_due_song_event(&ev_dad);

    assert_eq!(state.pending_event_commands.len(), 2);
    assert!(matches!(
        &state.pending_event_commands[0],
        ScriptCommand::SetIcon { side, char_id } if side == "dad" && char_id == "tankman-bloody"
    ));
    assert!(matches!(
        &state.pending_event_commands[1],
        ScriptCommand::SetIconScale { side, scale }
            if side == "dad" && (*scale - 1.25).abs() < 1e-5
    ));

    state.pending_event_commands.clear();
    let ev_bf = parse_raw_song_event(
        2000.0,
        "SetHealthIcon".to_string(),
        json!({ "char": 0, "charId": "pico" }),
    );
    state.apply_due_song_event(&ev_bf);
    assert!(matches!(
        state.pending_event_commands.as_slice(),
        [ScriptCommand::SetIcon { side, char_id }] if side == "bf" && char_id == "pico"
    ));

    state.pending_event_commands.clear();
    let ev_str = parse_raw_song_event(
        3000.0,
        "SetHealthIcon".to_string(),
        json!({ "char": "gf", "icon": "nene" }),
    );
    state.apply_due_song_event(&ev_str);
    assert!(matches!(
        state.pending_event_commands.as_slice(),
        [ScriptCommand::SetIcon { side, char_id }] if side == "gf" && char_id == "nene"
    ));
}

#[test]
fn parses_vslice_and_mania_scroll_velocity_events() {
    let ev = parse_raw_song_event(
        43438.5,
        "ScrollVelocity".to_string(),
        json!({
            "duration": 1.52,
            "ease": "sine",
            "easeDir": "In",
            "startVelocity": 1.0,
            "strumline": "player",
            "useStart": true,
            "velocity": -1.5,
            "jump": 250.0
        }),
    );
    assert_eq!(ev.kind, "ScrollVelocity");
    assert_eq!(ev.scroll_velocity, Some(-1.5));
    assert_eq!(ev.start_velocity, Some(1.0));
    assert_eq!(ev.jump_ms, Some(250.0));
    assert!(ev.use_start);
    assert_eq!(ev.duration_steps, Some(1.52));
    assert_eq!(ev.strumline_target, "player");

    let events = load_song_events(
        Path::new("assets/gameplay/songs/monster/chart/events.json"),
        "hard",
    );
    let sv_events: Vec<&SongEventData> = events
        .iter()
        .filter(|e| e.kind == "ScrollVelocity")
        .collect();
    assert!(!sv_events.is_empty());
    assert!(sv_events.iter().any(|e| e.scroll_velocity == Some(0.0)));
    assert!(sv_events.iter().any(|e| e.scroll_velocity == Some(1.3)));
}
