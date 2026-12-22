//! Replays: every key the player pressed during a song, played back later.
//!
//! **Recording.** `drive_replay_input` (in `PreUpdate`, after Bevy's input, the controller
//! bridge and the error panel) stores each key pressed or released while a song plays, with
//! the song time, except the pause, restart, volume, fullscreen, screenshot, debug and mod
//! reload keys and Tab (the quick panel). `handle_play_input` also stores the exact presses and
//! releases the note judgement received ([`NoteInput`]). One attempt is kept at a time: a load
//! or a restart starts a new one, and so does leaving the song. When the song ends with a score that is saved (no botplay,
//! practice or chosen playback rate), `play::plugin::save_results` writes the replay next to
//! the score, unless a mod whose scripts ran says `replayable = false`, or mods were reloaded.
//!
//! **Playback.** The live keys a song reads are replaced, every frame, by the recorded ones
//! (the keys this module does not record stay live, so pause and restart work), and the note
//! judgement gets the recorded inputs with their recorded times. The script random generator
//! restarts from the recorded seed with every attempt, and the recorded settings (scroll,
//! ghost tapping, scoring, offset) apply to the song. `[` and `]` change the playback speed.
//! A replay never saves a score. The chart and scripts are checked against the recorded
//! hashes, and the final score against the recorded one; differences show in the error panel.
//!
//! Scripts that use the frame time (`dt`) instead of the song time, or that keep state between
//! restarts, can play out differently.

pub mod format;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bevy::prelude::*;

pub use format::{
    KeyEvent, NoteInput, REPLAY_EXTENSION, Replay, ReplayError, ReplayHeader, ReplaySettings,
    decode_replay, encode_replay,
};

use crate::core::input::controls::{Action, Controls};
use crate::core::missing_assets::report_user_file;
use crate::core::save::ScoreRecord;
use crate::mods::ModRegistry;
use crate::mods::scripting::host::{DEFAULT_RNG_SEED, ScriptHost};
use crate::play::notes::NoteDirection;
use crate::play::scene::PlayState;
use crate::play::types::PlayPhase;
use crate::ui::{ActiveScene, AppScene};

/// Actions whose keys are not recorded or replayed: they stay with the person watching.
const UNRECORDED_ACTIONS: [Action; 13] = [
    Action::Pause,
    Action::Reset,
    Action::WindowFullscreen,
    Action::WindowScreenshot,
    Action::ReloadMods,
    Action::VolumeUp,
    Action::VolumeDown,
    Action::VolumeMute,
    Action::DebugMenu,
    Action::DebugChart,
    Action::DebugCamera,
    Action::DebugStage,
    Action::DebugDisplay,
];
/// Opens the quick panel.
const QUICK_PANEL_KEY: KeyCode = KeyCode::Tab;
const NOTE_ACTIONS: [(NoteDirection, Action); 4] = [
    (NoteDirection::Left, Action::NoteLeft),
    (NoteDirection::Down, Action::NoteDown),
    (NoteDirection::Up, Action::NoteUp),
    (NoteDirection::Right, Action::NoteRight),
];
/// Playback speeds `[` and `]` step through.
pub const REPLAY_SPEEDS: [f64; 6] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0];
const SLOWER_KEY: KeyCode = KeyCode::BracketLeft;
const FASTER_KEY: KeyCode = KeyCode::BracketRight;

/// Whether `key` goes into replays: note keys always, other keys unless an
/// [`UNRECORDED_ACTIONS`] action or the quick panel uses them.
pub fn is_recorded_key(controls: &Controls, key: KeyCode) -> bool {
    if NOTE_ACTIONS
        .iter()
        .any(|(_, action)| controls.keys_for(*action).contains(&key))
    {
        return true;
    }
    key != QUICK_PANEL_KEY
        && !UNRECORDED_ACTIONS
            .iter()
            .any(|action| controls.keys_for(*action).contains(&key))
}

/// A replay read from disk, with the file it came from (for reports).
#[derive(Debug)]
pub struct LoadedReplay {
    pub path: PathBuf,
    pub replay: Replay,
}

