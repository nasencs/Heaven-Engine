use std::sync::Arc;

use crate::play::hud::judgement::Judgement;
use crate::play::hud::popups::PopupEvent;
use crate::scripting::{ScriptCommand, ScrollVelocityPoint, TweenProp};
use crate::utils::constants::KEY_COUNT;
use crate::utils::easing::EaseKind;

use super::super::camera::events::parse_raw_song_event;
use super::super::notes::data::NoteDirection;
use super::super::notes::strum::{ReceptorState, Strumline};
use super::super::playlist::PlayStatePlaylist;
use super::super::scene::PlayState;
use super::super::types::PlayPhase;
use super::super::types::{PauseMode, SongEventData};

fn parse_judgement(raw: &str) -> Option<Judgement> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "sick" => Some(Judgement::Sick),
        "good" => Some(Judgement::Good),
        "bad" => Some(Judgement::Bad),
        "shit" => Some(Judgement::Shit),
        "miss" => Some(Judgement::Miss),
        _ => None,
    }
}

fn mutate_strumline_note(
    strum: &mut Strumline,
    id: usize,
    time_ms: Option<f64>,
    dir: Option<usize>,
    length_ms: Option<f64>,
    kind: Option<&str>,
    scoreable: Option<bool>,
    alpha: Option<f32>,
) -> bool {
    let Some(note) = strum.notes.iter_mut().find(|n| n.data.id == id) else {
        return false;
    };
    if let Some(t) = time_ms {
        note.data.time_ms = t;
    }
    if let Some(d) = dir
        && let Some(nd) = NoteDirection::from_index(d % KEY_COUNT)
    {
        note.data.direction = d % KEY_COUNT;
        note.lane = nd;
    }
    if let Some(len) = length_ms {
        let clamped = len.max(0.0);
        note.data.sustain_length_ms = clamped;
        note.hold_remaining_ms = note.hold_remaining_ms.min(clamped);
    }
    if let Some(k) = kind {
        note.data.kind = (!k.trim().is_empty()).then(|| k.to_string());
    }
    if let Some(sc) = scoreable {
        note.data.scoreable = sc;
    }
    if let Some(a) = alpha {
        note.script_alpha = a.clamp(0.0, 1.0);
    }
    if time_ms.is_some() {
        strum
            .notes
            .sort_by(|a, b| a.data.time_ms.total_cmp(&b.data.time_ms));
        strum.active_start_index = 0;
        strum.next_note_index = 0;
    }
    true
}

fn parse_strumline_side(side: &str) -> (bool, bool, &'static str) {
    match side.trim().to_ascii_lowercase().as_str() {
        "player" | "ply" | "bf" | "boyfriend" | "p1" | "0" => (true, false, "player"),
        "opponent" | "opp" | "dad" | "p2" | "1" => (false, true, "opponent"),
        _ => (true, true, "both"),
    }
}

fn remove_sv_events_for_side<F>(
    events: &mut Vec<SongEventData>,
    norm_side: &str,
    mut matches_pred: F,
) where
    F: FnMut(&SongEventData) -> bool,
{
    let mut i = 0;
    while i < events.len() {
        let ev = &mut events[i];
        if ev.kind == "ScrollVelocity" && matches_pred(ev) {
            let target = ev.strumline_target.trim().to_ascii_lowercase();
            let is_both = matches!(target.as_str(), "" | "both" | "all");
            if norm_side == "both" {
                events.remove(i);
                continue;
            } else if is_both {
                ev.strumline_target = if norm_side == "player" {
                    "opponent".to_string()
                } else {
                    "player".to_string()
                };
            } else {
                let (_, _, ev_side) = parse_strumline_side(&target);
                if ev_side == norm_side {
                    events.remove(i);
                    continue;
                }
            }
        }
        i += 1;
    }
}

