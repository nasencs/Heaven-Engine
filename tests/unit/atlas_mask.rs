use crate::core::render::animations::animate_atlas::{
    AnimateAtlas, AnimateElement, AnimateLayerType, AnimateSpriteEntry, AnimateTimelineFrame,
    AnimateTimelineLayer, BakedSheetImage,
};
use crate::core::render::animations::atlas_composite::{
    CompositePiece, collect_single_layer_frame_pieces, collect_single_layer_tick_pieces,
    mul_affine, upright_size,
};
use bevy::asset::RenderAssetUsages;
use bevy::image::{CompressedImageFormats, Image, ImageSampler, ImageType};
use bevy::render::render_resource::TextureFormat;
use std::collections::HashMap;
use std::fs;
use std::path::Path;

use crate::core::render::animations::atlas_mask::*;

#[test]
fn clipped_layer_masks_out_pixels_outside_clipper_and_skips_empty_masker() {
    let mut sheet = vec![0u8; 8 * 8 * 4];
    // Mask sprite (4x4 white at (0,0), with half transparent right half)
    for y in 0..4 {
        for x in 0..4 {
            let off = ((y * 8 + x) * 4) as usize;
            sheet[off] = 255;
            sheet[off + 1] = 255;
            sheet[off + 2] = 255;
            sheet[off + 3] = if x < 2 { 255 } else { 0 };
        }
    }
    // Source sprite (4x4 red at (4,0))
    for y in 0..4 {
        for x in 4..8 {
            let off = ((y * 8 + x) * 4) as usize;
            sheet[off] = 220;
            sheet[off + 1] = 30;
            sheet[off + 2] = 40;
            sheet[off + 3] = 255;
        }
    }
    let sheets = vec![LoadedSheetPixels {
        width: 8,
        height: 8,
        rgba: sheet,
    }];
    let mut atlas = AnimateAtlas {
        name: "test".to_string(),
        framerate: 24.0,
        main_symbol: "main".to_string(),
        stage_matrix: None,
        spritemap_count: 1,
        sprites: vec![
            AnimateSpriteEntry {
                name: "mask".to_string(),
                x: 0,
                y: 0,
                w: 4,
                h: 4,
                rotated: false,
                spritemap_idx: 0,
            },
            AnimateSpriteEntry {
                name: "fg".to_string(),
                x: 4,
                y: 0,
                w: 4,
                h: 4,
                rotated: false,
                spritemap_idx: 0,
            },
        ],
        sprite_lookup: HashMap::from([("mask".to_string(), 0), ("fg".to_string(), 1)]),
        main_layers: vec![
            AnimateTimelineLayer {
                name: "MaskLayer".to_string(),
                visible: false,
                layer_type: AnimateLayerType::Clipper,
                clipped_by: None,
                frames: vec![
                    AnimateTimelineFrame {
                        index: 0,
                        duration: 1,
                        name: None,
                        color: [1.0; 4],
                        elements: vec![AnimateElement {
                            symbol_name: None,
                            sprite_name: Some("mask".to_string()),
                            bitmap_fallback: None,
                            matrix: [1.0, 0.0, 0.0, 1.0, 10.0, 10.0],
                            first_frame: 0,
                            last_frame: -1,
                            loop_mode: "LP".to_string(),
                            movie_clip: false,
                            color: [1.0; 4],
                            filters: None,
                        }],
                    },
                    AnimateTimelineFrame {
                        index: 1,
                        duration: 1,
                        name: None,
                        color: [1.0; 4],
                        elements: Vec::new(),
                    },
                ],
            },
            AnimateTimelineLayer {
                name: "BodyLayer".to_string(),
                visible: true,
                layer_type: AnimateLayerType::Clipped,
                clipped_by: Some("MaskLayer".to_string()),
                frames: vec![AnimateTimelineFrame {
                    index: 0,
                    duration: 2,
                    name: Some("anim".to_string()),
                    color: [1.0; 4],
                    elements: vec![AnimateElement {
                        symbol_name: None,
                        sprite_name: Some("fg".to_string()),
                        bitmap_fallback: None,
                        matrix: [1.0, 0.0, 0.0, 1.0, 10.0, 10.0],
                        first_frame: 0,
                        last_frame: -1,
                        loop_mode: "LP".to_string(),
                        movie_clip: false,
                        color: [1.0; 4],
                        filters: None,
                    }],
                }],
            },
        ],
        symbols: HashMap::new(),
        baked_sheets: Vec::new(),
    };

    let mut packer = ShelfPacker::new();
    let mut dedup = HashMap::new();
    let mut seq = 0usize;
    let mut main = std::mem::take(&mut atlas.main_layers);
    bake_timeline_list(
        &mut atlas,
        &sheets,
        &mut main,
        &mut packer,
        &mut dedup,
        1,
        &mut seq,
    );
    atlas.main_layers = main;
    atlas.baked_sheets = packer.finish();

    // Tick 0 must be baked and masked to left 2px (mask x < 2); tick 1 stays unmasked (`fg`).
    assert_eq!(atlas.main_layers[1].frames.len(), 2);
    assert_eq!(atlas.baked_sheets.len(), 1);
    let baked_name = atlas.main_layers[1].frames[0].elements[0]
        .sprite_name
        .as_deref()
        .expect("baked sprite name");
    let entry = &atlas.sprites[atlas.sprite_lookup[baked_name]];
    let baked = &atlas.baked_sheets[0];
    let ox = entry.x + (10 - (atlas.main_layers[1].frames[0].elements[0].matrix[4] as i32)) as u32;
    let oy = entry.y + (10 - (atlas.main_layers[1].frames[0].elements[0].matrix[5] as i32)) as u32;
    let inside_a = baked.rgba[((oy * baked.width + ox) * 4 + 3) as usize];
    let outside_a = baked.rgba[((oy * baked.width + ox + 3) * 4 + 3) as usize];
    assert!(inside_a > 200);
    assert_eq!(outside_a, 0);
    assert_eq!(
        atlas.main_layers[1].frames[1].elements[0]
            .sprite_name
            .as_deref(),
        Some("fg")
    );
}
