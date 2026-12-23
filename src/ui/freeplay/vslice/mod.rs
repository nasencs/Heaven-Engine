//! V-Slice Freeplay view (`preview/public-playtest`): angled masked background and animated
//! backing card (`back.png` + scrolling text + beat glow), DJ Animate atlas, album roll,
//! difficulty selector with arrows and dots, digital-number score display, `freeplay-clear`
//! bitmap completion percentage, `freeplay-stars` + `freeplay-flame` rating (stars to 10, blue fire to 20, purple fire to 30),
//! song capsules with Random at index 0 (titles too long for them slide), pixel opponent icons, BPM and difficulty
//! numbers, offscreen-rendered `GaussianBlur` + `ADD` capsule text glow, favorites, visual
//! `LetterSort`, replay list overlay (`[R]`), and return-from-results rank slam.

use std::collections::HashMap;
use std::sync::Arc;

use bevy::camera::RenderTarget;
use bevy::camera::visibility::RenderLayers;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::sprite::Anchor;
use bevy::text::{Justify, TextLayoutInfo};

use crate::animations::SparrowAtlas;
use crate::core::render::texture_quality::{TextureLoad, load_texture};
use crate::core::save::{GameSave, score_key};
use crate::mods::ModRegistry;
use crate::play::characters::spawn::CompositeAffine2d;
use crate::play::hud::judgement::ClearRank;
use crate::play::replay::{ReplayStore, load_replay_file};
use crate::play::shaders::defs::{FunkinBlendMode, SpriteFilter};
use crate::play::song::difficulty::base_difficulty;
use crate::ui::freeplay_data::{AlbumData, load_album};
use crate::ui::freeplay_preview::{
    FreeplayPreviewState, request_random_preview, request_song_preview,
};
use crate::ui::genesis_style::{
    flx, lerp_factor, load_menu_image, png_size, rect_tl, vcr_font, vcr_text,
};
use crate::ui::main_menu::{FreeplaySongEntry, MainMenuState, MainMenuSubScreen};
use crate::ui::menu_scripts::MenuScriptLook;
use crate::ui::menu_shared::{
    ActiveScene, AppScene, MenuReturnScreen, MenuSharedState, PendingSongLaunch, play_menu_sfx,
};
use crate::ui::results::character::{CharacterAnim, MAIN_CLIP};
use crate::ui::results::data::{FistPumpFrames, ResultsAnimationData, StartFrameLabel};
use crate::ui::results::sprites::{FlxSparrow, SparrowSheet};
use crate::ui::results::{PieceQuery, SparrowQuery};
use crate::ui::sprite_fx::MenuSpriteFx;
use crate::ui::trail::flx_trail_alphas;
use crate::utils::alphabet::{AlphabetFontCache, AtlasFont, spawn_alphabet_text};
use crate::utils::constants::{SCREEN_HEIGHT, SCREEN_WIDTH};

use super::model::{
    FreeplayModel, FreeplayReplayEntry, FreeplayViewMode, LetterSort, list_song_replays,
};
use super::transition::{
    ALBUM_TITLE_DELAY_S, CAPSULE_JUMP_S, CHAR_SELECT_SWITCH_S, DJ_INTRO_TIMEOUT_S,
    FreeplayTransition, FreeplayTransitionClock, MoverGroup, VSliceMover, album_art_pose,
    capsule_jump_out_x, capsule_jump_scale, capsule_text_appear_scale, capsule_title_clip_px,
    capsule_title_slide,
};

mod album;
mod capsules;
mod difficulty;
mod letters;
mod rank;
mod rating;
mod replays;
mod score;
mod screen;
mod titles;

pub(crate) use album::*;
pub(crate) use capsules::*;
pub(crate) use difficulty::*;
pub(crate) use letters::*;
pub(crate) use rank::*;
pub(crate) use rating::*;
use replays::*;
pub(crate) use score::*;
pub(crate) use screen::*;
pub(crate) use titles::*;

const Z_BACKING_TEXT: f32 = 25.4;
const Z_DIFF: f32 = 25.95;
const Z_CAPSULE_TEXT: f32 = 42.0;
const Z_HUD: f32 = 50.0;
const Z_HUD_TEXT: f32 = 52.0;
const FLAME_START_RATING: i32 = 10;
/// One per star; V-Slice has five and stops at rating 15.
pub(crate) const FLAME_COUNT: usize = 10;
const FONT_5BY7_PATH: &str = "ui/fonts/5by7.ttf";
const SEPARATOR_PATH: &str = "ui/freeplay/interface/separator.png";
/// How far the DJ slides out (`dj.width * 1.6`).
const DJ_EXIT_DISTANCE: f32 = 960.0;

const STAR_DOT_RECT: Rect = Rect {
    min: Vec2::new(75.0, 150.0),
    max: Vec2::new(90.0, 165.0),
};

const FAVORITE_SFX: &str = "ui/freeplay/sounds/favorite.ogg";
const UNFAVORITE_SFX: &str = "ui/freeplay/sounds/unfavorite.ogg";

