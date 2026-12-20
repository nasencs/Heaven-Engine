use std::sync::Arc;

use bevy::prelude::KeyCode;

use crate::utils::easing::EaseKind;

use crate::utils::constants::{
    GHOST_TAP_DELAY_S, HIT_WINDOW_MS, KEY_COUNT, MIDDLESCROLL_OPPONENT_ALPHA,
    MIDDLESCROLL_OPPONENT_MARGIN, MIDDLESCROLL_OPPONENT_SCALE, NOTE_NUDGE, NOTE_SPACING,
    PIXELS_PER_MS, SCREEN_HEIGHT, STRUMLINE_SIZE, STRUMLINE_X_OFFSET, STRUMLINE_Y_OFFSET,
};

use super::receptor::{NoteVibrationStatus, NoteVibrationsState, ReceptorAnimState, ReceptorState};
pub use super::strumline_window::VwooshTween;
use crate::play::notes::data::{
    ActiveHold, NoteDirection, NoteSprite, ScrollLagState, ScrollVelocityTimeline,
};
use crate::play::notes::skin::NoteStyle;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldCoverCmd {
    Start(NoteDirection),
    End(NoteDirection),
    Kill(NoteDirection),
}

#[derive(Debug, Clone)]
pub enum CharNoteSignal {
    Hit {
        direction: NoteDirection,
        note_kind: Option<String>,
        good_judgement: Option<bool>,
        combo: u32,
    },
    /// A long note's tail was judged (osu!lazer scoring). The singer keeps its hold pose and
    /// returns to idle on its own; only spectators react (combo / drop).
    TailHit {
        direction: NoteDirection,
        good_judgement: bool,
        combo: u32,
    },
    HoldTick,
    Miss {
        direction: NoteDirection,
        combo_before: u32,
    },
    HoldDrop {
        direction: NoteDirection,
        is_combo_break: bool,
        combo_before: u32,
    },
    GhostMiss {
        direction: NoteDirection,
    },
}

/// Beat bop of a strumline's receptors (`strum_bop`): every `every_beats` beats the receptors
/// scale up by `amount` (0.05 = +5%) and ease back over `duration_beats`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StrumBop {
    pub amount: f32,
    pub every_beats: f32,
    pub duration_beats: f32,
    /// Curve from `1 + amount` back to 1 (default `quadOut`).
    pub ease: EaseKind,
}

impl Default for StrumBop {
    fn default() -> Self {
        Self {
            amount: 0.0,
            every_beats: 1.0,
            duration_beats: 0.5,
            ease: EaseKind::QuadOut,
        }
    }
}

impl StrumBop {
    /// Receptor scale multiplier at song beat `beat` (fractional): `1 + amount` on the bop
    /// beat, back to 1 after `duration_beats` along `ease`.
    pub fn factor(&self, beat: f64) -> f32 {
        if self.amount == 0.0 || self.every_beats <= 0.0 || self.duration_beats <= 0.0 || beat < 0.0
        {
            return 1.0;
        }
        let since = beat.rem_euclid(f64::from(self.every_beats)) as f32;
        if since >= self.duration_beats {
            return 1.0;
        }
        let t = since / self.duration_beats;
        let remain = 1.0 - self.ease.eval(f64::from(t)) as f32;
        1.0 + self.amount * remain
    }
}

#[derive(Debug, Clone)]
pub struct Strumline {
    pub is_player: bool,
    pub is_downscroll: bool,
    pub middlescroll: bool,
    pub strums_swapped: bool,
    pub scroll_speed: f64,
    pub base_scroll_speed: f64,
    pub note_spacing_scale: f32,
    pub strumline_scale: f32,
    pub ghost_tap_enabled: bool,
    pub ghost_tap_timer: f64,
    pub show_notesplash: bool,
    /// `strum_bop`: receptor beat bop (off by default).
    pub bop: StrumBop,
    /// `holds_behind`: draw hold bodies and ends under the receptors instead of over them.
    pub holds_behind_strums: bool,
    /// How late a note can still be hit, in ms. Notes later than this are no longer spawned.
    /// The player's strumline follows the script judgement windows and the scoring mode.
    pub hit_window_ms: f64,
    pub use_custom_render_distance: bool,
    pub custom_render_distance_ms: f64,
    pub note_style: NoteStyle,
    pub notes: Vec<NoteSprite>,
    pub active_start_index: usize,
    pub next_note_index: usize,
    pub held_keys: [Vec<KeyCode>; KEY_COUNT],
    pub active_holds: [Option<ActiveHold>; KEY_COUNT],
    pub receptors: [ReceptorState; KEY_COUNT],
    pub scroll_velocity: Option<Arc<ScrollVelocityTimeline>>,
    pub lag_state: ScrollLagState,
    pub song_position_ms: f64,
    pub visual_song_position: f64,
    pub vibrations: NoteVibrationsState,
    pub pending_splashes: Vec<NoteDirection>,
    pub pending_hold_covers: Vec<HoldCoverCmd>,
    pub pending_char_events: Vec<CharNoteSignal>,
    pub pending_incoming_notes: Vec<usize>,
    pub vwoosh_tweens: Vec<VwooshTween>,
}

