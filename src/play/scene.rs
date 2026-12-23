use std::collections::{BTreeMap, HashMap, VecDeque};

use bevy::prelude::Resource;

use crate::scripting::{HookKind, ScriptCommand, ScriptEvent};
use crate::utils::conductor::{Conductor, SongTimeChange};
use crate::utils::constants::{
    DEFAULT_BOP_INTENSITY, DEFAULT_CAMERA_ANGLE_DEG, DEFAULT_ZOOM_OFFSET, DEFAULT_ZOOM_RATE,
    HEALTH_MIN, HEALTH_STARTING, KEY_COUNT, VWOOSH_DURATION_S,
};
use crate::utils::easing::EaseKind;

const HUD_FADE_DURATION_S: f64 = 0.5;

use super::hud::judgement::{LazerScoreState, Tallies};
use super::hud::popups::PopupEvent;
use super::hud::subtitles::{
    SubtitleConfig, SubtitleConfigPatch, SubtitleCue, parse_subtitles_auto,
};
use super::notes::{NoteKindManager, Strumline};
use super::playlist::{PlayResult, PlayStatePlaylist};
use super::types::{
    CameraState, GameOverConfig, LinearTween, PauseMode, PlayPhase, PlayStateParams,
    PreciseInputEvent, SongChart, SongEventData,
};

#[derive(Debug, Clone)]
pub struct SongEventRevertSnapshot {
    pub camera: CameraState,
    pub player_scroll: f64,
    pub opponent_scroll: f64,
    pub scroll_tweens: Vec<(bool, LinearTween)>,
    pub player_custom_dist: (bool, f64),
    pub opponent_custom_dist: (bool, f64),
}

