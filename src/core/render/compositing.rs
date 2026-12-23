//! Alpha compositing on gamma-encoded colour, as OpenFL / Flixel (and so V-Slice) blend.

use bevy::camera::CompositingSpace;
use bevy::prelude::*;

/// Gives every 2D camera [`CompositingSpace::Srgb`].
///
/// Flash and OpenFL blend the stored sRGB values. Bevy blends in linear light by default, where
/// a half-transparent black layer darkens far less (a fade at 50 % leaves about 73 % of the
/// brightness), so fades, shadows and translucent overlays came out lighter than in V-Slice.
/// Cameras stacked on one target must agree on the space, so every camera gets it.
pub struct SrgbCompositingPlugin;

impl Plugin for SrgbCompositingPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PostUpdate, use_srgb_compositing);
    }
}

pub(crate) fn use_srgb_compositing(
    mut commands: Commands,
    cameras: Query<Entity, (With<Camera2d>, Without<CompositingSpace>)>,
) {
    for entity in &cameras {
        commands.entity(entity).insert(CompositingSpace::Srgb);
    }
}
