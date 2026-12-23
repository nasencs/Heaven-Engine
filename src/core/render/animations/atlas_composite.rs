use std::collections::HashMap;

use bevy::prelude::Color;

use super::animate_atlas::{
    AnimateAtlas, AnimateElement, AnimateLayerType, AnimateTimelineFrame, AnimateTimelineLayer,
    layers_duration,
};
use super::base::BaseAnimationData;

/// Multiplies a base sprite tint color by a Flash frame/symbol color transform `[r, g, b, a]`.
#[inline]
pub fn modulate_color(base: Color, piece_color: [f32; 4]) -> Color {
    let s = base.to_srgba();
    Color::srgba(
        s.red * piece_color[0],
        s.green * piece_color[1],
        s.blue * piece_color[2],
        (s.alpha * piece_color[3]).clamp(0.0, 1.0),
    )
}

#[derive(Debug, Clone)]
pub struct CompositePiece {
    pub sprite_index: usize,
    pub spritemap_idx: usize,
    pub atlas_size: [u32; 2],
    pub rotated: bool,
    pub matrix: [f32; 6],
    pub color: [f32; 4],
    pub attachment_idx: Option<usize>,
}

/// Captured symbol-instance placement inside a composite frame, matched by symbol keyword.
#[derive(Debug, Clone, Copy)]
pub struct SymbolAnchor {
    /// First piece drawn by the anchoring symbol itself; with `after_piece_idx` it spans
    /// the placeholder's own drawing.
    pub first_piece_idx: usize,
    pub after_piece_idx: usize,
    pub matrix: [f32; 6],
    pub color: [f32; 4],
}

#[derive(Debug, Clone)]
pub struct CompositeClip {
    pub frames: Vec<Vec<CompositePiece>>,
    pub fps: f32,
    pub looped: bool,
    pub offset: [f32; 2],
    pub flip: [bool; 2],
    pub bounds_min: [f32; 2],
    pub bounds_size: [f32; 2],
}

/// Inputs needed to place a `CompositePiece` in Bevy world coordinates
/// matching `flixel-animate`'s `FlxAnimate.prepareAnimateDrawMatrix`.
#[derive(Debug, Clone, Copy)]
pub struct FlxAnimateTransformParams {
    pub bounds_min: [f32; 2],
    pub bounds_size: [f32; 2],
    pub top_left: [f32; 2],
    pub scale: [f32; 2],
    pub angle_deg: f32,
    pub flip: [bool; 2],
    pub stage_matrix: Option<[f32; 6]>,
    pub apply_stage_matrix: bool,
    pub post_stage_matrix_apply: bool,
    pub screen_size: [f32; 2],
    pub zoom: f32,
}

/// Whether a character animation names a frame label the atlas does not have. In V-Slice
/// flixel-animate's `addByFrameLabel` then adds no animation (so playing it does nothing),
/// where [`build_composite_clip`] would fall back to a symbol or the whole timeline, which
/// props rely on. Symbol animations are not checked.
pub fn character_frame_label_missing(atlas: &AnimateAtlas, anim: &BaseAnimationData) -> bool {
    if anim.anim_type.eq_ignore_ascii_case("symbol") {
        return false;
    }
    let query = if anim.prefix.is_empty() {
        &anim.name
    } else {
        &anim.prefix
    };
    atlas.find_frame_label_indices(query).is_empty()
}

pub fn build_composite_clip(
    atlas: &AnimateAtlas,
    indices: &HashMap<String, usize>,
    anim: &BaseAnimationData,
) -> Option<CompositeClip> {
    if anim.name.is_empty() {
        return None;
    }
    let query = if anim.prefix.is_empty() {
        &anim.name
    } else {
        &anim.prefix
    };
    let (mut frames, bounds_min, bounds_size) =
        sample_composite_timeline(atlas, indices, &anim.anim_type, query);
    if frames.is_empty() {
        return None;
    }
    if !anim.frame_indices.is_empty() {
        if anim.frame_indices.iter().all(|&idx| idx >= frames.len()) {
            return None;
        }
        // flixel-animate's `Layer.getFrameAtIndex`: an index past the timeline draws nothing,
        // so the clip keeps its length and is empty on those frames.
        frames = anim
            .frame_indices
            .iter()
            .map(|&idx| frames.get(idx).cloned().unwrap_or_default())
            .collect();
    }
    let fps = if anim.frame_rate > 0.0 {
        anim.frame_rate
    } else {
        atlas.framerate.max(1.0)
    };
    Some(CompositeClip {
        frames,
        fps,
        looped: anim.looped,
        offset: anim.offsets,
        flip: anim.resolved_flip(),
        bounds_min,
        bounds_size,
    })
}

pub fn sample_default_composite_clip(
    atlas: &AnimateAtlas,
    indices: &HashMap<String, usize>,
) -> Option<CompositeClip> {
    let frames = sample_layers_composite(atlas, indices, &atlas.main_layers, None);
    if frames.is_empty() {
        return None;
    }
    let (bounds_min, bounds_size) = compute_atlas_whole_bounds(atlas, indices);
    Some(CompositeClip {
        frames,
        fps: atlas.framerate.max(1.0),
        looped: true,
        offset: [0.0, 0.0],
        flip: [false, false],
        bounds_min,
        bounds_size,
    })
}