#[derive(Resource)]
pub struct PlayState {
    pub chart: SongChart,
    pub current_difficulty: String,
    pub current_variation: String,
    #[allow(dead_code)]
    pub current_instrumental: String,
    pub phase: PlayPhase,
    /// The loading screen's last step: shader commands apply while it still covers the stage,
    /// so their pipelines compile before it hides.
    pub shader_warmup: bool,
    pub needs_reset: bool,
    pub critical_failure: bool,
    pub starting_song: bool,
    pub is_in_countdown: bool,
    pub is_in_cutscene: bool,
    /// Cutscene timelines of this song (`cutscene::timeline`).
    pub cutscenes: crate::play::cutscene::timeline::CutsceneQueue,
    /// Native modchart: modifier timeline and this frame's values (`set_mod` & co.).
    pub modchart: super::notes::modchart::ModchartState,
    pub cutscene_dialogue_active: bool,
    pub cutscene_video_active: bool,
    pub cutscene_dialogue_speaker: String,
    pub cutscene_dialogue_box: String,
    pub is_practice_mode: bool,
    pub is_bot_play_mode: bool,
    pub is_minimal_mode: bool,
    /// `--skip-cutscenes`: `play_video` and `start_dialogue` finish at once and
    /// `cutscenes_enabled()` is false for scripts.
    pub skip_cutscenes: bool,
    pub loop_song: bool,
    pub is_player_dying: bool,
    pub may_pause_game: bool,
    pub disable_keys: bool,
    pub death_counter: u32,
    pub game_over_config: GameOverConfig,
    /// What `on_game_over_confirm` answered to the player's retry, for the Game Over screen.
    pub game_over_confirm_reply: Option<crate::play::game_over::ConfirmReply>,
    /// `set_pause_music_suffix`: `breakfast<suffix>` for the pause music; `None` picks it from
    /// the player character.
    pub pause_music_suffix: Option<String>,
    /// `add_pause_credit`: extra credit lines under the artist on the pause screen.
    pub pause_credits: Vec<String>,
    /// `exit_song`: the menu screen to go back to, taken by the play plugin.
    pub exit_song_request: Option<crate::ui::menu_shared::MenuReturnScreen>,
    pub health: f64,
    pub health_lerp: f64,
    pub song_score: f64,
    pub tallies: Tallies,
    pub lazer_scoring: bool,
    /// The player's middlescroll preference: what a retry goes back to after scripts change it.
    pub middlescroll_default: bool,
    pub score_hud_mode: crate::core::preferences::ScoreHudMode,
    /// `noteSplashes` preference: the splash visibility every song starts with (scripts may
    /// override it per song with `splashes_vis`).
    pub note_splashes_default: bool,
    pub lazer_score: LazerScoreState,
    pub start_timestamp_ms: f64,
    pub playback_rate: f64,
    /// The player chose a playback rate other than 1x (`--rate`, the editor bridge): the score
    /// is not saved. A rate a script sets is part of the song and does not count.
    pub player_rate_changed: bool,
    /// Counts song loads and restarts; a replay records and plays one attempt at a time.
    pub attempt: u64,
    /// Text shown where "Bot Play Enabled" goes while a replay plays (`REPLAY`, `REPLAY x1.5`).
    pub replay_label: Option<String>,
    pub instrumental_volume: f64,
    pub player_vocals_volume: f64,
    pub opponent_vocals_volume: f64,
    pub conductor: Conductor,
    pub camera: CameraState,
    pub player_strumline: Strumline,
    pub opponent_strumline: Strumline,
    pub note_kinds: NoteKindManager,
    pub song_events: Vec<SongEventData>,
    pub scroll_speed_tweens: Vec<(bool, LinearTween)>,
    pub input_press_queue: VecDeque<PreciseInputEvent>,
    pub input_release_queue: VecDeque<PreciseInputEvent>,
    pub botplay_release_at_ms: [Option<f64>; KEY_COUNT],
    pub countdown_ticks_remaining: i32,
    pub countdown_timer_s: f64,
    pub countdown_paused: bool,
    /// `countdown("skip")` called while the song loads (e.g. from `on_create`): the song
    /// starts right after loading instead of counting down, like Psych's `skipCountdown`.
    pub skip_countdown: bool,
    /// Seconds left of the pause a retry makes before the countdown: the old notes fly off
    /// meanwhile, then the new ones slide in (V-Slice's "vwoosh"). Zero when not retrying.
    pub retry_delay_s: f64,
    pub pending_countdown_step: Option<usize>,
    pub pending_miss_sfx: bool,
    pub pending_popups: Vec<PopupEvent>,
    pub popups_visible: bool,
    pub popup_offset: [f32; 2],
    /// `popup_style`: classic V-Slice popups or one pulsing popup at a fixed point.
    pub popup_style: crate::play::hud::popups::PopupStyle,
    /// `set_judgements`: script-defined hit windows, tightest first. Empty: V-Slice windows.
    pub judgement_tiers: Vec<crate::play::hud::judgement::JudgementTier>,
    /// Hits per script-defined tier name in the current run.
    pub judgement_counts: std::collections::HashMap<String, u32>,
    /// `set_rank_name`: replacement labels for the clear ranks, indexed by `ClearRank::index`.
    pub rank_labels: [Option<String>; 6],
    /// `set_hud_bop`: HUD zoom added on each camera bop, kept over retries. `None`: V-Slice's.
    pub hud_bop_override: Option<f64>,
    /// `botplay_text_pos`: where "Bot Play Enabled" goes. `None`: bottom-left.
    pub botplay_text_place: Option<BotplayTextPlace>,
    /// `set_grades`: grade rules and the label before the first judged note. Empty: none.
    pub grade_rules: Vec<crate::play::hud::grading::GradeRule>,
    pub grade_none_label: String,
    /// `set_clear_types`: clear-type rules and the label before the first judged note.
    pub clear_rules: Vec<crate::play::hud::grading::ClearRule>,
    pub clear_none_label: String,
    /// Noteskin whose popup graphics are in use, when a script changed them.
    pub popup_skin: Option<String>,
    pub score_text: String,
    pub custom_score_text: Option<String>,
    pub hud_visible: bool,
    /// Per-element visibility (health bar, its background, score text, icons).
    pub hud_elements: crate::play::hud::elements::HudElementVisibility,
    /// Per-element opacity (`set_hud_element_alpha`), on top of `hud_alpha`.
    pub hud_element_alpha: crate::play::hud::elements::HudElementAlpha,
    pub hud_alpha: f32,
    pub hud_alpha_tween: Option<LinearTween>,
    pub master_volume: f64,
    /// Bus analysis handed to scripts (set every frame from the audio output).
    pub audio_analyzer: Option<crate::core::audio::fx::AudioAnalyzer>,
    pub strums_swapped: bool,
    pub pending_hooks: Vec<(HookKind, ScriptEvent)>,
    pub pending_song_event_reverts: HashMap<usize, SongEventRevertSnapshot>,
    pub next_song_event_seq: usize,
    pub last_song_end_popped: Option<(String, i32)>,
    pub script_char_positions: BTreeMap<String, [f32; 2]>,
    pub script_char_top_left: BTreeMap<String, [f32; 2]>,
    pub script_char_z: BTreeMap<String, f32>,
    pub script_char_scales: BTreeMap<String, [f32; 2]>,
    pub script_char_alphas: BTreeMap<String, f32>,
    pub script_char_flips: BTreeMap<String, [bool; 2]>,
    pub script_char_vis: BTreeMap<String, bool>,
    pub script_char_sizes: BTreeMap<String, [f32; 2]>,
    pub script_char_focus: BTreeMap<String, [f64; 2]>,
    pub script_char_anims: BTreeMap<String, String>,
    pub script_char_frames: BTreeMap<String, usize>,
    pub script_char_anim_finished: BTreeMap<String, bool>,
    /// Character id of the live bf / dad / gf actors (in that order), so `char_id` follows
    /// `swap_char` and ChangeCharacter. Empty until the first tick sees an actor in the role.
    pub script_char_role_ids: [String; 3],
    pub script_prop_positions: BTreeMap<String, [f32; 2]>,
    pub script_prop_scales: BTreeMap<String, [f32; 2]>,
    pub script_prop_angles: BTreeMap<String, f32>,
    pub script_prop_alphas: BTreeMap<String, f32>,
    pub script_prop_z: BTreeMap<String, f32>,
    pub script_prop_scrolls: BTreeMap<String, [f32; 2]>,
    pub script_prop_flips: BTreeMap<String, [bool; 2]>,
    pub script_prop_vis: BTreeMap<String, bool>,
    pub script_prop_sizes: BTreeMap<String, [f32; 2]>,
    pub script_prop_velocities: BTreeMap<String, [f32; 2]>,
    pub script_prop_anims: BTreeMap<String, String>,
    pub script_prop_anim_done: BTreeMap<String, bool>,
    pub script_texts: BTreeMap<String, String>,
    pub script_text_positions: BTreeMap<String, [f32; 2]>,
    pub script_text_alphas: BTreeMap<String, f32>,
    pub script_active_sounds: Vec<String>,
    pub script_sound_volumes: BTreeMap<String, f32>,
    pub script_keys_down: Vec<String>,
    pub script_keys_hit: Vec<String>,
    pub script_keys_up: Vec<String>,
    pub script_ctrls_down: Vec<String>,
    pub script_ctrls_hit: Vec<String>,
    pub script_ctrls_up: Vec<String>,
    pub status_message: String,
    pub last_hud_key: (i64, u32, u32, i32),
    /// Rank or grade label in the last score line.
    pub last_rank_label: String,
    pub last_score_hud_mode: crate::core::preferences::ScoreHudMode,
    pub last_raw_audio_ms: Option<f64>,
    pub audio_finished: bool,
    pub song_end_canceled: bool,
    pub subtitle_cues: Vec<SubtitleCue>,
    pub subtitle_config: SubtitleConfig,
    pub subtitle_default_config: SubtitleConfig,
    pub subtitle_elapsed_ms: f64,
    pub subtitle_time_ms: f64,
    pub subtitle_sync_to_song: bool,
    pub subtitle_text: String,
    pub subtitle_active_index: Option<usize>,
    pub subtitle_prev_index: Option<usize>,
    pub subtitle_exiting_index: Option<usize>,
    pub subtitle_next_index: Option<usize>,
    pub subtitle_prev_was_active: bool,
    pub subtitle_active_was_next: bool,
    pub subtitle_transition_elapsed_s: f64,
    pub subtitle_bar_elapsed_s: f64,
    pub subtitle_idle_elapsed_s: f64,
    pub subtitle_outgoing_text: String,
    pub subtitle_outgoing_elapsed_s: f64,
    pub subtitle_last_ended_ms: Option<f64>,
    pub pending_shader_events: Vec<SongEventData>,
    pub pending_event_commands: Vec<ScriptCommand>,
}

impl PlayState {
    /// Hits per judgement name for scripts: the V-Slice tallies, then the `set_judgements`
    /// tier counts (a tier named like a base tier replaces that tally).
    /// Judgement names for grade and clear-type rules: the `set_judgements` tiers, or
    /// V-Slice's four, plus `miss`.
    fn grading_judgement_names(&self) -> Vec<String> {
        let mut names: Vec<String> = if self.judgement_tiers.is_empty() {
            ["sick", "good", "bad", "shit"]
                .into_iter()
                .map(str::to_string)
                .collect()
        } else {
            self.judgement_tiers
                .iter()
                .map(|t| t.name.clone())
                .collect()
        };
        names.push("miss".to_string());
        names
    }

    fn accuracy_percent(&self) -> f64 {
        if self.lazer_scoring {
            self.lazer_score.accuracy_percent()
        } else {
            self.tallies.accuracy_percent()
        }
    }

    /// `(grade, clear type)` from the script rules; empty strings when a list is not set.
    pub fn grade_and_clear_type(&self) -> (String, String) {
        use crate::play::hud::grading::{GradeInput, clear_type, grade};
        if self.grade_rules.is_empty() && self.clear_rules.is_empty() {
            return (String::new(), String::new());
        }
        let counts = self.judgement_count_map();
        let names = self.grading_judgement_names();
        let input = GradeInput {
            counts: &counts,
            judgements: &names,
            combo_breaks: self.tallies.combo_breaks,
            accuracy: self.accuracy_percent(),
        };
        let clear = clear_type(&self.clear_rules, &self.clear_none_label, input).to_string();
        let grade = grade(&self.grade_rules, &self.grade_none_label, &clear, input).to_string();
        (grade, clear)
    }

