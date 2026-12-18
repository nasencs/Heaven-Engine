use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::Instant;

use bevy::prelude::*;

use crate::ui::{LoadingScreenConfig, LoadingScreenState};
use crate::utils::constants::{SCREEN_HEIGHT, SCREEN_WIDTH};
use crate::utils::mem_report::{LastLoadTiming, LoadTimeline, format_load_timing};

use super::super::characters::{
    CharacterRole, CharactersResource, LoadedCharacter, load_single_character, spawn_characters,
};
use super::super::hud::countdown::load_countdown_assets;
use super::super::hud::healthbar::spawn_health_bar;
use super::super::hud::popups::{load_popup_assets, spawn_popup_pool};
use super::super::notes::effects::spawn_effect_pools;
use super::super::notes::render::{
    StrumlineSkins, load_noteskin_assets, spawn_strumline_and_pools,
};
use super::super::notes::skin::NoteStyle;
use super::super::playlist::PlayStatePlaylist;
use super::super::preload::PlayPreloadTracker;
use super::super::scene::PlayState;
use super::super::stage::schema::{StageCharacterSlot, StagePropData};
use super::super::stage::{StageResource, begin_stage_load, resolve_stage_prop, spawn_stage_props};
use super::hud_audio::prewarm_sfx_handles;
use super::script_commands::apply_ecs_script_commands;
use super::setup::{load_and_init_scripts, seed_stage_and_chars_into_state};
use super::{AudioTickParams, ScriptHudAndTextParams, ScriptTickParams};

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) enum PlayLoadStep {
    #[default]
    Idle,
    /// Wait for the loading screen UI assets (`mic-stand.png` + character) to appear first.
    WaitLoadingUi,
    HudAndNoteskin,
    WaitHudAndNoteskin,
    StageBegin,
    StageNextProp,
    WaitStageProp,
    CharactersBegin,
    CharacterNext,
    WaitCharacter,
    Audio,
    Scripts,
    WaitAll,
    /// Brief hold at 100% so the progress bar finishes sliding before starting the countdown.
    HoldComplete(f32),
}

impl PlayLoadStep {
    fn timing_label(self) -> Option<&'static str> {
        match self {
            Self::Idle => None,
            Self::WaitLoadingUi => Some("WaitLoadingUi"),
            Self::HudAndNoteskin | Self::WaitHudAndNoteskin => Some("HudAndNoteskin"),
            Self::StageBegin | Self::StageNextProp | Self::WaitStageProp => Some("Stage"),
            Self::CharactersBegin | Self::CharacterNext | Self::WaitCharacter => Some("Characters"),
            Self::Audio => Some("Audio"),
            Self::Scripts => Some("Scripts"),
            Self::WaitAll => Some("WaitAll"),
            Self::HoldComplete(_) => Some("HoldComplete"),
        }
    }
}

/// Phased loader for `PlayScene` that staggers heavy asset decoding across frames
/// behind the global black loading screen to avoid memory spikes.
#[derive(Resource, Default)]
pub(crate) struct PlayLoadPipeline {
    pub(crate) step: PlayLoadStep,
    show_loading_screen: bool,
    loaded_stage: Option<StageResource>,
    pending_props: VecDeque<StagePropData>,
    total_props: usize,
    pending_chars: VecDeque<(String, CharacterRole, StageCharacterSlot)>,
    loaded_chars: Vec<LoadedCharacter>,
    total_chars: usize,
    stage_script_source: Option<(String, PathBuf)>,
    char_script_sources: Vec<(String, PathBuf)>,
    timing: LoadTimeline,
    /// Seconds the loading screen has stayed past its hold for shader pipelines.
    pipeline_wait_s: f32,
}

/// Longest the loading screen waits for shader pipelines after its hold.
const MAX_PIPELINE_WAIT_S: f32 = 3.0;

impl PlayLoadPipeline {
    pub(crate) fn clear(&mut self) {
        self.step = PlayLoadStep::Idle;
        self.loaded_stage = None;
        self.pending_props.clear();
        self.total_props = 0;
        self.pending_chars.clear();
        self.loaded_chars.clear();
        self.total_chars = 0;
        self.stage_script_source = None;
        self.char_script_sources.clear();
        self.timing.reset();
        self.pipeline_wait_s = 0.0;
    }