fn expand_pieces_bounds(pieces: &[CompositePiece], bounds: &mut [f32; 4]) -> bool {
    let mut any = false;
    for piece in pieces {
        any = true;
        let (w, h) = upright_size(piece);
        let m = piece.matrix;
        for (cx, cy) in [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)] {
            let x = m[0] * cx + m[2] * cy + m[4];
            let y = m[1] * cx + m[3] * cy + m[5];
            bounds[0] = bounds[0].min(x);
            bounds[1] = bounds[1].min(y);
            bounds[2] = bounds[2].max(x);
            bounds[3] = bounds[3].max(y);
        }
    }
    any
}

/// Computes `flixel-animate`'s `Timeline._bounds` (`getWholeBounds`) across all frames
/// of a layer list, returning `(bounds_min, bounds_size)`.
pub fn compute_layers_bounds(
    atlas: &AnimateAtlas,
    indices: &HashMap<String, usize>,
    layers: &[AnimateTimelineLayer],
) -> ([f32; 2], [f32; 2]) {
    let total = layers_duration(layers);
    let mut bounds = [
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    ];
    let mut scratch = Vec::new();
    let mut any = false;
    for tick in 0..total {
        scratch.clear();
        collect_tick(
            atlas,
            indices,
            layers,
            tick,
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            [1.0; 4],
            0,
            &mut scratch,
            None,
            None,
        );
        if expand_pieces_bounds(&scratch, &mut bounds) {
            any = true;
        }
    }
    finalize_bounds(any, bounds)
}

/// Computes `flixel-animate`'s `Timeline._bounds` (`getWholeBounds`) across all frames
/// of visible main-timeline layers, returning `(bounds_min, bounds_size)`.
pub fn compute_atlas_whole_bounds(
    atlas: &AnimateAtlas,
    indices: &HashMap<String, usize>,
) -> ([f32; 2], [f32; 2]) {
    compute_layers_bounds(atlas, indices, &atlas.main_layers)
}

#[allow(dead_code)]
pub fn compute_composite_bounds(pieces: &[CompositePiece]) -> ([f32; 2], [f32; 2]) {
    let mut bounds = [
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    ];
    if !expand_pieces_bounds(pieces, &mut bounds) {
        return ([0.0, 0.0], [100.0, 100.0]);
    }
    (
        [(bounds[0] + bounds[2]) * 0.5, bounds[3]],
        [
            (bounds[2] - bounds[0]).max(1.0),
            (bounds[3] - bounds[1]).max(1.0),
        ],
    )
}

#[allow(dead_code)]
pub fn compute_clips_bounds<'a>(
    clips: impl Iterator<Item = &'a CompositeClip>,
) -> Option<([f32; 2], [f32; 2])> {
    let mut bounds = [
        f32::INFINITY,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NEG_INFINITY,
    ];
    let mut any = false;
    for clip in clips {
        for frame in &clip.frames {
            if expand_pieces_bounds(frame, &mut bounds) {
                any = true;
            }
        }
    }
    any.then(|| finalize_bounds(true, bounds))
}

fn finalize_bounds(any: bool, bounds: [f32; 4]) -> ([f32; 2], [f32; 2]) {
    if !any {
        return ([0.0, 0.0], [100.0, 100.0]);
    }
    (
        [bounds[0], bounds[1]],
        [
            (bounds[2] - bounds[0]).max(1.0),
            (bounds[3] - bounds[1]).max(1.0),
        ],
    )
}

#[inline]
pub fn upright_size(piece: &CompositePiece) -> (f32, f32) {
    if piece.rotated {
        (piece.atlas_size[1] as f32, piece.atlas_size[0] as f32)
    } else {
        (piece.atlas_size[0] as f32, piece.atlas_size[1] as f32)
    }
}

