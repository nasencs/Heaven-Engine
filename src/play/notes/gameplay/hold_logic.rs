use crate::scripting::{HookKind, ScriptEvent, ScriptValue};
use crate::utils::constants::{
    COMBO_POPUP_THRESHOLD, HEALTH_GHOST_MISS_PENALTY, HEALTH_HOLD_BONUS_PER_SECOND,
    HEALTH_HOLD_DROP_PENALTY_MAX, HEALTH_HOLD_DROP_PENALTY_PER_SECOND, HEALTH_MAX, HEALTH_MIN,
    HEALTH_MISS_BONUS, HOLD_DROP_PENALTY_THRESHOLD_MS, KEY_COUNT, LAZER_TAIL_MEH_WINDOW_MS,
    LAZER_TAIL_RELEASE_LENIENCE, MS_PER_SEC, SCORE_GHOST_MISS_PENALTY, SCORE_HOLD_BONUS_PER_SECOND,
    SCORE_HOLD_DROP_PENALTY_PER_SECOND, SUSTAIN_MIN_REMAINING_MS,
};

use crate::play::hud::judgement::{
    Judgement, JudgementTier, LazerJudgement, judge_custom, judge_lazer_tail, miss_score,
};
use crate::play::hud::popups::PopupEvent;
use crate::play::notes::data::{ActiveHold, NoteDirection, process_note_window};
use crate::play::notes::strum::{CharNoteSignal, HoldCoverCmd};
use crate::play::scene::PlayState;
use crate::play::types::PreciseInputEvent;

/// Judgement of a long-note tail released `tail_diff_ms` from its end. Script windows
/// (`set_judgements`), when set, decide the tier like they do for heads, with osu!lazer's
/// release leniency (`None` = outside every window, a miss); osu!lazer's own judgement keeps
/// score and accuracy.
pub(crate) fn judge_tail_release(
    tiers: &[JudgementTier],
    tail_diff_ms: f64,
) -> (LazerJudgement, Option<Option<JudgementTier>>) {
    let lazer = judge_lazer_tail(tail_diff_ms);
    if tiers.is_empty() {
        return (lazer, None);
    }
    let tier = judge_custom(tiers, tail_diff_ms / LAZER_TAIL_RELEASE_LENIENCE).cloned();
    let lazer = super::gameplay::lazer_judgement_with_tiers(lazer, Some(&tier));
    (lazer, Some(tier))
}

/// How far from a long note's end its release is still judged: the widest script window with
/// the release leniency when `set_judgements` is in use, else osu!lazer's tail Meh window.
pub(crate) fn tail_release_window_ms(tiers: &[JudgementTier]) -> f64 {
    tiers
        .iter()
        .map(|t| t.window_ms)
        .reduce(f64::max)
        .map_or(LAZER_TAIL_MEH_WINDOW_MS, |w| {
            w * LAZER_TAIL_RELEASE_LENIENCE
        })
}

fn compute_hold_remaining_ms(hold: &ActiveHold, pos_ms: f64) -> f64 {
    if pos_ms > hold.strum_time_ms {
        (hold.end_ms - pos_ms).clamp(0.0, hold.full_length_ms)
    } else {
        hold.full_length_ms
    }
}

