//! Freeplay preview audio: plays the selected variation's instrumental over its
//! `[previewStart, previewEnd]` window in a loop with 2 s fade-in/out, or `freeplay-random.ogg`
//! for the Random capsule, and keeps the menu conductor synced to the previewed track's BPM.

use bevy::asset::LoadState;
use bevy::prelude::*;

use crate::core::audio::LoopingAudio;
use crate::core::audio::backend::AudioSource;
use crate::core::missing_assets::report_missing;
use crate::mods::ModRegistry;
use crate::play::song::{
    resolve_chart_file, resolve_preview_range, song_asset_path_in, song_difficulty_charts,
};
use crate::utils::conductor::SongTimeChange;

use super::main_menu::{MainMenuState, MainMenuSubScreen};
use super::menu_shared::{ActiveScene, AppScene, MENU_BPM, MenuSharedState};

const FREAKY_MENU_PATH: &str = "ui/main-menu/freaky-menu/freaky-menu.ogg";
pub(crate) const FREEPLAY_RANDOM_MUSIC_PATH: &str =
    "ui/freeplay/freeplay-random/freeplay-random.ogg";
pub(crate) const FREEPLAY_RANDOM_BPM: f64 = 145.0;

pub(crate) const PREVIEW_VOLUME: f32 = 0.7;
pub(crate) const PREVIEW_FADE_IN_S: f32 = 2.0;
pub(crate) const PREVIEW_FADE_OUT_S: f32 = 2.0;
pub(crate) const PREVIEW_DELAY_S: f32 = 0.25;

/// What Freeplay wants previewed right now.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) enum PreviewRequest {
    #[default]
    None,
    /// The Random capsule (`freeplay-random.ogg`).
    Random,
    /// Instrumental of a specific song difficulty/variation.
    Song {
        song_id: String,
        difficulty: String,
        variation: String,
    },
}

struct PendingPreviewMeta {
    track_id: String,
    asset_path: String,
    raw_start: Option<f64>,
    raw_end: Option<f64>,
    bpm: f64,
    time_changes: Vec<SongTimeChange>,
}

/// Runtime state for the Freeplay audio preview.
#[derive(Resource, Default)]
pub(crate) struct FreeplayPreviewState {
    /// Currently desired target (set by the Freeplay view or derived from `MainMenuState`).
    pub(crate) desired: PreviewRequest,
    /// Target that has already been kicked off or is currently playing.
    active: PreviewRequest,
    /// Freeplay was open on the last frame: leaving it brings the menu music back.
    was_open: bool,
    /// Whether the view explicitly called `request_*` (prevents `MainMenuState` fallback from
    /// overriding e.g. the Random capsule in the V-Slice view).
    explicit_request: bool,
    /// True while a Freeplay preview (song or Random) owns `MenuSharedState`'s music entity.
    playing_preview: bool,
    /// Debounce timer before loading the next preview (`PREVIEW_DELAY_S`).
    delay_timer_s: f32,
    pending_audio: Option<Handle<AudioSource>>,
    pending_meta: Option<PendingPreviewMeta>,
    /// Duration of the currently playing sliced preview clip, in seconds.
    clip_len_s: Option<f64>,
    clip_elapsed_s: f64,
    fading_out: bool,
    /// Freeplay is leaving for the character select: nothing new starts.
    pub(crate) suspended: bool,
    /// Current target volume multiplier (e.g. DJ ducking in Phase 10).
    volume_mult: f32,
}

impl FreeplayPreviewState {
    fn effective_volume(&self) -> f32 {
        let mult = if self.volume_mult > 0.0 {
            self.volume_mult
        } else {
            1.0
        };
        (PREVIEW_VOLUME * mult).clamp(0.0, 1.0)
    }

    fn reset_pending(&mut self) {
        self.delay_timer_s = 0.0;
        self.pending_audio = None;
        self.pending_meta = None;
    }

    fn reset_playback(&mut self) {
        self.clip_len_s = None;
        self.clip_elapsed_s = 0.0;
        self.fading_out = false;
    }
}

