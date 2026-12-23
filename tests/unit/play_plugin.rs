use crate::audio::{HeavenAudioPlugin, PcmSfxAudio, PcmSfxCache, SongAudioPlayer, SyncedSongAudio};
use crate::cli::LaunchFlags;
use crate::core::audio::backend::prelude::*;
use crate::input::{Controls, CursorState, PreciseInputManager};
use crate::mods::{ModRegistry, ModStore};
use crate::play::camera::hud::sync_hud_camera;
use crate::play::characters::{
    CharacterActor, CharacterRole, CharacterSyncState, apply_composite_affine_transforms,
    sync_characters,
};
use crate::play::hot_reload::{HotReloadState, hot_reload_assets_system};
use crate::play::hud::countdown::sync_countdown;
use crate::play::hud::healthbar::sync_health_bar;
use crate::play::hud::popups::sync_popups;
use crate::play::hud::subtitles::sync_subtitles;
use crate::play::notes::NoteStyle;
use crate::play::notes::effects::sync_note_effects;
use crate::play::notes::render::sync_arrow_visuals;
use crate::play::pausesunscene::PauseSubScenePlugin;
use crate::play::playlist::PlayStatePlaylist;
use crate::play::preload::PlayPreloadTracker;
use crate::play::scene::PlayState;
use crate::play::song::{SongSelection, load_song_chart_in};
use crate::play::stage::{StagePropVisual, StageSyncState, sync_script_texts, sync_stage_props};
use crate::play::types::{PlayStateParams, SongChart};
use crate::scripting::{ScriptCommand, ScriptHost};
use crate::ui::script_errors::{
    ScriptErrorOverlay, spawn_script_error_overlay, update_script_error_overlay,
};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use crate::audio::mixer::MixTrackControl;
use crate::core::render::animations::AnimationsPlugin;
use crate::play::hud::subtitles::render::{
    HudSubtitleGlyph, HudSubtitleLineSlot, SubtitleVisualPool,
};
use crate::play::plugin::*;
use crate::play::shaders::rain_post::RainCameraEffect;
use crate::play::shaders::stage_blend_post::{
    StageBlendPostImages, StageBlendPostUniform, StagePostOverlayKind, StagePostOverlayProp,
};
use crate::play::shaders::systems::{
    ManagedSpriteShader, PendingShaderCommands, ShaderScriptCommand, ShaderTargetKind,
    StageShaderRuntime,
};
use crate::ui::main_menu::MainMenuSubScreen;
use crate::ui::{
    ActiveScene, AppScene, LoadingScreenPlugin, MainMenuPlugin, MenuGameplayOptions,
    MenuSharedPlugin, SoundTrayPlugin, TitlePlugin,
};
use crate::utils::alphabet::AlphabetPlugin;
use bevy::sprite::Text2dShadow;
use bevy::time::TimeUpdateStrategy;

/// Runs a portable Bevy test on a single persistent OS thread.
///
/// On Windows the audio output initialises COM on the thread that opens it (miniaudio's WASAPI
/// context does, as cpal 0.17 did before it). Rust's test harness spawns a fresh OS thread per
/// test, and a COM apartment torn down with one test thread broke the next test's audio calls
/// (`0xc0000005` / `STATUS_ACCESS_VIOLATION` with cpal). Running every test that builds
/// `crate::core::audio::backend::AudioPlugin` with a device on one long-lived thread keeps that
/// apartment alive. Where no hardware is present, miniaudio falls back to its null device, so
/// sounds still play through (and `PlaybackMode::Despawn` entities still finish).
fn run_on_audio_thread(body: impl FnOnce() + Send + 'static) {
    type Job = (
        Box<dyn FnOnce() + Send>,
        std::sync::mpsc::Sender<std::thread::Result<()>>,
    );
    static TX: std::sync::OnceLock<std::sync::Mutex<std::sync::mpsc::Sender<Job>>> =
        std::sync::OnceLock::new();

    let tx = TX.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name("play-plugin-audio-tests".to_string())
            .spawn(move || {
                while let Ok((job, reply)) = rx.recv() {
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job));
                    let _ = reply.send(result);
                }
            })
            .expect("spawn play_plugin audio test thread");
        std::sync::Mutex::new(tx)
    });

    let (reply_tx, reply_rx) = std::sync::mpsc::channel();
    tx.lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .send((Box::new(body), reply_tx))
        .expect("send job to play_plugin audio test thread");

    match reply_rx
        .recv()
        .expect("receive result from play_plugin audio test thread")
    {
        Ok(()) => {}
        // Panic again on the test's own thread: the worker thread was spawned by whichever test
        // ran first, so its panic message is captured there (or lost) and `resume_unwind` prints
        // nothing. Re-panicking with the message shows the failed assertion in this test's output.
        Err(payload) => {
            let message = payload
                .downcast_ref::<String>()
                .map(String::as_str)
                .or_else(|| payload.downcast_ref::<&str>().copied())
                .unwrap_or("non-string panic payload");
            panic!("play_plugin audio test thread panicked: {message}");
        }
    }
}

fn build_portable_test_app(initial_scene: ActiveScene) -> (App, Entity) {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        bevy::input::InputPlugin,
        bevy::window::WindowPlugin::default(),
        bevy::image::ImagePlugin::default(),
        crate::core::audio::backend::AudioPlugin::default(),
        bevy::text::TextPlugin,
    ))
    .insert_resource(TimeUpdateStrategy::ManualDuration(
        std::time::Duration::from_millis(16),
    ))
    .init_asset::<TextureAtlasLayout>()
    .init_asset::<crate::play::shaders::material::FunkinSpriteMaterial>()
    .insert_resource(crate::core::preferences::UserPreferences::in_memory())
    .insert_resource(heaven_app::DebugDisplayConfig::default())
    .insert_resource(AppScene {
        current: initial_scene,
        started_from_cli: false,
        pending_launch: None,
        exit_to_menu_requested: false,
        return_screen: crate::ui::menu_shared::MenuReturnScreen::Root,
        play_hud_spawned: false,
        options: MenuGameplayOptions::default(),
    })
    .add_plugins((
        AnimationsPlugin,
        AlphabetPlugin,
        LoadingScreenPlugin,
        SoundTrayPlugin,
        MenuSharedPlugin,
        TitlePlugin,
        MainMenuPlugin,
        PlayPlugin::with_flags_and_preferences(
            LaunchFlags {
                no_shaders: true,
                ..default()
            },
            crate::core::preferences::UserPreferences::in_memory(),
        ),
    ));
    let cam = app
        .world_mut()
        .spawn((Camera2d, Msaa::Off, IsDefaultUiCamera))
        .id();
    (app, cam)
}

