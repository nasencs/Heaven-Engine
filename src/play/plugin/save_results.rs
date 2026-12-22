//! Saves the score of a finished song (and story level) to `core::save::GameSave`.
//!
//! `PlayState::end_song` leaves the results in `PlayStatePlaylist`; this saves them and sets
//! `new_highscore` for the results screen. Runs from the capture runner (`--capture-*`) and
//! the editor bridge are tests and chart edits, not plays: their results are dropped.
//!
//! A song whose score is saved also gets its replay written (see `play::replay`), and
//! `PlayStatePlaylist::last_replay` points the results screen at it.

use bevy::prelude::*;

use crate::core::missing_assets::report_user_file;
use crate::core::save::{GameSave, ScoreRecord};
use crate::mods::ModRegistry;
use crate::mods::scripting::ScriptHost;

use super::super::editor_bridge::EditorBridgeResource;
use super::super::playlist::{PlayResult, PlayStatePlaylist};
use super::super::replay::{
    ReplayRecorder, ReplayStore, build_replay, not_replayable_reason, write_replay,
};
use super::super::scene::PlayState;
use super::capture::ParityCaptureState;

fn record(result: PlayResult) -> (String, String, ScoreRecord) {
    let record = ScoreRecord::new(result.score, &result.tallies, result.lazer_accuracy);
    (result.id, result.score_key, record)
}

/// Saves the pending results. A song sets `new_highscore` outside story mode; in story mode
/// only the whole level does, as in the original game.
pub(crate) fn apply_play_results(playlist: &mut PlayStatePlaylist, save: &mut GameSave) {
    if let Some(result) = playlist.pending_song_result.take() {
        let (id, key, record) = record(result);
        let previous_rank = save.song_score(&id, &key).map(ScoreRecord::rank);
        let new_highscore = save.record_song(&id, &key, record);
        if !playlist.is_story_mode {
            playlist.new_highscore = new_highscore;
            playlist.previous_rank = previous_rank;
        }
    }
    if let Some(result) = playlist.pending_level_result.take() {
        let (id, key, record) = record(result);
        playlist.new_highscore = save.record_level(&id, &key, record);
    }
}

/// What writing a replay needs.
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct ReplayWriting<'w> {
    recorder: Res<'w, ReplayRecorder>,
    store: Res<'w, ReplayStore>,
    state: Res<'w, PlayState>,
    host: Option<Res<'w, ScriptHost>>,
    mods: Res<'w, ModRegistry>,
}

/// Writes the replay of the song that just ended with `result`; returns its path.
fn write_song_replay(replays: &ReplayWriting, result: &PlayResult) -> Option<std::path::PathBuf> {
    let dir = replays.store.dir.as_deref()?;
    let scripts = replays
        .host
        .as_deref()
        .map(ScriptHost::script_fingerprint)
        .unwrap_or_default();
    if let Some(reason) =
        not_replayable_reason(&replays.recorder, &replays.state, &scripts.1, &replays.mods)
    {
        info!("No replay for '{}': {reason}", result.id);
        return None;
    }
    let record = ScoreRecord::new(result.score, &result.tallies, result.lazer_accuracy);
    let replay = build_replay(
        &replays.recorder,
        &replays.state,
        scripts,
        &result.score_key,
        record,
    );
    match write_replay(dir, &replay) {
        Ok(path) => Some(path),
        Err(err) => {
            report_user_file(dir, format!("replay not saved: {err}"));
            None
        }
    }
}

pub(super) fn record_play_results(
    mut playlist: ResMut<PlayStatePlaylist>,
    save: Option<ResMut<GameSave>>,
    capture: Option<Res<ParityCaptureState>>,
    bridge: Option<Res<EditorBridgeResource>>,
    replays: ReplayWriting,
) {
    if playlist.pending_song_result.is_none() && playlist.pending_level_result.is_none() {
        return;
    }
    match save {
        Some(mut save) if capture.is_none() && bridge.is_none() => {
            if let Some(result) = &playlist.pending_song_result {
                playlist.last_replay = write_song_replay(&replays, result);
            }
            apply_play_results(&mut playlist, &mut save);
        }
        _ => {
            playlist.pending_song_result = None;
            playlist.pending_level_result = None;
        }
    }
}