fn sv_point_to_event(p: &ScrollVelocityPoint, norm_side: &str) -> SongEventData {
    let time_ms = p.time_ms.max(0.0);
    let mut raw = serde_json::Map::new();
    if let Some(v) = p.velocity {
        raw.insert("velocity".to_string(), serde_json::json!(v));
    }
    if let Some(sv) = p.start_velocity {
        raw.insert("startVelocity".to_string(), serde_json::json!(sv));
        raw.insert("useStart".to_string(), serde_json::json!(true));
    }
    if let Some(j) = p.jump_ms {
        raw.insert("jump".to_string(), serde_json::json!(j));
    }
    if p.duration_s > 0.0 {
        raw.insert(
            "durationMs".to_string(),
            serde_json::json!(p.duration_s * 1000.0),
        );
    } else if let Some(steps) = p.duration_steps {
        raw.insert("duration".to_string(), serde_json::json!(steps));
    }
    raw.insert("ease".to_string(), serde_json::json!(p.ease));
    raw.insert("easeDir".to_string(), serde_json::json!(p.ease_dir));
    raw.insert("strumline".to_string(), serde_json::json!(norm_side));

    SongEventData {
        time_ms,
        kind: "ScrollVelocity".to_string(),
        triggered: true,
        duration_s: p.duration_s.max(0.0),
        duration_steps: p.duration_steps,
        scroll_velocity: p.velocity,
        start_velocity: p.start_velocity,
        jump_ms: p.jump_ms,
        use_start: p.start_velocity.is_some(),
        ease: p.ease.clone(),
        ease_dir: p.ease_dir.clone(),
        strumline_target: norm_side.to_string(),
        raw_value: serde_json::Value::Object(raw),
        ..Default::default()
    }
}

impl PlayState {
    fn receptor_mut(&mut self, lane: usize) -> Option<&mut ReceptorState> {
        if lane < KEY_COUNT {
            self.player_strumline.receptors.get_mut(lane)
        } else {
            self.opponent_strumline.receptors.get_mut(lane - KEY_COUNT)
        }
    }