/// Persistent visual state of the V-Slice Freeplay screen.
#[derive(Resource, Default)]
pub(crate) struct VSliceFreeplayView {
    open: bool,
    screen_time_s: f32,
    /// Selected capsule slot, written by the main system for [`animate_vslice_capsules`].
    selected_slot: usize,
    /// `transition.open_s` when the selected capsule was selected (its title slides from then).
    selected_since_s: f32,
    /// Seconds since the selected capsule was confirmed.
    confirm_s: Option<f32>,
    lerp_score: f32,
    intended_score: i64,
    lerp_completion: f32,
    intended_completion: f32,
    last_song_id: String,
    last_diff: String,
    last_album_id: Option<String>,
    last_sort: LetterSort,
    last_completion_str: String,
    last_look_gen: u64,
    /// Difficulty and album images of this screen (see [`selector_images`]).
    kept_images: Vec<Handle<Image>>,
    /// Active DJ animation (loaded asynchronously via `results::character`).
    dj_anim: Option<CharacterAnim>,
    /// Frame label the DJ plays when a song is confirmed.
    dj_confirm_label: String,
    /// Seconds the DJ's `charSelect` clip still plays before everything leaves for the
    /// character select.
    char_select_delay_s: Option<f32>,
    /// Frames and seconds this opening has waited behind the character select's veil.
    char_select_wait_frames: u32,
    char_select_wait_s: f32,
    /// The backing card's phrases, played once when a song is confirmed.
    confirm_phrases: Option<CharacterAnim>,
    /// Beat-glow fade alpha (`0.0..=0.8`).
    beat_glow_alpha: f32,
    /// The new-rank animation of this opening.
    rank: Option<RankState>,
    /// The DJ's fist pump clips, for the new-rank animation.
    dj_fist: Option<DjFistPump>,
    /// Frames of the capsule rank badge sheet, for the new-rank animation.
    rank_badges: Option<RankBadgeFrames>,
    /// The new-rank animation zoomed or shook the menu camera.
    menu_cam_touched: bool,
    /// The selection changed and its song preview has not been requested yet.
    preview_due: bool,
    /// Current rating value shown in the star/flame bar (`None` hides it: Random).
    shown_rating: Option<i32>,
    /// `transition.open_s` when `shown_rating` last changed: its star block plays from then.
    rating_since_s: f32,
    /// `diff stars` blocks (one per difficulty, see [`parse_stars_layout`]).
    stars_layout: Vec<Vec<StarPiece>>,
    /// The star's own timeline (see [`parse_star_frames`]).
    star_frames: Vec<StarFrame>,
    /// `transition.open_s` when each flame lights up (`None`: out).
    flames_at: [Option<f32>; FLAME_COUNT],
    /// `transition.open_s` when the album was replaced by another one (`None`: it rolls in).
    album_switch_s: Option<f32>,
    /// Frames of the digital numbers per digit `'0'..='9'`: a flash that settles.
    digit_frames: HashMap<char, Vec<usize>>,
    /// Cached `numbers-big` frame indices per digit `'0'..='9'`.
    big_digit_frames: HashMap<char, usize>,
    /// Selected vs unselected frame indices of the capsule Sparrow sheet.
    capsule_sel_frames: Vec<usize>,
    capsule_unsel_frames: Vec<usize>,
    /// Slot -> `(song_id, difficulty)` for updating capsule rating numbers when background thread finishes.
    slot_songs: HashMap<usize, String>,
    /// Replays available for the currently selected song while the `[R]` overlay is open.
    replay_entries: Vec<FreeplayReplayEntry>,
    replay_selected: usize,
    replay_song_id: String,
    replays_dirty: bool,
    /// Intro/exit clock of this opening.
    transition: FreeplayTransition,
    /// Frame label of the DJ intro, when the DJ plays one.
    dj_intro_label: Option<String>,
    /// `transition.open_s` when the capsules started jumping in, `None` when they were put
    /// straight in their place.
    capsule_jump_start_s: Option<f32>,
    /// Where each title sits in the offscreen sheet.
    title_sheet: TitleSheet,
    /// `transition.open_s` of the last difficulty change and whether it went right.
    diff_slide: Option<(f32, bool)>,
    /// The last favourite toggle, for its heart animation.
    fav_toggle: Option<FavToggle>,
    /// Sparrow sheets of the capsules, kept while the screen is open: the capsules are
    /// rebuilt on every filter and difficulty change.
    capsule_sheets: HashMap<String, Option<Arc<SparrowSheet>>>,
}

#[derive(Debug, Clone)]
struct FavToggle {
    song_id: String,
    now_favorite: bool,
    at_s: f32,
}

impl FavToggle {
    /// `(24 fps frame of the heart, whether it still shows)`: `fav` forwards, or backwards from
    /// frame 9 until it hides after 0.2 s.
    fn heart(&self, now_s: f32, frames: usize) -> (usize, bool) {
        let elapsed = (now_s - self.at_s).max(0.0);
        let frame = (elapsed * 24.0) as usize;
        let last = frames.saturating_sub(1);
        if self.now_favorite {
            (frame.min(last), true)
        } else {
            (last.min(9).saturating_sub(frame), elapsed < 0.2)
        }
    }

    /// The capsule hops 5 px (up when favourited) and back, 0.1 s each way.
    fn hop_y(&self, now_s: f32) -> f32 {
        let t = (now_s - self.at_s).max(0.0) / 0.1;
        let height = if t < 1.0 {
            crate::utils::easing::EaseKind::ExpoOut.eval(f64::from(t))
        } else {
            1.0 - crate::utils::easing::EaseKind::ExpoIn.eval(f64::from((t - 1.0).min(1.0)))
        } as f32;
        if self.now_favorite {
            -5.0 * height
        } else {
            5.0 * height
        }
    }
}

impl VSliceFreeplayView {
    /// Slot of the selected capsule.
    pub(crate) fn selected_slot(&self) -> usize {
        self.selected_slot
    }

    /// Removes the DJ and the backing card's phrases.
    fn despawn_anims(&mut self, commands: &mut Commands) {
        for anim in [self.dj_anim.take(), self.confirm_phrases.take()]
            .into_iter()
            .flatten()
        {
            anim.despawn(commands);
        }
    }
}

#[derive(Component)]
pub(super) struct VSliceEntity;

/// Per atlas index of a Sparrow sheet: the trimmed frame's top-left inside its untrimmed
/// canvas, its trimmed size, in source pixels, and whether the atlas stores it on its side.
#[derive(Clone)]
pub(crate) struct FrameGeom(Arc<Vec<([f32; 2], [f32; 2], bool)>>);

impl FrameGeom {
    fn of(sheet: &SparrowSheet) -> Self {
        Self::of_atlas(&sheet.atlas, &sheet.indices, sheet.frame_offsets.len())
    }

    pub(crate) fn of_atlas(
        atlas: &SparrowAtlas,
        indices: &HashMap<String, usize>,
        len: usize,
    ) -> Self {
        let mut geom = vec![([0.0, 0.0], [0.0, 0.0], false); len];
        for f in &atlas.frames {
            if let Some(slot) = indices.get(&f.name).and_then(|&i| geom.get_mut(i)) {
                let (w, h) = if f.rotated {
                    (f.height, f.width)
                } else {
                    (f.width, f.height)
                };
                *slot = (
                    [-f.frame_x as f32, -f.frame_y as f32],
                    [w as f32, h as f32],
                    f.rotated,
                );
            }
        }
        Self(Arc::new(geom))
    }