impl Strumline {
    pub fn new(is_player: bool, scroll_speed: f64, note_style: NoteStyle) -> Self {
        Self {
            is_player,
            is_downscroll: false,
            middlescroll: false,
            strums_swapped: false,
            scroll_speed,
            base_scroll_speed: scroll_speed,
            note_spacing_scale: 1.0,
            strumline_scale: 1.0,
            ghost_tap_enabled: false,
            ghost_tap_timer: 0.0,
            show_notesplash: true,
            bop: StrumBop::default(),
            holds_behind_strums: false,
            hit_window_ms: HIT_WINDOW_MS,
            use_custom_render_distance: false,
            custom_render_distance_ms: 0.0,
            note_style,
            notes: Vec::new(),
            active_start_index: 0,
            next_note_index: 0,
            held_keys: Default::default(),
            active_holds: [None; KEY_COUNT],
            receptors: [
                ReceptorState::new(is_player),
                ReceptorState::new(is_player),
                ReceptorState::new(is_player),
                ReceptorState::new(is_player),
            ],
            scroll_velocity: None,
            lag_state: ScrollLagState::default(),
            song_position_ms: 0.0,
            visual_song_position: 0.0,
            vibrations: NoteVibrationsState::default(),
            pending_splashes: Vec::new(),
            pending_hold_covers: Vec::new(),
            pending_char_events: Vec::new(),
            pending_incoming_notes: Vec::new(),
            vwoosh_tweens: Vec::new(),
        }
    }

    pub fn render_distance_ms(&self) -> f64 {
        if self.use_custom_render_distance {
            return self.custom_render_distance_ms;
        }
        let speed = if self.scroll_speed < 1.0 {
            self.scroll_speed.max(0.05)
        } else {
            1.0
        };
        f64::from(SCREEN_HEIGHT) / PIXELS_PER_MS / speed
    }

    pub fn receptor_y(&self) -> f32 {
        let base_from_edge = 360.0 - STRUMLINE_Y_OFFSET - 96.0;
        if self.is_downscroll {
            -base_from_edge
        } else {
            base_from_edge
        }
    }

    /// Size factor of the middlescroll layout: the opponent's strumline is drawn smaller.
    pub fn middlescroll_scale(&self) -> f32 {
        if self.middlescroll && !self.is_player {
            MIDDLESCROLL_OPPONENT_SCALE
        } else {
            1.0
        }
    }

    /// Opacity factor of the middlescroll layout: the opponent's strumline is see-through.
    pub fn middlescroll_alpha(&self) -> f32 {
        if self.middlescroll && !self.is_player {
            MIDDLESCROLL_OPPONENT_ALPHA
        } else {
            1.0
        }
    }

    /// Scale receptors, notes and their effects are drawn at.
    pub fn display_scale(&self) -> f32 {
        self.strumline_scale * self.middlescroll_scale()
    }

    pub fn lane_x(&self, lane: usize) -> f32 {
        let spacing = NOTE_SPACING * self.note_spacing_scale * self.display_scale();
        let group_w = spacing * 3.0;
        let mod_x = self.receptors.get(lane).map_or(0.0, |r| r.mod_offset[0]);
        let start_x = if self.middlescroll && self.is_player {
            -group_w * 0.5
        } else if self.middlescroll {
            // Lane x is the receptor's centre: keep the first one clear of the edge.
            -640.0 + MIDDLESCROLL_OPPONENT_MARGIN + STRUMLINE_SIZE * self.display_scale() * 0.5
        } else if self.is_player ^ self.strums_swapped {
            640.0 - STRUMLINE_X_OFFSET - group_w - 72.0
        } else {
            -640.0 + STRUMLINE_X_OFFSET + 72.0
        };
        start_x + (lane as f32) * spacing + mod_x
    }