    /// Applies state-level script commands and updates caches. Returns `true` if fully handled
    /// without needing downstream ECS execution in [`PlayPlugin`](super::PlayPlugin).
    pub fn apply_state_script_command(
        &mut self,
        cmd: &ScriptCommand,
        playlist: &mut PlayStatePlaylist,
    ) -> bool {
        match cmd {
            ScriptCommand::StartCutscene(source) => {
                self.cutscenes.request(
                    source.clone(),
                    crate::play::cutscene::timeline::CutsceneOrigin::Other,
                );
                true
            }
            ScriptCommand::SkipCutscene => {
                self.request_cutscene_skip();
                true
            }
            ScriptCommand::SetStickerPack(id) => {
                playlist.sticker_pack = (!id.is_empty()).then(|| id.clone());
                true
            }
            ScriptCommand::SetResultsCharacter(id) => {
                playlist.results_character = (!id.is_empty()).then(|| id.clone());
                true
            }
            ScriptCommand::SkipResults(skip) => {
                playlist.skip_results = *skip;
                true
            }
            ScriptCommand::SetStatus(msg) => {
                self.status_message = msg.clone();
                true
            }
            ScriptCommand::SetScoreText(txt) => {
                self.custom_score_text = txt.clone();
                self.last_hud_key = (i64::MIN, u32::MAX, u32::MAX, i32::MIN);
                self.update_score_text();
                true
            }
            ScriptCommand::SetHudVisible(vis) => {
                self.set_hud_visible(*vis, false);
                true
            }
            ScriptCommand::SetHudElementVisible { element, visible } => {
                use crate::play::hud::elements::HudElement;
                match element {
                    HudElement::Popups => self.popups_visible = *visible,
                    _ => {
                        self.hud_elements.set(*element, *visible);
                    }
                }
                // Icons also need their ECS `HealthIcon::visible` flag updated.
                !matches!(element, HudElement::IconPlayer | HudElement::IconOpponent)
            }
            ScriptCommand::SetPauseMusicSuffix(suffix) => {
                self.pause_music_suffix.clone_from(suffix);
                true
            }
            ScriptCommand::AddPauseCredit(line) => {
                if !self.pause_credits.contains(line) {
                    self.pause_credits.push(line.clone());
                }
                true
            }
            ScriptCommand::SetHudElementAlpha {
                element,
                alpha,
                duration_s,
                ease,
            } => {
                let ease = EaseKind::from_name(ease, "").unwrap_or(EaseKind::Linear);
                self.hud_element_alpha
                    .set(*element, *alpha, *duration_s, ease);
                true
            }
            ScriptCommand::SetIconVisible { side, visible } => {
                use crate::play::hud::elements::icon_side_matches;
                if icon_side_matches(0, side) {
                    self.hud_elements.icon_p1 = *visible;
                }
                if icon_side_matches(1, side) {
                    self.hud_elements.icon_p2 = *visible;
                }
                false
            }
            ScriptCommand::FadeHud {
                alpha,
                duration_s,
                ease,
            } => {
                let parsed = EaseKind::from_name(ease, "");
                self.fade_hud(*alpha, *duration_s, parsed);
                true
            }
            ScriptCommand::LoadSubtitles { cues } => {
                self.load_subtitles(cues.clone());
                true
            }
            ScriptCommand::LoadSubtitlesText {
                raw,
                path_hint,
                sync_to_song,
            } => {
                self.load_subtitles_from_text(raw, path_hint.as_deref(), *sync_to_song);
                true
            }
            ScriptCommand::ConfigureSubtitles { patch } => {
                self.apply_subtitle_config_patch(patch);
                true
            }
            ScriptCommand::ResetSubtitleConfig => {
                self.reset_subtitle_config();
                true
            }
            ScriptCommand::ClearSubtitles => {
                self.clear_subtitles();
                true
            }
            ScriptCommand::TweenCameraZoom {
                target,
                duration_s,
                ease,
            } => {
                let parsed = EaseKind::from_name(ease, "");
                self.tween_camera_zoom_eased(*target, *duration_s, true, parsed);
                true
            }
            ScriptCommand::TweenCameraPos {
                x,
                y,
                duration_s,
                ease,
            } => {
                let parsed = EaseKind::from_name(ease, "").unwrap_or_default();
                self.tween_camera_to_position_eased(*x, *y, *duration_s, parsed);
                true
            }
            ScriptCommand::SetScrollSpeed { target, side } => {
                let (apply_player, apply_opponent, _) = parse_strumline_side(side);
                self.tween_scroll_speed_eased(
                    *target,
                    0.0,
                    None,
                    None,
                    apply_player,
                    apply_opponent,
                );
                true
            }
            ScriptCommand::TweenScrollSpeed {
                target,
                duration_s,
                ease,
                side,
            } => {
                let parsed = EaseKind::from_name(ease, "");
                let (apply_player, apply_opponent, _) = parse_strumline_side(side);
                self.tween_scroll_speed_eased(
                    *target,
                    *duration_s,
                    parsed,
                    None,
                    apply_player,
                    apply_opponent,
                );
                true
            }
            ScriptCommand::AddScrollVelocity {
                point,
                side,
                replace_same_time,
            } => {
                let (_, _, norm_side) = parse_strumline_side(side);
                let t = point.time_ms.max(0.0);
                if *replace_same_time {
                    remove_sv_events_for_side(&mut self.song_events, norm_side, |e| {
                        (e.time_ms - t).abs() < 1e-4 && e.jump_ms.is_none()
                    });
                }
                self.song_events.push(sv_point_to_event(point, norm_side));
                self.rebuild_scroll_velocities();
                true
            }
            ScriptCommand::SetScrollVelocities { entries, side } => {
                let (_, _, norm_side) = parse_strumline_side(side);
                remove_sv_events_for_side(&mut self.song_events, norm_side, |_| true);
                for p in entries {
                    self.song_events.push(sv_point_to_event(p, norm_side));
                }
                self.rebuild_scroll_velocities();
                true
            }
            ScriptCommand::ClearScrollVelocities { side } => {
                let (_, _, norm_side) = parse_strumline_side(side);
                remove_sv_events_for_side(&mut self.song_events, norm_side, |_| true);
                self.rebuild_scroll_velocities();
                true
            }
            ScriptCommand::FocusCameraTarget(target) => {
                let idx = match target.trim().to_ascii_lowercase().as_str() {
                    "bf" | "player" | "0" => Some(0),
                    "dad" | "opponent" | "1" => Some(1),
                    "gf" | "spectator" | "2" => Some(2),
                    _ => None,
                };
                if let Some(i) = idx
                    && let Some(pt) = self.camera.focus_points[i]
                {
                    self.set_camera_follow_target(pt[0], pt[1]);
                }
                true
            }
            ScriptCommand::SetCameraFollow { x, y } => {
                self.set_camera_follow_target(*x, *y);
                true
            }
            ScriptCommand::SetCameraTargetOffset { x, y } => {
                self.set_camera_target_offset(*x, *y);
                true
            }
            ScriptCommand::ResetCamera { zoom, tweens, snap } => {
                self.reset_camera(*zoom, *tweens, *snap);
                true
            }
            ScriptCommand::CancelCameraTweens => {
                self.cancel_all_camera_tweens();
                true
            }
            ScriptCommand::CameraBop {
                game_delta,
                hud_delta,
            } => {
                self.camera.bop_multiplier += *game_delta;
                self.camera.hud_zoom += *hud_delta * self.camera.default_hud_zoom;
                true
            }
            ScriptCommand::SetCameraBopConfig { intensity, rate } => {
                self.camera.bop_intensity = *intensity;
                self.camera.zoom_rate = *rate;
                true
            }
            ScriptCommand::CameraShake {
                intensity,
                duration_s,
                hud,
            } => {
                if *hud {
                    self.camera.hud_shake_intensity = *intensity;
                    self.camera.hud_shake_timer_s = (*duration_s).max(0.0);
                    if *duration_s <= 0.0 {
                        self.camera.hud_shake_offset = [0.0, 0.0];
                    }
                } else {
                    self.camera.shake_intensity = *intensity;
                    self.camera.shake_timer_s = (*duration_s).max(0.0);
                    if *duration_s <= 0.0 {
                        self.camera.shake_offset = [0.0, 0.0];
                    }
                }
                true
            }
            ScriptCommand::CameraFlash {
                color,
                duration_s,
                hud,
            } => {
                let dur = (*duration_s).max(0.0);
                if *hud {
                    self.camera.hud_flash_color = *color;
                    self.camera.hud_flash_duration_s = dur;
                    self.camera.hud_flash_timer_s = dur;
                } else {
                    self.camera.flash_color = *color;
                    self.camera.flash_duration_s = dur;
                    self.camera.flash_timer_s = dur;
                }
                true
            }
            ScriptCommand::CameraFade {
                color,
                duration_s,
                fade_in,
                hud,
            } => {
                let dur = (*duration_s).max(0.0);
                let hold = !*fade_in;
                if *hud {
                    self.camera.hud_fade_color = *color;
                    self.camera.hud_fade_duration_s = dur;
                    self.camera.hud_fade_timer_s = dur;
                    self.camera.hud_fade_in = *fade_in;
                    self.camera.hud_fade_hold = hold;
                } else {
                    self.camera.fade_color = *color;
                    self.camera.fade_duration_s = dur;
                    self.camera.fade_timer_s = dur;
                    self.camera.fade_in = *fade_in;
                    self.camera.fade_hold = hold;
                }
                true
            }
            ScriptCommand::OverlayFlash { color, duration_s } => {
                let dur = (*duration_s).max(0.0);
                self.camera.overlay_flash_color = *color;
                self.camera.overlay_flash_duration_s = dur;
                self.camera.overlay_flash_timer_s = dur;
                true
            }
            ScriptCommand::OverlayFade {
                color,
                duration_s,
                fade_in,
            } => {
                let dur = (*duration_s).max(0.0);
                let hold = !*fade_in;
                self.camera.overlay_fade_color = *color;
                self.camera.overlay_fade_duration_s = dur;
                self.camera.overlay_fade_timer_s = dur;
                self.camera.overlay_fade_in = *fade_in;
                self.camera.overlay_fade_hold = hold;
                true
            }
            ScriptCommand::SetLaneOffset { lane, x, y } => {
                if let Some(rec) = self.receptor_mut(*lane) {
                    rec.mod_offset = [*x, *y];
                }
                true
            }
            ScriptCommand::SetLaneAngle { lane, deg } => {
                if let Some(rec) = self.receptor_mut(*lane) {
                    rec.mod_angle_deg = *deg;
                }
                true
            }
            ScriptCommand::SetLaneScale { lane, sx, sy } => {
                if let Some(rec) = self.receptor_mut(*lane) {
                    rec.mod_scale = [*sx, *sy];
                }
                true
            }
            ScriptCommand::SetLaneAlpha { lane, alpha } => {
                if let Some(rec) = self.receptor_mut(*lane) {
                    rec.mod_alpha = alpha.clamp(0.0, 1.0);
                }
                true
            }
            ScriptCommand::ScheduleMod {
                modifier,
                target,
                start_beat,
                len_beats,
                value,
                ease,
            } => {
                let start = start_beat.unwrap_or(self.conductor.current_beat_time);
                self.modchart.timeline.add(
                    *modifier,
                    *target,
                    crate::play::notes::modchart::ModEvent {
                        start_beat: start,
                        len_beats: *len_beats,
                        value: *value,
                        ease: *ease,
                        live: start_beat.is_none(),
                    },
                );
                true
            }
            ScriptCommand::ClearMods { target } => {
                self.modchart.timeline.clear(*target);
                true
            }
            ScriptCommand::ResetLanes => {
                for rec in &mut self.player_strumline.receptors {
                    rec.reset_modchart();
                }
                for rec in &mut self.opponent_strumline.receptors {
                    rec.reset_modchart();
                }
                true
            }
            ScriptCommand::SetAudioVolumes {
                inst,
                vocals,
                player_vocal,
                opponent_vocal,
            } => {
                if let Some(v) = inst {
                    self.instrumental_volume = f64::from(*v).max(0.0);
                }
                if let Some(v) = vocals {
                    let f = f64::from(*v).max(0.0);
                    self.player_vocals_volume = f;
                    self.opponent_vocals_volume = f;
                }
                if let Some(v) = player_vocal {
                    self.player_vocals_volume = f64::from(*v).max(0.0);
                }
                if let Some(v) = opponent_vocal {
                    self.opponent_vocals_volume = f64::from(*v).max(0.0);
                }
                true
            }
            ScriptCommand::AddNote {
                time_ms,
                dir,
                length_ms,
                kind,
                params,
            } => {
                let kind_opt = (!kind.is_empty()).then(|| kind.clone());
                let params = (!params.is_empty()).then(|| Arc::new(params.clone()));
                self.add_dynamic_note(*time_ms, *dir, *length_ms, kind_opt, params);
                true
            }
            ScriptCommand::KillNote { id } => {
                if let Some(idx) = self
                    .player_strumline
                    .notes
                    .iter()
                    .position(|n| n.data.id == *id)
                {
                    self.player_strumline.kill_note(idx);
                } else if let Some(idx) = self
                    .opponent_strumline
                    .notes
                    .iter()
                    .position(|n| n.data.id == *id)
                {
                    self.opponent_strumline.kill_note(idx);
                }
                true
            }
            ScriptCommand::ModifyNote {
                id,
                time_ms,
                dir,
                length_ms,
                kind,
                scoreable,
                alpha,
            } => {
                if !mutate_strumline_note(
                    &mut self.player_strumline,
                    *id,
                    *time_ms,
                    *dir,
                    *length_ms,
                    kind.as_deref(),
                    *scoreable,
                    *alpha,
                ) {
                    mutate_strumline_note(
                        &mut self.opponent_strumline,
                        *id,
                        *time_ms,
                        *dir,
                        *length_ms,
                        kind.as_deref(),
                        *scoreable,
                        *alpha,
                    );
                }
                true
            }
            ScriptCommand::StrumAnim { lane, state } => {
                let is_player = *lane < KEY_COUNT;
                let dir = NoteDirection::from_int((*lane % KEY_COUNT) as i32);
                let strum = if is_player {
                    &mut self.player_strumline
                } else {
                    &mut self.opponent_strumline
                };
                match state.trim().to_ascii_lowercase().as_str() {
                    "press" | "pressed" => strum.play_press(dir),
                    "confirm" => strum.play_confirm(dir),
                    "hold" | "confirm-hold" | "confirm_hold" => strum.hold_confirm(dir),
                    _ => strum.play_static(dir),
                }
                true
            }
            ScriptCommand::SpawnSplash { lane } => {
                self.player_strumline
                    .pending_splashes
                    .push(NoteDirection::from_int((*lane % KEY_COUNT) as i32));
                true
            }
            ScriptCommand::SetJudgements(tiers) => {
                self.judgement_tiers = crate::play::hud::judgement::normalize_tiers(
                    tiers
                        .iter()
                        .filter_map(|t| {
                            Some(crate::play::hud::judgement::JudgementTier {
                                name: t.name.clone(),
                                window_ms: t.window_ms,
                                base: Judgement::parse_hit(&t.base)?,
                                health: t.health,
                                score: t.score.map(|v| {
                                    v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
                                }),
                                combo_break: t.combo_break,
                                splash: t.splash,
                            })
                        })
                        .collect(),
                );
                true
            }
            ScriptCommand::SetRankName { rank, label } => {
                if let Some(r) = crate::play::hud::judgement::ClearRank::parse(rank) {
                    self.rank_labels[r.index()] = label.clone();
                    // Rebuild the score line with the new label.
                    self.last_hud_key = (i64::MIN, u32::MAX, u32::MAX, i32::MIN);
                }
                true
            }
            ScriptCommand::SetPopupStyle(cfg) => {
                use crate::play::hud::popups::{PopupMode, PopupStyle};
                let d = PopupStyle::default();
                self.popup_style = PopupStyle {
                    mode: if cfg.pulse {
                        PopupMode::Pulse
                    } else {
                        PopupMode::Classic
                    },
                    pos: [cfg.x.unwrap_or(d.pos[0]), cfg.y.unwrap_or(d.pos[1])],
                    pulse_scale: cfg.pulse_scale.unwrap_or(d.pulse_scale).max(0.0),
                    pulse_s: cfg.pulse_s.unwrap_or(d.pulse_s).max(0.0),
                    pulse_ease: cfg.pulse_ease.unwrap_or(d.pulse_ease),
                    hide_after_s: cfg.hide_after_s.unwrap_or(d.hide_after_s).max(0.0),
                    combo_offset_y: cfg.combo_offset_y.unwrap_or(d.combo_offset_y),
                    combo_spacing: cfg.combo_spacing.unwrap_or(d.combo_spacing),
                };
                true
            }
            ScriptCommand::SetHudBop(amount) => {
                self.hud_bop_override = *amount;
                self.camera.hud_zoom_intensity =
                    amount.unwrap_or((crate::utils::constants::DEFAULT_BOP_INTENSITY - 1.0) * 2.0);
                true
            }
            ScriptCommand::SetBotplayTextPos { pos, align } => {
                if let Some(align) = crate::play::scene::TextAlignX::parse(align) {
                    self.botplay_text_place =
                        Some(crate::play::scene::BotplayTextPlace { pos: *pos, align });
                }
                true
            }
            ScriptCommand::SetGrades { rules, none_label } => {
                self.grade_rules.clone_from(rules);
                self.grade_none_label.clone_from(none_label);
                self.last_rank_label.clear();
                true
            }
            ScriptCommand::SetClearTypes { rules, none_label } => {
                self.clear_rules.clone_from(rules);
                self.clear_none_label.clone_from(none_label);
                self.last_rank_label.clear();
                true
            }
            ScriptCommand::SetStrumBop {
                player,
                opponent,
                amount,
                every_beats,
                duration_beats,
                ease,
            } => {
                let bop = crate::play::notes::strum::strumline::StrumBop {
                    amount: *amount,
                    every_beats: *every_beats,
                    duration_beats: *duration_beats,
                    ease: *ease,
                };
                if *player {
                    self.player_strumline.bop = bop;
                }
                if *opponent {
                    self.opponent_strumline.bop = bop;
                }
                true
            }
            ScriptCommand::SetHoldsBehind {
                player,
                opponent,
                behind,
            } => {
                if *player {
                    self.player_strumline.holds_behind_strums = *behind;
                }
                if *opponent {
                    self.opponent_strumline.holds_behind_strums = *behind;
                }
                true
            }
            ScriptCommand::SetNotesplashVisible(vis) => {
                self.player_strumline.show_notesplash = *vis;
                self.opponent_strumline.show_notesplash = *vis;
                true
            }
            ScriptCommand::SetStrumStyle {
                side,
                scale,
                spacing,
            } => {
                let lower = side.trim().to_ascii_lowercase();
                if lower != "opponent" && lower != "dad" {
                    self.player_strumline.strumline_scale = (*scale).max(0.05);
                    self.player_strumline.note_spacing_scale = (*spacing).max(0.05);
                }
                if lower != "player" && lower != "bf" {
                    self.opponent_strumline.strumline_scale = (*scale).max(0.05);
                    self.opponent_strumline.note_spacing_scale = (*spacing).max(0.05);
                }
                true
            }
            ScriptCommand::VwooshNotes { side, fade_in } => {
                let lower = side.trim().to_ascii_lowercase();
                if lower != "opponent" && lower != "dad" {
                    if *fade_in {
                        self.player_strumline.vwoosh_in_notes();
                    } else {
                        self.player_strumline.vwoosh_notes();
                    }
                }
                if lower != "player" && lower != "bf" {
                    if *fade_in {
                        self.opponent_strumline.vwoosh_in_notes();
                    } else {
                        self.opponent_strumline.vwoosh_notes();
                    }
                }
                true
            }
            ScriptCommand::SpawnPopup { judgement, combo } => {
                // Another name shows the skin's image of that name (`ui.judgments.<name>`),
                // like a `set_judgements` tier.
                let base = parse_judgement(judgement);
                let name = judgement.trim();
                self.pending_popups.push(PopupEvent {
                    judgement: base,
                    combo: *combo,
                    tier: (base.is_none() && !name.is_empty()).then(|| name.to_string()),
                });
                true
            }
            ScriptCommand::SetPopupsConfig { visible, offset } => {
                if let Some(vis) = visible {
                    self.popups_visible = *vis;
                }
                if let Some(off) = offset {
                    self.popup_offset = *off;
                }
                true
            }
            ScriptCommand::ControlCountdown { action } => {
                let action = action.trim().to_ascii_lowercase();
                if self.phase == PlayPhase::Loading {
                    // Leaving the loading phase here would keep the loading screen up: the
                    // load pipeline starts the countdown (or the song) when it finishes.
                    if matches!(action.as_str(), "skip" | "end") {
                        self.skip_countdown = true;
                    }
                    return true;
                }
                match action.as_str() {
                    "start" | "restart" => self.start_countdown(),
                    "pause" => self.countdown_paused = true,
                    "resume" => self.countdown_paused = false,
                    "skip" | "end" => {
                        self.countdown_paused = false;
                        self.start_song();
                    }
                    _ => {}
                }
                true
            }
            ScriptCommand::TriggerSongEvent { name, value } => {
                let ev = parse_raw_song_event(
                    self.conductor.song_position_ms,
                    name.clone(),
                    value.clone(),
                );
                let rebuild_sv = ev.kind == "ScrollVelocity";
                self.song_events.push(ev);
                if rebuild_sv {
                    self.rebuild_scroll_velocities();
                }
                true
            }
            ScriptCommand::EndSong => {
                self.end_song(playlist);
                true
            }
            ScriptCommand::ExitSong(screen) => {
                self.exit_song_request = Some(*screen);
                true
            }
            ScriptCommand::RestartSong => {
                self.needs_reset = true;
                true
            }
            ScriptCommand::PauseSong => {
                self.pause(PauseMode::Standard);
                true
            }
            ScriptCommand::ResumeSong => {
                self.resume();
                true
            }
            ScriptCommand::SetPlaylist {
                story_mode,
                songs,
                score,
            } => {
                if let Some(sm) = story_mode {
                    playlist.is_story_mode = *sm;
                }
                if let Some(list) = songs {
                    playlist.playlist_song_ids = list.clone();
                }
                if let Some(sc) = score {
                    playlist.campaign_score = *sc;
                }
                true
            }
            ScriptCommand::SpawnProp {
                id,
                pos,
                color,
                z,
                hud,
                ..
            }
            | ScriptCommand::SpawnAnimatedProp {
                id,
                pos,
                color,
                z,
                hud,
                ..
            } => {
                self.script_prop_positions.insert(id.clone(), *pos);
                self.script_prop_scales.insert(id.clone(), [1.0, 1.0]);
                self.script_prop_angles.insert(id.clone(), 0.0);
                self.script_prop_alphas.insert(id.clone(), color[3]);
                self.script_prop_z.insert(id.clone(), *z);
                self.script_prop_scrolls
                    .insert(id.clone(), if *hud { [0.0, 0.0] } else { [1.0, 1.0] });
                self.script_prop_flips.insert(id.clone(), [false, false]);
                self.script_prop_vis.insert(id.clone(), true);
                false
            }
            ScriptCommand::SpawnVideo {
                id, pos, z, hud, ..
            } => {
                self.script_prop_positions.insert(id.clone(), *pos);
                self.script_prop_scales.insert(id.clone(), [1.0, 1.0]);
                self.script_prop_angles.insert(id.clone(), 0.0);
                self.script_prop_alphas.insert(id.clone(), 1.0);
                self.script_prop_z.insert(id.clone(), *z);
                self.script_prop_scrolls
                    .insert(id.clone(), if *hud { [0.0, 0.0] } else { [1.0, 1.0] });
                self.script_prop_flips.insert(id.clone(), [false, false]);
                self.script_prop_vis.insert(id.clone(), true);
                false
            }
            ScriptCommand::DespawnProp(id) => {
                self.script_prop_positions.remove(id);
                self.script_prop_scales.remove(id);
                self.script_prop_angles.remove(id);
                self.script_prop_alphas.remove(id);
                self.script_prop_z.remove(id);
                self.script_prop_scrolls.remove(id);
                self.script_prop_flips.remove(id);
                self.script_prop_vis.remove(id);
                self.script_prop_sizes.remove(id);
                self.script_prop_velocities.remove(id);
                self.script_prop_anims.remove(id);
                self.script_prop_anim_done.remove(id);
                false
            }
            ScriptCommand::SetPropNumber { id, prop, value } => {
                match prop {
                    TweenProp::X => {
                        let y = self.script_prop_positions.get(id).map_or(0.0, |p| p[1]);
                        self.script_prop_positions.insert(id.clone(), [*value, y]);
                        if self.script_texts.contains_key(id) {
                            let ty = self.script_text_positions.get(id).map_or(0.0, |p| p[1]);
                            self.script_text_positions.insert(id.clone(), [*value, ty]);
                        }
                    }
                    TweenProp::Y => {
                        let x = self.script_prop_positions.get(id).map_or(0.0, |p| p[0]);
                        self.script_prop_positions.insert(id.clone(), [x, *value]);
                        if self.script_texts.contains_key(id) {
                            let tx = self.script_text_positions.get(id).map_or(0.0, |p| p[0]);
                            self.script_text_positions.insert(id.clone(), [tx, *value]);
                        }
                    }
                    TweenProp::Z => {
                        self.script_prop_z.insert(id.clone(), *value);
                    }
                    TweenProp::VelX => {
                        let vy = self.script_prop_velocities.get(id).map_or(0.0, |v| v[1]);
                        self.script_prop_velocities.insert(id.clone(), [*value, vy]);
                    }
                    TweenProp::VelY => {
                        let vx = self.script_prop_velocities.get(id).map_or(0.0, |v| v[0]);
                        self.script_prop_velocities.insert(id.clone(), [vx, *value]);
                    }
                    TweenProp::ScaleX => {
                        let sy = self.script_prop_scales.get(id).map_or(1.0, |s| s[1]);
                        self.script_prop_scales.insert(id.clone(), [*value, sy]);
                    }
                    TweenProp::ScaleY => {
                        let sx = self.script_prop_scales.get(id).map_or(1.0, |s| s[0]);
                        self.script_prop_scales.insert(id.clone(), [sx, *value]);
                    }
                    TweenProp::Angle => {
                        self.script_prop_angles.insert(id.clone(), *value);
                    }
                    TweenProp::Alpha => {
                        let a = value.clamp(0.0, 1.0);
                        self.script_prop_alphas.insert(id.clone(), a);
                        if self.script_texts.contains_key(id) {
                            self.script_text_alphas.insert(id.clone(), a);
                        }
                    }
                    _ => {}
                }
                false
            }
            ScriptCommand::SetPropTint { id, color } => {
                self.script_prop_alphas
                    .insert(id.clone(), color[3].clamp(0.0, 1.0));
                false
            }
            ScriptCommand::SetPropFlip { id, flip_x, flip_y } => {
                self.script_prop_flips
                    .insert(id.clone(), [*flip_x, *flip_y]);
                false
            }
            ScriptCommand::SetPropScroll { id, sx, sy } => {
                self.script_prop_scrolls.insert(id.clone(), [*sx, *sy]);
                false
            }
            ScriptCommand::SetPropZ { id, z } => {
                self.script_prop_z.insert(id.clone(), *z);
                false
            }
            ScriptCommand::SetPropSize { id, w, h } => {
                self.script_prop_sizes.insert(id.clone(), [*w, *h]);
                false
            }
            ScriptCommand::SetPropVelocity { id, vx, vy, .. } => {
                self.script_prop_velocities.insert(id.clone(), [*vx, *vy]);
                false
            }
            ScriptCommand::SetCharacterPos { target, x, y } => {
                self.script_char_positions.insert(target.clone(), [*x, *y]);
                false
            }
            ScriptCommand::SetCharZ { target, z } => {
                self.script_char_z.insert(target.clone(), *z);
                false
            }
            ScriptCommand::SpawnText {
                id,
                text,
                pos,
                color,
                ..
            } => {
                self.script_texts.insert(id.clone(), text.clone());
                self.script_text_positions.insert(id.clone(), *pos);
                self.script_text_alphas
                    .insert(id.clone(), color[3].clamp(0.0, 1.0));
                false
            }
            ScriptCommand::SetText { id, text } => {
                self.script_texts.insert(id.clone(), text.clone());
                false
            }
            _ => false,
        }
    }
}