/// Reads a replay file; keys this engine does not know are reported and skipped.
pub fn load_replay_file(path: &Path) -> Result<Arc<LoadedReplay>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let (replay, dropped) =
        decode_replay(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    if dropped > 0 {
        report_user_file(
            path,
            format!("{dropped} recorded key(s) are unknown to this engine and were skipped"),
        );
    }
    Ok(Arc::new(LoadedReplay {
        path: path.to_path_buf(),
        replay,
    }))
}

/// Where replays are written (`<user data>/replays`); `None` keeps them in memory only.
#[derive(Resource, Debug, Default)]
pub struct ReplayStore {
    pub dir: Option<PathBuf>,
}

/// The attempt being recorded.
#[derive(Resource, Debug, Default)]
pub struct ReplayRecorder {
    attempt: Option<u64>,
    keys: Vec<KeyEvent>,
    notes: Vec<NoteInput>,
    /// Why this attempt cannot be replayed (mods were reloaded).
    invalid: Option<String>,
}

impl ReplayRecorder {
    fn restart(&mut self, attempt: u64) {
        self.attempt = Some(attempt);
        self.keys.clear();
        self.notes.clear();
        self.invalid = None;
    }

    /// Stores a press or release the note judgement received.
    pub fn note_input(&mut self, input: NoteInput) {
        if self.attempt.is_some() {
            self.notes.push(input);
        }
    }

    pub fn key_events(&self) -> &[KeyEvent] {
        &self.keys
    }

    pub fn note_inputs(&self) -> &[NoteInput] {
        &self.notes
    }

    pub fn invalid_reason(&self) -> Option<&str> {
        self.invalid.as_deref()
    }

    /// Records this frame's key changes (only keys that go into replays).
    fn record_frame(&mut self, keys: &ButtonInput<KeyCode>, controls: &Controls, song_ms: f64) {
        let mut changed: Vec<KeyCode> = keys
            .get_just_pressed()
            .chain(keys.get_just_released())
            .copied()
            .filter(|k| is_recorded_key(controls, *k))
            .collect();
        changed.sort_by_key(|k| format!("{k:?}"));
        changed.dedup();
        for key in changed {
            let press = keys.just_pressed(key);
            let release = keys.just_released(key);
            let mut push = |pressed| {
                self.keys.push(KeyEvent {
                    song_ms,
                    key,
                    pressed,
                })
            };
            match (press, release) {
                // Tapped within the frame: down, then up (or up, then down again).
                (true, true) if keys.pressed(key) => {
                    push(false);
                    push(true);
                }
                (true, true) => {
                    push(true);
                    push(false);
                }
                (true, false) => push(true),
                (false, true) => push(false),
                (false, false) => {}
            }
        }
    }
}

/// The replay playing, if any.
#[derive(Resource, Debug, Default)]
pub struct ReplayPlayer {
    current: Option<Arc<LoadedReplay>>,
    attempt: Option<u64>,
    key_cursor: usize,
    note_cursor: usize,
    held: HashSet<KeyCode>,
    speed_index: usize,
    checked_files: bool,
    checked_end: bool,
}

impl ReplayPlayer {
    pub fn start(&mut self, replay: Arc<LoadedReplay>) {
        *self = Self {
            current: Some(replay),
            speed_index: speed_index_of(1.0),
            ..Self::default()
        };
    }

    pub fn stop(&mut self) {
        *self = Self::default();
    }

    pub fn current(&self) -> Option<&Arc<LoadedReplay>> {
        self.current.as_ref()
    }

    pub fn is_active(&self) -> bool {
        self.current.is_some()
    }

    pub fn speed(&self) -> f64 {
        REPLAY_SPEEDS.get(self.speed_index).copied().unwrap_or(1.0)
    }

    /// `REPLAY`, with the speed when it is not 1x.
    pub fn label(&self) -> String {
        let speed = self.speed();
        if (speed - 1.0).abs() < 1e-9 {
            "REPLAY".to_string()
        } else {
            format!("REPLAY x{speed}")
        }
    }

