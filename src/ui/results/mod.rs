//! Results screen shown at the end of a story level, a Freeplay song or a song launched from
//! flags: rank, score, tallies, clear percent, the playable character's animation and music
//! for the rank, then a sticker transition back to the menus.

pub(crate) mod character;
pub mod data;
pub(crate) mod sprites;

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use crate::animations::AnimationController;
use crate::core::audio::backend::prelude::*;
use crate::core::audio::backend::{
    AudioPlayer, AudioSink, AudioSource, PlaybackMode, PlaybackSettings, Volume,
};
use crate::input::{Action, Controls};
use crate::mods::ModRegistry;
use crate::play::characters::spawn::CompositeAffine2d;
use crate::play::hud::judgement::{ClearRank, Tallies};
use crate::ui::menu_shared::{
    ActiveScene, AppScene, MenuReturnScreen, MenuSharedState, flixel_to_bevy_tl, play_menu_sfx,
};
use crate::ui::stickers::{StickerRng, StickerTransition, png_size};
use crate::utils::constants::{SCREEN_HEIGHT, SCREEN_WIDTH};
use crate::utils::easing::EaseKind;

use character::CharacterAnim;
use data::RankTiming;
use sprites::{FlxImage, FlxSparrow, SparrowSheet};

/// Everything the results screen spawns; despawned when it closes.
#[derive(Component)]
pub(crate) struct ResultsEntity;

/// Results sprites placed directly by the screen (song title glyphs, rank text, backgrounds).
#[derive(Component)]
pub(crate) struct ResultsFree;

#[derive(Component)]
struct ResultsMusic;

pub(crate) type SparrowQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut FlxSparrow,
        &'static mut AnimationController,
        &'static mut Visibility,
    ),
>;
type ImageQuery<'w, 's> =
    Query<'w, 's, (&'static mut FlxImage, &'static mut Visibility), Without<FlxSparrow>>;
type FreeQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Sprite,
        &'static mut Transform,
        &'static mut Visibility,
    ),
    (With<ResultsFree>, Without<FlxSparrow>, Without<FlxImage>),
>;
pub(crate) type PieceQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Sprite,
        &'static mut Transform,
        &'static mut Visibility,
        &'static mut CompositeAffine2d,
    ),
    (Without<FlxSparrow>, Without<FlxImage>, Without<ResultsFree>),
>;

/// What the screen shows, filled by the play scene when a song or level ends.
#[derive(Debug, Clone, Default)]
pub struct ResultsParams {
    pub story_mode: bool,
    /// `<song> by <artist>` or the level name.
    pub title: String,
    pub song_id: String,
    pub difficulty: String,
    pub variation: String,
    /// Stage character the player played (chart `players`).
    pub character_id: String,
    /// Playable character a script chose (`set_results_character`).
    pub results_character: Option<String>,
    pub score: i64,
    pub tallies: Tallies,
    /// osu!lazer accuracy, which replaces V-Slice's clear percent with osu!lazer scoring.
    pub lazer_accuracy: Option<data::LazerAccuracy>,
    /// The song's `stickerPack`.
    pub song_sticker_pack: Option<String>,
    /// A gameplay script's `set_sticker_pack`.
    pub script_sticker_pack: Option<String>,
    /// Shows `NEW HIGHSCORE`: the score beat the saved one.
    pub new_highscore: bool,
    /// Rank of the score saved before this play, if any.
    pub previous_rank: Option<ClearRank>,
    /// Replay of the song just played; `R` plays it.
    pub replay: Option<std::path::PathBuf>,
}

/// Results waiting for the screen to open.
#[derive(Resource, Default)]
pub struct ResultsRequest {
    pub pending: Option<ResultsParams>,
}

/// Values scripts see in the menu hooks while the screen is open.
#[derive(Debug, Clone)]
pub struct ResultsSummary {
    pub params: ResultsParams,
    pub rank: ClearRank,
    pub clear_percent: u32,
    pub character: String,
}

const SONG_FONT: &str = "ui/fonts/tardling.png";
const SONG_FONT_LETTERS: &str =
    "AaBbCcDdEeFfGgHhiIJjKkLlMmNnOoPpQqRrSsTtUuVvWwXxYyZz:1234567890().-";
const GLYPH_SIZE: [f32; 2] = [49.0, 61.0];
const GLYPH_ADVANCE: f32 = 49.0 - 15.0;
const FONT_COLUMNS: usize = 10;
const TITLE_ANGLE_DEG: f32 = -4.4;
const DIFFICULTY_X: f32 = 555.0;
/// Title, difficulty and clear percent are cut left of these screen x.
const TITLE_MASK_X: f32 = 520.0;
const DIFFICULTY_MASK_X: f32 = DIFFICULTY_X - 30.0;
const DROP_Y: f32 = 122.0;
const TOP_BAR_HEIGHT: f32 = 148.0;
const SCROLL_ROWS: usize = 12;
const SCROLL_ANGLE_DEG: f32 = -3.8;
const SCROLL_SPACING: f32 = 10.0;
const VERTICAL_SPACING: f32 = 30.0;
const HIGHSCORE_SHEET: &str = "ui/results/interface/highscore-new";
const HIGHSCORE_ANIM: &str = "new";
const HIGHSCORE_TOP_LEFT: [f32; 2] = [44.0, 557.0];
/// Frame the `NEW HIGHSCORE` animation loops back to once it has played.
const HIGHSCORE_LOOP_FRAME: usize = 16;
const SCROLL_SFX: &str = "ui/main-menu/scroll-menu.ogg";
const CONFIRM_SFX: &str = "ui/main-menu/confirm-menu.ogg";
/// Sprite colour that turns a sprite white for the clear percent flash.
const FLASH_WHITE: Color = Color::LinearRgba(LinearRgba::new(16.0, 16.0, 16.0, 1.0));

/// `zIndex` to a z: everything above the scrolling rank text (z 0.5) and the background (0).
fn z_of(z_index: i32) -> f32 {
    1.0 + z_index as f32 * 0.01
}

fn ease(kind: EaseKind, t: f32) -> f32 {
    kind.eval(f64::from(t.clamp(0.0, 1.0))) as f32
}

