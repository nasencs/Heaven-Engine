use crate::core::render::animations::animate_atlas::{
    AnimateAtlas, AnimateTimelineLayer, layers_duration,
};
use crate::core::render::animations::base::BaseAnimationData;
use bevy::prelude::Color;
use std::collections::HashMap;

use crate::core::render::animations::atlas_composite::resolve_child_tick;

#[test]
fn single_frame_out_of_range_returns_none() {
    assert_eq!(resolve_child_tick("SF", 8, -1, 0, 2), None);
    assert_eq!(resolve_child_tick("singleframe", 2, -1, 5, 2), None);
    assert_eq!(resolve_child_tick("SF", 1, -1, 5, 2), Some(1));
    assert_eq!(resolve_child_tick("LP", 0, -1, 0, 0), None);
}

#[test]
fn loop_and_play_once_ticks_clamp_within_span() {
    assert_eq!(resolve_child_tick("PO", 1, -1, 10, 4), Some(3));
    assert_eq!(resolve_child_tick("LP", 1, 2, 3, 4), Some(2));
}

#[test]
fn a_loop_wraps_over_the_whole_symbol_from_its_first_frame() {
    // QT: Rewired's final dance loops a 20-frame left/right symbol from frame 12; it must
    // come back to the left half (frames 0-9) instead of looping 12-19 only.
    assert_eq!(resolve_child_tick("LP", 12, -1, 7, 20), Some(19));
    assert_eq!(resolve_child_tick("LP", 12, -1, 8, 20), Some(0));
    assert_eq!(resolve_child_tick("loop", 12, -1, 30, 20), Some(2));
}

#[test]
fn attached_piece_scales_about_the_attachment_centre() {
    use crate::core::render::animations::atlas_composite::{CompositePiece, build_attached_piece};

    let piece = CompositePiece {
        sprite_index: 0,
        spritemap_idx: 0,
        atlas_size: [10, 10],
        rotated: false,
        matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        color: [1.0; 4],
        attachment_idx: None,
    };
    let identity = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let build = |scale| {
        build_attached_piece(
            &piece,
            0,
            [0.0, 0.0],
            [10.0, 10.0],
            identity,
            [1.0; 4],
            [0.0, 0.0],
            0.0,
            scale,
            false,
            1.0,
        )
        .matrix
    };
    assert_eq!(build([1.0, 1.0]), identity);
    // Twice as big, still centred on the 10x10 attachment's centre (5, 5).
    assert_eq!(build([2.0, 2.0]), [2.0, 0.0, 0.0, 2.0, -5.0, -5.0]);
    assert_eq!(build([1.0, 0.5]), [1.0, 0.0, 0.0, 0.5, 0.0, 2.5]);
}

#[test]
fn a_clip_atlas_may_be_written_as_asset() {
    // QT: Rewired's multi-atlas Boyfriend names some clips' atlas with `asset`.
    let clip: BaseAnimationData = serde_json::from_str(
        r#"{"name": "dodge-0", "prefix": "dodge back", "asset": "shared:characters/BF/bf-qt"}"#,
    )
    .expect("clip parses");
    assert_eq!(
        clip.asset_path.as_deref(),
        Some("shared:characters/BF/bf-qt")
    );
    let clip: BaseAnimationData =
        serde_json::from_str(r#"{"name": "a", "assetPath": "x"}"#).expect("clip parses");
    assert_eq!(clip.asset_path.as_deref(), Some("x"));
}

#[test]
fn a_character_frame_label_must_exist_in_the_atlas() {
    use crate::core::render::animations::animate_atlas::AnimateAtlas;
    use crate::core::render::animations::atlas_composite::character_frame_label_missing;
    let atlas = AnimateAtlas::from_dir("assets/gameplay/characters/bf/boyfriend")
        .expect("load Boyfriend's atlas");
    let clip = |json: &str| serde_json::from_str::<BaseAnimationData>(json).expect("clip parses");
    assert!(!character_frame_label_missing(
        &atlas,
        &clip(r#"{"name": "idle", "prefix": "Idle"}"#)
    ));
    // V-Slice adds no animation for a missing label, even when a symbol has that name.
    assert!(character_frame_label_missing(
        &atlas,
        &clip(r#"{"name": "idle", "prefix": "BF idle dance"}"#)
    ));
    assert!(!character_frame_label_missing(
        &atlas,
        &clip(r#"{"name": "idle", "prefix": "BF idle dance", "animType": "symbol"}"#)
    ));
}

#[test]
fn an_index_past_the_timeline_draws_nothing() {
    use crate::core::render::animations::atlas_composite::build_composite_clip;
    let atlas = AnimateAtlas::from_dir("assets/gameplay/characters/bf/boyfriend")
        .expect("load Boyfriend's atlas");
    let indices: HashMap<String, usize> = atlas
        .sprites
        .iter()
        .enumerate()
        .map(|(i, s)| (s.name.clone(), i))
        .collect();
    let clip = |json: &str| serde_json::from_str::<BaseAnimationData>(json).expect("clip parses");
    // flixel-animate keeps the frame and draws nothing, so the clip lasts as long.
    let built = build_composite_clip(
        &atlas,
        &indices,
        &clip(r#"{"name": "idle", "prefix": "Idle", "frameIndices": [0, 100000]}"#),
    )
    .expect("one index is in the timeline");
    assert_eq!(built.frames.len(), 2);
    assert!(!built.frames[0].is_empty());
    assert!(built.frames[1].is_empty());
    assert!(
        build_composite_clip(
            &atlas,
            &indices,
            &clip(r#"{"name": "idle", "prefix": "Idle", "frameIndices": [100000]}"#),
        )
        .is_none()
    );
}