    fn restart(&mut self, attempt: u64) {
        self.attempt = Some(attempt);
        self.key_cursor = 0;
        self.note_cursor = 0;
        self.held.clear();
        self.checked_files = false;
        self.checked_end = false;
    }

    /// Recorded note inputs up to `song_ms`, for the note judgement.
    pub fn take_note_inputs(&mut self, song_ms: f64) -> Vec<NoteInput> {
        let Some(current) = &self.current else {
            return Vec::new();
        };
        let notes = &current.replay.notes;
        let start = self.note_cursor.min(notes.len());
        let end = start
            + notes[start..]
                .iter()
                .take_while(|n| n.song_ms <= song_ms)
                .count();
        self.note_cursor = end;
        notes[start..end].to_vec()
    }

    /// Replaces the keys replays record with the recorded state at `song_ms`. A key changes at
    /// most once per frame, so a press and release that fell in one recorded frame keep their
    /// order across two frames here.
    fn apply_keys(&mut self, keys: &mut ButtonInput<KeyCode>, controls: &Controls, song_ms: f64) {
        let Some(current) = self.current.clone() else {
            return;
        };
        let live: Vec<KeyCode> = keys
            .get_pressed()
            .chain(keys.get_just_pressed())
            .chain(keys.get_just_released())
            .copied()
            .filter(|k| is_recorded_key(controls, *k))
            .collect();
        for key in live {
            keys.reset(key);
        }
        let mut changed: HashSet<KeyCode> = HashSet::new();
        let events = &current.replay.keys;
        while let Some(ev) = events.get(self.key_cursor) {
            if ev.song_ms > song_ms || changed.contains(&ev.key) {
                break;
            }
            changed.insert(ev.key);
            if ev.pressed {
                self.held.insert(ev.key);
                keys.press(ev.key);
            } else {
                self.held.remove(&ev.key);
                keys.press(ev.key);
                keys.release(ev.key);
                keys.clear_just_pressed(ev.key);
            }
            self.key_cursor += 1;
        }
        for key in &self.held {
            if !changed.contains(key) {
                keys.press(*key);
                keys.clear_just_pressed(*key);
            }
        }
    }

    fn step_speed(&mut self, keys: &ButtonInput<KeyCode>) -> bool {
        let before = self.speed_index;
        if keys.just_pressed(SLOWER_KEY) {
            self.speed_index = self.speed_index.saturating_sub(1);
        }
        if keys.just_pressed(FASTER_KEY) {
            self.speed_index = (self.speed_index + 1).min(REPLAY_SPEEDS.len() - 1);
        }
        before != self.speed_index
    }
}

fn speed_index_of(speed: f64) -> usize {
    REPLAY_SPEEDS
        .iter()
        .position(|s| (s - speed).abs() < 1e-9)
        .unwrap_or(0)
}

/// Settings of the song being played, as replays store them.
pub fn settings_of(state: &PlayState) -> ReplaySettings {
    ReplaySettings {
        downscroll: state.player_strumline.is_downscroll,
        middlescroll: state.middlescroll_default,
        ghost_tap: state.player_strumline.ghost_tap_enabled,
        lazer_scoring: state.lazer_scoring,
        global_offset_ms: state.conductor.global_offset_ms,
        extra: Default::default(),
    }
}

/// Applies a replay's settings to the song about to play it.
pub fn apply_settings(state: &mut PlayState, settings: &ReplaySettings) {
    state.is_bot_play_mode = false;
    state.is_practice_mode = false;
    state.player_strumline.is_downscroll = settings.downscroll;
    state.opponent_strumline.is_downscroll = settings.downscroll;
    state.set_middlescroll_default(settings.middlescroll);
    state.player_strumline.ghost_tap_enabled = settings.ghost_tap;
    state.lazer_scoring = settings.lazer_scoring;
    state.conductor.global_offset_ms = settings.global_offset_ms;
}

