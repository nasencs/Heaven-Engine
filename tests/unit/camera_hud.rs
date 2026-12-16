use crate::play::scene::PlayState;
use crate::utils::constants::{SCREEN_HEIGHT, SCREEN_WIDTH};
use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;

use bevy::color::Alpha;

use crate::play::camera::hud::evaluate_overlay_color;

#[test]
fn fade_in_reveals_from_opaque_and_hides_when_complete() {
    let black = [0.0, 0.0, 0.0, 1.0];
    let start = evaluate_overlay_color(true, 2.0, 2.0, black, true, false)
        .expect("fade_in start should be visible");
    assert!((start.alpha() - 1.0).abs() < 1e-5);

    let mid = evaluate_overlay_color(true, 0.5, 2.0, black, true, false)
        .expect("fade_in midpoint should be visible");
    assert!((mid.alpha() - 0.25).abs() < 1e-5);

    assert!(evaluate_overlay_color(true, 0.0, 2.0, black, true, false).is_none());
}

#[test]
fn fade_out_builds_to_opaque_and_holds_color() {
    let black = [0.0, 0.0, 0.0, 1.0];
    let start = evaluate_overlay_color(true, 2.0, 2.0, black, false, true)
        .expect("fade_out start should be visible");
    assert!(start.alpha().abs() < 1e-5);

    let mid = evaluate_overlay_color(true, 0.5, 2.0, black, false, true)
        .expect("fade_out midpoint should be visible");
    assert!((mid.alpha() - 0.75).abs() < 1e-5);

    let held = evaluate_overlay_color(true, 0.0, 2.0, black, false, true)
        .expect("completed fade_out with hold=true should remain opaque");
    assert!((held.alpha() - 1.0).abs() < 1e-5);
}

#[test]
fn flash_decays_to_zero_and_hides() {
    let white = [1.0, 1.0, 1.0, 0.8];
    let start = evaluate_overlay_color(false, 1.0, 1.0, white, false, false)
        .expect("flash start should be visible");
    assert!((start.alpha() - 0.8).abs() < 1e-5);
    assert!(evaluate_overlay_color(false, 0.0, 1.0, white, false, false).is_none());
}
