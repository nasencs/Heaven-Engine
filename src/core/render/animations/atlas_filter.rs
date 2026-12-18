//! Bakes the blur and adjust-colour filters of Animate symbol instances (`"F"`: `BLF`, `ACF`)
//! into sprites at load time, the way `flixel-animate` renders filtered symbols to a bitmap.
//!
//! Only static symbols (one frame) are baked: their content is rasterised once per distinct
//! filter, blurred and colour-adjusted, packed into extra sheets after the mask sheets, and
//! the filtered instance is replaced by that sprite. Animated filtered symbols keep drawing
//! unfiltered.

use std::collections::HashMap;
use std::path::Path;

use super::animate_atlas::{
    AnimateAtlas, AnimateElement, AnimateFilters, AnimateSpriteEntry, AnimateTimelineLayer,
    layers_duration,
};
use super::atlas_composite::{CompositePiece, collect_single_layer_tick_pieces, mul_affine};
use super::atlas_mask::{
    LoadedSheetPixels, ShelfPacker, load_spritemap_pixels, pieces_aabb, rasterize_piece_to_region,
};

/// Largest side of a baked filtered symbol, in pixels; bigger ones keep drawing unfiltered.
const MAX_BAKED_SIDE_PX: i32 = 2048;

/// Where a filtered element lives: `None` = main timeline, else the symbol name.
type Container = Option<String>;

struct Job {
    container: Container,
    layer: usize,
    frame: usize,
    element: usize,
    key: BakeKey,
}

#[derive(Clone, Hash, PartialEq, Eq)]
struct BakeKey {
    symbol: String,
    /// Blur size in the symbol's own pixels per axis (rounded).
    blur_px: [u32; 2],
    quality: u8,
    adjust_bits: Option<[u32; 4]>,
}

/// Scale of an affine matrix along its x and y axes.
fn axis_scales(m: [f32; 6]) -> [f32; 2] {
    [m[0].hypot(m[1]).max(1e-3), m[2].hypot(m[3]).max(1e-3)]
}

fn bake_key(symbol: &str, matrix: [f32; 6], filters: AnimateFilters) -> BakeKey {
    // Animate blurs in stage pixels: undo the instance's own scale so the baked sprite,
    // drawn through that scale, shows the authored blur.
    let [sx, sy] = axis_scales(matrix);
    let (blur, quality) = filters.blur.unwrap_or(([0.0, 0.0], 1));
    BakeKey {
        symbol: symbol.to_string(),
        blur_px: [
            (blur[0] / sx).round().max(0.0) as u32,
            (blur[1] / sy).round().max(0.0) as u32,
        ],
        quality,
        adjust_bits: filters.adjust.map(|a| a.map(f32::to_bits)),
    }
}

fn is_static_symbol(atlas: &AnimateAtlas, symbol: &str) -> bool {
    atlas
        .symbols
        .get(symbol)
        .is_some_and(|layers| layers_duration(layers) <= 1)
}

fn collect_jobs(
    atlas: &AnimateAtlas,
    container: &Container,
    layers: &[AnimateTimelineLayer],
    out: &mut Vec<Job>,
) {
    for (li, layer) in layers.iter().enumerate() {
        for (fi, frame) in layer.frames.iter().enumerate() {
            for (ei, element) in frame.elements.iter().enumerate() {
                let (Some(filters), Some(symbol)) = (element.filters, &element.symbol_name) else {
                    continue;
                };
                if !is_static_symbol(atlas, symbol) {
                    continue;
                }
                out.push(Job {
                    container: container.clone(),
                    layer: li,
                    frame: fi,
                    element: ei,
                    key: bake_key(symbol, element.matrix, filters),
                });
            }
        }
    }
}

/// Box blur of a premultiplied RGBA buffer along one axis, `radius` pixels each side.
fn box_blur_axis(buf: &mut [f32], w: usize, h: usize, radius: usize, horizontal: bool) {
    if radius == 0 || w == 0 || h == 0 {
        return;
    }
    let (lines, len) = if horizontal { (h, w) } else { (w, h) };
    let index = |line: usize, i: usize| {
        if horizontal {
            (line * w + i) * 4
        } else {
            (i * w + line) * 4
        }
    };
    let norm = 1.0 / (2 * radius + 1) as f32;
    let mut line_buf = vec![[0.0_f32; 4]; len];
    for line in 0..lines {
        for (i, px) in line_buf.iter_mut().enumerate() {
            let o = index(line, i);
            px.copy_from_slice(&buf[o..o + 4]);
        }
        let mut sum = [0.0_f32; 4];
        for px in line_buf.iter().take(radius.min(len)) {
            for c in 0..4 {
                sum[c] += px[c];
            }
        }
        for i in 0..len {
            if let Some(add) = line_buf.get(i + radius) {
                for c in 0..4 {
                    sum[c] += add[c];
                }
            }
            if i > radius
                && let Some(sub) = line_buf.get(i - radius - 1)
            {
                for c in 0..4 {
                    sum[c] -= sub[c];
                }
            }
            let o = index(line, i);
            for c in 0..4 {
                buf[o + c] = (sum[c] * norm).max(0.0);
            }
        }
    }
}

