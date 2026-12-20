//! Native modcharts: StepMania / NotITG-style modifiers on a beat timeline.
//!
//! Scripts schedule modifier changes (`set_mod`, `ease_mod`, `set_mod_at`, `ease_mod_at`);
//! [`ModchartState::update`] replays the timeline at the current beat every frame and the note
//! renderer places receptors, notes and hold bodies with [`path::place`]. A song with no
//! modifier events never pays for any of it: the renderer keeps its plain layout.

pub mod modifiers;
pub mod path;
pub mod timeline;

use std::sync::Arc;

use crate::utils::constants::KEY_COUNT;

pub use modifiers::{LaneMods, Modifier, neutral_lane_mods};
pub use path::{LaneLayout, ModClock, PlaceKind, place};
pub use timeline::{LANE_SLOTS, ModEvent, ModTarget, ModTimeline};

/// Current values of every lane (`side * KEY_COUNT + lane`, player first).
pub type ModValues = [LaneMods; LANE_SLOTS];

#[derive(Debug, Clone)]
pub struct ModchartState {
    pub timeline: ModTimeline,
    values: Arc<ModValues>,
    pub clock: ModClock,
    /// Some lane differs from the neutral values this frame.
    active: bool,
}

impl Default for ModchartState {
    fn default() -> Self {
        Self {
            timeline: ModTimeline::default(),
            values: Arc::new([neutral_lane_mods(); LANE_SLOTS]),
            clock: ModClock::default(),
            active: false,
        }
    }
}

impl ModchartState {
    /// Replays the timeline at `beat` (song time `time_s`, for the swaying modifiers; one beat
    /// lasts `beat_ms`).
    pub fn update(&mut self, beat: f64, time_s: f64, beat_ms: f64) {
        self.clock = ModClock {
            beat,
            time_s,
            beat_ms,
        };
        if self.timeline.is_empty() {
            if self.active {
                self.values = Arc::new([neutral_lane_mods(); LANE_SLOTS]);
                self.active = false;
            }
            return;
        }
        let values = Arc::make_mut(&mut self.values);
        self.timeline.evaluate(beat, values);
        let neutral = neutral_lane_mods();
        self.active = values.iter().any(|lane| *lane != neutral);
    }

    /// Whether the renderer must use the modchart layout this frame.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Values of one strumline lane.
    pub fn lane(&self, is_player: bool, lane: usize) -> &LaneMods {
        let slot = if is_player { lane } else { KEY_COUNT + lane };
        &self.values[slot.min(LANE_SLOTS - 1)]
    }

    /// Shared copy of the current values (for the script snapshot).
    pub fn values(&self) -> Arc<ModValues> {
        Arc::clone(&self.values)
    }

    /// Retrying keeps the scheduled timeline and drops what scripts added while playing.
    pub fn reset_for_retry(&mut self) {
        self.timeline.clear_live();
    }
}