    /// The osu!lazer accuracy for the results screen, with osu!lazer scoring.
    pub fn lazer_accuracy(&self) -> Option<crate::ui::results::data::LazerAccuracy> {
        if !self.lazer_scoring {
            return None;
        }
        let lazer = &self.lazer_score;
        let judged = lazer.judged_accuracy_count();
        Some(crate::ui::results::data::LazerAccuracy {
            earned: lazer.acc_base_score,
            max: crate::utils::constants::LAZER_MAX_JUDGE_WEIGHT * f64::from(judged),
            top_tier_only: judged > 0 && lazer.perfect == judged,
        })
    }

    pub fn judgement_count_map(&self) -> std::collections::BTreeMap<String, u32> {
        let t = &self.tallies;
        let mut map: std::collections::BTreeMap<String, u32> = [
            ("sick", t.sick),
            ("good", t.good),
            ("bad", t.bad),
            ("shit", t.shit),
            ("miss", t.missed),
        ]
        .into_iter()
        .map(|(k, v)| (k.to_string(), v))
        .collect();
        for tier in &self.judgement_tiers {
            map.insert(
                tier.name.clone(),
                self.judgement_counts.get(&tier.name).copied().unwrap_or(0),
            );
        }
        map
    }

    /// Applies the `noteSplashes` preference: the default for this and later songs, and the
    /// current visibility of both strumlines' splashes and hold covers.
    pub fn set_note_splashes_default(&mut self, enabled: bool) {
        self.note_splashes_default = enabled;
        self.player_strumline.show_notesplash = enabled;
        self.opponent_strumline.show_notesplash = enabled;
    }

    pub fn new(params: PlayStateParams) -> Self {
        let bpm = params.chart.bpm;
        let mut conductor = Conductor::new(bpm);
        if !params.chart.audio.time_changes.is_empty() {
            let changes = params
                .chart
                .audio
                .time_changes
                .iter()
                .map(|&(t, b)| SongTimeChange::new(t, b))
                .collect();
            conductor.map_time_changes(changes);
        }
        let scroll_speed = params.chart.scroll_speed;
        let difficulty = params.chart.difficulty.clone();
        let variation = params.chart.variation.clone();
        let mut camera = CameraState::default();
        if let Some(pt) = params.camera_follow_point {
            camera.follow_point = pt;
        }
        let mut player_strumline = Strumline::new(true, scroll_speed, params.note_style.clone());
        player_strumline.is_downscroll = params.downscroll;
        let mut opponent_strumline = Strumline::new(false, scroll_speed, params.note_style);
        opponent_strumline.is_downscroll = params.downscroll;
        player_strumline.middlescroll = params.middlescroll;
        opponent_strumline.middlescroll = params.middlescroll;
        let mut state = Self {
            chart: params.chart,
            current_difficulty: difficulty,
            current_variation: variation,
            current_instrumental: params.instrumental,
            phase: PlayPhase::Countdown,
            shader_warmup: false,
            needs_reset: false,
            critical_failure: false,
            starting_song: true,
            is_in_countdown: true,
            is_in_cutscene: false,
            cutscenes: Default::default(),
            modchart: super::notes::modchart::ModchartState::default(),
            cutscene_dialogue_active: false,
            cutscene_video_active: false,
            cutscene_dialogue_speaker: String::new(),
            cutscene_dialogue_box: String::new(),
            is_practice_mode: params.practice_mode,
            is_bot_play_mode: params.bot_play_mode,
            is_minimal_mode: params.minimal_mode,
            skip_cutscenes: params.skip_cutscenes,
            loop_song: params.loop_song,
            is_player_dying: false,
            may_pause_game: true,
            disable_keys: false,
            death_counter: 0,
            game_over_config: GameOverConfig::default(),
            game_over_confirm_reply: None,
            pause_music_suffix: None,
            pause_credits: Vec::new(),
            exit_song_request: None,
            health: HEALTH_STARTING,
            health_lerp: HEALTH_STARTING,
            song_score: 0.0,
            tallies: Tallies::default(),
            lazer_scoring: params.lazer_scoring,
            middlescroll_default: params.middlescroll,
            score_hud_mode: crate::core::preferences::ScoreHudMode::VSlice,
            note_splashes_default: true,
            lazer_score: LazerScoreState::default(),
            start_timestamp_ms: params.start_timestamp_ms,
            playback_rate: params.playback_rate,
            player_rate_changed: (params.playback_rate - 1.0).abs() > 1e-6,
            attempt: 0,
            replay_label: None,
            instrumental_volume: 1.0,
            player_vocals_volume: 1.0,
            opponent_vocals_volume: 1.0,
            conductor,
            camera,
            player_strumline,
            opponent_strumline,
            note_kinds: NoteKindManager::default(),
            song_events: Vec::new(),
            scroll_speed_tweens: Vec::new(),
            input_press_queue: VecDeque::new(),
            input_release_queue: VecDeque::new(),
            botplay_release_at_ms: [None; KEY_COUNT],
            countdown_ticks_remaining: 4,
            countdown_timer_s: 0.0,
            countdown_paused: false,
            skip_countdown: false,
            retry_delay_s: 0.0,
            pending_countdown_step: None,
            pending_miss_sfx: false,
            pending_popups: Vec::new(),
            popups_visible: true,
            popup_skin: None,
            popup_offset: [0.0, 0.0],
            popup_style: crate::play::hud::popups::PopupStyle::default(),
            judgement_tiers: Vec::new(),
            judgement_counts: std::collections::HashMap::new(),
            rank_labels: Default::default(),
            hud_bop_override: None,
            botplay_text_place: None,
            grade_rules: Vec::new(),
            grade_none_label: String::new(),
            clear_rules: Vec::new(),
            clear_none_label: String::new(),
            score_text: String::new(),
            custom_score_text: None,
            hud_visible: true,
            hud_elements: crate::play::hud::elements::HudElementVisibility::default(),
            hud_element_alpha: crate::play::hud::elements::HudElementAlpha::default(),
            hud_alpha: 1.0,
            hud_alpha_tween: None,
            master_volume: 1.0,
            audio_analyzer: None,
            strums_swapped: false,
            pending_hooks: Vec::new(),
            pending_song_event_reverts: HashMap::new(),
            next_song_event_seq: 0,
            last_song_end_popped: None,
            script_char_positions: BTreeMap::new(),
            script_char_top_left: BTreeMap::new(),
            script_char_z: BTreeMap::new(),
            script_char_scales: BTreeMap::new(),
            script_char_alphas: BTreeMap::new(),
            script_char_flips: BTreeMap::new(),
            script_char_vis: BTreeMap::new(),
            script_char_sizes: BTreeMap::new(),
            script_char_focus: BTreeMap::new(),
            script_char_anims: BTreeMap::new(),
            script_char_frames: BTreeMap::new(),
            script_char_anim_finished: BTreeMap::new(),
            script_char_role_ids: Default::default(),
            script_prop_positions: BTreeMap::new(),
            script_prop_scales: BTreeMap::new(),
            script_prop_angles: BTreeMap::new(),
            script_prop_alphas: BTreeMap::new(),
            script_prop_z: BTreeMap::new(),
            script_prop_scrolls: BTreeMap::new(),
            script_prop_flips: BTreeMap::new(),
            script_prop_vis: BTreeMap::new(),
            script_prop_sizes: BTreeMap::new(),
            script_prop_velocities: BTreeMap::new(),
            script_prop_anims: BTreeMap::new(),
            script_prop_anim_done: BTreeMap::new(),
            script_texts: BTreeMap::new(),
            script_text_positions: BTreeMap::new(),
            script_text_alphas: BTreeMap::new(),
            script_active_sounds: Vec::new(),
            script_sound_volumes: BTreeMap::new(),
            script_keys_down: Vec::new(),
            script_keys_hit: Vec::new(),
            script_keys_up: Vec::new(),
            script_ctrls_down: Vec::new(),
            script_ctrls_hit: Vec::new(),
            script_ctrls_up: Vec::new(),
            status_message: String::new(),
            last_hud_key: (i64::MIN, u32::MAX, u32::MAX, i32::MIN),
            last_rank_label: String::new(),
            last_score_hud_mode: crate::core::preferences::ScoreHudMode::VSlice,
            last_raw_audio_ms: None,
            audio_finished: false,
            song_end_canceled: false,
            subtitle_cues: Vec::new(),
            subtitle_config: SubtitleConfig::default(),
            subtitle_default_config: SubtitleConfig::default(),
            subtitle_elapsed_ms: 0.0,
            subtitle_time_ms: 0.0,
            subtitle_sync_to_song: false,
            subtitle_text: String::new(),
            subtitle_active_index: None,
            subtitle_prev_index: None,
            subtitle_exiting_index: None,
            subtitle_next_index: None,
            subtitle_prev_was_active: false,
            subtitle_active_was_next: false,
            subtitle_transition_elapsed_s: 1.0,
            subtitle_bar_elapsed_s: 0.0,
            subtitle_idle_elapsed_s: 0.0,
            subtitle_outgoing_text: String::new(),
            subtitle_outgoing_elapsed_s: 1.0,
            subtitle_last_ended_ms: None,
            pending_shader_events: Vec::new(),
            pending_event_commands: Vec::new(),
        };
        state.create();
        state
    }

