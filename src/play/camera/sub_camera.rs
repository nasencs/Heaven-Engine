use bevy::camera::Viewport;
use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::utils::constants::{SCREEN_HEIGHT, SCREEN_WIDTH};

/// Secondary / picture-in-picture camera rendered into a logical rectangle of the 1280x720
/// virtual screen. Never carries `IsDefaultUiCamera`.
#[derive(Component, Debug, Clone)]
pub struct SubCamera {
    pub id: String,
    /// Logical viewport rectangle `[x, y, width, height]` in 1280x720 coordinates.
    pub viewport_logical: [f32; 4],
    pub zoom: f32,
    pub angle_deg: f32,
    pub pos: [f32; 2],
    /// Render layer index (e.g. `0` = world/stage, `1` = HUD, `2` = overlay).
    pub layer: u8,
    /// Camera draw order relative to other cameras.
    pub order: isize,
}

/// Maps a logical `[x, y, width, height]` rectangle in 1280x720 coordinates to physical
/// `(origin, size)` viewport coordinates clamped to `window_physical`.
///
/// Returns `None` if the window or rectangle is empty, or if clamping produces zero area.
pub fn logical_to_physical_viewport(
    rect: [f32; 4],
    window_physical: [u32; 2],
) -> Option<(UVec2, UVec2)> {
    let [win_w, win_h] = window_physical;
    if win_w == 0 || win_h == 0 || rect[2] <= 0.0 || rect[3] <= 0.0 {
        return None;
    }

    let win_w_f = win_w as f32;
    let win_h_f = win_h as f32;
    let sx = win_w_f / SCREEN_WIDTH;
    let sy = win_h_f / SCREEN_HEIGHT;

    let x0 = (rect[0] * sx).round().clamp(0.0, win_w_f) as u32;
    let y0 = (rect[1] * sy).round().clamp(0.0, win_h_f) as u32;
    let x1 = ((rect[0] + rect[2]) * sx).round().clamp(0.0, win_w_f) as u32;
    let y1 = ((rect[1] + rect[3]) * sy).round().clamp(0.0, win_h_f) as u32;

    if x1 <= x0 || y1 <= y0 {
        return None;
    }

    Some((UVec2::new(x0, y0), UVec2::new(x1 - x0, y1 - y0)))
}

/// Spawns a secondary / picture-in-picture `Camera2d` with a clamped physical viewport.
///
/// Deliberately does **not** attach `IsDefaultUiCamera`.
#[allow(clippy::too_many_arguments)] // Plain camera settings from one script call; a struct would only rename them.
pub fn spawn_sub_camera(
    commands: &mut Commands,
    id: String,
    rect: [f32; 4],
    zoom: f32,
    pos: [f32; 2],
    layer: u8,
    order: isize,
    window_physical: [u32; 2],
) -> Entity {
    let viewport = logical_to_physical_viewport(rect, window_physical).map(
        |(physical_position, physical_size)| Viewport {
            physical_position,
            physical_size,
            ..default()
        },
    );
    let scale = 1.0 / zoom.max(0.05);

    let is_active = viewport.is_some();
    commands
        .spawn((
            Camera2d,
            Camera {
                order,
                viewport,
                is_active,
                clear_color: ClearColorConfig::None,
                ..default()
            },
            Msaa::Off,
            RenderLayers::layer(layer as usize),
            Transform::from_xyz(pos[0], pos[1], 0.0),
            Projection::from(OrthographicProjection {
                scale,
                ..OrthographicProjection::default_2d()
            }),
            SubCamera {
                id,
                viewport_logical: rect,
                zoom,
                angle_deg: 0.0,
                pos,
                layer,
                order,
            },
        ))
        .id()
}

/// Keeps every [`SubCamera`]'s physical `Viewport`, `Projection`, `Transform`, draw order, and
/// `RenderLayers` synchronized with its logical fields and the primary window size.
pub fn sync_sub_camera_viewports_system(
    windows: Query<&Window, With<PrimaryWindow>>,
    play_state: Option<Res<crate::play::scene::PlayState>>,
    mut sub_cameras: Query<(
        &SubCamera,
        &mut Camera,
        &mut Projection,
        &mut Transform,
        &mut RenderLayers,
    )>,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    let window_physical = [window.physical_width(), window.physical_height()];

    for (sub, mut camera, mut projection, mut transform, mut render_layers) in &mut sub_cameras {
        let next_viewport = logical_to_physical_viewport(sub.viewport_logical, window_physical)
            .map(|(physical_position, physical_size)| Viewport {
                physical_position,
                physical_size,
                ..default()
            });
        // CRITICAL: when offscreen/viewport is `None`, Bevy renders fullscreen if `is_active`
        // remains `true`.
        let should_be_active = next_viewport.is_some();
        if camera.is_active != should_be_active {
            camera.is_active = should_be_active;
        }
        let viewport_changed = match (&camera.viewport, &next_viewport) {
            (Some(cur), Some(next)) => {
                cur.physical_position != next.physical_position
                    || cur.physical_size != next.physical_size
            }
            (None, None) => false,
            _ => true,
        };
        if viewport_changed {
            camera.viewport = next_viewport;
        }
        if camera.order != sub.order {
            camera.order = sub.order;
        }

        let (target_pos, target_scale) = if let Some(state) = play_state.as_deref() {
            let cam_scroll_x = state.camera.follow_point[0] as f32 - SCREEN_WIDTH * 0.5;
            let cam_scroll_y = state.camera.follow_point[1] as f32 - SCREEN_HEIGHT * 0.5;
            let stage_zoom =
                (state.camera.current_zoom * state.camera.bop_multiplier).max(0.05) as f32;
            let cam_center_x = cam_scroll_x + SCREEN_WIDTH * 0.5;
            let cam_center_y = cam_scroll_y + SCREEN_HEIGHT * 0.5;
            let bevy_x = (sub.pos[0] - cam_center_x) * stage_zoom;
            let bevy_y = -(sub.pos[1] - cam_center_y) * stage_zoom;
            (
                Vec3::new(bevy_x, bevy_y, 0.0),
                stage_zoom / sub.zoom.max(0.05),
            )
        } else {
            (
                Vec3::new(sub.pos[0], sub.pos[1], 0.0),
                1.0 / sub.zoom.max(0.05),
            )
        };
        if let Projection::Orthographic(ref mut ortho) = *projection
            && (ortho.scale - target_scale).abs() > 1e-5
        {
            ortho.scale = target_scale;
        }

        if transform.translation != target_pos {
            transform.translation = target_pos;
        }
        let target_rot = Quat::from_rotation_z(sub.angle_deg.to_radians());
        if transform.rotation != target_rot {
            transform.rotation = target_rot;
        }

        let target_layer = RenderLayers::layer(sub.layer as usize);
        if *render_layers != target_layer {
            *render_layers = target_layer;
        }
    }
}
