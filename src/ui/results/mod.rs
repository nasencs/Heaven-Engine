//! Results screen shown at the end of a story level, a Freeplay song or a song launched from
//! flags: rank, score, tallies, clear percent, the playable character's animation and music
//! for the rank, then a sticker transition back to the menus.

mod counters;
mod music;
mod spawn;
mod texts;

pub(crate) use counters::*;
use music::*;
use spawn::*;
use texts::*;

pub(crate) mod character;

pub mod data;

pub(crate) mod sprites;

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
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use character::CharacterAnim;
use data::RankTiming;
use sprites::{FlxImage, FlxSparrow, SparrowSheet};
/// Everything the results screen spawns; despawned when it closes.
#[derive(Component)]
pub(crate) struct ResultsEntity;

/// Results sprites placed directly by the screen (song title glyphs, rank text, backgrounds).
#[derive(Component)]
pub(crate) struct ResultsFree;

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

const GLYPH_SIZE: [f32; 2] = [49.0, 61.0];
const TITLE_ANGLE_DEG: f32 = -4.4;
const DIFFICULTY_X: f32 = 555.0;
/// Title, difficulty and clear percent are cut left of these screen x.
const TITLE_MASK_X: f32 = 520.0;
const TOP_BAR_HEIGHT: f32 = 148.0;
const HIGHSCORE_ANIM: &str = "new";
/// Frame the `NEW HIGHSCORE` animation loops back to once it has played.
const HIGHSCORE_LOOP_FRAME: usize = 16;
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
        instrumental: String::new(),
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