    pub fn create(&mut self) {
        self.generate_song();
        self.start_countdown();
        self.update_score_text();
    }

    /// Updates HUD visibility, using a short alpha fade during active play or outro while
    /// keeping explicit cutscene hides (`is_in_cutscene` / `countdown_paused`) immediate.
    pub fn set_hud_visible(&mut self, visible: bool, immediate: bool) {
        let target = if visible { 1.0_f32 } else { 0.0_f32 };
        let cutscene_hide = !visible && (self.is_in_cutscene || self.countdown_paused);
        let duration_s = if immediate || cutscene_hide {
            0.0
        } else {
            HUD_FADE_DURATION_S
        };
        self.fade_hud(target, duration_s, Some(EaseKind::QuadOut));
    }

    /// Fades HUD alpha toward `alpha` over `duration_s` using `ease` (`None` snaps immediately).
    pub fn fade_hud(&mut self, alpha: f32, duration_s: f64, ease: Option<EaseKind>) {
        if !alpha.is_finite() || !duration_s.is_finite() || duration_s < 0.0 {
            return;
        }
        let target = alpha.clamp(0.0, 1.0);
        self.hud_visible = target > 0.001;
        let Some(ease_kind) = ease else {
            self.hud_alpha = target;
            self.hud_alpha_tween = None;
            return;
        };
        if duration_s <= 0.0 || (self.hud_alpha - target).abs() <= 0.001 {
            self.hud_alpha = target;
            self.hud_alpha_tween = None;
            return;
        }
        self.hud_alpha_tween = Some(LinearTween::eased(
            f64::from(self.hud_alpha),
            f64::from(target),
            duration_s,
            ease_kind,
        ));
    }

    pub fn enter_loading_phase(&mut self) {
        self.attempt = self.attempt.wrapping_add(1);
        self.phase = PlayPhase::Loading;
        self.skip_countdown = false;
        self.shader_warmup = false;
        self.is_in_countdown = false;
        self.countdown_paused = false;
        self.starting_song = true;
        self.countdown_ticks_remaining = 4;
        self.countdown_timer_s = 0.0;
        self.pending_countdown_step = None;
        self.last_raw_audio_ms = None;
        self.pending_hooks.retain(|(kind, _)| {
            !matches!(kind, HookKind::CountdownStart | HookKind::CountdownStep)
        });
        // Keep a load error readable: it is what the capture runner and the HUD report.
        if !self.critical_failure {
            self.status_message = "Loading assets...".to_string();
        }
    }

    pub fn start_countdown(&mut self) {
        self.is_in_countdown = true;
        self.countdown_paused = false;
        self.starting_song = true;
        self.last_raw_audio_ms = None;
        self.phase = PlayPhase::Countdown;
        self.countdown_ticks_remaining = 4;
        self.countdown_timer_s = 0.0;
        self.pending_countdown_step = Some(0);
        self.player_strumline.fade_in_arrows();
        self.opponent_strumline.fade_in_arrows();
        let offset_ms = self.start_timestamp_ms - self.conductor.beat_length_ms() * 4.0;
        self.conductor.update(offset_ms);
        self.status_message = "3... 2... 1... GO!".to_string();
        self.pending_hooks.retain(|(kind, _)| {
            !matches!(kind, HookKind::CountdownStart | HookKind::CountdownStep)
        });
        // `start` cutscenes play first; the countdown starts again once they end.
        if self.cutscenes.trigger_start() {
            self.countdown_paused = true;
            self.pending_countdown_step = None;
            self.is_in_cutscene = true;
            return;
        }
        if self.skip_countdown {
            self.player_strumline.show_arrows();
            self.opponent_strumline.show_arrows();
            self.start_song();
            return;
        }
        self.pending_hooks.push((
            HookKind::CountdownStart,
            ScriptEvent::new(HookKind::CountdownStart),
        ));
    }

    /// Asks to skip the cutscene timeline playing (if it is skippable); scripts may cancel the
    /// `cutscene_skip` hook to keep it playing.
    pub fn request_cutscene_skip(&mut self) {
        if !self.cutscenes.request_skip() {
            return;
        }
        let id = self
            .cutscenes
            .playing
            .as_ref()
            .map(|p| p.cutscene.id.clone())
            .unwrap_or_default();
        self.pending_hooks.push((
            HookKind::CutsceneSkip,
            ScriptEvent::new(HookKind::CutsceneSkip).with_field("id", id),
        ));
    }