impl PlayState {
    pub(super) fn process_opponent_notes(&mut self, pos_ms: f64) {
        let start = self.opponent_strumline.active_start_index;
        let end = self
            .opponent_strumline
            .next_note_index
            .min(self.opponent_strumline.notes.len());

        for idx in start..end {
            let res = {
                let note = &mut self.opponent_strumline.notes[idx];
                process_note_window(note, pos_ms, false)
            };
            if !res.botplay_hit {
                continue;
            }
            let (
                is_hold,
                lane,
                note_id,
                strum_time_ms,
                full_length_ms,
                end_ms,
                rem,
                scoreable,
                note_kind,
                note_params,
            ) = {
                let note = &self.opponent_strumline.notes[idx];
                (
                    note.is_hold_note(),
                    note.lane,
                    note.data.id,
                    note.data.time_ms,
                    note.data.sustain_length_ms,
                    note.data.time_ms + note.data.sustain_length_ms,
                    (note.data.time_ms + note.data.sustain_length_ms - pos_ms)
                        .clamp(0.0, note.data.sustain_length_ms),
                    note.data.scoreable,
                    note.data.kind.clone(),
                    note.data.params_value(),
                )
            };
            let vocals_before = self.opponent_vocals_volume;
            self.opponent_vocals_volume = 1.0;
            self.opponent_strumline.hit_note(idx, true);
            self.pending_hooks.push((
                HookKind::OpponentNoteHit,
                ScriptEvent::new(HookKind::OpponentNoteHit)
                    .with_field("id", note_id as i64)
                    .with_field("note_idx", idx as i64)
                    .with_field("dir", lane.index() as i64)
                    .with_field("time", strum_time_ms)
                    .with_field("length", full_length_ms)
                    .with_field("kind", note_kind.clone().unwrap_or_default())
                    .with_field("params", note_params)
                    .with_field("is_hold", is_hold)
                    .with_field("started_hold", is_hold)
                    .with_field("vocals_before", vocals_before)
                    .with_field("is_player", false)
                    .with_field("play_anim", true),
            ));
            self.opponent_strumline
                .pending_char_events
                .push(CharNoteSignal::Hit {
                    direction: lane,
                    note_kind,
                    good_judgement: None,
                    combo: 0,
                });
            if is_hold {
                self.opponent_strumline.retire_replaced_hold(lane, idx);
                self.opponent_strumline.active_holds[lane.index()] = Some(ActiveHold {
                    note_idx: idx,
                    note_id,
                    lane,
                    strum_time_ms,
                    full_length_ms,
                    end_ms,
                    remaining_ms: rem,
                    dropped: false,
                    handled_miss: false,
                    scoreable,
                    hit_base: true,
                    body_judged: false,
                    body_broken: false,
                });
            }
        }

        for lane_idx in 0..KEY_COUNT {
            let Some(mut hold) = self.opponent_strumline.active_holds[lane_idx] else {
                continue;
            };
            hold.remaining_ms = compute_hold_remaining_ms(&hold, pos_ms);
            if let Some(note) = self.opponent_strumline.notes.get_mut(hold.note_idx) {
                note.hold_remaining_ms = hold.remaining_ms;
                if hold.remaining_ms <= 0.0 {
                    note.hold_killed = true;
                }
            }
            if hold.remaining_ms <= 0.0 {
                self.opponent_strumline.active_holds[lane_idx] = None;
                self.opponent_strumline.play_static(hold.lane);
                self.opponent_strumline
                    .pending_hold_covers
                    .push(HoldCoverCmd::Kill(hold.lane));
            } else {
                self.opponent_strumline.hold_confirm(hold.lane);
                self.opponent_strumline
                    .pending_char_events
                    .push(CharNoteSignal::HoldTick);
                self.opponent_strumline.active_holds[lane_idx] = Some(hold);
            }
        }
    }

    /// Finalizes a V-Slice active hold when the bot releases at `release_ms >= hold.end_ms`
    /// (including after a large frame spike that skipped past the entire sustain duration).
    pub(super) fn complete_vslice_hold_lane(&mut self, lane_idx: usize, release_ms: f64) {
        let Some(hold) = self.player_strumline.active_holds[lane_idx] else {
            return;
        };
        if release_ms + 1e-6 < hold.end_ms {
            return;
        }
        self.player_strumline.active_holds[lane_idx] = None;
        if let Some(note) = self.player_strumline.notes.get_mut(hold.note_idx) {
            note.hold_remaining_ms = 0.0;
            note.hold_killed = true;
        }
        if hold.scoreable && hold.remaining_ms > 0.0 {
            let rem_sec = hold.remaining_ms / MS_PER_SEC;
            self.song_score += SCORE_HOLD_BONUS_PER_SECOND * rem_sec;
            self.health = (self.health + HEALTH_HOLD_BONUS_PER_SECOND * rem_sec)
                .clamp(HEALTH_MIN, HEALTH_MAX);
        }
        self.player_vocals_volume = 1.0;
        self.player_strumline
            .pending_hold_covers
            .push(HoldCoverCmd::End(hold.lane));
    }

