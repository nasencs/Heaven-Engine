//! Masks of what the stage draws above each blend overlay.
//!
//! `StageBlendPostPlugin` blends `overlay` / `hardlight` / `add` props over the finished stage
//! image, but in V-Slice such a prop only covers what is drawn below it: characters and props
//! with a higher z are not lit. For every active overlay a mask camera renders, with the stage
//! camera's view, only what lies above the overlay's z (its projection's far plane cuts the
//! rest) into an offscreen image; the post pass leaves the covered pixels unblended.

use bevy::camera::{RenderTarget, visibility::RenderLayers};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;

use crate::play::PauseOverlayCamera;
use crate::play::camera::hud::{HudCamera, OverlayCamera};
use crate::play::characters::behavior::CompositeRtCamera;
use crate::play::scene::PlayState;
use crate::play::stage::StagePropVisual;
use crate::play::types::PlayPhase;
use crate::ui::{LoadingOverlayCamera, SoundTrayOverlayCamera};

use super::stage_blend_post::{MAX_STAGE_POST_OVERLAYS, StagePostOverlayProp};

/// Gap above the overlay's z so the overlay itself (and props on its layer) stay unmasked.
const MASK_Z_EPSILON: f32 = 1.0e-3;
/// Camera order of slot 0's mask: after the composite render targets (order <= -10), whose
/// images the masks draw, and before the stage camera (order 0) that reads them.
const MASK_CAMERA_ORDER: isize = -1 - MAX_STAGE_POST_OVERLAYS as isize;

/// An offscreen camera that renders what lies above one blend overlay.
#[derive(Component, Debug, Clone, Copy)]
pub struct StageOverlayMaskCamera {
    pub slot: usize,
    /// World z of the overlay; the mask holds only what is drawn above it.
    pub above_z: f32,
}

/// The mask image of each overlay slot, in the order `sync_stage_blend_post` fills its slots.
#[derive(Resource, Default, Debug)]
pub struct StageOverlayMasks {
    pub images: [Option<Handle<Image>>; MAX_STAGE_POST_OVERLAYS],
    size: UVec2,
}

type StageCameraFilter = (
    With<Camera2d>,
    With<IsDefaultUiCamera>,
    Without<StageOverlayMaskCamera>,
    Without<HudCamera>,
    Without<OverlayCamera>,
    Without<PauseOverlayCamera>,
    Without<LoadingOverlayCamera>,
    Without<SoundTrayOverlayCamera>,
    Without<CompositeRtCamera>,
);

/// The world z of the overlays `sync_stage_blend_post` composites, slot by slot: visible ones
/// sorted by their layer, at most [`MAX_STAGE_POST_OVERLAYS`].
pub(crate) fn active_overlay_zs<'a>(
    overlays: impl Iterator<Item = (&'a StagePropVisual, &'a Sprite, f32)>,
) -> Vec<f32> {
    let mut active: Vec<(f32, f32)> = overlays
        .filter(|(vis, sprite, _)| vis.visible && sprite.color.alpha() > 0.0001)
        .map(|(vis, _, z)| (vis.z_layer, z))
        .collect();
    active.sort_by(|a, b| a.0.total_cmp(&b.0));
    active
        .into_iter()
        .take(MAX_STAGE_POST_OVERLAYS)
        .map(|(_, z)| z)
        .collect()
}