    /// A dialogue or video that held the countdown may start it: no cutscene timeline is
    /// playing (a timeline starts the countdown itself when it ends).
    pub fn may_resume_countdown(&self) -> bool {
        self.is_in_countdown && self.countdown_paused && !self.cutscenes.is_playing()
    }

    pub fn start_song(&mut self) {
        self.starting_song = false;
        self.is_in_countdown = false;
        self.last_raw_audio_ms = None;
        self.phase = PlayPhase::Playing;
        self.pending_hooks.push((
            HookKind::CountdownEnd,
            ScriptEvent::new(HookKind::CountdownEnd),
        ));
        let tick = self.conductor.update(self.start_timestamp_ms);
        if tick.step_changed {
            self.step_hit();
        }
        self.pending_hooks.push((
            HookKind::SongStart,
            ScriptEvent::new(HookKind::SongStart)
                .with_field("song", self.chart.song_id.clone())
                .with_field("bpm", self.conductor.bpm()),
        ));
        self.status_message = format!(
            "Playing: {} [{}]",
            self.chart.song_name, self.current_difficulty
        );
    }

    pub fn update(
        &mut self,
        elapsed_s: f64,
        audio_time_ms: Option<f64>,
        playlist: &mut PlayStatePlaylist,
    ) {
        if self.phase == PlayPhase::GameOver && !self.critical_failure {
            // Only subtitles go on: a death quote's lines (`set_gameover_quote`) or a script's.
            self.update_subtitles(elapsed_s);
            return;
        }
        if self.critical_failure
            || matches!(
                self.phase,
                PlayPhase::Loading | PlayPhase::Paused(_) | PlayPhase::Ended
            )
        {
            return;
        }

        if self.needs_reset {
            self.reset_song();
            return;
        }

        self.update_health_bar(elapsed_s);
        self.update_score_text();
        self.advance_tweens(elapsed_s);
        if self.tick_retry_delay(elapsed_s) {
            return;
        }

        let tick = self.sync_song_clock(elapsed_s, audio_time_ms);
        self.update_subtitles(elapsed_s);

        if self.is_in_countdown && !self.countdown_paused {
            let beat_s = self.conductor.beat_length_ms() / 1000.0;
            self.countdown_timer_s += elapsed_s * self.playback_rate;
            if self.countdown_timer_s >= beat_s {
                self.countdown_timer_s -= beat_s;
                self.countdown_ticks_remaining -= 1;
                if self.countdown_ticks_remaining > 0 {
                    let step = (4 - self.countdown_ticks_remaining) as usize;
                    if step < 4 {
                        self.pending_countdown_step = Some(step);
                        self.pending_hooks.push((
                            HookKind::CountdownStep,
                            ScriptEvent::new(HookKind::CountdownStep)
                                .with_field("step", step as i64),
                        ));
                    }
                } else {
                    self.start_song();
                }
            }
        }

        let next_pos = self.conductor.song_position_ms;
        self.player_strumline
            .update_notes(elapsed_s, next_pos, self.start_timestamp_ms);
        self.opponent_strumline
            .update_notes(elapsed_s, next_pos, self.start_timestamp_ms);
        self.emit_pending_incoming_notes();

        if tick.step_changed {
            self.step_hit();
        }
        if tick.beat_changed {
            self.beat_hit();
        }

        self.process_song_events();
        self.drive_botplay_input_pipe(next_pos);
        self.process_input_queue();
        self.process_notes(elapsed_s);

        if !self.is_in_cutscene
            && self.health <= HEALTH_MIN
            && !self.is_practice_mode
            && !self.is_player_dying
        {
            self.move_to_game_over();
            return;
        }

        if !self.is_in_countdown
            && !self.is_in_cutscene
            && self.conductor.song_position_ms >= self.chart.length_ms
            && self.audio_finished
            && !self.song_end_canceled
            && !self.cutscenes.is_busy()
        {
            if self.loop_song {
                self.pending_hooks.push((
                    HookKind::SongEnd,
                    ScriptEvent::new(HookKind::SongEnd)
                        .with_field("score", self.song_score)
                        .with_field("misses", i64::from(self.tallies.missed)),
                ));
                self.needs_reset = true;
            } else if self.cutscenes.trigger_end() {
                // `end` cutscenes play before the results; the timeline ends the song.
                self.is_in_cutscene = true;
            } else {
                self.end_song(playlist);
            }
        }
    }

    /// Sets the middlescroll preference and applies it to both strumlines.
    pub fn set_middlescroll_default(&mut self, on: bool) {
        self.middlescroll_default = on;
        self.player_strumline.middlescroll = on;
        self.opponent_strumline.middlescroll = on;
    }

    pub fn reset_song(&mut self) {
        self.needs_reset = false;
        self.attempt = self.attempt.wrapping_add(1);
        // From the Game Over screen the notes are long gone; from a restart they fly off.
        let from_death = self.is_player_dying;
        if self.cutscenes.is_busy() {
            self.is_in_cutscene = false;
            if self.cutscenes.hid_hud {
                self.set_hud_visible(true, true);
            }
        }
        self.cutscenes.rearm_for_retry();
        self.is_player_dying = false;
        self.audio_finished = false;
        self.song_end_canceled = false;
        self.clear_subtitles();
        self.countdown_paused = false;
        self.health = HEALTH_STARTING;
        self.health_lerp = HEALTH_STARTING;
        self.song_score = 0.0;
        self.tallies = Tallies::default();
        self.judgement_counts.clear();
        self.lazer_score = LazerScoreState::default();
        self.input_press_queue.clear();
        self.input_release_queue.clear();
        self.pending_popups.clear();
        self.pending_song_event_reverts.clear();
        // V-Slice's `resetSong` re-arms every song event, so they fire again on a retry.
        for event in &mut self.song_events {
            event.triggered = false;
        }
        self.custom_score_text = None;
        self.set_hud_visible(true, true);
        self.popups_visible = true;
        self.popup_offset = [0.0, 0.0];
        self.strums_swapped = false;
        self.player_strumline.middlescroll = self.middlescroll_default;
        self.opponent_strumline.middlescroll = self.middlescroll_default;
        self.player_strumline.strums_swapped = false;
        self.opponent_strumline.strums_swapped = false;
        for rec in &mut self.player_strumline.receptors {
            rec.reset_modchart();
        }
        for rec in &mut self.opponent_strumline.receptors {
            rec.reset_modchart();
        }
        self.modchart.reset_for_retry();
        self.script_prop_positions.clear();
        self.script_prop_scales.clear();
        self.script_prop_angles.clear();
        self.script_prop_alphas.clear();
        self.script_prop_z.clear();
        self.script_prop_scrolls.clear();
        self.script_prop_flips.clear();
        self.script_prop_vis.clear();
        self.script_prop_sizes.clear();
        self.script_prop_velocities.clear();
        self.script_prop_anims.clear();
        self.script_prop_anim_done.clear();
        self.cancel_all_camera_tweens();
        self.cancel_scroll_speed_tweens();
        self.reset_camera(true, true, true);
        self.snap_camera_to_song_start();
        self.camera.angle_deg = DEFAULT_CAMERA_ANGLE_DEG;
        self.camera.hud_angle_deg = DEFAULT_CAMERA_ANGLE_DEG;
        self.camera.hud_offset = [0.0, 0.0];
        self.camera.default_hud_zoom = crate::utils::constants::DEFAULT_CAMERA_ZOOM;
        self.camera.bop_intensity = DEFAULT_BOP_INTENSITY;
        self.camera.hud_zoom_intensity = self
            .hud_bop_override
            .unwrap_or((DEFAULT_BOP_INTENSITY - 1.0) * 2.0);
        self.camera.zoom_rate = DEFAULT_ZOOM_RATE;
        self.camera.zoom_rate_offset = DEFAULT_ZOOM_OFFSET;
        self.camera.flash_timer_s = 0.0;
        self.camera.hud_flash_timer_s = 0.0;
        self.camera.overlay_flash_timer_s = 0.0;
        self.camera.fade_timer_s = 0.0;
        self.camera.fade_hold = false;
        self.camera.hud_fade_timer_s = 0.0;
        self.camera.hud_fade_hold = false;
        self.camera.overlay_fade_timer_s = 0.0;
        self.camera.overlay_fade_hold = false;
        self.pending_shader_events.clear();
        self.pending_event_commands.clear();
        self.pending_hooks
            .push((HookKind::SongRetry, ScriptEvent::new(HookKind::SongRetry)));
        self.begin_retry_delay(from_death);
    }