/// Computes Bevy world `[x, y]` and affine column matrix `[c0x, c0y, c1x, c1y]`
/// for one composite piece using `FlxAnimate.prepareAnimateDrawMatrix` order.
pub fn compose_flx_piece_bevy_affine(
    piece: &CompositePiece,
    p: &FlxAnimateTransformParams,
) -> ([f32; 2], [f32; 4]) {
    let [bx, by] = p.bounds_min;
    let [bw, bh] = p.bounds_size;
    let mut t = [1.0_f32, 0.0, 0.0, 1.0, 0.0, 0.0];

    t = mul_affine([1.0, 0.0, 0.0, 1.0, -bx, -by], t);
    if p.flip[0] {
        t = mul_affine([-1.0, 0.0, 0.0, 1.0, bw, 0.0], t);
    }
    if p.flip[1] {
        t = mul_affine([1.0, 0.0, 0.0, -1.0, 0.0, bh], t);
    }

    let mut origin = [bw * 0.5, bh * 0.5];
    if p.apply_stage_matrix {
        let sm = p.stage_matrix.unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        if p.post_stage_matrix_apply {
            t = mul_affine([1.0, 0.0, 0.0, 1.0, bx, by], t);
        } else {
            t = mul_affine(sm, t);
            t = mul_affine([1.0, 0.0, 0.0, 1.0, bx * sm[0], by * sm[3]], t);
            origin = [bw * sm[0] * 0.5, bh * sm[3] * 0.5];
        }
    }

    t = mul_affine([1.0, 0.0, 0.0, 1.0, -origin[0], -origin[1]], t);
    t = mul_affine([p.scale[0], 0.0, 0.0, p.scale[1], 0.0, 0.0], t);
    if p.angle_deg.abs() > 1e-6 {
        let (sin_r, cos_r) = p.angle_deg.to_radians().sin_cos();
        t = mul_affine([cos_r, sin_r, -sin_r, cos_r, 0.0, 0.0], t);
    }

    if p.apply_stage_matrix
        && p.post_stage_matrix_apply
        && let Some(sm) = p.stage_matrix
    {
        t = mul_affine(sm, t);
    }

    t = mul_affine(
        [
            1.0,
            0.0,
            0.0,
            1.0,
            p.top_left[0] + origin[0] * p.scale[0],
            p.top_left[1] + origin[1] * p.scale[1],
        ],
        t,
    );

    let full = mul_affine(t, piece.matrix);
    let (w, h) = upright_size(piece);
    let scx = full[0] * (w * 0.5) + full[2] * (h * 0.5) + full[4];
    let scy = full[1] * (w * 0.5) + full[3] * (h * 0.5) + full[5];
    let bevy_x = (scx - p.screen_size[0] * 0.5) * p.zoom;
    let bevy_y = (p.screen_size[1] * 0.5 - scy) * p.zoom;

    let z = p.zoom;
    let cols = if piece.rotated {
        [-full[2] * z, full[3] * z, -full[0] * z, full[1] * z]
    } else {
        [full[0] * z, -full[1] * z, -full[2] * z, full[3] * z]
    };
    ([bevy_x, bevy_y], cols)
}

pub(super) fn find_symbol_layers<'a>(
    atlas: &'a AnimateAtlas,
    name: &str,
) -> Option<&'a [AnimateTimelineLayer]> {
    if let Some(layers) = atlas.symbols.get(name) {
        return Some(layers);
    }
    let trimmed = name.trim();
    if let Some((_, layers)) = atlas
        .symbols
        .iter()
        .find(|(k, _)| k.trim().eq_ignore_ascii_case(trimmed))
    {
        return Some(layers);
    }
    if !atlas.main_symbol.is_empty() && atlas.main_symbol.trim().eq_ignore_ascii_case(trimmed) {
        return Some(&atlas.main_layers);
    }
    // Flash symbol folder fallback (`Folder/SymbolName` <-> `SymbolName`).
    let leaf = trimmed.rsplit('/').next().unwrap_or(trimmed).trim();
    atlas
        .symbols
        .iter()
        .find(|(k, _)| {
            k.trim()
                .rsplit('/')
                .next()
                .is_some_and(|kl| kl.trim().eq_ignore_ascii_case(leaf))
        })
        .map(|(_, layers)| layers.as_slice())
}

fn sample_composite_timeline(
    atlas: &AnimateAtlas,
    indices: &HashMap<String, usize>,
    anim_type: &str,
    prefix: &str,
) -> (Vec<Vec<CompositePiece>>, [f32; 2], [f32; 2]) {
    if anim_type.eq_ignore_ascii_case("symbol")
        && let Some(layers) = find_symbol_layers(atlas, prefix)
    {
        let frames = sample_layers_composite(atlas, indices, layers, None);
        let (bmin, bsize) = compute_layers_bounds(atlas, indices, layers);
        return (frames, bmin, bsize);
    }
    let ticks = atlas.find_frame_label_indices(prefix);
    if !ticks.is_empty() {
        let frames = sample_layer_ticks(atlas, indices, &atlas.main_layers, &ticks);
        let (bmin, bsize) = compute_layers_bounds(atlas, indices, &atlas.main_layers);
        return (frames, bmin, bsize);
    }
    if let Some(layers) = find_symbol_layers(atlas, prefix) {
        let frames = sample_layers_composite(atlas, indices, layers, None);
        let (bmin, bsize) = compute_layers_bounds(atlas, indices, layers);
        return (frames, bmin, bsize);
    }
    if !atlas.main_layers.is_empty() {
        let frames = sample_layers_composite(atlas, indices, &atlas.main_layers, None);
        let (bmin, bsize) = compute_layers_bounds(atlas, indices, &atlas.main_layers);
        return (frames, bmin, bsize);
    }
    (Vec::new(), [0.0, 0.0], [100.0, 100.0])
}

