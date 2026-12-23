use crate::core::audio::backend::prelude::*;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::core::audio::backend::{
    AudioPlayer, AudioSink, AudioSinkPlayback, PlaybackMode, PlaybackSettings, Volume,
};
use bevy::prelude::*;
use bevy::sprite::Anchor;

use crate::animations::{
    AnimationController, BaseAnimationData, SparrowAtlas, add_sparrow_animations,
};
use crate::mods::ModRegistry;
use crate::utils::conductor::{Conductor, ConductorUpdate, SongTimeChange};
use crate::utils::constants::{SCREEN_HEIGHT, SCREEN_WIDTH};

pub const MENU_BPM: f64 = 102.0;
const MENU_SFX_PATHS: [&str; 3] = [
    "ui/main-menu/scroll-menu.ogg",
    "ui/main-menu/confirm-menu.ogg",
    "ui/main-menu/cancel-menu.ogg",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ActiveScene {
    #[default]
    Title,
    MainMenu,
    Play,
    /// Results screen after a song or a story level.
    Results,
}

#[derive(Debug, Clone)]
pub struct PendingSongLaunch {
    pub song_id: String,
    pub difficulty: String,
    pub variation: String,
    /// Alternate instrumental id (`audio.altInstrumentals`); empty for the chart's own.
    pub instrumental: String,
    pub story_mode: bool,
    pub playlist_songs: Vec<String>,
    /// Level name for the results screen (story mode).
    pub level_title: Option<String>,
    /// Level id its score is saved under (story mode).
    pub level_id: Option<String>,
    /// Plays this replay instead of taking the player's input.
    pub replay: Option<std::sync::Arc<crate::play::replay::LoadedReplay>>,
}

#[derive(Debug, Clone)]
pub struct MenuGameplayOptions {
    pub downscroll: bool,
    pub middlescroll: bool,
    pub ghost_tap: bool,
    pub note_splashes: bool,
    pub lazer_scoring: bool,
    pub score_hud_mode: crate::core::preferences::ScoreHudMode,
    pub global_offset: i32,
    pub zoom_camera: bool,
    pub botplay: bool,
    pub practice_mode: bool,
    pub no_shaders: bool,
}

impl Default for MenuGameplayOptions {
    fn default() -> Self {
        Self {
            downscroll: false,
            middlescroll: false,
            ghost_tap: true,
            note_splashes: true,
            lazer_scoring: false,
            score_hud_mode: crate::core::preferences::ScoreHudMode::VSlice,
            global_offset: 0,
            zoom_camera: true,
            botplay: false,
            practice_mode: false,
            no_shaders: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MenuReturnScreen {
    #[default]
    Root,
    StorySelect,
    FreeplaySelect,
}

#[derive(Resource, Debug, Clone)]
pub struct AppScene {
    pub current: ActiveScene,
    pub started_from_cli: bool,
    pub pending_launch: Option<PendingSongLaunch>,
    pub exit_to_menu_requested: bool,
    pub return_screen: MenuReturnScreen,
    pub play_hud_spawned: bool,
    pub options: MenuGameplayOptions,
}

impl Default for AppScene {
    fn default() -> Self {
        Self {
            current: ActiveScene::Title,
            started_from_cli: false,
            pending_launch: None,
            exit_to_menu_requested: false,
            return_screen: MenuReturnScreen::Root,
            play_hud_spawned: false,
            options: MenuGameplayOptions {
                ghost_tap: true,
                ..Default::default()
            },
        }
    }
}

pub fn in_play_scene(scene: Res<AppScene>) -> bool {
    scene.current == ActiveScene::Play
}

#[derive(Component)]
pub struct MenuMusicAudio;

#[derive(Component)]
pub struct MenuFlashVisual;

#[derive(Resource)]
pub struct MenuSharedState {
    pub music_entity: Option<Entity>,
    pub current_track: String,
    pub music_volume: f32,
    pub target_volume: f32,
    pub fade_rate: f32,
    pub elapsed_s: f64,
    /// Playback speed of the menu music (1 = normal); a new track starts at 1.
    pub music_pitch: f32,
    /// Menu beat/step clock synced to the currently playing menu or preview track.
    pub conductor: Conductor,
    /// Changes detected on `conductor` during the latest `tick_menu_shared_system` step.
    pub conductor_update: ConductorUpdate,
    pub flash_entity: Option<Entity>,
    pub flash_color: [f32; 3],
    pub flash_timer_s: f32,
    pub flash_dur_s: f32,
    pub fade_out_timer_s: f32,
    pub fade_out_dur_s: f32,
    pub pending_scene: Option<ActiveScene>,
    pub pending_fade_in_black: bool,
    menu_sfx_cache: Vec<Handle<AudioSource>>,
    pending_heap_trim_frames: u8,
}

impl Default for MenuSharedState {
    fn default() -> Self {
        Self {
            music_entity: None,
            current_track: String::new(),
            music_volume: 0.0,
            target_volume: 0.0,
            fade_rate: 0.0,
            elapsed_s: 0.0,
            music_pitch: 1.0,
            conductor: Conductor::new(MENU_BPM),
            conductor_update: ConductorUpdate::default(),
            flash_entity: None,
            flash_color: [0.0; 3],
            flash_timer_s: 0.0,
            flash_dur_s: 0.0,
            fade_out_timer_s: 0.0,
            fade_out_dur_s: 0.0,
            pending_scene: None,
            pending_fade_in_black: false,
            menu_sfx_cache: Vec::new(),
            pending_heap_trim_frames: 0,
        }
    }
}

/// Tunes glibc's allocator on Linux at startup (before Bevy spawns worker threads) to prevent
/// per-thread 64 MB arena bloat and ensure large decoded PNG/OGG buffers (>128 KB) are `munmap`'d
/// directly back to the OS as soon as they are dropped.
pub fn configure_process_allocator() {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        const M_MMAP_THRESHOLD: i32 = -3;
        const M_ARENA_MAX: i32 = -8;
        unsafe extern "C" {
            fn mallopt(param: i32, value: i32) -> i32;
        }
        // SAFETY: `mallopt` with `M_ARENA_MAX` and `M_MMAP_THRESHOLD` is a standard glibc tuning
        // call that only adjusts internal allocation heuristics; calling it at startup before
        // worker threads spawn is safe and does not invalidate any memory.
        unsafe {
            let _ = mallopt(M_ARENA_MAX, 2);
            let _ = mallopt(M_MMAP_THRESHOLD, 128 * 1024);
        }
    }
}

/// Returns unused freed heap arenas to the OS on glibc/Linux so RSS accurately drops after
/// heavy scene or menu asset unloads.
pub fn trim_process_heap() -> bool {
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        unsafe extern "C" {
            fn malloc_trim(pad: usize) -> i32;
        }
        // SAFETY: glibc `malloc_trim(0)` is thread-safe and only releases free heap pages back
        // to the kernel via `madvise(MADV_DONTNEED)` without invalidating any live allocations.
        unsafe { malloc_trim(0) != 0 }
    }
    #[cfg(not(all(target_os = "linux", target_env = "gnu")))]
    {
        false
    }
}

impl MenuSharedState {
    pub fn ensure_menu_music(
        &mut self,
        commands: &mut Commands,
        mods: &ModRegistry,
        asset_server: &AssetServer,
        rel_path: &str,
        fade_in_s: f32,
        restart: bool,
    ) {
        if !restart && self.music_entity.is_some() && self.current_track == rel_path {
            return;
        }
        self.stop_menu_music(commands);
        let srv = mods
            .resolve_asset_server_path(rel_path)
            .unwrap_or_else(|| rel_path.to_string());
        // `LoopingAudio` + `Once`: Bevy's `Loop` mode would buffer the decoded track
        // (~40 MB for freaky-menu) during its first playthrough.
        let handle: Handle<crate::core::audio::LoopingAudio> = asset_server.load(srv);
        let start_vol = if fade_in_s > 0.0 { 0.0 } else { 0.8 };
        let ent = commands
            .spawn((
                AudioPlayer(handle),
                PlaybackSettings {
                    mode: PlaybackMode::Once,
                    volume: Volume::Linear(start_vol),
                    ..default()
                },
                crate::core::audio::backend::AudioRoute::MUSIC,
                MenuMusicAudio,
                crate::ui::soundtray::SelfManagedVolume,
            ))
            .id();
        self.music_entity = Some(ent);
        debug!("[MenuMusic] playing {rel_path}");
        self.current_track = rel_path.to_string();
        self.music_volume = start_vol;
        self.target_volume = 0.8;
        self.fade_rate = if fade_in_s > 0.0 {
            0.8 / fade_in_s
        } else {
            10.0
        };
        self.elapsed_s = 0.0;
        self.set_menu_bpm(MENU_BPM);
    }

    /// Starts playing an already-built [`crate::core::audio::LoopingAudio`] (such as a sliced
    /// Freeplay preview clip) through the shared menu music entity.
    pub fn play_menu_music_asset(
        &mut self,
        commands: &mut Commands,
        looping_assets: &mut Assets<crate::core::audio::LoopingAudio>,
        audio: crate::core::audio::LoopingAudio,
        track_id: &str,
        fade_in_s: f32,
        target_volume: f32,
    ) {
        self.stop_menu_music(commands);
        let handle = looping_assets.add(audio);
        let target = target_volume.max(0.0);
        let start_vol = if fade_in_s > 0.0 { 0.0 } else { target };
        let ent = commands
            .spawn((
                AudioPlayer(handle),
                PlaybackSettings {
                    mode: PlaybackMode::Once,
                    volume: Volume::Linear(start_vol),
                    ..default()
                },
                crate::core::audio::backend::AudioRoute::MUSIC,
                MenuMusicAudio,
                crate::ui::soundtray::SelfManagedVolume,
            ))
            .id();
        self.music_entity = Some(ent);
        debug!("[MenuMusic] playing {track_id}");
        self.current_track = track_id.to_string();
        self.music_volume = start_vol;
        self.target_volume = target;
        self.fade_rate = if fade_in_s > 0.0 {
            target / fade_in_s
        } else {
            10.0
        };
        self.elapsed_s = 0.0;
    }

    /// Fades the active menu music linearly toward `target_volume` over `duration_s`.
    pub fn fade_menu_music(&mut self, target_volume: f32, duration_s: f32) {
        let target = target_volume.max(0.0);
        self.target_volume = target;
        self.fade_rate = if duration_s > 0.0 {
            ((self.music_volume - target).abs() / duration_s).max(0.001)
        } else {
            100.0
        };
    }

    /// Sets the menu conductor to a single constant BPM.
    pub fn set_menu_bpm(&mut self, bpm: f64) {
        self.conductor
            .map_time_changes(vec![SongTimeChange::new(0.0, bpm)]);
        self.conductor_update = self.conductor.update(self.elapsed_s * 1000.0);
    }

    /// Sets the menu conductor's time-change map (e.g. from a previewed chart).
    pub fn set_menu_time_changes(&mut self, time_changes: Vec<SongTimeChange>) {
        if time_changes.is_empty() {
            self.set_menu_bpm(MENU_BPM);
            return;
        }
        self.conductor.map_time_changes(time_changes);
        self.conductor_update = self.conductor.update(self.elapsed_s * 1000.0);
    }

    pub fn stop_menu_music(&mut self, commands: &mut Commands) {
        if let Some(ent) = self.music_entity.take() {
            commands.entity(ent).despawn();
        }
        self.current_track.clear();
        self.music_pitch = 1.0;
        self.music_volume = 0.0;
        self.elapsed_s = 0.0;
    }

    pub fn trigger_flash(&mut self, color: [f32; 3], duration_s: f32) {
        self.flash_color = color;
        self.flash_dur_s = duration_s.max(0.05);
        self.flash_timer_s = self.flash_dur_s;
    }

    pub fn transition_to(&mut self, target: ActiveScene, duration_s: f32) {
        self.pending_scene = Some(target);
        self.fade_out_dur_s = duration_s.max(0.01);
        self.fade_out_timer_s = self.fade_out_dur_s;
    }

    /// Schedules a deferred heap trim after Bevy completes queued despawns and unused-asset drops.
    pub fn request_heap_trim(&mut self) {
        self.pending_heap_trim_frames = self.pending_heap_trim_frames.max(3);
    }

    fn ensure_menu_sfx_cached(&mut self, mods: &ModRegistry, asset_server: &AssetServer) {
        if !self.menu_sfx_cache.is_empty() {
            return;
        }
        for rel_path in MENU_SFX_PATHS {
            let srv = mods
                .resolve_asset_server_path(rel_path)
                .unwrap_or_else(|| rel_path.to_string());
            self.menu_sfx_cache.push(asset_server.load(srv));
        }
    }

    pub fn clear_menu_sfx_cache(&mut self) {
        self.menu_sfx_cache.clear();
    }
}

pub fn pseudo_random_index(len: usize) -> usize {
    if len <= 1 {
        return 0;
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as usize ^ (d.as_secs() as usize))
        .unwrap_or(0);
    nanos % len
}

pub fn flixel_to_bevy_tl(flx_x: f32, flx_y: f32, z: f32) -> Vec3 {
    Vec3::new(flx_x - SCREEN_WIDTH * 0.5, SCREEN_HEIGHT * 0.5 - flx_y, z)
}

pub fn play_menu_sfx(
    commands: &mut Commands,
    mods: &ModRegistry,
    asset_server: &AssetServer,
    rel_path: &str,
    volume: f32,
) {
    let srv = mods
        .resolve_asset_server_path(rel_path)
        .unwrap_or_else(|| rel_path.to_string());
    let handle: Handle<AudioSource> = asset_server.load(srv);
    commands.spawn((
        AudioPlayer(handle),
        PlaybackSettings {
            mode: PlaybackMode::Despawn,
            volume: Volume::Linear(volume.clamp(0.0, 2.0)),
            ..default()
        },
        crate::core::audio::backend::AudioRoute::UI,
    ));
}

pub fn load_sparrow_sprite(
    mods: &ModRegistry,
    asset_server: &AssetServer,
    layouts: &mut Assets<TextureAtlasLayout>,
    rel_path: &str,
    anims: &[BaseAnimationData],
) -> Option<(Sprite, AnimationController)> {
    let (sprite, controller, _) =
        load_sparrow_sprite_with_size(mods, asset_server, layouts, rel_path, anims)?;
    Some((sprite, controller))
}

/// Loads a Sparrow sprite along with its untrimmed `[frame_width, frame_height]` so callers
/// using `Anchor::CENTER` + `current_frame_offset()` can position it from Flixel top-left coords.
/// Starts loading the texture of the Sparrow atlas at `rel_path` (with or without `.png`),
/// the same image [`load_sparrow_sprite_with_size`] uses; `None` when the file is missing.
pub(crate) fn load_sparrow_texture(
    mods: &ModRegistry,
    asset_server: &AssetServer,
    rel_path: &str,
) -> Option<Handle<Image>> {
    let img_path = mods
        .resolve_file(rel_path)
        .or_else(|| mods.resolve_file(&format!("{rel_path}.png")))?;
    Some(load_atlas_texture(mods, asset_server, &img_path))
}

fn load_atlas_texture(
    mods: &ModRegistry,
    asset_server: &AssetServer,
    img_path: &std::path::Path,
) -> Handle<Image> {
    crate::core::render::texture_quality::load_texture(
        asset_server,
        mods.to_asset_server_path(img_path),
        crate::core::render::texture_quality::TextureLoad::atlas(false),
    )
}

pub fn load_sparrow_sprite_with_size(
    mods: &ModRegistry,
    asset_server: &AssetServer,
    layouts: &mut Assets<TextureAtlasLayout>,
    rel_path: &str,
    anims: &[BaseAnimationData],
) -> Option<(Sprite, AnimationController, [f32; 2])> {
    let img_path = mods
        .resolve_file(rel_path)
        .or_else(|| mods.resolve_file(&format!("{rel_path}.png")))?;
    let xml_path = img_path.with_extension("xml");
    let atlas = SparrowAtlas::from_file(&xml_path).ok()?;
    let untrimmed_size = atlas
        .frames
        .first()
        .map(|f| {
            let (uw, uh) = if f.rotated {
                (f.height, f.width)
            } else {
                (f.width, f.height)
            };
            [f.frame_width.max(uw) as f32, f.frame_height.max(uh) as f32]
        })
        .unwrap_or([0.0, 0.0]);
    let (layout, indices) = atlas.build_layout();
    let mut controller = AnimationController::default();
    add_sparrow_animations(&atlas, &indices, &mut controller, anims);
    if let Some(first) = anims.first()
        && controller.has_animation(&first.name)
    {
        controller.play(&first.name, true, false, 0);
    }
    let initial_idx = controller.current_atlas_index().unwrap_or(0);
    let tex = load_atlas_texture(mods, asset_server, &img_path);
    let sprite = Sprite::from_atlas_image(
        tex,
        TextureAtlas {
            layout: layouts.add(layout),
            index: initial_idx,
        },
    );
    Some((sprite, controller, untrimmed_size))
}

#[allow(clippy::too_many_arguments)]
pub fn tick_menu_shared_system(
    time: Res<Time>,
    mut commands: Commands,
    mods: Option<Res<ModRegistry>>,
    asset_server: Option<Res<AssetServer>>,
    preferences: Option<Res<crate::core::preferences::UserPreferences>>,
    mut app_scene: ResMut<AppScene>,
    mut shared: ResMut<MenuSharedState>,
    mut sinks: Query<&mut AudioSink, With<MenuMusicAudio>>,
    mut flashes: Query<(&mut Sprite, &mut Visibility, &mut Transform), With<MenuFlashVisual>>,
    cams: Query<
        &Transform,
        (
            With<Camera2d>,
            With<IsDefaultUiCamera>,
            Without<MenuFlashVisual>,
        ),
    >,
) {
    if shared.pending_heap_trim_frames > 0 {
        shared.pending_heap_trim_frames -= 1;
        if shared.pending_heap_trim_frames == 0 {
            let _ = trim_process_heap();
        }
    }
    if app_scene.current != ActiveScene::Play {
        if let (Some(mods), Some(asset_server)) = (mods.as_deref(), asset_server.as_deref()) {
            shared.ensure_menu_sfx_cached(mods, asset_server);
        }
    } else if !shared.menu_sfx_cache.is_empty() {
        shared.clear_menu_sfx_cache();
    }
    let dt = time.delta_secs().min(0.1);

    if shared.music_entity.is_some() {
        shared.elapsed_s += f64::from(dt * shared.music_pitch);
        if (shared.music_volume - shared.target_volume).abs() > 1e-4 {
            let step = shared.fade_rate * dt;
            if shared.music_volume < shared.target_volume {
                shared.music_volume = (shared.music_volume + step).min(shared.target_volume);
            } else {
                shared.music_volume = (shared.music_volume - step).max(shared.target_volume);
            }
        }
        let elapsed_ms = shared.elapsed_s * 1000.0;
        shared.conductor_update = shared.conductor.update(elapsed_ms);
        let desired = shared.music_volume.max(0.0);
        for mut sink in &mut sinks {
            if (sink.volume().to_linear() - desired).abs() > 1e-4 {
                sink.set_volume(Volume::Linear(desired));
            }
            if (sink.speed() - shared.music_pitch).abs() > 1e-4 {
                sink.set_speed(shared.music_pitch);
            }
        }
    } else {
        shared.conductor_update = Default::default();
    }

    if shared.flash_entity.is_none() {
        let ent = commands
            .spawn((
                Sprite::from_color(
                    Color::srgba(1.0, 1.0, 1.0, 0.0),
                    Vec2::new(SCREEN_WIDTH * 4.0, SCREEN_HEIGHT * 4.0),
                ),
                Anchor::CENTER,
                Transform::from_xyz(0.0, 0.0, 900.0),
                Visibility::Hidden,
                MenuFlashVisual,
            ))
            .id();
        shared.flash_entity = Some(ent);
    }

    let cam_pos = cams.iter().next().map_or(Vec3::ZERO, |tf| {
        Vec3::new(tf.translation.x, tf.translation.y, 900.0)
    });

    let mut overlay_color: Option<Color> = None;
    if shared.fade_out_timer_s > 0.0 && shared.pending_scene.is_some() {
        shared.fade_out_timer_s = (shared.fade_out_timer_s - dt).max(0.0);
        let prog = 1.0 - (shared.fade_out_timer_s / shared.fade_out_dur_s.max(0.01));
        overlay_color = Some(Color::srgba(0.0, 0.0, 0.0, prog.clamp(0.0, 1.0)));
        if shared.fade_out_timer_s <= 0.0
            && let Some(target) = shared.pending_scene.take()
        {
            if target == ActiveScene::Play {
                shared.stop_menu_music(&mut commands);
            }
            app_scene.current = target;
            shared.pending_fade_in_black = true;
            shared.fade_out_dur_s = 0.35;
            shared.fade_out_timer_s = 0.35;
        }
    } else if shared.pending_fade_in_black {
        shared.fade_out_timer_s = (shared.fade_out_timer_s - dt).max(0.0);
        let a = (shared.fade_out_timer_s / shared.fade_out_dur_s.max(0.01)).clamp(0.0, 1.0);
        overlay_color = Some(Color::srgba(0.0, 0.0, 0.0, a));
        if shared.fade_out_timer_s <= 0.0 {
            shared.pending_fade_in_black = false;
        }
    } else if shared.flash_timer_s > 0.0 {
        shared.flash_timer_s = (shared.flash_timer_s - dt).max(0.0);
        let flash_scale = if preferences
            .as_deref()
            .is_none_or(|p| p.snapshot().flashing_lights)
        {
            1.0
        } else {
            0.25
        };
        let a =
            ((shared.flash_timer_s / shared.flash_dur_s.max(0.01)) * flash_scale).clamp(0.0, 1.0);
        let c = shared.flash_color;
        overlay_color = Some(Color::srgba(c[0], c[1], c[2], a));
    }

    for (mut spr, mut vis, mut tf) in &mut flashes {
        tf.translation = cam_pos;
        if let Some(col) = overlay_color {
            spr.color = col;
            *vis = Visibility::Visible;
        } else {
            *vis = Visibility::Hidden;
        }
    }
}

/// True on the frame the app leaves PlayState (to the menus or the title screen).
pub(crate) fn left_play_scene(previous: Option<ActiveScene>, current: ActiveScene) -> bool {
    previous == Some(ActiveScene::Play) && current != ActiveScene::Play
}

/// Drops Bevy's glyph atlases when leaving PlayState.
///
/// `FontAtlasSet` keeps one 512x512 RGBA atlas (1 MiB, CPU copy kept so glyphs can be added)
/// per font, size and style for the whole session, so the sizes and glyphs a song or mod drew
/// (lyrics, script text, mod fonts) stayed in memory in the menus. Every `TextLayout` is
/// marked changed so the text still on screen is laid out and rasterized again this frame
/// instead of pointing at the dropped atlases.
pub(crate) fn clear_glyph_atlases_on_play_exit(
    app_scene: Res<AppScene>,
    mut previous: Local<Option<ActiveScene>>,
    font_atlases: Option<ResMut<bevy::text::FontAtlasSet>>,
    mut layouts: Query<&mut TextLayout>,
) {
    let current = app_scene.current;
    let leaving = left_play_scene(*previous, current);
    *previous = Some(current);
    if !leaving {
        return;
    }
    let Some(mut font_atlases) = font_atlases else {
        return;
    };
    font_atlases.clear();
    for mut layout in &mut layouts {
        layout.set_changed();
    }
}

pub struct MenuSharedPlugin;

impl Plugin for MenuSharedPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MenuSharedState>()
            .init_resource::<crate::ui::freeplay_preview::FreeplayPreviewState>()
            .add_systems(
                Update,
                (
                    tick_menu_shared_system,
                    crate::ui::freeplay_preview::tick_freeplay_preview_system,
                    clear_glyph_atlases_on_play_exit,
                    // Menu sprite effects work in every scene; tweens move sprites before the
                    // screens place them.
                    (
                        crate::ui::tween::step_flx_tweens,
                        crate::ui::trail::update_sprite_trails,
                        crate::ui::sprite_fx::sync_menu_sprite_fx,
                    )
                        .chain()
                        .before(crate::ui::results::ResultsSystems),
                ),
            );
    }
}
