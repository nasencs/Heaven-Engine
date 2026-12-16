use crate::animations::{AnimationController, SparrowAtlas};
use crate::mods::ModRegistry;
use crate::utils::ecs::set_atlas_index;
use bevy::camera::visibility::RenderLayers;
use bevy::ecs::query::QueryFilter;
use bevy::prelude::*;
use heaven_app::resolve_assets_dir;
use std::collections::HashMap;
use std::path::PathBuf;

use crate::utils::alphabet::*;

#[test]
fn measure_width_sums_ascii_letters_and_spaces() {
    let mut glyphs = HashMap::new();
    for ch in ['F', 'R', 'I', 'D', 'A', 'Y'] {
        glyphs.insert(
            ch.to_string(),
            GlyphAnimData {
                frames: vec![0],
                width: 50.0,
                height: 67.0,
            },
        );
    }
    let font = AtlasFontData {
        texture: Handle::default(),
        layout: Handle::default(),
        max_height: 67.0,
        case_allowed: CaseAllowed::Upper,
        glyphs,
    };
    assert_eq!(font.measure_width("Friday"), 300.0);
    assert_eq!(font.measure_width("Fry Day"), 300.0 + SPACE_ADVANCE_PX);
}