/// Requests previewing the Random capsule music (`freeplay-random.ogg`).
pub(crate) fn request_random_preview(state: &mut FreeplayPreviewState) {
    state.explicit_request = true;
    state.desired = PreviewRequest::Random;
}

/// Requests previewing a specific song difficulty/variation's instrumental.
pub(crate) fn request_song_preview(
    state: &mut FreeplayPreviewState,
    song_id: impl Into<String>,
    difficulty: impl Into<String>,
    variation: impl Into<String>,
) {
    state.explicit_request = true;
    state.desired = PreviewRequest::Song {
        song_id: song_id.into(),
        difficulty: difficulty.into(),
        variation: variation.into(),
    };
}

/// Cancels any active or queued preview and restores `freaky-menu.ogg`.
pub(crate) fn stop_preview(
    state: &mut FreeplayPreviewState,
    commands: &mut Commands,
    mods: &ModRegistry,
    asset_server: &AssetServer,
    shared: &mut MenuSharedState,
) {
    state.desired = PreviewRequest::None;
    state.active = PreviewRequest::None;
    state.explicit_request = false;
    state.reset_pending();
    state.reset_playback();
    if state.playing_preview {
        state.playing_preview = false;
        shared.ensure_menu_music(commands, mods, asset_server, FREAKY_MENU_PATH, 0.5, false);
        shared.set_menu_bpm(MENU_BPM);
    }
}

/// Pure step logic for a looping preview clip's 2 s fade-out / fade-in cycle.
///
/// Returns `Some(target_volume)` when the menu music fade should change.
pub(crate) fn step_preview_loop_fade(
    clip_len_s: f64,
    clip_elapsed_s: &mut f64,
    fading_out: &mut bool,
    dt_s: f64,
    preview_volume: f32,
) -> Option<f32> {
    if clip_len_s <= 0.0 || dt_s <= 0.0 {
        return None;
    }
    *clip_elapsed_s += dt_s;
    let fade_out_s = f64::from(PREVIEW_FADE_OUT_S);

    if *clip_elapsed_s >= clip_len_s {
        *clip_elapsed_s %= clip_len_s;
        *fading_out = false;
        return Some(preview_volume);
    }
    if clip_len_s > fade_out_s * 2.0 && !*fading_out && *clip_elapsed_s >= clip_len_s - fade_out_s {
        *fading_out = true;
        return Some(0.0);
    }
    None
}

fn resolve_song_preview_meta(
    mods: &ModRegistry,
    song_id: &str,
    difficulty: &str,
    variation: &str,
) -> PendingPreviewMeta {
    let charts = resolve_chart_file(mods, song_id, "meta.json")
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|raw| song_difficulty_charts(song_id, &raw).ok())
        .map(|s| s.charts)
        .unwrap_or_default();
    let picked = charts
        .iter()
        .find(|c| c.chart.difficulty == difficulty && c.chart.variation == variation)
        .or_else(|| charts.iter().find(|c| c.chart.difficulty == difficulty))
        .or_else(|| charts.iter().find(|c| c.chart.variation == variation))
        .or_else(|| charts.first());

    let (inst_file, raw_start, raw_end, bpm, time_changes) = if let Some(entry) = picked {
        let c = &entry.chart;
        let inst = c
            .audio
            .instrumental
            .values()
            .next()
            .map(|spec| spec.file.clone())
            .unwrap_or_else(|| "Inst.ogg".to_string());
        let tcs: Vec<SongTimeChange> = c
            .audio
            .time_changes
            .iter()
            .map(|(t_ms, b)| SongTimeChange::new(*t_ms, *b))
            .collect();
        (inst, c.preview_start, c.preview_end, c.audio.bpm, tcs)
    } else {
        ("Inst.ogg".to_string(), None, None, MENU_BPM, Vec::new())
    };

    let rel_path = song_asset_path_in(mods, song_id, &inst_file);
    PendingPreviewMeta {
        track_id: format!("preview:{song_id}:{difficulty}:{variation}"),
        asset_path: rel_path,
        raw_start,
        raw_end,
        bpm,
        time_changes,
    }
}

