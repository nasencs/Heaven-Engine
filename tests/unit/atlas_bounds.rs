//! `flixel_whole_bounds`: atlas bounds measured like flixel-animate, and the placement of
//! results-screen atlases scaled without `updateHitbox()`.

use std::collections::HashMap;

use crate::core::render::animations::animate_atlas::{
    AnimateAtlas, AnimateElement, AnimateLayerType, AnimateSpriteEntry, AnimateTimelineFrame,
    AnimateTimelineLayer,
};
use crate::core::render::animations::atlas_composite::{
    CompositePiece, FlxAnimateTransformParams, compose_flx_piece_bevy_affine, flixel_whole_bounds,
};
use crate::ui::results::character::unhitboxed_top_left;

fn sprite(at: [f32; 2]) -> AnimateElement {
    AnimateElement {
        symbol_name: None,
        sprite_name: Some("sq".to_string()),
        bitmap_fallback: None,
        matrix: [1.0, 0.0, 0.0, 1.0, at[0], at[1]],
        first_frame: 0,
        last_frame: -1,
        loop_mode: "LP".to_string(),
        movie_clip: false,
        color: [1.0; 4],
        filters: None,
    }
}

fn instance(symbol: &str, matrix: [f32; 6], movie_clip: bool) -> AnimateElement {
    AnimateElement {
        symbol_name: Some(symbol.to_string()),
        sprite_name: None,
        matrix,
        movie_clip,
        ..sprite([0.0, 0.0])
    }
}

fn frame(index: usize, elements: Vec<AnimateElement>) -> AnimateTimelineFrame {
    AnimateTimelineFrame {
        index,
        duration: 1,
        name: None,
        color: [1.0; 4],
        elements,
    }
}

fn layer(frames: Vec<AnimateTimelineFrame>) -> Vec<AnimateTimelineLayer> {
    vec![AnimateTimelineLayer {
        name: "L".to_string(),
        visible: true,
        layer_type: AnimateLayerType::Normal,
        clipped_by: None,
        frames,
    }]
}

/// A 10x10 sprite `sq`, the given symbols and main timeline.
fn atlas(
    main: Vec<AnimateTimelineFrame>,
    symbols: Vec<(&str, Vec<AnimateTimelineFrame>)>,
) -> AnimateAtlas {
    AnimateAtlas {
        name: "test".to_string(),
        framerate: 24.0,
        main_symbol: "main".to_string(),
        stage_matrix: None,
        spritemap_count: 1,
        sprites: vec![AnimateSpriteEntry {
            name: "sq".to_string(),
            x: 0,
            y: 0,
            w: 10,
            h: 10,
            rotated: false,
            spritemap_idx: 0,
        }],
        sprite_lookup: HashMap::from([("sq".to_string(), 0)]),
        main_layers: layer(main),
        symbols: symbols
            .into_iter()
            .map(|(name, frames)| (name.to_string(), layer(frames)))
            .collect(),
        baked_sheets: Vec::new(),
    }
}

fn close(got: ([f32; 2], [f32; 2]), want: ([f32; 2], [f32; 2])) -> bool {
    let a = [got.0[0], got.0[1], got.1[0], got.1[1]];
    let b = [want.0[0], want.0[1], want.1[0], want.1[1]];
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-3)
}

#[test]
fn a_rotated_symbol_counts_with_the_rotated_box_of_its_contents() {
    // Two squares on the symbol's diagonal: their box is 30x30, with empty corners.
    let pair = vec![frame(0, vec![sprite([0.0, 0.0]), sprite([20.0, 20.0])])];
    let r = std::f32::consts::FRAC_1_SQRT_2;
    let rotate_45 = [r, r, -r, r, 0.0, 0.0];
    let a = atlas(
        vec![frame(0, vec![instance("pair", rotate_45, false)])],
        vec![("pair", pair)],
    );
    // The whole 30x30 box rotated by 45 degrees: 42.43 wide, not the 14.14 of the squares.
    let side = 30.0 * std::f32::consts::SQRT_2;
    assert!(
        close(flixel_whole_bounds(&a), ([-side / 2.0, 0.0], [side, side])),
        "{:?}",
        flixel_whole_bounds(&a)
    );
}

#[test]
fn movie_clips_count_their_first_frame_and_empty_symbols_their_origin() {
    let moving = vec![
        frame(0, vec![sprite([0.0, 0.0])]),
        frame(1, vec![sprite([100.0, 0.0])]),
    ];
    // One keyframe held for two frames: a graphic advances into the symbol, a movie clip
    // stays on its first frame.
    let mut held = frame(
        0,
        vec![instance("moving", [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], true)],
    );
    held.duration = 2;
    let main = vec![held];
    let clip = atlas(main.clone(), vec![("moving", moving.clone())]);
    assert!(close(
        flixel_whole_bounds(&clip),
        ([0.0, 0.0], [10.0, 10.0])
    ));
    let graphic_main: Vec<_> = main
        .into_iter()
        .map(|mut f| {
            for e in &mut f.elements {
                e.movie_clip = false;
            }
            f
        })
        .collect();
    let graphic = atlas(graphic_main, vec![("moving", moving)]);
    assert!(close(
        flixel_whole_bounds(&graphic),
        ([0.0, 0.0], [110.0, 10.0])
    ));

    let blank = vec![frame(0, Vec::new())];
    let with_blank = atlas(
        vec![frame(
            0,
            vec![
                sprite([0.0, 0.0]),
                instance("blank", [1.0, 0.0, 0.0, 1.0, 50.0, 50.0], false),
            ],
        )],
        vec![("blank", blank)],
    );
    assert!(close(
        flixel_whole_bounds(&with_blank),
        ([0.0, 0.0], [50.0, 50.0])
    ));
}

#[test]
fn results_atlases_scale_around_their_centre_without_moving_it() {
    let bounds_min = [-100.0, -50.0];
    let bounds_size = [200.0, 80.0];
    let pos = [160.0, -265.0];
    let scale = 1.25;
    // A 2x2 piece centred on the bounds' centre.
    let piece = CompositePiece {
        sprite_index: 0,
        spritemap_idx: 0,
        atlas_size: [2, 2],
        rotated: false,
        matrix: [1.0, 0.0, 0.0, 1.0, -1.0, -11.0],
        color: [1.0; 4],
        attachment_idx: None,
    };
    let params = FlxAnimateTransformParams {
        bounds_min,
        bounds_size,
        top_left: unhitboxed_top_left(pos, bounds_size, scale, None),
        scale: [scale, scale],
        angle_deg: 0.0,
        flip: [false, false],
        stage_matrix: None,
        apply_stage_matrix: false,
        post_stage_matrix_apply: false,
        screen_size: [1280.0, 720.0],
        zoom: 1.0,
    };
    let ([x, y], _) = compose_flx_piece_bevy_affine(&piece, &params);
    // flixel: screen = pos + origin + scale * (p - bounds_min - origin); the centre maps to
    // pos + origin = (260, -225), i.e. Bevy (260 - 640, 360 + 225).
    assert!((x - (260.0 - 640.0)).abs() < 1e-3, "{x}");
    assert!((y - (360.0 + 225.0)).abs() < 1e-3, "{y}");
    assert_eq!(unhitboxed_top_left(pos, bounds_size, 1.0, None), pos);
}