#[test]
fn menu_navigation_does_not_leak_entities_or_assets() {
    run_on_audio_thread(|| {
        let (mut app, _) = build_portable_test_app(ActiveScene::Title);
        for _ in 0..80 {
            app.update();
        }

        let mut baseline: Option<(AssetCounts, EntityKinds)> = None;
        for cycle in 0..10 {
            app.world_mut().resource_mut::<AppScene>().current = ActiveScene::MainMenu;
            for _ in 0..4 {
                app.update();
            }
            for sub in [
                MainMenuSubScreen::StorySelect,
                MainMenuSubScreen::FreeplaySelect,
                MainMenuSubScreen::Options,
                MainMenuSubScreen::Credits,
                MainMenuSubScreen::Root,
            ] {
                {
                    let mut menu = app
                        .world_mut()
                        .resource_mut::<crate::ui::main_menu::MainMenuState>();
                    menu.sub_screen = sub;
                    menu.overlay_dirty = true;
                }
                for _ in 0..2 {
                    app.update();
                }
            }
            app.world_mut().resource_mut::<AppScene>().current = ActiveScene::Title;
            for _ in 0..4 {
                app.update();
            }

            let counts = settled_counts(&mut app);
            let kinds = entity_kinds(&mut app);
            if cycle == 1 {
                baseline = Some((counts, kinds));
            } else if cycle > 1
                && let Some((base, base_kinds)) = &baseline
            {
                assert_eq!(
                    counts,
                    *base,
                    "entity/asset leak on menu cycle {cycle}; entity kinds (+new/-gone): {}",
                    kinds_diff(base_kinds, &kinds)
                );
            }
        }
    });
}

/// Live entities and the asset collections a scene change must release.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AssetCounts {
    entities: usize,
    images: usize,
    layouts: usize,
    audio_sources: usize,
    synced_songs: usize,
    pcm_sfx: usize,
}

impl AssetCounts {
    fn read(app: &mut App) -> Self {
        // Bevy 0.20 stores resources as entities (`IsResource`); a resource inserted or removed
        // while loads settle is not a scene entity leak, so only real entities are counted.
        let entities = {
            let w = app.world_mut();
            w.query_filtered::<Entity, Without<bevy::ecs::resource::IsResource>>()
                .iter(w)
                .count()
        };
        let w = app.world();
        Self {
            entities,
            images: w.resource::<Assets<Image>>().len(),
            layouts: w.resource::<Assets<TextureAtlasLayout>>().len(),
            audio_sources: w.resource::<Assets<AudioSource>>().len(),
            synced_songs: w.resource::<Assets<SyncedSongAudio>>().len(),
            pcm_sfx: w.resource::<Assets<PcmSfxAudio>>().len(),
        }
    }
}

/// Live entities grouped by `Name` (when present) and a few well-known components, for leak
/// messages. Bevy is built without its `debug` feature, so component type names are not
/// available at run time: the probe list stands in for them, plus the component count.
type EntityKinds = std::collections::BTreeMap<String, usize>;

fn entity_kinds(app: &mut App) -> EntityKinds {
    use bevy::ecs::observer::Observer;
    use bevy::ecs::system::SystemIdMarker;

    let world = app.world_mut();
    let entities: Vec<Entity> = world
        .query_filtered::<Entity, Without<bevy::ecs::resource::IsResource>>()
        .iter(world)
        .collect();
    let world = app.world();
    let mut kinds = EntityKinds::new();
    for entity in entities {
        let Ok(entity_ref) = world.get_entity(entity) else {
            continue;
        };
        let probes = [
            ("Observer", entity_ref.contains::<Observer>()),
            ("AudioPlayer", entity_ref.contains::<AudioPlayer>()),
            (
                "PlaybackSettings",
                entity_ref.contains::<PlaybackSettings>(),
            ),
            ("AudioSink", entity_ref.contains::<AudioSink>()),
            ("SystemIdMarker", entity_ref.contains::<SystemIdMarker>()),
            ("Camera", entity_ref.contains::<Camera>()),
            ("Sprite", entity_ref.contains::<Sprite>()),
            ("Text2d", entity_ref.contains::<Text2d>()),
            ("Text", entity_ref.contains::<Text>()),
            ("Node", entity_ref.contains::<Node>()),
            ("Mesh2d", entity_ref.contains::<Mesh2d>()),
            ("Transform", entity_ref.contains::<Transform>()),
            ("ChildOf", entity_ref.contains::<ChildOf>()),
            ("Children", entity_ref.contains::<Children>()),
        ];
        let found: Vec<&str> = probes
            .iter()
            .filter(|(_, has)| *has)
            .map(|(name, _)| *name)
            .collect();
        let components = world
            .inspect_entity(entity)
            .map(Iterator::count)
            .unwrap_or(0);
        let label = entity_ref
            .get::<Name>()
            .map(|n| format!("\"{n}\" "))
            .unwrap_or_default();
        let key = format!("{label}[{}] ({components} components)", found.join(", "));
        *kinds.entry(key).or_default() += 1;
    }
    kinds
}

/// Entity kinds whose count changed between `base` and `now`, as `+n kind` / `-n kind`.
fn kinds_diff(base: &EntityKinds, now: &EntityKinds) -> String {
    let mut out = Vec::new();
    for key in base
        .keys()
        .chain(now.keys())
        .collect::<std::collections::BTreeSet<_>>()
    {
        let before = base.get(key).copied().unwrap_or(0);
        let after = now.get(key).copied().unwrap_or(0);
        if before != after {
            let delta = after as i64 - before as i64;
            out.push(format!("{delta:+} {key}"));
        }
    }
    if out.is_empty() {
        "none".to_string()
    } else {
        out.join("; ")
    }
}

/// Runs frames until no one-shot sound is alive and the counts stay unchanged for `STABLE` of
/// wall time, then returns them. Texture loads and asset drops finish on background threads, and
/// a one-shot sound (`PlaybackMode::Despawn` / `Remove`, e.g. a menu confirm) keeps its entity and
/// audio source until it ends in real time: on a slow CI runner either can still be in flight
/// after a fixed number of frames, so counts read then report a leak that is not one. A real
/// leak still differs once everything settled.
fn settled_counts(app: &mut App) -> AssetCounts {
    const STABLE: std::time::Duration = std::time::Duration::from_millis(300);
    const LIMIT: std::time::Duration = std::time::Duration::from_secs(15);
    let start = std::time::Instant::now();
    let mut last = AssetCounts::read(app);
    let mut since = std::time::Instant::now();
    while (since.elapsed() < STABLE || one_shot_sounds(app) > 0) && start.elapsed() < LIMIT {
        app.update();
        std::thread::sleep(std::time::Duration::from_millis(2));
        let now = AssetCounts::read(app);
        if now != last {
            last = now;
            since = std::time::Instant::now();
        }
    }
    last
}

/// Sounds that end by despawning their entity or stripping its audio components.
fn one_shot_sounds(app: &mut App) -> usize {
    use crate::core::audio::backend::PlaybackMode;
    let world = app.world_mut();
    world
        .query::<&PlaybackSettings>()
        .iter(world)
        .filter(|s| matches!(s.mode, PlaybackMode::Despawn | PlaybackMode::Remove))
        .count()
}

