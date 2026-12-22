//! Black wipe between menu screens (V-Slice `BlackScreen(Fade(North), Fade(South))`).
//!
//! A black sheet with a soft edge rises from the bottom until it covers the screen, stays while
//! the next screen loads (see [`ScreenFade::hold`]) and leaves through the top. The screens stay
//! in charge of what happens behind it: `main_menu` switches once [`ScreenFade::is_covered`].

use bevy::asset::RenderAssetUsages;
use bevy::image::Image;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::sprite::Anchor;

use crate::utils::constants::{SCREEN_HEIGHT, SCREEN_WIDTH};

/// Seconds each half of the wipe takes.
const WIPE_S: f32 = 0.5;
/// Above every menu sprite, at the level of the shared flash.
const Z_FADE: f32 = 899.0;
/// Rows of the generated soft edge.
const EDGE_ROWS: u32 = 256;

#[derive(Debug, Default, Clone, Copy, PartialEq)]
enum Phase {
    #[default]
    Idle,
    Covering(f32),
    Covered,
    Revealing(f32),
}

/// State of the wipe.
#[derive(Resource, Debug, Default)]
pub(crate) struct ScreenFade {
    phase: Phase,
    held: bool,
}

/// Flixel y of the solid half and of the soft edge, and whether the edge is upside down
/// (opaque at its top).
pub(crate) type WipePose = (f32, f32, bool);

impl ScreenFade {
    /// Starts covering the screen; does nothing while it is already covering or covered.
    pub(crate) fn start(&mut self) {
        if !self.blocks_input() {
            self.phase = Phase::Covering(0.0);
        }
    }

    /// Covers the screen at once and keeps it covered until [`Self::release`].
    pub(crate) fn hold(&mut self) {
        self.phase = Phase::Covered;
        self.held = true;
    }

    /// Lets a covered screen be revealed.
    pub(crate) fn release(&mut self) {
        self.held = false;
    }

    pub(crate) fn is_covered(&self) -> bool {
        self.phase == Phase::Covered
    }

    /// True until the next screen starts to show.
    pub(crate) fn blocks_input(&self) -> bool {
        matches!(self.phase, Phase::Covering(_) | Phase::Covered)
    }

    pub(crate) fn step(&mut self, dt_s: f32) {
        self.phase = match self.phase {
            Phase::Covering(s) if s + dt_s >= WIPE_S => Phase::Covered,
            Phase::Covering(s) => Phase::Covering(s + dt_s),
            Phase::Covered if !self.held => Phase::Revealing(0.0),
            Phase::Revealing(s) if s + dt_s >= WIPE_S => Phase::Idle,
            Phase::Revealing(s) => Phase::Revealing(s + dt_s),
            same => same,
        };
    }

    /// Where the sheet is; `None` when nothing covers the screen.
    pub(crate) fn pose(&self) -> Option<WipePose> {
        // The sheet is two screens tall and moves two screens in each half.
        let travel = |s: f32| SCREEN_HEIGHT * 2.0 * (s / WIPE_S).clamp(0.0, 1.0);
        match self.phase {
            Phase::Idle => None,
            Phase::Covering(s) => {
                let top = SCREEN_HEIGHT - travel(s);
                Some((top + SCREEN_HEIGHT, top, false))
            }
            Phase::Covered => Some((0.0, SCREEN_HEIGHT, true)),
            Phase::Revealing(s) => {
                let top = -travel(s);
                Some((top, top + SCREEN_HEIGHT, true))
            }
        }
    }
}

#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FadePart {
    Solid,
    Edge,
}

/// One-pixel-wide black gradient, transparent at the top.
fn edge_image() -> Image {
    let data = (0..EDGE_ROWS)
        .flat_map(|row| [0, 0, 0, (row * 255 / (EDGE_ROWS - 1)) as u8])
        .collect();
    Image::new(
        Extent3d {
            width: 1,
            height: EDGE_ROWS,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// Advances the wipe and draws it over the menu camera.
pub(crate) fn tick_screen_fade_system(
    time: Res<Time>,
    mut commands: Commands,
    mut fade: ResMut<ScreenFade>,
    images: Option<ResMut<Assets<Image>>>,
    mut parts: Query<(Entity, &FadePart, &mut Transform, &mut Sprite)>,
    cams: Query<&Transform, (With<Camera2d>, With<IsDefaultUiCamera>, Without<FadePart>)>,
) {
    if fade.phase == Phase::Idle {
        for (entity, ..) in &parts {
            commands.entity(entity).despawn();
        }
        return;
    }
    fade.step(time.delta_secs().min(0.1));
    let Some((solid_y, edge_y, flipped)) = fade.pose() else {
        return;
    };
    let cam = cams
        .iter()
        .next()
        .map_or(Vec2::ZERO, |tf| tf.translation.truncate());
    let place = |part: FadePart| {
        let y = match part {
            FadePart::Solid => solid_y,
            FadePart::Edge => edge_y,
        };
        Vec3::new(cam.x, cam.y + SCREEN_HEIGHT * 0.5 - y, Z_FADE)
    };
    if parts.is_empty() {
        let Some(mut images) = images else {
            return;
        };
        // Wider than the screen and overlapping by a pixel, so no seam or border shows.
        let size = Vec2::new(SCREEN_WIDTH * 2.0, SCREEN_HEIGHT + 1.0);
        for part in [FadePart::Solid, FadePart::Edge] {
            let mut sprite = match part {
                FadePart::Solid => Sprite::from_color(Color::BLACK, size),
                FadePart::Edge => Sprite {
                    custom_size: Some(size),
                    ..Sprite::from_image(images.add(edge_image()))
                },
            };
            sprite.flip_y = flipped && part == FadePart::Edge;
            commands.spawn((
                sprite,
                Anchor::TOP_CENTER,
                Transform::from_translation(place(part)),
                part,
            ));
        }
        return;
    }
    for (_, part, mut transform, mut sprite) in &mut parts {
        transform.translation = place(*part);
        sprite.flip_y = flipped && *part == FadePart::Edge;
    }
}