/// Records or plays the keys of the song being played (see the module docs).
pub(crate) fn drive_replay_input(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    controls: Option<Res<Controls>>,
    app_scene: Option<Res<AppScene>>,
    state: Option<ResMut<PlayState>>,
    mut recorder: ResMut<ReplayRecorder>,
    mut player: ResMut<ReplayPlayer>,
    host: Option<ResMut<ScriptHost>>,
) {
    let in_play = app_scene.is_some_and(|s| s.current == ActiveScene::Play);
    let (Some(mut state), Some(controls)) = (state, controls) else {
        return;
    };
    if !in_play {
        if player.is_active() {
            player.stop();
        }
        if state.replay_label.is_some() {
            state.replay_label = None;
        }
        // Leaving a song resets the attempt count, so the next song starts with the number this
        // one had: without forgetting it, that song would keep recording after this one's keys.
        recorder.attempt = None;
        return;
    }
    if state.phase == PlayPhase::Loading {
        recorder.attempt = None;
        return;
    }

    if recorder.attempt != Some(state.attempt) {
        recorder.restart(state.attempt);
        let seed = player
            .current()
            .map_or(DEFAULT_RNG_SEED, |r| r.replay.header.rng_seed);
        if let Some(mut host) = host {
            host.reseed_rng(seed);
        }
        if player.is_active() {
            player.restart(state.attempt);
        }
    }

    let playing = matches!(state.phase, PlayPhase::Countdown | PlayPhase::Playing);
    let song_ms = state.conductor.song_position_ms;
    if player.is_active() {
        if playing {
            if player.step_speed(&keys) {
                state.playback_rate = player.speed();
            }
            player.apply_keys(&mut keys, &controls, song_ms);
        }
        let label = player.label();
        if state.replay_label.as_deref() != Some(label.as_str()) {
            state.replay_label = Some(label);
        }
        return;
    }
    if state.replay_label.is_some() {
        state.replay_label = None;
    }
    if controls.just_pressed(&keys, Action::ReloadMods) {
        recorder.invalid = Some("mods were reloaded during the song".to_string());
    }
    if playing {
        recorder.record_frame(&keys, &controls, song_ms);
    }
}

/// Checks a replay against the chart and scripts it plays, and its final score.
pub(crate) fn check_replay(
    state: Res<PlayState>,
    mut player: ResMut<ReplayPlayer>,
    host: Option<Res<ScriptHost>>,
) {
    let Some(current) = player.current().cloned() else {
        return;
    };
    if player.attempt != Some(state.attempt) || state.phase == PlayPhase::Loading {
        return;
    }
    let header = &current.replay.header;
    if !player.checked_files {
        player.checked_files = true;
        if !header.chart_hash.is_empty() && header.chart_hash != state.chart.source_hash {
            report_user_file(
                &current.path,
                "the chart changed since this replay was recorded; it may not match",
            );
        }
        if let Some(host) = host
            && host.script_fingerprint().0 != header.scripts_hash
        {
            report_user_file(
                &current.path,
                "the song's scripts changed since this replay was recorded; it may not match",
            );
        }
    }
    if state.phase == PlayPhase::Ended && !player.checked_end {
        player.checked_end = true;
        if let Some(message) = result_mismatch(&state, &header.result) {
            report_user_file(&current.path, message);
        }
    }
}

/// Text for a replay that ended differently from the recorded play, if it did.
pub fn result_mismatch(state: &PlayState, recorded: &ScoreRecord) -> Option<String> {
    let score = state.song_score.round() as i64;
    let tallies = crate::core::save::SavedTallies::from(&state.tallies);
    let same_judgements = tallies.sick == recorded.tallies.sick
        && tallies.good == recorded.tallies.good
        && tallies.bad == recorded.tallies.bad
        && tallies.shit == recorded.tallies.shit
        && tallies.missed == recorded.tallies.missed;
    // Held notes score by the real time of every frame, as in the original game, so the same play
    // ends a few points apart at another frame rate or playback speed.
    let tolerance = recorded.score.unsigned_abs() / 100;
    if same_judgements && score.abs_diff(recorded.score) <= tolerance {
        return None;
    }
    Some(format!(
        "the replay ended with score {score} (recorded {}); the game, the mod or its scripts \
         behave differently now",
        recorded.score
    ))
}

