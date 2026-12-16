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