    /// Rotation that sets a frame stored on its side in the atlas upright.
    pub(crate) fn rotation(&self, index: usize) -> Quat {
        if self.0.get(index).is_some_and(|(_, _, rotated)| *rotated) {
            Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)
        } else {
            Quat::IDENTITY
        }
    }

    /// Local translation, under a capsule root at its group's Flixel top-left, of a
    /// centre-anchored atlas frame drawn like a Flixel sprite at `pos`, scaled around `origin`.
    fn center(
        &self,
        index: usize,
        pos: [f32; 2],
        origin: [f32; 2],
        scale: [f32; 2],
        z: f32,
    ) -> Vec3 {
        let (off, size, _) = self
            .0
            .get(index)
            .copied()
            .unwrap_or(([0.0, 0.0], [0.0, 0.0], false));
        flx_frame_center(pos, origin, scale, off, size, z)
    }
}

/// Centre of a trimmed frame drawn by Flixel at `pos` (untrimmed canvas top-left), scaled by
/// `scale` around `origin`, as a local translation (y up) under a Flixel top-left parent.
pub(crate) fn flx_frame_center(
    pos: [f32; 2],
    origin: [f32; 2],
    scale: [f32; 2],
    off: [f32; 2],
    size: [f32; 2],
    z: f32,
) -> Vec3 {
    let cx = pos[0] + origin[0] + scale[0] * (off[0] + size[0] * 0.5 - origin[0]);
    let cy = pos[1] + origin[1] + scale[1] * (off[1] + size[1] * 0.5 - origin[1]);
    Vec3::new(cx, -cy, z)
}

/// Atlas indices of the frames named `prefix` followed only by digits, in name order.
pub(super) fn frames_of(sheet: &SparrowSheet, prefix: &str) -> Vec<usize> {
    let mut frames: Vec<_> = sheet
        .atlas
        .frames
        .iter()
        .filter(|f| f.name.trim_end_matches(|c: char| c.is_ascii_digit()) == prefix)
        .collect();
    frames.sort_by(|a, b| a.name.cmp(&b.name));
    frames
        .iter()
        .filter_map(|f| sheet.indices.get(&f.name).copied())
        .collect()
}

/// Last of [`frames_of`]: a Flixel non-looping animation's resting frame.
fn last_frame_of(sheet: &SparrowSheet, prefix: &str) -> Option<usize> {
    sheet
        .atlas
        .frames
        .iter()
        .filter(|f| f.name.trim_end_matches(|c: char| c.is_ascii_digit()) == prefix)
        .max_by(|a, b| a.name.cmp(&b.name))
        .and_then(|f| sheet.indices.get(&f.name).copied())
}

/// Publishes the transition clock for the mover systems and tells the main menu whether
/// Freeplay is busy with its intro or exit.
pub(crate) fn sync_vslice_transition(
    view: Res<VSliceFreeplayView>,
    mut clock: ResMut<FreeplayTransitionClock>,
    mut menu: ResMut<MainMenuState>,
) {
    let busy = view.open
        && (view.transition.busy() || view.rank.is_some() || view.char_select_delay_s.is_some());
    if menu.freeplay_busy != busy {
        menu.freeplay_busy = busy;
    }
    let leaving = view.open && view.transition.exit_s.is_some();
    if menu.freeplay_leaving != leaving {
        menu.freeplay_leaving = leaving;
    }
    // `_parentState.persistentDraw`: off from the end of the intro until the exit.
    let covers = view.open && view.transition.covers_main_menu();
    if menu.freeplay_covers != covers {
        menu.freeplay_covers = covers;
    }
    if clock.0 != view.transition {
        clock.0 = view.transition;
    }
}

#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct VSliceAssets<'w> {
    mods: Res<'w, ModRegistry>,
    asset_server: Res<'w, AssetServer>,
    layouts: ResMut<'w, Assets<TextureAtlasLayout>>,
    images: ResMut<'w, Assets<Image>>,
    font_cache: ResMut<'w, AlphabetFontCache>,
    save: Option<ResMut<'w, GameSave>>,
    preview: Option<ResMut<'w, FreeplayPreviewState>>,
    replay_store: Option<Res<'w, ReplayStore>>,
    quick_panel: Option<Res<'w, crate::ui::QuickPanelState>>,
    char_select: Option<ResMut<'w, crate::ui::char_select::CharSelectScreen>>,
    veil: Option<ResMut<'w, crate::ui::char_select::veil::CharSelectVeil>>,
}