    pub(super) fn process_player_holds(&mut self, elapsed_s: f64, pos_ms: f64) {
        if self.lazer_scoring {
            self.process_lazer_player_holds(elapsed_s, pos_ms);
            return;
        }
        for lane_idx in 0..KEY_COUNT {
            let Some(mut hold) = self.player_strumline.active_holds[lane_idx] else {
                continue;
            };
            hold.remaining_ms = compute_hold_remaining_ms(&hold, pos_ms);
            let held = self.player_strumline.is_key_held(hold.lane);
            // V-Slice only flags hold drops after the note's strum_time has passed.
            let dropped_now = !hold.dropped && pos_ms > hold.strum_time_ms && !held;

            if !hold.dropped && !dropped_now {
                if let Some(note) = self.player_strumline.notes.get_mut(hold.note_idx) {
                    note.hold_remaining_ms = hold.remaining_ms;
                    if hold.remaining_ms <= 0.0 {
                        note.hold_killed = true;
                    }
                }
                if hold.remaining_ms <= 0.0 {
                    self.player_strumline.active_holds[lane_idx] = None;
                    if self.player_strumline.is_key_held(hold.lane) {
                        self.player_strumline.play_press(hold.lane);
                    } else {
                        self.player_strumline.play_static(hold.lane);
                    }
                    self.player_strumline
                        .pending_hold_covers
                        .push(HoldCoverCmd::End(hold.lane));
                    continue;
                }

                self.player_vocals_volume = 1.0;
                if hold.scoreable {
                    self.song_score += SCORE_HOLD_BONUS_PER_SECOND * elapsed_s;
                    self.health = (self.health + HEALTH_HOLD_BONUS_PER_SECOND * elapsed_s)
                        .clamp(HEALTH_MIN, HEALTH_MAX);
                }
                self.player_strumline.hold_confirm(hold.lane);
                self.player_strumline
                    .pending_char_events
                    .push(CharNoteSignal::HoldTick);
                self.player_strumline.active_holds[lane_idx] = Some(hold);
            } else if hold.remaining_ms <= SUSTAIN_MIN_REMAINING_MS {
                // Once the sustain trail has reached its visual minimum cutoff, releasing
                // finishes the hold cleanly instead of killing the cover or flagging a drop.
                if let Some(note) = self.player_strumline.notes.get_mut(hold.note_idx) {
                    note.hold_remaining_ms = 0.0;
                    note.hold_killed = true;
                }
                self.player_strumline.play_static(hold.lane);
                self.player_strumline
                    .pending_hold_covers
                    .push(HoldCoverCmd::End(hold.lane));
                self.player_strumline.active_holds[lane_idx] = None;
            } else {
                hold.dropped = true;
                if let Some(note) = self.player_strumline.notes.get_mut(hold.note_idx) {
                    note.hold_dropped = true;
                    note.hold_remaining_ms = hold.remaining_ms;
                    note.hold_killed = true;
                }
                self.player_strumline.play_static(hold.lane);
                self.player_strumline
                    .pending_hold_covers
                    .push(HoldCoverCmd::Kill(hold.lane));

                // V-Slice (PlayState.hx) skips penalties and NOTE_HOLD_DROP events
                // when the remaining hold length is within HOLD_DROP_PENALTY_THRESHOLD_MS.
                if !hold.handled_miss
                    && !self.is_bot_play_mode
                    && hold.scoreable
                    && hold.remaining_ms > HOLD_DROP_PENALTY_THRESHOLD_MS
                {
                    hold.handled_miss = true;
                    let prev_combo = self.tallies.combo;
                    let prev_max_combo = self.tallies.max_combo;
                    let prev_health = self.health;
                    let rem_sec = hold.remaining_ms / MS_PER_SEC;
                    let score_change = SCORE_HOLD_DROP_PENALTY_PER_SECOND * rem_sec;
                    let health_uncapped = rem_sec * HEALTH_HOLD_DROP_PENALTY_PER_SECOND;
                    let health_max = HEALTH_HOLD_DROP_PENALTY_MAX
                        - if hold.hit_base {
                            -HEALTH_MISS_BONUS
                        } else {
                            0.0
                        };
                    let health_change = health_uncapped.clamp(health_max, 0.0);

                    self.break_combo();
                    self.player_vocals_volume = 0.0;
                    self.pending_miss_sfx = true;
                    self.song_score += score_change;
                    self.health = (self.health + health_change).clamp(HEALTH_MIN, HEALTH_MAX);
                    let applied_health_delta = self.health - prev_health;
                    self.pending_hooks.push((
                        HookKind::HoldDrop,
                        ScriptEvent::new(HookKind::HoldDrop)
                            .with_field("id", hold.note_id as i64)
                            .with_field("params", self.player_note_params(hold.note_idx))
                            .with_field("dir", hold.lane.index() as i64)
                            .with_field("remaining_ms", hold.remaining_ms)
                            .with_field("health_change", applied_health_delta)
                            .with_field("score_change", score_change)
                            .with_field("combo_before", prev_combo as i64)
                            .with_field("max_combo_before", prev_max_combo as i64)
                            .with_field("play_sound", true)
                            .with_field("play_anim", true),
                    ));
                    self.player_strumline
                        .pending_char_events
                        .push(CharNoteSignal::HoldDrop {
                            direction: hold.lane,
                            is_combo_break: true,
                            combo_before: prev_combo,
                        });
                }
                self.player_strumline.active_holds[lane_idx] = None;
            }
        }
    }