fn desired_from_main_menu(menu: &MainMenuState) -> PreviewRequest {
    let Some(entry) = menu.songs.get(menu.song_idx) else {
        return PreviewRequest::None;
    };
    let wanted = menu.freeplay_diff();
    let diff = if entry.difficulties.iter().any(|d| d == wanted) {
        wanted.to_string()
    } else {
        entry
            .difficulties
            .first()
            .cloned()
            .unwrap_or_else(|| "normal".to_string())
    };
    PreviewRequest::Song {
        song_id: entry.id.clone(),
        difficulty: diff,
        variation: entry.variation.clone(),
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn tick_freeplay_preview_system(
    time: Res<Time>,
    mut commands: Commands,
    app_scene: Res<AppScene>,
    menu: Option<Res<MainMenuState>>,
    model: Option<Res<super::freeplay::FreeplayModel>>,
    mods: Option<Res<ModRegistry>>,
    asset_server: Option<Res<AssetServer>>,
    audio_sources: Option<Res<Assets<AudioSource>>>,
    mut looping_assets: Option<ResMut<Assets<LoopingAudio>>>,
    mut shared: ResMut<MenuSharedState>,
    mut state: ResMut<FreeplayPreviewState>,
) {
    let (Some(mods), Some(asset_server)) = (mods.as_deref(), asset_server.as_deref()) else {
        return;
    };

    let in_freeplay = app_scene.current == ActiveScene::MainMenu
        && menu
            .as_deref()
            .is_some_and(|m| m.sub_screen == MainMenuSubScreen::FreeplaySelect);

    let to_char_select = menu
        .as_deref()
        .is_some_and(|m| m.sub_screen == MainMenuSubScreen::CharacterSelect);
    let was_open = std::mem::replace(&mut state.was_open, in_freeplay);
    if in_freeplay && state.suspended {
        return;
    }
    state.suspended = false;
    if !in_freeplay {
        // Freeplay opened after a song has no menu music to go back to: start it even when no
        // preview played.
        let back_to_menu = was_open && app_scene.current == ActiveScene::MainMenu;
        if state.playing_preview
            || state.active != PreviewRequest::None
            || state.explicit_request
            || back_to_menu
        {
            if app_scene.current == ActiveScene::Play || to_char_select {
                // The play scene and the character select stop the music themselves; just clear
                // preview state.
                state.desired = PreviewRequest::None;
                state.active = PreviewRequest::None;
                state.explicit_request = false;
                state.playing_preview = false;
                state.reset_pending();
                state.reset_playback();
            } else {
                state.playing_preview |= back_to_menu;
                stop_preview(&mut state, &mut commands, mods, asset_server, &mut shared);
            }
        }
        return;
    }

    // The V-Slice view asks for every preview itself, once its new-rank animation is over.
    let view_asks = model.is_some_and(|m| m.view_mode == super::freeplay::FreeplayViewMode::VSlice);
    if !state.explicit_request
        && !view_asks
        && let Some(menu) = menu.as_deref()
    {
        state.desired = desired_from_main_menu(menu);
    }

    let dt = time.delta_secs().min(0.1);

    // If the selection changed, queue the new preview after a short delay.
    if state.desired != state.active {
        state.active = state.desired.clone();
        state.reset_pending();
        state.reset_playback();
        match &state.active {
            PreviewRequest::None => {
                if state.playing_preview {
                    state.playing_preview = false;
                    shared.ensure_menu_music(
                        &mut commands,
                        mods,
                        asset_server,
                        FREAKY_MENU_PATH,
                        0.5,
                        false,
                    );
                    shared.set_menu_bpm(MENU_BPM);
                }
            }
            PreviewRequest::Random | PreviewRequest::Song { .. } => {
                state.delay_timer_s = PREVIEW_DELAY_S;
            }
        }
    }

    // Wait out the debounce delay before starting to load audio.
    if state.delay_timer_s > 0.0 {
        state.delay_timer_s = (state.delay_timer_s - dt).max(0.0);
        if state.delay_timer_s <= 0.0 {
            match state.active.clone() {
                PreviewRequest::None => {}
                PreviewRequest::Random => {
                    let srv = mods
                        .resolve_asset_server_path(FREEPLAY_RANDOM_MUSIC_PATH)
                        .unwrap_or_else(|| FREEPLAY_RANDOM_MUSIC_PATH.to_string());
                    let handle: Handle<AudioSource> = asset_server.load(srv);
                    state.pending_audio = Some(handle);
                    state.pending_meta = Some(PendingPreviewMeta {
                        track_id: FREEPLAY_RANDOM_MUSIC_PATH.to_string(),
                        asset_path: FREEPLAY_RANDOM_MUSIC_PATH.to_string(),
                        raw_start: Some(0.0),
                        raw_end: Some(1.0),
                        bpm: FREEPLAY_RANDOM_BPM,
                        time_changes: Vec::new(),
                    });
                }
                PreviewRequest::Song {
                    song_id,
                    difficulty,
                    variation,
                } => {
                    let meta = resolve_song_preview_meta(mods, &song_id, &difficulty, &variation);
                    let srv = mods
                        .resolve_asset_server_path(&meta.asset_path)
                        .unwrap_or_else(|| meta.asset_path.clone());
                    let handle: Handle<AudioSource> = asset_server.load(srv);
                    state.pending_audio = Some(handle);
                    state.pending_meta = Some(meta);
                }
            }
        }
        return;
    }

    // Check if a pending preview audio file finished loading.
    if let (Some(handle), Some(audio_sources), Some(looping_assets)) = (
        state.pending_audio.clone(),
        audio_sources.as_deref(),
        looping_assets.as_deref_mut(),
    ) {
        match asset_server.get_load_state(&handle) {
            Some(LoadState::Loaded) => {
                if let (Some(src), Some(meta)) =
                    (audio_sources.get(&handle), state.pending_meta.take())
                {
                    let duration_ms = LoopingAudio::source_duration_ms(src).unwrap_or(0.0);
                    let is_random = matches!(state.active, PreviewRequest::Random);
                    let (start_frac, end_frac) = if is_random {
                        (0.0, 1.0)
                    } else {
                        resolve_preview_range(meta.raw_start, meta.raw_end, duration_ms)
                    };
                    match LoopingAudio::from_audio_source_range(src.clone(), start_frac, end_frac) {
                        Ok(looping) => {
                            let target_vol = state.effective_volume();
                            shared.play_menu_music_asset(
                                &mut commands,
                                looping_assets,
                                looping,
                                &meta.track_id,
                                PREVIEW_FADE_IN_S,
                                target_vol,
                            );
                            if !meta.time_changes.is_empty() {
                                shared.set_menu_time_changes(meta.time_changes);
                            } else {
                                shared.set_menu_bpm(meta.bpm);
                            }
                            state.playing_preview = true;
                            state.clip_elapsed_s = 0.0;
                            state.fading_out = false;
                            state.clip_len_s = if !is_random && duration_ms > 0.0 {
                                Some((duration_ms * (end_frac - start_frac)) / 1000.0)
                            } else {
                                None
                            };
                        }
                        Err(err) => {
                            report_missing(
                                meta.asset_path,
                                format!("invalid preview audio: {err}"),
                            );
                        }
                    }
                }
                state.pending_audio = None;
            }
            Some(LoadState::Failed(_)) => {
                if let Some(meta) = state.pending_meta.take() {
                    report_missing(meta.asset_path, "failed to load preview audio");
                }
                state.pending_audio = None;
            }
            _ => {}
        }
    }

    // Drive the 2 s fade-out / fade-in loop envelope on sliced song previews.
    if state.playing_preview
        && let Some(clip_len_s) = state.clip_len_s
    {
        let preview_vol = state.effective_volume();
        let st = &mut *state;
        if let Some(target) = step_preview_loop_fade(
            clip_len_s,
            &mut st.clip_elapsed_s,
            &mut st.fading_out,
            f64::from(dt),
            preview_vol,
        ) {
            let dur = if target <= 0.0 {
                PREVIEW_FADE_OUT_S
            } else {
                PREVIEW_FADE_IN_S
            };
            shared.fade_menu_music(target, dur);
        }
    }
}