    pub fn lane_y(&self, lane: usize) -> f32 {
        let mod_y = self.receptors.get(lane).map_or(0.0, |r| r.mod_offset[1]);
        self.receptor_y() + mod_y
    }

    pub fn note_x(&self, lane: usize) -> f32 {
        self.lane_x(lane) + self.note_style.notes_offset[0] - NOTE_NUDGE
    }

    pub fn scroll_rate(&self) -> f64 {
        let dir = if self.is_downscroll { 1.0 } else { -1.0 };
        PIXELS_PER_MS * self.scroll_speed * dir
    }

    pub fn note_y_at(&self, lane: usize, note_time_ms: f64, song_pos_ms: f64) -> f32 {
        let distance_ms = match &self.scroll_velocity {
            Some(sv) => sv.distance_ms(song_pos_ms, note_time_ms),
            None => note_time_ms - song_pos_ms,
        };
        self.lane_y(lane) + (distance_ms * self.scroll_rate()) as f32
    }

    /// Scroll distance of a note from the receptors in pixels (positive before it is hit),
    /// following the scroll velocity timeline.
    pub fn scroll_distance_px(&self, note_time_ms: f64, song_pos_ms: f64) -> f32 {
        let distance_ms = match &self.scroll_velocity {
            Some(sv) => sv.distance_ms(song_pos_ms, note_time_ms),
            None => note_time_ms - song_pos_ms,
        };
        (distance_ms * PIXELS_PER_MS * self.scroll_speed) as f32
    }

    /// Layout of `lane` the modchart path starts from.
    pub fn mod_layout(&self, lane: usize) -> crate::play::notes::modchart::LaneLayout {
        let spacing = NOTE_SPACING * self.note_spacing_scale * self.display_scale();
        crate::play::notes::modchart::LaneLayout {
            lane,
            base_x: self.lane_x(lane),
            offset_y: self.receptors.get(lane).map_or(0.0, |r| r.mod_offset[1]),
            edge_y: self.receptor_y().abs(),
            downscroll: self.is_downscroll,
            spacing,
            // Where the strumline is now, `lane_pos` offsets included: 3D rotations turn it
            // around its own middle, not around where it started.
            center_x: (self.lane_x(0) + self.lane_x(KEY_COUNT - 1)) * 0.5,
        }
    }

    pub fn clean(&mut self) {
        self.notes.clear();
        self.active_start_index = 0;
        self.next_note_index = 0;
        self.held_keys = Default::default();
        self.active_holds = [None; KEY_COUNT];
        self.ghost_tap_timer = 0.0;
        self.pending_splashes.clear();
        self.pending_hold_covers.clear();
        self.pending_char_events.clear();
        self.pending_incoming_notes.clear();
        self.vwoosh_tweens.clear();
        self.lag_state = ScrollLagState::default();
        self.scroll_speed = self.base_scroll_speed;
        for dir in NoteDirection::ALL {
            self.play_static(dir);
            self.pending_hold_covers.push(HoldCoverCmd::Kill(dir));
        }
    }

    pub fn handle_skipped_notes(&mut self, song_pos_ms: f64) {
        self.handle_skipped_notes_with(song_pos_ms, self.hit_window_ms);
    }

    pub fn handle_skipped_notes_with(&mut self, song_pos_ms: f64, hit_window_ms: f64) {
        for note in &mut self.notes {
            if !note.has_been_hit && song_pos_ms > note.data.time_ms + hit_window_ms {
                note.has_missed = true;
                note.handled_miss = true;
                note.killed = true;
            }
        }
        self.active_start_index = self
            .notes
            .iter()
            .position(|n| !n.killed)
            .unwrap_or(self.notes.len());
        self.next_note_index = self.active_start_index;
        self.active_holds = [None; KEY_COUNT];
        self.lag_state = ScrollLagState::default();
        for dir in NoteDirection::ALL {
            self.pending_hold_covers.push(HoldCoverCmd::Kill(dir));
        }
    }