    pub(super) fn apply_missed_hold_head_penalty(&mut self, sustain_length_ms: f64) {
        if sustain_length_ms <= HOLD_DROP_PENALTY_THRESHOLD_MS {
            return;
        }
        // Matches V-Slice PlayState.hx: when the base note was already missed,
        // apply the remaining sustain score penalty without extra health loss.
        let rem_sec = sustain_length_ms / MS_PER_SEC;
        self.song_score += SCORE_HOLD_DROP_PENALTY_PER_SECOND * rem_sec;
    }

    /// `e.params` of the player note at `note_idx` (an empty map when it is gone).
    fn player_note_params(&self, note_idx: usize) -> ScriptValue {
        self.player_strumline.notes.get(note_idx).map_or_else(
            || ScriptValue::Map(Default::default()),
            |n| n.data.params_value(),
        )
    }

    fn break_combo(&mut self) {
        if self.popups_visible && self.tallies.combo >= COMBO_POPUP_THRESHOLD {
            self.pending_popups
                .push(crate::play::hud::popups::PopupEvent {
                    judgement: None,
                    combo: Some(0),
                    tier: None,
                });
        }
        self.tallies.combo = 0;
        self.tallies.combo_breaks = self.tallies.combo_breaks.saturating_add(1);
    }

    pub fn on_note_miss(&mut self, health_change: f64) {
        self.player_vocals_volume = 0.0;
        self.pending_miss_sfx = true;
        self.apply_score(
            f64::from(miss_score()),
            Judgement::Miss,
            health_change,
            true,
        );
    }

    pub fn ghost_note_miss(&mut self, direction: NoteDirection, has_possible_notes: bool) {
        let prev_health = self.health;
        let vocals_before = self.player_vocals_volume;
        let combo_before = self.tallies.combo;
        let combo_breaks_before = self.tallies.combo_breaks;
        self.player_vocals_volume = 0.0;
        self.pending_miss_sfx = true;
        let score_change = if self.lazer_scoring {
            self.break_combo();
            0.0
        } else {
            self.song_score += SCORE_GHOST_MISS_PENALTY;
            SCORE_GHOST_MISS_PENALTY
        };
        self.health = (self.health + HEALTH_GHOST_MISS_PENALTY).clamp(HEALTH_MIN, HEALTH_MAX);
        let applied_health_delta = self.health - prev_health;
        self.pending_hooks.push((
            HookKind::GhostMiss,
            ScriptEvent::new(HookKind::GhostMiss)
                .with_field("dir", direction.index() as i64)
                .with_field("has_possible_notes", has_possible_notes)
                .with_field("health_change", applied_health_delta)
                .with_field("score_change", score_change)
                .with_field("vocals_before", vocals_before)
                .with_field("combo_before", combo_before as i64)
                .with_field("combo_breaks_before", combo_breaks_before as i64)
                .with_field("play_sound", true)
                .with_field("play_anim", true),
        ));
    }

    pub fn apply_score(
        &mut self,
        score: f64,
        judgement: Judgement,
        health_change: f64,
        is_combo_break: bool,
    ) {
        judgement.record(&mut self.tallies);
        self.song_score += score;
        self.health = (self.health + health_change).clamp(HEALTH_MIN, HEALTH_MAX);
        if is_combo_break {
            self.break_combo();
        } else {
            self.tallies.combo += 1;
            self.tallies.max_combo = self.tallies.max_combo.max(self.tallies.combo);
        }
    }