    /// Starts the retry pause: the notes on screen stop where they are and fly back the way
    /// they came (not after a death), and the song waits before the countdown, held still a
    /// little before it so the jump back resets what follows the song position.
    fn begin_retry_delay(&mut self, from_death: bool) {
        if from_death {
            self.player_strumline.clean();
            self.opponent_strumline.clean();
        } else {
            self.player_strumline.vwoosh_notes();
            self.opponent_strumline.vwoosh_notes();
        }
        self.retry_delay_s = VWOOSH_DURATION_S;
        self.phase = PlayPhase::Countdown;
        self.is_in_countdown = true;
        self.starting_song = true;
        self.pending_countdown_step = None;
        self.countdown_timer_s = 0.0;
        self.last_raw_audio_ms = None;
        let wait_ms = self.start_timestamp_ms
            - self.conductor.beat_length_ms() * 4.0
            - VWOOSH_DURATION_S * 1000.0;
        self.conductor.update(wait_ms);
    }

    /// Runs the retry pause; returns whether it is still going.
    fn tick_retry_delay(&mut self, elapsed_s: f64) -> bool {
        if self.retry_delay_s <= 0.0 {
            return false;
        }
        self.retry_delay_s = (self.retry_delay_s - elapsed_s).max(0.0);
        self.player_strumline.tick_vwoosh(elapsed_s);
        self.opponent_strumline.tick_vwoosh(elapsed_s);
        if self.retry_delay_s > 0.0 {
            return true;
        }
        self.player_strumline.clean();
        self.opponent_strumline.clean();
        self.player_strumline.use_custom_render_distance = false;
        self.opponent_strumline.use_custom_render_distance = false;
        self.rebuild_scroll_velocities();
        self.regen_note_data(self.start_timestamp_ms);
        // Keys pressed during the pause do not hit the new notes.
        self.input_press_queue.clear();
        self.input_release_queue.clear();
        // The arrows fade in when the song is first played, not on a retry: keep them as
        // they are through the countdown's fade-in.
        let arrows = [&self.player_strumline, &self.opponent_strumline].map(|strum| {
            strum
                .receptors
                .each_ref()
                .map(|r| (r.alpha, r.y_offset, r.fade_tween))
        });
        self.start_countdown();
        for (strum, kept) in [&mut self.player_strumline, &mut self.opponent_strumline]
            .into_iter()
            .zip(arrows)
        {
            for (rec, (alpha, y_offset, fade)) in strum.receptors.iter_mut().zip(kept) {
                rec.alpha = alpha;
                rec.y_offset = y_offset;
                rec.fade_tween = fade;
            }
        }
        let pos_ms = self.conductor.song_position_ms;
        for strum in [&mut self.player_strumline, &mut self.opponent_strumline] {
            strum.update_notes(0.0, pos_ms, self.start_timestamp_ms);
            strum.vwoosh_in_notes();
        }
        false
    }

    pub fn pause(&mut self, mode: PauseMode) {
        if !self.may_pause_game
            || matches!(
                self.phase,
                PlayPhase::Loading | PlayPhase::GameOver | PlayPhase::Ended
            )
        {
            return;
        }
        self.phase = PlayPhase::Paused(mode);
        self.status_message = "Paused".to_string();
        self.pending_hooks
            .push((HookKind::Pause, ScriptEvent::new(HookKind::Pause)));
    }

    pub fn resume(&mut self) {
        if matches!(self.phase, PlayPhase::Paused(_)) {
            self.phase = if self.is_in_countdown {
                PlayPhase::Countdown
            } else {
                PlayPhase::Playing
            };
            self.status_message = format!(
                "Playing: {} [{}]",
                self.chart.song_name, self.current_difficulty
            );
            self.pending_hooks
                .push((HookKind::Resume, ScriptEvent::new(HookKind::Resume)));
        }
    }

    /// Returns whether the player is allowed to exit from the Game Over state back to menus.
    pub fn can_exit_game_over(&self) -> bool {
        self.game_over_config.can_exit
    }

    pub fn move_to_game_over(&mut self) {
        self.is_player_dying = true;
        self.death_counter += 1;
        self.phase = PlayPhase::GameOver;
        if let Some(color) = self.game_over_config.flash_color {
            let dur = f64::from(self.game_over_config.flash_duration.max(0.0));
            self.camera.flash_color = color;
            self.camera.flash_duration_s = dur;
            self.camera.flash_timer_s = dur;
        }
        self.status_message = format!("Game Over (deaths: {})", self.death_counter);
        self.pending_hooks.push((
            HookKind::GameOver,
            ScriptEvent::new(HookKind::GameOver)
                .with_field("deaths", i64::from(self.death_counter)),
        ));
    }

    fn reset_subtitle_playback_state(&mut self) {
        self.subtitle_elapsed_ms = 0.0;
        self.subtitle_time_ms = 0.0;
        self.subtitle_text.clear();
        self.subtitle_active_index = None;
        self.subtitle_prev_index = None;
        self.subtitle_exiting_index = None;
        self.subtitle_next_index = None;
        self.subtitle_prev_was_active = false;
        self.subtitle_active_was_next = false;
        self.subtitle_transition_elapsed_s = self.subtitle_config.transition_duration_s.max(1.0);
        self.subtitle_bar_elapsed_s = 0.0;
        self.subtitle_idle_elapsed_s = 0.0;
        self.subtitle_outgoing_text.clear();
        self.subtitle_outgoing_elapsed_s = self.subtitle_config.exit_duration_s.max(1.0);
        self.subtitle_last_ended_ms = None;
    }

