//! Flixel-style sprites of the results screen: placed by their top-left corner in screen
//! pixels, optionally cut off left of a screen x (the original game's left mask).

use std::collections::HashMap;
use std::sync::Arc;

use bevy::prelude::*;

use crate::animations::sparrow::SparrowFrame;
use crate::animations::{
    AnimationController, BaseAnimationData, SparrowAtlas, add_sparrow_animations,
};
use crate::mods::ModRegistry;
use crate::ui::menu_shared::flixel_to_bevy_tl;

/// A loaded Sparrow sheet (PNG + XML) that several sprites can share.
pub(crate) struct SparrowSheet {
    pub texture: Handle<Image>,
    pub layout: Handle<TextureAtlasLayout>,
    pub atlas: SparrowAtlas,
    pub indices: HashMap<String, usize>,
    /// Untrimmed size of the first frame.
    pub canvas: [f32; 2],
    /// Per atlas index: top-left of the trimmed frame inside its untrimmed canvas.
    pub frame_offsets: Arc<Vec<[f32; 2]>>,
}

impl SparrowSheet {
    /// Loads `<rel>.png` + `<rel>.xml` (`rel` may end in `.png`).
    pub(crate) fn load(
        mods: &ModRegistry,
        asset_server: &AssetServer,
        layouts: &mut Assets<TextureAtlasLayout>,
        rel: &str,
    ) -> Option<Self> {
        let rel = rel.trim().trim_end_matches(".png");
        let img_path = mods.resolve_file(&format!("{rel}.png"))?;
        let atlas = SparrowAtlas::from_file(img_path.with_extension("xml")).ok()?;
        Some(Self::of_atlas(
            mods,
            asset_server,
            layouts,
            &img_path,
            atlas,
        ))
    }

    /// `<rel>.png` as a sheet with one frame, `idle`: a static image where an animated sheet
    /// is optional. `None` when it is missing or not a PNG.
    pub(crate) fn load_static(
        mods: &ModRegistry,
        asset_server: &AssetServer,
        layouts: &mut Assets<TextureAtlasLayout>,
        rel: &str,
    ) -> Option<Self> {
        let rel_png = format!("{}.png", rel.trim().trim_end_matches(".png"));
        let img_path = mods.resolve_file(&rel_png)?;
        let size = crate::ui::genesis_style::png_size(mods, &rel_png)?;
        let (width, height) = (size.x as u32, size.y as u32);
        let atlas = SparrowAtlas {
            image_path: rel_png,
            width,
            height,
            frames: vec![SparrowFrame {
                name: "idle".to_string(),
                x: 0,
                y: 0,
                width,
                height,
                frame_x: 0,
                frame_y: 0,
                frame_width: width,
                frame_height: height,
                rotated: false,
            }],
        };
        Some(Self::of_atlas(
            mods,
            asset_server,
            layouts,
            &img_path,
            atlas,
        ))
    }

    fn of_atlas(
        mods: &ModRegistry,
        asset_server: &AssetServer,
        layouts: &mut Assets<TextureAtlasLayout>,
        img_path: &std::path::Path,
        atlas: SparrowAtlas,
    ) -> Self {
        let canvas = atlas
            .frames
            .first()
            .map(|f| {
                let (w, h) = if f.rotated {
                    (f.height, f.width)
                } else {
                    (f.width, f.height)
                };
                [f.frame_width.max(w) as f32, f.frame_height.max(h) as f32]
            })
            .unwrap_or([1.0, 1.0]);
        let (layout, indices) = atlas.build_layout();
        let mut offsets = vec![[0.0, 0.0]; layout.textures.len()];
        for f in &atlas.frames {
            if let Some(slot) = indices.get(&f.name).and_then(|&i| offsets.get_mut(i)) {
                *slot = [-f.frame_x as f32, -f.frame_y as f32];
            }
        }
        let texture = crate::core::render::texture_quality::load_texture(
            asset_server,
            mods.to_asset_server_path(img_path),
            crate::core::render::texture_quality::TextureLoad::atlas(false),
        );
        Self {
            texture,
            layout: layouts.add(layout),
            atlas,
            indices,
            canvas,
            frame_offsets: Arc::new(offsets),
        }
    }

    /// Non-looping 24 fps animations, each `(name, frame name prefix)`.
    pub(crate) fn controller(&self, anims: &[(&str, &str)]) -> AnimationController {
        let defs: Vec<BaseAnimationData> = anims
            .iter()
            .map(|(name, prefix)| BaseAnimationData {
                name: (*name).to_string(),
                prefix: (*prefix).to_string(),
                frame_rate: 24.0,
                looped: false,
                ..Default::default()
            })
            .collect();
        let mut ctrl = AnimationController::default();
        add_sparrow_animations(&self.atlas, &self.indices, &mut ctrl, &defs);
        ctrl
    }

    /// One non-looping 24 fps animation with every frame, sorted by name (an empty prefix).
    pub(crate) fn all_frames_controller(&self, name: &str) -> AnimationController {
        let mut frames: Vec<_> = self
            .atlas
            .frames
            .iter()
            .filter_map(|f| self.indices.get(&f.name).map(|&idx| (f, idx)))
            .collect();
        frames.sort_by(|a, b| a.0.name.cmp(&b.0.name));
        let mut ctrl = AnimationController::default();
        ctrl.add_anim_frames(
            name,
            frames.iter().map(|(_, idx)| *idx).collect(),
            frames.iter().map(|(f, _)| f.trim_center_offset()).collect(),
            frames.iter().map(|(f, _)| f.rotated).collect(),
            24.0,
            false,
        );
        ctrl
    }

