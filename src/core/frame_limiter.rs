//! Frame-rate cap driven by the `framerate` / `unlockedFramerate` preferences.
//!
//! The limiter runs at the very end of the main schedule (`Last`). After it returns, the
//! winit runner pumps the OS events that arrived during the wait and starts the next update
//! straight away, so input is read right after the wait instead of one wait later.
//! Gameplay judgements are unaffected in mechanism: `PreciseInputManager` stamps key
//! presses when `handle_play_input` polls them and judges against the conductor's song
//! position of that frame, exactly as before; only the frame interval (and therefore the
//! polling granularity) follows the configured cap.
//!
//! The cap applies with any VSync mode (VSync alone can still be faster than the chosen
//! rate on high-refresh displays). While the play scene is paused, `sync_pause_power_mode`
//! switches winit to reactive low power; those frames are already longer than the target,
//! so the limiter finds its deadline in the past and does not wait.

use std::time::{Duration, Instant};

use bevy::prelude::*;

use crate::core::preferences::UserPreferences;

/// Lowest / highest accepted `framerate` preference (same range as the options menu).
pub(crate) const MIN_CAPPED_FPS: u32 = 30;
pub(crate) const MAX_CAPPED_FPS: u32 = 500;

/// Time before the deadline at which the limiter stops sleeping and spins. OS sleeps
/// overshoot by tens of microseconds on Linux/macOS and up to ~1 ms on Windows.
#[cfg(windows)]
const SPIN_MARGIN: Duration = Duration::from_micros(1500);
#[cfg(not(windows))]
const SPIN_MARGIN: Duration = Duration::from_micros(400);

pub struct FrameLimiterPlugin;

impl Plugin for FrameLimiterPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Last, limit_frame_rate);
    }
}

/// Target frame duration for the given preferences: `None` when the frame rate is
/// unlocked, otherwise `1 / framerate` with `framerate` clamped to 30..=500.
pub(crate) fn frame_cap_duration(framerate: u32, unlocked: bool) -> Option<Duration> {
    if unlocked {
        return None;
    }
    let fps = framerate.clamp(MIN_CAPPED_FPS, MAX_CAPPED_FPS);
    Some(Duration::from_nanos(1_000_000_000 / u64::from(fps)))
}

/// Fixed-cadence frame pacer. Each frame ends at `previous frame start + target`; the
/// moment a frame ends becomes the next frame's start. A frame that overruns its deadline
/// restarts the cadence from "now" instead of bursting to catch up.
#[derive(Debug, Default, Clone)]
pub(crate) struct FramePacer {
    target: Option<Duration>,
    frame_start: Option<Instant>,
}

impl FramePacer {
    pub(crate) fn set_target(&mut self, target: Option<Duration>) {
        if self.target != target {
            self.target = target;
            self.frame_start = None;
        }
    }

    /// Returns the instant the current frame should end at, or `None` when the frame may
    /// end now (no cap, first frame, or deadline already passed). Records the next frame's
    /// start either way.
    pub(crate) fn deadline(&mut self, now: Instant) -> Option<Instant> {
        let Some(target) = self.target else {
            self.frame_start = None;
            return None;
        };
        let deadline = self.frame_start.and_then(|start| start.checked_add(target));
        match deadline {
            Some(deadline) if deadline > now => {
                self.frame_start = Some(deadline);
                Some(deadline)
            }
            _ => {
                self.frame_start = Some(now);
                None
            }
        }
    }
}

/// Sleeps until `SPIN_MARGIN` before `deadline`, then yields/spins until it passes.
pub(crate) fn wait_until(deadline: Instant) {
    let now = Instant::now();
    if deadline <= now {
        return;
    }
    let remaining = deadline - now;
    if remaining > SPIN_MARGIN {
        std::thread::sleep(remaining - SPIN_MARGIN);
    }
    while Instant::now() < deadline {
        std::hint::spin_loop();
        std::thread::yield_now();
    }
}

fn limit_frame_rate(
    preferences: Option<Res<UserPreferences>>,
    mut revision: Local<Option<u64>>,
    mut pacer: Local<FramePacer>,
) {
    let Some(preferences) = preferences else {
        return;
    };
    let current = preferences.revision();
    if *revision != Some(current) {
        *revision = Some(current);
        let snap = preferences.snapshot();
        pacer.set_target(frame_cap_duration(snap.framerate, snap.unlocked_framerate));
    }
    if let Some(deadline) = pacer.deadline(Instant::now()) {
        wait_until(deadline);
    }
}
