use crate::core::audio::backend::prelude::*;
pub(crate) mod audio_fx;
mod capture;
mod hud_audio;
#[cfg(test)]
pub(crate) use hud_audio::botplay_text_layout;
mod input;
mod load_failure;
mod load_pipeline;
mod reload;
pub(crate) mod save_results;
pub(crate) mod script_commands;
pub(crate) mod setup;
mod tick;
pub(crate) mod transition_freeze;

use capture::{ParityCaptureState, drive_parity_capture};
use hud_audio::{sync_abot_visualizer_audio, sync_hud_text};
use input::handle_play_input;
use setup::setup_play_scene;
use tick::tick_play_state;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use crate::audio::{HeavenAudioPlugin, PcmSfxAudio, PcmSfxCache, SongAudioPlayer, SyncedSongAudio};
use crate::cli::LaunchFlags;
use crate::input::{Controls, CursorState, PreciseInputManager};
use crate::mods::{ModRegistry, ModStore};
use crate::scripting::{ScriptCommand, ScriptHost};
use crate::ui::script_errors::{
    ScriptErrorOverlay, spawn_script_error_overlay, update_script_error_overlay,
};

use super::camera::hud::sync_hud_camera;
use super::characters::{
    CharacterActor, CharacterRole, CharacterSyncState, apply_composite_affine_transforms,
    sync_character_rt_cameras, sync_characters,
};
use super::hot_reload::{HotReloadState, hot_reload_assets_system};
use super::hud::countdown::sync_countdown;
use super::hud::healthbar::sync_health_bar;
use super::hud::popups::sync_popups;
use super::hud::subtitles::{SubtitleConfig, sync_subtitles};
use super::notes::NoteStyle;
use super::notes::effects::sync_note_effects;
use super::notes::render::sync_arrow_visuals;
use super::pausesunscene::PauseSubScenePlugin;
use super::playlist::PlayStatePlaylist;
use super::preload::PlayPreloadTracker;
use super::scene::PlayState;
use super::song::{SongSelection, load_song_chart_in};
use super::stage::{StagePropVisual, StageSyncState, sync_script_texts, sync_stage_props};
use super::types::{PlayStateParams, SongChart};

#[derive(Default)]
pub struct PlayPlugin {
    pub flags: LaunchFlags,
    pub preferences: crate::core::preferences::UserPreferences,
}

impl PlayPlugin {
    #[allow(dead_code)]
    pub fn with_flags(flags: LaunchFlags) -> Self {
        Self {
            flags,
            preferences: crate::core::preferences::UserPreferences::in_memory(),
        }
    }

    pub fn with_flags_and_preferences(
        flags: LaunchFlags,
        preferences: crate::core::preferences::UserPreferences,
    ) -> Self {
        Self { flags, preferences }
    }
}

#[derive(Component)]
pub(super) struct HudTextVisual;

#[derive(Component)]
pub(super) struct BotplayHudVisual;

#[derive(Resource, Default)]
pub(super) struct AudioSyncState {
    pub(super) was_countdown: bool,
    was_paused: bool,
}

#[derive(Resource, Default)]
pub(crate) struct PlaySfxAssets {
    pub(crate) miss_sounds: Vec<Handle<AudioSource>>,
    pub(crate) preloaded_sounds: Vec<Handle<AudioSource>>,
    pub(crate) miss_volume: f32,
    pub(crate) miss_cursor: usize,
}

#[derive(Resource, Default)]
pub(crate) struct PendingEcsScriptCommands(pub(crate) Vec<ScriptCommand>);

#[derive(SystemParam)]
pub(super) struct AudioTickParams<'w, 's> {
    pub(super) audio: ResMut<'w, SongAudioPlayer>,
    pub(super) sync: ResMut<'w, AudioSyncState>,
    pub(super) sfx: ResMut<'w, PlaySfxAssets>,
    pub(super) sinks: Query<'w, 's, &'static mut AudioSink>,
    pub(super) audio_sources: Res<'w, Assets<AudioSource>>,
    pub(super) synced_songs: ResMut<'w, Assets<SyncedSongAudio>>,
    pub(super) pcm_sfx: ResMut<'w, Assets<PcmSfxAudio>>,
    pub(super) sfx_cache: ResMut<'w, PcmSfxCache>,
    pub(super) output: Option<Res<'w, crate::core::audio::backend::AudioOutput>>,
    pub(super) fx: ResMut<'w, audio_fx::ScriptAudioFx>,
}

#[derive(Resource, Default)]
pub(crate) struct PendingSongReload {
    pub(crate) request: Option<(String, Option<String>, Option<String>)>,
    /// Alternate instrumental of the requested song; `None` keeps the current one for the same
    /// song (and the chart's own for another).
    pub(crate) instrumental: Option<String>,
    pub(crate) silent_transition: bool,
}

#[derive(Resource, Default)]
pub(crate) struct PendingSongSeek(pub(crate) Option<f64>);