    pub fn load_subtitles(&mut self, cues: Vec<SubtitleCue>) {
        self.subtitle_cues = cues;
        self.subtitle_sync_to_song = false;
        self.reset_subtitle_playback_state();
    }

    pub fn load_song_subtitles(&mut self, cues: Vec<SubtitleCue>) {
        self.subtitle_cues = cues;
        self.subtitle_sync_to_song = true;
        self.reset_subtitle_playback_state();
    }

    pub fn load_subtitles_from_text(
        &mut self,
        raw: &str,
        path_hint: Option<&str>,
        sync_to_song: bool,
    ) {
        let cues = parse_subtitles_auto(raw, path_hint, &self.subtitle_config);
        self.subtitle_cues = cues;
        self.subtitle_sync_to_song = sync_to_song;
        self.reset_subtitle_playback_state();
    }

    pub fn apply_subtitle_config_patch(&mut self, patch: &SubtitleConfigPatch) {
        self.subtitle_config.apply_patch(patch);
    }

    pub fn reset_subtitle_config(&mut self) {
        self.subtitle_config = self.subtitle_default_config.clone();
    }

    pub fn clear_subtitles(&mut self) {
        self.subtitle_cues.clear();
        self.subtitle_sync_to_song = false;
        self.reset_subtitle_playback_state();
    }

    pub(crate) fn update_subtitles(&mut self, elapsed_s: f64) {
        const CLOCK_JITTER_GUARD_MS: f64 = 80.0;

        let dt = elapsed_s.max(0.0);
        if self.subtitle_cues.is_empty() {
            if !self.subtitle_text.is_empty() {
                self.subtitle_text.clear();
            }
            self.subtitle_active_index = None;
            self.subtitle_prev_index = None;
            self.subtitle_exiting_index = None;
            self.subtitle_next_index = None;
            self.subtitle_prev_was_active = false;
            self.subtitle_active_was_next = false;
            self.subtitle_idle_elapsed_s = 0.0;
            return;
        }

        let mut cur_ms = if self.subtitle_sync_to_song {
            self.conductor.song_position_ms
        } else {
            self.subtitle_elapsed_ms += dt * 1000.0 * self.playback_rate.max(0.0);
            self.subtitle_elapsed_ms
        };
        // Ignore tiny backward audio-buffer jitter (< 80ms) so cues never flicker across boundaries,
        // while still honoring real backward seeks.
        if self.subtitle_sync_to_song
            && cur_ms < self.subtitle_time_ms
            && (self.subtitle_time_ms - cur_ms) < CLOCK_JITTER_GUARD_MS
        {
            cur_ms = self.subtitle_time_ms;
        }
        self.subtitle_time_ms = cur_ms;

        // Find primary active cue (last cue whose window covers cur_ms)
        let mut active_idx: Option<usize> = None;
        let mut text = String::new();
        for (idx, cue) in self.subtitle_cues.iter().enumerate() {
            if cur_ms >= cue.start_ms && cur_ms <= cue.end_ms {
                active_idx = Some(idx);
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(&cue.text);
            }
        }

        // Bridge gaps shorter than `gap_threshold_ms` between consecutive bars so the outgoing
        // bar and incoming bar always scroll together in ONE synchronized, fluid animation
        // instead of splitting into two staggered moves. Real silences (>= gap_threshold_ms)
        // still clear cleanly into `None` (and show `idle_text` if configured).
        let bridge_ms = self.subtitle_config.gap_threshold_ms.max(0.0);
        if active_idx.is_none()
            && bridge_ms > 0.0
            && let Some(prev_active) = self.subtitle_active_index
            && let (Some(cur_cue), Some(next_cue)) = (
                self.subtitle_cues.get(prev_active),
                self.subtitle_cues.get(prev_active + 1),
            )
            && cur_ms > cur_cue.end_ms
            && cur_ms < next_cue.start_ms
            && (next_cue.start_ms - cur_cue.end_ms) < bridge_ms
        {
            active_idx = Some(prev_active);
            text = cur_cue.text.clone();
        }

        // Track bar changes cleanly across all 4 transition cases
        let prev_active = self.subtitle_active_index;
        if active_idx != prev_active {
            match (prev_active, active_idx) {
                // Direct sequential advance: old -> old + 1
                (Some(old), Some(new)) if new == old + 1 => {
                    self.subtitle_outgoing_text = self.subtitle_cues[old].text.clone();
                    self.subtitle_outgoing_elapsed_s = 0.0;
                    self.subtitle_last_ended_ms = Some(self.subtitle_cues[old].end_ms.min(cur_ms));
                    self.subtitle_exiting_index = old.checked_sub(1);
                    self.subtitle_prev_was_active = true;
                    self.subtitle_active_was_next = true;
                    self.subtitle_transition_elapsed_s = 0.0;
                    self.subtitle_bar_elapsed_s = 0.0;
                    self.subtitle_idle_elapsed_s = 0.0;
                }
                // Bar ended and entered a real silence gap: old -> None
                (Some(old), None) => {
                    self.subtitle_outgoing_text = self.subtitle_cues[old].text.clone();
                    self.subtitle_outgoing_elapsed_s = 0.0;
                    self.subtitle_last_ended_ms = Some(self.subtitle_cues[old].end_ms.min(cur_ms));
                    self.subtitle_exiting_index = old.checked_sub(1);
                    self.subtitle_prev_was_active = true;
                    self.subtitle_active_was_next = false;
                    self.subtitle_transition_elapsed_s = 0.0;
                    self.subtitle_idle_elapsed_s = 0.0;
                }
                // Leaving a gap (or starting first bar): None -> new
                (None, Some(new)) => {
                    // `prev` is already resting in the previous slot; do NOT animate or duplicate it!
                    let prev_already_there = self.subtitle_prev_index == new.checked_sub(1);
                    self.subtitle_exiting_index = if prev_already_there {
                        None
                    } else {
                        self.subtitle_prev_index
                    };
                    self.subtitle_prev_was_active = false;
                    self.subtitle_active_was_next = true;
                    self.subtitle_transition_elapsed_s = 0.0;
                    self.subtitle_bar_elapsed_s = 0.0;
                    self.subtitle_idle_elapsed_s = 0.0;
                }
                // Non-sequential jump / seek: snap cleanly without bogus scroll animations
                (Some(old), Some(_new)) => {
                    self.subtitle_outgoing_text = self.subtitle_cues[old].text.clone();
                    self.subtitle_outgoing_elapsed_s =
                        self.subtitle_config.exit_duration_s.max(1.0);
                    self.subtitle_exiting_index = None;
                    self.subtitle_prev_was_active = false;
                    self.subtitle_active_was_next = false;
                    self.subtitle_transition_elapsed_s =
                        self.subtitle_config.transition_duration_s.max(1.0);
                    self.subtitle_bar_elapsed_s = 0.0;
                    self.subtitle_idle_elapsed_s = 0.0;
                }
                (None, None) => {}
            }
            self.subtitle_active_index = active_idx;
        } else {
            self.subtitle_transition_elapsed_s += dt;
            self.subtitle_bar_elapsed_s += dt;
            self.subtitle_outgoing_elapsed_s += dt;
        }

        // Compute previous and upcoming cue indices for multi-line scroll template
        if let Some(cur) = active_idx {
            self.subtitle_prev_index = cur.checked_sub(1);
            self.subtitle_next_index = if cur + 1 < self.subtitle_cues.len() {
                Some(cur + 1)
            } else {
                None
            };
            self.subtitle_idle_elapsed_s = 0.0;
        } else {
            let mut last_past: Option<usize> = None;
            let mut first_future: Option<usize> = None;
            for (idx, cue) in self.subtitle_cues.iter().enumerate() {
                if cue.end_ms < cur_ms {
                    last_past = Some(idx);
                } else if cue.start_ms > cur_ms {
                    first_future = Some(idx);
                    break;
                }
            }
            self.subtitle_prev_index = last_past;
            self.subtitle_next_index = first_future;

            // Optional idle placeholder between bars (e.g. "...", "♪", or "" for nothing)
            let mut show_idle = false;
            if !self.subtitle_config.idle_text.is_empty() && first_future.is_some() {
                let silence_ms = last_past
                    .map(|idx| cur_ms - self.subtitle_cues[idx].end_ms)
                    .or_else(|| self.subtitle_last_ended_ms.map(|t| cur_ms - t))
                    .unwrap_or(cur_ms);
                if silence_ms >= self.subtitle_config.gap_threshold_ms {
                    text = self.subtitle_config.idle_text.clone();
                    show_idle = true;
                }
            }
            if show_idle {
                self.subtitle_idle_elapsed_s += dt;
            } else {
                self.subtitle_idle_elapsed_s = 0.0;
            }
        }

        if self.subtitle_text != text {
            self.subtitle_text = text;
        }
    }