fn sample_layers_composite(
    atlas: &AnimateAtlas,
    indices: &HashMap<String, usize>,
    layers: &[AnimateTimelineLayer],
    range: Option<(usize, usize)>,
) -> Vec<Vec<CompositePiece>> {
    let max_end = layers_duration(layers);
    let (start_t, end_t) = range.unwrap_or((0, max_end));
    let ticks: Vec<usize> = (start_t..end_t).collect();
    sample_layer_ticks(atlas, indices, layers, &ticks)
}

fn sample_layer_ticks(
    atlas: &AnimateAtlas,
    indices: &HashMap<String, usize>,
    layers: &[AnimateTimelineLayer],
    ticks: &[usize],
) -> Vec<Vec<CompositePiece>> {
    let mut out = Vec::with_capacity(ticks.len());
    for &t in ticks {
        let mut frame_pieces = Vec::new();
        collect_tick(
            atlas,
            indices,
            layers,
            t,
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            [1.0; 4],
            0,
            &mut frame_pieces,
            None,
            None,
        );
        out.push(frame_pieces);
    }
    out
}

fn push_sprite_piece(
    atlas: &AnimateAtlas,
    indices: &HashMap<String, usize>,
    name: &str,
    matrix: [f32; 6],
    color: [f32; 4],
    out: &mut Vec<CompositePiece>,
) {
    let Some(&sprite_index) = indices.get(name) else {
        return;
    };
    let Some(entry) = atlas
        .sprite_lookup
        .get(name)
        .and_then(|&idx| atlas.sprites.get(idx))
    else {
        return;
    };
    out.push(CompositePiece {
        sprite_index,
        spritemap_idx: entry.spritemap_idx,
        atlas_size: [entry.w, entry.h],
        rotated: entry.rotated,
        matrix,
        color,
        attachment_idx: None,
    });
}

/// Collects per-frame [`SymbolAnchor`] placements for symbols matching `keyword` (case-insensitive
/// substring) in the given animation definition.
pub fn collect_symbol_anchors(
    atlas: &AnimateAtlas,
    indices: &HashMap<String, usize>,
    anim: &BaseAnimationData,
    keyword: &str,
) -> Vec<Vec<SymbolAnchor>> {
    let kw = keyword.trim().to_ascii_lowercase();
    if kw.is_empty() || anim.name.is_empty() {
        return Vec::new();
    }
    let query = if anim.prefix.is_empty() {
        &anim.name
    } else {
        &anim.prefix
    };
    let (layers, ticks): (&[AnimateTimelineLayer], Vec<usize>) =
        if anim.anim_type.eq_ignore_ascii_case("symbol")
            && let Some(layers) = find_symbol_layers(atlas, query)
        {
            (layers, (0..layers_duration(layers)).collect())
        } else {
            let label_ticks = atlas.find_frame_label_indices(query);
            if !label_ticks.is_empty() {
                (&atlas.main_layers, label_ticks)
            } else if let Some(layers) = find_symbol_layers(atlas, query) {
                (layers, (0..layers_duration(layers)).collect())
            } else if !atlas.main_layers.is_empty() {
                (
                    &atlas.main_layers,
                    (0..layers_duration(&atlas.main_layers)).collect(),
                )
            } else {
                return Vec::new();
            }
        };

    let selected_ticks: Vec<usize> = if anim.frame_indices.is_empty() {
        ticks
    } else {
        anim.frame_indices
            .iter()
            .filter_map(|&idx| ticks.get(idx).copied())
            .collect()
    };

    let mut out = Vec::with_capacity(selected_ticks.len());
    for t in selected_ticks {
        let mut frame_pieces = Vec::new();
        let mut anchors = Vec::new();
        collect_tick(
            atlas,
            indices,
            layers,
            t,
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            [1.0; 4],
            0,
            &mut frame_pieces,
            Some((&kw, &mut anchors)),
            None,
        );
        out.push(anchors);
    }
    out
}

/// Transforms a piece from an attached child `AnimateAtlas` into parent symbol space,
/// matching `flixel-animate`'s `FlxSpriteElement` positioning, rotation, `flipX`, `scale` (about
/// the attachment's centre, like Flixel's default origin) and `offset`.
#[allow(clippy::too_many_arguments)]
pub fn build_attached_piece(
    src_piece: &CompositePiece,
    attachment_idx: usize,
    attach_bounds_min: [f32; 2],
    attach_bounds_size: [f32; 2],
    anchor_mx: [f32; 6],
    anchor_color: [f32; 4],
    offset: [f32; 2],
    angle_deg: f32,
    scale: [f32; 2],
    flip_x: bool,
    alpha: f32,
) -> CompositePiece {
    let [lbx, lby] = attach_bounds_min;
    let [lw, lh] = attach_bounds_size;
    let mut m = mul_affine([1.0, 0.0, 0.0, 1.0, -lbx, -lby], src_piece.matrix);
    if flip_x {
        m = mul_affine([-1.0, 0.0, 0.0, 1.0, lw, 0.0], m);
    }
    m = mul_affine([1.0, 0.0, 0.0, 1.0, -lw * 0.5, -lh * 0.5], m);
    if scale != [1.0, 1.0] {
        m = mul_affine([scale[0], 0.0, 0.0, scale[1], 0.0, 0.0], m);
    }
    let total_rad = angle_deg.to_radians() + anchor_mx[1].atan2(anchor_mx[0]);
    if total_rad.abs() > 1e-6 {
        let (sin_r, cos_r) = total_rad.sin_cos();
        m = mul_affine([cos_r, sin_r, -sin_r, cos_r, 0.0, 0.0], m);
    }
    m = mul_affine(
        [
            1.0,
            0.0,
            0.0,
            1.0,
            anchor_mx[4] + lw * 0.5 - offset[0],
            anchor_mx[5] + lh * 0.5 - offset[1],
        ],
        m,
    );
    let color = mul_color(
        anchor_color,
        [
            src_piece.color[0],
            src_piece.color[1],
            src_piece.color[2],
            src_piece.color[3] * alpha.clamp(0.0, 1.0),
        ],
    );
    CompositePiece {
        sprite_index: src_piece.sprite_index,
        spritemap_idx: src_piece.spritemap_idx,
        atlas_size: src_piece.atlas_size,
        rotated: src_piece.rotated,
        matrix: m,
        color,
        attachment_idx: Some(attachment_idx),
    }
}

