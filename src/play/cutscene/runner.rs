//! Plays cutscene timelines ([`super::timeline`]) each frame, before the play tick: reads the
//! song's cutscene files, fires triggers, advances tracks and queues their API calls, which
//! the play tick runs with the scripts (`PlayState::run_script_hooks`).

use std::sync::Arc;

use bevy::prelude::*;

use crate::input::{Action, Controls};
use crate::mods::ModRegistry;
use crate::play::playlist::PlayStatePlaylist;
use crate::play::scene::PlayState;
use crate::play::types::PlayPhase;
use crate::scripting::ScriptHost;
use crate::scripting::events::{HookKind, ScriptEvent};

use super::timeline::{
    ApiCall, CUTSCENE_DIR, Cutscene, CutsceneAction, CutsceneFrame, CutsceneOrigin, CutscenePlayer,
    CutsceneSource, load_cutscene,
};

fn cutscene_file(id: &str) -> String {
    format!("{CUTSCENE_DIR}/{id}.json")
}

/// Reads every cutscene file of the mods, reporting the broken ones.
fn read_all_cutscenes(mods: &ModRegistry, host: &mut ScriptHost) -> Vec<Arc<Cutscene>> {
    let mut ids: Vec<String> = mods
        .list_dir(CUTSCENE_DIR)
        .into_iter()
        .filter_map(|name| name.strip_suffix(".json").map(str::to_string))
        .collect();
    ids.sort();
    ids.dedup();
    ids.into_iter()
        .filter_map(|id| match load_cutscene(mods, &id) {
            Ok(c) => Some(Arc::new(c)),
            Err(err) => {
                warn!("{err}");
                host.report_runtime_message(&cutscene_file(&id), None, err.to_string());
                None
            }
        })
        .collect()
}

/// Reads the cutscenes queued by id; unreadable ones are reported and dropped.
fn resolve_queued(state: &mut PlayState, mods: &ModRegistry, host: &mut ScriptHost) {
    let mut failed = Vec::new();
    for source in state.cutscenes.queued_ids_mut() {
        let CutsceneSource::Id(id) = source else {
            continue;
        };
        match load_cutscene(mods, id) {
            Ok(c) => *source = CutsceneSource::Ready(Arc::new(c)),
            Err(err) => {
                warn!("{err}");
                host.report_runtime_message(&cutscene_file(id), None, err.to_string());
                failed.push(id.clone());
            }
        }
    }
    for id in failed {
        state.cutscenes.drop_unresolved(&id);
    }
}

fn media_skip_calls(state: &PlayState) -> Vec<ApiCall> {
    let mut calls = Vec::new();
    if state.cutscene_dialogue_active {
        calls.push(ApiCall {
            func: "skip_dialogue".to_string(),
            args: Vec::new(),
        });
    }
    if state.cutscene_video_active {
        calls.push(ApiCall {
            func: "skip_video".to_string(),
            args: Vec::new(),
        });
    }
    calls
}

fn start_next(state: &mut PlayState) {
    let Some((cutscene, origin)) = state.cutscenes.take_next() else {
        return;
    };
    let holds_song = origin != CutsceneOrigin::Other;
    if holds_song {
        state.is_in_cutscene = true;
    }
    if cutscene.hide_hud.unwrap_or(holds_song) && !state.cutscenes.hid_hud {
        state.set_hud_visible(false, true);
        state.cutscenes.hid_hud = true;
    }
    state.pending_hooks.push((
        HookKind::CutsceneStart,
        ScriptEvent::new(HookKind::CutsceneStart).with_field("id", cutscene.id.clone()),
    ));
    state.cutscenes.playing = Some(CutscenePlayer::new(cutscene, origin));
}