/// Fraction of a tween of `dur_s` started at `start_s`, `None` before it starts.
fn progress(now_s: f32, start_s: f32, dur_s: f32) -> Option<f32> {
    (now_s >= start_s).then(|| ((now_s - start_s) / dur_s.max(1e-4)).min(1.0))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cue {
    ResultsAnim,
    SoundSystem,
    Ratings,
    ScorePopin,
    Score,
    Characters,
    RankText,
    Music,
}

/// One animated part that appears once at a time and plays a single animation.
struct OneShot {
    entity: Entity,
    anim: &'static str,
    cue: Cue,
}

struct ScoreDigit {
    entity: Entity,
    digit: u8,
    glow: bool,
    started: bool,
    replayed: bool,
    final_digit: u8,
    start_s: Option<f32>,
    ticks: u32,
    tween_start_s: Option<f32>,
    final_delay_s: f32,
    replay_at_s: Option<f32>,
}

struct TallyCounter {
    needed: u32,
    show_s: f32,
    digits: Vec<Entity>,
}

struct PercentCounter {
    small: bool,
    pos: [f32; 2],
    number: u32,
    text: Entity,
    /// Digit sprites and whether each uses the right-hand variant.
    digits: Vec<(Entity, bool)>,
    color: Color,
    visible: bool,
}

/// The title, difficulty and small clear percent that drop in and scroll away.
struct Marquee {
    cycle_s: f32,
    timer_s: f32,
    auto_scroll: bool,
    moving: bool,
    speed_tween_s: Option<f32>,
    base_speed: Vec2,
    title: Vec2,
    title_width: f32,
    difficulty: Vec2,
    difficulty_size: [f32; 2],
    small: Vec2,
    small_height: f32,
    drops: [Option<(f32, f32, f32)>; 3],
}

impl Marquee {
    fn start_cycle(&mut self, now_s: f32, timer_s: f32, auto_scroll: bool) {
        self.cycle_s = now_s;
        self.timer_s = timer_s;
        self.auto_scroll = auto_scroll;
        self.moving = false;
        self.speed_tween_s = None;
        self.difficulty = Vec2::new(DIFFICULTY_X, -self.difficulty_size[1]);
        self.small = Vec2::new(
            self.difficulty.x + self.difficulty_size[0] + 60.0,
            -self.small_height,
        );
        let fudge = -(self.title_width * 0.5) * TITLE_ANGLE_DEG.to_radians().sin() - 10.0;
        self.title = Vec2::new(self.small.x + 94.0, -GLYPH_SIZE[1]);
        self.drops = [
            Some((now_s + 0.8, self.difficulty.y, DROP_Y)),
            Some((now_s + 0.85, self.small.y, DROP_Y - 5.0)),
            Some((now_s + 0.9, self.title.y, DROP_Y - 25.0 - fudge)),
        ];
    }

    fn update(&mut self, now_s: f32, dt: f32) {
        for (i, drop) in self.drops.iter_mut().enumerate() {
            let Some((start, from, to)) = *drop else {
                continue;
            };
            let Some(p) = progress(now_s, start, 0.5) else {
                continue;
            };
            let y = from + (to - from) * ease(EaseKind::ExpoOut, p);
            match i {
                0 => self.difficulty.y = y,
                1 => self.small.y = y,
                _ => self.title.y = y,
            }
            if p >= 1.0 {
                *drop = None;
            }
        }
        if self.speed_tween_s.is_none() && now_s >= self.cycle_s + self.timer_s {
            self.speed_tween_s = Some(now_s);
            self.moving = self.moving || self.auto_scroll;
        }
        if self.moving {
            let speed = match self.speed_tween_s {
                Some(start) => {
                    self.base_speed
                        * ease(EaseKind::QuadIn, progress(now_s, start, 0.7).unwrap_or(0.0))
                }
                None => self.base_speed,
            };
            let step = speed * 60.0 * dt;
            self.title += step;
            self.difficulty += step;
            self.small += step;
            if self.title.x + self.title_width < 100.0 {
                self.start_cycle(now_s, 3.0, true);
            }
        }
    }
}

enum Music {
    Waiting,
    Intro { entity: Entity, loop_path: String },
    Playing,
    Off,
}

struct Exit {
    since_s: f32,
    /// A personal best returning to Freeplay fades to black instead of the stickers
    /// (`ResultState`: no transition, `camera.fade` over 0.5 s); the black sprite.
    fade: Option<Entity>,
    /// Leaving to play this replay instead of returning to the menu.
    replay: Option<std::sync::Arc<crate::play::replay::LoadedReplay>>,
}

/// The open results screen.
#[derive(Resource, Default)]
pub struct ResultsScreen {
    state: Option<Box<ScreenState>>,
}

impl ResultsScreen {
    /// What scripts see, while the screen is open.
    pub fn summary(&self) -> Option<&ResultsSummary> {
        self.state.as_ref().map(|s| &s.summary)
    }
}

struct ScreenState {
    summary: ResultsSummary,
    timing: RankTiming,
    clear_target: u32,
    now_s: f32,
    fired: Vec<Cue>,
    one_shots: Vec<OneShot>,
    /// `NEW HIGHSCORE` sprite, when the score beat the saved one.
    highscore: Option<Entity>,
    bg_flash: Entity,
    bg_flash_tween: Option<(f32, f32)>,
    top_bar: Entity,
    difficulty: Entity,
    title_glyphs: Vec<(Entity, usize, f32)>,
    marquee: Marquee,
    score_digits: Vec<ScoreDigit>,
    score_sheet_start: usize,
    tallies: Vec<TallyCounter>,
    big_percent: Option<PercentCounter>,
    big_percent_last: u32,
    big_percent_done: bool,
    small_percent: PercentCounter,
    percent_sheets: Option<[SparrowSheet; 3]>,
    characters: Vec<CharacterAnim>,
    rank_text: Option<RankText>,
    music: Music,
    music_dir: String,
    exit: Option<Exit>,
    sticker_pack: String,
    return_screen: MenuReturnScreen,
    /// Replay of the song, played with the restart key.
    replay: Option<std::path::PathBuf>,
}

struct RankText {
    start_s: f32,
    rows: Vec<(Entity, usize, i32)>,
    column: Vec<(Entity, i32)>,
    scroll_size: [f32; 2],
    text_size: [f32; 2],
}

#[derive(SystemParam)]
struct ResultsAssets<'w> {
    mods: Res<'w, ModRegistry>,
    asset_server: Res<'w, AssetServer>,
    layouts: ResMut<'w, Assets<TextureAtlasLayout>>,
    images: ResMut<'w, Assets<Image>>,
    preferences: Option<Res<'w, crate::core::preferences::UserPreferences>>,
    look: Option<Res<'w, crate::ui::menu_scripts::MenuScriptLook>>,
}

