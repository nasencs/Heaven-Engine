//! In-song videos as script props (`spawn_video` / `spawn_hud_video`), like V-Slice's
//! `FunkinVideoSprite`: an ffmpeg frame stream drawn into the prop's texture, so the prop APIs
//! (position, scale, alpha, visibility, camera, z, tweens) work on it. The picture only: the
//! song carries the sound. A video advances only while the song runs (pausing, loading, Game
//! Over and the song end hold it) and reports `on_video_end` when its stream ends.

use std::path::PathBuf;
use std::process::Child;
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, TryRecvError};

use bevy::prelude::*;

use super::video::{VIDEO_FPS, find_ffmpeg, spawn_video_frame_stream_from};
use crate::play::scene::PlayState;
use crate::play::types::PlayPhase;
use crate::scripting::VideoControl;
use crate::scripting::events::{HookKind, ScriptEvent};

/// Longest stretch of time a late decoder is allowed to catch up on at once.
const MAX_CATCH_UP_S: f64 = 0.25;

/// A running ffmpeg decoder; killed when dropped (seek, end, despawn).
struct FrameStream {
    child: Child,
    frames: Mutex<Receiver<Vec<u8>>>,
}

impl Drop for FrameStream {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// What one frame step read from the decoder.
enum FrameRead {
    Frame(Vec<u8>),
    NotReady,
    Ended,
}

/// The video of a script prop. Starts paused on its first frame.
#[derive(Component)]
pub struct VideoSprite {
    id: String,
    /// `None` when the file was not found: the prop stays blank and ends when played.
    file: Option<PathBuf>,
    texture: Handle<Image>,
    stream: Option<FrameStream>,
    /// Controls queued by scripts this frame, applied by [`tick_video_sprites_system`].
    pending: Vec<VideoControl>,
    playing: bool,
    /// Video time of the frame shown, in seconds.
    position_s: f64,
    frame_accum_s: f64,
    /// A stream was (re)started and its first frame is not shown yet.
    awaiting_first_frame: bool,
    ended: bool,
}

impl VideoSprite {
    pub(crate) fn new(id: String, file: Option<PathBuf>, texture: Handle<Image>) -> Self {
        let mut video = Self {
            id,
            file,
            texture,
            stream: None,
            pending: Vec::new(),
            playing: false,
            position_s: 0.0,
            frame_accum_s: 0.0,
            awaiting_first_frame: false,
            ended: false,
        };
        video.open_stream();
        video
    }

    pub(crate) fn queue(&mut self, control: VideoControl) {
        self.pending.push(control);
    }

    fn open_stream(&mut self) {
        self.stream = None;
        self.frame_accum_s = 0.0;
        let Some(file) = self.file.as_deref() else {
            return;
        };
        let Some(ffmpeg) = find_ffmpeg() else {
            warn!("video '{}': ffmpeg not found, it stays blank", self.id);
            return;
        };
        match spawn_video_frame_stream_from(&ffmpeg, file, self.position_s) {
            Some((child, frames)) => {
                self.stream = Some(FrameStream {
                    child,
                    frames: Mutex::new(frames),
                });
                self.awaiting_first_frame = true;
            }
            None => warn!("video '{}': ffmpeg did not start", self.id),
        }
    }

    /// Applies a script control; `true` when it ends the video at once (playing a video that
    /// cannot decode, so scripts waiting for `on_video_end` go on).
    fn apply(&mut self, control: VideoControl) -> bool {
        match control {
            VideoControl::Resume => {
                if self.ended {
                    return false;
                }
                if self.stream.is_none() {
                    self.ended = true;
                    return true;
                }
                self.playing = true;
            }
            VideoControl::Pause => self.playing = false,
            VideoControl::Seek { time_ms } => {
                self.position_s = (time_ms / 1000.0).max(0.0);
                self.ended = false;
                self.open_stream();
            }
        }
        false
    }

    fn read_frame(&self) -> FrameRead {
        let Some(stream) = self.stream.as_ref() else {
            return FrameRead::Ended;
        };
        let Ok(frames) = stream.frames.lock() else {
            return FrameRead::Ended;
        };
        match frames.try_recv() {
            Ok(bytes) => FrameRead::Frame(bytes),
            Err(TryRecvError::Empty) => FrameRead::NotReady,
            Err(TryRecvError::Disconnected) => FrameRead::Ended,
        }
    }

    /// Moves the video `dt_s` seconds on (when playing) and returns the frame to show, if any,
    /// and whether the video just ended.
    fn advance(&mut self, dt_s: f64) -> (Option<Vec<u8>>, bool) {
        if self.stream.is_none() {
            return (None, false);
        }
        if self.awaiting_first_frame {
            match self.read_frame() {
                FrameRead::Frame(bytes) => {
                    self.awaiting_first_frame = false;
                    return (Some(bytes), false);
                }
                FrameRead::NotReady => return (None, false),
                FrameRead::Ended => return (None, self.finish()),
            }
        }
        if !self.playing {
            return (None, false);
        }
        let period_s = 1.0 / VIDEO_FPS;
        self.frame_accum_s = (self.frame_accum_s + dt_s).min(MAX_CATCH_UP_S);
        let mut shown = None;
        while self.frame_accum_s >= period_s {
            match self.read_frame() {
                FrameRead::Frame(bytes) => {
                    self.frame_accum_s -= period_s;
                    self.position_s += period_s;
                    shown = Some(bytes);
                }
                FrameRead::NotReady => break,
                FrameRead::Ended => return (shown, self.finish()),
            }
        }
        (shown, false)
    }

    fn finish(&mut self) -> bool {
        self.stream = None;
        self.playing = false;
        self.awaiting_first_frame = false;
        let newly = !self.ended;
        self.ended = true;
        newly
    }
}

/// Runs scripts' video controls, moves playing videos on and queues `on_video_end`.
pub fn tick_video_sprites_system(
    time: Res<Time>,
    mut state: ResMut<PlayState>,
    mut images: ResMut<Assets<Image>>,
    mut videos: Query<&mut VideoSprite>,
) {
    let held = matches!(
        state.phase,
        PlayPhase::Loading | PlayPhase::Paused(_) | PlayPhase::GameOver | PlayPhase::Ended
    );
    let dt_s = if held {
        0.0
    } else {
        f64::from(time.delta_secs()).min(0.1)
    };
    for mut video in &mut videos {
        let mut ended = false;
        for control in std::mem::take(&mut video.pending) {
            ended |= video.apply(control);
        }
        let (frame, stream_ended) = video.advance(dt_s);
        if let Some(bytes) = frame
            && let Some(mut image) = images.get_mut(&video.texture)
        {
            image.data = Some(bytes);
        }
        if ended || stream_ended {
            state.pending_hooks.push((
                HookKind::VideoEnd,
                ScriptEvent::new(HookKind::VideoEnd).with_field("id", video.id.clone()),
            ));
        }
    }
}
