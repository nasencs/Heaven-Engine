use std::sync::Arc;

use serde_json::json;

use crate::play::camera::events::parse_raw_song_event;
use crate::play::notes::data::{NoteSprite, ScrollVelocityTimeline, SongNoteData};
use crate::play::notes::skin::NoteStyle;
use crate::play::notes::strum::Strumline;
use crate::utils::conductor::Conductor;

use crate::play::notes::render::sustain_trail::compute_sustain_geometry;

#[test]
fn sustain_geometry_scales_and_flips_under_variable_sv() {
    let conductor = Conductor::new(120.0);
    let style = NoteStyle::default();
    let mut strum = Strumline::new(true, 1.0, style.clone());
    let note = NoteSprite::from_data(SongNoteData {
        id: 1,
        time_ms: 1000.0,
        direction: 0,
        sustain_length_ms: 500.0,
        kind: None,
        low_priority: false,
        scoreable: true,
        params: None,
    })
    .expect("note sprite");

    // Baseline linear sustain height at 500ms & 1.0x scroll speed.
    let base_geom = compute_sustain_geometry(&note, &strum, &style, 500.0, 44.0);
    assert!(base_geom.visible);

    // 2.0x SV over [1000, 1500] doubles sustain visual height!
    let double_events = vec![parse_raw_song_event(
        1000.0,
        "ScrollVelocity".to_string(),
        json!({ "velocity": 2.0 }),
    )];
    strum.scroll_velocity =
        ScrollVelocityTimeline::from_events(&double_events, "player", &conductor).map(Arc::new);
    let double_geom = compute_sustain_geometry(&note, &strum, &style, 500.0, 44.0);
    assert!(double_geom.visible);
    assert!(double_geom.body_height_px > base_geom.body_height_px * 1.9);
    assert!(!double_geom.flip_y);

    // -1.0x negative SV over [1000, 1500] flips sustain direction cleanly!
    let rev_events = vec![parse_raw_song_event(
        1000.0,
        "ScrollVelocity".to_string(),
        json!({ "velocity": -1.0 }),
    )];
    strum.scroll_velocity =
        ScrollVelocityTimeline::from_events(&rev_events, "player", &conductor).map(Arc::new);
    let rev_geom = compute_sustain_geometry(&note, &strum, &style, 500.0, 44.0);
    assert!(rev_geom.visible);
    assert!(rev_geom.flip_y);
}
