use crate::mods::ModRegistry;
use crate::scripting::ScriptHost;
use crate::scripting::diagnostics::{
    SCRIPT_ERROR_HINT, ScriptErrorAction, ScriptErrorView, format_script_error_banner,
    format_script_error_log, step_script_error_view,
};
use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy::text::{LineBreak, TextLayout};

use crate::ui::script_errors::*;

#[test]
fn overlay_style_is_orange_mono_11() {
    assert_eq!(SCRIPT_ERROR_FONT_SIZE, 11.0);
    assert!(SCRIPT_ERROR_FONT_PATH.ends_with("Inconsolata Regular.ttf"));
    // Compile-time checks: the overlay colour is a constant.
    const {
        assert!(SCRIPT_ERROR_RGB[0] > 0.9);
        assert!(SCRIPT_ERROR_RGB[1] > 0.4 && SCRIPT_ERROR_RGB[1] < 0.7);
        assert!(SCRIPT_ERROR_RGB[2] < 0.05);
    }
    assert!(SCRIPT_ERROR_HINT.contains("Backspace"));
    assert!(SCRIPT_ERROR_HINT.contains("Shift+S"));
}

#[test]
fn the_error_panel_sits_below_the_performance_overlay() {
    // Hidden overlay: the panel keeps the corner.
    assert_eq!(script_error_panel_top(0.0), 16.0);
    // Shown overlay (Simple is shorter than Advanced): the panel follows its bottom edge.
    let simple = script_error_panel_top(40.0);
    let advanced = script_error_panel_top(80.0);
    assert!(simple > 40.0 && advanced > 80.0);
    assert_eq!(advanced - simple, 40.0);
}