/// Runs frames until `done` holds, giving the asset loader threads time between frames.
fn update_until(app: &mut App, max_frames: usize, done: impl Fn(&App) -> bool) -> bool {
    for _ in 0..max_frames {
        app.update();
        if done(app) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    false
}

/// Runs `frames` frames, sleeping briefly so pending asset loads and drops settle.
fn settle(app: &mut App, frames: usize) {
    for _ in 0..frames {
        app.update();
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

#[test]
fn play_menu_play_cycles_do_not_leak_entities_or_assets() {
    run_on_audio_thread(|| {
        let (mut app, _) = build_portable_test_app(ActiveScene::MainMenu);
        settle(&mut app, 20);

        let mut baseline: Option<(AssetCounts, EntityKinds)> = None;
        for cycle in 0..4 {
            // Menu -> play through the same path as confirming a freeplay entry.
            {
                let world = app.world_mut();
                world.resource_scope(|world, mut scene: Mut<AppScene>| {
                    let mut shared =
                        world.resource_mut::<crate::ui::menu_shared::MenuSharedState>();
                    let resp = crate::play::editor_bridge::handle_menu_request(
                        None,
                        crate::play::editor_bridge::protocol::EditorRequest::MenuLaunch {
                            song_id: "bopeebo".to_string(),
                            difficulty: Some("hard".to_string()),
                            variation: None,
                        },
                        &mut scene,
                        None,
                        Some(&mut shared),
                    );
                    assert!(resp.ok, "cycle {cycle}: {:?}", resp.error);
                });
            }
            assert!(
                update_until(&mut app, 200, |app| {
                    app.world().resource::<AppScene>().current == ActiveScene::Play
                }),
                "cycle {cycle}: menu did not switch to the play scene"
            );
            // The portable app has no renderer or UI layout, so the load stays behind the loading
            // screen; the cycle still covers the launch, the partial load and the exit cleanup.
            settle(&mut app, 120);
            assert_eq!(
                app.world().resource::<PlayState>().chart.song_id,
                "bopeebo",
                "cycle {cycle}: launched song"
            );

            // Play -> menu through the regular exit path.
            let resp = crate::play::editor_bridge::request_exit_to_menu(
                None,
                &mut app.world_mut().resource_mut::<AppScene>(),
                None,
            );
            assert!(resp.ok);
            assert!(
                update_until(&mut app, 50, |app| {
                    app.world().resource::<AppScene>().current == ActiveScene::MainMenu
                }),
                "cycle {cycle}: did not return to the main menu"
            );
            settle(&mut app, 30);

            let counts = settled_counts(&mut app);
            assert_eq!(
                counts.synced_songs, 0,
                "cycle {cycle}: song mix kept in menu"
            );
            let kinds = entity_kinds(&mut app);
            match &baseline {
                None => baseline = Some((counts, kinds)),
                Some((base, base_kinds)) => assert_eq!(
                    counts,
                    *base,
                    "entity/asset leak on play cycle {cycle}; entity kinds (+new/-gone): {}",
                    kinds_diff(base_kinds, &kinds)
                ),
            }
        }
    });
}

#[test]
fn exit_to_menu_cleans_shaders_cutscenes_audio_and_subtitles() {
    run_on_audio_thread(|| {
        let (mut app, cam) = build_portable_test_app(ActiveScene::Play);
        app.update();

        // Populate shader attachments + dirty runtime + queued ClearShader that would previously
        // be skipped when FunkinShadersPlugin stops running on MainMenu.
        let shader_prop = app
            .world_mut()
            .spawn((
                ManagedSpriteShader {
                    handle: Handle::default(),
                    target: ShaderTargetKind::DynamicProp,
                    char_id: String::new(),
                    prop_name: "testProp".to_string(),
                    aux_path: None,
                },
                StagePostOverlayProp {
                    kind: StagePostOverlayKind::Overlay,
                },
            ))
            .id();
        app.world_mut().entity_mut(cam).insert((
            RainCameraEffect::default(),
            StageBlendPostUniform::default(),
            StageBlendPostImages::default(),
        ));
        {
            let mut rt = app.world_mut().resource_mut::<StageShaderRuntime>();
            rt.stage_id = "sserafim-lua".to_string();
            rt.song_id = "spaghetti".to_string();
            rt.attached = true;
            rt.next_rt_layer = 24;
        }
        app.world_mut()
            .resource_mut::<PendingShaderCommands>()
            .0
            .push(ShaderScriptCommand::ClearShader {
                target: "__reload__".to_string(),
            });

        // Populate DialogueRuntime and VideoCutsceneState entities/handles.
        let dlg_ent = app.world_mut().spawn_empty().id();
        let vid_ent = app.world_mut().spawn_empty().id();
        {
            let mut dlg = app
                .world_mut()
                .resource_mut::<crate::play::cutscene::DialogueRuntime>();
            dlg.active = true;
            dlg.conversation_id = "test_conv".to_string();
            dlg.full_line = "hello".to_string();
            dlg.backdrop_entity = Some(dlg_ent);
            dlg.click_sound = Some(Handle::default());
        }
        {
            let mut vid = app
                .world_mut()
                .resource_mut::<crate::play::cutscene::VideoCutsceneState>();
            vid.active = true;
            vid.path = "videos/test.mp4".to_string();
            vid.frame_entity = Some(vid_ent);
            vid.texture_handle = Some(Handle::default());
        }

        // Expand SubtitleVisualPool past the initial pool size (96) with active text.
        crate::play::hud::subtitles::spawn_subtitle_visuals(
            &mut app.world_mut().commands(),
            Handle::default(),
        );
        app.update();
        let extra_glyphs: Vec<Entity> = (96..115)
            .map(|glyph_idx| {
                app.world_mut()
                    .spawn((
                        Text2d::new("x"),
                        TextColor(Color::WHITE),
                        Text2dShadow::default(),
                        HudSubtitleGlyph { glyph_idx },
                    ))
                    .id()
            })
            .collect();
        {
            let mut pool = app.world_mut().resource_mut::<SubtitleVisualPool>();
            pool.glyph_entities.extend(extra_glyphs);
            pool.needs_exit_reset = true;
        }
        {
            let w = app.world_mut();
            let mut q = w.query_filtered::<&mut Text2d, With<HudSubtitleLineSlot>>();
            if let Some(mut line) = q.iter_mut(w).next() {
                line.0 = "stale lyric".to_string();
            }
        }

        // Populate SyncedSongAudio and sync state.
        let synced_handle = app
            .world_mut()
            .resource_mut::<Assets<SyncedSongAudio>>()
            .add(SyncedSongAudio::new(
                std::sync::Arc::<[MixTrackControl]>::from([]),
                std::num::NonZeroU16::new(2).unwrap(),
                std::num::NonZeroU32::new(44100).unwrap(),
                std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            ));
        let mix_ent = app.world_mut().spawn_empty().id();
        {
            let mut player = app.world_mut().resource_mut::<SongAudioPlayer>();
            player.install_test_mix(mix_ent, synced_handle.clone());
        }
        app.world_mut().resource_mut::<StageSyncState>().last_step = Some(99);
        app.world_mut()
            .resource_mut::<CharacterSyncState>()
            .last_step = Some(99);

        // Request exit to menu and advance several frames.
        app.world_mut()
            .resource_mut::<AppScene>()
            .exit_to_menu_requested = true;
        for _ in 0..4 {
            app.update();
        }

        assert_eq!(
            app.world().resource::<AppScene>().current,
            ActiveScene::MainMenu
        );
        assert!(app.world().entity(cam).get::<RainCameraEffect>().is_none());
        assert!(
            app.world()
                .entity(cam)
                .get::<StageBlendPostUniform>()
                .is_none()
        );
        assert!(
            app.world()
                .entity(cam)
                .get::<StageBlendPostImages>()
                .is_none()
        );
        assert!(
            app.world()
                .entity(shader_prop)
                .get::<ManagedSpriteShader>()
                .is_none()
        );
        assert!(
            app.world()
                .entity(shader_prop)
                .get::<StagePostOverlayProp>()
                .is_none()
        );
        let rt = app.world().resource::<StageShaderRuntime>();
        assert!(!rt.attached);
        assert!(rt.rain_spec.is_none());
        assert!(rt.stage_id.is_empty());
        assert!(rt.song_id.is_empty());
        assert_eq!(rt.next_rt_layer, 10);
        assert!(app.world().resource::<PendingShaderCommands>().0.is_empty());

        let dlg = app
            .world()
            .resource::<crate::play::cutscene::DialogueRuntime>();
        assert!(!dlg.active);
        assert!(dlg.conversation_id.is_empty());
        assert!(dlg.click_sound.is_none());
        assert!(app.world().get_entity(dlg_ent).is_err());

        let vid = app
            .world()
            .resource::<crate::play::cutscene::VideoCutsceneState>();
        assert!(!vid.active);
        assert!(vid.path.is_empty());
        assert!(vid.texture_handle.is_none());
        assert!(app.world().get_entity(vid_ent).is_err());

        assert!(app.world().get_entity(mix_ent).is_err());
        assert!(app.world().resource::<Assets<SyncedSongAudio>>().is_empty());
        assert!(app.world().resource::<StageSyncState>().last_step.is_none());
        assert!(
            app.world()
                .resource::<CharacterSyncState>()
                .last_step
                .is_none()
        );

        let pool = app.world().resource::<SubtitleVisualPool>();
        assert_eq!(pool.glyph_entities.len(), 96);
        let w = app.world_mut();
        let mut slot_q = w.query_filtered::<&Text2d, With<HudSubtitleLineSlot>>();
        assert!(slot_q.iter(w).all(|t| t.0.is_empty()));
    });
}

#[test]
fn story_mode_advances_through_week_playlist() {
    run_on_audio_thread(|| {
        let (mut app, _) = build_portable_test_app(ActiveScene::Play);
        {
            let mut scene = app.world_mut().resource_mut::<AppScene>();
            scene.pending_launch = Some(crate::ui::menu_shared::PendingSongLaunch {
                song_id: "bopeebo".to_string(),
                difficulty: "hard".to_string(),
                variation: "default".to_string(),
                instrumental: String::new(),
                story_mode: true,
                playlist_songs: vec![
                    "bopeebo".to_string(),
                    "fresh".to_string(),
                    "dadbattle".to_string(),
                ],
                level_title: Some("Daddy Dearest".to_string()),
                level_id: None,
                replay: None,
            });
        }

        // Frame 1: consume pending_launch -> enters Loading for bopeebo WITH loading screen.
        app.update();
        assert_eq!(app.world().resource::<PlayState>().chart.song_id, "bopeebo");
        assert!(
            app.world()
                .resource::<crate::ui::LoadingScreenState>()
                .is_active()
        );
        assert!(app.world().resource::<PlayStatePlaylist>().is_story_mode);
        assert_eq!(
            app.world()
                .resource::<PlayStatePlaylist>()
                .playlist_song_ids,
            vec!["bopeebo", "fresh", "dadbattle"]
        );

        // Finish bopeebo -> should advance to fresh WITHOUT showing the loading screen.
        {
            let mut st = app.world_mut().resource_mut::<PlayState>();
            st.is_practice_mode = true;
            st.phase = crate::play::types::PlayPhase::Playing;
            st.is_in_countdown = false;
            st.conductor.song_position_ms = st.chart.length_ms + 500.0;
        }
        app.world_mut()
            .resource_mut::<crate::ui::LoadingScreenState>()
            .hide();
        app.update();
        assert_eq!(
            app.world().resource::<PlayState>().phase,
            crate::play::types::PlayPhase::Ended
        );
        assert_eq!(
            app.world()
                .resource::<PlayStatePlaylist>()
                .playlist_song_ids,
            vec!["fresh", "dadbattle"]
        );

        app.update();
        assert_eq!(app.world().resource::<PlayState>().chart.song_id, "fresh");
        assert_eq!(
            app.world().resource::<PlayState>().phase,
            crate::play::types::PlayPhase::Loading
        );
        assert!(
            !app.world()
                .resource::<crate::ui::LoadingScreenState>()
                .is_active(),
            "week transition after first song must not show the loading screen"
        );

        // Finish fresh -> should advance to dadbattle WITHOUT showing the loading screen.
        {
            let mut st = app.world_mut().resource_mut::<PlayState>();
            st.is_practice_mode = true;
            st.phase = crate::play::types::PlayPhase::Playing;
            st.is_in_countdown = false;
            st.conductor.song_position_ms = st.chart.length_ms + 500.0;
        }
        app.update();
        assert_eq!(
            app.world().resource::<PlayState>().phase,
            crate::play::types::PlayPhase::Ended
        );
        assert_eq!(
            app.world()
                .resource::<PlayStatePlaylist>()
                .playlist_song_ids,
            vec!["dadbattle"]
        );

        app.update();
        assert_eq!(
            app.world().resource::<PlayState>().chart.song_id,
            "dadbattle"
        );
        assert_eq!(
            app.world().resource::<PlayState>().phase,
            crate::play::types::PlayPhase::Loading
        );
        assert!(
            !app.world()
                .resource::<crate::ui::LoadingScreenState>()
                .is_active()
        );

        // Finish dadbattle -> playlist exhausted -> returns to MainMenu on StorySelect.
        {
            let mut st = app.world_mut().resource_mut::<PlayState>();
            st.is_practice_mode = true;
            st.phase = crate::play::types::PlayPhase::Playing;
            st.is_in_countdown = false;
            st.conductor.song_position_ms = st.chart.length_ms + 500.0;
        }
        app.update();
        assert_eq!(
            app.world().resource::<PlayState>().phase,
            crate::play::types::PlayPhase::Ended
        );
        assert!(
            app.world()
                .resource::<PlayStatePlaylist>()
                .playlist_song_ids
                .is_empty()
        );

        // The level's results: the song fades out, then the results screen opens with the
        // tallies of all three songs.
        let results = finish_fade_into_results(&mut app);
        assert!(results.story_mode);
        assert_eq!(results.difficulty, "hard");
        assert_eq!(results.title, "Daddy Dearest");
        assert!(
            app.world()
                .resource::<PlayStatePlaylist>()
                .playlist_song_ids
                .is_empty()
        );
    });
}

/// Steps the app through the fade after a song until the results screen opens and returns
/// what it shows.
fn finish_fade_into_results(app: &mut App) -> crate::ui::results::ResultsParams {
    app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
        std::time::Duration::from_millis(100),
    ));
    for _ in 0..20 {
        app.update();
        if app.world().resource::<AppScene>().current == ActiveScene::Results {
            break;
        }
    }
    assert_eq!(
        app.world().resource::<AppScene>().current,
        ActiveScene::Results
    );
    app.world_mut()
        .resource_mut::<crate::ui::results::ResultsRequest>()
        .pending
        .take()
        .expect("results waiting for the screen")
}

#[test]
fn freeplay_song_end_with_skip_results_returns_to_freeplay_select() {
    run_on_audio_thread(|| {
        let (mut app, _) = build_portable_test_app(ActiveScene::Play);
        {
            let mut scene = app.world_mut().resource_mut::<AppScene>();
            scene.return_screen = crate::ui::menu_shared::MenuReturnScreen::FreeplaySelect;
            scene.pending_launch = Some(crate::ui::menu_shared::PendingSongLaunch {
                song_id: "bopeebo".to_string(),
                difficulty: "hard".to_string(),
                variation: "default".to_string(),
                instrumental: String::new(),
                story_mode: false,
                playlist_songs: Vec::new(),
                level_title: None,
                level_id: None,
                replay: None,
            });
        }
        app.update();
        // A script's `skip_results()` returns straight to Freeplay.
        app.world_mut()
            .resource_mut::<PlayStatePlaylist>()
            .skip_results = true;
        {
            let mut st = app.world_mut().resource_mut::<PlayState>();
            st.is_practice_mode = true;
            st.phase = crate::play::types::PlayPhase::Playing;
            st.is_in_countdown = false;
            st.conductor.song_position_ms = st.chart.length_ms + 500.0;
        }
        app.update();
        assert_eq!(
            app.world().resource::<PlayState>().phase,
            crate::play::types::PlayPhase::Ended
        );

        app.update();
        app.update();
        assert_eq!(
            app.world().resource::<AppScene>().current,
            ActiveScene::MainMenu
        );
        assert_eq!(
            app.world()
                .resource::<crate::ui::main_menu::MainMenuState>()
                .sub_screen,
            MainMenuSubScreen::FreeplaySelect
        );
    });
}

#[test]
fn freeplay_song_end_opens_results() {
    run_on_audio_thread(|| {
        let (mut app, _) = build_portable_test_app(ActiveScene::Play);
        app.insert_resource(crate::core::save::GameSave::default());
        {
            let mut scene = app.world_mut().resource_mut::<AppScene>();
            scene.return_screen = crate::ui::menu_shared::MenuReturnScreen::FreeplaySelect;
            scene.pending_launch = Some(crate::ui::menu_shared::PendingSongLaunch {
                song_id: "bopeebo".to_string(),
                difficulty: "hard".to_string(),
                variation: "default".to_string(),
                instrumental: String::new(),
                story_mode: false,
                playlist_songs: Vec::new(),
                level_title: None,
                level_id: None,
                replay: None,
            });
        }
        app.update();
        {
            let mut st = app.world_mut().resource_mut::<PlayState>();
            st.is_practice_mode = true;
            st.phase = crate::play::types::PlayPhase::Playing;
            st.is_in_countdown = false;
            st.conductor.song_position_ms = st.chart.length_ms + 500.0;
        }
        app.update();
        assert_eq!(
            app.world().resource::<PlayState>().phase,
            crate::play::types::PlayPhase::Ended
        );

        let results = finish_fade_into_results(&mut app);
        assert!(!results.story_mode);
        assert_eq!(results.song_id, "bopeebo");
        assert_eq!(results.title, "Bopeebo by Kawai Sprite");
        assert_eq!(results.character_id, "bf");
        // The play scene was torn down like any exit to the menu.
        assert!(!app.world().resource::<AppScene>().exit_to_menu_requested);
        // Practice mode: nothing saved, no highscore.
        assert!(!results.new_highscore);
        let save = app.world().resource::<crate::core::save::GameSave>();
        assert!(save.song_score("bopeebo", "hard").is_none());
    });
}

#[test]
fn a_finished_freeplay_song_is_saved_and_shows_new_highscore() {
    run_on_audio_thread(|| {
        let (mut app, _) = build_portable_test_app(ActiveScene::Play);
        app.insert_resource(crate::core::save::GameSave::default());
        {
            let mut scene = app.world_mut().resource_mut::<AppScene>();
            scene.return_screen = crate::ui::menu_shared::MenuReturnScreen::FreeplaySelect;
            scene.pending_launch = Some(crate::ui::menu_shared::PendingSongLaunch {
                song_id: "bopeebo".to_string(),
                difficulty: "hard".to_string(),
                variation: "default".to_string(),
                instrumental: String::new(),
                story_mode: false,
                playlist_songs: Vec::new(),
                level_title: None,
                level_id: None,
                replay: None,
            });
        }
        app.update();
        app.world_mut().resource_scope(
            |world, mut playlist: Mut<crate::play::playlist::PlayStatePlaylist>| {
                let mut st = world.resource_mut::<PlayState>();
                st.is_bot_play_mode = false;
                st.is_practice_mode = false;
                st.song_score = 4321.0;
                st.tallies.sick = 10;
                st.tallies.total_notes = 10;
                st.end_song(&mut playlist);
            },
        );
        app.update();

        let results = finish_fade_into_results(&mut app);
        assert!(results.new_highscore);
        let save = app.world().resource::<crate::core::save::GameSave>();
        let saved = save.song_score("bopeebo", "hard").expect("score saved");
        assert_eq!(saved.score, 4321);
        assert_eq!(saved.tallies.sick, 10);
    });
}

#[test]
fn philly_streets_json_contains_all_mist_fog_layers() {
    for stage_id in ["phillyStreets", "phillyStreetsErect"] {
        let path = format!("assets/gameplay/stages/{stage_id}/{stage_id}.json");
        let raw = std::fs::read_to_string(&path).expect("stage json readable");
        let parsed = crate::play::stage::schema::parse_stage_json(stage_id, &raw)
            .expect("stage json parses");
        for mist in ["mist0", "mist1", "mist2", "mist3", "mist4", "mist5"] {
            let prop = parsed
                .props
                .iter()
                .find(|p| p.name == mist)
                .unwrap_or_else(|| panic!("{stage_id} missing {mist}"));
            assert_eq!(
                prop.blend.as_deref(),
                Some("add"),
                "{stage_id}.{mist} should use additive blend"
            );
        }
    }
}

#[test]
fn song_metadata_time_changes_update_conductor_bpm() {
    let mut chart = SongChart {
        bpm: 120.0,
        ..default()
    };
    chart.audio.bpm = 120.0;
    chart.audio.time_changes = vec![(0.0, 120.0), (64_000.0, 142.0)];

    let mut st = PlayState::new(PlayStateParams { chart, ..default() });
    st.conductor.update(1_000.0);
    assert!((st.conductor.bpm() - 120.0).abs() < 1e-6);

    st.conductor.update(65_000.0);
    assert!((st.conductor.bpm() - 142.0).abs() < 1e-6);
}

#[test]
fn bop_multiplier_decays_when_zoom_rate_is_zero() {
    let mut st = PlayState::new(PlayStateParams::default());
    st.camera.zoom_rate = 0.0;
    st.camera.bop_multiplier = 1.05;

    st.advance_tweens(0.5);

    assert!(st.camera.bop_multiplier < 1.05);
    assert!(st.camera.bop_multiplier >= 1.0);
}

#[test]
fn apply_stage_matrix_without_sti_matches_identity() {
    use crate::core::render::animations::atlas_composite::{
        CompositePiece, FlxAnimateTransformParams, compose_flx_piece_bevy_affine,
    };

    let piece = CompositePiece {
        sprite_index: 0,
        spritemap_idx: 0,
        atlas_size: [120, 80],
        rotated: false,
        matrix: [1.0, 0.0, 0.0, 1.0, 50.0, 40.0],
        color: [1.0; 4],
        attachment_idx: None,
    };

    for (bounds_min, bounds_size) in [
        ([-260.0, -400.0], [990.0, 920.0]),
        ([770.0, 620.0], [2950.0, 2520.0]),
    ] {
        let base_params = FlxAnimateTransformParams {
            bounds_min,
            bounds_size,
            top_left: [1080.0, 200.0],
            scale: [1.0, 1.0],
            angle_deg: 0.0,
            flip: [false, false],
            stage_matrix: None,
            apply_stage_matrix: true,
            post_stage_matrix_apply: false,
            screen_size: [1280.0, 720.0],
            zoom: 0.5,
        };
        let identity_params = FlxAnimateTransformParams {
            stage_matrix: Some([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]),
            ..base_params
        };

        let (pos_none, cols_none) = compose_flx_piece_bevy_affine(&piece, &base_params);
        let (pos_id, cols_id) = compose_flx_piece_bevy_affine(&piece, &identity_params);
        assert_eq!(pos_none, pos_id);
        assert_eq!(cols_none, cols_id);
    }
}

#[test]
fn same_frame_swap_char_and_play_anim_targets_new_character() {
    use std::collections::HashMap;
    use std::path::PathBuf;

    use crate::animations::AnimationController;
    use crate::play::characters::schema::CharacterData;
    use crate::play::characters::{CharacterPreloadCache, LoadedCharacter, spawn_single_character};
    use crate::play::stage::schema::StageCharacterSlot;

    run_on_audio_thread(|| {
        let (mut app, _) = build_portable_test_app(ActiveScene::Play);
        // Let Startup run and switch PlayState out of Loading so tick_play_scene runs commands.
        app.update();
        app.world_mut().resource_mut::<PlayState>().phase = crate::play::types::PlayPhase::Playing;

        let make_char = |id: &str, extra_anim: Option<&str>| {
            let mut ctrl = AnimationController::default();
            ctrl.add_anim("idle", vec![0], 24.0, true);
            if let Some(anim) = extra_anim {
                ctrl.add_anim(anim, vec![0, 1], 24.0, false);
            }
            ctrl.play("idle", true, false, 0);
            LoadedCharacter {
                id: id.to_string(),
                role: CharacterRole::Opponent,
                slot: StageCharacterSlot::default(),
                json_path: PathBuf::from(format!("gameplay/characters/{id}/{id}.json")),
                data: CharacterData::default(),
                controller: ctrl,
                sources: Vec::new(),
                clips: HashMap::new(),
                deferred_gameover_anims: Vec::new(),
                idle_size: [100.0, 200.0],
                max_composite_pieces: 0,
                facing_flip_x: false,
            }
        };

        let old_loaded = make_char("old_dad", None);
        let new_loaded = make_char("new_dad", Some("special"));
        {
            let mut queue = bevy::ecs::world::CommandQueue::default();
            {
                let mut cmds = Commands::new(&mut queue, app.world_mut());
                spawn_single_character(&mut cmds, &old_loaded);
            }
            queue.apply(app.world_mut());
        }
        app.world_mut()
            .resource_mut::<CharacterPreloadCache>()
            .insert(new_loaded);

        // Queue SwapChar via script commands and PlayAnim via pending_event_commands (matching a
        // same-timestamp ChangeCharacter + PlayAnimation pair in a chart).
        app.world_mut()
            .resource_mut::<PendingEcsScriptCommands>()
            .0
            .push(ScriptCommand::SwapChar {
                role: "dad".to_string(),
                char_id: "new_dad".to_string(),
            });
        app.world_mut()
            .resource_mut::<PlayState>()
            .pending_event_commands
            .push(ScriptCommand::PlayAnim {
                target: "dad".to_string(),
                anim: "special".to_string(),
                force: true,
            });

        app.update();

        let mut q = app.world_mut().query::<&CharacterActor>();
        let dads: Vec<_> = q
            .iter(app.world())
            .filter(|a| a.role == CharacterRole::Opponent)
            .collect();
        assert_eq!(
            dads.len(),
            1,
            "old dad should be despawned and new dad alive"
        );
        assert_eq!(dads[0].id, "new_dad");
        assert_eq!(dads[0].controller.current_name(), Some("special"));
    });
}

#[test]
fn week_transition_freeze_waits_for_the_capture_then_for_the_next_song() {
    use crate::play::plugin::transition_freeze::{
        CAPTURE_TIMEOUT_S, CaptureStep, RELEASE_AFTER_READY_FRAMES, capture_step, should_release,
    };
    use crate::play::types::PlayPhase;

    assert_eq!(capture_step(false, 0.0), CaptureStep::Wait);
    assert_eq!(capture_step(true, 0.0), CaptureStep::ShowAndAdvance);
    assert_eq!(
        capture_step(false, CAPTURE_TIMEOUT_S),
        CaptureStep::AdvanceWithoutFrame
    );

    // The frozen frame stays while the next song loads and right after it starts.
    assert!(!should_release(true, PlayPhase::Loading, 10));
    assert!(!should_release(true, PlayPhase::Ended, 10));
    assert!(!should_release(
        true,
        PlayPhase::Countdown,
        RELEASE_AFTER_READY_FRAMES - 1
    ));
    assert!(should_release(
        true,
        PlayPhase::Countdown,
        RELEASE_AFTER_READY_FRAMES
    ));
    // Leaving the play scene always drops it.
    assert!(should_release(false, PlayPhase::Loading, 0));
}

#[test]
fn a_song_launched_from_the_menu_keeps_the_middlescroll_preference() {
    run_on_audio_thread(|| {
        let (mut app, _) = build_portable_test_app(ActiveScene::Play);
        // As the options menu does: the preference, which reaches the menu options and the
        // song through the live preference sync.
        app.world()
            .resource::<crate::core::preferences::UserPreferences>()
            .set_override("middlescroll", serde_json::json!(true))
            .expect("middlescroll is a setting");
        // Turned on in the menus before the song: the sync has already run when it launches.
        app.update();
        assert!(app.world().resource::<AppScene>().options.middlescroll);
        {
            let mut scene = app.world_mut().resource_mut::<AppScene>();
            scene.pending_launch = Some(crate::ui::menu_shared::PendingSongLaunch {
                song_id: "bopeebo".to_string(),
                difficulty: "hard".to_string(),
                variation: "default".to_string(),
                instrumental: String::new(),
                story_mode: false,
                playlist_songs: vec!["bopeebo".to_string()],
                level_title: None,
                level_id: None,
                replay: None,
            });
        }
        app.update();
        let state = app.world().resource::<PlayState>();
        assert_eq!(state.chart.song_id, "bopeebo");
        assert!(state.middlescroll_default);
        assert!(state.player_strumline.middlescroll);
        assert!(state.opponent_strumline.middlescroll);
    });
}

#[test]
fn a_story_level_score_is_saved_after_its_last_song_unless_assisted() {
    run_on_audio_thread(|| {
        let (mut app, _) = build_portable_test_app(ActiveScene::Play);
        {
            let mut scene = app.world_mut().resource_mut::<AppScene>();
            scene.pending_launch = Some(crate::ui::menu_shared::PendingSongLaunch {
                song_id: "bopeebo".to_string(),
                difficulty: "hard".to_string(),
                variation: "default".to_string(),
                instrumental: String::new(),
                story_mode: true,
                playlist_songs: vec!["bopeebo".to_string(), "fresh".to_string()],
                level_title: Some("Daddy Dearest".to_string()),
                level_id: Some("week1".to_string()),
                replay: None,
            });
        }
        app.update();
        let finish = |app: &mut App, score: f64, practice: bool| {
            app.world_mut()
                .resource_scope(|world, mut playlist: Mut<PlayStatePlaylist>| {
                    let mut st = world.resource_mut::<PlayState>();
                    st.is_bot_play_mode = false;
                    st.is_practice_mode = practice;
                    st.song_score = score;
                    st.end_song(&mut playlist);
                });
        };

        finish(&mut app, 100.0, false);
        {
            let playlist = app.world().resource::<PlayStatePlaylist>();
            let song = playlist.pending_song_result.as_ref().expect("song result");
            assert_eq!((song.id.as_str(), song.score), ("bopeebo", 100));
            assert!(playlist.pending_level_result.is_none());
        }
        finish(&mut app, 200.0, false);
        {
            let playlist = app.world().resource::<PlayStatePlaylist>();
            let level = playlist
                .pending_level_result
                .as_ref()
                .expect("level result");
            assert_eq!(
                (level.id.as_str(), level.score_key.as_str(), level.score),
                ("week1", "hard", 300)
            );
        }

        // The same level with one song in practice mode saves neither that song nor the level.
        {
            let mut playlist = app.world_mut().resource_mut::<PlayStatePlaylist>();
            playlist.playlist_song_ids = vec!["bopeebo".to_string(), "fresh".to_string()];
            playlist.pending_level_result = None;
        }
        finish(&mut app, 100.0, true);
        assert!(
            app.world()
                .resource::<PlayStatePlaylist>()
                .pending_song_result
                .is_none()
        );
        finish(&mut app, 200.0, false);
        let playlist = app.world().resource::<PlayStatePlaylist>();
        assert!(playlist.pending_song_result.is_some());
        assert!(playlist.pending_level_result.is_none());
    });
}

#[test]
fn botplay_practice_chosen_rates_and_replays_do_not_save_scores() {
    run_on_audio_thread(|| {
        let (mut app, _) = build_portable_test_app(ActiveScene::Play);
        {
            let mut scene = app.world_mut().resource_mut::<AppScene>();
            scene.pending_launch = Some(crate::ui::menu_shared::PendingSongLaunch {
                song_id: "bopeebo".to_string(),
                difficulty: "hard".to_string(),
                variation: "default".to_string(),
                instrumental: String::new(),
                story_mode: false,
                playlist_songs: Vec::new(),
                level_title: None,
                level_id: None,
                replay: None,
            });
        }
        app.update();
        let cases: [(&str, fn(&mut PlayState)); 5] = [
            ("botplay", |st| st.is_bot_play_mode = true),
            ("practice", |st| st.is_practice_mode = true),
            ("rate", |st| {
                st.playback_rate = 1.5;
                st.player_rate_changed = true;
            }),
            ("replay", |st| st.replay_label = Some("REPLAY".to_string())),
            // A rate a script sets is part of the song.
            ("normal", |st| st.playback_rate = 0.8),
        ];
        for (name, setup) in cases {
            let saved =
                app.world_mut()
                    .resource_scope(|world, mut playlist: Mut<PlayStatePlaylist>| {
                        let mut st = world.resource_mut::<PlayState>();
                        st.is_bot_play_mode = false;
                        st.is_practice_mode = false;
                        st.playback_rate = 1.0;
                        st.player_rate_changed = false;
                        st.replay_label = None;
                        setup(&mut st);
                        playlist.pending_song_result = None;
                        st.end_song(&mut playlist);
                        playlist.pending_song_result.is_some()
                    });
            assert_eq!(saved, name == "normal", "{name}");
        }
    });
}

fn send_key(app: &mut App, key_code: KeyCode, pressed: bool) {
    let window = app.world_mut().spawn_empty().id();
    app.world_mut()
        .write_message(bevy::input::keyboard::KeyboardInput {
            key_code,
            logical_key: bevy::input::keyboard::Key::Unidentified(
                bevy::input::keyboard::NativeKey::Unidentified,
            ),
            state: if pressed {
                bevy::input::ButtonState::Pressed
            } else {
                bevy::input::ButtonState::Released
            },
            text: None,
            repeat: false,
            window,
        });
}

#[test]
fn a_finished_song_writes_a_replay_with_every_key_but_pause() {
    run_on_audio_thread(|| {
        let dir = std::env::temp_dir().join(format!("heaven-replay-e2e-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (mut app, _) = build_portable_test_app(ActiveScene::Play);
        app.insert_resource(crate::core::save::GameSave::default());
        app.insert_resource(crate::play::replay::ReplayStore {
            dir: Some(dir.clone()),
        });
        {
            let mut scene = app.world_mut().resource_mut::<AppScene>();
            scene.return_screen = crate::ui::menu_shared::MenuReturnScreen::FreeplaySelect;
            scene.pending_launch = Some(crate::ui::menu_shared::PendingSongLaunch {
                song_id: "bopeebo".to_string(),
                difficulty: "hard".to_string(),
                variation: "default".to_string(),
                instrumental: String::new(),
                story_mode: false,
                playlist_songs: Vec::new(),
                level_title: None,
                level_id: None,
                replay: None,
            });
        }
        app.update();
        {
            let mut st = app.world_mut().resource_mut::<PlayState>();
            st.is_bot_play_mode = false;
            st.is_practice_mode = false;
            st.phase = crate::play::types::PlayPhase::Playing;
            st.is_in_countdown = false;
            st.conductor.song_position_ms = 1000.0;
        }
        send_key(&mut app, KeyCode::ArrowLeft, true);
        send_key(&mut app, KeyCode::KeyQ, true);
        app.update();
        send_key(&mut app, KeyCode::ArrowLeft, false);
        send_key(&mut app, KeyCode::KeyQ, false);
        // Pause opens the pause menu: never recorded.
        send_key(&mut app, KeyCode::Escape, true);
        app.update();
        app.world_mut()
            .resource_scope(|world, mut playlist: Mut<PlayStatePlaylist>| {
                let mut st = world.resource_mut::<PlayState>();
                st.song_score = 500.0;
                st.end_song(&mut playlist);
            });
        app.update();

        let path = app
            .world()
            .resource::<PlayStatePlaylist>()
            .last_replay
            .clone()
            .expect("replay written");
        assert!(path.starts_with(dir.join("bopeebo")));
        let loaded = crate::play::replay::load_replay_file(&path).unwrap();
        let replay = &loaded.replay;
        assert_eq!(replay.header.song_id, "bopeebo");
        assert_eq!(replay.header.score_key, "hard");
        assert_eq!(replay.header.result.score, 500);
        assert!(!replay.header.chart_hash.is_empty());
        let keys: Vec<(KeyCode, bool)> = replay.keys.iter().map(|k| (k.key, k.pressed)).collect();
        for expected in [
            (KeyCode::ArrowLeft, true),
            (KeyCode::KeyQ, true),
            (KeyCode::ArrowLeft, false),
            (KeyCode::KeyQ, false),
        ] {
            assert!(keys.contains(&expected), "{expected:?} in {keys:?}");
        }
        assert!(keys.iter().all(|(k, _)| *k != KeyCode::Escape));
        let lanes: Vec<_> = replay.notes.iter().map(|n| (n.lane, n.pressed)).collect();
        assert!(
            lanes.contains(&(crate::play::notes::NoteDirection::Left, true)),
            "{lanes:?}"
        );

        // Watching it: the recorded keys come back, live ones (Right) are ignored.
        let press_ms = replay
            .keys
            .iter()
            .find(|k| k.key == KeyCode::ArrowLeft && k.pressed)
            .map(|k| k.song_ms)
            .unwrap();
        let (mut app, _) = build_portable_test_app(ActiveScene::Play);
        {
            let mut scene = app.world_mut().resource_mut::<AppScene>();
            scene.pending_launch = Some(crate::ui::menu_shared::PendingSongLaunch {
                song_id: "bopeebo".to_string(),
                difficulty: "hard".to_string(),
                variation: "default".to_string(),
                instrumental: String::new(),
                story_mode: false,
                playlist_songs: Vec::new(),
                level_title: None,
                level_id: None,
                replay: Some(loaded.clone()),
            });
        }
        app.update();
        {
            let mut st = app.world_mut().resource_mut::<PlayState>();
            st.phase = crate::play::types::PlayPhase::Playing;
            st.is_in_countdown = false;
            st.conductor.song_position_ms = press_ms;
        }
        send_key(&mut app, KeyCode::ArrowRight, true);
        app.update();
        let keys = app.world().resource::<ButtonInput<KeyCode>>();
        assert!(keys.pressed(KeyCode::ArrowLeft));
        assert!(keys.pressed(KeyCode::KeyQ));
        assert!(!keys.pressed(KeyCode::ArrowRight));
        let st = app.world().resource::<PlayState>();
        assert_eq!(st.replay_label.as_deref(), Some("REPLAY"));
        assert!(st.is_assisted_play());
        let _ = std::fs::remove_dir_all(&dir);
    });
}

#[test]
fn leaving_a_song_waits_for_the_stickers_to_cover_it() {
    run_on_audio_thread(|| {
        let (mut app, _) = build_portable_test_app(ActiveScene::Play);
        app.add_plugins(crate::ui::stickers::StickerTransitionPlugin);
        app.update();
        app.world_mut()
            .resource_mut::<AppScene>()
            .exit_to_menu_requested = true;
        app.update();
        let scene = |app: &App| app.world().resource::<AppScene>().current;
        let covering = |app: &App| {
            app.world()
                .resource::<crate::ui::stickers::StickerTransition>()
                .is_active()
        };
        assert_eq!(scene(&app), ActiveScene::Play);
        assert!(covering(&app));
        let mut frames = 0;
        while scene(&app) == ActiveScene::Play && frames < 600 {
            app.update();
            frames += 1;
        }
        assert_eq!(scene(&app), ActiveScene::MainMenu);
        assert!(frames > 10, "the song left before it was covered");
        assert!(covering(&app), "the stickers come off over the menu");
        assert!(!app.world().resource::<AppScene>().exit_to_menu_requested);
    });
}

#[test]
fn a_launch_with_an_instrumental_the_chart_lacks_plays_its_own() {
    run_on_audio_thread(|| {
        let (mut app, _) = build_portable_test_app(ActiveScene::Play);
        app.world_mut().resource_mut::<AppScene>().pending_launch =
            Some(crate::ui::menu_shared::PendingSongLaunch {
                song_id: "bopeebo".to_string(),
                difficulty: "hard".to_string(),
                variation: "default".to_string(),
                instrumental: "legacy".to_string(),
                story_mode: false,
                playlist_songs: Vec::new(),
                level_title: None,
                level_id: None,
                replay: None,
            });
        app.update();
        let state = app.world().resource::<PlayState>();
        assert_eq!(state.chart.song_id, "bopeebo");
        assert_eq!(state.current_instrumental, "");
        assert_eq!(state.chart.audio.instrumental["inst"].file, "Inst.ogg");
        assert_eq!(
            app.world()
                .resource::<crate::play::song::SongSelection>()
                .instrumental,
            ""
        );
    });
}

#[test]
fn popups_on_screen_go_away_on_game_over() {
    use crate::play::hud::popups::{PopupKind, PopupVisual};
    use crate::play::types::PlayPhase;
    use crate::utils::easing::EaseKind;

    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    let mut state = PlayState::new(PlayStateParams::default());
    state.is_in_countdown = false;
    state.starting_song = false;
    state.phase = PlayPhase::GameOver;
    app.insert_resource(state);
    app.add_systems(Update, sync_popups);
    let popup = app
        .world_mut()
        .spawn((
            PopupVisual {
                kind: PopupKind::Rating(0),
                active: true,
                vx: 0.0,
                vy: 0.0,
                accel_y: 0.0,
                age_s: 0.0,
                delay_s: 1.0,
                fade_s: 0.2,
                base_alpha: 1.0,
                is_pixel: false,
                base_scale: 1.0,
                pulse_scale: 1.0,
                pulse_s: 0.0,
                pulse_ease: EaseKind::Linear,
            },
            Sprite::default(),
            Transform::default(),
            Visibility::Visible,
        ))
        .id();
    app.update();
    let world = app.world();
    assert!(!world.get::<PopupVisual>(popup).unwrap().active);
    assert_eq!(world.get::<Visibility>(popup), Some(&Visibility::Hidden));
}
