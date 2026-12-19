//! Secondary / picture-in-picture cameras (`play::camera::sub_camera`): logical 1280x720
//! viewports mapped to the window's physical pixels.

use bevy::math::UVec2;

use crate::play::camera::sub_camera::logical_to_physical_viewport;

#[test]
fn full_screen_maps_identically_at_720p() {
    let result = logical_to_physical_viewport([0.0, 0.0, 1280.0, 720.0], [1280, 720]);
    assert_eq!(result, Some((UVec2::new(0, 0), UVec2::new(1280, 720))));
}

#[test]
fn scales_to_1440p() {
    let result = logical_to_physical_viewport([640.0, 180.0, 320.0, 180.0], [2560, 1440]);
    assert_eq!(result, Some((UVec2::new(1280, 360), UVec2::new(640, 360))));
}

#[test]
fn clamps_partially_out_of_bounds_rect() {
    let result = logical_to_physical_viewport([-100.0, 500.0, 300.0, 400.0], [1280, 720]);
    assert_eq!(result, Some((UVec2::new(0, 500), UVec2::new(200, 220))));
}

#[test]
fn rejects_empty_or_offscreen_rects() {
    assert_eq!(
        logical_to_physical_viewport([0.0, 0.0, 0.0, 100.0], [1280, 720]),
        None
    );
    assert_eq!(
        logical_to_physical_viewport([0.0, 0.0, 100.0, -10.0], [1280, 720]),
        None
    );
    assert_eq!(
        logical_to_physical_viewport([1400.0, 0.0, 100.0, 100.0], [1280, 720]),
        None
    );
    assert_eq!(
        logical_to_physical_viewport([0.0, 0.0, 1280.0, 720.0], [0, 720]),
        None
    );
    // Script input is not trusted: NaN sizes must not produce a viewport.
    assert_eq!(
        logical_to_physical_viewport([0.0, 0.0, f32::NAN, 100.0], [1280, 720]),
        None
    );
}
