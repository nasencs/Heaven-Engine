use serde_json::json;

use crate::play::camera::events::parse_raw_song_event;
use crate::utils::conductor::Conductor;

use crate::play::notes::data::scroll_velocity::ScrollVelocityTimeline;

#[test]
fn mania_quaver_sv_handles_positive_zero_negative_and_teleports() {
    let conductor = Conductor::new(120.0); // 1 step = 125ms
    let events = vec![
        // 2.0x over [1000, 2000)
        parse_raw_song_event(
            1000.0,
            "ScrollVelocity".to_string(),
            json!({ "velocity": 2.0 }),
        ),
        // 0.0x freeze over [2000, 3000)
        parse_raw_song_event(
            2000.0,
            "ScrollVelocity".to_string(),
            json!({ "velocity": 0.0 }),
        ),
        // -1.5x reverse scroll over [3000, 4000)
        parse_raw_song_event(
            3000.0,
            "ScrollVelocity".to_string(),
            json!({ "velocity": -1.5 }),
        ),
        // Instant teleport +500ms and back to 1.0x at 4000ms
        parse_raw_song_event(
            4000.0,
            "ScrollVelocity".to_string(),
            json!({ "velocity": 1.0, "jump": 500.0 }),
        ),
    ];

    let sv = ScrollVelocityTimeline::from_events(&events, "player", &conductor)
        .expect("timeline should exist");

    // Before 1000ms: 1.0x.
    assert!((sv.scroll_position_at(500.0) - 500.0).abs() < 1e-6);
    assert!((sv.scroll_position_at(1000.0) - 1000.0).abs() < 1e-6);
    // Notes inside [1000, 2000] are 2x spaced even when viewed from t=500ms.
    assert!((sv.distance_ms(500.0, 1500.0) - (500.0 + 1000.0)).abs() < 1e-6);

    // Inside 0x freeze [2000, 3000]: scroll position stays at 3000.0.
    assert!((sv.scroll_position_at(2000.0) - 3000.0).abs() < 1e-6);
    assert!((sv.scroll_position_at(2750.0) - 3000.0).abs() < 1e-6);
    assert!((sv.distance_ms(2200.0, 3000.0)).abs() < 1e-6);

    // Inside -1.5x reverse [3000, 4000]: advancing song time increases distance (moves backward!).
    let d_start = sv.distance_ms(3000.0, 4200.0);
    let d_mid = sv.distance_ms(3500.0, 4200.0);
    assert!(d_mid > d_start);
    assert!((sv.scroll_position_at(3500.0) - 2250.0).abs() < 1e-6);

    // Just before 4000ms -> 1500.0; at 4000ms jump +500ms -> 2000.0.
    assert!((sv.scroll_position_at(3999.0) - 1501.5).abs() < 1e-6);
    assert!((sv.scroll_position_at(4000.0) - 2000.0).abs() < 1e-6);
    assert!((sv.scroll_position_at(4500.0) - 2500.0).abs() < 1e-6);
}

#[test]
fn vslice_eased_scroll_velocity_and_horizon_work() {
    let conductor = Conductor::new(120.0); // 1 step = 125ms
    let events = vec![
        // Linear ramp from 1.0 to 0.0 over 4 steps (500ms) -> average vel 0.5 -> +250ms scroll.
        parse_raw_song_event(
            1000.0,
            "ScrollVelocity".to_string(),
            json!({
                "strumline": "player",
                "startVelocity": 1.0,
                "useStart": true,
                "velocity": 0.0,
                "duration": 4.0,
                "ease": "linear",
                "easeDir": "In"
            }),
        ),
        parse_raw_song_event(
            3000.0,
            "ScrollVelocity".to_string(),
            json!({ "strumline": "player", "velocity": 1.0, "ease": "INSTANT", "duration": 1.0 }),
        ),
    ];

    let p_sv = ScrollVelocityTimeline::from_events(&events, "player", &conductor)
        .expect("player SV should build");
    assert!(ScrollVelocityTimeline::from_events(&events, "opponent", &conductor).is_none());

    assert!((p_sv.velocity_at(1250.0) - 0.5).abs() < 1e-6);
    assert!((p_sv.scroll_position_at(1500.0) - 1250.0).abs() < 1e-3);
    // Frozen from 1500 to 3000 -> stays at 1250.0, so horizon from t=900 extends past 3000ms.
    assert!((p_sv.scroll_position_at(2900.0) - 1250.0).abs() < 1e-3);
    assert!(p_sv.visible_horizon_ms(900.0, 1000.0) >= 3000.0);
}