#[derive(SystemParam)]
pub(super) struct ScriptTickParams<'w, 's> {
    pub(super) asset_server: Res<'w, AssetServer>,
    pub(super) images: ResMut<'w, Assets<Image>>,
    pub(super) layouts: ResMut<'w, Assets<TextureAtlasLayout>>,
    pub(super) mods: Res<'w, ModRegistry>,
    pub(super) mod_store: ResMut<'w, ModStore>,
    pub(super) script_host: ResMut<'w, ScriptHost>,
    pub(super) pending_ecs: ResMut<'w, PendingEcsScriptCommands>,
    pub(super) pending_shaders: ResMut<'w, super::shaders::systems::PendingShaderCommands>,
    pub(super) preload: Option<ResMut<'w, PlayPreloadTracker>>,
    pub(super) discord_rpc: Option<ResMut<'w, crate::core::discord_rpc::DiscordRpcState>>,
    pub(super) char_cache: ResMut<'w, super::characters::CharacterPreloadCache>,
    pub(super) noteskin_cache: ResMut<'w, super::notes::NoteskinPreloadCache>,
    pub(super) actors: Query<'w, 's, (Entity, &'static mut CharacterActor)>,
    pub(super) props: script_commands::PropsQuery<'w, 's>,
    pub(super) sparrows: Query<'w, 's, &'static script_commands::ScriptSparrowData>,
}

#[derive(SystemParam)]
pub(super) struct ScriptHudAndTextParams<'w, 's> {
    pub(super) texts: script_commands::TextsQuery<'w, 's>,
    pub(super) tagged_sounds: Query<'w, 's, (Entity, &'static mut hud_audio::TaggedScriptSound)>,
    pub(super) bar_fills: Query<
        'w,
        's,
        (
            &'static mut super::hud::healthbar::HealthBarFillVisual,
            &'static mut Sprite,
        ),
        (
            Without<StagePropVisual>,
            Without<super::hud::health_icon::HealthIcon>,
        ),
    >,
    pub(super) icons: Query<
        'w,
        's,
        (
            &'static mut super::hud::health_icon::HealthIcon,
            &'static mut crate::animations::AnimationController,
            &'static mut Sprite,
        ),
        (
            Without<StagePropVisual>,
            Without<super::hud::healthbar::HealthBarFillVisual>,
        ),
    >,
    pub(super) pending_reload: ResMut<'w, PendingSongReload>,
    pub(super) pending_seek: ResMut<'w, PendingSongSeek>,
    pub(super) preloaded_icons: ResMut<'w, super::hud::health_icon::PreloadedHealthIcons>,
    pub(super) dialogue: ResMut<'w, super::cutscene::DialogueRuntime>,
    pub(super) video: ResMut<'w, super::cutscene::VideoCutsceneState>,
}

impl Plugin for PlayPlugin {
    fn build(&self, app: &mut App) {
        let mods = ModRegistry::from_default_dirs();
        let mod_store = ModStore::with_root(&mods.mods_dir);
        let script_host =
            ScriptHost::with_registry_and_preferences(mods.clone(), self.preferences.clone());
        let pref_snap = self.preferences.snapshot();

        let mut selection = SongSelection::default();
        if let Some(song) = &self.flags.song_id {
            selection.song_id.clone_from(song);
        }
        if let Some(diff) = &self.flags.difficulty {
            selection.difficulty.clone_from(diff);
        }
        if let Some(var) = &self.flags.variation {
            selection.variation.clone_from(var);
        }
        let (chart, note_style, load_error) = if self.flags.has_play_flags() {
            match load_song_chart_in(
                &mods,
                &selection.song_id,
                &selection.difficulty,
                &selection.variation,
            ) {
                Ok(chart) => {
                    let style = NoteStyle::load_in(&mods, &chart.skins.hud).unwrap_or_default();
                    (chart, style, None)
                }
                Err(err) => (SongChart::default(), NoteStyle::default(), Some(err)),
            }
        } else {
            (SongChart::default(), NoteStyle::default(), None)
        };

        let mut state = PlayState::new(PlayStateParams {
            chart,
            note_style,
            practice_mode: self.flags.practice_mode,
            bot_play_mode: self.flags.bot_play_mode,
            minimal_mode: self.flags.minimal_mode,
            skip_cutscenes: self.flags.skip_cutscenes,
            downscroll: pref_snap.downscroll,
            middlescroll: pref_snap.middlescroll,
            lazer_scoring: pref_snap.lazer_scoring,
            loop_song: self.flags.loop_song,
            start_timestamp_ms: self.flags.start_timestamp_ms,
            playback_rate: self.flags.playback_rate,
            ..default()
        });
        state.score_hud_mode = pref_snap.parsed_score_hud_mode();
        state.player_strumline.ghost_tap_enabled = pref_snap.ghost_tap;
        state.set_note_splashes_default(pref_snap.note_splashes);
        state.conductor.global_offset_ms = f64::from(pref_snap.global_offset);
        state.camera.zoom_camera_enabled = pref_snap.zoom_camera;
        let init_sub_cfg = SubtitleConfig::default();
        state.subtitle_default_config = init_sub_cfg.clone();
        state.subtitle_config = init_sub_cfg;
        if !self.flags.has_play_flags() {
            state.enter_loading_phase();
        }
        if let Some(err) = load_error {
            state.critical_failure = true;
            state.status_message = err;
        }

        let mut replay_player = super::replay::ReplayPlayer::default();
        if let Some(replay) = &self.flags.replay {
            super::replay::apply_settings(&mut state, &replay.replay.header.settings);
            replay_player.start(replay.clone());
        }

        let mut controls = Controls::default();
        if let Some(note_keys) = self.flags.keybinds {
            controls.set_note_keys(note_keys);
        } else {
            controls.apply_note_keybinds(&self.preferences.snapshot().parsed_note_keybinds());
        }
        let mut precise_input = PreciseInputManager::default();
        precise_input.initialize_keys(&controls);

        app.insert_resource(mods)
            .insert_resource(mod_store)
            .insert_resource(script_host)
            .insert_resource(PendingEcsScriptCommands::default())
            .insert_resource(PendingSongReload::default())
            .insert_resource(PendingSongSeek::default())
            .insert_resource(replay_player)
            .insert_resource(selection)
            .insert_resource(controls)
            .insert_resource(precise_input)
            .insert_resource(CursorState::default())
            .insert_resource(PlayStatePlaylist::default())
            .insert_resource(SongAudioPlayer::default())
            .insert_resource(PlaySfxAssets::default())
            .insert_resource(StageSyncState::default())
            .insert_resource(CharacterSyncState::default())
            .insert_resource(HotReloadState::default())
            .insert_resource(PlayPreloadTracker::default())
            .init_resource::<super::hud::health_icon::PreloadedHealthIcons>()
            .init_resource::<super::characters::CharacterPreloadCache>()
            .init_resource::<super::notes::NoteskinPreloadCache>()
            .init_resource::<load_pipeline::PlayLoadPipeline>()
            .init_resource::<ScriptErrorOverlay>()
            .init_resource::<ResultsFade>()
            .init_resource::<super::replay::ReplayRecorder>()
            .init_resource::<super::replay::ReplayStore>()
            .init_resource::<crate::ui::results::ResultsRequest>()
            .init_resource::<transition_freeze::TransitionFreeze>()
            .init_resource::<audio_fx::ScriptAudioFx>()
            .insert_resource(AudioSyncState {
                was_countdown: state.is_in_countdown,
                was_paused: false,
            })
            .insert_resource(state)
            .init_resource::<super::game_over::system::GameOverScreen>()
            .add_plugins((
                HeavenAudioPlugin,
                PauseSubScenePlugin,
                super::cutscene::CutscenePlugin,
                super::shaders::FunkinShadersPlugin {
                    enabled: !self.flags.no_shaders,
                },
            ))
            .add_systems(Startup, (spawn_script_error_overlay, setup_play_scene))
            // Every scene: missing files are shown in the menus too.
            .add_systems(
                PreUpdate,
                update_script_error_overlay.after(bevy::input::InputSystems),
            )
            // After the controller bridge (it presses keys) and the error panel (it takes
            // Backspace and S): the replay sees, or replaces, the keys the song will read.
            .add_systems(
                PreUpdate,
                super::replay::drive_replay_input
                    .after(bevy::input::InputSystems)
                    .after(crate::core::input::gamepad::inject_gamepad_actions)
                    .after(update_script_error_overlay),
            )
            .add_systems(
                Update,
                (
                    manage_play_scene_transitions,
                    sync_results_fade_overlay,
                    handle_play_input,
                    super::cutscene::runner::tick_cutscene_timeline,
                    tick_play_state,
                    load_failure::escalate_song_load_failure,
                    save_results::record_play_results,
                    super::replay::check_replay,
                    ApplyDeferred,
                    super::game_over::system::drive_game_over,
                    super::camera::sub_camera::sync_sub_camera_viewports_system,
                )
                    .chain()
                    .before(crate::animations::sprite::step_animations)
                    .run_if(crate::ui::in_play_scene),
            )
            .add_systems(
                Update,
                (
                    hot_reload_assets_system,
                    sync_subtitles,
                    audio_fx::advance_audio_fx_tweens,
                    audio_fx::report_effect_script_issues,
                )
                    .chain()
                    .after(tick_play_state)
                    .before(crate::animations::sprite::step_animations)
                    .run_if(crate::ui::in_play_scene)
                    .run_if(play_not_paused),
            )
            .add_systems(
                Update,
                (
                    sync_stage_props,
                    sync_abot_visualizer_audio,
                    sync_script_texts,
                    sync_characters,
                    sync_character_rt_cameras,
                    sync_arrow_visuals,
                    super::notes::render::modchart_holds::sync_modchart_holds,
                    sync_note_effects,
                    sync_countdown,
                    sync_popups,
                    sync_health_bar,
                    sync_hud_camera,
                    sync_hud_text,
                )
                    .chain()
                    .after(crate::animations::sprite::step_animations)
                    .run_if(crate::ui::in_play_scene)
                    .run_if(play_not_paused),
            )
            .add_systems(
                Update,
                (
                    sync_pause_power_mode,
                    sync_preferences_runtime_system,
                    sync_lua_gc_debug_metrics_system,
                    super::hud::subtitles::cleanup_subtitles_when_exited
                        .run_if(not(crate::ui::in_play_scene)),
                    cleanup_play_runtime_when_exited.run_if(not(crate::ui::in_play_scene)),
                    transition_freeze::release_transition_freeze,
                ),
            )
            .add_systems(
                PostUpdate,
                apply_composite_affine_transforms
                    .after(TransformSystems::Propagate)
                    .run_if(crate::ui::in_play_scene)
                    .run_if(play_not_paused),
            );

        if let Some(port) = self.flags.editor_bridge_port {
            match super::editor_bridge::EditorBridgeResource::start(port, self.flags.editor_paused)
            {
                Ok(bridge) => {
                    app.insert_resource(bridge)
                        .add_systems(
                            Update,
                            (
                                super::editor_bridge::tick_editor_bridge_system
                                    .run_if(crate::ui::in_play_scene),
                                super::editor_bridge::tick_editor_bridge_menu_system
                                    .run_if(not(crate::ui::in_play_scene)),
                            ),
                        )
                        .add_systems(
                            PreUpdate,
                            super::editor_bridge::tap_bridge_keys_system
                                .before(bevy::input::InputSystems),
                        );
                }
                Err(err) => {
                    error!("[EditorBridge] {err}");
                }
            }
        }

        if let Some(capture_state) = ParityCaptureState::from_flags(&self.flags) {
            app.insert_resource(capture_state)
                .add_systems(Update, drive_parity_capture.after(sync_hud_text));
        }
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn manage_play_scene_transitions(
    mut commands: Commands,
    mut app_scene: ResMut<crate::ui::AppScene>,
    mut shared_menu: Option<ResMut<crate::ui::menu_shared::MenuSharedState>>,
    mut state: ResMut<PlayState>,
    mut playlist: ResMut<PlayStatePlaylist>,
    mut selection: ResMut<SongSelection>,
    mut audio_res: AudioTickParams,
    mut scripts: ScriptTickParams,
    mut hud_texts: ScriptHudAndTextParams,
    reload_cleanup: reload::ReloadCleanupQuery,
    mut loading_screen: ResMut<crate::ui::LoadingScreenState>,
    mut load_pipeline: ResMut<load_pipeline::PlayLoadPipeline>,
    mut freeze: transition_freeze::TransitionFreezeParams,
    mut hud_cam_q: Query<
        &mut Camera,
        (
            Or<(
                With<super::camera::hud::HudCamera>,
                With<super::camera::hud::OverlayCamera>,
            )>,
            Without<IsDefaultUiCamera>,
        ),
    >,
    mut world_cam_q: Query<
        (&mut Transform, &mut Projection),
        (
            With<Camera2d>,
            With<IsDefaultUiCamera>,
            Without<super::camera::hud::HudCamera>,
            Without<CharacterActor>,
            Without<StagePropVisual>,
            Without<super::stage::DynamicScriptText>,
        ),
    >,
    mut results: ResultsHandoff,
) {
    if let Some(launch) = app_scene.pending_launch.take() {
        let launch_replay = launch.replay.clone();
        setup::ensure_play_hud_spawned(
            &mut commands,
            &scripts.mods,
            &scripts.asset_server,
            &mut app_scene,
        );
        for mut cam in &mut hud_cam_q {
            cam.is_active = true;
        }
        playlist.is_story_mode = launch.story_mode;
        playlist.playlist_song_ids = launch.playlist_songs;
        playlist.campaign_score = 0;
        playlist.campaign_tallies = Default::default();
        playlist.campaign_lazer_accuracy = None;
        playlist.campaign_title = launch.level_title.unwrap_or_default();
        playlist.campaign_difficulty = launch.difficulty.clone();
        playlist.campaign_id = launch.level_id;
        playlist.campaign_assisted = false;
        playlist.pending_song_result = None;
        playlist.pending_level_result = None;
        playlist.new_highscore = false;
        playlist.previous_rank = None;
        playlist.last_replay = None;
        playlist.sticker_pack = None;
        playlist.results_character = None;
        playlist.skip_results = false;
        results.reset(&mut commands);

        state.is_bot_play_mode = app_scene.options.botplay;
        state.is_practice_mode = app_scene.options.practice_mode;
        state.player_strumline.is_downscroll = app_scene.options.downscroll;
        state.opponent_strumline.is_downscroll = app_scene.options.downscroll;
        state.set_middlescroll_default(app_scene.options.middlescroll);
        state.player_strumline.ghost_tap_enabled = app_scene.options.ghost_tap;
        state.set_note_splashes_default(app_scene.options.note_splashes);
        state.lazer_scoring = app_scene.options.lazer_scoring;
        state.score_hud_mode = app_scene.options.score_hud_mode;
        state.conductor.global_offset_ms = f64::from(app_scene.options.global_offset);
        state.camera.zoom_camera_enabled = app_scene.options.zoom_camera;
        let sub_cfg = SubtitleConfig::default();
        state.subtitle_default_config = sub_cfg.clone();
        state.subtitle_config = sub_cfg;

        reload::execute_song_reload(
            &mut commands,
            launch.song_id,
            Some(launch.difficulty),
            Some(launch.variation),
            Some(launch.instrumental),
            &mut state,
            &mut playlist,
            &mut selection,
            &mut audio_res,
            &mut scripts,
            &mut hud_texts,
            &reload_cleanup,
            &mut loading_screen,
            &mut load_pipeline,
            true,
        );
        if let Some(ref mut shared) = shared_menu {
            shared.request_heap_trim();
        }
        state.player_strumline.ghost_tap_enabled = app_scene.options.ghost_tap;
        state.lazer_scoring = app_scene.options.lazer_scoring;
        state.score_hud_mode = app_scene.options.score_hud_mode;
        state.conductor.global_offset_ms = f64::from(app_scene.options.global_offset);
        state.camera.zoom_camera_enabled = app_scene.options.zoom_camera;
        let sub_cfg = SubtitleConfig::default();
        state.subtitle_default_config = sub_cfg.clone();
        state.subtitle_config = sub_cfg;
        match launch_replay {
            Some(replay) => {
                super::replay::apply_settings(&mut state, &replay.replay.header.settings);
                results.replay_player.start(replay);
            }
            None => results.replay_player.stop(),
        }
        return;
    }

    // `exit_song`: back to a menu, as the pause menu's "Exit to Menu" does. A song launched
    // from the command line has no menu to go back to, so it plays on.
    if let Some(screen) = state.exit_song_request.take()
        && !app_scene.started_from_cli
    {
        app_scene.return_screen = screen;
        app_scene.exit_to_menu_requested = true;
    }

    if state.phase == super::types::PlayPhase::Ended {
        if playlist.is_story_mode && !playlist.playlist_song_ids.is_empty() {
            // Keep the finished song's last frame on screen while the next one loads.
            match freeze.freeze.phase {
                transition_freeze::FreezePhase::Idle if !freeze.can_freeze() => {}
                transition_freeze::FreezePhase::Idle => {
                    freeze.freeze.begin_capture(&mut commands);
                    return;
                }
                transition_freeze::FreezePhase::Capturing => {
                    let dt = freeze.time.delta_secs();
                    let window_size = freeze.window_size();
                    let ready = freeze.freeze.step_capture(
                        dt,
                        &mut commands,
                        &mut scripts.images,
                        window_size,
                    );
                    if !ready {
                        return;
                    }
                }
                transition_freeze::FreezePhase::Holding => {}
            }
            let next_id = playlist.playlist_song_ids[0].clone();
            hud_texts.pending_reload.request = Some((next_id, None, None));
            hud_texts.pending_reload.silent_transition = true;
            return;
        }
        if results.wanted(&playlist, &state) {
            // Fade the song out before the results screen opens.
            let dt = results.time.delta_secs();
            if !results.fade_out(&mut commands, dt, &mut state) {
                return;
            }
            results.request.pending = Some(results_params(&state, &playlist));
            app_scene.exit_to_menu_requested = true;
        } else if !app_scene.started_from_cli {
            app_scene.return_screen = if playlist.is_story_mode {
                crate::ui::menu_shared::MenuReturnScreen::StorySelect
            } else {
                crate::ui::menu_shared::MenuReturnScreen::FreeplaySelect
            };
            app_scene.exit_to_menu_requested = true;
        }
    }

    let to_results = results.request.pending.is_some();
    if app_scene.exit_to_menu_requested && (!app_scene.started_from_cli || to_results) {
        if !to_results
            && !results.covered(
                &mut commands,
                &scripts.mods,
                &scripts.asset_server,
                &state,
                &playlist,
            )
        {
            return;
        }
        app_scene.exit_to_menu_requested = false;
        results.reset(&mut commands);
        let _ = state.run_script_hooks(
            vec![(
                crate::scripting::HookKind::Destroy,
                crate::scripting::ScriptEvent::new(crate::scripting::HookKind::Destroy),
            )],
            false,
            0.0,
            &mut playlist,
            &mut scripts.script_host,
            &scripts.mods,
            &mut scripts.mod_store,
        );
        scripts.script_host.clear_scripts();
        scripts.pending_ecs.0.clear();
        scripts.pending_shaders.0.clear();
        scripts
            .pending_shaders
            .0
            .push(super::shaders::systems::ShaderScriptCommand::ClearShader {
                target: "__reload__".to_string(),
            });
        for (ent, _) in &hud_texts.tagged_sounds {
            commands.entity(ent).despawn();
        }
        for (ent, _, _, _, _, _, _) in &hud_texts.texts {
            commands.entity(ent).despawn();
        }
        for (ent, _, _, _, _, comp_opt) in &scripts.props {
            if let Some(comp) = comp_opt {
                comp.despawn_composite_rt(&mut commands);
            }
            commands.entity(ent).despawn();
        }
        for (ent, actor) in &scripts.actors {
            commands.entity(actor.sheet_entity).despawn();
            for &piece in &actor.piece_entities {
                commands.entity(piece).despawn();
            }
            actor.despawn_composite_rt(&mut commands);
            for &trail_ent in &actor.trail_entities {
                commands.entity(trail_ent).despawn();
            }
            commands.entity(ent).despawn();
        }
        for ent in &reload_cleanup {
            commands.entity(ent).despawn();
        }
        commands.queue(|world: &mut World| {
            let doomed: Vec<Entity> = world
                .query_filtered::<Entity, With<super::camera::sub_camera::SubCamera>>()
                .iter(world)
                .collect();
            for ent in doomed {
                let _ = world.despawn(ent);
            }
        });
        audio_res.fx.reset(
            audio_fx::output_buses(audio_res.output.as_deref()),
            &audio_res.audio,
        );
        audio_res
            .audio
            .despawn_and_unload(&mut commands, &mut audio_res.synced_songs);
        audio_res.sfx.preloaded_sounds.clear();
        audio_res.sfx.miss_sounds.clear();
        audio_res.sfx_cache.clear(&mut audio_res.pcm_sfx);
        *audio_res.sync = AudioSyncState::default();
        hud_texts.preloaded_icons.0.clear();
        hud_texts.pending_reload.request = None;
        hud_texts.pending_reload.instrumental = None;
        hud_texts.pending_reload.silent_transition = false;
        hud_texts.pending_seek.0 = None;
        if let Some(tr) = scripts.preload.as_deref_mut() {
            tr.clear();
        }
        scripts.char_cache.clear();
        scripts.noteskin_cache.clear();
        load_pipeline.clear();
        *playlist = PlayStatePlaylist::default();
        *selection = SongSelection::default();
        commands.remove_resource::<super::stage::StageResource>();
        commands.remove_resource::<super::characters::CharactersResource>();
        commands.remove_resource::<super::notes::render::StrumlineSkins>();
        commands.remove_resource::<super::hud::countdown::CountdownAssets>();
        commands.remove_resource::<super::hud::popups::PopupAssets>();
        hud_texts.dialogue.cleanup_now(&mut commands);
        hud_texts.video.cleanup_now(&mut commands);
        loading_screen.hide();
        *state = PlayState::new(PlayStateParams::default());
        state.enter_loading_phase();
        for mut cam in &mut hud_cam_q {
            cam.is_active = false;
        }
        for (mut tf, mut proj) in &mut world_cam_q {
            tf.translation = Vec3::ZERO;
            tf.rotation = Quat::IDENTITY;
            if let Projection::Orthographic(ref mut ortho) = *proj {
                ortho.scale = 1.0;
            }
        }
        if let Some(ref mut shared) = shared_menu {
            shared.request_heap_trim();
        }
        app_scene.current = if to_results {
            // Leaving the results screen goes to the menus, also for a song launched from flags.
            app_scene.started_from_cli = false;
            crate::ui::ActiveScene::Results
        } else {
            crate::ui::ActiveScene::MainMenu
        };
    }
}

/// Seconds the HUD and the screen take to fade out before the results screen.
const RESULTS_FADE_S: f32 = 0.6;

/// Black screen over the song while it fades into the results screen.
#[derive(Component)]
struct ResultsFadeOverlay;

/// Fade from the ended song to the results screen.
#[derive(Resource, Default)]
struct ResultsFade {
    elapsed_s: Option<f32>,
    overlay: Option<Entity>,
}

#[derive(SystemParam)]
struct ResultsHandoff<'w, 's> {
    time: Res<'w, Time>,
    request: ResMut<'w, crate::ui::results::ResultsRequest>,
    fade: ResMut<'w, ResultsFade>,
    bridge: Option<Res<'w, super::editor_bridge::EditorBridgeResource>>,
    capture: Option<Res<'w, ParityCaptureState>>,
    replay_player: ResMut<'w, super::replay::ReplayPlayer>,
    stickers: Option<ResMut<'w, crate::ui::stickers::StickerTransition>>,
    menu_look: Option<Res<'w, crate::ui::menu_scripts::MenuScriptLook>>,
    /// The stickers are covering a song that goes back to the menus.
    leaving: Local<'s, bool>,
}

impl ResultsHandoff<'_, '_> {
    /// Covers a song that goes straight back to the menus with stickers, like the results
    /// screen does; `true` once the menu can take its place.
    fn covered(
        &mut self,
        commands: &mut Commands,
        mods: &ModRegistry,
        asset_server: &AssetServer,
        state: &PlayState,
        playlist: &PlayStatePlaylist,
    ) -> bool {
        use crate::ui::results::data;
        let Some(stickers) = self.stickers.as_deref_mut() else {
            return true;
        };
        if !*self.leaving {
            let look_pack = self.menu_look.as_deref().and_then(|l| l.sticker_pack());
            let player = state.chart.characters.players.first();
            let character = player.and_then(|id| {
                data::load_playable_character(mods, &data::results_character_id(mods, id))
            });
            let pack = data::resolve_sticker_pack(
                look_pack.or(playlist.sticker_pack.as_deref()),
                state.chart.sticker_pack.as_deref(),
                character.as_ref().and_then(|c| c.sticker_pack.as_deref()),
            );
            *self.leaving = stickers.start(commands, mods, asset_server, &pack);
            return !*self.leaving;
        }
        let covered = stickers.take_covered() || !stickers.is_active();
        if covered {
            *self.leaving = false;
            stickers.uncover();
        }
        covered
    }

    /// The results screen follows a song unless a tool drives the session (editor bridge,
    /// frame capture), the song loops, or a script skipped it.
    fn wanted(&self, playlist: &PlayStatePlaylist, state: &PlayState) -> bool {
        !playlist.skip_results
            && !state.loop_song
            && self.bridge.is_none()
            && self.capture.is_none()
    }

    /// Advances the fade; `true` once the screen is black.
    fn fade_out(&mut self, commands: &mut Commands, dt: f32, state: &mut PlayState) -> bool {
        let elapsed = match self.fade.elapsed_s {
            None => {
                state.set_hud_visible(false, false);
                let overlay = commands
                    .spawn((
                        Sprite {
                            color: Color::srgba(0.0, 0.0, 0.0, 0.0),
                            custom_size: Some(Vec2::new(
                                crate::utils::constants::SCREEN_WIDTH * 4.0,
                                crate::utils::constants::SCREEN_HEIGHT * 4.0,
                            )),
                            ..default()
                        },
                        Transform::from_xyz(0.0, 0.0, 900.0),
                        bevy::camera::visibility::RenderLayers::layer(
                            super::camera::hud::OVERLAY_RENDER_LAYER,
                        ),
                        ResultsFadeOverlay,
                    ))
                    .id();
                self.fade.overlay = Some(overlay);
                0.0
            }
            Some(t) => t + dt,
        };
        self.fade.elapsed_s = Some(elapsed);
        elapsed >= RESULTS_FADE_S
    }

    fn reset(&mut self, commands: &mut Commands) {
        self.fade.elapsed_s = None;
        if let Some(entity) = self.fade.overlay.take() {
            commands.entity(entity).despawn();
        }
    }
}

/// Darkens the fade overlay as the song fades into the results screen.
fn sync_results_fade_overlay(
    fade: Res<ResultsFade>,
    mut overlay: Query<&mut Sprite, With<ResultsFadeOverlay>>,
) {
    let alpha = fade
        .elapsed_s
        .map_or(0.0, |t| (t / RESULTS_FADE_S).min(1.0));
    for mut sprite in &mut overlay {
        sprite.color = Color::srgba(0.0, 0.0, 0.0, alpha);
    }
}

/// Results of the song (or the whole level in story mode) that just ended.
fn results_params(
    state: &PlayState,
    playlist: &PlayStatePlaylist,
) -> crate::ui::results::ResultsParams {
    let chart = &state.chart;
    let (score, tallies, lazer_accuracy) = if playlist.is_story_mode {
        (
            i64::from(playlist.campaign_score),
            playlist.campaign_tallies.clone(),
            playlist.campaign_lazer_accuracy,
        )
    } else {
        (
            state.song_score.round() as i64,
            state.tallies.clone(),
            state.lazer_accuracy(),
        )
    };
    let title = if playlist.is_story_mode && !playlist.campaign_title.trim().is_empty() {
        playlist.campaign_title.clone()
    } else {
        match crate::ui::results::data::credits_artist(&chart.credits) {
            Some(artist) => format!("{} by {artist}", chart.song_name),
            None => chart.song_name.clone(),
        }
    };
    crate::ui::results::ResultsParams {
        story_mode: playlist.is_story_mode,
        title,
        song_id: chart.song_id.clone(),
        difficulty: chart.difficulty.clone(),
        variation: chart.variation.clone(),
        character_id: chart
            .characters
            .players
            .first()
            .cloned()
            .unwrap_or_default(),
        results_character: playlist.results_character.clone(),
        score,
        tallies,
        lazer_accuracy,
        song_sticker_pack: chart.sticker_pack.clone(),
        script_sticker_pack: playlist.sticker_pack.clone(),
        new_highscore: playlist.new_highscore,
        previous_rank: playlist.previous_rank,
        // Story results are the whole level; a replay is one song.
        replay: playlist
            .last_replay
            .clone()
            .filter(|_| !playlist.is_story_mode),
    }
}

fn cleanup_play_runtime_when_exited(
    mut stage_sync: ResMut<StageSyncState>,
    mut char_sync: ResMut<CharacterSyncState>,
    mut hmr: ResMut<HotReloadState>,
    mut flash_overlays: Query<&mut Visibility, With<super::camera::hud::CameraFlashOverlay>>,
) {
    if stage_sync.last_step.is_some() {
        *stage_sync = StageSyncState::default();
    }
    if char_sync.last_step.is_some() || char_sync.last_song_pos_ms.is_some() {
        *char_sync = CharacterSyncState::default();
    }
    hmr.clear();
    for mut vis in &mut flash_overlays {
        if *vis != Visibility::Hidden {
            *vis = Visibility::Hidden;
        }
    }
}

pub(crate) fn play_not_paused(state: Res<PlayState>) -> bool {
    !matches!(state.phase, super::types::PlayPhase::Paused(_))
}

#[derive(Default)]
struct PausePowerState {
    in_low_power: bool,
    saved_modes: Option<(bevy::winit::UpdateMode, bevy::winit::UpdateMode)>,
}

/// Freezes offscreen `CompositeRtCamera` passes and switches `WinitSettings` to reactive
/// low-power (~30 FPS focused / ~4 FPS unfocused, instant wakeup on input) while paused,
/// matching Funkin's low idle CPU usage during pause.
fn sync_pause_power_mode(
    app_scene: Res<crate::ui::AppScene>,
    state: Res<PlayState>,
    mut winit_settings: Option<ResMut<bevy::winit::WinitSettings>>,
    mut rt_cams: Query<&mut Camera, With<super::characters::behavior::CompositeRtCamera>>,
    mut power: Local<PausePowerState>,
) {
    let want_low_power = app_scene.current == crate::ui::ActiveScene::Play
        && matches!(state.phase, super::types::PlayPhase::Paused(_));
    if want_low_power == power.in_low_power {
        return;
    }
    power.in_low_power = want_low_power;

    for mut cam in &mut rt_cams {
        cam.is_active = !want_low_power;
    }
    if let Some(ref mut ws) = winit_settings {
        if want_low_power {
            if power.saved_modes.is_none() {
                power.saved_modes = Some((ws.focused_mode, ws.unfocused_mode));
            }
            ws.focused_mode =
                bevy::winit::UpdateMode::reactive_low_power(std::time::Duration::from_millis(33));
            ws.unfocused_mode =
                bevy::winit::UpdateMode::reactive_low_power(std::time::Duration::from_millis(250));
        } else if let Some((focused, unfocused)) = power.saved_modes.take() {
            ws.focused_mode = focused;
            ws.unfocused_mode = unfocused;
        }
    }
}

/// Propagates live `UserPreferences` changes (from Options UI or mod scripts) into Bevy runtime
/// resources (`DebugDisplayConfig`, `Window::present_mode`, `AppScene`, and `PlayState`).
#[allow(clippy::too_many_arguments)]
fn sync_preferences_runtime_system(
    prefs: Option<Res<crate::core::preferences::UserPreferences>>,
    mut debug_cfg: Option<ResMut<heaven_app::DebugDisplayConfig>>,
    mut app_scene: Option<ResMut<crate::ui::AppScene>>,
    mut play_state: Option<ResMut<PlayState>>,
    mut controls: Option<ResMut<Controls>>,
    mut precise: Option<ResMut<PreciseInputManager>>,
    mut windows: Query<&mut Window, With<bevy::window::PrimaryWindow>>,
    mut last_rev: Local<u64>,
) {
    let Some(prefs) = prefs else {
        return;
    };
    let rev = prefs.revision();
    if rev == *last_rev {
        return;
    }
    *last_rev = rev;

    let snap = prefs.snapshot();
    if let Some(ref mut ctrl) = controls {
        ctrl.apply_note_keybinds(&snap.parsed_note_keybinds());
        if let Some(ref mut p) = precise {
            p.initialize_keys(ctrl);
        }
    }
    if let Some(ref mut cfg) = debug_cfg {
        let next = snap.debug_display_config();
        if **cfg != next {
            **cfg = next;
        }
    }
    let target_present = snap.vsync_mode.to_present_mode();
    for mut win in &mut windows {
        if win.present_mode != target_present {
            win.present_mode = target_present;
        }
    }
    if let Some(ref mut scene) = app_scene {
        scene.options.downscroll = snap.downscroll;
        scene.options.middlescroll = snap.middlescroll;
        scene.options.ghost_tap = snap.ghost_tap;
        scene.options.note_splashes = snap.note_splashes;
        scene.options.lazer_scoring = snap.lazer_scoring;
        scene.options.score_hud_mode = snap.parsed_score_hud_mode();
        scene.options.global_offset = snap.global_offset;
        scene.options.zoom_camera = snap.zoom_camera;
        scene.options.no_shaders = snap.no_shaders;
    }
    if let Some(ref mut st) = play_state {
        st.player_strumline.is_downscroll = snap.downscroll;
        st.opponent_strumline.is_downscroll = snap.downscroll;
        if st.middlescroll_default != snap.middlescroll {
            st.set_middlescroll_default(snap.middlescroll);
        }
        st.player_strumline.ghost_tap_enabled = snap.ghost_tap;
        if st.note_splashes_default != snap.note_splashes {
            st.set_note_splashes_default(snap.note_splashes);
        }
        st.lazer_scoring = snap.lazer_scoring;
        st.score_hud_mode = snap.parsed_score_hud_mode();
        st.conductor.global_offset_ms = f64::from(snap.global_offset);
        st.camera.zoom_camera_enabled = snap.zoom_camera;
        let next_sub = SubtitleConfig::default();
        if !snap.subtitles {
            st.subtitle_config.active_color[3] = 0.0;
            st.subtitle_config.inactive_color[3] = 0.0;
        } else if st.subtitle_config.active_color[3] == 0.0 {
            st.subtitle_config.active_color[3] = next_sub.active_color[3];
            st.subtitle_config.inactive_color[3] = next_sub.inactive_color[3];
        }
    }
}

/// Samples live Lua GC heap usage into the built-in debug overlay whenever Lua / Lua GC is active.
/// Polls on a 0.25s cadence (or immediately when `ScriptHost` changes) to avoid per-frame lock work.
fn sync_lua_gc_debug_metrics_system(
    time: Res<bevy::time::Time<bevy::time::Real>>,
    script_host: Res<ScriptHost>,
    metrics: Option<ResMut<heaven_app::DebugDisplayMetrics>>,
    mut elapsed_s: Local<f64>,
) {
    let Some(mut metrics) = metrics else {
        return;
    };
    const REFRESH_INTERVAL_S: f64 = 0.25;
    *elapsed_s += time.delta_secs_f64();
    if !script_host.is_changed() && *elapsed_s < REFRESH_INTERVAL_S {
        return;
    }
    *elapsed_s = 0.0;

    let next = script_host.lua_gc_memory_bytes();
    if metrics.lua_gc_bytes != next {
        metrics.lua_gc_bytes = next;
    }
}

pub(crate) fn actor_matches_target(actor: &CharacterActor, target: &str) -> bool {
    if actor.mirror_of.is_some() {
        return false;
    }
    let lower = target.trim().to_ascii_lowercase();
    match lower.as_str() {
        "bf" | "boyfriend" | "player" | "0" => actor.role == CharacterRole::Player,
        "dad" | "opponent" | "1" => actor.role == CharacterRole::Opponent,
        "gf" | "girlfriend" | "spectator" | "2" => actor.role == CharacterRole::Spectator,
        _ => actor.id.eq_ignore_ascii_case(target.trim()),
    }
}