/// Why the song that just ended records no replay, if it does not.
pub fn not_replayable_reason(
    recorder: &ReplayRecorder,
    state: &PlayState,
    script_mods: &[String],
    mods: &ModRegistry,
) -> Option<String> {
    if recorder.attempt != Some(state.attempt) {
        return Some("the recording does not belong to this attempt".to_string());
    }
    if let Some(reason) = recorder.invalid_reason() {
        return Some(reason.to_string());
    }
    let blocking: Vec<&str> = mods
        .mods
        .iter()
        .filter(|m| !m.manifest.replayable && script_mods.contains(&m.manifest.id))
        .map(|m| m.manifest.id.as_str())
        .collect();
    if !blocking.is_empty() {
        return Some(format!(
            "mod(s) {} set replayable = false",
            blocking.join(", ")
        ));
    }
    None
}

/// The replay of the attempt that just ended with `result`.
pub fn build_replay(
    recorder: &ReplayRecorder,
    state: &PlayState,
    scripts: (String, Vec<String>),
    score_key: &str,
    result: ScoreRecord,
) -> Replay {
    let chart = &state.chart;
    let recorded_at_unix_s = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    Replay {
        header: ReplayHeader {
            engine_version: env!("CARGO_PKG_VERSION").to_string(),
            recorded_at_unix_s,
            song_id: chart.song_id.clone(),
            difficulty: chart.difficulty.clone(),
            variation: chart.variation.clone(),
            score_key: score_key.to_string(),
            character: chart
                .characters
                .players
                .first()
                .cloned()
                .unwrap_or_default(),
            chart_hash: chart.source_hash.clone(),
            scripts_hash: scripts.0,
            script_mods: scripts.1,
            rng_seed: DEFAULT_RNG_SEED,
            settings: settings_of(state),
            result,
            single_attempt: true,
            keys: Vec::new(),
            extra: Default::default(),
        },
        keys: recorder.key_events().to_vec(),
        notes: recorder.note_inputs().to_vec(),
    }
}

/// Writes `replay` to `<dir>/<song>/<unix time>-<score key>.hrp` and returns the path.
pub fn write_replay(dir: &Path, replay: &Replay) -> Result<PathBuf, ReplayError> {
    let header = &replay.header;
    let safe = |s: &str| {
        s.chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect::<String>()
    };
    let song_dir = dir.join(safe(&header.song_id));
    std::fs::create_dir_all(&song_dir)?;
    let stem = format!("{}-{}", header.recorded_at_unix_s, safe(&header.score_key));
    let mut path = song_dir.join(format!("{stem}.{REPLAY_EXTENSION}"));
    let mut n = 2;
    while path.exists() {
        path = song_dir.join(format!("{stem}-{n}.{REPLAY_EXTENSION}"));
        n += 1;
    }
    std::fs::write(&path, encode_replay(replay)?)?;
    Ok(path)
}

/// Access to the recorder and player internals for unit tests.
#[cfg(test)]
pub(crate) mod test_support {
    use super::*;

    pub(crate) fn start_recording(recorder: &mut ReplayRecorder, attempt: u64) {
        recorder.restart(attempt);
    }

    pub(crate) fn record_frame(
        recorder: &mut ReplayRecorder,
        keys: &ButtonInput<KeyCode>,
        controls: &Controls,
        song_ms: f64,
    ) {
        recorder.record_frame(keys, controls, song_ms);
    }

    pub(crate) fn restart_player(player: &mut ReplayPlayer, attempt: u64) {
        player.restart(attempt);
    }

    pub(crate) fn apply_keys(
        player: &mut ReplayPlayer,
        keys: &mut ButtonInput<KeyCode>,
        controls: &Controls,
        song_ms: f64,
    ) {
        player.apply_keys(keys, controls, song_ms);
    }
}