#[allow(clippy::type_complexity)]
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct VSliceQueries<'w, 's> {
    entities: Query<'w, 's, Entity, With<VSliceEntity>>,
    char_select_hint: Query<'w, 's, &'static mut TextColor, With<VSliceCharSelectHint>>,
    scroll_banners: Query<
        'w,
        's,
        (
            &'static VSliceScrollBanner,
            &'static mut Transform,
            &'static bevy::text::TextLayoutInfo,
            &'static mut Text2d,
        ),
        (
            Without<CompositeAffine2d>,
            Without<FlxSparrow>,
            Without<VSliceCapsule>,
            Without<VSliceCapsuleGlowSprite>,
            Without<VSliceScoreDigit>,
        ),
    >,
    beat_glows: Query<
        'w,
        's,
        &'static mut Sprite,
        (
            With<VSliceBeatGlow>,
            Without<CompositeAffine2d>,
            Without<FlxSparrow>,
            Without<VSliceCapsuleBg>,
            Without<VSliceScoreDigit>,
            Without<VSliceCapsuleFav>,
            Without<VSliceCapsuleRatingDigit>,
            Without<VSliceDiffSprite>,
            Without<VSliceDiffDot>,
            Without<VSliceRatingStar>,
            Without<VSliceRatingFlame>,
        ),
    >,
    capsules: Query<'w, 's, Entity, With<VSliceCapsule>>,
    title_sheet_parts: Query<'w, 's, Entity, With<VSliceTitleSheetPart>>,
    diff_out: Query<'w, 's, Entity, With<VSliceDiffSpriteOut>>,
    ost_name: Query<
        'w,
        's,
        &'static mut Text2d,
        (
            With<VSliceOstName>,
            Without<VSliceExactRating>,
            Without<VSliceScrollBanner>,
        ),
    >,
    exact_rating:
        Query<'w, 's, &'static mut Text2d, (With<VSliceExactRating>, Without<VSliceScrollBanner>)>,
    rating_plus: Query<
        'w,
        's,
        &'static mut Text2d,
        (
            With<VSliceRatingPlus>,
            Without<VSliceExactRating>,
            Without<VSliceOstName>,
            Without<VSliceScrollBanner>,
        ),
    >,
    letter_strip: Query<'w, 's, Entity, With<VSliceLetterStrip>>,
    album: Query<'w, 's, Entity, Or<(With<VSliceAlbumArt>, With<VSliceAlbumTitle>)>>,
    digits: Query<
        'w,
        's,
        (
            &'static mut VSliceScoreDigit,
            &'static mut Sprite,
            &'static mut Transform,
        ),
        (
            Without<CompositeAffine2d>,
            Without<FlxSparrow>,
            Without<VSliceBeatGlow>,
            Without<VSliceCapsuleBg>,
            Without<VSliceCapsule>,
            Without<VSliceCapsuleFav>,
            Without<VSliceCapsuleRatingDigit>,
            Without<VSliceBgImage>,
            Without<VSliceDiffSprite>,
            Without<VSliceDiffDot>,
            Without<VSliceRatingStar>,
            Without<VSliceRatingFlame>,
        ),
    >,
    diff_sprite: Query<
        'w,
        's,
        (&'static mut Sprite, &'static mut VSliceDiffSprite),
        (
            Without<CompositeAffine2d>,
            Without<FlxSparrow>,
            Without<VSliceBeatGlow>,
            Without<VSliceCapsuleBg>,
            Without<VSliceCapsule>,
            Without<VSliceScoreDigit>,
            Without<VSliceCapsuleFav>,
            Without<VSliceCapsuleRatingDigit>,
            Without<VSliceBgImage>,
            Without<VSliceDiffDot>,
            Without<VSliceRatingStar>,
            Without<VSliceRatingFlame>,
        ),
    >,
    completion_texts: Query<'w, 's, Entity, With<VSliceCompletionText>>,
    replay_overlays: Query<'w, 's, Entity, With<VSliceReplayOverlay>>,
    diff_dots: Query<
        'w,
        's,
        (&'static VSliceDiffDot, &'static mut Sprite),
        (
            Without<CompositeAffine2d>,
            Without<FlxSparrow>,
            Without<VSliceBeatGlow>,
            Without<VSliceCapsuleBg>,
            Without<VSliceCapsule>,
            Without<VSliceScoreDigit>,
            Without<VSliceCapsuleFav>,
            Without<VSliceCapsuleRatingDigit>,
            Without<VSliceBgImage>,
            Without<VSliceDiffSprite>,
            Without<VSliceRatingStar>,
            Without<VSliceRatingFlame>,
        ),
    >,
    sparrows: SparrowQuery<'w, 's>,
    pieces: PieceQuery<'w, 's>,
}

/// Parses `#RRGGBB` hex colors from `FreeplayStyleData::capsule_text_colors`.
/// Text a script shows instead of the rating of the chart `song` plays at `diff` for the
/// current character (see [`MenuScriptLook::freeplay_rating_text`]).
pub(crate) fn rating_override<'a>(
    look: Option<&'a MenuScriptLook>,
    model: &FreeplayModel,
    song: &FreeplaySongEntry,
    diff: &str,
) -> Option<&'a str> {
    let look = look?;
    let difficulty = model
        .chart_for(&song.charts, diff)
        .map_or(diff, |c| c.difficulty.as_str());
    look.freeplay_rating_text(&song.id, difficulty)
}

pub(crate) fn parse_hex_color(hex: &str, fallback: Color) -> Color {
    let hex = hex.trim().trim_start_matches('#');
    if hex.len() != 6 {
        return fallback;
    }
    let Ok(r) = u8::from_str_radix(&hex[0..2], 16) else {
        return fallback;
    };
    let Ok(g) = u8::from_str_radix(&hex[2..4], 16) else {
        return fallback;
    };
    let Ok(b) = u8::from_str_radix(&hex[4..6], 16) else {
        return fallback;
    };
    Color::srgb_u8(r, g, b)
}

/// V-Slice `MathUtil.smoothLerpPrecision` with its default precision of 1/100: `duration_s`
/// is the time to cover 99% of the distance.
pub(crate) fn smooth_lerp_precision(base: f32, target: f32, dt_s: f32, duration_s: f32) -> f32 {
    if dt_s <= 0.0 || duration_s <= 0.0 {
        return if duration_s <= 0.0 { target } else { base };
    }
    target + (base - target) * 0.01_f32.powf(dt_s / duration_s)
}

fn load_font(assets: &VSliceAssets, rel: &str) -> Handle<Font> {
    let path = assets
        .mods
        .resolve_asset_server_path(rel)
        .unwrap_or_else(|| rel.to_string());
    assets.asset_server.load(path)
}

/// `tryOpenCharSelect`: with more than one character to pick, the DJ plays `charSelect` and,
/// after the character's `transitionDelay`, everything leaves.
fn open_char_select(
    commands: &mut Commands,
    view: &mut VSliceFreeplayView,
    model: &FreeplayModel,
    assets: &mut VSliceAssets,
) {
    let choices = crate::ui::char_select::selectable_characters(&model.characters).count();
    let allowed = choices > 1;
    play_menu_sfx(
        commands,
        &assets.mods,
        &assets.asset_server,
        if allowed {
            crate::ui::main_menu::CONFIRM_SFX_PATH
        } else {
            crate::ui::main_menu::CANCEL_SFX_PATH
        },
        0.7,
    );
    if !allowed {
        return;
    }
    let dj = model
        .characters
        .get(&model.character_id)
        .and_then(|c| c.data.freeplay_dj.as_ref());
    if let (Some(anim), Some(label)) = (
        view.dj_anim.as_mut(),
        dj.and_then(|d| d.animation_prefix("charSelect")),
    ) {
        anim.play_and_hold(label);
    }
    view.char_select_delay_s = Some(
        dj.and_then(|d| d.char_select?.transition_delay)
            .filter(|s| s.is_finite())
            .map_or(0.25, |s| s.clamp(0.0, 5.0)),
    );
    if let Some(screen) = assets.char_select.as_deref_mut() {
        screen.preload = true;
    }
}