/// Resolves the active child frame index for a symbol instance, returning `None`
/// when `SingleFrame` (`SF`) points past the end of the symbol (`first_frame >= dur`)
/// or when the target symbol has no frames (`dur == 0`), matching `flixel-animate`.
pub(crate) fn resolve_child_tick(
    loop_mode: &str,
    first_frame: usize,
    last_frame: isize,
    rel_tick: usize,
    dur: usize,
) -> Option<usize> {
    if dur == 0 {
        return None;
    }
    if loop_mode.eq_ignore_ascii_case("SF") || loop_mode.eq_ignore_ascii_case("singleframe") {
        return (first_frame < dur).then_some(first_frame);
    }
    let max_idx = dur - 1;
    let is_play_once =
        loop_mode.eq_ignore_ascii_case("PO") || loop_mode.eq_ignore_ascii_case("playonce");
    if last_frame < 0 && !is_play_once {
        // flixel-animate's `SymbolInstance.getFrameIndex`: a loop starts at the first frame
        // and wraps over the whole symbol, not only from the first frame to its end.
        return Some((first_frame + rel_tick) % dur);
    }
    let start = first_frame.min(max_idx);
    let end = if last_frame >= 0 && (last_frame as usize) >= start {
        (last_frame as usize).min(max_idx)
    } else {
        max_idx
    };
    let span = end.saturating_sub(start).saturating_add(1).max(1);
    if is_play_once {
        Some((start + rel_tick).min(end))
    } else {
        Some(start + (rel_tick % span))
    }
}

