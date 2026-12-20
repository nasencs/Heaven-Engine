use crate::utils::constants::{
    GHOST_TAP_DELAY_S, HIT_WINDOW_MS, KEY_COUNT, LAZER_TAIL_MEH_WINDOW_MS,
    LAZER_TAIL_RELEASE_LENIENCE, SCREEN_HEIGHT, VWOOSH_DURATION_S,
};
use crate::utils::easing::EaseKind;

use super::receptor::NoteVibrationStatus;
use super::strumline::{HoldCoverCmd, Strumline};
use crate::play::notes::data::{NoteDirection, NoteSprite};

#[derive(Debug, Clone, Copy)]
pub struct VwooshTween {
    pub note_idx: usize,
    pub start_y_offset: f32,
    pub end_y_offset: f32,
    pub elapsed_s: f64,
    pub duration_s: f64,
    pub ease: EaseKind,
    pub kill_on_finish: bool,
}

impl Strumline {
    pub fn hit_note(&mut self, note_idx: usize, remove_note: bool) {
        let Some(note) = self.notes.get_mut(note_idx) else {
            return;
        };
        let dir = note.lane;
        let is_hold = note.is_hold_note();
        let end_ms = note.data.time_ms + note.data.sustain_length_ms;
        let rem = (end_ms - self.song_position_ms).clamp(0.0, note.data.sustain_length_ms);
        note.has_been_hit = true;
        if is_hold {
            note.hold_hit = true;
            note.hold_dropped = false;
            note.hold_remaining_ms = rem;
        }
        if remove_note {
            note.killed = true;
        } else {
            note.desaturated = true;
            note.alpha = 0.5;
        }
        self.play_confirm(dir);
        if is_hold {
            self.pending_hold_covers.push(HoldCoverCmd::Start(dir));
        }
        if self.ghost_tap_enabled {
            self.ghost_tap_timer = GHOST_TAP_DELAY_S;
        }
    }

    pub fn kill_note(&mut self, note_idx: usize) {
        if let Some(note) = self.notes.get_mut(note_idx) {
            note.killed = true;
            if note.is_hold_note() && !note.hold_hit {
                note.hold_dropped = true;
                note.hold_killed = true;
            }
        }
    }

    /// Inserts `sprite` in time order (after notes with the same time) and keeps every stored
    /// note index valid. O(log n) search plus one `Vec::insert`, instead of re-sorting the whole
    /// strumline, so scripts that add many notes to a large chart stay cheap. A note inserted
    /// before the active window widens the window to include it, so it is still judged.
    /// Returns the index of the inserted note.
    pub fn insert_note_sorted(&mut self, sprite: NoteSprite) -> usize {
        let time_ms = sprite.data.time_ms;
        let pos = self
            .notes
            .partition_point(|n| n.data.time_ms.total_cmp(&time_ms).is_le());
        self.notes.insert(pos, sprite);
        let shift = |idx: &mut usize| {
            if *idx >= pos {
                *idx += 1;
            }
        };
        for hold in self.active_holds.iter_mut().flatten() {
            shift(&mut hold.note_idx);
        }
        for tween in &mut self.vwoosh_tweens {
            shift(&mut tween.note_idx);
        }
        for idx in &mut self.pending_incoming_notes {
            shift(idx);
        }
        if pos < self.next_note_index {
            // Already inside (or behind) the spawned range: include it there.
            self.next_note_index += 1;
            self.active_start_index = self.active_start_index.min(pos);
        }
        pos
    }

    /// Retires the hold tracked on `lane` when another hold (`new_note_idx`) takes the lane.
    /// Overlapping holds on one lane only exist in malformed or stacked charts; without this
    /// the replaced hold is never killed and keeps the active window from advancing, so every
    /// later frame walks more notes.
    pub fn retire_replaced_hold(&mut self, lane: NoteDirection, new_note_idx: usize) {
        let Some(prev) = self.active_holds[lane.index()] else {
            return;
        };
        if prev.note_idx == new_note_idx {
            return;
        }
        self.active_holds[lane.index()] = None;
        if let Some(note) = self.notes.get_mut(prev.note_idx) {
            note.hold_remaining_ms = 0.0;
            note.hold_killed = true;
        }
    }

    pub fn fade_in_arrows(&mut self) {
        for (idx, rec) in self.receptors.iter_mut().enumerate() {
            rec.start_fade_in(idx);
        }
    }

    /// Shows the receptors without the countdown fade-in (a skipped countdown).
    pub fn show_arrows(&mut self) {
        for rec in &mut self.receptors {
            rec.show_now();
        }
    }

    pub fn fade_out_arrows(&mut self) {
        for rec in &mut self.receptors {
            rec.start_fade_out();
        }
    }

    pub fn vwoosh_notes(&mut self) {
        let delta = if self.is_downscroll {
            -SCREEN_HEIGHT
        } else {
            SCREEN_HEIGHT
        };
        for idx in self.active_start_index..self.next_note_index.min(self.notes.len()) {
            let note = &self.notes[idx];
            if note.killed && !note.is_hold_alive() {
                continue;
            }
            self.vwoosh_tweens.push(VwooshTween {
                note_idx: idx,
                start_y_offset: note.y_offset,
                end_y_offset: note.y_offset + delta,
                elapsed_s: 0.0,
                duration_s: VWOOSH_DURATION_S,
                ease: EaseKind::ExpoIn,
                kill_on_finish: true,
            });
        }
    }