#[derive(SystemParam)]
struct ResultsQueries<'w, 's> {
    sparrows: SparrowQuery<'w, 's>,
    images: ImageQuery<'w, 's>,
    free: FreeQuery<'w, 's>,
    pieces: PieceQuery<'w, 's>,
    music: Query<'w, 's, (Entity, Option<&'static mut AudioSink>), With<ResultsMusic>>,
    owned: Query<'w, 's, Entity, With<ResultsEntity>>,
}

#[allow(clippy::too_many_arguments)] // Bevy system: one parameter per resource it uses.
fn tick_results_system(
    time: Res<Time>,
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    controls: Res<Controls>,
    mut app_scene: ResMut<AppScene>,
    mut shared: Option<ResMut<MenuSharedState>>,
    mut request: ResMut<ResultsRequest>,
    mut screen: ResMut<ResultsScreen>,
    mut stickers: ResMut<StickerTransition>,
    mut freeplay_model: Option<ResMut<crate::ui::freeplay::FreeplayModel>>,
    mut assets: ResultsAssets,
    mut q: ResultsQueries,
) {
    if app_scene.current != ActiveScene::Results {
        if screen.state.is_some() {
            close_screen(&mut commands, &mut screen, &q.owned);
        }
        return;
    }
    if screen.state.is_none() {
        let Some(params) = request.pending.take() else {
            app_scene.current = ActiveScene::MainMenu;
            return;
        };
        let replay_key = controls.keys_for(Action::Reset).first().copied();
        screen.state = Some(Box::new(open_screen(
            &mut commands,
            &mut assets,
            params,
            replay_key,
        )));
    }
    let Some(state) = screen.state.as_deref_mut() else {
        return;
    };
    let dt = time.delta_secs().min(0.1);

    if let Some(exit) = &state.exit {
        let since = state.now_s - exit.since_s;
        let exit_replay = exit.replay.clone();
        let fade = exit.fade;
        state.now_s += dt;
        fade_music_out(state, since, &mut commands, &assets, &mut q);
        if let Some(black) = fade {
            let alpha = (since / RANK_FADE_S).clamp(0.0, 1.0);
            commands.entity(black).insert(Sprite::from_color(
                Color::BLACK.with_alpha(alpha),
                Vec2::splat(8000.0),
            ));
        }
        let done = match fade {
            Some(_) => since >= RANK_FADE_S,
            None => stickers.take_covered() || !stickers.is_active(),
        };
        if done {
            if exit_replay.is_none()
                && state.return_screen == MenuReturnScreen::FreeplaySelect
                && let Some(model) = freeplay_model.as_deref_mut()
            {
                let rank = state.summary.rank;
                model.pending_return = Some(crate::ui::freeplay::FreeplayReturnParams {
                    song_id: state.summary.params.song_id.clone(),
                    difficulty: state.summary.params.difficulty.clone(),
                    rank,
                    // V-Slice slams the rank only for a personal best; otherwise Freeplay
                    // opens with its normal intro.
                    play_rank_anim: state.summary.params.new_highscore,
                    old_rank: state.summary.params.previous_rank,
                });
            }
            app_scene.return_screen = state.return_screen;
            app_scene.started_from_cli = false;
            app_scene.current = match exit_replay {
                Some(replay) => {
                    app_scene.pending_launch = Some(replay_launch(replay));
                    ActiveScene::Play
                }
                None => ActiveScene::MainMenu,
            };
            close_screen(&mut commands, &mut screen, &q.owned);
            if fade.is_none() {
                stickers.uncover();
            }
            if let Some(shared) = shared.as_deref_mut() {
                shared.request_heap_trim();
            }
        }
        return;
    }

    state.now_s += dt;
    step_screen(state, dt, &mut commands, &mut assets, &mut q);

    let mut replay = None;
    if let Some(path) = &state.replay
        && controls.just_pressed(&keys, Action::Reset)
    {
        match crate::play::replay::load_replay_file(path) {
            Ok(loaded) => replay = Some(loaded),
            Err(err) => crate::core::missing_assets::report_user_file(path, err),
        }
    }
    let accept = controls.just_pressed(&keys, Action::Accept)
        || controls.just_pressed(&keys, Action::Pause)
        || keys.just_pressed(KeyCode::Enter)
        || replay.is_some();
    if accept {
        let rank_fade = replay.is_none()
            && state.return_screen == MenuReturnScreen::FreeplaySelect
            && state.summary.params.new_highscore;
        let fade = rank_fade.then(|| {
            commands
                .spawn((
                    Sprite::from_color(Color::BLACK.with_alpha(0.0), Vec2::splat(8000.0)),
                    Transform::from_xyz(0.0, 0.0, 950.0),
                    ResultsEntity,
                ))
                .id()
        });
        state.exit = Some(Exit {
            since_s: state.now_s,
            fade,
            replay,
        });
        if matches!(state.music, Music::Intro { .. }) {
            // The loop does not start once the intro fades out.
            state.music = Music::Playing;
        }
        let pack = assets
            .look
            .as_deref()
            .and_then(|l| l.sticker_pack())
            .map_or_else(|| state.sticker_pack.clone(), str::to_string);
        if fade.is_none() {
            stickers.start(&mut commands, &assets.mods, &assets.asset_server, &pack);
        }
    }
}

/// `ResultState`'s fade to black before a new rank slams in Freeplay.
const RANK_FADE_S: f32 = 0.5;

/// Launch that plays `replay`'s song with the recorded input.
fn replay_launch(
    replay: std::sync::Arc<crate::play::replay::LoadedReplay>,
) -> crate::ui::menu_shared::PendingSongLaunch {
    let header = &replay.replay.header;
    crate::ui::menu_shared::PendingSongLaunch {
        song_id: header.song_id.clone(),
        difficulty: header.difficulty.clone(),
        variation: header.variation.clone(),
        story_mode: false,
        playlist_songs: Vec::new(),
        level_title: None,
        level_id: None,
        replay: Some(replay),
    }
}

fn close_screen(
    commands: &mut Commands,
    screen: &mut ResultsScreen,
    owned: &Query<Entity, With<ResultsEntity>>,
) {
    for entity in owned {
        commands.entity(entity).despawn();
    }
    screen.state = None;
}

fn naughty(assets: &ResultsAssets) -> bool {
    assets
        .preferences
        .as_deref()
        .is_none_or(|p| p.snapshot().naughtyness)
}

/// Difficulty image of a difficulty id (`pico-hard` → `hard`).
fn difficulty_image(mods: &ModRegistry, difficulty: &str) -> String {
    let diff = difficulty
        .rsplit('-')
        .next()
        .unwrap_or(difficulty)
        .to_ascii_lowercase();
    let path = format!("ui/results/difficulty/{diff}.png");
    if mods.file_exists(&path) {
        path
    } else {
        "ui/results/difficulty/normal.png".to_string()
    }
}

fn spawn_image(
    commands: &mut Commands,
    assets: &ResultsAssets,
    rel: &str,
    top_left: [f32; 2],
    z: f32,
    visible: bool,
) -> (Entity, [f32; 2]) {
    let size = assets
        .mods
        .resolve_file(rel)
        .and_then(|p| png_size(&p))
        .unwrap_or([1.0, 1.0]);
    let texture = load_plain(assets, rel);
    let entity = commands
        .spawn((
            Sprite::from_image(texture),
            Transform::from_xyz(0.0, 0.0, z),
            if visible {
                Visibility::Visible
            } else {
                Visibility::Hidden
            },
            FlxImage {
                top_left,
                size,
                z,
                color: Color::WHITE,
                clip_left_x: None,
            },
            ResultsEntity,
        ))
        .id();
    (entity, size)
}

fn load_plain(assets: &ResultsAssets, rel: &str) -> Handle<Image> {
    let srv = assets
        .mods
        .resolve_asset_server_path(rel)
        .unwrap_or_else(|| rel.to_string());
    crate::core::render::texture_quality::load_texture(
        &assets.asset_server,
        srv,
        crate::core::render::texture_quality::TextureLoad::PLAIN,
    )
}

/// A vertical two-colour gradient covering the screen.
fn spawn_gradient(
    commands: &mut Commands,
    images: &mut Assets<Image>,
    top: [u8; 3],
    bottom: [u8; 3],
    z: f32,
    visible: bool,
) -> Entity {
    use bevy::asset::RenderAssetUsages;
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    const STEPS: u32 = 64;
    let mut rgba = Vec::with_capacity(STEPS as usize * 4);
    for i in 0..STEPS {
        let t = i as f32 / (STEPS - 1) as f32;
        for c in 0..3 {
            let v = f32::from(top[c]) + (f32::from(bottom[c]) - f32::from(top[c])) * t;
            rgba.push(v.round() as u8);
        }
        rgba.push(255);
    }
    let image = Image::new(
        Extent3d {
            width: 1,
            height: STEPS,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        rgba,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    commands
        .spawn((
            Sprite {
                image: images.add(image),
                custom_size: Some(Vec2::new(SCREEN_WIDTH, SCREEN_HEIGHT)),
                ..default()
            },
            Transform::from_xyz(0.0, 0.0, z),
            if visible {
                Visibility::Visible
            } else {
                Visibility::Hidden
            },
            ResultsFree,
            ResultsEntity,
        ))
        .id()
}

fn spawn_sparrow(
    commands: &mut Commands,
    sheet: &SparrowSheet,
    anims: &[(&str, &str)],
    top_left: [f32; 2],
    z: f32,
) -> Entity {
    spawn_sparrow_playing(commands, sheet, anims, None, top_left, z)
}

/// Like [`spawn_sparrow`], already playing `initial`.
fn spawn_sparrow_playing(
    commands: &mut Commands,
    sheet: &SparrowSheet,
    anims: &[(&str, &str)],
    initial: Option<&str>,
    top_left: [f32; 2],
    z: f32,
) -> Entity {
    let mut ctrl = sheet.controller(anims);
    if let Some(name) = initial {
        ctrl.play(name, true, false, 0);
    }
    commands
        .spawn((
            sheet.sprite(),
            Transform::from_xyz(0.0, 0.0, z),
            Visibility::Hidden,
            ctrl,
            sheet.placement(top_left, z),
            ResultsEntity,
        ))
        .id()
}

const SCORE_ANIMS: [(&str, &str); 12] = [
    ("0", "ZERO DIGITAL"),
    ("1", "ONE DIGITAL"),
    ("2", "TWO DIGITAL"),
    ("3", "THREE DIGITAL"),
    ("4", "FOUR DIGITAL"),
    ("5", "FIVE DIGITAL"),
    ("6", "SIX DIGITAL"),
    ("7", "SEVEN DIGITAL"),
    ("8", "EIGHT DIGITAL"),
    ("9", "NINE DIGITAL"),
    ("10", "DISABLED"),
    ("gone", "GONE"),
];
const TALLY_ANIMS: [(&str, &str); 10] = [
    ("0", "0 small"),
    ("1", "1 small"),
    ("2", "2 small"),
    ("3", "3 small"),
    ("4", "4 small"),
    ("5", "5 small"),
    ("6", "6 small"),
    ("7", "7 small"),
    ("8", "8 small"),
    ("9", "9 small"),
];
const PERCENT_ANIMS: [(&str, &str); 10] = [
    ("0", "number 0 0"),
    ("1", "number 1 0"),
    ("2", "number 2 0"),
    ("3", "number 3 0"),
    ("4", "number 4 0"),
    ("5", "number 5 0"),
    ("6", "number 6 0"),
    ("7", "number 7 0"),
    ("8", "number 8 0"),
    ("9", "number 9 0"),
];
const DIGIT_NAMES: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];

fn digits_of(mut n: u64) -> Vec<u8> {
    let mut out = Vec::new();
    while n > 0 {
        out.push((n % 10) as u8);
        n /= 10;
    }
    if out.is_empty() {
        out.push(0);
    }
    out.reverse();
    out
}

/// Score digits right-aligned in `count` slots; `None` slots stay blank. The number is capped
/// at what `count` digits hold.
pub(crate) fn score_slots(score: i64, count: usize) -> Vec<Option<u8>> {
    let cap = 10_u64.saturating_pow(count as u32).saturating_sub(1);
    let score = u64::try_from(score.max(0)).unwrap_or(0).min(cap);
    let mut slots = vec![None; count];
    if score == 0 {
        return slots;
    }
    for (slot, digit) in slots
        .iter_mut()
        .rev()
        .zip(digits_of(score).into_iter().rev())
    {
        *slot = Some(digit);
    }
    slots
}

/// Positions of a clear percent counter's digits relative to the counter.
pub(crate) fn percent_digit_offsets(count: usize, small: bool) -> Vec<[f32; 2]> {
    let shift: f32 = match count {
        1 => 1.0,
        3 => -1.0,
        _ => 0.0,
    };
    let size = if small { 32.0 } else { 72.0 };
    let rise = if small { -4.0 } else { 0.0 };
    (0..count)
        .map(|i| {
            let k = i as f32 + shift;
            [
                k * size + if small { -24.0 } else { 0.0 },
                k * rise + if small { 0.0 } else { 72.0 },
            ]
        })
        .collect()
}

fn open_screen(
    commands: &mut Commands,
    assets: &mut ResultsAssets,
    params: ResultsParams,
    replay_key: Option<KeyCode>,
) -> ScreenState {
    let mods = assets.mods.clone();
    let replay = params.replay.clone().filter(|_| replay_key.is_some());
    if let (Some(_), Some(key)) = (&replay, replay_key) {
        let font = crate::ui::genesis_style::vcr_font(&mods, &assets.asset_server);
        commands.spawn((
            crate::ui::genesis_style::vcr_text(
                &font,
                format!(
                    "[{}] Watch replay",
                    crate::input::controls::primary_keycode_name(key)
                ),
                24.0,
                Color::WHITE,
                bevy::sprite::Anchor::BOTTOM_RIGHT,
                bevy::text::Justify::Right,
                crate::ui::genesis_style::flx(
                    SCREEN_WIDTH - 20.0,
                    SCREEN_HEIGHT - 16.0,
                    z_of(1400),
                ),
            ),
            crate::ui::text_outline::TextOutline::black(2.0),
            ResultsEntity,
        ));
    }
    let rank = data::results_rank_with(&params.tallies, params.lazer_accuracy);
    let timing = data::rank_timing(rank);
    let clear_target = data::clear_percent_with(&params.tallies, params.lazer_accuracy);
    let character = params
        .results_character
        .clone()
        .filter(|c| !c.trim().is_empty())
        .unwrap_or_else(|| data::results_character_id(&mods, &params.character_id));
    let character_data = data::load_playable_character(&mods, &character);
    let mut rng = StickerRng::from_time();

    // Background and flash gradients.
    spawn_gradient(
        commands,
        &mut assets.images,
        [0xFE, 0xCC, 0x5C],
        [0xFD, 0xC0, 0x5C],
        0.0,
        true,
    );
    let bg_flash = spawn_gradient(
        commands,
        &mut assets.images,
        [0xFF, 0xF1, 0xA6],
        [0xFF, 0xF1, 0xBE],
        z_of(20),
        false,
    );

    let mut eps = 0.0_f32;
    let mut z = |z_index: i32| {
        eps += 0.0001;
        z_of(z_index) + eps
    };
    let mut one_shots = Vec::new();
    let layouts = &mut assets.layouts;
    let load = |layouts: &mut Assets<TextureAtlasLayout>, rel: &str| {
        SparrowSheet::load(&mods, &assets.asset_server, layouts, rel)
    };
    for (rel, anim, prefix, top_left, z_index, cue) in [
        (
            "ui/results/interface/sound-system",
            "idle",
            "sound system",
            [-15.0, -180.0],
            1100,
            Cue::SoundSystem,
        ),
        (
            "ui/results/interface/results",
            "result",
            "results instance 1",
            [SCREEN_WIDTH - 1480.0, -10.0],
            1200,
            Cue::ResultsAnim,
        ),
        (
            "ui/results/interface/ratings-popin",
            "idle",
            "Categories",
            [-135.0, 135.0],
            1200,
            Cue::Ratings,
        ),
        (
            "ui/results/interface/score-popin",
            "score",
            "tally score",
            [-180.0, 515.0],
            1200,
            Cue::ScorePopin,
        ),
    ] {
        if let Some(sheet) = load(layouts, rel) {
            let entity = spawn_sparrow(commands, &sheet, &[(anim, prefix)], top_left, z(z_index));
            one_shots.push(OneShot { entity, anim, cue });
        }
    }
    // `NEW HIGHSCORE`, shown at the rank's highscore time (`ResultState.highscoreNew`).
    let highscore = if params.new_highscore {
        load(layouts, HIGHSCORE_SHEET).map(|sheet| {
            spawn_sparrow(
                commands,
                &sheet,
                &[(HIGHSCORE_ANIM, "highscoreAnim0")],
                HIGHSCORE_TOP_LEFT,
                z(1200),
            )
        })
    } else {
        None
    };

    // Difficulty, title and the small clear percent that drop in together.
    let diff_path = difficulty_image(&mods, &params.difficulty);
    let (difficulty, difficulty_size) = spawn_image(
        commands,
        assets,
        &diff_path,
        [DIFFICULTY_X, -100.0],
        z(1000),
        true,
    );
    commands.entity(difficulty).insert(FlxImage {
        top_left: [DIFFICULTY_X, -difficulty_size[1]],
        size: difficulty_size,
        z: z(1000),
        color: Color::WHITE,
        clip_left_x: Some(DIFFICULTY_MASK_X),
    });
    let font = load_plain(assets, SONG_FONT);
    let title_z = z(1000);
    let title_glyphs: Vec<(Entity, usize, f32)> = params
        .title
        .chars()
        .enumerate()
        .filter_map(|(i, ch)| {
            let cell = SONG_FONT_LETTERS.chars().position(|c| c == ch)?;
            let entity = commands
                .spawn((
                    Sprite::from_image(font.clone()),
                    Transform::from_xyz(0.0, 0.0, title_z),
                    Visibility::Hidden,
                    ResultsFree,
                    ResultsEntity,
                ))
                .id();
            Some((entity, cell, i as f32 * GLYPH_ADVANCE))
        })
        .collect();
    let title_chars = params.title.chars().count() as f32;
    let title_width = if title_chars > 0.0 {
        title_chars * GLYPH_ADVANCE + (GLYPH_SIZE[0] - GLYPH_ADVANCE)
    } else {
        0.0
    };

    let (top_bar, _) = spawn_image(
        commands,
        assets,
        "ui/results/interface/top-bar-black.png",
        [0.0, -TOP_BAR_HEIGHT],
        z(1010),
        true,
    );

    // Score: ten digital digits.
    let layouts = &mut assets.layouts;
    let mut score_digits = Vec::new();
    let mut score_sheet_start = 10;
    if let Some(sheet) = load(layouts, "ui/results/interface/score-digital-numbers") {
        let slots = score_slots(params.score, 10);
        score_sheet_start = slots.iter().position(Option::is_some).unwrap_or(10);
        let score_z = z(1200);
        for (i, slot) in slots.iter().enumerate() {
            // The original group adds its own position to each digit's.
            let initial = if slot.is_some() { "gone" } else { "10" };
            let entity = spawn_sparrow_playing(
                commands,
                &sheet,
                &SCORE_ANIMS,
                Some(initial),
                [35.0 * 2.0 + 65.0 * i as f32, 305.0 * 2.0],
                score_z,
            );
            score_digits.push(ScoreDigit {
                entity,
                digit: 10,
                glow: true,
                started: false,
                replayed: false,
                final_digit: slot.unwrap_or(10),
                start_s: None,
                ticks: 0,
                tween_start_s: None,
                final_delay_s: 0.0,
                replay_at_s: None,
            });
        }
    }

    // Tallies: notes hit, max combo, then each judgement.
    let t = &params.tallies;
    let wide = t.total_notes_hit >= 1000;
    let tally_rows: [(u32, f32, f32, Option<[u8; 3]>); 7] = [
        (
            t.total_notes_hit,
            if wide { 345.0 } else { 375.0 },
            150.0,
            None,
        ),
        (t.max_combo, if wide { 345.0 } else { 375.0 }, 200.0, None),
        (t.sick, 230.0, 277.0, Some([0x89, 0xE5, 0x9E])),
        (t.good, 210.0, 331.0, Some([0x89, 0xC9, 0xE5])),
        (t.bad, 190.0, 385.0, Some([0xE6, 0xCF, 0x8A])),
        (t.shit, 220.0, 439.0, Some([0xE6, 0x8C, 0x8A])),
        (t.missed, 260.0, 493.0, Some([0xC6, 0x8A, 0xE6])),
    ];
    let mut tallies = Vec::new();
    if let Some(sheet) = load(layouts, "ui/results/interface/tallie-number") {
        let tally_z = z(1200);
        for (ind, (needed, x, y, color)) in tally_rows.into_iter().enumerate() {
            let digits = (0..digits_of(u64::from(needed)).len())
                .map(|i| {
                    let entity = spawn_sparrow(
                        commands,
                        &sheet,
                        &TALLY_ANIMS,
                        [x + 43.0 * i as f32, y],
                        tally_z,
                    );
                    if let Some([r, g, b]) = color {
                        commands.entity(entity).insert(FlxSparrow {
                            color: Color::srgb_u8(r, g, b),
                            ..sheet.placement([x + 43.0 * i as f32, y], tally_z)
                        });
                    }
                    entity
                })
                .collect();
            tallies.push(TallyCounter {
                needed,
                show_s: 1.2 + 0.3 * ind as f32,
                digits,
            });
        }
    }

    // Clear percent counters share three digit sheets.
    let percent_sheets = [
        load(layouts, "ui/results/clear-percent/number-left"),
        load(layouts, "ui/results/clear-percent/number-right"),
        load(layouts, "ui/results/clear-percent/number-small"),
    ];
    let percent_sheets = match percent_sheets {
        [Some(left), Some(right), Some(small)] => Some([left, right, small]),
        _ => {
            warn!("[Results] clear percent sheets not found");
            None
        }
    };
    let (small_text, small_text_size) = spawn_image(
        commands,
        assets,
        "ui/results/clear-percent/percent-small.png",
        [0.0, 0.0],
        z(1000),
        false,
    );
    let small_height = small_text_size[1].max(
        percent_sheets
            .as_ref()
            .map_or(0.0, |sheets| sheets[2].canvas[1]),
    );
    let small_percent = PercentCounter {
        small: true,
        pos: [0.0, 0.0],
        number: clear_target,
        text: small_text,
        digits: Vec::new(),
        color: Color::WHITE,
        visible: false,
    };

    let mut marquee = Marquee {
        cycle_s: 0.0,
        timer_s: 1.0,
        auto_scroll: false,
        moving: false,
        speed_tween_s: None,
        base_speed: Vec2::new(
            -TITLE_ANGLE_DEG.to_radians().cos(),
            -TITLE_ANGLE_DEG.to_radians().sin(),
        ),
        title: Vec2::ZERO,
        title_width,
        difficulty: Vec2::ZERO,
        difficulty_size,
        small: Vec2::ZERO,
        small_height,
        drops: [None; 3],
    };
    marquee.start_cycle(0.0, 1.0, false);

    // The character's animations for the rank.
    let naughty = naughty(assets);
    let mut characters = Vec::new();
    if let Some(results) = character_data.as_ref().and_then(|c| c.results.as_ref()) {
        for anim in results.animations(rank) {
            if !anim.passes_filter(naughty) {
                continue;
            }
            let start = anim.start_frame_label.pick(|| rng.unit() * 100.0);
            let anim_z = z_of(anim.z_index.unwrap_or(500));
            characters.push(CharacterAnim::new(
                commands,
                &mods,
                &assets.asset_server,
                &mut assets.layouts,
                anim.clone(),
                start,
                timing.character_s,
                anim_z,
            ));
        }
    }
    let music_dir = character_data
        .as_ref()
        .and_then(|c| c.results.as_ref())
        .and_then(|r| r.music(rank))
        .map_or_else(
            || data::default_results_music(rank).to_string(),
            str::to_string,
        );
    let sticker_pack = data::resolve_sticker_pack(
        params.script_sticker_pack.as_deref(),
        params.song_sticker_pack.as_deref(),
        character_data
            .as_ref()
            .and_then(|c| c.sticker_pack.as_deref()),
    );
    let return_screen = if params.story_mode {
        MenuReturnScreen::StorySelect
    } else {
        MenuReturnScreen::FreeplaySelect
    };
    let summary = ResultsSummary {
        params,
        rank,
        clear_percent: clear_target,
        character,
    };
    ScreenState {
        summary,
        timing,
        clear_target,
        now_s: 0.0,
        fired: Vec::new(),
        one_shots,
        highscore,
        bg_flash,
        bg_flash_tween: None,
        top_bar,
        difficulty,
        title_glyphs,
        marquee,
        score_digits,
        score_sheet_start,
        tallies,
        big_percent: None,
        big_percent_last: 0,
        big_percent_done: false,
        small_percent,
        percent_sheets,
        characters,
        rank_text: None,
        music: Music::Waiting,
        music_dir,
        exit: None,
        sticker_pack,
        return_screen,
        replay,
    }
}

/// Screen times of the parts every rank shows at the same moment.
fn cue_time(cue: Cue, timing: RankTiming) -> f32 {
    match cue {
        Cue::ResultsAnim => 6.0 / 24.0,
        Cue::SoundSystem => 8.0 / 24.0,
        Cue::Ratings => 21.0 / 24.0,
        Cue::ScorePopin => 36.0 / 24.0,
        Cue::Score => 37.0 / 24.0,
        Cue::Characters => timing.character_s,
        Cue::RankText => timing.flash_s,
        Cue::Music => timing.music_s,
    }
}

impl ScreenState {
    /// `true` the first frame `cue` is due.
    fn due(&mut self, cue: Cue) -> bool {
        if self.fired.contains(&cue) || self.now_s < cue_time(cue, self.timing) {
            return false;
        }
        self.fired.push(cue);
        true
    }
}

fn set_score_digit(digit: &mut ScoreDigit, value: u8, ctrl: &mut AnimationController) {
    let name = value.to_string();
    if ctrl.current_name() != Some(name.as_str()) {
        if digit.glow {
            ctrl.play(&name, true, false, 0);
            digit.glow = false;
        } else {
            ctrl.play(&name, true, false, 4);
        }
    }
    digit.digit = value;
}

fn play_sound(commands: &mut Commands, assets: &ResultsAssets, rel: &str) {
    let rel = crate::ui::results::data::strip_library(rel);
    let path = if rel.to_ascii_lowercase().ends_with(".ogg") {
        rel.to_string()
    } else {
        format!("{rel}.ogg")
    };
    play_menu_sfx(commands, &assets.mods, &assets.asset_server, &path, 1.0);
}

fn step_screen(
    state: &mut ScreenState,
    dt: f32,
    commands: &mut Commands,
    assets: &mut ResultsAssets,
    q: &mut ResultsQueries,
) {
    let now = state.now_s;

    for i in 0..state.one_shots.len() {
        let (entity, anim, cue) = {
            let shot = &state.one_shots[i];
            (shot.entity, shot.anim, shot.cue)
        };
        if !state.fired.contains(&cue) && now >= cue_time(cue, state.timing) {
            if let Ok((_, mut ctrl, mut vis)) = q.sparrows.get_mut(entity) {
                ctrl.play(anim, true, false, 0);
                *vis = Visibility::Visible;
            }
            if i + 1 == state.one_shots.len()
                || state.one_shots[i + 1..].iter().all(|s| s.cue != cue)
            {
                state.fired.push(cue);
            }
        }
    }

    if let Some(entity) = state.highscore
        && now >= state.timing.highscore_s
        && let Ok((_, mut ctrl, mut vis)) = q.sparrows.get_mut(entity)
    {
        if *vis == Visibility::Hidden {
            *vis = Visibility::Visible;
            ctrl.play(HIGHSCORE_ANIM, true, false, 0);
        } else if ctrl.is_finished() {
            ctrl.play(HIGHSCORE_ANIM, true, false, HIGHSCORE_LOOP_FRAME);
        }
    }

    // Black top bar slides in, then the title shows.
    if let Ok((mut img, _)) = q.images.get_mut(state.top_bar) {
        let p = progress(now, 3.0 / 24.0, 7.0 / 24.0).unwrap_or(0.0);
        img.top_left[1] = -TOP_BAR_HEIGHT + TOP_BAR_HEIGHT * ease(EaseKind::QuartOut, p);
    }

    if state.due(Cue::Score) {
        let digit_count = state.score_digits.len();
        let score_len = digit_count - state.score_sheet_start;
        for (i, digit) in state.score_digits.iter_mut().enumerate() {
            if let Ok((_, _, mut vis)) = q.sparrows.get_mut(digit.entity) {
                *vis = Visibility::Visible;
            }
            if i >= state.score_sheet_start {
                digit.start_s = Some(now + (i as f32 - 1.0).max(0.0) / 24.0);
                digit.final_delay_s = (score_len as f32 - (i as f32 - 1.0)) / 24.0;
            }
        }
        state.bg_flash_tween = Some((now, 5.0 / 24.0));
        state.big_percent = spawn_percent(commands, assets, state, false);
        state.big_percent_last = state.clear_target.saturating_sub(36);
    }
    step_score(state, q);
    step_tallies(state, q);
    step_big_percent(state, commands, assets, q);

    if state.due(Cue::Characters) {
        state.small_percent.visible = true;
        state.small_percent.number = state.clear_target;
        state.marquee.speed_tween_s.get_or_insert(now);
    }
    let characters_s = cue_time(Cue::Characters, state.timing);
    if now >= characters_s + 2.5 {
        state.marquee.moving = true;
    }
    let small_flash = (characters_s..characters_s + 0.4).contains(&now);
    state.small_percent.color = if small_flash {
        FLASH_WHITE
    } else {
        Color::WHITE
    };

    if state.due(Cue::RankText) {
        state.bg_flash_tween = Some((now, 14.0 / 24.0));
        state.rank_text = spawn_rank_text(commands, assets, state.summary.rank, now);
    }
    if state.due(Cue::Music) {
        start_music(state, commands, assets);
    }
    step_music(state, commands, assets, q, 1.0, 1.0);

    if let Ok((mut sprite, _, mut vis)) = q.free.get_mut(state.bg_flash) {
        match state.bg_flash_tween {
            Some((start, dur)) => {
                let p = progress(now, start, dur).unwrap_or(0.0);
                sprite.color = Color::srgba(1.0, 1.0, 1.0, 1.0 - p);
                *vis = Visibility::Visible;
            }
            None => *vis = Visibility::Hidden,
        }
    }

    state.marquee.update(now, dt);
    draw_title(state, q);
    if let Ok((mut img, _)) = q.images.get_mut(state.difficulty) {
        img.top_left = state.marquee.difficulty.to_array();
    }
    state.small_percent.pos = state.marquee.small.to_array();
    if let Some(sheets) = state.percent_sheets.as_ref() {
        draw_percent(
            commands,
            &mut state.small_percent,
            sheets,
            q,
            Some(TITLE_MASK_X),
            z_of(1000),
        );
    }
    draw_rank_text(state, q);

    let mods = assets.mods.clone();
    for anim in &mut state.characters {
        if let Some(sound) = anim.update(
            commands,
            &mods,
            &assets.asset_server,
            &mut assets.layouts,
            &mut assets.images,
            now,
            dt,
            &mut q.sparrows,
        ) {
            play_sound(commands, assets, &sound);
        }
        anim.draw(&mut q.pieces);
    }
}

fn step_score(state: &mut ScreenState, q: &mut ResultsQueries) {
    let now = state.now_s;
    for digit in &mut state.score_digits {
        let Some(start) = digit.start_s else {
            continue;
        };
        if now < start {
            continue;
        }
        let Ok((_, mut ctrl, _)) = q.sparrows.get_mut(digit.entity) else {
            continue;
        };
        if !digit.started {
            digit.started = true;
            let name = digit.digit.to_string();
            ctrl.play(&name, true, false, 0);
        }
        // 41 one-frame steps through the digits, then an eased count to the final digit.
        while digit.ticks < 41 && now >= start + (digit.ticks + 1) as f32 / 24.0 {
            digit.ticks += 1;
            let next = if digit.digit >= 9 { 0 } else { digit.digit + 1 };
            set_score_digit(digit, next, &mut ctrl);
            if digit.ticks == 41 {
                digit.tween_start_s = Some(start + 41.0 / 24.0);
            }
        }
        if let Some(tween) = digit.tween_start_s
            && digit.replay_at_s.is_none()
        {
            let p = progress(now, tween, 23.0 / 24.0).unwrap_or(0.0);
            let value = (f32::from(digit.final_digit.min(9)) * ease(EaseKind::QuadOut, p)).floor();
            set_score_digit(digit, value as u8, &mut ctrl);
            if p >= 1.0 {
                digit.replay_at_s = Some(tween + 23.0 / 24.0 + digit.final_delay_s);
            }
        }
        if let Some(at) = digit.replay_at_s
            && !digit.replayed
            && now >= at
        {
            digit.replayed = true;
            let name = digit.digit.to_string();
            ctrl.play(&name, true, false, 0);
        }
    }
}

fn step_tallies(state: &mut ScreenState, q: &mut ResultsQueries) {
    let now = state.now_s;
    for tally in &state.tallies {
        let shown = progress(now, tally.show_s, 0.5)
            .map(|p| (tally.needed as f32 * ease(EaseKind::QuartOut, p)).round() as u64);
        let digits = shown.map(digits_of).unwrap_or_default();
        for (i, &entity) in tally.digits.iter().enumerate() {
            let Ok((_, mut ctrl, mut vis)) = q.sparrows.get_mut(entity) else {
                continue;
            };
            match digits.get(i) {
                Some(&d) => {
                    ctrl.play(DIGIT_NAMES[usize::from(d)], false, false, 0);
                    *vis = Visibility::Visible;
                }
                None => *vis = Visibility::Hidden,
            }
        }
    }
}

fn spawn_percent(
    commands: &mut Commands,
    assets: &ResultsAssets,
    state: &ScreenState,
    small: bool,
) -> Option<PercentCounter> {
    state.percent_sheets.as_ref()?;
    let rel = if small {
        "ui/results/clear-percent/percent-small.png"
    } else {
        "ui/results/clear-percent/percent.png"
    };
    let (text, _) = spawn_image(commands, assets, rel, [0.0, 0.0], z_of(450), true);
    Some(PercentCounter {
        small,
        pos: [SCREEN_WIDTH * 0.5 + 190.0, SCREEN_HEIGHT * 0.5 - 70.0],
        number: state.clear_target.saturating_sub(36),
        text,
        digits: Vec::new(),
        color: Color::WHITE,
        visible: true,
    })
}

fn step_big_percent(
    state: &mut ScreenState,
    commands: &mut Commands,
    assets: &ResultsAssets,
    q: &mut ResultsQueries,
) {
    let now = state.now_s;
    let Some(start) = state
        .fired
        .contains(&Cue::Score)
        .then(|| cue_time(Cue::Score, state.timing))
    else {
        return;
    };
    let from = state.clear_target.saturating_sub(36);
    let target = state.clear_target;
    let count_s = 58.0 / 24.0;
    let p = progress(now, start, count_s).unwrap_or(0.0);
    let number =
        (from as f32 + (target as f32 - from as f32) * ease(EaseKind::QuartOut, p)).round() as u32;
    if number != state.big_percent_last && !state.big_percent_done {
        state.big_percent_last = number;
        play_menu_sfx(
            commands,
            &assets.mods,
            &assets.asset_server,
            SCROLL_SFX,
            1.0,
        );
    }
    let end = start + count_s;
    if p >= 1.0 && !state.big_percent_done {
        state.big_percent_done = true;
        play_menu_sfx(
            commands,
            &assets.mods,
            &assets.asset_server,
            CONFIRM_SFX,
            1.0,
        );
    }
    let alpha = 1.0
        - ease(
            EaseKind::QuartOut,
            progress(now, end + 0.75, 0.5).unwrap_or(0.0),
        );
    let flashing = (end..end + 0.4).contains(&now);
    let Some(sheets) = state.percent_sheets.as_ref() else {
        return;
    };
    let Some(counter) = state.big_percent.as_mut() else {
        return;
    };
    counter.number = if p >= 1.0 { target } else { number };
    counter.visible = alpha > 0.0;
    counter.color = if flashing {
        FLASH_WHITE
    } else {
        Color::srgba(1.0, 1.0, 1.0, alpha)
    };
    draw_percent(commands, counter, sheets, q, None, z_of(450));
}

fn draw_percent(
    commands: &mut Commands,
    counter: &mut PercentCounter,
    sheets: &[SparrowSheet; 3],
    q: &mut ResultsQueries,
    clip: Option<f32>,
    z: f32,
) {
    let digits = digits_of(u64::from(counter.number));
    let offsets = percent_digit_offsets(digits.len(), counter.small);
    let vis = if counter.visible {
        Visibility::Visible
    } else {
        Visibility::Hidden
    };
    for (i, (&d, off)) in digits.iter().zip(offsets).enumerate() {
        let top_left = [counter.pos[0] + off[0], counter.pos[1] + off[1]];
        if i >= counter.digits.len() {
            // The left/right variant is chosen when a digit first appears.
            let right = if digits.len() == 3 { i + 1 >= 2 } else { true };
            let sheet = if counter.small {
                &sheets[2]
            } else if right {
                &sheets[1]
            } else {
                &sheets[0]
            };
            let entity = spawn_sparrow_playing(
                commands,
                sheet,
                &PERCENT_ANIMS,
                Some(DIGIT_NAMES[usize::from(d)]),
                top_left,
                z + i as f32 * 0.0001,
            );
            commands.entity(entity).insert((
                vis,
                FlxSparrow {
                    color: counter.color,
                    clip_left_x: clip,
                    ..sheet.placement(top_left, z + i as f32 * 0.0001)
                },
            ));
            counter.digits.push((entity, right));
            continue;
        }
        let Some(&(entity, _)) = counter.digits.get(i) else {
            continue;
        };
        if let Ok((mut flx, mut ctrl, mut v)) = q.sparrows.get_mut(entity) {
            flx.top_left = top_left;
            flx.color = counter.color;
            flx.clip_left_x = clip;
            ctrl.play(DIGIT_NAMES[usize::from(d)], false, false, 0);
            *v = vis;
        }
    }
    for &(entity, _) in counter.digits.iter().skip(digits.len()) {
        if let Ok((_, _, mut v)) = q.sparrows.get_mut(entity) {
            *v = Visibility::Hidden;
        }
    }
    if let Ok((mut img, mut v)) = q.images.get_mut(counter.text) {
        img.top_left = [
            counter.pos[0] + if counter.small { 40.0 } else { 0.0 },
            counter.pos[1],
        ];
        img.color = counter.color;
        img.clip_left_x = clip;
        *v = vis;
    }
}

/// Places the title glyphs: rotated around the title's centre, cut left of the mask in the
/// title's own (unrotated) space like the original clip rectangle.
fn draw_title(state: &ScreenState, q: &mut ResultsQueries) {
    let m = &state.marquee;
    let visible = state.now_s >= 10.0 / 24.0;
    let [gw, gh] = GLYPH_SIZE;
    let origin = Vec2::new(m.title.x + m.title_width * 0.5, m.title.y + gh * 0.5);
    let clip = (TITLE_MASK_X - m.title.x).max(0.0);
    let (sin, cos) = TITLE_ANGLE_DEG.to_radians().sin_cos();
    for &(entity, cell, local_x) in &state.title_glyphs {
        let Ok((mut sprite, mut tf, mut vis)) = q.free.get_mut(entity) else {
            continue;
        };
        let cut = (clip - local_x).clamp(0.0, gw);
        if !visible || cut >= gw {
            *vis = Visibility::Hidden;
            continue;
        }
        let col = (cell % FONT_COLUMNS) as f32;
        let row = (cell / FONT_COLUMNS) as f32;
        sprite.rect = Some(Rect::new(
            col * gw + cut,
            row * gh,
            col * gw + gw,
            row * gh + gh,
        ));
        let local = Vec2::new(local_x + cut + (gw - cut) * 0.5, gh * 0.5)
            - Vec2::new(m.title_width * 0.5, gh * 0.5);
        let screen =
            origin + Vec2::new(local.x * cos - local.y * sin, local.x * sin + local.y * cos);
        tf.translation = flixel_to_bevy_tl(screen.x, screen.y, tf.translation.z);
        tf.rotation = Quat::from_rotation_z(-TITLE_ANGLE_DEG.to_radians());
        *vis = Visibility::Visible;
    }
}

fn spawn_rank_text(
    commands: &mut Commands,
    assets: &ResultsAssets,
    rank: ClearRank,
    now_s: f32,
) -> Option<RankText> {
    let (scroll_rel, text_rel) = data::rank_text_images(rank);
    let scroll_size = assets
        .mods
        .resolve_file(scroll_rel)
        .and_then(|p| png_size(&p))?;
    let text_size = assets
        .mods
        .resolve_file(text_rel)
        .and_then(|p| png_size(&p))?;
    let scroll = load_plain(assets, scroll_rel);
    let text = load_plain(assets, text_rel);
    let mut rows = Vec::new();
    for row in 0..SCROLL_ROWS {
        for k in -2..=2 {
            let entity = commands
                .spawn((
                    Sprite::from_image(scroll.clone()),
                    Transform::from_xyz(0.0, 0.0, 0.5 + row as f32 * 0.001),
                    Visibility::Hidden,
                    ResultsFree,
                    ResultsEntity,
                ))
                .id();
            rows.push((entity, row, k));
        }
    }
    let column = (-1..=2)
        .map(|k| {
            let entity = commands
                .spawn((
                    Sprite::from_image(text.clone()),
                    Transform::from_xyz(0.0, 0.0, z_of(990)),
                    Visibility::Hidden,
                    ResultsFree,
                    ResultsEntity,
                ))
                .id();
            (entity, k)
        })
        .collect();
    Some(RankText {
        start_s: now_s,
        rows,
        column,
        scroll_size,
        text_size,
    })
}

fn draw_rank_text(state: &ScreenState, q: &mut ResultsQueries) {
    let Some(rank) = &state.rank_text else {
        return;
    };
    let t = state.now_s - rank.start_s;
    // Rows scroll sideways on a camera turned around the screen's top-left corner.
    let period = rank.scroll_size[0] + SCROLL_SPACING;
    let (sin, cos) = SCROLL_ANGLE_DEG.to_radians().sin_cos();
    for &(entity, row, k) in &rank.rows {
        let Ok((_, mut tf, mut vis)) = q.free.get_mut(entity) else {
            continue;
        };
        let speed = if row % 2 == 0 { -7.0 } else { 7.0 };
        let x = (SCREEN_WIDTH * 0.5 - 320.0 + speed * t).rem_euclid(period) + k as f32 * period;
        let y = 50.0 + 135.0 * row as f32 / 2.0 + 10.0;
        let c = Vec2::new(x + rank.scroll_size[0] * 0.5, y + rank.scroll_size[1] * 0.5);
        let r = Vec2::new(c.x * cos - c.y * sin, c.x * sin + c.y * cos);
        tf.translation = flixel_to_bevy_tl(r.x, r.y, tf.translation.z);
        tf.rotation = Quat::from_rotation_z(-SCROLL_ANGLE_DEG.to_radians());
        *vis = Visibility::Visible;
    }
    // The column flickers in, then scrolls up.
    let shown = t >= 6.0 / 24.0 || ((t / (2.0 / 24.0)).floor() as i32) % 2 == 0;
    let period = rank.text_size[1] + VERTICAL_SPACING;
    let y0 = (100.0 - 80.0 * (t - 30.0 / 24.0).max(0.0)).rem_euclid(period);
    for &(entity, k) in &rank.column {
        let Ok((_, mut tf, mut vis)) = q.free.get_mut(entity) else {
            continue;
        };
        let y = y0 + k as f32 * period;
        tf.translation = flixel_to_bevy_tl(
            SCREEN_WIDTH - 44.0 + rank.text_size[0] * 0.5,
            y + rank.text_size[1] * 0.5,
            tf.translation.z,
        );
        *vis = if shown {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
}

fn start_music(state: &mut ScreenState, commands: &mut Commands, assets: &ResultsAssets) {
    let (intro, looped) = data::music_files(&state.music_dir);
    if let Some(srv) = assets.mods.resolve_asset_server_path(&intro) {
        let handle: Handle<AudioSource> = assets.asset_server.load(srv);
        let entity = spawn_music(commands, AudioPlayer(handle));
        state.music = Music::Intro {
            entity,
            loop_path: looped,
        };
    } else {
        state.music = start_loop(commands, assets, &looped);
    }
}

fn spawn_music<S: Asset + crate::core::audio::backend::Decodable>(
    commands: &mut Commands,
    player: AudioPlayer<S>,
) -> Entity
where
    AudioPlayer<S>: Component,
{
    commands
        .spawn((
            player,
            PlaybackSettings {
                mode: PlaybackMode::Once,
                volume: Volume::Linear(0.0),
                ..default()
            },
            crate::core::audio::backend::AudioRoute::MUSIC,
            ResultsMusic,
            crate::ui::soundtray::SelfManagedVolume,
            ResultsEntity,
        ))
        .id()
}

fn start_loop(commands: &mut Commands, assets: &ResultsAssets, rel: &str) -> Music {
    let Some(srv) = assets.mods.resolve_asset_server_path(rel) else {
        warn!("[Results] music '{rel}' not found");
        crate::core::missing_assets::report_unresolved(rel, "not found");
        return Music::Off;
    };
    let handle: Handle<crate::core::audio::LoopingAudio> = assets.asset_server.load(srv);
    spawn_music(commands, AudioPlayer(handle));
    Music::Playing
}

/// Starts the loop when the intro ends and applies volume and speed to the music.
fn step_music(
    state: &mut ScreenState,
    commands: &mut Commands,
    assets: &ResultsAssets,
    q: &mut ResultsQueries,
    volume: f32,
    speed: f32,
) {
    if let Music::Intro { entity, loop_path } = &state.music
        && let Ok((_, Some(sink))) = q.music.get(*entity)
        && sink.empty()
    {
        let (entity, loop_path) = (*entity, loop_path.clone());
        commands.entity(entity).despawn();
        state.music = start_loop(commands, assets, &loop_path);
    }
    for (_, sink) in &mut q.music {
        if let Some(mut sink) = sink {
            let wanted = volume.max(0.0);
            if (sink.volume().to_linear() - wanted).abs() > 1e-4 {
                sink.set_volume(Volume::Linear(wanted));
            }
            if (sink.speed() - speed).abs() > 1e-4 {
                sink.set_speed(speed);
            }
        }
    }
}

/// The exit: music fades out over 0.8 s while its speed jumps to 3x and drops to 0.5x.
fn fade_music_out(
    state: &mut ScreenState,
    since_s: f32,
    commands: &mut Commands,
    assets: &ResultsAssets,
    q: &mut ResultsQueries,
) {
    let volume = (1.0 - since_s / 0.8).max(0.0);
    let speed = if since_s < 0.1 {
        1.0 + 2.0 * since_s / 0.1
    } else {
        3.0 - 2.5 * ((since_s - 0.1) / 0.4).min(1.0)
    };
    if volume <= 0.0 {
        for (entity, _) in &q.music {
            commands.entity(entity).despawn();
        }
        state.music = Music::Off;
        return;
    }
    step_music(state, commands, assets, q, volume, speed);
}

pub fn in_results_scene(scene: Res<AppScene>) -> bool {
    scene.current == ActiveScene::Results
}

/// The results screen's systems; menu scripts run after them.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct ResultsSystems;

/// The results screen and the sticker transition out of it.
pub struct ResultsPlugin;

impl Plugin for ResultsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(crate::ui::stickers::StickerTransitionPlugin)
            .init_resource::<ResultsRequest>()
            .init_resource::<ResultsScreen>()
            .add_systems(
                Update,
                (
                    tick_results_system,
                    sprites::sync_flx_sparrows,
                    sprites::sync_flx_images,
                )
                    .chain()
                    .in_set(ResultsSystems),
            )
            .add_systems(
                PostUpdate,
                crate::play::characters::spawn::apply_composite_affine_transforms
                    .after(bevy::transform::TransformSystems::Propagate)
                    .run_if(in_results_scene),
            );
    }
}