    fn reset_for_load(&mut self, show_loading_screen: bool) {
        self.clear();
        self.show_loading_screen = show_loading_screen;
        self.step = if show_loading_screen {
            PlayLoadStep::WaitLoadingUi
        } else {
            PlayLoadStep::HudAndNoteskin
        };
        let _ = self
            .timing
            .observe(self.step.timing_label(), Instant::now());
    }
}

pub(crate) fn begin_play_scene_load(
    state: &mut PlayState,
    preload: Option<&mut PlayPreloadTracker>,
    loading_screen: &mut LoadingScreenState,
    pipeline: &mut PlayLoadPipeline,
    show_loading_screen: bool,
) {
    if let Some(tr) = preload {
        tr.clear();
    }
    state.enter_loading_phase();
    if state.critical_failure {
        pipeline.clear();
        loading_screen.hide();
        return;
    }
    if show_loading_screen {
        loading_screen.show(LoadingScreenConfig::default());
    } else {
        loading_screen.hide();
    }
    pipeline.reset_for_load(show_loading_screen);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn step_play_load_pipeline(
    dt: f32,
    commands: &mut Commands,
    state: &mut PlayState,
    playlist: &mut PlayStatePlaylist,
    audio_res: &mut AudioTickParams,
    scripts: &mut ScriptTickParams,
    hud_texts: &mut ScriptHudAndTextParams,
    loading_screen: &mut LoadingScreenState,
    pipeline: &mut PlayLoadPipeline,
) {
    let prev_label = pipeline.step.timing_label();
    match pipeline.step {
        PlayLoadStep::Idle => {}
        PlayLoadStep::WaitLoadingUi => {
            if loading_screen.is_ui_ready() {
                pipeline.step = PlayLoadStep::HudAndNoteskin;
            }
        }
        PlayLoadStep::HudAndNoteskin => {
            hud_texts.preloaded_icons.0.clear();
            load_hud_and_noteskin_step(commands, state, audio_res, scripts);
            pipeline.step = PlayLoadStep::WaitHudAndNoteskin;
        }
        PlayLoadStep::WaitHudAndNoteskin => {
            if step_assets_ready(scripts, loading_screen, 0.0, 0.15) {
                pipeline.step = if state.is_minimal_mode {
                    PlayLoadStep::Audio
                } else {
                    PlayLoadStep::StageBegin
                };
            }
        }
        PlayLoadStep::StageBegin => {
            begin_stage_step(state, scripts, pipeline);
        }
        PlayLoadStep::StageNextProp => {
            load_next_stage_prop_step(commands, scripts, pipeline);
        }
        PlayLoadStep::WaitStageProp => {
            let frac = stage_progress_fraction(pipeline);
            if step_assets_ready(scripts, loading_screen, frac.0, frac.1) {
                pipeline.step = PlayLoadStep::StageNextProp;
            }
        }
        PlayLoadStep::CharactersBegin => {
            begin_characters_step(state, pipeline);
        }
        PlayLoadStep::CharacterNext => {
            load_next_character_step(commands, state, scripts, hud_texts, pipeline);
        }
        PlayLoadStep::WaitCharacter => {
            let frac = character_progress_fraction(pipeline);
            if step_assets_ready(scripts, loading_screen, frac.0, frac.1) {
                pipeline.step = PlayLoadStep::CharacterNext;
            }
        }
        PlayLoadStep::Audio => {
            load_audio_step(commands, state, audio_res, scripts);
            pipeline.step = PlayLoadStep::Scripts;
        }
        PlayLoadStep::Scripts => {
            load_scripts_step(
                commands, state, playlist, audio_res, scripts, hud_texts, pipeline,
            );
            pipeline.step = PlayLoadStep::WaitAll;
        }
        PlayLoadStep::WaitAll => {
            finish_or_poll_all(
                commands,
                state,
                playlist,
                audio_res,
                scripts,
                hud_texts,
                loading_screen,
                pipeline,
            );
        }
        PlayLoadStep::HoldComplete(remaining) => {
            // Shaders apply under the loading screen, and it stays until their pipelines
            // compiled (render frames counted and none waiting), so sprites do not pop in.
            state.shader_warmup = true;
            let next = remaining - dt.min(0.1);
            if next > 0.0 {
                pipeline.step = PlayLoadStep::HoldComplete(next);
            } else {
                let (_, waiting) = crate::utils::pipeline_report::pipeline_warmup_status();
                pipeline.pipeline_wait_s += dt.min(0.1);
                let timed_out = pipeline.pipeline_wait_s >= MAX_PIPELINE_WAIT_S;
                if waiting > 0 && !timed_out {
                    pipeline.step = PlayLoadStep::HoldComplete(0.0);
                } else {
                    if timed_out {
                        warn!(
                            "[LoadPipeline] {waiting} render pipeline(s) still compiling after \
                             {MAX_PIPELINE_WAIT_S} s; starting anyway"
                        );
                    }
                    debug!(
                        "[LoadPipeline] song={} pipelines settled after {:.0} ms past the hold",
                        state.chart.song_id,
                        pipeline.pipeline_wait_s * 1000.0
                    );
                    pipeline.step = PlayLoadStep::Idle;
                    state.shader_warmup = false;
                    loading_screen.hide();
                    state.start_countdown();
                    audio_res.sync.was_countdown = true;
                    audio_res.sync.was_paused = false;
                }
            }
        }
    }

    let next_label = pipeline.step.timing_label();
    if next_label != prev_label {
        let now = Instant::now();
        if let Some(finished) = pipeline.timing.observe(next_label, now) {
            if let Some((label, dur)) = finished.steps.last() {
                debug!(
                    "[LoadPipeline] song={} step={} elapsed_ms={:.1}",
                    state.chart.song_id,
                    label,
                    dur.as_secs_f64() * 1000.0
                );
            }
            debug!(
                "[LoadPipeline] song={} {}",
                state.chart.song_id,
                format_load_timing(&finished)
            );
            commands.insert_resource(LastLoadTiming {
                song_id: state.chart.song_id.clone(),
                timing: Some(finished),
            });
        } else if let Some((label, dur)) = pipeline.timing.last_step() {
            debug!(
                "[LoadPipeline] song={} step={} elapsed_ms={:.1}",
                state.chart.song_id,
                label,
                dur.as_secs_f64() * 1000.0
            );
        }
    }
}

fn step_assets_ready(
    scripts: &mut ScriptTickParams,
    loading_screen: &mut LoadingScreenState,
    min_frac: f32,
    max_frac: f32,
) -> bool {
    let Some(tr) = scripts.preload.as_deref_mut() else {
        loading_screen.set_progress(max_frac);
        return true;
    };
    let progress = tr.poll(&scripts.asset_server, false);
    let local = if progress.total_assets == 0 {
        1.0
    } else {
        (progress.loaded_assets as f32 / progress.total_assets as f32).clamp(0.0, 1.0)
    };
    loading_screen.set_progress(min_frac + (max_frac - min_frac) * local);
    progress.loaded_assets >= progress.total_assets
}

fn stage_progress_fraction(pipeline: &PlayLoadPipeline) -> (f32, f32) {
    if pipeline.total_props == 0 {
        return (0.15, 0.40);
    }
    let done = pipeline
        .total_props
        .saturating_sub(pipeline.pending_props.len());
    let span = 0.25 / pipeline.total_props as f32;
    let start = 0.15 + span * done.saturating_sub(1) as f32;
    let end = 0.15 + span * done as f32;
    (start, end)
}

fn character_progress_fraction(pipeline: &PlayLoadPipeline) -> (f32, f32) {
    if pipeline.total_chars == 0 {
        return (0.40, 0.70);
    }
    let done = pipeline
        .total_chars
        .saturating_sub(pipeline.pending_chars.len());
    let span = 0.30 / pipeline.total_chars as f32;
    let start = 0.40 + span * done.saturating_sub(1) as f32;
    let end = 0.40 + span * done as f32;
    (start, end)
}

fn load_hud_and_noteskin_step(
    commands: &mut Commands,
    state: &mut PlayState,
    audio_res: &mut AudioTickParams,
    scripts: &mut ScriptTickParams,
) {
    let style = &state.player_strumline.note_style;
    audio_res.sfx.miss_sounds = style
        .miss_sound_assets_in(&scripts.mods)
        .into_iter()
        .map(|rel| scripts.asset_server.load(rel))
        .collect();
    audio_res.sfx.miss_volume = style.miss_volume;
    audio_res.sfx.miss_cursor = 0;
    if let Some(tr) = scripts.preload.as_deref_mut() {
        tr.register_sfx(&audio_res.sfx.miss_sounds);
    }

    let countdown_assets = load_countdown_assets(&scripts.mods, style, &scripts.asset_server);
    if let Some(tr) = scripts.preload.as_deref_mut() {
        tr.register_countdown(&countdown_assets);
    }
    commands.insert_resource(countdown_assets);

    // A script may already have picked other popup graphics (`set_popup_skin`).
    let popup_style = state
        .popup_skin
        .as_deref()
        .and_then(|id| NoteStyle::load_in(&scripts.mods, id).ok());
    let popup_assets = load_popup_assets(
        &scripts.mods,
        popup_style.as_ref().unwrap_or(style),
        &scripts.asset_server,
    );
    if let Some(tr) = scripts.preload.as_deref_mut() {
        tr.register_popups(&popup_assets);
    }
    spawn_popup_pool(commands, &popup_assets);
    commands.insert_resource(popup_assets);

    let player_assets = load_noteskin_assets(
        &scripts.mods,
        &state.player_strumline.note_style,
        &scripts.asset_server,
        &mut scripts.layouts,
    );
    // Both strumlines use the chart's noteskin unless a script already changed one of them.
    let opponent_assets =
        if state.opponent_strumline.note_style.id == state.player_strumline.note_style.id {
            None
        } else {
            Some(load_noteskin_assets(
                &scripts.mods,
                &state.opponent_strumline.note_style,
                &scripts.asset_server,
                &mut scripts.layouts,
            ))
        };
    let skins = match (player_assets, opponent_assets) {
        (Ok(player), None) => Ok(StrumlineSkins::uniform(player)),
        (Ok(player), Some(Ok(opponent))) => Ok(StrumlineSkins { player, opponent }),
        (Err(err), _) | (_, Some(Err(err))) => Err(err),
    };
    match skins {
        Ok(skins) => {
            if let Some(tr) = scripts.preload.as_deref_mut() {
                tr.register_noteskin(&skins.player);
                tr.register_noteskin(&skins.opponent);
            }
            spawn_strumline_and_pools(commands, state, &skins);
            spawn_effect_pools(commands, &skins);
            commands.insert_resource(skins);
        }
        Err(err) => {
            state.status_message = format!("Noteskin error: {err}");
        }
    }
}

fn begin_stage_step(
    state: &mut PlayState,
    scripts: &ScriptTickParams,
    pipeline: &mut PlayLoadPipeline,
) {
    let stage_id = state.chart.stage_id.clone();
    match begin_stage_load(&scripts.mods, &stage_id) {
        Ok((stage, ordered_props)) => {
            state.camera.stage_zoom = f64::from(stage.camera_zoom);
            if state.camera.follow_point == [0.0, 0.0] {
                state.camera.follow_point = [
                    f64::from(SCREEN_WIDTH) * 0.5,
                    f64::from(SCREEN_HEIGHT) * 0.5,
                ];
            }
            state.reset_camera(true, true, true);
            if stage.scripts {
                pipeline.stage_script_source =
                    Some((stage.stage_id.clone(), stage.json_path.clone()));
            }
            pipeline.total_props = ordered_props.len();
            pipeline.pending_props = ordered_props.into();
            pipeline.loaded_stage = Some(stage);
            pipeline.step = PlayLoadStep::StageNextProp;
        }
        Err(err) => {
            state.status_message = format!("Stage error: {err}");
            pipeline.loaded_stage = None;
            pipeline.pending_props.clear();
            pipeline.step = PlayLoadStep::CharactersBegin;
        }
    }
}

fn load_next_stage_prop_step(
    commands: &mut Commands,
    scripts: &mut ScriptTickParams,
    pipeline: &mut PlayLoadPipeline,
) {
    let Some(prop_data) = pipeline.pending_props.pop_front() else {
        if let Some(ref stage) = pipeline.loaded_stage {
            spawn_stage_props(commands, stage);
        }
        pipeline.step = PlayLoadStep::CharactersBegin;
        return;
    };

    if let Some(ref mut stage) = pipeline.loaded_stage
        && let Some(resolved) = resolve_stage_prop(
            &scripts.mods,
            &stage.stage_id,
            prop_data,
            &scripts.asset_server,
            &mut scripts.layouts,
            &mut scripts.images,
        )
    {
        if let Some(tr) = scripts.preload.as_deref_mut() {
            tr.register_stage_prop(&resolved);
        }
        stage.props.push(resolved);
    }
    pipeline.step = PlayLoadStep::WaitStageProp;
}

fn begin_characters_step(state: &PlayState, pipeline: &mut PlayLoadPipeline) {
    let slots = pipeline.loaded_stage.as_ref().map(|s| &s.characters);
    let meta = &state.chart.characters;

    let groups = [
        (
            &meta.spectator,
            CharacterRole::Spectator,
            slots
                .map(|s| s.spectator.clone())
                .unwrap_or_else(StageCharacterSlot::default_for_spectator),
        ),
        (
            &meta.opponents,
            CharacterRole::Opponent,
            slots
                .map(|s| s.opponent.clone())
                .unwrap_or_else(StageCharacterSlot::default_for_opponent),
        ),
        (
            &meta.players,
            CharacterRole::Player,
            slots
                .map(|s| s.player.clone())
                .unwrap_or_else(StageCharacterSlot::default_for_player),
        ),
    ];

    pipeline.pending_chars.clear();
    pipeline.loaded_chars.clear();
    for (ids, role, slot) in groups {
        for char_id in ids {
            pipeline
                .pending_chars
                .push_back((char_id.clone(), role, slot.clone()));
        }
    }
    pipeline.total_chars = pipeline.pending_chars.len();
    pipeline.step = PlayLoadStep::CharacterNext;
}

fn preload_scene_health_icons(
    mods: &crate::mods::ModRegistry,
    chars: &CharactersResource,
    song_events: &[crate::play::types::SongEventData],
    asset_server: &AssetServer,
    preload: Option<&mut PlayPreloadTracker>,
    store: &mut super::super::hud::health_icon::PreloadedHealthIcons,
) {
    let mut seen = std::collections::HashSet::new();
    let mut push_char_id = |char_id: &str| {
        let (icon_id, handle) =
            super::super::hud::health_icon::preload_icon_texture(mods, char_id, asset_server);
        if seen.insert(icon_id) {
            store.0.push(handle);
        }
    };

    for ch in &chars.characters {
        if matches!(ch.role, CharacterRole::Player | CharacterRole::Opponent) {
            let id = ch
                .data
                .health_icon
                .as_ref()
                .and_then(|h| h.id.as_deref())
                .unwrap_or(&ch.id);
            push_char_id(id);
        }
    }
    for ev in song_events {
        if ev.kind.eq_ignore_ascii_case("SetHealthIcon")
            && let Some(char_id) = ev
                .raw_value
                .get("id")
                .or_else(|| ev.raw_value.get("charId"))
                .or_else(|| ev.raw_value.get("icon"))
                .and_then(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
        {
            push_char_id(char_id);
        }
    }
    if let Some(tr) = preload {
        for handle in &store.0 {
            tr.register_handle(handle.clone());
        }
    }
}

fn load_next_character_step(
    commands: &mut Commands,
    state: &mut PlayState,
    scripts: &mut ScriptTickParams,
    hud_texts: &mut ScriptHudAndTextParams,
    pipeline: &mut PlayLoadPipeline,
) {
    let Some((char_id, role, slot)) = pipeline.pending_chars.pop_front() else {
        let chars = CharactersResource {
            characters: std::mem::take(&mut pipeline.loaded_chars),
        };
        seed_stage_and_chars_into_state(state, pipeline.loaded_stage.as_ref(), &chars);
        if let Some(pt) = state.camera.focus_points[1]
            .or(state.camera.focus_points[2])
            .or(state.camera.focus_points[0])
        {
            state.camera.follow_point = pt;
            state.camera.follow_target = Some(pt);
        }
        let initial_events: Vec<_> = state
            .song_events
            .iter()
            .filter(|ev| ev.time_ms <= 0.0)
            .cloned()
            .collect();
        for ev in &initial_events {
            state.apply_due_song_event(ev);
        }
        if let Some(target) = state.camera.follow_target {
            state.camera.follow_point = target;
        }
        spawn_characters(commands, &chars);
        spawn_health_bar(
            &scripts.mods,
            commands,
            Some(&chars),
            &state.player_strumline.note_style,
            &scripts.asset_server,
            &mut scripts.layouts,
        );
        preload_scene_health_icons(
            &scripts.mods,
            &chars,
            &state.song_events,
            &scripts.asset_server,
            scripts.preload.as_deref_mut(),
            &mut hud_texts.preloaded_icons,
        );
        commands.insert_resource(chars);
        if let Some(stage) = pipeline.loaded_stage.take() {
            commands.insert_resource(stage);
        }
        pipeline.step = PlayLoadStep::Audio;
        return;
    };

    if let Ok(loaded) = load_single_character(
        &scripts.mods,
        &char_id,
        role,
        slot,
        &scripts.asset_server,
        &mut scripts.layouts,
        &mut scripts.images,
    ) {
        if loaded.data.script {
            pipeline
                .char_script_sources
                .push((loaded.id.clone(), loaded.json_path.clone()));
        }
        if let Some(tr) = scripts.preload.as_deref_mut() {
            tr.register_character(&loaded);
        }
        pipeline.loaded_chars.push(loaded);
    }
    pipeline.step = PlayLoadStep::WaitCharacter;
}

fn load_audio_step(
    commands: &mut Commands,
    state: &PlayState,
    audio_res: &mut AudioTickParams,
    scripts: &mut ScriptTickParams,
) {
    audio_res.audio.load_for_chart_with_mods(
        &scripts.mods,
        commands,
        &scripts.asset_server,
        &state.chart,
        state.playback_rate,
    );
    if let Some(tr) = scripts.preload.as_deref_mut() {
        tr.register_song_audio(&audio_res.audio);
    }
}

fn load_scripts_step(
    commands: &mut Commands,
    state: &mut PlayState,
    playlist: &mut PlayStatePlaylist,
    audio_res: &mut AudioTickParams,
    scripts: &mut ScriptTickParams,
    hud_texts: &mut ScriptHudAndTextParams,
    pipeline: &PlayLoadPipeline,
) {
    let cmds = load_and_init_scripts(
        &scripts.mods,
        &mut scripts.mod_store,
        &mut scripts.script_host,
        state,
        playlist,
        pipeline.stage_script_source.as_ref(),
        &pipeline.char_script_sources,
    );
    scripts.pending_ecs.0.extend(cmds);
    flush_pending_script_cmds(commands, state, playlist, audio_res, scripts, hud_texts);
}

fn flush_pending_script_cmds(
    commands: &mut Commands,
    state: &mut PlayState,
    playlist: &mut PlayStatePlaylist,
    audio_res: &mut AudioTickParams,
    scripts: &mut ScriptTickParams,
    hud_texts: &mut ScriptHudAndTextParams,
) {
    if !scripts.pending_ecs.0.is_empty() {
        let init_cmds: Vec<_> = std::mem::take(&mut scripts.pending_ecs.0);
        apply_ecs_script_commands(
            commands, state, playlist, audio_res, scripts, hud_texts, &init_cmds,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn finish_or_poll_all(
    commands: &mut Commands,
    state: &mut PlayState,
    playlist: &mut PlayStatePlaylist,
    audio_res: &mut AudioTickParams,
    scripts: &mut ScriptTickParams,
    hud_texts: &mut ScriptHudAndTextParams,
    loading_screen: &mut LoadingScreenState,
    pipeline: &mut PlayLoadPipeline,
) {
    flush_pending_script_cmds(commands, state, playlist, audio_res, scripts, hud_texts);
    prewarm_sfx_handles(
        &audio_res.sfx.miss_sounds,
        &audio_res.audio_sources,
        &mut audio_res.pcm_sfx,
        &mut audio_res.sfx_cache,
    );
    prewarm_sfx_handles(
        &audio_res.sfx.preloaded_sounds,
        &audio_res.audio_sources,
        &mut audio_res.pcm_sfx,
        &mut audio_res.sfx_cache,
    );

    let Some(ref mut preload) = scripts.preload else {
        return;
    };
    let progress = preload.poll(&scripts.asset_server, audio_res.audio.is_ready());
    loading_screen.set_progress(0.7 + 0.3 * progress.fraction());
    state.status_message = format!(
        "Loading... {:.0}% ({}/{})",
        progress.fraction() * 100.0,
        progress.loaded_assets,
        progress.total_assets,
    );
    if progress.is_complete() {
        preload.clear();
        crate::ui::menu_shared::trim_process_heap();
        if pipeline.show_loading_screen {
            loading_screen.set_progress(1.0);
            pipeline.step = PlayLoadStep::HoldComplete(0.35);
        } else {
            pipeline.step = PlayLoadStep::Idle;
            state.start_countdown();
            audio_res.sync.was_countdown = true;
            audio_res.sync.was_paused = false;
        }
    }
}
