//! Shared helpers for the Genesis-style menu screens (Freeplay, Story Mode, Options):
//! VCR text, flat rectangles, Flixel-style top-left placement and small math helpers.

use std::io::Read;

use bevy::prelude::*;
use bevy::sprite::Anchor;
use bevy::text::Justify;

use crate::mods::ModRegistry;
use crate::utils::constants::{FONT_VCR_OSD_MONO, SCREEN_HEIGHT, SCREEN_WIDTH};

/// Default week colour (`#F9CF51`) used when a level has no background.
pub const DEFAULT_WEEK_COLOR: &str = "#F9CF51";
/// Cyan accent of the Genesis UI.
pub const ACCENT_CYAN: Color = Color::srgb(0.0, 1.0, 1.0);
/// Track list pink (`#E55777`).
pub const TRACKS_PINK: Color = Color::srgb(229.0 / 255.0, 87.0 / 255.0, 119.0 / 255.0);

/// Loads the VCR OSD Mono font through the mod layers.
pub fn vcr_font(mods: &ModRegistry, asset_server: &AssetServer) -> Handle<Font> {
    let path = mods
        .resolve_asset_server_path(FONT_VCR_OSD_MONO)
        .unwrap_or_else(|| FONT_VCR_OSD_MONO.to_string());
    asset_server.load(path)
}

/// Converts a Flixel position (top-left origin, y down) to Bevy world space (centre origin, y up).
#[inline]
pub fn flx(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x - SCREEN_WIDTH * 0.5, SCREEN_HEIGHT * 0.5 - y, z)
}

/// Moves a centre-anchored sprite's centre so its edges land on whole pixels. A sprite with an
/// odd size centred on a whole pixel straddles pixel boundaries, and bilinear filtering then
/// blurs it by half a texel; Flixel places sprites by their top-left corner and avoids that.
#[inline]
pub fn pixel_snapped_center(center: f32, size: f32) -> f32 {
    (center - size * 0.5).round() + size * 0.5
}

/// Frame-rate independent version of Phaser's `Linear(a, b, delta_ms * k)` step.
#[inline]
pub fn lerp_factor(dt_s: f32, per_ms: f32) -> f32 {
    (dt_s * 1000.0 * per_ms).clamp(0.0, 1.0)
}

/// Text bundle in VCR, placed in Bevy world space.
pub fn vcr_text(
    font: &Handle<Font>,
    value: impl Into<String>,
    size: f32,
    color: Color,
    anchor: Anchor,
    justify: Justify,
    pos: Vec3,
) -> impl Bundle {
    (
        Text2d::new(value.into()),
        TextFont {
            font: font.clone().into(),
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(color),
        TextLayout::justify(justify),
        anchor,
        Transform::from_translation(pos),
        Visibility::Visible,
    )
}

/// Flat coloured rectangle given by its Flixel top-left corner and size.
pub fn rect_tl(x: f32, y: f32, w: f32, h: f32, z: f32, color: Color) -> impl Bundle {
    (
        Sprite::from_color(color, Vec2::new(w, h)),
        Anchor::TOP_LEFT,
        Transform::from_translation(flx(x, y, z)),
        Visibility::Visible,
    )
}

/// Parses `#RRGGBB` (also `0xRRGGBB` or without prefix) into sRGB components.
pub fn parse_hex_rgb(raw: &str) -> Option<[f32; 3]> {
    let hex = raw
        .trim()
        .trim_start_matches('#')
        .trim_start_matches("0x")
        .trim_start_matches("0X");
    if hex.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(hex, 16).ok()?;
    Some([
        ((v >> 16) & 0xFF) as f32 / 255.0,
        ((v >> 8) & 0xFF) as f32 / 255.0,
        (v & 0xFF) as f32 / 255.0,
    ])
}

/// Week colour from a level background string, falling back to [`DEFAULT_WEEK_COLOR`].
pub fn week_rgb(raw: &str) -> [f32; 3] {
    parse_hex_rgb(raw)
        .or_else(|| parse_hex_rgb(DEFAULT_WEEK_COLOR))
        .unwrap_or([1.0, 0.8, 0.3])
}

/// Moves `current` towards `target` by `t` per channel.
pub fn lerp_rgb(current: [f32; 3], target: [f32; 3], t: f32) -> [f32; 3] {
    [
        current[0] + (target[0] - current[0]) * t,
        current[1] + (target[1] - current[1]) * t,
        current[2] + (target[2] - current[2]) * t,
    ]
}

/// Reads the pixel size of a PNG from its header without decoding it, so layouts can be
/// computed for GPU-only textures (whose `Image` never stays in the main world).
pub fn png_size(mods: &ModRegistry, rel_png: &str) -> Option<Vec2> {
    let path = mods.resolve_file(rel_png)?;
    let mut header = [0u8; 24];
    std::fs::File::open(path)
        .ok()?
        .read_exact(&mut header)
        .ok()?;
    if &header[1..4] != b"PNG" || &header[12..16] != b"IHDR" {
        return None;
    }
    let w = u32::from_be_bytes([header[16], header[17], header[18], header[19]]);
    let h = u32::from_be_bytes([header[20], header[21], header[22], header[23]]);
    Some(Vec2::new(w as f32, h as f32))
}

/// Loads a non-atlas menu image (GPU-only) through the mod layers.
pub fn load_menu_image(mods: &ModRegistry, asset_server: &AssetServer, rel: &str) -> Handle<Image> {
    let path = mods
        .resolve_asset_server_path(rel)
        .unwrap_or_else(|| rel.to_string());
    crate::play::characters::asset_cache::load_gpu_only_texture(asset_server, path, false)
}