    pub fn seek_to(&mut self, seek_ms: f64) {
        let cutoff_ms = seek_ms - 50.0;
        for note in &mut self.notes {
            if note.data.time_ms < cutoff_ms {
                note.killed = true;
                note.has_missed = true;
                note.handled_miss = true;
                note.hold_killed = true;
            } else {
                note.has_been_hit = false;
                note.has_missed = false;
                note.handled_miss = false;
                note.too_early = false;
                note.may_hit = false;
                note.killed = false;
                note.desaturated = false;
                note.script_alpha = 1.0;
                note.hold_hit = false;
                note.hold_dropped = false;
                note.hold_handled_miss = false;
                note.hold_killed = false;
                note.hold_remaining_ms = note.data.sustain_length_ms.max(0.0);
            }
        }
        self.active_start_index = self
            .notes
            .iter()
            .position(|n| !n.killed)
            .unwrap_or(self.notes.len());
        self.next_note_index = self.active_start_index;
        self.active_holds = [None; KEY_COUNT];
        self.pending_incoming_notes.clear();
        self.lag_state = ScrollLagState::default();
        for dir in NoteDirection::ALL {
            self.play_static(dir);
            self.pending_hold_covers.push(HoldCoverCmd::Kill(dir));
        }
    }

    pub fn press_key(&mut self, dir: NoteDirection, key: Option<KeyCode>) {
        let lane = &mut self.held_keys[dir.index()];
        match key {
            Some(k) => {
                if !lane.contains(&k) {
                    lane.push(k);
                }
            }
            None => {
                if lane.is_empty() {
                    lane.push(KeyCode::Space);
                }
            }
        }
    }

    pub fn release_key(&mut self, dir: NoteDirection, key: Option<KeyCode>) {
        let lane = &mut self.held_keys[dir.index()];
        match key {
            Some(k) => lane.retain(|&held| held != k),
            None => lane.clear(),
        }
    }

    pub fn is_key_held(&self, dir: NoteDirection) -> bool {
        !self.held_keys[dir.index()].is_empty()
    }

    pub fn play_static(&mut self, dir: NoteDirection) {
        let i = dir.index();
        self.receptors[i].play_static();
        if self.is_player {
            self.vibrations.statuses[i] = NoteVibrationStatus::Idle;
        }
    }

    pub fn play_press(&mut self, dir: NoteDirection) {
        let i = dir.index();
        self.receptors[i].play_press();
        if self.is_player {
            self.vibrations.statuses[i] = NoteVibrationStatus::Pressed;
        }
    }

    pub fn play_confirm(&mut self, dir: NoteDirection) {
        let i = dir.index();
        self.receptors[i].play_confirm();
        if self.is_player {
            self.vibrations.statuses[i] = NoteVibrationStatus::Confirm;
            self.ghost_tap_timer = GHOST_TAP_DELAY_S;
        }
    }

    pub fn hold_confirm(&mut self, dir: NoteDirection) {
        let i = dir.index();
        self.receptors[i].hold_confirm();
        if self.is_player {
            self.vibrations.statuses[i] = NoteVibrationStatus::HoldConfirm;
        }
    }

    pub fn anim_state(&self, lane: usize) -> ReceptorAnimState {
        self.receptors[lane].anim_state
    }

    pub fn has_notes_may_hit(&self) -> bool {
        self.active_slice()
            .iter()
            .any(|n| !n.killed && !n.has_been_hit && n.may_hit)
    }

    pub fn has_hold_notes_hit_or_missed(&self) -> bool {
        self.active_holds.iter().any(|h| h.is_some())
            || self
                .active_slice()
                .iter()
                .any(|n| n.is_hold_alive() && (n.hold_hit || n.hold_dropped))
    }

    pub fn has_notes_on_screen(&self) -> bool {
        self.active_slice()
            .iter()
            .any(|n| !n.killed && !n.has_been_hit)
    }

    pub fn may_ghost_tap(&self) -> bool {
        self.ghost_tap_enabled
    }

    pub fn active_slice(&self) -> &[NoteSprite] {
        let start = self.active_start_index.min(self.notes.len());
        let end = self.next_note_index.min(self.notes.len());
        &self.notes[start..end]
    }

    pub fn has_any_held_key(&self) -> bool {
        self.held_keys.iter().any(|k| !k.is_empty())
    }
}