    pub fn vwoosh_in_notes(&mut self) {
        let start_off = if self.is_downscroll { -200.0 } else { 200.0 };
        for idx in self.active_start_index..self.next_note_index.min(self.notes.len()) {
            if let Some(note) = self.notes.get_mut(idx) {
                if note.killed && !note.is_hold_alive() {
                    continue;
                }
                note.y_offset = start_off;
                self.vwoosh_tweens.push(VwooshTween {
                    note_idx: idx,
                    start_y_offset: start_off,
                    end_y_offset: 0.0,
                    elapsed_s: 0.0,
                    duration_s: VWOOSH_DURATION_S,
                    ease: EaseKind::ExpoOut,
                    kill_on_finish: false,
                });
            }
        }
    }

    pub fn update_notes(&mut self, elapsed_s: f64, song_pos_ms: f64, start_timestamp_ms: f64) {
        self.song_position_ms = song_pos_ms;
        self.visual_song_position = song_pos_ms;

        if !self.has_notes_on_screen() {
            self.ghost_tap_timer = (self.ghost_tap_timer - elapsed_s).max(0.0);
        }
        for i in 0..KEY_COUNT {
            let held = !self.held_keys[i].is_empty();
            self.receptors[i].tick(elapsed_s, held);
            if !held && self.is_player {
                self.vibrations.statuses[i] = NoteVibrationStatus::Idle;
            }
        }
        self.tick_vwoosh(elapsed_s);
        self.advance_spawn_window(song_pos_ms, start_timestamp_ms);
        self.retire_offscreen_notes(song_pos_ms);
    }

    pub fn tick_vwoosh(&mut self, elapsed_s: f64) {
        if self.vwoosh_tweens.is_empty() {
            return;
        }
        let mut i = 0;
        while i < self.vwoosh_tweens.len() {
            let mut tw = self.vwoosh_tweens[i];
            tw.elapsed_s += elapsed_s;
            let t = tw.ease.eval((tw.elapsed_s / tw.duration_s).clamp(0.0, 1.0)) as f32;
            if let Some(note) = self.notes.get_mut(tw.note_idx) {
                note.y_offset = tw.start_y_offset + (tw.end_y_offset - tw.start_y_offset) * t;
                if tw.elapsed_s >= tw.duration_s && tw.kill_on_finish {
                    note.killed = true;
                    note.hold_killed = true;
                }
            }
            if tw.elapsed_s >= tw.duration_s {
                self.vwoosh_tweens.swap_remove(i);
            } else {
                self.vwoosh_tweens[i] = tw;
                i += 1;
            }
        }
    }

    fn advance_spawn_window(&mut self, song_pos_ms: f64, start_timestamp_ms: f64) {
        let hit_window_start = song_pos_ms - self.hit_window_ms.max(HIT_WINDOW_MS);
        let render_dist = self.render_distance_ms();
        let render_window_start = match &self.scroll_velocity {
            Some(sv) => sv
                .visible_horizon_ms(song_pos_ms, render_dist)
                .max(song_pos_ms + render_dist),
            None => song_pos_ms.max(self.visual_song_position) + render_dist,
        };
        while self.next_note_index < self.notes.len() {
            let note = &self.notes[self.next_note_index];
            if note.data.time_ms < start_timestamp_ms || note.data.time_ms < hit_window_start {
                self.next_note_index += 1;
                continue;
            }
            if note.data.time_ms > render_window_start {
                break;
            }
            if !note.killed {
                self.pending_incoming_notes.push(self.next_note_index);
            }
            self.next_note_index += 1;
        }
    }

    fn retire_offscreen_notes(&mut self, song_pos_ms: f64) {
        let render_dist = self.render_distance_ms();
        let vis_pos = self.visual_song_position;
        let rec_y = self.receptor_y();
        let rate = self.scroll_rate();
        let downscroll = self.is_downscroll;

        for idx in self.active_start_index..self.next_note_index.min(self.notes.len()) {
            let dist_ms = {
                let note = &self.notes[idx];
                match &self.scroll_velocity {
                    Some(sv) => sv.distance_ms(vis_pos, note.data.time_ms),
                    None => note.data.time_ms - vis_pos,
                }
            };
            let note = &mut self.notes[idx];
            if !note.killed && (note.handled_miss || note.has_been_hit) {
                let y = rec_y + (dist_ms * rate) as f32 + note.y_offset;
                let offscreen = if downscroll { y < -450.0 } else { y > 450.0 };
                if offscreen {
                    note.killed = true;
                }
            }
            if note.is_hold_note() && !note.hold_killed && note.hold_dropped {
                // Script windows widen the tail release window by osu!lazer's leniency.
                let tail_grace = (self.hit_window_ms * LAZER_TAIL_RELEASE_LENIENCE)
                    .max(HIT_WINDOW_MS)
                    .max(LAZER_TAIL_MEH_WINDOW_MS);
                let window_end = note.data.time_ms
                    + note.data.sustain_length_ms
                    + tail_grace
                    + render_dist / 8.0;
                if song_pos_ms >= window_end {
                    note.hold_killed = true;
                }
            }
        }
        while self.active_start_index < self.next_note_index
            && self.notes[self.active_start_index].killed
            && !self.notes[self.active_start_index].is_hold_alive()
        {
            self.active_start_index += 1;
        }
    }
}