/// Spawns, resizes and despawns the mask cameras for the active overlays.
#[allow(clippy::type_complexity)]
pub fn sync_stage_overlay_masks(
    mut commands: Commands,
    state: Res<PlayState>,
    mut masks: ResMut<StageOverlayMasks>,
    mut images: ResMut<Assets<Image>>,
    overlays: Query<(&StagePropVisual, &Sprite, &GlobalTransform), With<StagePostOverlayProp>>,
    stage_cameras: Query<(&Camera, Option<&RenderLayers>), StageCameraFilter>,
    mut mask_cameras: Query<(Entity, &mut StageOverlayMaskCamera)>,
) {
    let zs = if matches!(state.phase, PlayPhase::Loading) && !state.shader_warmup {
        Vec::new()
    } else {
        active_overlay_zs(
            overlays
                .iter()
                .map(|(vis, sprite, tf)| (vis, sprite, tf.translation().z)),
        )
    };
    let stage = stage_cameras.iter().next();
    let size = stage
        .and_then(|(camera, _)| camera.physical_target_size())
        .filter(|s| s.x > 0 && s.y > 0);
    let (Some(size), Some((_, layers))) = (size.filter(|_| !zs.is_empty()), stage) else {
        for (entity, _) in &mut mask_cameras {
            commands.entity(entity).despawn();
        }
        *masks = StageOverlayMasks::default();
        return;
    };

    if masks.size != size {
        masks.images = Default::default();
        masks.size = size;
        for (entity, _) in &mut mask_cameras {
            commands.entity(entity).despawn();
        }
    }
    let mut existing = [None; MAX_STAGE_POST_OVERLAYS];
    for (entity, mut cam) in &mut mask_cameras {
        match zs.get(cam.slot) {
            Some(&z) if masks.size == size && masks.images[cam.slot].is_some() => {
                cam.above_z = z;
                existing[cam.slot] = Some(entity);
            }
            _ => {
                commands.entity(entity).despawn();
                if let Some(slot) = masks.images.get_mut(cam.slot) {
                    *slot = None;
                }
            }
        }
    }
    for (slot, &z) in zs.iter().enumerate() {
        if existing[slot].is_some() {
            continue;
        }
        let image = images.add(Image::new_target_texture(
            size.x,
            size.y,
            TextureFormat::Rgba8UnormSrgb,
            None,
        ));
        masks.images[slot] = Some(image.clone());
        commands.spawn((
            Camera2d,
            Camera {
                order: MASK_CAMERA_ORDER + slot as isize,
                clear_color: ClearColorConfig::Custom(Color::NONE),
                ..default()
            },
            RenderTarget::from(image),
            Msaa::Off,
            Tonemapping::None,
            layers.cloned().unwrap_or_default(),
            StageOverlayMaskCamera { slot, above_z: z },
        ));
    }
    for slot in zs.len()..MAX_STAGE_POST_OVERLAYS {
        masks.images[slot] = None;
    }
}

/// The far-plane distance that keeps only what lies above `above_z` for a camera at `camera_z`
/// (an orthographic camera sees world z in `[camera_z - far, camera_z - near]`), or `None` when
/// nothing above it is in view.
pub(crate) fn mask_far_plane(camera_z: f32, near: f32, above_z: f32) -> Option<f32> {
    let far = camera_z - above_z - MASK_Z_EPSILON;
    (far > near).then_some(far)
}

/// Gives every mask camera the stage camera's view this frame, cut at its overlay's z.
#[allow(clippy::type_complexity)]
pub fn follow_stage_camera_with_masks(
    stage_cameras: Query<(&Transform, &Projection), StageCameraFilter>,
    mut mask_cameras: Query<
        (
            &StageOverlayMaskCamera,
            &mut Camera,
            &mut Transform,
            &mut Projection,
        ),
        Without<IsDefaultUiCamera>,
    >,
) {
    let Some((stage_tf, stage_proj)) = stage_cameras.iter().next() else {
        return;
    };
    for (mask, mut camera, mut tf, mut proj) in &mut mask_cameras {
        *tf = *stage_tf;
        let mut view = stage_proj.clone();
        let far = match &mut view {
            Projection::Orthographic(ortho) => {
                mask_far_plane(stage_tf.translation.z, ortho.near, mask.above_z).map(|far| {
                    ortho.far = far;
                })
            }
            _ => None,
        };
        camera.is_active = far.is_some();
        *proj = view;
    }
}
