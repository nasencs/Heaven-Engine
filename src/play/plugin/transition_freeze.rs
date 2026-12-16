//! Story Mode song-to-song transitions without the empty (grey) window in between.
//!
//! When a week moves to its next song, the finished song's scene is torn down and the next one
//! loads silently (no loading screen), which used to leave the window showing only the clear
//! colour for as long as the load took. Instead the last frame of the finished song is captured
//! (`Screenshot`), drawn full-window on its own camera, and kept until the next song has loaded.
//! If the capture does not arrive in time the transition goes ahead over a black screen.

use std::sync::{Arc, Mutex};

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::render::view::window::screenshot::{CapturedScreenshots, Screenshot, ScreenshotCaptured};
use bevy::window::PrimaryWindow;

use crate::play::scene::PlayState;
use crate::play::types::PlayPhase;

const FREEZE_RENDER_LAYER: usize = 28;
/// Above the game, HUD and pause cameras, below the loading screen and script error overlay.
const FREEZE_CAMERA_ORDER: isize = 90;
/// How long the transition waits for the capture before switching songs anyway.
pub(crate) const CAPTURE_TIMEOUT_S: f32 = 0.5;
/// Frames the next song has been out of its loading phase before the frozen frame is removed,
/// so its first frame is fully placed.
pub(crate) const RELEASE_AFTER_READY_FRAMES: u32 = 2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum FreezePhase {
    #[default]
    Idle,
    /// Screenshot requested; the finished song stays on screen meanwhile.
    Capturing,
    /// The next song was requested; the frozen frame (or black) covers the load.
    Holding,
}

/// What the transition should do this frame while the finished song waits for its capture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CaptureStep {
    Wait,
    /// Show the captured frame and request the next song.
    ShowAndAdvance,
    /// The capture did not arrive in time: request the next song over black.
    AdvanceWithoutFrame,
}

pub(crate) fn capture_step(has_frame: bool, waited_s: f32) -> CaptureStep {
    if has_frame {
        CaptureStep::ShowAndAdvance
    } else if waited_s >= CAPTURE_TIMEOUT_S {
        CaptureStep::AdvanceWithoutFrame
    } else {
        CaptureStep::Wait
    }
}

/// Whether the frozen frame can be removed: the next song left its loading phase for enough
/// frames, or the play scene was left altogether.
pub(crate) fn should_release(in_play_scene: bool, phase: PlayPhase, ready_frames: u32) -> bool {
    !in_play_scene
        || (!matches!(phase, PlayPhase::Loading | PlayPhase::Ended)
            && ready_frames >= RELEASE_AFTER_READY_FRAMES)
}

#[derive(Resource, Default)]
pub(crate) struct TransitionFreeze {
    pub(crate) phase: FreezePhase,
    waited_s: f32,
    ready_frames: u32,
    captured: Arc<Mutex<Option<Image>>>,
    entities: Vec<Entity>,
}

impl TransitionFreeze {
    pub(crate) fn begin_capture(&mut self, commands: &mut Commands) {
        self.phase = FreezePhase::Capturing;
        self.waited_s = 0.0;
        self.ready_frames = 0;
        let slot = Arc::clone(&self.captured);
        if let Ok(mut guard) = slot.lock() {
            *guard = None;
        }
        commands.spawn(Screenshot::primary_window()).observe(
            move |event: On<ScreenshotCaptured>| {
                if let Ok(mut guard) = slot.lock() {
                    *guard = Some(event.image.clone());
                }
            },
        );
    }

    /// Advances the capture wait. Returns `true` when the next song should be requested now
    /// (the frozen frame, or a black screen, is already up).
    pub(crate) fn step_capture(
        &mut self,
        dt_s: f32,
        commands: &mut Commands,
        images: &mut Assets<Image>,
        window_size: Vec2,
    ) -> bool {
        self.waited_s += dt_s;
        let frame = self.captured.lock().ok().and_then(|mut guard| guard.take());
        let step = capture_step(frame.is_some(), self.waited_s);
        if step == CaptureStep::Wait {
            return false;
        }
        if step == CaptureStep::AdvanceWithoutFrame {
            warn!("[Transition] last frame capture timed out; switching songs over black");
        }
        self.spawn_overlay(commands, images, frame, window_size);
        self.phase = FreezePhase::Holding;
        true
    }

    fn spawn_overlay(
        &mut self,
        commands: &mut Commands,
        images: &mut Assets<Image>,
        frame: Option<Image>,
        window_size: Vec2,
    ) {
        let layer = RenderLayers::layer(FREEZE_RENDER_LAYER);
        let camera = commands
            .spawn((
                Camera2d,
                Camera {
                    order: FREEZE_CAMERA_ORDER,
                    clear_color: ClearColorConfig::Custom(Color::BLACK),
                    ..default()
                },
                Msaa::Off,
                layer.clone(),
            ))
            .id();
        self.entities.push(camera);
        if let Some(mut image) = frame {
            // Screenshots arrive CPU-only (`MAIN_WORLD`); the overlay needs the GPU copy.
            image.asset_usage = RenderAssetUsages::RENDER_WORLD;
            let handle = images.add(image);
            let sprite = Sprite {
                image: handle,
                custom_size: Some(window_size),
                ..default()
            };
            let ent = commands
                .spawn((sprite, Transform::default(), Visibility::Visible, layer))
                .id();
            self.entities.push(ent);
        }
    }

    fn release(&mut self, commands: &mut Commands) {
        for ent in self.entities.drain(..) {
            commands.entity(ent).despawn();
        }
        self.phase = FreezePhase::Idle;
        self.waited_s = 0.0;
        self.ready_frames = 0;
    }
}

#[derive(SystemParam)]
pub(crate) struct TransitionFreezeParams<'w, 's> {
    pub(crate) freeze: ResMut<'w, TransitionFreeze>,
    pub(crate) time: Res<'w, Time>,
    pub(crate) windows: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    /// Present only when the renderer can capture screenshots.
    capture: Option<Res<'w, CapturedScreenshots>>,
}

impl TransitionFreezeParams<'_, '_> {
    /// Without a window or a renderer (headless runs) there is no frame to keep: switch
    /// songs directly.
    pub(crate) fn can_freeze(&self) -> bool {
        self.capture.is_some() && self.windows.single().is_ok()
    }

    pub(crate) fn window_size(&self) -> Vec2 {
        self.windows.single().map_or(Vec2::new(1280.0, 720.0), |w| {
            Vec2::new(w.width(), w.height())
        })
    }
}

/// Removes the frozen frame once the next song is ready (or the play scene was left).
pub(crate) fn release_transition_freeze(
    mut commands: Commands,
    mut freeze: ResMut<TransitionFreeze>,
    app_scene: Res<crate::ui::AppScene>,
    state: Option<Res<PlayState>>,
) {
    if freeze.phase != FreezePhase::Holding {
        return;
    }
    let in_play = crate::ui::in_play_scene(app_scene);
    let phase = state.as_ref().map_or(PlayPhase::Loading, |s| s.phase);
    if in_play && !matches!(phase, PlayPhase::Loading | PlayPhase::Ended) {
        freeze.ready_frames = freeze.ready_frames.saturating_add(1);
    }
    if should_release(in_play, phase, freeze.ready_frames) {
        freeze.release(&mut commands);
    }
}
