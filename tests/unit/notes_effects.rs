use crate::animations::AnimationController;
use crate::play::notes::data::NoteDirection;
use crate::play::notes::effects::blend_alpha::convert_screen_image_to_alpha;
use crate::play::notes::render::{AnimClipFrames, NoteskinAssets};
use crate::play::notes::strum::HoldCoverCmd;
use crate::play::scene::PlayState;
use crate::play::shaders::defs::FunkinBlendMode;
use crate::utils::ecs::{set_atlas_index, set_sprite_color, set_transform_full, set_visibility};
use bevy::prelude::*;
use std::collections::HashSet;
use std::f32::consts::FRAC_PI_2;

use crate::animations::SparrowAtlas;
use crate::play::notes::effects::blend_alpha::screen_pixel_to_alpha;
use crate::play::notes::effects::effects::*;
use crate::play::notes::skin::NoteStyle;

#[test]
fn pixel_noteskin_splashes_and_hold_covers_are_aligned() {
    let style = NoteStyle::load("pixel").expect("pixel noteskin should load");
    assert_eq!(style.splash_blend_mode, FunkinBlendMode::Screen);
    assert!((style.splash_fps - 33.0).abs() <= 0.01);
    assert!((style.splash_offset[0] - 0.0).abs() <= 0.01);
    assert!((style.splash_offset[1] - (-3.5)).abs() <= 0.01);

    for dir_cfg in &style.hold_cover_dirs {
        assert_eq!(dir_cfg.start_anim, "loop0000");
        assert_eq!(dir_cfg.hold_anim, "loop");
        assert_eq!(dir_cfg.end_anim, "explode");
    }

    let hc_xml = SparrowAtlas::from_file(style.disk_xml(&style.hold_cover_dirs[0].path))
        .expect("pixel-note-hold-cover.xml should parse");
    let loop0 = hc_xml
        .frames
        .iter()
        .find(|f| f.name == "loop0000")
        .expect("loop0000 frame must exist");
    let f_off = loop0.trim_center_offset();
    // Inside the 36x32 trimmed tile, wave pixels sit at (-1.5, -3.0) from tile center;
    // combining style.hold_cover_offset + f_off should keep the wave centered on lane_x
    // and directly over the sustain clip edge at lane_y.
    let wave_dx = (style.hold_cover_offset[0] + f_off[0] - 1.5) * style.hold_cover_scale;
    let wave_dy = (-style.hold_cover_offset[1] + f_off[1] - 3.0) * style.hold_cover_scale;
    assert!(
        wave_dx.abs() <= 2.0,
        "expected pixel wave centered horizontally, got dx={wave_dx}"
    );
    assert!(
        (0.0..=6.0).contains(&wave_dy),
        "expected pixel wave over sustain cut edge, got dy={wave_dy}"
    );

    let mut dark_fringe = [8u8, 8, 8, 255];
    screen_pixel_to_alpha(&mut dark_fringe, true);
    assert!(
        dark_fringe[3] <= 2,
        "near-black screen pixel should become almost transparent, got alpha={}",
        dark_fringe[3]
    );

    let mut bright = [246u8, 255, 230, 255];
    screen_pixel_to_alpha(&mut bright, true);
    assert_eq!(bright, [246, 255, 230, 255]);
}