    /// A [`FlxSparrow`] of this sheet at `top_left`.
    pub(crate) fn placement(&self, top_left: [f32; 2], z: f32) -> FlxSparrow {
        FlxSparrow {
            top_left,
            origin: [self.canvas[0] * 0.5, self.canvas[1] * 0.5],
            frame_offsets: Arc::clone(&self.frame_offsets),
            scale: 1.0,
            z,
            color: Color::WHITE,
            clip_left_x: None,
        }
    }

    pub(crate) fn sprite(&self) -> Sprite {
        Sprite::from_atlas_image(
            self.texture.clone(),
            TextureAtlas {
                layout: self.layout.clone(),
                index: 0,
            },
        )
    }
}

/// An animated Sparrow sprite placed like a Flixel sprite: each frame's untrimmed canvas
/// at `top_left`, scaled around `origin` (half the first frame's canvas).
#[derive(Component, Debug, Clone)]
pub(crate) struct FlxSparrow {
    pub top_left: [f32; 2],
    pub origin: [f32; 2],
    pub frame_offsets: Arc<Vec<[f32; 2]>>,
    pub scale: f32,
    pub z: f32,
    pub color: Color,
    /// Pixels left of this screen x are not drawn.
    pub clip_left_x: Option<f32>,
}

/// A still image placed like a Flixel sprite.
#[derive(Component, Debug, Clone)]
pub(crate) struct FlxImage {
    pub top_left: [f32; 2],
    pub size: [f32; 2],
    pub z: f32,
    pub color: Color,
    pub clip_left_x: Option<f32>,
}

/// Visible part of a `width`-wide sprite whose left edge is at screen x `left` (at `scale`)
/// when everything left of `clip_x` is cut: `None` when nothing is cut, `Some(width)` when
/// all of it is.
pub(crate) fn left_cut(left: f32, width: f32, scale: f32, clip_x: Option<f32>) -> Option<f32> {
    let clip_x = clip_x?;
    let cut = (clip_x - left) / scale.max(1e-4);
    (cut > 0.0).then(|| cut.min(width))
}

/// Places [`FlxSparrow`] sprites and steps their animations.
pub(crate) fn sync_flx_sparrows(
    time: Res<Time>,
    layouts: Res<Assets<TextureAtlasLayout>>,
    mut sprites: Query<(
        &FlxSparrow,
        &mut AnimationController,
        &mut Sprite,
        &mut Transform,
    )>,
) {
    let dt = time.delta_secs().min(0.1);
    for (flx, mut ctrl, mut sprite, mut tf) in &mut sprites {
        ctrl.update(dt, None);
        let Some(index) = ctrl.current_atlas_index() else {
            continue;
        };
        let rotated = ctrl.current_frame_rotated();
        let Some(rect) = sprite
            .texture_atlas
            .as_ref()
            .and_then(|a| layouts.get(&a.layout))
            .and_then(|l| l.textures.get(index))
            .map(|r| r.size().as_vec2())
        else {
            continue;
        };
        if let Some(atlas) = sprite.texture_atlas.as_mut()
            && atlas.index != index
        {
            atlas.index = index;
        }
        let size = if rotated {
            Vec2::new(rect.y, rect.x)
        } else {
            rect
        };
        let off = flx.frame_offsets.get(index).copied().unwrap_or([0.0, 0.0]);
        let s = flx.scale;
        let [ox, oy] = flx.origin;
        let cx = flx.top_left[0] + ox + s * (off[0] + size.x * 0.5 - ox);
        let cy = flx.top_left[1] + oy + s * (off[1] + size.y * 0.5 - oy);
        let mut translation = flixel_to_bevy_tl(cx, cy, flx.z);
        let mut scale = Vec3::new(s, s, 1.0);
        let mut sub_rect = None;
        if !rotated {
            match left_cut(cx - size.x * s * 0.5, size.x, s, flx.clip_left_x) {
                Some(cut) if cut >= size.x => scale = Vec3::ZERO,
                Some(cut) => {
                    sub_rect = Some(Rect::new(cut, 0.0, size.x, size.y));
                    translation.x += cut * s * 0.5;
                }
                None => {}
            }
        }
        tf.translation = translation;
        tf.scale = scale;
        tf.rotation = if rotated {
            Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)
        } else {
            Quat::IDENTITY
        };
        if sprite.rect != sub_rect {
            sprite.rect = sub_rect;
        }
        if sprite.color != flx.color {
            sprite.color = flx.color;
        }
    }
}

/// Places [`FlxImage`] sprites.
pub(crate) fn sync_flx_images(mut images: Query<(&FlxImage, &mut Sprite, &mut Transform)>) {
    for (img, mut sprite, mut tf) in &mut images {
        let [w, h] = img.size;
        let mut translation =
            flixel_to_bevy_tl(img.top_left[0] + w * 0.5, img.top_left[1] + h * 0.5, img.z);
        let mut scale = Vec3::ONE;
        let mut sub_rect = None;
        match left_cut(img.top_left[0], w, 1.0, img.clip_left_x) {
            Some(cut) if cut >= w => scale = Vec3::ZERO,
            Some(cut) => {
                sub_rect = Some(Rect::new(cut, 0.0, w, h));
                translation.x += cut * 0.5;
            }
            None => {}
        }
        tf.translation = translation;
        tf.scale = scale;
        if sprite.rect != sub_rect {
            sprite.rect = sub_rect;
        }
        if sprite.color != img.color {
            sprite.color = img.color;
        }
    }
}