/// Animate's adjust-colour filter as a 4×5 colour matrix on straight colour in `0..=1`
/// (brightness, then contrast, saturation and hue).
fn adjust_color_matrix([brightness, contrast, saturation, hue]: [f32; 4]) -> [[f32; 4]; 3] {
    let mut m = [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
    ];
    let concat = |m: &mut [[f32; 4]; 3], n: [[f32; 4]; 3]| {
        let prev = *m;
        for r in 0..3 {
            for c in 0..4 {
                let mut v = n[r][0] * prev[0][c] + n[r][1] * prev[1][c] + n[r][2] * prev[2][c];
                if c == 3 {
                    v += n[r][3];
                }
                m[r][c] = v;
            }
        }
    };
    let b = brightness.clamp(-100.0, 100.0) / 255.0;
    concat(
        &mut m,
        [[1.0, 0.0, 0.0, b], [0.0, 1.0, 0.0, b], [0.0, 0.0, 1.0, b]],
    );
    let k = 1.0 + contrast.clamp(-100.0, 100.0) / 100.0;
    let o = 0.5 * (1.0 - k);
    concat(
        &mut m,
        [[k, 0.0, 0.0, o], [0.0, k, 0.0, o], [0.0, 0.0, k, o]],
    );
    let s = saturation.clamp(-100.0, 100.0);
    let s = 1.0 + if s > 0.0 { 3.0 * s / 100.0 } else { s / 100.0 };
    let (lr, lg, lb) = (0.3086, 0.6094, 0.0820);
    let inv = 1.0 - s;
    concat(
        &mut m,
        [
            [inv * lr + s, inv * lg, inv * lb, 0.0],
            [inv * lr, inv * lg + s, inv * lb, 0.0],
            [inv * lr, inv * lg, inv * lb + s, 0.0],
        ],
    );
    let (sin, cos) = hue.clamp(-180.0, 180.0).to_radians().sin_cos();
    let (lr, lg, lb) = (0.213, 0.715, 0.072);
    concat(
        &mut m,
        [
            [
                lr + cos * (1.0 - lr) - sin * lr,
                lg - cos * lg - sin * lg,
                lb - cos * lb + sin * (1.0 - lb),
                0.0,
            ],
            [
                lr - cos * lr + sin * 0.143,
                lg + cos * (1.0 - lg) + sin * 0.140,
                lb - cos * lb - sin * 0.283,
                0.0,
            ],
            [
                lr - cos * lr - sin * (1.0 - lr),
                lg - cos * lg + sin * lg,
                lb + cos * (1.0 - lb) + sin * lb,
                0.0,
            ],
        ],
    );
    m
}

/// Rasterises `pieces`, then blurs and colour-adjusts them. Returns the sprite's pixels and
/// its top-left corner in the symbol's space.
fn render_filtered(
    pieces: &[CompositePiece],
    atlas: &AnimateAtlas,
    sheets: &[LoadedSheetPixels],
    blur_px: [u32; 2],
    quality: u8,
    adjust: Option<[f32; 4]>,
) -> Option<(Vec<u8>, [i32; 2], [u32; 2])> {
    let bbox = pieces_aabb(pieces)?;
    let radius = blur_px.map(|b| (b as usize).div_ceil(2));
    let passes = usize::from(quality.clamp(1, 3));
    let pad = radius.map(|r| (r * passes) as i32 + 1);
    let bbox = [
        bbox[0] - pad[0],
        bbox[1] - pad[1],
        bbox[2] + pad[0],
        bbox[3] + pad[1],
    ];
    let (w, h) = (bbox[2] - bbox[0], bbox[3] - bbox[1]);
    if w <= 0 || h <= 0 || w > MAX_BAKED_SIDE_PX || h > MAX_BAKED_SIDE_PX {
        return None;
    }
    let (w, h) = (w as usize, h as usize);
    // Straight colour composited source-over, then premultiplied for the blur.
    let mut buf = vec![0.0_f32; w * h * 4];
    for piece in pieces {
        rasterize_piece_to_region(piece, bbox, atlas, sheets, |idx, src| {
            let base = idx * 4;
            let sa = src[3];
            let da = buf[base + 3];
            let out_a = sa + da * (1.0 - sa);
            if out_a > 1e-6 {
                let keep = da * (1.0 - sa);
                for c in 0..3 {
                    buf[base + c] = (src[c] * sa + buf[base + c] * keep) / out_a;
                }
                buf[base + 3] = out_a;
            }
        });
    }
    for px in buf.as_chunks_mut::<4>().0 {
        let a = px[3];
        for c in px.iter_mut().take(3) {
            *c *= a;
        }
    }
    for _ in 0..passes {
        box_blur_axis(&mut buf, w, h, radius[0], true);
        box_blur_axis(&mut buf, w, h, radius[1], false);
    }
    let matrix = adjust.map(adjust_color_matrix);
    let mut out = vec![0u8; w * h * 4];
    for (src, dst) in buf
        .as_chunks::<4>()
        .0
        .iter()
        .zip(out.as_chunks_mut::<4>().0)
    {
        let a = src[3].clamp(0.0, 1.0);
        if a <= 1e-4 {
            continue;
        }
        let mut rgb = [src[0] / a, src[1] / a, src[2] / a];
        if let Some(m) = matrix {
            let [r, g, b] = rgb;
            rgb = [0, 1, 2].map(|i| m[i][0] * r + m[i][1] * g + m[i][2] * b + m[i][3]);
        }
        for c in 0..3 {
            dst[c] = (rgb[c].clamp(0.0, 1.0) * 255.0).round() as u8;
        }
        dst[3] = (a * 255.0).round() as u8;
    }
    Some((out, [bbox[0], bbox[1]], [w as u32, h as u32]))
}