    /// Botplay, practice mode, a playback rate the player chose, or a replay playing: the
    /// score is not saved.
    pub fn is_assisted_play(&self) -> bool {
        self.is_bot_play_mode
            || self.is_practice_mode
            || self.player_rate_changed
            || self.replay_label.is_some()
    }

    pub fn end_song(&mut self, playlist: &mut PlayStatePlaylist) {
        self.song_end_canceled = false;
        self.phase = PlayPhase::Ended;
        self.last_song_end_popped = None;
        let assisted = self.is_assisted_play();
        let song_result = (!assisted).then(|| PlayResult {
            id: self.chart.song_id.clone(),
            score_key: crate::core::save::score_key(&self.chart.difficulty, &self.chart.variation),
            score: self.song_score.round() as i64,
            tallies: self.tallies.clone(),
            lazer_accuracy: self.lazer_accuracy(),
        });
        playlist.pending_song_result = song_result;
        if playlist.is_story_mode {
            playlist.campaign_assisted |= assisted;
            let delta = self.song_score.round() as i32;
            playlist.campaign_score += delta;
            playlist.campaign_tallies = crate::ui::results::data::combine_tallies(
                &playlist.campaign_tallies,
                &self.tallies,
            );
            playlist.campaign_lazer_accuracy = crate::ui::results::data::LazerAccuracy::combine(
                playlist.campaign_lazer_accuracy,
                self.lazer_accuracy(),
            );
            if !playlist.playlist_song_ids.is_empty() {
                let removed = playlist.playlist_song_ids.remove(0);
                self.last_song_end_popped = Some((removed, delta));
            } else {
                self.last_song_end_popped = Some((String::new(), delta));
            }
            if playlist.playlist_song_ids.is_empty()
                && !playlist.campaign_assisted
                && let Some(level_id) = playlist.campaign_id.clone()
            {
                playlist.pending_level_result = Some(PlayResult {
                    id: level_id,
                    score_key: crate::core::save::score_key(&playlist.campaign_difficulty, ""),
                    score: i64::from(playlist.campaign_score),
                    tallies: playlist.campaign_tallies.clone(),
                    lazer_accuracy: playlist.campaign_lazer_accuracy,
                });
            }
        }
        self.status_message = if self.lazer_scoring {
            format!(
                "Song Complete! Score: {} ({:.2}%) | Perfect: {} Great: {} Good: {} Ok: {} Meh: {} Miss: {}",
                self.song_score.round() as i64,
                self.lazer_score.accuracy_percent(),
                self.lazer_score.perfect,
                self.lazer_score.great,
                self.lazer_score.good,
                self.lazer_score.ok,
                self.lazer_score.meh,
                self.lazer_score.miss
            )
        } else {
            format!(
                "Song Complete! Score: {} | Sick: {} Good: {} Bad: {} Shit: {} Miss: {}",
                self.song_score.round() as i64,
                self.tallies.sick,
                self.tallies.good,
                self.tallies.bad,
                self.tallies.shit,
                self.tallies.missed
            )
        };
        self.pending_hooks.push((
            HookKind::SongEnd,
            ScriptEvent::new(HookKind::SongEnd)
                .with_field("score", self.song_score)
                .with_field("misses", i64::from(self.tallies.missed)),
        ));
    }

    fn emit_pending_incoming_notes(&mut self) {
        let player_idxs: Vec<usize> =
            std::mem::take(&mut self.player_strumline.pending_incoming_notes);
        let opp_idxs: Vec<usize> =
            std::mem::take(&mut self.opponent_strumline.pending_incoming_notes);
        for (is_player, idxs) in [(true, player_idxs), (false, opp_idxs)] {
            let notes = if is_player {
                &self.player_strumline.notes
            } else {
                &self.opponent_strumline.notes
            };
            let side = if is_player { "player" } else { "opponent" };
            for idx in idxs {
                let Some(n) = notes.get(idx) else {
                    continue;
                };
                self.pending_hooks.push((
                    HookKind::NoteIncoming,
                    ScriptEvent::new(HookKind::NoteIncoming)
                        .with_field("id", n.data.id as i64)
                        .with_field("dir", n.lane.index() as i64)
                        .with_field("time", n.data.time_ms)
                        .with_field("length", n.data.sustain_length_ms)
                        .with_field("kind", n.data.kind.clone().unwrap_or_default())
                        .with_field("params", n.data.params_value())
                        .with_field("is_player", is_player)
                        .with_field("side", side),
                ));
            }
        }
    }
}

/// Screen placement of the botplay text (`botplay_text_pos`): `pos` in screen pixels (top-left
/// origin) is the bottom-left, bottom-centre or bottom-right point of the text by `align`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BotplayTextPlace {
    pub pos: [f32; 2],
    pub align: TextAlignX,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextAlignX {
    Left,
    Center,
    Right,
}

impl TextAlignX {
    pub fn parse(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "left" => Some(Self::Left),
            "center" | "centre" => Some(Self::Center),
            "right" => Some(Self::Right),
            _ => None,
        }
    }
}