    pub(super) fn record_lazer_tally(
        &mut self,
        judgement: LazerJudgement,
        health_change: f64,
    ) -> f64 {
        self.record_lazer_tally_with(judgement, health_change, judgement.is_combo_break())
    }

    /// [`Self::record_lazer_tally`] with the combo break decided by the caller (script
    /// judgement windows can break combo on hits osu!lazer keeps).
    pub(super) fn record_lazer_tally_with(
        &mut self,
        judgement: LazerJudgement,
        health_change: f64,
        combo_break: bool,
    ) -> f64 {
        judgement.to_popup_judgement().record(&mut self.tallies);
        if combo_break {
            self.break_combo();
        } else {
            self.tallies.combo += 1;
            self.tallies.max_combo = self.tallies.max_combo.max(self.tallies.combo);
        }
        let combo_after = self.tallies.combo;
        self.lazer_score.record_judgement(judgement, combo_after);
        let prev_score = self.song_score;
        self.song_score = self.lazer_score.total_score();
        self.health = (self.health + health_change).clamp(HEALTH_MIN, HEALTH_MAX);
        self.song_score - prev_score
    }

    pub(super) fn apply_lazer_miss(&mut self, health_change: f64) -> f64 {
        self.player_vocals_volume = 0.0;
        self.pending_miss_sfx = true;
        self.record_lazer_tally(LazerJudgement::Miss, health_change)
    }

    fn apply_lazer_body_combo_break(&mut self, hold: &ActiveHold) {
        let prev_combo = self.tallies.combo;
        let prev_max_combo = self.tallies.max_combo;
        let prev_health = self.health;
        let prev_score = self.song_score;

        self.lazer_score.record_body_break();
        self.break_combo();
        if self.popups_visible && prev_combo < COMBO_POPUP_THRESHOLD {
            self.pending_popups.push(PopupEvent {
                judgement: Some(Judgement::Miss),
                combo: Some(0),
                tier: None,
            });
        } else if let Some(last) = self.pending_popups.last_mut()
            && last.judgement.is_none()
        {
            last.judgement = Some(Judgement::Miss);
        }
        self.song_score = self.lazer_score.total_score();
        self.player_vocals_volume = 0.0;
        self.pending_miss_sfx = true;
        self.health = (self.health + HEALTH_MISS_BONUS).clamp(HEALTH_MIN, HEALTH_MAX);

        let health_delta = self.health - prev_health;
        let score_delta = self.song_score - prev_score;
        self.pending_hooks.push((
            HookKind::HoldDrop,
            ScriptEvent::new(HookKind::HoldDrop)
                .with_field("id", hold.note_id as i64)
                .with_field("params", self.player_note_params(hold.note_idx))
                .with_field("dir", hold.lane.index() as i64)
                .with_field("remaining_ms", hold.remaining_ms)
                .with_field("health_change", health_delta)
                .with_field("score_change", score_delta)
                .with_field("combo_before", prev_combo as i64)
                .with_field("max_combo_before", prev_max_combo as i64)
                .with_field("play_sound", true)
                .with_field("play_anim", true),
        ));
        self.player_strumline
            .pending_char_events
            .push(CharNoteSignal::HoldDrop {
                direction: hold.lane,
                is_combo_break: true,
                combo_before: prev_combo,
            });
    }