fn symbol_pieces(
    atlas: &AnimateAtlas,
    indices: &HashMap<String, usize>,
    symbol: &str,
) -> Vec<CompositePiece> {
    let mut pieces = Vec::new();
    let Some(layers) = atlas.symbols.get(symbol) else {
        return pieces;
    };
    // Animate draws the first layer on top: collect bottom-up.
    for layer in layers.iter().rev().filter(|l| l.visible) {
        collect_single_layer_tick_pieces(
            atlas,
            indices,
            layer,
            0,
            [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
            [1.0; 4],
            1,
            &mut pieces,
        );
    }
    pieces
}

fn container_layers<'a>(
    atlas: &'a mut AnimateAtlas,
    container: &Container,
) -> Option<&'a mut Vec<AnimateTimelineLayer>> {
    match container {
        None => Some(&mut atlas.main_layers),
        Some(name) => atlas.symbols.get_mut(name),
    }
}

pub(super) fn bake_filtered_symbols(atlas: &mut AnimateAtlas, dir: &Path) {
    let mut jobs = Vec::new();
    collect_jobs(atlas, &None, &atlas.main_layers, &mut jobs);
    for (name, layers) in &atlas.symbols {
        collect_jobs(atlas, &Some(name.clone()), layers, &mut jobs);
    }
    if jobs.is_empty() {
        return;
    }
    let disk_count = atlas.spritemap_count.max(1);
    let Some(sheets) = load_spritemap_pixels(dir, disk_count) else {
        return;
    };
    let first_sheet = disk_count + atlas.baked_sheets.len();
    let indices: HashMap<String, usize> = atlas
        .sprites
        .iter()
        .enumerate()
        .map(|(i, s)| (s.name.clone(), i))
        .collect();

    let mut packer = ShelfPacker::new();
    let mut baked: HashMap<BakeKey, Option<(String, [i32; 2])>> = HashMap::new();
    let mut new_sprites = Vec::new();
    for job in &jobs {
        if baked.contains_key(&job.key) {
            continue;
        }
        let key = &job.key;
        let pieces = symbol_pieces(atlas, &indices, &key.symbol);
        let adjust = key.adjust_bits.map(|a| a.map(f32::from_bits));
        let placed = render_filtered(&pieces, atlas, &sheets, key.blur_px, key.quality, adjust)
            .and_then(|(rgba, origin, [w, h])| {
                let (sheet, x, y) = packer.alloc(w, h, &rgba)?;
                let name = format!("__baked_filter_{}", new_sprites.len());
                new_sprites.push(AnimateSpriteEntry {
                    name: name.clone(),
                    x,
                    y,
                    w,
                    h,
                    rotated: false,
                    spritemap_idx: first_sheet + sheet,
                });
                Some((name, origin))
            });
        baked.insert(key.clone(), placed);
    }

    for sprite in new_sprites {
        atlas
            .sprite_lookup
            .insert(sprite.name.clone(), atlas.sprites.len());
        atlas.sprites.push(sprite);
    }
    atlas.baked_sheets.extend(packer.finish());

    for job in jobs {
        let Some(Some((sprite, [ox, oy]))) = baked.get(&job.key) else {
            continue;
        };
        let element = container_layers(atlas, &job.container)
            .and_then(|layers| layers.get_mut(job.layer))
            .and_then(|layer| layer.frames.get_mut(job.frame))
            .and_then(|frame| frame.elements.get_mut(job.element));
        if let Some(element) = element {
            *element = AnimateElement {
                symbol_name: None,
                sprite_name: Some(sprite.clone()),
                bitmap_fallback: None,
                matrix: mul_affine(element.matrix, [1.0, 0.0, 0.0, 1.0, *ox as f32, *oy as f32]),
                first_frame: 0,
                last_frame: -1,
                loop_mode: "LP".to_string(),
                movie_clip: false,
                color: element.color,
                filters: None,
            };
        }
    }
}