/// Clocks and veil of the way to the character select and back. `true` when the screen changed.
fn step_char_select(
    time: &Time,
    view: &mut VSliceFreeplayView,
    menu: &mut MainMenuState,
    shared: &mut MenuSharedState,
    assets: &mut VSliceAssets,
) -> bool {
    /// Longest wait for the art when coming back.
    const MAX_WAIT_S: f32 = 8.0;
    let dt = time.delta_secs().min(0.1);
    if let Some(delay_s) = view.char_select_delay_s.as_mut() {
        *delay_s -= dt;
        if *delay_s <= 0.0 {
            view.char_select_delay_s = None;
            view.transition.to_char_select_s = Some(0.0);
            shared.fade_menu_music(0.0, CHAR_SELECT_SWITCH_S);
            if let Some(preview) = assets.preview.as_deref_mut() {
                preview.suspended = true;
            }
        }
    } else if let Some(s) = view.transition.to_char_select_s.as_mut() {
        *s += dt;
    }
    let mut waiting = false;
    if let Some(s) = view.transition.from_char_select_s {
        if s == 0.0 {
            view.char_select_wait_frames += 1;
            let dj_ready = view
                .dj_anim
                .as_ref()
                .is_none_or(|dj| dj.failed() || dj.current_clip().is_some());
            let images_ready = view.kept_images.iter().all(|image| {
                crate::ui::char_select::atlas::image_settled(&assets.asset_server, image)
            });
            view.char_select_wait_s += dt;
            waiting = view.char_select_wait_s < MAX_WAIT_S
                && (view.char_select_wait_frames < 8 || !dj_ready || !images_ready);
        }
        if !waiting {
            view.transition.from_char_select_s = Some(s + dt.max(1e-4));
        }
    }
    let leaving = view
        .transition
        .to_char_select_s
        .is_some_and(|s| s >= CHAR_SELECT_SWITCH_S);
    if let Some(veil) = assets.veil.as_deref_mut() {
        let next = match view.transition.char_select_veil() {
            Some((fade, gradient_y)) => crate::ui::char_select::veil::CharSelectVeil {
                covered: waiting || leaving,
                fade,
                gradient: Some((gradient_y, false)),
            },
            None => Default::default(),
        };
        if *veil != next {
            *veil = next;
        }
    }
    if leaving {
        menu.sub_screen = MainMenuSubScreen::CharacterSelect;
        menu.overlay_dirty = true;
    }
    leaving
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_vslice_freeplay_system(
    time: Res<Time>,
    keys: Option<Res<ButtonInput<KeyCode>>>,
    mut commands: Commands,
    mut app_scene: ResMut<AppScene>,
    mut menu: ResMut<MainMenuState>,
    mut model: ResMut<FreeplayModel>,
    mut shared: ResMut<MenuSharedState>,
    look: Option<Res<MenuScriptLook>>,
    mut view: ResMut<VSliceFreeplayView>,
    mut assets: VSliceAssets,
    mut q: VSliceQueries,
) {
    let look_ref = look.as_deref();
    let look_gen = look_ref.map_or(0, |l| l.generation);
    if let Some(save) = assets.save.as_deref() {
        model.restore_character(&assets.mods, save);
    }

    let open = app_scene.current == ActiveScene::MainMenu
        && menu.active
        && menu.sub_screen == MainMenuSubScreen::FreeplaySelect
        && model.view_mode == FreeplayViewMode::VSlice;

    if !open {
        // Ready by the time Freeplay opens, so its capsules do not start at 00.
        if menu.active && !menu.songs.is_empty() {
            model.start_background_ratings(&assets.mods, &menu.songs);
        }
        model.replays_open = false;
        if view.open {
            view.despawn_anims(&mut commands);
            for e in &q.entities {
                commands.entity(e).despawn();
            }
            *view = VSliceFreeplayView::default();
        }
        menu.freeplay_back_requested = false;
        return;
    }

    if view.open && step_char_select(&time, &mut view, &mut menu, &mut shared, &mut assets) {
        return;
    }
    // Intro/exit clock (`goBack` once back is pressed; the main menu returns when it ends).
    if view.open {
        let dt = time.delta_secs().min(0.1);
        view.transition.open_s += dt;
        if let Some(exit_s) = view.transition.exit_s.as_mut() {
            *exit_s += dt;
        }
        if menu.freeplay_back_requested && view.transition.exit_s.is_none() {
            view.transition.exit_s = Some(0.0);
            model.replays_open = false;
            for ent in &q.replay_overlays {
                commands.entity(ent).despawn();
            }
        }
        if view.transition.exit_finished() {
            menu.freeplay_back_requested = false;
            menu.sub_screen = MainMenuSubScreen::Root;
            menu.overlay_dirty = true;
            return;
        }
    }

    // On every opening: without mods the look never changes, and the first list would be
    // made without a character, with songs it cannot play.
    if !view.open || view.last_look_gen != look_gen {
        model.refresh_character_and_style(&assets.mods, look_ref);
    }
    // The selector offers the current character's base difficulties (V-Slice
    // `listAllDifficulties`), not every chart id: Darnell's BF mix `bf-easy` is BF's `easy`.
    if !view.open || view.last_look_gen != look_gen {
        let current = base_difficulty(menu.freeplay_diff()).to_string();
        let list = model.difficulty_list(&menu.songs);
        if list != menu.freeplay_diffs {
            menu.freeplay_diff_idx = select_difficulty(&list, &current);
            menu.freeplay_diffs = list;
        }
    }

    // Consume pending return-from-results song reselection before spawning.
    if let Some(ret) = &model.pending_return {
        if let Some(idx) = menu.songs.iter().position(|s| s.id == ret.song_id) {
            menu.song_idx = idx;
        }
        let base = base_difficulty(&ret.difficulty);
        if let Some(d_idx) = menu.freeplay_diffs.iter().position(|d| d == base) {
            menu.freeplay_diff_idx = d_idx;
        }
        // The song that was played is selected, whatever filter or Random led to it.
        model.random_selected = false;
        let listed = menu.songs.get(menu.song_idx).is_some_and(|s| {
            let is_fav = assets
                .save
                .as_deref()
                .is_some_and(|save| save.is_favorite(&s.id));
            model.letter_sort.matches(&s.name, is_fav)
        });
        if !listed {
            model.letter_sort = LetterSort::All;
        }
    }

    // Handle V-Slice-specific keys: R toggles replay list overlay, F toggles favorite, Q/E cycles LetterSort.
    let rank_playing = view.rank.is_some();
    if let Some(keys) = keys.as_deref().filter(|_| {
        !view.transition.busy()
            && view.char_select_delay_s.is_none()
            && !rank_playing
            && !menu.confirming()
            && menu.freeplay_inst_select.is_none()
            && shared.pending_scene.is_none()
            && !assets.quick_panel.as_deref().is_some_and(|qp| qp.is_open())
    }) {
        if model.replays_open {
            if keys.just_pressed(KeyCode::KeyR) || keys.just_pressed(KeyCode::Escape) {
                model.replays_open = false;
                for ent in &q.replay_overlays {
                    commands.entity(ent).despawn();
                }
            } else if !view.replay_entries.is_empty() {
                let len = view.replay_entries.len();
                if keys.just_pressed(KeyCode::ArrowUp) {
                    view.replay_selected = (view.replay_selected + len - 1) % len;
                    view.replays_dirty = true;
                } else if keys.just_pressed(KeyCode::ArrowDown) {
                    view.replay_selected = (view.replay_selected + 1) % len;
                    view.replays_dirty = true;
                } else if keys.just_pressed(KeyCode::Enter)
                    && let Some(entry) = view.replay_entries.get(view.replay_selected)
                    && let Ok(loaded) = load_replay_file(&entry.path)
                {
                    let hdr = loaded.replay.header.clone();
                    model.replays_open = false;
                    for ent in &q.replay_overlays {
                        commands.entity(ent).despawn();
                    }
                    app_scene.pending_launch = Some(PendingSongLaunch {
                        song_id: hdr.song_id,
                        difficulty: hdr.difficulty,
                        variation: hdr.variation,
                        instrumental: String::new(),
                        story_mode: false,
                        playlist_songs: Vec::new(),
                        level_title: None,
                        level_id: None,
                        replay: Some(loaded),
                    });
                    app_scene.return_screen = MenuReturnScreen::FreeplaySelect;
                    // Also stops the preview, which would play over the song.
                    shared.transition_to(ActiveScene::Play, 0.35);
                    return;
                }
            }
            if view.replays_dirty {
                view.replays_dirty = false;
                let name = menu
                    .songs
                    .iter()
                    .find(|s| s.id == view.replay_song_id)
                    .map_or(view.replay_song_id.as_str(), |s| s.name.as_str());
                rebuild_replay_overlay(
                    &mut commands,
                    &assets,
                    &q.replay_overlays,
                    name,
                    &view.replay_entries,
                    view.replay_selected,
                );
            }
            return;
        }
        if keys.just_pressed(KeyCode::KeyR)
            && !model.random_selected
            && let Some(song) = menu.songs.get(menu.song_idx)
        {
            model.replays_open = true;
            view.replay_song_id = song.id.clone();
            view.replay_entries = list_song_replays(assets.replay_store.as_deref(), &song.id);
            view.replay_selected = 0;
            view.replays_dirty = false;
            rebuild_replay_overlay(
                &mut commands,
                &assets,
                &q.replay_overlays,
                &song.name,
                &view.replay_entries,
                view.replay_selected,
            );
            return;
        }
        if keys.just_pressed(KeyCode::KeyF)
            && !model.random_selected
            && let Some(song) = menu.songs.get(menu.song_idx)
            && let Some(save) = assets.save.as_deref_mut()
        {
            let now_fav = save.toggle_favorite(&song.id);
            let _ = save.flush();
            play_menu_sfx(
                &mut commands,
                &assets.mods,
                &assets.asset_server,
                if now_fav {
                    FAVORITE_SFX
                } else {
                    UNFAVORITE_SFX
                },
                0.7,
            );
            view.fav_toggle = Some(FavToggle {
                song_id: song.id.clone(),
                now_favorite: now_fav,
                at_s: view.transition.open_s,
            });
            // The title gets less or more room: it starts sliding again.
            view.selected_since_s = view.transition.open_s;
        }
        if assets.quick_panel.as_deref().is_some_and(|qp| qp.tapped) {
            open_char_select(&mut commands, &mut view, &model, &mut assets);
        }
        if keys.just_pressed(KeyCode::KeyQ) {
            model.letter_sort = model.letter_sort.step(-1);
        } else if keys.just_pressed(KeyCode::KeyE) {
            model.letter_sort = model.letter_sort.step(1);
        }
    }

    let diff = menu.freeplay_diff().to_string();
    let rebuild_screen = !view.open || view.last_look_gen != look_gen;
    let sort_changed = view.last_sort != model.letter_sort;
    let diff_changed = view.last_diff != diff;
    if rebuild_screen || sort_changed || diff_changed {
        let list = model.song_list(&menu.songs, &diff, assets.save.as_deref(), look_ref);
        let mut song_idx = menu.song_idx;
        if sort_changed {
            model.set_filtered_list(list, &mut song_idx);
        } else {
            model.set_difficulty_list(list, &mut song_idx);
        }
        menu.song_idx = song_idx;
    }
    let cur_song = menu
        .songs
        .get(menu.song_idx)
        .filter(|_| !model.random_selected)
        .cloned();

    if rebuild_screen {
        if view.open {
            // The DJ survives a rebuild unless the look (maybe the character) changed.
            if view.last_look_gen != look_gen {
                view.despawn_anims(&mut commands);
            }
            for e in &q.entities {
                commands.entity(e).despawn();
            }
        }
        spawn_vslice_screen(
            &mut commands,
            &menu,
            &mut model,
            look_ref,
            &mut view,
            &mut assets,
        );
        return;
    }
    if sort_changed {
        view.last_sort = model.letter_sort;
        for e in &q.letter_strip {
            commands.entity(e).despawn();
        }
        let font = load_font(&assets, FONT_5BY7_PATH);
        spawn_letter_strip(&mut commands, &assets, model.letter_sort, &font);
    }
    // `generateSongList(currentFilter, true, false)`: another filter or difficulty always brings
    // the whole list in again, even when it holds the same songs.
    if sort_changed || diff_changed {
        for e in q.capsules.iter().chain(&q.title_sheet_parts) {
            commands.entity(e).despawn();
        }
        spawn_capsules(
            &mut commands,
            &menu,
            &model,
            look_ref,
            &mut view,
            &mut assets,
            None,
        );
    }

    let dt = time.delta_secs().min(0.1);
    view.screen_time_s += dt;

    // Animate scrolling backing-card banners and beat glow.
    // `BGScrollingText`: copies `frameWidth + 20` apart (FlxText adds a 2 px gutter a side).
    for (banner, mut tf, layout, mut text) in &mut q.scroll_banners {
        // A script can change the card's texts at any time (`card:<n>` slots).
        let want = look_ref
            .and_then(|l| l.freeplay_text(&format!("card:{}", banner.text_slot)))
            .unwrap_or(&banner.default_text);
        if **text != *want {
            **text = want.to_string();
        }
        let width = layout.size.x / layout.scale_factor.max(1e-3) + 4.0;
        if width <= 4.0 {
            continue;
        }
        let period = width + 20.0;
        let offset = (view.screen_time_s * banner.speed_px_s).rem_euclid(period);
        let x = banner.copy as f32 * period - offset - period + 2.0;
        tf.translation = flx(x, banner.y + 2.0, Z_BACKING_TEXT);
    }
    if shared.conductor_update.beat_changed {
        view.beat_glow_alpha = 0.75;
    } else {
        view.beat_glow_alpha = (view.beat_glow_alpha - dt * 1.2).max(0.0);
    }
    let diff_step = (view.screen_time_s * 24.0) as usize;
    for (mut spr, anim) in &mut q.diff_sprite {
        if let (Some(atlas), false) = (spr.texture_atlas.as_mut(), anim.idle_frames.is_empty())
            && let Some(&index) = anim.idle_frames.get(diff_step % anim.idle_frames.len())
            && atlas.index != index
        {
            atlas.index = index;
        }
    }
    // `hintTimer`: the hint swings between 0.3 and 0.9.
    let swing = ((view.screen_time_s * 2.0).sin() + 1.0) * 0.5;
    for mut color in &mut q.char_select_hint {
        color.0.set_alpha(0.3 + 0.6 * swing);
    }
    for mut spr in &mut q.beat_glows {
        spr.color = Color::WHITE.with_alpha(view.beat_glow_alpha);
    }

    // Update DJ animation timing and draw pieces.
    let now_s = view.screen_time_s;
    let dj_exit_s = view.transition.exit_s;
    let view_dj_y = view.transition.char_select_offset(-175.0);
    if let Some(dj_anim) = &mut view.dj_anim {
        let _ = dj_anim.update(
            &mut commands,
            &assets.mods,
            &assets.asset_server,
            &mut assets.layouts,
            &mut assets.images,
            now_s,
            dt,
            &mut q.sparrows,
        );
        // `exitMovers`: the DJ slides `-width * 1.6` left in 0.5 s (`expoIn`).
        let exit_x = dj_exit_s.map_or(0.0, |e| {
            -DJ_EXIT_DISTANCE
                * crate::utils::easing::EaseKind::ExpoIn.eval(f64::from((e / 0.5).clamp(0.0, 1.0)))
                    as f32
        });
        dj_anim.set_offset([exit_x, view_dj_y]);
        dj_anim.draw(&mut q.pieces);
    }
    if let Some(phrases) = &mut view.confirm_phrases {
        let _ = phrases.update(
            &mut commands,
            &assets.mods,
            &assets.asset_server,
            &mut assets.layouts,
            &mut assets.images,
            now_s,
            dt,
            &mut q.sparrows,
        );
        phrases.draw(&mut q.pieces);
    }
    // `onDJIntroDone` fires when the DJ leaves its intro (or right away without one).
    if view.transition.intro_done_s.is_none() {
        let intro_over = match (&view.dj_anim, view.dj_intro_label.as_deref()) {
            (Some(dj), Some(intro)) => {
                dj.failed() || dj.current_clip().is_some_and(|clip| clip != intro)
            }
            _ => true,
        };
        if intro_over || view.transition.open_s >= DJ_INTRO_TIMEOUT_S {
            view.transition.intro_done_s = Some(view.transition.open_s);
        }
    }

    // Refresh album metadata if song or difficulty changed.
    let song_id = cur_song.as_ref().map_or("", |s| s.id.as_str());
    if song_id != view.last_song_id || diff != view.last_diff {
        if diff_changed {
            let index = |id: &str| menu.freeplay_diffs.iter().position(|d| d == id);
            let count = menu.freeplay_diffs.len();
            // One step to the right, wrapping, or else to the left.
            let right = index(&view.last_diff)
                .zip(index(&diff))
                .is_some_and(|(old, new)| (old + 1) % count.max(1) == new);
            view.diff_slide = Some((view.transition.open_s, right));
        }
        view.last_song_id = song_id.to_string();
        view.last_diff = diff.clone();
        model.refresh_album(&assets.mods, cur_song.as_ref(), &diff);
        // Random and a song without an album have different OST names.
        let name = model_ost_name(look_ref, &model);
        for mut text in &mut q.ost_name {
            if text.0 != name {
                text.0 = name.to_string();
            }
        }
        if view.last_album_id != model.album_id {
            view.last_album_id = model.album_id.clone();
            view.album_switch_s = Some(view.transition.open_s);
            for e in &q.album {
                commands.entity(e).despawn();
            }
            spawn_album(&mut commands, &mut assets, &model);
        }
        let (sprite, anim) = difficulty_sprite(
            &assets.mods,
            &assets.asset_server,
            &mut assets.layouts,
            &diff,
        );
        for (mut spr, mut spr_anim) in &mut q.diff_sprite {
            if diff_changed {
                for e in &q.diff_out {
                    commands.entity(e).despawn();
                }
                commands.spawn((
                    spr.clone(),
                    Anchor::TOP_LEFT,
                    Transform::from_translation(flx(
                        DIFF_SPRITE_POS[0],
                        DIFF_SPRITE_POS[1],
                        Z_DIFF - 0.01,
                    )),
                    VSliceEntity,
                    VSliceMover::new(MoverGroup::DiffSprite),
                    VSliceDiffSpriteOut,
                ));
            }
            *spr = sprite.clone();
            spr_anim.idle_frames = anim.idle_frames.clone();
        }
        view.preview_due = true;
    }
    // The preview waits for the rank animation (`playCurSongPreview` once it ends).
    if view.preview_due && view.rank.is_none() {
        view.preview_due = false;
        if let Some(preview) = assets.preview.as_deref_mut() {
            if model.random_selected {
                request_random_preview(preview);
            } else if let Some(song) = &cur_song {
                match model.chart_for(&song.charts, &diff) {
                    Some(c) => request_song_preview(preview, &song.id, &c.difficulty, &c.variation),
                    None => request_song_preview(preview, &song.id, &diff, &song.variation),
                }
            }
        }
    }

    // Update active slot + smooth scrolling.
    let selected_slot = model.selected_slot(menu.song_idx);
    if view.selected_slot != selected_slot {
        view.selected_slot = selected_slot;
        view.selected_since_s = view.transition.open_s;
    }
    let was_confirmed = view.confirm_s;
    view.confirm_s = if menu.confirming() {
        Some((menu.confirm_total_s - menu.confirm_timer_s).max(0.0))
    } else {
        // Goes on while the screen fades to the song.
        was_confirmed
            .filter(|_| shared.pending_scene.is_some())
            .map(|s| s + dt)
    };
    view.transition.confirm_s = view.confirm_s;
    view.transition.pico_card = super::pico_card::is_used_by(&model.character_id);
    if was_confirmed.is_none() && view.confirm_s.is_some() {
        let label = view.dj_confirm_label.clone();
        if let Some(dj) = &mut view.dj_anim {
            // It ends before the song starts: the DJ must not go back to its idle.
            dj.play_and_hold(&label);
        }
        if let Some(phrases) = &mut view.confirm_phrases {
            phrases.play(MAIN_CLIP, 0, None);
        }
    }

    // Update score + completion percentage from GameSave.
    let rec = cur_song.as_ref().and_then(|song| {
        let key = model.chart_for(&song.charts, &diff).map_or_else(
            || score_key(&diff, &song.variation),
            |c| score_key(&c.difficulty, &c.variation),
        );
        assets.save.as_deref()?.song_score(&song.id, &key)
    });
    view.intended_score = rec.map_or(0, |r| r.score);
    view.intended_completion = rec.map_or(0.0, |r| (r.completion() * 100.0).floor() as f32);

    let score_t = lerp_factor(dt, 0.008);
    view.lerp_score += (view.intended_score as f32 - view.lerp_score) * score_t;
    view.lerp_completion = step_completion(view.lerp_completion, view.intended_completion, score_t);
    let shown_score = view.lerp_score.round().clamp(0.0, 9_999_999.0) as u32;
    let score_str = format!("{shown_score:07}");
    let chars: Vec<char> = score_str.chars().collect();
    for (mut digit, mut spr, mut tf) in &mut q.digits {
        let Some(&ch) = chars.get(digit.place) else {
            continue;
        };
        if digit.digit != ch {
            digit.digit = ch;
            digit.since_s = view.transition.open_s;
        }
        let elapsed_s = view.transition.open_s - digit.since_s;
        if let Some(frames) = view.digit_frames.get(&ch)
            && let Some(index) = score_digit_frame(frames, elapsed_s)
            && let Some(atlas) = spr.texture_atlas.as_mut()
        {
            atlas.index = index;
            tf.translation = score_digit_center(&digit.geom, index, digit.place, ch);
        }
    }

    let completion_str = format!("{}", view.lerp_completion.floor().clamp(0.0, 100.0) as u32);
    if completion_str != view.last_completion_str {
        view.last_completion_str = completion_str.clone();
        for ent in &q.completion_texts {
            commands.entity(ent).despawn();
        }
        let _ = spawn_completion_text(&mut commands, &mut assets, &completion_str);
    }

    // Rating shown by the stars and flames; Random has neither, and neither has a chart whose
    // rating a script replaced with text (`rating:<song>` slot), which shows that text.
    let rating_text = cur_song
        .as_ref()
        .and_then(|song| rating_override(look_ref, &model, song, &diff));
    let rating = cur_song
        .as_ref()
        .filter(|_| rating_text.is_none())
        .map(|song| model.song_rating(song, &diff).unwrap_or(0));
    let exact = match rating_text {
        Some(text) => text.to_string(),
        None => exact_rating_text(
            cur_song
                .as_ref()
                .and_then(|song| model.exact_song_rating(song, &diff)),
        ),
    };
    for mut text in &mut q.exact_rating {
        if **text != exact {
            **text = exact.clone();
        }
    }
    let plus = if rating.is_some_and(beyond_the_stars) {
        "+"
    } else {
        ""
    };
    for mut text in &mut q.rating_plus {
        if **text != plus {
            **text = plus.to_string();
        }
    }
    let now_s = view.transition.open_s;
    if view.shown_rating != rating {
        view.shown_rating = rating;
        view.rating_since_s = now_s;
    }
    if view
        .transition
        .since_intro_done()
        .is_some_and(|s| s >= ALBUM_TITLE_DELAY_S)
    {
        let (count, _) = fire_counts(rating.unwrap_or(0));
        let lit = view.flames_at.iter().filter(|f| f.is_some()).count();
        if lit != count {
            schedule_flames(&mut view.flames_at, count, now_s);
        }
    }

    // Difficulty dots.
    for (dot, mut spr) in &mut q.diff_dots {
        let Some(dot_diff) = menu.freeplay_diffs.get(dot.0) else {
            continue;
        };
        let available = cur_song
            .as_ref()
            .is_none_or(|song| model.chart_for(&song.charts, dot_diff).is_some());
        let want = difficulty_dot_color(dot_diff, dot.0 == menu.freeplay_diff_idx, available);
        if spr.color != want {
            spr.color = want;
        }
    }
}