/// Re-evaluates a single animation frame with per-symbol frame overrides applied.
/// Keeps pre-baked [`CompositeClip`] frames untouched when no overrides are active.
pub fn evaluate_frame_with_overrides(
    atlas: &AnimateAtlas,
    indices: &HashMap<String, usize>,
    anim: &BaseAnimationData,
    frame_cursor: usize,
    overrides: &HashMap<String, usize>,
) -> Option<Vec<CompositePiece>> {
    if anim.name.is_empty() {
        return None;
    }
    let query = if anim.prefix.is_empty() {
        &anim.name
    } else {
        &anim.prefix
    };
    let (layers, ticks): (&[AnimateTimelineLayer], Vec<usize>) =
        if anim.anim_type.eq_ignore_ascii_case("symbol")
            && let Some(layers) = find_symbol_layers(atlas, query)
        {
            (layers, (0..layers_duration(layers)).collect())
        } else {
            let label_ticks = atlas.find_frame_label_indices(query);
            if !label_ticks.is_empty() {
                (&atlas.main_layers, label_ticks)
            } else if let Some(layers) = find_symbol_layers(atlas, query) {
                (layers, (0..layers_duration(layers)).collect())
            } else if !atlas.main_layers.is_empty() {
                (
                    &atlas.main_layers,
                    (0..layers_duration(&atlas.main_layers)).collect(),
                )
            } else {
                return None;
            }
        };
    let tick = if anim.frame_indices.is_empty() {
        *ticks.get(frame_cursor)?
    } else {
        let mapped = *anim.frame_indices.get(frame_cursor)?;
        *ticks.get(mapped)?
    };
    let mut out = Vec::new();
    let ov = (!overrides.is_empty()).then_some(overrides);
    collect_tick(
        atlas,
        indices,
        layers,
        tick,
        [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        [1.0; 4],
        0,
        &mut out,
        None,
        ov,
    );
    Some(out)
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn collect_single_layer_frame_pieces(
    atlas: &AnimateAtlas,
    indices: &HashMap<String, usize>,
    frame: &super::animate_atlas::AnimateTimelineFrame,
    rel_tick: usize,
    parent_mx: [f32; 6],
    parent_color: [f32; 4],
    depth: u8,
    out: &mut Vec<CompositePiece>,
) {
    let frame_color = mul_color(parent_color, frame.color);
    for elem in &frame.elements {
        let combined = mul_affine(parent_mx, elem.matrix);
        let elem_color = mul_color(frame_color, elem.color);
        if let Some(name) = &elem.sprite_name {
            push_sprite_piece(atlas, indices, name, combined, elem_color, out);
        }
        if let Some(sym) = &elem.symbol_name {
            if let Some(sub_layers) = find_symbol_layers(atlas, sym) {
                let dur = layers_duration(sub_layers);
                if let Some(child_tick) = resolve_child_tick(
                    &elem.loop_mode,
                    elem.first_frame,
                    elem.last_frame,
                    rel_tick,
                    dur,
                ) {
                    collect_tick(
                        atlas,
                        indices,
                        sub_layers,
                        child_tick,
                        combined,
                        elem_color,
                        depth + 1,
                        out,
                        None,
                        None,
                    );
                }
            } else if let Some(bm) = &elem.bitmap_fallback {
                push_sprite_piece(
                    atlas,
                    indices,
                    &bm.sprite_name,
                    mul_affine(combined, bm.matrix),
                    elem_color,
                    out,
                );
            }
        } else if let Some(bm) = &elem.bitmap_fallback {
            push_sprite_piece(
                atlas,
                indices,
                &bm.sprite_name,
                mul_affine(combined, bm.matrix),
                elem_color,
                out,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn collect_single_layer_tick_pieces(
    atlas: &AnimateAtlas,
    indices: &HashMap<String, usize>,
    layer: &AnimateTimelineLayer,
    tick: usize,
    parent_mx: [f32; 6],
    parent_color: [f32; 4],
    depth: u8,
    out: &mut Vec<CompositePiece>,
) {
    let Some(frame) = layer
        .frames
        .iter()
        .find(|f| tick >= f.index && tick < f.index + f.duration)
    else {
        return;
    };
    collect_single_layer_frame_pieces(
        atlas,
        indices,
        frame,
        tick.saturating_sub(frame.index),
        parent_mx,
        parent_color,
        depth,
        out,
    );
}

#[allow(clippy::too_many_arguments)]
fn collect_tick(
    atlas: &AnimateAtlas,
    indices: &HashMap<String, usize>,
    layers: &[AnimateTimelineLayer],
    tick: usize,
    parent_mx: [f32; 6],
    parent_color: [f32; 4],
    depth: u8,
    out: &mut Vec<CompositePiece>,
    mut anchor_filter: Option<(&str, &mut Vec<SymbolAnchor>)>,
    symbol_overrides: Option<&HashMap<String, usize>>,
) {
    if depth > 12 {
        return;
    }
    // Flash layers are ordered front-to-back (`L[0]` on top), elements within a frame back-to-front.
    for layer in layers.iter().rev().filter(|l| l.visible) {
        let Some(frame) = layer
            .frames
            .iter()
            .find(|f| tick >= f.index && tick < f.index + f.duration)
        else {
            continue;
        };
        let rel_tick = tick.saturating_sub(frame.index);
        let frame_color = mul_color(parent_color, frame.color);
        for elem in &frame.elements {
            let combined = mul_affine(parent_mx, elem.matrix);
            let elem_color = mul_color(frame_color, elem.color);
            if let Some(name) = &elem.sprite_name {
                push_sprite_piece(atlas, indices, name, combined, elem_color, out);
            }
            if let Some(sym) = &elem.symbol_name {
                let first_piece_idx = out.len();
                if let Some(sub_layers) = find_symbol_layers(atlas, sym) {
                    let dur = layers_duration(sub_layers);
                    let child_tick = symbol_overrides
                        .and_then(|ov| {
                            ov.get(sym).or_else(|| {
                                let leaf = sym.rsplit('/').next().unwrap_or(sym);
                                ov.get(leaf)
                            })
                        })
                        .copied()
                        .filter(|_| dur > 0)
                        .map(|f| f.min(dur - 1))
                        .or_else(|| {
                            resolve_child_tick(
                                &elem.loop_mode,
                                elem.first_frame,
                                elem.last_frame,
                                rel_tick,
                                dur,
                            )
                        });
                    if let Some(child_tick) = child_tick {
                        collect_tick(
                            atlas,
                            indices,
                            sub_layers,
                            child_tick,
                            combined,
                            elem_color,
                            depth + 1,
                            out,
                            anchor_filter.as_mut().map(|(kw, vec)| (*kw, &mut **vec)),
                            symbol_overrides,
                        );
                    }
                } else if let Some(bm) = &elem.bitmap_fallback {
                    push_sprite_piece(
                        atlas,
                        indices,
                        &bm.sprite_name,
                        mul_affine(combined, bm.matrix),
                        elem_color,
                        out,
                    );
                }
                if let Some((kw, ref mut anchors)) = anchor_filter
                    && sym.to_ascii_lowercase().contains(kw)
                {
                    anchors.push(SymbolAnchor {
                        first_piece_idx,
                        after_piece_idx: out.len(),
                        matrix: combined,
                        color: elem_color,
                    });
                }
            } else if let Some(bm) = &elem.bitmap_fallback {
                push_sprite_piece(
                    atlas,
                    indices,
                    &bm.sprite_name,
                    mul_affine(combined, bm.matrix),
                    elem_color,
                    out,
                );
            }
        }
    }
}

#[inline]
pub(super) fn mul_color(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    [a[0] * b[0], a[1] * b[1], a[2] * b[2], a[3] * b[3]]
}

#[inline]
pub(crate) fn mul_affine(a: [f32; 6], b: [f32; 6]) -> [f32; 6] {
    [
        a[0] * b[0] + a[2] * b[1],
        a[1] * b[0] + a[3] * b[1],
        a[0] * b[2] + a[2] * b[3],
        a[1] * b[2] + a[3] * b[3],
        a[0] * b[4] + a[2] * b[5] + a[4],
        a[1] * b[4] + a[3] * b[5] + a[5],
    ]
}

// ---------------------------------------------------------------------------------------------
// flixel-animate timeline bounds.

/// A rectangle as flixel measures bounds: empty when its width or height is 0, but still
/// placed (an empty frame of a nested symbol contributes its origin point).
#[derive(Debug, Clone, Copy, PartialEq)]
struct BoundsRect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl BoundsRect {
    const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        w: 0.0,
        h: 0.0,
    };

    fn is_empty(self) -> bool {
        self.w == 0.0 || self.h == 0.0
    }

    fn union(self, other: Self) -> Self {
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        Self {
            x,
            y,
            w: (self.x + self.w).max(other.x + other.w) - x,
            h: (self.y + self.h).max(other.y + other.h) - y,
        }
    }

    /// The part of `self` inside `masker` (unchanged when the masker is empty).
    fn masked_by(self, masker: Self) -> Self {
        if masker.is_empty() {
            return self;
        }
        let x1 = self.x.max(masker.x);
        let y1 = self.y.max(masker.y);
        let x2 = (self.x + self.w).min(masker.x + masker.w);
        let y2 = (self.y + self.h).min(masker.y + masker.h);
        if x2 <= x1 || y2 <= y1 {
            return Self::ZERO;
        }
        Self {
            x: x1,
            y: y1,
            w: x2 - x1,
            h: y2 - y1,
        }
    }

    /// Axis-aligned box around the rectangle transformed by `m` (`[a, b, c, d, tx, ty]`). An
    /// empty rectangle becomes the point `(tx, ty)`.
    fn transformed(self, m: [f32; 6]) -> Self {
        let [a, b, c, d, tx, ty] = m;
        if self.is_empty() {
            return Self {
                x: tx,
                y: ty,
                w: 0.0,
                h: 0.0,
            };
        }
        let corners = [
            (self.x, self.y),
            (self.x + self.w, self.y),
            (self.x + self.w, self.y + self.h),
            (self.x, self.y + self.h),
        ];
        let (mut x0, mut y0, mut x1, mut y1) = (
            f32::INFINITY,
            f32::INFINITY,
            f32::NEG_INFINITY,
            f32::NEG_INFINITY,
        );
        for (x, y) in corners {
            let (px, py) = (a * x + c * y, b * x + d * y);
            x0 = x0.min(px);
            y0 = y0.min(py);
            x1 = x1.max(px);
            y1 = y1.max(py);
        }
        Self {
            x: x0 + tx,
            y: y0 + ty,
            w: x1 - x0,
            h: y1 - y0,
        }
    }
}

/// Whether flixel-animate draws and measures `layers[i]`: masks never; masked layers only when
/// their mask is above them; guide layers like normal ones.
fn flixel_layer_visible(layers: &[AnimateTimelineLayer], i: usize) -> bool {
    match layers.get(i).map(|l| l.layer_type) {
        Some(AnimateLayerType::Normal | AnimateLayerType::Guide) => true,
        Some(AnimateLayerType::Clipped) => flixel_clipper_of(layers, i).is_some(),
        _ => false,
    }
}

/// The mask layer above `layers[i]` it is clipped by.
fn flixel_clipper_of(layers: &[AnimateTimelineLayer], i: usize) -> Option<&AnimateTimelineLayer> {
    let name = layers.get(i)?.clipped_by.as_deref()?;
    layers
        .get(..i)?
        .iter()
        .rev()
        .find(|l| l.layer_type == AnimateLayerType::Clipper && l.name == name)
}

fn flixel_frame_at(layer: &AnimateTimelineLayer, index: i64) -> Option<&AnimateTimelineFrame> {
    let index = index.max(0) as usize;
    layer
        .frames
        .iter()
        .find(|f| index >= f.index && index < f.index + f.duration)
}

/// Frame of a nested symbol shown at `rel` frames into its parent keyframe.
fn flixel_symbol_frame(elem: &AnimateElement, rel: i64, frame_count: usize) -> i64 {
    if elem.movie_clip {
        return 0;
    }
    let first = elem.first_frame as i64;
    let index = first + rel;
    let last = frame_count as i64 - 1;
    let mode = elem.loop_mode.to_ascii_lowercase();
    match mode.as_str() {
        "sf" | "singleframe" => first,
        "po" | "playonce" => index.min(last),
        _ => {
            let range = last + 1;
            if range <= 0 {
                index
            } else {
                index.rem_euclid(range)
            }
        }
    }
}

fn flixel_sprite_bounds(atlas: &AnimateAtlas, name: &str, matrix: [f32; 6]) -> BoundsRect {
    let rect = atlas
        .sprite_lookup
        .get(name)
        .and_then(|&i| atlas.sprites.get(i))
        .map_or(BoundsRect::ZERO, |s| {
            let (w, h) = if s.rotated { (s.h, s.w) } else { (s.w, s.h) };
            BoundsRect {
                x: 0.0,
                y: 0.0,
                w: w as f32,
                h: h as f32,
            }
        });
    rect.transformed(matrix)
}

fn flixel_element_bounds(
    atlas: &AnimateAtlas,
    elem: &AnimateElement,
    rel: i64,
    depth: u8,
) -> BoundsRect {
    if let Some(name) = &elem.sprite_name {
        return flixel_sprite_bounds(atlas, name, elem.matrix);
    }
    if let Some(sym) = &elem.symbol_name
        && let Some(layers) = find_symbol_layers(atlas, sym)
    {
        let index = flixel_symbol_frame(elem, rel, layers_duration(layers));
        return flixel_timeline_bounds(atlas, layers, index, depth + 1).transformed(elem.matrix);
    }
    if let Some(bm) = &elem.bitmap_fallback {
        return flixel_sprite_bounds(atlas, &bm.sprite_name, mul_affine(elem.matrix, bm.matrix));
    }
    BoundsRect::ZERO.transformed(elem.matrix)
}

fn flixel_frame_bounds(
    atlas: &AnimateAtlas,
    layers: &[AnimateTimelineLayer],
    layer_idx: usize,
    frame: &AnimateTimelineFrame,
    rel: i64,
    depth: u8,
) -> BoundsRect {
    let mut elems = frame.elements.iter();
    let Some(first) = elems.next() else {
        return BoundsRect::ZERO;
    };
    let mut rect = flixel_element_bounds(atlas, first, rel, depth);
    for elem in elems {
        rect = rect.union(flixel_element_bounds(atlas, elem, rel, depth));
    }
    let clipped = layers
        .get(layer_idx)
        .is_some_and(|l| l.layer_type == AnimateLayerType::Clipped);
    if clipped && let Some(mask) = flixel_clipper_of(layers, layer_idx) {
        let mask_idx = layers
            .iter()
            .position(|l| std::ptr::eq(l, mask))
            .unwrap_or(layer_idx);
        let at = rel + frame.index as i64;
        let masker = flixel_frame_at(mask, at).map_or(BoundsRect::ZERO, |f| {
            flixel_frame_bounds(atlas, layers, mask_idx, f, at - f.index as i64, depth)
        });
        rect = rect.masked_by(masker);
    }
    rect
}

fn flixel_timeline_bounds(
    atlas: &AnimateAtlas,
    layers: &[AnimateTimelineLayer],
    index: i64,
    depth: u8,
) -> BoundsRect {
    if depth > 32 {
        return BoundsRect::ZERO;
    }
    let mut rect: Option<BoundsRect> = None;
    for (i, layer) in layers.iter().enumerate() {
        if !flixel_layer_visible(layers, i) {
            continue;
        }
        let Some(frame) = flixel_frame_at(layer, index) else {
            continue;
        };
        if frame.elements.is_empty() {
            continue;
        }
        let bounds =
            flixel_frame_bounds(atlas, layers, i, frame, index - frame.index as i64, depth);
        if bounds.is_empty() {
            continue;
        }
        rect = Some(rect.map_or(bounds, |r| r.union(bounds)));
    }
    rect.unwrap_or(BoundsRect::ZERO)
}

/// flixel-animate's `Timeline._bounds` of the main timeline, measured the way it does when the
/// atlas loads (`getWholeBounds`): every frame's box, where a nested symbol contributes the
/// box of its own contents transformed as a whole (so rotated symbols count with their
/// rotated box, not their tight outline), movie clips their first frame and masked layers
/// only the part inside their mask. Returns `(bounds_min, bounds_size)`.
pub fn flixel_whole_bounds(atlas: &AnimateAtlas) -> ([f32; 2], [f32; 2]) {
    let layers = &atlas.main_layers;
    let mut rect: Option<BoundsRect> = None;
    for index in 0..layers_duration(layers) {
        let bounds = flixel_timeline_bounds(atlas, layers, index as i64, 0);
        if bounds.is_empty() {
            continue;
        }
        rect = Some(rect.map_or(bounds, |r| r.union(bounds)));
    }
    rect.map_or(([0.0, 0.0], [100.0, 100.0]), |r| ([r.x, r.y], [r.w, r.h]))
}