/// Ends the cutscene playing; the countdown or the song end it held goes on once no other
/// cutscene of the same kind is queued.
fn finish(state: &mut PlayState, playlist: &mut PlayStatePlaylist, skipped: bool) {
    let Some(player) = state.cutscenes.playing.take() else {
        return;
    };
    let id = player.cutscene.id.clone();
    if skipped {
        let calls = media_skip_calls(state);
        state
            .cutscenes
            .pending_calls
            .extend(calls.into_iter().map(|c| (id.clone(), c)));
    }
    state.pending_hooks.push((
        HookKind::CutsceneEnd,
        ScriptEvent::new(HookKind::CutsceneEnd)
            .with_field("id", id)
            .with_field("skipped", skipped),
    ));
    let more_of_kind = state.cutscenes.has_queued(player.origin);
    if more_of_kind {
        return;
    }
    if state.cutscenes.hid_hud {
        state.cutscenes.hid_hud = false;
        state.set_hud_visible(true, false);
    }
    match player.origin {
        CutsceneOrigin::SongStart => {
            state.is_in_cutscene = false;
            if state.is_in_countdown && state.countdown_paused {
                state.start_countdown();
            }
        }
        CutsceneOrigin::SongEnd => {
            state.is_in_cutscene = false;
            state.end_song(playlist);
        }
        CutsceneOrigin::Other => {}
    }
}

#[allow(clippy::too_many_arguments)] // One Bevy system reading its inputs; no shared state to group.
pub fn tick_cutscene_timeline(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    controls: Res<Controls>,
    mods: Res<ModRegistry>,
    mut host: ResMut<ScriptHost>,
    mut state: ResMut<PlayState>,
    mut playlist: ResMut<PlayStatePlaylist>,
) {
    let song_id = state.chart.song_id.clone();
    let s = &mut *state;
    s.cutscenes
        .set_context(&s.current_difficulty, &s.current_variation);
    if !song_id.is_empty() && state.cutscenes.registered_song() != Some(song_id.as_str()) {
        let cutscenes = read_all_cutscenes(&mods, &mut host);
        state
            .cutscenes
            .register(&song_id, playlist.is_story_mode, cutscenes);
    }
    resolve_queued(&mut state, &mods, &mut host);

    if matches!(
        state.phase,
        PlayPhase::Loading | PlayPhase::Paused(_) | PlayPhase::GameOver | PlayPhase::Ended
    ) {
        return;
    }
    if state.phase == PlayPhase::Playing {
        let beat = state.conductor.current_beat_time;
        state.cutscenes.trigger_beats(beat);
    }

    if state.cutscenes.take_skip() {
        finish(&mut state, &mut playlist, true);
    }
    if state.cutscenes.take_restart() {
        let calls = media_skip_calls(&state);
        if let Some(player) = state.cutscenes.playing.as_mut() {
            player.restart();
            let id = player.cutscene.id.clone();
            state
                .cutscenes
                .pending_calls
                .extend(calls.into_iter().map(|c| (id.clone(), c)));
        }
    }
    if !state.cutscenes.is_playing() {
        start_next(&mut state);
    }

    let frame = CutsceneFrame {
        dt_s: f64::from(time.delta_secs()).min(0.1),
        beat_length_ms: state.conductor.beat_length_ms(),
        accept_pressed: controls.just_pressed(&keys, Action::Accept),
        dialogue_active: state.cutscene_dialogue_active,
        video_active: state.cutscene_video_active,
    };
    let Some(player) = state.cutscenes.playing.as_mut() else {
        return;
    };
    // A dialogue or video step clears this flag when it ends; the timeline still holds.
    let holds_song = player.origin != CutsceneOrigin::Other;
    let id = player.cutscene.id.clone();
    let actions = player.advance(&frame);
    let done = player.finished();
    if holds_song {
        state.is_in_cutscene = true;
    }
    for action in actions {
        match action {
            CutsceneAction::StepStarted { track, step, kind } => {
                state.pending_hooks.push((
                    HookKind::CutsceneStep,
                    ScriptEvent::new(HookKind::CutsceneStep)
                        .with_field("id", id.clone())
                        .with_field("track", track as i64)
                        .with_field("step", step as i64)
                        .with_field("type", kind),
                ));
            }
            CutsceneAction::Call(call) => state.cutscenes.pending_calls.push((id.clone(), call)),
        }
    }
    if done {
        finish(&mut state, &mut playlist, false);
        // The next queued cutscene starts on the next frame.
    }
}