    /// Scores a long-note tail. `tier` is the script judgement of the release (`None` without
    /// `set_judgements`, and for misses).
    pub(super) fn apply_lazer_tail_result(
        &mut self,
        hold: &ActiveHold,
        judgement: LazerJudgement,
        tier: Option<JudgementTier>,
        tail_diff_ms: f64,
    ) {
        let prev_combo = self.tallies.combo;
        let prev_max_combo = self.tallies.max_combo;
        let prev_health = self.health;
        let note_kind = self
            .player_strumline
            .notes
            .get(hold.note_idx)
            .and_then(|n| n.data.kind.clone());
        let note_params = self.player_note_params(hold.note_idx);

        if matches!(judgement, LazerJudgement::Miss) {
            let score_delta = self.apply_lazer_miss(HEALTH_MISS_BONUS);
            let health_delta = self.health - prev_health;
            if self.popups_visible && prev_combo < COMBO_POPUP_THRESHOLD {
                self.pending_popups.push(PopupEvent {
                    judgement: Some(Judgement::Miss),
                    combo: Some(0),
                    tier: None,
                });
            }
            self.pending_hooks.push((
                HookKind::NoteMiss,
                ScriptEvent::new(HookKind::NoteMiss)
                    .with_field("id", hold.note_id as i64)
                    .with_field("dir", hold.lane.index() as i64)
                    .with_field("time", hold.end_ms)
                    .with_field("length", 0.0_f64)
                    .with_field("kind", note_kind.unwrap_or_default())
                    .with_field("params", note_params)
                    .with_field("health_change", health_delta)
                    .with_field("score_change", score_delta)
                    .with_field("combo_before", prev_combo as i64)
                    .with_field("max_combo_before", prev_max_combo as i64)
                    .with_field("is_hold_tail", true)
                    .with_field("play_sound", true)
                    .with_field("play_anim", true),
            ));
            self.player_strumline
                .pending_char_events
                .push(CharNoteSignal::Miss {
                    direction: hold.lane,
                    combo_before: prev_combo,
                });
            return;
        }

        let popup_judgement = tier
            .as_ref()
            .map_or_else(|| judgement.to_popup_judgement(), |t| t.base);
        let health = tier
            .as_ref()
            .map_or_else(|| judgement.health_change(), |t| t.health_change());
        let combo_break = tier
            .as_ref()
            .map_or_else(|| judgement.is_combo_break(), |t| t.is_combo_break());
        let splash = tier
            .as_ref()
            .map_or_else(|| judgement.spawns_splash(), |t| t.spawns_splash());
        self.tallies.total_notes_hit += 1;
        let score_delta = self.record_lazer_tally_with(judgement, health, combo_break);
        if let Some(t) = &tier {
            *self.judgement_counts.entry(t.name.clone()).or_insert(0) += 1;
        }
        self.player_vocals_volume = 1.0;
        let does_notesplash = splash && self.player_strumline.show_notesplash;
        if does_notesplash {
            self.player_strumline.pending_splashes.push(hold.lane);
        }
        if self.popups_visible {
            let combo = (self.tallies.combo >= COMBO_POPUP_THRESHOLD).then_some(self.tallies.combo);
            self.pending_popups.push(PopupEvent {
                judgement: Some(popup_judgement),
                combo,
                tier: tier.as_ref().map(|t| t.name.clone()),
            });
        }
        let health_delta = self.health - prev_health;
        self.player_strumline
            .pending_char_events
            .push(CharNoteSignal::TailHit {
                direction: hold.lane,
                good_judgement: !combo_break,
                combo: self.tallies.combo,
            });
        self.pending_hooks.push((
            HookKind::NoteHit,
            ScriptEvent::new(HookKind::NoteHit)
                .with_field("id", hold.note_id as i64)
                .with_field("note_idx", hold.note_idx as i64)
                .with_field("dir", hold.lane.index() as i64)
                .with_field("time", hold.end_ms)
                .with_field("length", 0.0_f64)
                .with_field("kind", note_kind.unwrap_or_default())
                .with_field("params", note_params)
                .with_field(
                    "judgement",
                    tier.as_ref()
                        .map_or(popup_judgement.as_str(), |t| t.name.as_str()),
                )
                .with_field("base_judgement", popup_judgement.as_str())
                .with_field("lazer_judgement", judgement.as_str())
                .with_field("score", score_delta)
                .with_field("health_change", health_delta)
                .with_field("combo", self.tallies.combo as i64)
                .with_field("combo_before", prev_combo as i64)
                .with_field("max_combo_before", prev_max_combo as i64)
                .with_field("is_hold", true)
                .with_field("is_hold_tail", true)
                .with_field("is_player", true)
                .with_field("diff_ms", tail_diff_ms)
                .with_field("scoreable", true)
                .with_field("does_notesplash", does_notesplash)
                .with_field("play_anim", true),
        ));
    }

