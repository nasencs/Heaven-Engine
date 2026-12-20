//! Beat timeline of modifier changes. Every `set_mod` / `ease_mod` call becomes an event on
//! the track of one (modifier, side, lane); the value at a beat is found by replaying the
//! track up to that beat, so seeking and retries give the same picture as playing through.
//!
//! Each lane has two layers: one written by side targets (`both` / `player` / `opponent`)
//! and one written by lane targets, which combines with it like StepMania's per-column mods
//! (`movex0` on top of `x`): added, or multiplied for modifiers whose neutral value is 1.

use crate::utils::constants::KEY_COUNT;
use crate::utils::easing::EaseKind;

use super::modifiers::{LaneMods, Modifier, neutral_lane_mods};

/// Lanes of both strumlines: side 0 is the player, side 1 the opponent (as `lane_pos`).
pub const SIDE_COUNT: usize = 2;
pub const LANE_SLOTS: usize = SIDE_COUNT * KEY_COUNT;

/// Which lanes a modifier call applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModTarget {
    Both,
    Player,
    Opponent,
    /// One lane: 0-3 player, 4-7 opponent (the `lane_pos` numbering).
    Lane(usize),
}

impl ModTarget {
    /// `"both"`, `"player"`, `"opponent"` or a lane number `0..8`.
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim() {
            "both" => Some(Self::Both),
            "player" => Some(Self::Player),
            "opponent" => Some(Self::Opponent),
            other => other
                .parse::<usize>()
                .ok()
                .filter(|l| *l < LANE_SLOTS)
                .map(Self::Lane),
        }
    }

    /// Lane slots (`side * KEY_COUNT + lane`) this target covers.
    pub fn slots(self) -> std::ops::Range<usize> {
        match self {
            Self::Both => 0..LANE_SLOTS,
            Self::Player => 0..KEY_COUNT,
            Self::Opponent => KEY_COUNT..LANE_SLOTS,
            Self::Lane(l) => l.min(LANE_SLOTS - 1)..l.min(LANE_SLOTS - 1) + 1,
        }
    }
}

/// One scheduled change. `ease == None` sets the value at `start_beat`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ModEvent {
    pub start_beat: f64,
    pub len_beats: f64,
    pub value: f32,
    pub ease: Option<EaseKind>,
    /// Added while the song plays without an explicit beat (`set_mod` / `ease_mod`); dropped on
    /// retry, because the script adds it again when it runs once more.
    pub live: bool,
}

impl ModEvent {
    fn end_beat(&self) -> f64 {
        self.start_beat + self.len_beats.max(0.0)
    }
}

#[derive(Debug, Clone, Default)]
struct Track {
    events: Vec<ModEvent>,
    /// Events before this index have finished at `last_beat`.
    settled: usize,
    settled_value: f32,
    last_beat: f64,
}

impl Track {
    fn insert(&mut self, ev: ModEvent) {
        // Stable: an event goes after the ones that start at the same beat.
        let at = self
            .events
            .partition_point(|e| e.start_beat <= ev.start_beat);
        self.events.insert(at, ev);
        self.settled = 0;
        self.last_beat = f64::NEG_INFINITY;
    }

    fn value_at(&mut self, beat: f64, neutral: f32) -> f32 {
        if self.settled == 0 || beat < self.last_beat {
            self.settled = 0;
            self.settled_value = neutral;
        }
        self.last_beat = beat;
        while let Some(ev) = self.events.get(self.settled) {
            if ev.end_beat() > beat || ev.start_beat > beat {
                break;
            }
            self.settled_value = ev.value;
            self.settled += 1;
        }
        let mut value = self.settled_value;
        for ev in &self.events[self.settled..] {
            if ev.start_beat > beat {
                break;
            }
            value = match ev.ease {
                Some(ease) if ev.len_beats > 0.0 => {
                    let t = ((beat - ev.start_beat) / ev.len_beats).clamp(0.0, 1.0);
                    let k = ease.eval(t) as f32;
                    value + (ev.value - value) * k
                }
                _ => ev.value,
            };
        }
        value
    }
}

/// All modifier tracks of a song.
#[derive(Debug, Clone)]
pub struct ModTimeline {
    /// Indexed by `(layer * LANE_SLOTS + slot) * Modifier::COUNT + modifier`, layer 0 for
    /// side targets and 1 for lane targets.
    tracks: Vec<Track>,
    used: Vec<bool>,
    any: bool,
}

impl Default for ModTimeline {
    fn default() -> Self {
        Self {
            tracks: vec![Track::default(); LAYERS * LANE_SLOTS * Modifier::COUNT],
            used: vec![false; LAYERS * LANE_SLOTS * Modifier::COUNT],
            any: false,
        }
    }
}

/// Side-target layer and lane-target layer.
const LAYERS: usize = 2;

fn track_index(layer: usize, slot: usize, modifier: usize) -> usize {
    (layer * LANE_SLOTS + slot) * Modifier::COUNT + modifier
}

/// Combines the side layer with the lane layer of one modifier.
fn combine(modifier: Modifier, side: f32, lane: f32) -> f32 {
    let neutral = modifier.neutral();
    if neutral == 1.0 {
        side * lane
    } else {
        side + (lane - neutral)
    }
}

impl ModTimeline {
    /// Whether any event was ever scheduled (until [`Self::clear`]).
    pub fn is_empty(&self) -> bool {
        !self.any
    }

    pub fn add(&mut self, modifier: Modifier, target: ModTarget, ev: ModEvent) {
        if !ev.start_beat.is_finite() || !ev.len_beats.is_finite() || !ev.value.is_finite() {
            return;
        }
        let layer = usize::from(matches!(target, ModTarget::Lane(_)));
        for slot in target.slots() {
            let i = track_index(layer, slot, modifier.index());
            if let Some(track) = self.tracks.get_mut(i) {
                track.insert(ev);
                self.used[i] = true;
                self.any = true;
            }
        }
    }

    /// Removes every event of the lanes in `target`, in both layers.
    pub fn clear(&mut self, target: ModTarget) {
        for layer in 0..LAYERS {
            for slot in target.slots() {
                for m in 0..Modifier::COUNT {
                    let i = track_index(layer, slot, m);
                    self.tracks[i] = Track::default();
                    self.used[i] = false;
                }
            }
        }
        self.any = self.used.iter().any(|u| *u);
    }

    /// Drops the events added live (see [`ModEvent::live`]).
    pub fn clear_live(&mut self) {
        for (i, track) in self.tracks.iter_mut().enumerate() {
            if track.events.iter().any(|e| e.live) {
                track.events.retain(|e| !e.live);
                track.settled = 0;
                track.last_beat = f64::NEG_INFINITY;
                self.used[i] = !track.events.is_empty();
            }
        }
        self.any = self.used.iter().any(|u| *u);
    }

    /// Writes every lane's values at `beat` into `out`.
    pub fn evaluate(&mut self, beat: f64, out: &mut [LaneMods; LANE_SLOTS]) {
        for (slot, lane) in out.iter_mut().enumerate() {
            *lane = neutral_lane_mods();
            for m in Modifier::ALL {
                let side_i = track_index(0, slot, m.index());
                let lane_i = track_index(1, slot, m.index());
                let side = if self.used[side_i] {
                    self.tracks[side_i].value_at(beat, m.neutral())
                } else {
                    m.neutral()
                };
                lane[m.index()] = if self.used[lane_i] {
                    combine(m, side, self.tracks[lane_i].value_at(beat, m.neutral()))
                } else {
                    side
                };
            }
        }
    }
}