    pub(super) fn try_judge_lazer_tail_release(&mut self, input: PreciseInputEvent) {
        let lane_idx = input.direction.index();
        let Some(hold) = self.player_strumline.active_holds[lane_idx] else {
            return;
        };
        let release_ms = input.song_position_ms - input.latency_ms;
        let tail_diff_ms = release_ms - hold.end_ms;
        if tail_diff_ms.abs() > tail_release_window_ms(&self.judgement_tiers) {
            return;
        }
        self.player_strumline.active_holds[lane_idx] = None;
        if let Some(note) = self.player_strumline.notes.get_mut(hold.note_idx) {
            note.hold_remaining_ms = 0.0;
            note.hold_killed = true;
        }
        self.player_strumline
            .pending_hold_covers
            .push(HoldCoverCmd::End(hold.lane));

        if hold.scoreable {
            match judge_tail_release(&self.judgement_tiers, tail_diff_ms) {
                // Inside the tail window but outside every script window: a miss.
                (_, Some(None)) => {
                    self.apply_lazer_tail_result(&hold, LazerJudgement::Miss, None, tail_diff_ms)
                }
                (judgement, tier) => {
                    self.apply_lazer_tail_result(&hold, judgement, tier.flatten(), tail_diff_ms);
                }
            }
        }
    }

    fn process_lazer_player_holds(&mut self, elapsed_s: f64, pos_ms: f64) {
        let tail_window_ms = tail_release_window_ms(&self.judgement_tiers);
        for lane_idx in 0..KEY_COUNT {
            let Some(mut hold) = self.player_strumline.active_holds[lane_idx] else {
                continue;
            };
            hold.remaining_ms = compute_hold_remaining_ms(&hold, pos_ms);

            let held = self.player_strumline.is_key_held(hold.lane);
            let tail_window_start_ms = (hold.end_ms - tail_window_ms).max(hold.strum_time_ms);
            let tail_window_end_ms = hold.end_ms + tail_window_ms;

            if let Some(note) = self.player_strumline.notes.get_mut(hold.note_idx) {
                note.hold_remaining_ms = hold.remaining_ms;
            }

            if pos_ms > tail_window_end_ms {
                if let Some(note) = self.player_strumline.notes.get_mut(hold.note_idx) {
                    note.hold_remaining_ms = 0.0;
                    note.hold_killed = true;
                }
                self.player_strumline
                    .pending_hold_covers
                    .push(HoldCoverCmd::Kill(hold.lane));
                if hold.scoreable {
                    self.apply_lazer_tail_result(
                        &hold,
                        LazerJudgement::Miss,
                        None,
                        pos_ms - hold.end_ms,
                    );
                }
                self.player_strumline.active_holds[lane_idx] = None;
                continue;
            }

            if held {
                hold.dropped = false;
                if let Some(note) = self.player_strumline.notes.get_mut(hold.note_idx) {
                    note.hold_dropped = false;
                }
                if pos_ms >= tail_window_start_ms {
                    hold.body_judged = true;
                }
                if pos_ms <= hold.end_ms {
                    self.player_vocals_volume = 1.0;
                    if hold.scoreable {
                        self.health = (self.health + HEALTH_HOLD_BONUS_PER_SECOND * elapsed_s)
                            .clamp(HEALTH_MIN, HEALTH_MAX);
                    }
                    self.player_strumline.hold_confirm(hold.lane);
                    self.player_strumline
                        .pending_char_events
                        .push(CharNoteSignal::HoldTick);
                }
            } else if pos_ms > hold.strum_time_ms && pos_ms < tail_window_start_ms {
                hold.dropped = true;
                if let Some(note) = self.player_strumline.notes.get_mut(hold.note_idx) {
                    note.hold_dropped = true;
                }
                self.player_strumline.play_static(hold.lane);
                self.player_strumline
                    .pending_hold_covers
                    .push(HoldCoverCmd::Kill(hold.lane));
                if !hold.body_judged {
                    hold.body_judged = true;
                    hold.body_broken = true;
                    if hold.scoreable {
                        self.apply_lazer_body_combo_break(&hold);
                    }
                }
            } else {
                // Before `strum_time_ms` or already inside the tail window with key unheld:
                // keep the hold alive until released or `tail_window_end_ms` expires.
                if let Some(note) = self.player_strumline.notes.get_mut(hold.note_idx) {
                    note.hold_dropped = true;
                }
            }

            self.player_strumline.active_holds[lane_idx] = Some(hold);
        }
    }
}
