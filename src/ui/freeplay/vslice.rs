//! V-Slice Freeplay view (`preview/public-playtest`): angled masked background and animated
//! backing card (`back.png` + scrolling text + beat glow), DJ Animate atlas, album roll,
//! difficulty selector with arrows and dots, digital-number score display, `freeplay-clear`
//! bitmap completion percentage, `freeplay-stars` + `freeplay-flame` rating (stars to 10, fire to 20, blue fire to 30),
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
use crate::ui::main_menu::{MainMenuState, MainMenuSubScreen};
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

const Z_BACKING: f32 = 25.0;
const Z_BACKING_TEXT: f32 = 25.4;
const Z_BACKING_GLOW: f32 = 25.8;
const Z_BG: f32 = 26.0;
/// `confirmGlow2`, `confirmGlow`, `confirmTextGlow` and `backingTextYeah`, in this order.
const Z_CONFIRM: f32 = 25.5;
/// V-Slice draws the DJ and the difficulty images behind the backing image: a new difficulty
/// slides out from under it, next to the selector's arrow.
const Z_DJ: f32 = 25.91;
const Z_DIFF: f32 = 25.95;
const Z_CAPSULE: f32 = 40.0;
const Z_CAPSULE_TEXT: f32 = 42.0;
const Z_ALBUM: f32 = 42.5;
const Z_LETTERS: f32 = 45.0;
/// Over everything that leaves through the top (capsules, letters).
const Z_OVERHANG: f32 = 46.0;
/// Height of the top bar (`overhangStuff`) and how much of it is on screen at rest.
pub(crate) const OVERHANG_H: f32 = 164.0;
pub(crate) const OVERHANG_VISIBLE_H: f32 = 64.0;
const Z_HUD: f32 = 50.0;
const Z_HUD_TEXT: f32 = 52.0;
const Z_RANK_SLAM: f32 = 65.0;

/// `SongMenuItem.realScaled`.
const CAPSULE_SCALE: f32 = 0.8;
/// Height of the capsule frame canvas in `capsule-bf.xml`.
const CAPSULE_FRAME_H: f32 = 132.0;
const MAX_RATING_STARS: i32 = 15;
const FLAME_START_RATING: i32 = 10;
/// One per star; V-Slice has five and stops at rating 15.
pub(crate) const FLAME_COUNT: usize = 10;
/// Above this rating the flames turn blue one by one, from the first.
const BLUE_START_RATING: i32 = FLAME_START_RATING + FLAME_COUNT as i32;
/// `FreeplayFlames`: position of the first flame, step to the next, and delay between them.
const FLAME_POS: [f32; 2] = [913.0, 91.0];
const FLAME_STEP: [f32; 2] = [29.0, 6.0];
const FLAME_DELAY_S: f32 = 0.25;

/// Render layer of the offscreen sheet the capsule titles are drawn to (see [`TitleSheet`]).
const TITLE_RT_LAYER: usize = 26;
/// Margin around a title inside its cell of the sheet, for the blur of its glow.
const TITLE_CELL_PAD: f32 = 12.0;
const TITLE_CELL_H: u32 = 64;
/// Blur of the tight glow every title has.
const TITLE_HALO_BLUR: f32 = 0.35;
/// Upper bound of a `5by7` character's advance at the title size.
const TITLE_CHAR_W: u32 = 22;
const TITLE_CELL_MAX_W: u32 = 2048;
/// Cells per column and columns of the sheet, which keep it within every GPU's 8192 px limit.
const TITLE_SHEET_ROWS: usize = 64;
const TITLE_SHEET_COLUMNS: usize = 4;

const FONT_5BY7_PATH: &str = "ui/fonts/5by7.ttf";
const FONT_WEEK_PATH: &str = "ui/fonts/YoureGone-Regular.otf";
const FONT_5BY7_BOLD_PATH: &str = "ui/fonts/5by7-bold.ttf";
/// Width of `back.png`, for the plain card drawn when it is missing.
const BACKING_CARD_W: f32 = 524.0;
/// Text copies per `BGScrollingText` row (enough to cover the screen at the smallest size).
const SCROLL_BANNER_COPIES: usize = 8;
const BACKING_CARD_PATH: &str = "ui/freeplay/interface/back.png";
const BEAT_GLOW_PATH: &str = "ui/freeplay/interface/beat-glow.png";
const DEFAULT_BG_PATH: &str = "ui/freeplay/backgrounds/bf/week1.png";
const HIGHSCORE_SHEET: &str = "ui/freeplay/interface/highscore";
/// Side of the album art at rest (`album art placeholder`).
const ALBUM_ART_SIZE: f32 = 262.0;
const CLEAR_BOX_PATH: &str = "ui/freeplay/interface/clear-box.png";
const DIFF_SELECTOR_SHEET: &str = "ui/freeplay/interface/difficulty-selector";
const MINI_ARROW_PATH: &str = "ui/freeplay/interface/mini-arrow.png";
const SEPARATOR_PATH: &str = "ui/freeplay/interface/separator.png";
/// How far the DJ slides out (`dj.width * 1.6`).
const DJ_EXIT_DISTANCE: f32 = 960.0;
const CARD_GLOW_PATH: &str = "ui/freeplay/interface/card-glow.png";
const CONFIRM_GLOW_PATH: &str = "ui/freeplay/interface/confirm-glow-1.png";
const CONFIRM_GLOW_DARK_PATH: &str = "ui/freeplay/interface/confirm-glow-2.png";
const CONFIRM_TEXT_PATH: &str = "ui/freeplay/interface/glowing-text.png";
/// `backingTextYeah`: the phrases that cross the card when a song is confirmed.
const CONFIRM_PHRASES_ATLAS: &str = "ui/freeplay/styles/bf/backing-card";
const SORTED_LETTERS_DIR: &str = "ui/freeplay/interface/sorted-letters";
const SORTED_LETTERS_PNG: &str = "ui/freeplay/interface/sorted-letters/spritemap1.png";
const BPM_ICON_PATH: &str = "ui/freeplay/interface/freeplay-capsule/bpm.png";
const DIFF_LABEL_PATH: &str = "ui/freeplay/interface/freeplay-capsule/difficulty.png";
const SMALL_NUMBERS_SHEET: &str = "ui/freeplay/interface/freeplay-capsule/numbers-small";
const BIG_NUMBERS_SHEET: &str = "ui/freeplay/interface/freeplay-capsule/numbers-big";
const FAVORITE_SHEET: &str = "ui/freeplay/interface/favorite";
const RANK_BADGE_SHEET: &str = "ui/freeplay/interface/freeplay-capsule/rank-badge";
const SPARKS_SHEET: &str = "ui/freeplay/interface/sparks";
const SPARKS_ADD_SHEET: &str = "ui/freeplay/interface/sparks-add";
const RANK_VIGNETTE_PATH: &str = "ui/freeplay/interface/rank-vignette.png";
const STARS_SPRITEMAP_PATH: &str = "ui/freeplay/difficulty/freeplay-stars/spritemap1.png";
const STARS_ANIMATION_PATH: &str = "ui/freeplay/difficulty/freeplay-stars/Animation.json";
/// Album art centre on screen (idle frame of `freeplay-album`).
const ALBUM_CENTER: [f32; 2] = [1075.0, 419.0];
/// `DifficultyStars` position; the atlas is drawn with its bounds' top-left there.
const STARS_POS: [f32; 2] = [950.0, 209.0];
/// `spritemap1` pieces: the difficulty star (`3`) and dot (`2`).
const STAR_RECT: Rect = Rect {
    min: Vec2::new(0.0, 150.0),
    max: Vec2::new(57.0, 207.0),
};
/// The lit star (`0`), which ratings above 10 keep and the others flash through.
const STAR_LIT_RECT: Rect = Rect {
    min: Vec2::new(0.0, 0.0),
    max: Vec2::new(58.0, 57.0),
};
/// The flash's last frame (`1`).
const STAR_FLASH_RECT: Rect = Rect {
    min: Vec2::new(0.0, 75.0),
    max: Vec2::new(58.0, 132.0),
};
const STAR_DOT_RECT: Rect = Rect {
    min: Vec2::new(75.0, 150.0),
    max: Vec2::new(90.0, 165.0),
};
const FLAME_SHEET: &str = "ui/freeplay/difficulty/freeplay-flame";
/// The same flames in orange, plus the lit star (`lit star`): the engine's own first fire tier.
const FIRE_SHEET: &str = "ui/freeplay/difficulty/freeplay-fire";
/// The exact rating, in the gap between the stars and the album, parallel to both.
const EXACT_RATING_POS: [f32; 2] = [1100.0, 278.0];
/// The `+` after the last star, for ratings the stars cannot show.
const RATING_PLUS_POS: [f32; 2] = [1257.0, 276.0];
const RATING_PLUS_SIZE: f32 = 40.0;
/// The lit star's outline.
const RATING_PLUS_OUTLINE: Color = Color::srgb(40.0 / 255.0, 227.0 / 255.0, 249.0 / 255.0);
const EXACT_RATING_SIZE: f32 = 16.0;
const EXACT_RATING_ALPHA: f32 = 0.75;
const EXACT_RATING_TILT_DEG: f32 = -9.0;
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

/// Layout of the offscreen texture every capsule title is drawn to, one cell per slot. Text
/// cannot be clipped to a pixel, but a sprite showing part of this texture can: it draws the
/// titles too long for their capsule, and the glow of the selected one.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct TitleSheet {
    pub(crate) cell_w: u32,
    pub(crate) rows: usize,
    pub(crate) columns: usize,
}

impl TitleSheet {
    pub(crate) fn new<'a>(titles: impl Iterator<Item = &'a str>) -> Self {
        let (mut count, mut longest) = (0, 0);
        for title in titles {
            count += 1;
            longest = longest.max(title.chars().count());
        }
        let width = u32::try_from(longest)
            .unwrap_or(u32::MAX)
            .saturating_mul(TITLE_CHAR_W)
            .saturating_add(2 * TITLE_CELL_PAD as u32);
        Self {
            // Even, so that texels line up with the camera's pixels.
            cell_w: width.clamp(64, TITLE_CELL_MAX_W).next_multiple_of(2),
            rows: count.clamp(1, TITLE_SHEET_ROWS),
            columns: count
                .div_ceil(TITLE_SHEET_ROWS)
                .clamp(1, TITLE_SHEET_COLUMNS),
        }
    }

    pub(crate) fn size(&self) -> UVec2 {
        UVec2::new(
            self.cell_w * self.columns as u32,
            TITLE_CELL_H * self.rows as u32,
        )
    }

    /// Top-left of the title of `slot` in the texture; `None` past the sheet's capacity.
    pub(crate) fn title_pos(&self, slot: usize) -> Option<Vec2> {
        let column = slot / TITLE_SHEET_ROWS;
        (column < self.columns).then(|| {
            Vec2::new(
                (column as u32 * self.cell_w) as f32 + TITLE_CELL_PAD,
                (slot % TITLE_SHEET_ROWS) as f32 * TITLE_CELL_H as f32 + TITLE_CELL_PAD,
            )
        })
    }
}

/// Part of a title that shows, in pixels from its left edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TitleWindow {
    pub(crate) from: f32,
    pub(crate) to: f32,
    pub(crate) clipped: bool,
}

/// The window of a title `text_w` wide in a capsule that gives it `clip_px`, `selected_s` after
/// it was selected (`None`: it is not).
pub(crate) fn title_window(text_w: f32, clip_px: f32, selected_s: Option<f32>) -> TitleWindow {
    // FlxText's box has a 2 px gutter on each side.
    let overflow = text_w + 4.0 - clip_px;
    if overflow <= 0.0 {
        return TitleWindow {
            from: 0.0,
            to: text_w,
            clipped: false,
        };
    }
    let from = selected_s.map_or(0.0, |s| capsule_title_slide(s, overflow));
    TitleWindow {
        from,
        to: (from + clip_px - 2.0).min(text_w),
        clipped: true,
    }
}

#[derive(Component)]
pub(super) struct VSliceEntity;

/// Progress of V-Slice's new-rank animation (see [`super::rank_anim`]).
#[derive(Debug, Clone)]
struct RankState {
    song_id: String,
    new_rank: ClearRank,
    old_rank: Option<ClearRank>,
    /// Seconds into the animation at the last frame (`None` before it started).
    last_r: Option<f32>,
    /// Seed of the random shakes and angles.
    seed: u32,
    /// The ranked capsule is drawn above the dimming.
    raised: bool,
}

#[derive(Debug, Clone)]
struct DjFistPump {
    pump_label: String,
    loss_label: String,
    frames: FistPumpFrames,
}

/// The capsule rank badge sheet's frames per rank.
#[derive(Clone)]
struct RankBadgeFrames {
    geom: FrameGeom,
    canvas: [f32; 2],
    frames: Vec<(ClearRank, Vec<usize>)>,
}

impl RankBadgeFrames {
    fn of(&self, rank: ClearRank) -> &[usize] {
        self.frames
            .iter()
            .find(|(r, _)| *r == rank)
            .map_or(&[][..], |(_, f)| f.as_slice())
    }
}

/// Pieces of the new-rank animation.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
enum VSliceRankPart {
    /// `rankCamera.fade`: black over everything.
    Black,
    /// `rankBg`.
    Dim,
    /// `rankVignette` (on the menu camera, ADD).
    Vignette,
    /// `sparks` / `sparksADD` (on the rank camera, ADD).
    Sparks,
    /// `SongMenuItem.fadeAnim`'s trail: copy `n` of the capsule, flying out.
    Ghost(u8),
}

/// Frames and Flixel position of a sparks sprite.
#[derive(Component, Clone)]
struct VSliceRankSparks {
    frames: Vec<usize>,
    geom: FrameGeom,
    pos: [f32; 2],
    canvas: [f32; 2],
}

#[derive(Component)]
struct VSliceBgImage;

#[derive(Component)]
struct VSliceScrollBanner {
    y: f32,
    /// Positive scrolls left, negative right.
    speed_px_s: f32,
    /// Index of this copy in the row.
    copy: usize,
}

#[derive(Component)]
struct VSliceBeatGlow;

/// The offscreen title sheet, its texts and the glow: rebuilt with the capsules.
#[derive(Component)]
pub(crate) struct VSliceTitleSheetPart;

/// `charSelectHint`, whose opacity swings.
#[derive(Component)]
pub(crate) struct VSliceCharSelectHint;

/// The [`super::transition::MoverGroup::LetterSort`] strip: rebuilt when the filter changes.
#[derive(Component)]
pub(crate) struct VSliceLetterStrip;

/// Pixel icon of a capsule: `idle` loops at 10 fps; confirming plays `confirm`, then loops
/// `confirm-hold`.
#[derive(Component)]
pub(crate) struct VSliceCapsuleIcon {
    slot: usize,
    geom: FrameGeom,
    origin: [f32; 2],
    idle: Vec<usize>,
    confirm: Vec<usize>,
    hold: Vec<usize>,
}

impl VSliceCapsuleIcon {
    fn frame(&self, time_s: f32, confirm_s: Option<f32>) -> Option<usize> {
        let step = |s: f32| (s.max(0.0) * 10.0) as usize;
        let looped = |frames: &[usize], n: usize| frames.get(n % frames.len().max(1)).copied();
        confirm_s
            .filter(|_| !self.confirm.is_empty())
            .and_then(|s| {
                let n = step(s);
                self.confirm.get(n).copied().or_else(|| {
                    looped(&self.hold, n - self.confirm.len())
                        .or_else(|| self.confirm.last().copied())
                })
            })
            .or_else(|| looped(&self.idle, step(time_s)))
    }
}

/// The week label of a capsule, scaled around its centre once its size is known.
#[derive(Component)]
pub(crate) struct VSliceCapsuleWeek {
    pos: [f32; 2],
}

#[derive(Component)]
pub(crate) struct VSliceCapsule {
    /// Display slot (`0` = Random, `1..=visible.len()` = song rows).
    slot: usize,
    /// Current Flixel top-left of the `SongMenuItem` group, eased towards its target.
    pos: Vec2,
}

#[derive(Component)]
pub(crate) struct VSliceCapsuleBg {
    slot: usize,
    geom: FrameGeom,
    /// Scale origin: the centre of the sheet's first frame canvas, as Flixel sets it.
    origin: [f32; 2],
}

/// The song title of a capsule (alpha 0.6 while unselected).
#[derive(Component)]
pub(crate) struct VSliceCapsuleTitle {
    slot: usize,
    song_id: Option<String>,
    has_rank: bool,
}

/// The visible part of a title too long for its capsule, from the title sheet.
#[derive(Component)]
pub(crate) struct VSliceCapsuleTitleClip {
    slot: usize,
}

/// The tight glow around a title (`CapsuleText`'s `GlowFilter`), on every capsule.
#[derive(Component)]
pub(crate) struct VSliceCapsuleTitleHalo {
    slot: usize,
    color: Color,
}

/// The clear-rank badge of a capsule (dimmed while unselected).
#[derive(Component)]
pub(crate) struct VSliceCapsuleRank {
    slot: usize,
    /// Local z (the blurred glow sits under the sharp badge).
    z: f32,
}

#[derive(Component)]
pub(crate) struct VSliceCapsuleGlowSprite;

#[derive(Component)]
pub(crate) struct VSliceCapsuleFav {
    slot: usize,
    song_id: String,
    /// `favIconBlurred`: a second copy (ADD) that brightens the selected capsule's.
    blurred: bool,
    pos: [f32; 2],
    canvas: [f32; 2],
    geom: FrameGeom,
    frames: Vec<usize>,
}

#[derive(Component)]
pub(crate) struct VSliceCapsuleRatingDigit {
    slot: usize,
    place: usize,
    geom: FrameGeom,
}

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

/// `SongMenuItem` song title: `CapsuleText(capsule.width * 0.26, 45)` plus FlxText's 2 px
/// gutter, at `40 * realScaled` px.
const CAPSULE_TITLE_POS: [f32; 2] = [612.0 * 0.26 + 2.0, 47.0];
const CAPSULE_TITLE_SIZE: f32 = 32.0;

/// `CapsuleNumber.set_digit`: `1` and `3` are nudged right by their offsets.
fn capsule_digit_shift(digit: u32) -> f32 {
    match digit {
        1 => 4.0,
        3 => 1.0,
        _ => 0.0,
    }
}

/// `SongMenuItem.updateBPM`: the three BPM digits (zero-padded) with their group-local x.
pub(crate) fn capsule_bpm_digits(bpm: u32) -> [(u32, f32); 3] {
    let shift_x = if bpm / 100 == 1 { 186.0 } else { 191.0 };
    let digits = [
        if bpm < 100 { 0 } else { (bpm / 100) % 10 },
        if bpm < 10 { 0 } else { (bpm / 10) % 10 },
        bpm % 10,
    ];
    let mut temp_shift = 0.0;
    let mut out = [(0, 0.0); 3];
    for (i, (slot, digit)) in out.iter_mut().zip(digits).enumerate() {
        if i == 1 && bpm >= 10 && digit == 1 {
            temp_shift = -4.0;
        }
        if i == 2 && digit == 1 {
            temp_shift -= 4.0;
        }
        *slot = (
            digit,
            shift_x + i as f32 * 11.0 + temp_shift + capsule_digit_shift(digit),
        );
    }
    out
}

/// `SongMenuItem.updateDifficultyRating`: two zero-padded digits.
pub(crate) fn capsule_rating_digit(rating: u32, place: usize) -> u32 {
    if place == 0 {
        (rating / 10) % 10
    } else {
        rating % 10
    }
}

/// Local centre of difficulty digit `place` (`CapsuleNumber(466 + i * 30, 32, big)`, 0.9).
fn rating_digit_center(geom: &FrameGeom, index: usize, place: usize, digit: u32) -> Vec3 {
    geom.center(
        index,
        [
            466.0 + place as f32 * 30.0 + capsule_digit_shift(digit),
            32.0,
        ],
        [0.0, 0.0],
        [0.9, 0.9],
        1.2,
    )
}

/// `rank-badge` animation of a clear rank (`ScoringRank.getFreeplayRankIconAsset`).
fn rank_badge_prefix(rank: ClearRank) -> &'static str {
    match rank {
        ClearRank::Marvelous => "PERFECT rank GOLD",
        ClearRank::Perfect => "PERFECT rank",
        ClearRank::Excellent => "EXCELLENT rank",
        ClearRank::Great => "GREAT rank",
        ClearRank::Good => "GOOD rank",
        ClearRank::Loss => "LOSS rank",
    }
}

/// One star or dot of a `diff stars` block, placed relative to the atlas bounds' top-left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct StarPiece {
    pub star: bool,
    pub top_left: [f32; 2],
    pub scale: f32,
    /// Frame of the star's own timeline (see [`parse_star_frames`]) the block starts on.
    pub first_frame: usize,
    /// The star plays its timeline (`LP`) instead of holding `first_frame` (`SF`).
    pub looped: bool,
}

/// One 24 fps frame of the `difficulty stars` symbol.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct StarFrame {
    pub rect: Rect,
    /// Position inside the symbol.
    pub offset: [f32; 2],
    pub scale: f32,
}

/// Reads the timeline of the `difficulty stars` symbol: a black star that flashes near its end.
/// Its frame 65, which ratings above 10 hold, is the lit star.
pub(crate) fn parse_star_frames(raw: &str) -> Vec<StarFrame> {
    use serde_json::Value;
    let Ok(json) = serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}')) else {
        return Vec::new();
    };
    let symbols = json.pointer("/SD/S").and_then(Value::as_array);
    let frames_of_symbol = |name: &str| {
        symbols?
            .iter()
            .find(|s| s.get("SN").and_then(Value::as_str) == Some(name))?
            .pointer("/TL/L/0/FR")?
            .as_array()
    };
    // `(scale, x, y)` of an instance's matrix.
    let matrix = |instance: &Value| {
        let m = instance.get("MX")?.as_array()?;
        let at = |i: usize| m.get(i).and_then(Value::as_f64).map(|v| v as f32);
        Some((at(0)?, at(4)?, at(5)?))
    };
    let bitmap = |instance: &Value| {
        let (scale, x, y) = matrix(instance)?;
        let rect = match instance.get("N")?.as_str()? {
            "0" => STAR_LIT_RECT,
            "1" => STAR_FLASH_RECT,
            "3" => STAR_RECT,
            _ => return None,
        };
        Some(StarFrame {
            rect,
            offset: [x, y],
            scale,
        })
    };
    let mut out = Vec::new();
    for frame in frames_of_symbol("difficulty stars").into_iter().flatten() {
        let star = frame.pointer("/E/0").and_then(|element| {
            if let Some(instance) = element.get("ASI") {
                return bitmap(instance);
            }
            let instance = element.get("SI")?;
            let (scale, x, y) = matrix(instance)?;
            let inner = frames_of_symbol(instance.get("SN")?.as_str()?)?
                .first()?
                .pointer("/E/0/ASI")?;
            let star = bitmap(inner)?;
            Some(StarFrame {
                offset: [x + scale * star.offset[0], y + scale * star.offset[1]],
                scale: scale * star.scale,
                ..star
            })
        });
        let duration = frame.get("DU").and_then(Value::as_u64).unwrap_or(1);
        if let Some(star) = star {
            out.extend((0..duration.min(1000)).map(|_| star));
        }
    }
    out
}

/// What `piece` shows `elapsed_s` after its block started: bitmap, top-left and scale.
pub(crate) fn star_piece_pose(
    piece: &StarPiece,
    frames: &[StarFrame],
    elapsed_s: f32,
) -> (Rect, [f32; 2], f32) {
    if !piece.star {
        return (STAR_DOT_RECT, piece.top_left, piece.scale);
    }
    // The block lasts 100 frames and starts over (`DifficultyStars.update`).
    let played = if piece.looped {
        (elapsed_s.max(0.0) * 24.0) as usize % 100
    } else {
        0
    };
    let index = (piece.first_frame + played) % frames.len().max(1);
    let (Some(rest), Some(now)) = (frames.first(), frames.get(index)) else {
        return (STAR_RECT, piece.top_left, piece.scale);
    };
    let outer = piece.scale / rest.scale.max(1e-3);
    (
        now.rect,
        [
            piece.top_left[0] + outer * (now.offset[0] - rest.offset[0]),
            piece.top_left[1] + outer * (now.offset[1] - rest.offset[1]),
        ],
        outer * now.scale,
    )
}

/// Reads the first frame of each 100-frame difficulty block of the `freeplay-stars`
/// `Animation.json`: `difficulty stars` instances (a 57 px star at (1.3, 3.3), scaled 0.814)
/// and `diffuculty dot` instances (a 15 px dot), offset so the bounds of all blocks start at 0.
pub(crate) fn parse_stars_layout(raw: &str) -> Vec<Vec<StarPiece>> {
    let Ok(json) = serde_json::from_str::<serde_json::Value>(raw.trim_start_matches('\u{feff}'))
    else {
        return Vec::new();
    };
    let frames = json
        .pointer("/AN/TL/L/0/FR")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut blocks: Vec<Vec<StarPiece>> = frames
        .iter()
        .map(|frame| {
            frame
                .get("E")
                .and_then(serde_json::Value::as_array)
                .map(|elems| {
                    elems
                        .iter()
                        .filter_map(|e| {
                            let si = e.get("SI")?;
                            let name = si.get("SN")?.as_str()?;
                            let mx = si.get("MX")?.as_array()?;
                            let m = |i: usize| mx.get(i).and_then(serde_json::Value::as_f64);
                            let (scale, tx, ty) = (m(0)? as f32, m(4)? as f32, m(5)? as f32);
                            let star = name == "difficulty stars";
                            let top_left = if star {
                                [tx + scale * 1.3, ty + scale * 3.3]
                            } else {
                                [tx, ty]
                            };
                            let scale = if star { scale * 0.814 } else { scale };
                            let first_frame = si
                                .get("FF")
                                .and_then(serde_json::Value::as_u64)
                                .unwrap_or(0);
                            let looped =
                                si.get("LP").and_then(serde_json::Value::as_str) != Some("SF");
                            Some(StarPiece {
                                star,
                                top_left,
                                scale,
                                first_frame: usize::try_from(first_frame).unwrap_or(0),
                                looped,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default()
        })
        .collect();
    let min = blocks.iter().flatten().fold([f32::MAX, f32::MAX], |m, p| {
        [m[0].min(p.top_left[0]), m[1].min(p.top_left[1])]
    });
    for piece in blocks.iter_mut().flatten() {
        piece.top_left = [piece.top_left[0] - min[0], piece.top_left[1] - min[1]];
    }
    blocks
}

/// `PixelatedIcon.setCharacter`: the longest `-`-separated prefix of `character` with a
/// `ui/freeplay/characters/<prefix>.png` (`mom-car` uses `mom`), without the extension.
pub(crate) fn pixel_icon_path(character: &str, exists: impl Fn(&str) -> bool) -> Option<String> {
    let mut name = String::new();
    let mut found = None;
    for (i, part) in character.split('-').enumerate() {
        if i > 0 {
            name.push('-');
        }
        name.push_str(part);
        let rel = format!("ui/freeplay/characters/{name}");
        if exists(&format!("{rel}.png")) {
            found = Some(rel);
        }
    }
    found
}

/// Top-left of difficulty dot `i` of `count` (`refreshDots(5, ...)`: 30 px apart, centred
/// around (260, 170) with a 14.7 px group shift per dot, eight per row).
pub(crate) fn difficulty_dot_pos(i: usize, count: usize) -> [f32; 2] {
    const MAX_PER_ROW: usize = 8;
    let group_x = 260.0 - 14.7 * (count.clamp(1, MAX_PER_ROW) - 1) as f32;
    let shift = 30.0 * 5.0 / 2.0;
    [
        group_x + 30.0 * (i % MAX_PER_ROW) as f32 - shift,
        170.0 + 30.0 * (i / MAX_PER_ROW) as f32,
    ]
}

/// `DifficultyDot` colour: white when selected, dark grey otherwise (purple tones for
/// `erect`/`nightmare`); near black at 0.33 alpha when the song lacks that difficulty.
pub(crate) fn difficulty_dot_color(difficulty: &str, selected: bool, available: bool) -> Color {
    if !available {
        return Color::srgba_u8(0x12, 0x12, 0x12, 84);
    }
    let night = matches!(difficulty, "erect" | "nightmare");
    match (night, selected) {
        (false, true) => Color::srgb_u8(0xFA, 0xFA, 0xFA),
        (false, false) => Color::srgb_u8(0x48, 0x48, 0x48),
        (true, true) => Color::srgb_u8(0xC2, 0x8A, 0xFF),
        (true, false) => Color::srgb_u8(0x34, 0x29, 0x6A),
    }
}

/// One `FreeplayLetter` category drawn from the `sorted-letters` atlas.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LetterIcon {
    /// Bitmap of the category's `movin <x>` symbol in `spritemap1.png`.
    pub(crate) rect: Rect,
    /// The bitmap is stored turned 90 degrees in the spritemap (`"rotated": true`).
    pub(crate) rotated: bool,
    /// Scale the `<X> move` timeline gives that symbol.
    pub(crate) scale: f32,
    /// Vertical offset of every 24 fps frame of `<X> move`, relative to its first frame
    /// (the bounce the selected letter loops; the others hold frame 0).
    pub(crate) bounce_y: Vec<f32>,
}

/// Reads the `sorted-letters` atlas, keyed by `<X> move` symbol name.
fn read_letter_icons(mods: &ModRegistry) -> HashMap<String, LetterIcon> {
    let read = |name: &str| {
        mods.resolve_file(&format!("{SORTED_LETTERS_DIR}/{name}"))
            .and_then(|p| std::fs::read_to_string(p).ok())
    };
    match (read("Animation.json"), read("spritemap1.json")) {
        (Some(anim), Some(map)) => parse_letter_icons(&anim, &map),
        _ => HashMap::new(),
    }
}

/// Parses an Animate `Animation.json` (long key names) and its `spritemap1.json`: every
/// symbol whose first layer nests another symbol holding a bitmap becomes a [`LetterIcon`].
pub(crate) fn parse_letter_icons(animation: &str, spritemap: &str) -> HashMap<String, LetterIcon> {
    use serde_json::Value;
    let parse = |raw: &str| serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}')).ok();
    let (Some(anim), Some(map)) = (parse(animation), parse(spritemap)) else {
        return HashMap::new();
    };
    let sprites: HashMap<&str, (Rect, bool)> = map
        .pointer("/ATLAS/SPRITES")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let s = s.get("SPRITE")?;
            let f = |k: &str| s.get(k).and_then(Value::as_f64).map(|v| v as f32);
            let (x, y, w, h) = (f("x")?, f("y")?, f("w")?, f("h")?);
            let rotated = s.get("rotated").and_then(Value::as_bool).unwrap_or(false);
            Some((
                s.get("name")?.as_str()?,
                (Rect::new(x, y, x + w, y + h), rotated),
            ))
        })
        .collect();
    let symbols: HashMap<&str, &Value> = anim
        .pointer("/SYMBOL_DICTIONARY/Symbols")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|sym| Some((sym.get("SYMBOL_name")?.as_str()?, sym)))
        .collect();
    let bitmap_of = |symbol: &str| {
        let name = symbols
            .get(symbol)?
            .pointer("/TIMELINE/LAYERS/0/Frames/0/elements/0/ATLAS_SPRITE_instance/name")?
            .as_str()?;
        sprites.get(name).copied()
    };
    symbols
        .iter()
        .filter_map(|(&name, sym)| {
            let frames = sym.pointer("/TIMELINE/LAYERS/0/Frames")?.as_array()?;
            let mut inner = None;
            let mut scale = 1.0;
            let mut bounce_y = Vec::new();
            for frame in frames {
                let inst = frame.pointer("/elements/0/SYMBOL_Instance")?;
                let matrix = inst.get("Matrix3D")?;
                let m = |k: &str| matrix.get(k).and_then(Value::as_f64).map(|v| v as f32);
                if inner.is_none() {
                    inner = Some(inst.get("SYMBOL_name")?.as_str()?);
                    scale = m("m00")?;
                }
                let duration = frame.get("duration").and_then(Value::as_u64).unwrap_or(1);
                for _ in 0..duration.max(1) {
                    bounce_y.push(m("m31")?);
                }
            }
            let (rect, rotated) = bitmap_of(inner?)?;
            let first = bounce_y.first().copied().unwrap_or(0.0);
            bounce_y.iter_mut().for_each(|y| *y -= first);
            Some((
                name.to_string(),
                LetterIcon {
                    rect,
                    rotated,
                    scale,
                    bounce_y,
                },
            ))
        })
        .collect()
}

/// Index of `wanted` in the selector's `list`, else `normal`'s, else the first.
pub(crate) fn select_difficulty(list: &[String], wanted: &str) -> usize {
    list.iter()
        .position(|d| d == wanted)
        .or_else(|| list.iter().position(|d| d == "normal"))
        .unwrap_or(0)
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

/// `ScoreNum`: a digit of the score, which flashes whenever it changes.
#[derive(Component)]
struct VSliceScoreDigit {
    place: usize,
    digit: char,
    /// `transition.open_s` when `digit` was set.
    since_s: f32,
    geom: FrameGeom,
}

/// Frame of a score digit `elapsed_s` after it changed: its 24 fps flash plays once.
pub(crate) fn score_digit_frame(frames: &[usize], elapsed_s: f32) -> Option<usize> {
    let step = (elapsed_s.max(0.0) * 24.0) as usize;
    frames.get(step).or_else(|| frames.last()).copied()
}

/// Centre of a score digit in the world: `FreeplayScore(FlxG.width - 353, 60)`, `ScoreNum`s
/// 45 px apart at 0.4 scale. The group sits at y 60 and adds its digits at y 60 too, so Flixel
/// puts them at y 120. `1` is nudged 15 px right.
fn score_digit_center(geom: &FrameGeom, frame: usize, place: usize, digit: char) -> Vec3 {
    let nudge = if digit == '1' { 15.0 } else { 0.0 };
    let x = SCREEN_WIDTH - 353.0 + place as f32 * 45.0 + nudge;
    let center = geom.center(frame, [x, 120.0], [0.0, 0.0], [0.4, 0.4], Z_HUD);
    flx(center.x, -center.y, Z_HUD)
}

/// `DifficultySelector`: an arrow next to the difficulty image.
#[derive(Component)]
pub(crate) struct VSliceDiffArrow {
    right: bool,
    frames: Vec<usize>,
    geom: FrameGeom,
    canvas: [f32; 2],
}

/// How long a used arrow stays small and white (`moveShitDown`).
const ARROW_PRESS_S: f32 = 2.0 / 24.0;

/// Whether the arrow on the `right` (or left) shows as pressed, given the last difficulty change
/// (when, and whether it went right).
pub(crate) fn arrow_pressed(slide: Option<(f32, bool)>, right: bool, now_s: f32) -> bool {
    slide.is_some_and(|(at_s, went_right)| went_right == right && now_s - at_s < ARROW_PRESS_S)
}

#[derive(Component)]
struct VSliceCompletionText;

/// `DifficultySprite`: an image, or a Sparrow sheet looping its `idle` frames (`nightmare`).
#[derive(Component, Default)]
pub(crate) struct VSliceDiffSprite {
    idle_frames: Vec<usize>,
}

/// The previous difficulty's image, sliding out after a change.
#[derive(Component)]
pub(crate) struct VSliceDiffSpriteOut;

/// `grpDifficulties` resting place.
const DIFF_SPRITE_POS: [f32; 2] = [90.0, 80.0];
const DIFF_SLIDE_S: f32 = 0.2;

/// Flixel x of the new and the previous difficulty image `elapsed_s` after moving `right` or
/// left in the selector (`changeDiff`: 0.2 s, `circInOut`).
pub(crate) fn difficulty_slide_x(elapsed_s: f32, right: bool) -> (f32, f32) {
    let t = f64::from((elapsed_s / DIFF_SLIDE_S).clamp(0.0, 1.0));
    let p = crate::utils::easing::EaseKind::CircInOut.eval(t) as f32;
    let (from, to) = if right {
        (500.0, -320.0)
    } else {
        (-320.0, 500.0)
    };
    let rest = DIFF_SPRITE_POS[0];
    (from + (rest - from) * p, rest + (to - rest) * p)
}

/// Slides the difficulty images; the new one is half transparent for its first 24 fps frame.
/// Plays the selector's arrows, the one just used small and white.
#[allow(clippy::type_complexity)] // Disjoint Bevy queries over the two images.
pub(crate) fn animate_vslice_difficulty(
    mut commands: Commands,
    view: Res<VSliceFreeplayView>,
    mut current: Query<(&mut Transform, &mut Sprite), With<VSliceDiffSprite>>,
    mut previous: Query<
        (Entity, &mut Transform),
        (With<VSliceDiffSpriteOut>, Without<VSliceDiffSprite>),
    >,
    mut arrows: Query<
        (
            &VSliceDiffArrow,
            &mut Sprite,
            &mut Transform,
            &mut MenuSpriteFx,
        ),
        (Without<VSliceDiffSprite>, Without<VSliceDiffSpriteOut>),
    >,
) {
    let step = (view.screen_time_s * 24.0) as usize;
    for (arrow, mut sprite, mut tf, mut fx) in &mut arrows {
        let pressed = arrow_pressed(view.diff_slide, arrow.right, view.transition.open_s);
        let Some(&index) = arrow.frames.get(step % arrow.frames.len().max(1)) else {
            continue;
        };
        if let Some(atlas) = sprite.texture_atlas.as_mut() {
            atlas.index = index;
        }
        // At (20, 70) and (325, 70) (`grpDifficulties.y - 10`).
        let x = if arrow.right { 325.0 } else { 20.0 };
        let (scale, y) = if pressed { (0.5, 75.0) } else { (1.0, 70.0) };
        let origin = arrow.canvas.map(|v| v * 0.5);
        let center = arrow
            .geom
            .center(index, [x, y], origin, [scale, scale], Z_HUD);
        tf.translation = flx(center.x, -center.y, Z_HUD);
        tf.scale = Vec3::new(scale, scale, 1.0);
        if fx.filters.is_empty() == pressed {
            *fx = if pressed {
                MenuSpriteFx::default().with(SpriteFilter::PureColor { color: [1.0; 4] })
            } else {
                MenuSpriteFx::default()
            };
        }
    }
    let Some((at_s, right)) = view.diff_slide.filter(|_| view.open) else {
        return;
    };
    let elapsed = view.transition.open_s - at_s;
    let (new_x, old_x) = difficulty_slide_x(elapsed, right);
    for (mut tf, mut sprite) in &mut current {
        tf.translation = flx(new_x, DIFF_SPRITE_POS[1], Z_DIFF);
        let alpha = if elapsed < 1.0 / 24.0 { 0.5 } else { 1.0 };
        if sprite.color.alpha() != alpha {
            sprite.color.set_alpha(alpha);
        }
    }
    for (entity, mut tf) in &mut previous {
        if elapsed >= DIFF_SLIDE_S {
            commands.entity(entity).despawn();
        } else {
            tf.translation = flx(old_x, DIFF_SPRITE_POS[1], Z_DIFF - 0.01);
        }
    }
}

/// `DifficultySprite`'s graphic for `diff`: `ui/freeplay/difficulty/<id>` with the last `-part`
/// dropped until an image exists; a Sparrow sheet when an XML sits next to it.
fn difficulty_sprite(
    mods: &ModRegistry,
    asset_server: &AssetServer,
    layouts: &mut Assets<TextureAtlasLayout>,
    diff: &str,
) -> (Sprite, VSliceDiffSprite) {
    let mut id = diff.to_string();
    let rel = loop {
        let rel = format!("ui/freeplay/difficulty/{id}");
        if mods.resolve_file(&format!("{rel}.png")).is_some() {
            break rel;
        }
        match id.rsplit_once('-') {
            Some((head, _)) => id = head.to_string(),
            None => break format!("ui/freeplay/difficulty/{diff}"),
        }
    };
    if let Some(sheet) = SparrowSheet::load(mods, asset_server, layouts, &rel) {
        let mut idle: Vec<(&str, usize)> = sheet
            .atlas
            .frames
            .iter()
            .enumerate()
            .filter(|(_, f)| f.name.starts_with("idle0"))
            .map(|(i, f)| (f.name.as_str(), i))
            .collect();
        idle.sort_by(|a, b| a.0.cmp(b.0));
        let idle_frames: Vec<usize> = idle.into_iter().map(|(_, i)| i).collect();
        let index = idle_frames.first().copied().unwrap_or(0);
        let sprite = Sprite::from_atlas_image(
            sheet.texture,
            TextureAtlas {
                layout: sheet.layout,
                index,
            },
        );
        return (sprite, VSliceDiffSprite { idle_frames });
    }
    let tex = load_menu_image(mods, asset_server, &format!("{rel}.png"));
    (Sprite::from_image(tex), VSliceDiffSprite::default())
}

/// Every image the difficulty selector and the album roll can show. Loading one on demand would
/// queue it behind the DJ's atlases, and it would appear after its animation had already played.
fn selector_images(menu: &MainMenuState, assets: &mut VSliceAssets) -> Vec<Handle<Image>> {
    let mut images: Vec<Handle<Image>> = menu
        .freeplay_diffs
        .iter()
        .map(|diff| {
            difficulty_sprite(
                &assets.mods,
                &assets.asset_server,
                &mut assets.layouts,
                diff,
            )
            .0
            .image
        })
        .collect();
    let albums: std::collections::BTreeSet<&str> = menu
        .songs
        .iter()
        .flat_map(|song| &song.charts)
        .filter_map(|chart| chart.album.as_deref())
        .collect();
    for album in albums
        .into_iter()
        .filter_map(|id| load_album(&assets.mods, id))
    {
        for rel in [&album.album_art_asset, &album.album_title_asset] {
            let path = format!("{}.png", rel.trim_end_matches(".png"));
            if assets.mods.resolve_file(&path).is_some() {
                images.push(load_menu_image(&assets.mods, &assets.asset_server, &path));
            }
        }
    }
    images
}

#[derive(Component)]
struct VSliceOstName;

#[derive(Component)]
pub(crate) struct VSliceAlbumArt;

/// Plays `switch` once, then loops `idle`.
#[derive(Component)]
pub(crate) struct VSliceAlbumTitle {
    pos: [f32; 2],
    geom: FrameGeom,
    switch: Vec<usize>,
    idle: Vec<usize>,
}

/// The selected `FreeplayLetter`, looping its `<X> move` bounce at 24 fps.
#[derive(Component)]
pub(crate) struct VSliceLetterBounce {
    base: Vec3,
    bounce_y: Vec<f32>,
    elapsed_s: f32,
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

/// Plays the selected letter's bounce (`FreeplayLetter` replays `<X> move` when it ends).
pub(crate) fn animate_vslice_letters(
    time: Res<Time>,
    mut letters: Query<(&mut VSliceLetterBounce, &mut Transform)>,
) {
    for (mut letter, mut tf) in &mut letters {
        letter.elapsed_s += time.delta_secs();
        let len = letter.bounce_y.len();
        if len == 0 {
            continue;
        }
        let frame = (letter.elapsed_s * 24.0) as usize % len;
        let y = letter.base.y - letter.bounce_y.get(frame).copied().unwrap_or(0.0);
        if tf.translation.y != y {
            tf.translation.y = y;
        }
    }
}

/// How many of the first stars burn, and how many of those burn blue: 1–10 are plain stars,
/// 11–20 light one orange flame each and 21–30 turn them blue.
pub(crate) fn fire_counts(rating: i32) -> (usize, usize) {
    let above = |start: i32| {
        usize::try_from(rating.saturating_sub(start))
            .unwrap_or(0)
            .min(FLAME_COUNT)
    };
    (above(FLAME_START_RATING), above(BLUE_START_RATING))
}

/// Text of the exact rating.
pub(crate) fn exact_rating_text(rating: Option<f64>) -> String {
    rating
        .filter(|r| r.is_finite())
        .map_or_else(String::new, |r| format!("{:.2}", r.max(0.0)))
}

/// Place of piece `index` among its block's stars, from the left.
fn star_order(pieces: &[StarPiece], index: usize) -> usize {
    let Some(x) = pieces.get(index).map(|p| p.top_left[0]) else {
        return 0;
    };
    pieces
        .iter()
        .filter(|p| p.star && p.top_left[0] < x)
        .count()
}

/// Whether `rating` is above what a full row of blue fire stands for.
pub(crate) fn beyond_the_stars(rating: i32) -> bool {
    rating > BLUE_START_RATING + FLAME_COUNT as i32
}

#[derive(Component)]
pub(crate) struct VSliceExactRating;

#[derive(Component)]
pub(crate) struct VSliceRatingPlus;

#[derive(Component)]
pub(crate) struct VSliceRatingStar {
    index: usize,
    blue: Handle<Image>,
    /// Texture and rect of the orange lit star.
    fire: Option<(Handle<Image>, Rect)>,
}

#[derive(Component)]
pub(crate) struct VSliceRatingFlame {
    index: usize,
    fire: Arc<FlameLook>,
    blue: Arc<FlameLook>,
}

/// One colour of the flames.
struct FlameLook {
    texture: Handle<Image>,
    layout: Handle<TextureAtlasLayout>,
    geom: FrameGeom,
    canvas: [f32; 2],
    frames: Vec<usize>,
}

impl FlameLook {
    fn of(sheet: &SparrowSheet) -> Arc<Self> {
        Arc::new(Self {
            texture: sheet.texture.clone(),
            layout: sheet.layout.clone(),
            geom: FrameGeom::of(sheet),
            canvas: sheet.canvas,
            frames: frames_of(sheet, "fire loop full instance "),
        })
    }
}

/// Frame of a flame lit for `elapsed_s`: it plays once, then loops from its third frame.
pub(crate) fn flame_frame(elapsed_s: f32, frames: usize) -> usize {
    let frame = (elapsed_s.max(0.0) * 24.0) as usize;
    if frame < frames || frames <= 2 {
        frame.min(frames.saturating_sub(1))
    } else {
        2 + (frame - 2) % (frames - 2)
    }
}

/// `FreeplayFlames.set_flameCount`: puts out the flames past `count` and lights the missing
/// ones from `now_s`, [`FLAME_DELAY_S`] apart.
pub(crate) fn schedule_flames(lit: &mut [Option<f32>], count: usize, now_s: f32) {
    let mut waiting = 0;
    for (i, flame) in lit.iter_mut().enumerate() {
        if i >= count {
            *flame = None;
        } else if flame.is_none_or(|at| at > now_s) {
            *flame = Some(now_s + FLAME_DELAY_S * waiting as f32);
            waiting += 1;
        }
    }
}

#[derive(Component)]
struct VSliceDiffDot(usize);

#[derive(Component)]
struct VSliceReplayOverlay;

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
    ost_name: Query<'w, 's, &'static mut Text2d, (With<VSliceOstName>, Without<VSliceExactRating>)>,
    exact_rating: Query<'w, 's, &'static mut Text2d, With<VSliceExactRating>>,
    rating_plus: Query<
        'w,
        's,
        &'static mut Text2d,
        (
            With<VSliceRatingPlus>,
            Without<VSliceExactRating>,
            Without<VSliceOstName>,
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

/// Flixel top-left `(x, y)` a capsule at `slot` moves to while `selected_slot` is selected:
/// V-Slice `FreeplayState.changeSelection` with `SongMenuItem.intendedX/intendedY` (16:9, so no
/// cutout shift). The selected capsule sits at index 1 under the Random one.
pub(crate) fn capsule_target_pos(slot: usize, selected_slot: usize) -> (f32, f32) {
    let index = slot as f32 + 1.0 - selected_slot as f32;
    let mut y = index * (CAPSULE_FRAME_H * CAPSULE_SCALE + 10.0) + 120.0;
    // Edge capsules go further offscreen, and the ones above the selection 100 px more.
    if index < 0.0 {
        y -= 50.0;
    } else if index > 4.0 {
        y += 10.0;
    }
    if slot + 1 < selected_slot {
        y -= 100.0;
    }
    (270.0 + 60.0 * index.sin(), y)
}

/// V-Slice `MathUtil.smoothLerpPrecision` with its default precision of 1/100: `duration_s`
/// is the time to cover 99% of the distance.
pub(crate) fn smooth_lerp_precision(base: f32, target: f32, dt_s: f32, duration_s: f32) -> f32 {
    if dt_s <= 0.0 || duration_s <= 0.0 {
        return if duration_s <= 0.0 { target } else { base };
    }
    target + (base - target) * 0.01_f32.powf(dt_s / duration_s)
}

/// Maps a digit character `'0'..='9'` to a Sparrow atlas frame index inside `digital-numbers`.
fn build_digit_frame_map(sheet: &SparrowSheet) -> HashMap<char, Vec<usize>> {
    let names = [
        ('0', "ZERO DIGITAL"),
        ('1', "ONE DIGITAL"),
        ('2', "TWO DIGITAL"),
        ('3', "THREE DIGITAL"),
        ('4', "FOUR DIGITAL"),
        ('5', "FIVE DIGITAL"),
        ('6', "SIX DIGITAL"),
        ('7', "SEVEN DIGITAL"),
        ('8', "EIGHT DIGITAL"),
        ('9', "NINE DIGITAL"),
    ];
    names
        .into_iter()
        .map(|(ch, prefix)| (ch, frames_of(sheet, prefix)))
        .collect()
}

/// Maps `'0'..='9'` to Sparrow frames inside `numbers-small` / `numbers-big`.
fn build_capsule_digit_map(sheet: &SparrowSheet) -> HashMap<char, usize> {
    let names = [
        ('0', "ZERO"),
        ('1', "ONE"),
        ('2', "TWO"),
        ('3', "THREE"),
        ('4', "FOUR"),
        ('5', "FIVE"),
        ('6', "SIX"),
        ('7', "SEVEN"),
        ('8', "EIGHT"),
        ('9', "NINE"),
    ];
    let mut map = HashMap::new();
    for (ch, prefix) in names {
        if let Some(frame) = sheet
            .atlas
            .frames
            .iter()
            .find(|f| f.name.to_ascii_uppercase().starts_with(prefix))
            && let Some(&idx) = sheet.indices.get(&frame.name)
        {
            map.insert(ch, idx);
        }
    }
    map
}

fn rank_slam_sound(rank: ClearRank) -> &'static str {
    match rank {
        ClearRank::Marvelous | ClearRank::Perfect => "ui/freeplay/ranks/slam/perfect.ogg",
        ClearRank::Excellent => "ui/freeplay/ranks/slam/excellent.ogg",
        ClearRank::Great => "ui/freeplay/ranks/slam/great.ogg",
        ClearRank::Good => "ui/freeplay/ranks/slam/good.ogg",
        ClearRank::Loss => "ui/freeplay/ranks/slam/loss.ogg",
    }
}

/// Left edge of the clear percentage: V-Slice shifts it by its digit count so that the last
/// digit always ends next to the box's `%`.
pub(crate) fn completion_text_x(text: &str) -> f32 {
    let offset = match text.len() {
        3 => 10.0,
        1 => -24.0,
        _ => 0.0,
    };
    SCREEN_WIDTH - 95.0 - offset
}

/// One step of the shown clear percentage towards `target`; it lands on the target when close,
/// so the floored text reaches it.
pub(crate) fn step_completion(current: f32, target: f32, t: f32) -> f32 {
    let next = current + (target - current) * t;
    if (next - target).abs() < 1.0 {
        target
    } else {
        next
    }
}

fn spawn_completion_text(
    commands: &mut Commands,
    assets: &mut VSliceAssets,
    percent_str: &str,
) -> Option<Entity> {
    let font_data = assets.font_cache.get_or_load(
        AtlasFont::FreeplayClear,
        Some(&assets.mods),
        &assets.asset_server,
        &mut assets.layouts,
    )?;
    let ent = spawn_alphabet_text(
        commands,
        AtlasFont::FreeplayClear,
        font_data,
        percent_str,
        flx(completion_text_x(percent_str), 87.0, Z_HUD_TEXT + 1.0),
        1.0,
        1.0,
        None,
    );
    commands.entity(ent).insert((
        VSliceEntity,
        VSliceCompletionText,
        VSliceMover::new(MoverGroup::Completion),
    ));
    Some(ent)
}

/// `PixelatedIcon` position in the capsule.
const ICON_POS: [f32; 2] = [160.0, 35.0];

/// `PixelatedIcon`'s scale origin: V-Slice hard-codes it for two wide icons. Keyed by the icon
/// drawn (`rel`), which a character variant shares with its base.
pub(crate) fn pixel_icon_origin_x(rel: &str) -> f32 {
    match rel.rsplit('/').next().unwrap_or(rel) {
        "parents-christmas" => 140.0,
        "sserafim-kazuha" => 195.0,
        _ => 100.0,
    }
}

/// A Sparrow sheet of the capsules, loaded once per opening; `pixel` keeps it unfiltered.
/// `load` replaces how the sheet's texture is loaded.
fn capsule_sheet_of(
    cache: &mut HashMap<String, Option<Arc<SparrowSheet>>>,
    assets: &mut VSliceAssets,
    rel: &str,
    load: Option<TextureLoad>,
) -> Option<Arc<SparrowSheet>> {
    if let Some(sheet) = cache.get(rel) {
        return sheet.clone();
    }
    let mut sheet =
        SparrowSheet::load(&assets.mods, &assets.asset_server, &mut assets.layouts, rel);
    if let Some(load) = load
        && let Some(sheet) = sheet.as_mut()
        && let Some(path) = assets.mods.resolve_file(&format!("{rel}.png"))
    {
        sheet.texture = load_texture(
            &assets.asset_server,
            assets.mods.to_asset_server_path(&path),
            load,
        );
    }
    let sheet = sheet.map(Arc::new);
    cache.insert(rel.to_string(), sheet.clone());
    sheet
}

fn load_font(assets: &VSliceAssets, rel: &str) -> Handle<Font> {
    let path = assets
        .mods
        .resolve_asset_server_path(rel)
        .unwrap_or_else(|| rel.to_string());
    assets.asset_server.load(path)
}

/// Spawns the `LetterSort` strip centred on `sort`.
fn spawn_letter_strip(
    commands: &mut Commands,
    assets: &VSliceAssets,
    sort: LetterSort,
    font_5by7: &Handle<Font>,
) {
    // `LetterSort(400, 75)`: arrows at (-20, 15) and (380, 15), five categories 80 px apart
    // (the selected one in the middle, the others at 0.8 scale and darkened by distance) and
    // separators at (i * 80 + 60, 20).
    const SORT_POS: [f32; 2] = [400.0, 75.0];
    if assets.mods.resolve_file(MINI_ARROW_PATH).is_some() {
        let arrow_tex = load_menu_image(&assets.mods, &assets.asset_server, MINI_ARROW_PATH);
        for (dx, flip_x) in [(-20.0, true), (380.0, false)] {
            commands.spawn((
                Sprite {
                    image: arrow_tex.clone(),
                    flip_x,
                    ..default()
                },
                Anchor::TOP_LEFT,
                Transform::from_translation(flx(SORT_POS[0] + dx, SORT_POS[1] + 15.0, Z_LETTERS)),
                VSliceEntity,
                VSliceMover::new(MoverGroup::LetterSort),
                VSliceLetterStrip,
            ));
        }
    }
    let sep_tex = assets
        .mods
        .resolve_file(SEPARATOR_PATH)
        .map(|_| load_menu_image(&assets.mods, &assets.asset_server, SEPARATOR_PATH));
    // `FreeplayLetter`s draw the `sorted-letters` atlas symbol of their category.
    let letter_icons = read_letter_icons(&assets.mods);
    let letter_tex = (!letter_icons.is_empty())
        .then(|| load_menu_image(&assets.mods, &assets.asset_server, SORTED_LETTERS_PNG));
    for offset in -2..=2isize {
        let i = (offset + 2) as f32;
        let darkness = (offset.unsigned_abs() as f32 / 6.0).max(0.01);
        let shade = 1.0 - darkness;
        let category = sort.step(offset);
        let center = flx(
            SORT_POS[0] + 30.0 + i * 80.0,
            SORT_POS[1] + 30.0,
            Z_LETTERS + 0.2,
        );
        let scale = if offset == 0 { 1.0 } else { 0.8 };
        match (&letter_tex, letter_icons.get(category.atlas_symbol())) {
            (Some(tex), Some(icon)) => {
                let scale = scale * icon.scale;
                let mut letter = commands.spawn((
                    Sprite {
                        image: tex.clone(),
                        rect: Some(icon.rect),
                        color: Color::srgb(shade, shade, shade),
                        ..default()
                    },
                    Anchor::CENTER,
                    // A rotated bitmap is stored turned clockwise; Animate draws it upright.
                    Transform::from_translation(center)
                        .with_scale(Vec3::new(scale, scale, 1.0))
                        .with_rotation(if icon.rotated {
                            Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)
                        } else {
                            Quat::IDENTITY
                        }),
                    VSliceEntity,
                    VSliceMover::new(MoverGroup::LetterSort),
                    VSliceLetterStrip,
                ));
                // Only the selected letter plays its `move` loop; the others hold frame 0.
                if offset == 0 {
                    letter.insert(VSliceLetterBounce {
                        base: center,
                        bounce_y: icon.bounce_y.clone(),
                        elapsed_s: 0.0,
                    });
                }
                letter
            }
            _ => commands.spawn((
                vcr_text(
                    font_5by7,
                    category.label(),
                    30.0 * scale,
                    Color::srgb(shade, shade, shade),
                    Anchor::CENTER,
                    Justify::Center,
                    center,
                ),
                VSliceEntity,
                VSliceMover::new(MoverGroup::LetterSort),
                VSliceLetterStrip,
            )),
        };
        if offset < 2
            && let Some(tex) = &sep_tex
        {
            commands.spawn((
                Sprite {
                    image: tex.clone(),
                    color: Color::srgb(shade, shade, shade),
                    ..default()
                },
                Anchor::TOP_LEFT,
                Transform::from_translation(flx(
                    SORT_POS[0] + i * 80.0 + 60.0,
                    SORT_POS[1] + 20.0,
                    Z_LETTERS,
                )),
                VSliceEntity,
                VSliceMover::new(MoverGroup::LetterSort),
                VSliceLetterStrip,
            ));
        }
    }
}

/// The OST name in the header: a script's, the album's own (`albumOSTName`), or V-Slice's
/// default for Random and the base game's albums. A song without an album, or with a mod album
/// that does not name its OST, is not from the official one: its header stays empty.
pub(crate) fn ost_name<'a>(
    script: Option<&'a str>,
    album: Option<&'a AlbumData>,
    official: bool,
) -> &'a str {
    script
        .or_else(|| album?.album_ost_name.as_deref())
        .unwrap_or(if official { "OFFICIAL OST" } else { "" })
}

fn model_ost_name<'a>(look: Option<&'a MenuScriptLook>, model: &'a FreeplayModel) -> &'a str {
    ost_name(
        look.and_then(|l| l.freeplay_text("ost")),
        model.album.as_ref(),
        model.album_official,
    )
}

/// Spawns the art and title of `model`'s album (none for Random and songs without one).
fn spawn_album(commands: &mut Commands, assets: &mut VSliceAssets, model: &FreeplayModel) {
    if let Some(album) = &model.album {
        let art_path = format!("{}.png", album.album_art_asset.trim_end_matches(".png"));
        if assets.mods.resolve_file(&art_path).is_some() {
            let art_tex = load_menu_image(&assets.mods, &assets.asset_server, &art_path);
            commands.spawn((
                // The art fills the atlas's placeholder whatever its own size.
                Sprite {
                    custom_size: Some(Vec2::splat(ALBUM_ART_SIZE)),
                    ..Sprite::from_image(art_tex)
                },
                Anchor::CENTER,
                // `animate_vslice_album` poses it; the centre was measured on the original.
                Transform::from_translation(flx(ALBUM_CENTER[0], ALBUM_CENTER[1], Z_ALBUM)),
                VSliceEntity,
                VSliceMover::new(MoverGroup::AlbumArt),
                VSliceAlbumArt,
            ));
        }
        let title_rel = album.album_title_asset.trim_end_matches(".png");
        if let Some(title_sheet) = SparrowSheet::load(
            &assets.mods,
            &assets.asset_server,
            &mut assets.layouts,
            title_rel,
        ) {
            // `AlbumRoll.buildAlbumTitle`: (FlxG.width - 355, 500) plus the album's offsets,
            // playing `idle0`.
            let idle = frames_of(&title_sheet, "idle");
            let switch = frames_of(&title_sheet, "switch");
            let pos = [
                SCREEN_WIDTH - 355.0 + album.album_title_offsets[0],
                500.0 + album.album_title_offsets[1],
            ];
            commands.spawn((
                title_sheet.sprite(),
                Anchor::CENTER,
                // `animate_vslice_album` places the frame it shows.
                Transform::from_xyz(0.0, 0.0, Z_ALBUM + 1.0),
                VSliceEntity,
                VSliceMover::new(MoverGroup::AlbumDetails),
                VSliceAlbumTitle {
                    pos,
                    geom: FrameGeom::of(&title_sheet),
                    switch,
                    idle,
                },
            ));
        }
    }
}

/// Spawns the camera and texts that draw every capsule title offscreen, and the glow of the
/// selected one; returns the texture.
fn spawn_title_sheet(
    commands: &mut Commands,
    view: &mut VSliceFreeplayView,
    assets: &mut VSliceAssets,
    titles: &[String],
    font: &Handle<Font>,
    glow_color: Color,
) -> Handle<Image> {
    let sheet = TitleSheet::new(titles.iter().map(String::as_str));
    let size = sheet.size();
    let texture = assets.images.add(Image::new_target_texture(
        size.x,
        size.y,
        TextureFormat::Rgba8UnormSrgb,
        None,
    ));
    let layer = RenderLayers::layer(TITLE_RT_LAYER);
    commands.spawn((
        Camera2d,
        Camera {
            order: -5,
            // Transparent white: blending white text over it keeps straight alpha.
            clear_color: ClearColorConfig::Custom(Color::WHITE.with_alpha(0.0)),
            ..default()
        },
        RenderTarget::from(texture.clone()),
        Msaa::Off,
        Tonemapping::None,
        layer.clone(),
        VSliceEntity,
        VSliceTitleSheetPart,
    ));
    for (slot, title) in titles.iter().enumerate() {
        let Some(pos) = sheet.title_pos(slot) else {
            break;
        };
        commands.spawn((
            vcr_text(
                font,
                title.as_str(),
                CAPSULE_TITLE_SIZE,
                Color::WHITE,
                Anchor::TOP_LEFT,
                Justify::Left,
                Vec3::new(
                    pos.x - size.x as f32 * 0.5,
                    size.y as f32 * 0.5 - pos.y,
                    0.0,
                ),
            ),
            layer.clone(),
            VSliceEntity,
            VSliceTitleSheetPart,
        ));
    }
    commands.spawn((
        Sprite {
            image: texture.clone(),
            color: glow_color.with_alpha(0.95),
            rect: Some(Rect::default()),
            ..default()
        },
        Anchor::TOP_LEFT,
        Transform::from_xyz(0.0, 0.0, Z_CAPSULE_TEXT - 0.1),
        MenuSpriteFx::blend(FunkinBlendMode::Add).with(SpriteFilter::GaussianBlur { amount: 0.5 }),
        Visibility::Hidden,
        VSliceEntity,
        VSliceTitleSheetPart,
        VSliceCapsuleGlowSprite,
    ));
    view.title_sheet = sheet;
    texture
}

/// Spawns the capsules of `model.list` under the Random one, jumping in from the right edge
/// (unless the intro is skipped), and their title sheet.
fn spawn_capsules(
    commands: &mut Commands,
    menu: &MainMenuState,
    model: &FreeplayModel,
    look: Option<&MenuScriptLook>,
    view: &mut VSliceFreeplayView,
    assets: &mut VSliceAssets,
    ranked_song: Option<&(String, ClearRank)>,
) {
    let now_s = view.transition.open_s;
    view.capsule_jump_start_s = (!view.transition.skip_intro).then_some(now_s);
    view.selected_since_s = now_s;
    let diff = menu.freeplay_diff();
    let style = model.style.as_ref();
    let text_color = style
        .and_then(|s| s.capsule_text_colors.first())
        .map_or(Color::srgb(0.0, 0.8, 1.0), |h| {
            parse_hex_color(h, Color::srgb(0.0, 0.8, 1.0))
        });
    let glow_color = style
        .and_then(|s| s.capsule_text_colors.get(1))
        .map_or(text_color, |h| parse_hex_color(h, text_color));
    let font_5by7 = load_font(assets, FONT_5BY7_PATH);
    let font_week = load_font(assets, FONT_WEEK_PATH);

    // Capsules: Random at slot 0, followed by filtered visible songs.
    let capsule_rel = style
        .map(|s| s.capsule_asset.as_str())
        .unwrap_or("ui/freeplay/interface/freeplay-capsule/capsule/capsule-bf");
    // The capsule's faint cyan glow touches its dark, opaque edge.
    let capsule_load = TextureLoad {
        soften_halo: true,
        keep_uncompressed: true,
        ..TextureLoad::atlas(false)
    };
    let capsule_sheet = capsule_sheet_of(
        &mut view.capsule_sheets,
        assets,
        capsule_rel,
        Some(capsule_load),
    );
    view.capsule_sel_frames.clear();
    view.capsule_unsel_frames.clear();
    if let Some(sheet) = &capsule_sheet {
        let mut sel: Vec<(&str, usize)> = Vec::new();
        let mut unsel: Vec<(&str, usize)> = Vec::new();
        for f in &sheet.atlas.frames {
            if let Some(&idx) = sheet.indices.get(&f.name) {
                if f.name.contains("NOT SELECTED") {
                    unsel.push((f.name.as_str(), idx));
                } else {
                    sel.push((f.name.as_str(), idx));
                }
            }
        }
        sel.sort_by_key(|(name, _)| *name);
        unsel.sort_by_key(|(name, _)| *name);
        view.capsule_sel_frames = sel.into_iter().map(|(_, i)| i).collect();
        view.capsule_unsel_frames = unsel.into_iter().map(|(_, i)| i).collect();
    }

    let fav_sheet = capsule_sheet_of(&mut view.capsule_sheets, assets, FAVORITE_SHEET, None);
    let rank_sheet = capsule_sheet_of(&mut view.capsule_sheets, assets, RANK_BADGE_SHEET, None);
    let small_num_sheet =
        capsule_sheet_of(&mut view.capsule_sheets, assets, SMALL_NUMBERS_SHEET, None);
    let small_digit_map = small_num_sheet
        .as_deref()
        .map(build_capsule_digit_map)
        .unwrap_or_default();
    let big_num_sheet = capsule_sheet_of(&mut view.capsule_sheets, assets, BIG_NUMBERS_SHEET, None);
    view.big_digit_frames = big_num_sheet
        .as_deref()
        .map(build_capsule_digit_map)
        .unwrap_or_default();

    let bpm_tex = assets
        .mods
        .resolve_file(BPM_ICON_PATH)
        .map(|_| load_menu_image(&assets.mods, &assets.asset_server, BPM_ICON_PATH));
    let diff_lbl_tex = assets
        .mods
        .resolve_file(DIFF_LABEL_PATH)
        .map(|_| load_menu_image(&assets.mods, &assets.asset_server, DIFF_LABEL_PATH));

    let mut slots: Vec<(usize, Option<usize>)> = Vec::with_capacity(model.list.len() + 1);
    slots.push((0, None));
    for (i, &song_idx) in model.list.iter().enumerate() {
        slots.push((i + 1, Some(song_idx)));
    }

    view.slot_songs.clear();

    // `SongMenuItem` geometry: children sit at fixed offsets from the group's top-left and are
    // not scaled with the capsule.
    let selected_slot = model.selected_slot(menu.song_idx);
    view.selected_slot = selected_slot;
    let capsule_geom = capsule_sheet.as_deref().map(FrameGeom::of);
    let capsule_origin = capsule_sheet
        .as_deref()
        .map_or([306.0, 66.0], |s| [s.canvas[0] * 0.5, s.canvas[1] * 0.5]);
    let small_geom = small_num_sheet.as_deref().map(FrameGeom::of);
    let big_geom = big_num_sheet.as_deref().map(FrameGeom::of);
    let fav_geom = fav_sheet.as_deref().map(FrameGeom::of);
    let fav_frames = fav_sheet
        .as_deref()
        .map(|s| frames_of(s, "favorite heart"))
        .unwrap_or_default();
    let rank_geom = rank_sheet.as_deref().map(FrameGeom::of);
    view.rank_badges = rank_sheet
        .as_deref()
        .zip(rank_geom.clone())
        .map(|(sheet, geom)| RankBadgeFrames {
            geom,
            canvas: sheet.canvas,
            frames: ClearRank::ALL
                .iter()
                .map(|&r| (r, frames_of(sheet, rank_badge_prefix(r))))
                .collect(),
        });
    let bpm_size = png_size(&assets.mods, BPM_ICON_PATH).unwrap_or(Vec2::ZERO);
    let diff_lbl_size = png_size(&assets.mods, DIFF_LABEL_PATH).unwrap_or(Vec2::ZERO);
    // `setGraphicSize(width * 0.9)` without `updateHitbox`: scaled around the image centre.
    let label_center = |pos: [f32; 2], size: Vec2| {
        flx_frame_center(
            pos,
            [size.x * 0.5, size.y * 0.5],
            [0.9, 0.9],
            [0.0, 0.0],
            [size.x, size.y],
            1.0,
        )
    };

    let titles: Vec<String> = slots
        .iter()
        .map(|(_, song)| match song {
            None => "Random".to_string(),
            Some(idx) => menu.songs.get(*idx).map_or_else(String::new, |s| {
                let slot_key = format!("capsule:{}", s.id);
                look.and_then(|l| l.freeplay_text(&slot_key))
                    .unwrap_or(&s.name)
                    .to_string()
            }),
        })
        .collect();
    let title_texture = spawn_title_sheet(commands, view, assets, &titles, &font_5by7, glow_color);

    for ((slot, song_opt), title_str) in slots.into_iter().zip(titles) {
        let (x, y) = capsule_target_pos(slot, selected_slot);
        // `initPosition(FlxG.width, 0)` and `y = intendedY + 10` before `initJumpIn`.
        let (x, y) = if view.capsule_jump_start_s.is_some() {
            (SCREEN_WIDTH, y + 10.0)
        } else {
            (x, y)
        };
        let root = commands
            .spawn((
                Transform::from_translation(flx(x, y, Z_CAPSULE)),
                Visibility::Visible,
                VSliceEntity,
                VSliceCapsule {
                    slot,
                    pos: Vec2::new(x, y),
                },
            ))
            .id();

        if let (Some(sheet), Some(geom)) = (&capsule_sheet, &capsule_geom) {
            let init_idx = view.capsule_unsel_frames.first().copied().unwrap_or(0);
            let cap_sprite = commands
                .spawn((
                    Sprite::from_atlas_image(
                        sheet.texture.clone(),
                        TextureAtlas {
                            layout: sheet.layout.clone(),
                            index: init_idx,
                        },
                    ),
                    Anchor::CENTER,
                    Transform::from_translation(geom.center(
                        init_idx,
                        [0.0, 0.0],
                        capsule_origin,
                        [CAPSULE_SCALE; 2],
                        0.0,
                    ))
                    .with_scale(Vec3::new(CAPSULE_SCALE, CAPSULE_SCALE, 1.0)),
                    VSliceCapsuleBg {
                        slot,
                        geom: geom.clone(),
                        origin: capsule_origin,
                    },
                ))
                .id();
            commands.entity(root).add_child(cap_sprite);
        }

        let song = song_opt.and_then(|idx| menu.songs.get(idx));
        let chart = song.and_then(|song| {
            model
                .chart_for(&song.charts, diff)
                .or_else(|| song.charts.first())
        });
        // The song of a new rank shows it even before the save has it.
        let rank = song.and_then(|song| {
            let key = chart.map_or_else(
                || score_key(diff, &song.variation),
                |c| score_key(&c.difficulty, &c.variation),
            );
            ranked_song
                .filter(|(id, _)| *id == song.id)
                .map(|(_, rank)| *rank)
                .or_else(|| {
                    assets
                        .save
                        .as_deref()
                        .and_then(|s| s.song_score(&song.id, &key))
                        .map(|rec| rec.rank())
                })
        });

        let text_ent = commands
            .spawn((
                vcr_text(
                    &font_5by7,
                    title_str,
                    CAPSULE_TITLE_SIZE,
                    Color::WHITE,
                    Anchor::TOP_LEFT,
                    Justify::Left,
                    Vec3::new(
                        CAPSULE_TITLE_POS[0],
                        -CAPSULE_TITLE_POS[1],
                        Z_CAPSULE_TEXT - Z_CAPSULE,
                    ),
                ),
                VSliceCapsuleTitle {
                    slot,
                    song_id: song.map(|s| s.id.clone()),
                    has_rank: rank.is_some(),
                },
            ))
            .id();
        commands.entity(root).add_child(text_ent);
        let clip_ent = commands
            .spawn((
                Sprite {
                    image: title_texture.clone(),
                    rect: Some(Rect::default()),
                    ..default()
                },
                Anchor::TOP_LEFT,
                Transform::from_xyz(
                    CAPSULE_TITLE_POS[0],
                    -CAPSULE_TITLE_POS[1],
                    Z_CAPSULE_TEXT - Z_CAPSULE,
                ),
                Visibility::Hidden,
                VSliceCapsuleTitleClip { slot },
            ))
            .id();
        commands.entity(root).add_child(clip_ent);
        let halo_ent = commands
            .spawn((
                Sprite {
                    image: title_texture.clone(),
                    rect: Some(Rect::default()),
                    ..default()
                },
                Anchor::TOP_LEFT,
                Transform::from_xyz(0.0, 0.0, Z_CAPSULE_TEXT - Z_CAPSULE - 0.05),
                Visibility::Hidden,
                MenuSpriteFx::blend(FunkinBlendMode::Add).with(SpriteFilter::GaussianBlur {
                    amount: TITLE_HALO_BLUR,
                }),
                VSliceCapsuleTitleHalo {
                    slot,
                    color: glow_color,
                },
            ))
            .id();
        commands.entity(root).add_child(halo_ent);

        if let Some(song) = song {
            view.slot_songs.insert(slot, song.id.clone());

            // `weekText` (291, 88): the week the song belongs to, scale 0.9.
            if !song.week_label.text.is_empty() {
                let offsets = song.week_label.offsets;
                let week_ent = commands
                    .spawn((
                        vcr_text(
                            &font_week,
                            song.week_label.text.clone(),
                            20.0,
                            Color::srgb_u8(0x21, 0x24, 0x2E),
                            Anchor::CENTER,
                            Justify::Left,
                            Vec3::new(0.0, 0.0, 1.2),
                        ),
                        VSliceCapsuleWeek {
                            pos: [293.0 - offsets[0], 90.0 - offsets[1]],
                        },
                    ))
                    .id();
                commands.entity(root).add_child(week_ent);
            }

            // `PixelatedIcon(160, 35)`: scale 2 around origin x 100.
            let opp = chart.map_or("dad", |c| c.opponent.as_str());
            let icon_rel = pixel_icon_path(opp, |p| assets.mods.resolve_file(p).is_some());
            let icon_sheet = icon_rel.as_deref().and_then(|rel| {
                if !view.capsule_sheets.contains_key(rel)
                    && assets.mods.resolve_file(&format!("{rel}.xml")).is_none()
                {
                    // V-Slice draws an icon without animation data as a still image.
                    let still = SparrowSheet::load_static(
                        &assets.mods,
                        &assets.asset_server,
                        &mut assets.layouts,
                        rel,
                    );
                    if let Some(mut sheet) = still {
                        if let Some(path) = assets.mods.resolve_file(&format!("{rel}.png")) {
                            sheet.texture = load_texture(
                                &assets.asset_server,
                                assets.mods.to_asset_server_path(&path),
                                TextureLoad::atlas(true),
                            );
                        }
                        view.capsule_sheets
                            .insert(rel.to_string(), Some(Arc::new(sheet)));
                    }
                }
                capsule_sheet_of(
                    &mut view.capsule_sheets,
                    assets,
                    rel,
                    Some(TextureLoad::atlas(true)),
                )
            });
            if let (Some(sheet), Some(rel)) = (icon_sheet.as_deref(), icon_rel.as_deref()) {
                let origin = [pixel_icon_origin_x(rel), sheet.canvas[1] * 0.5];
                let geom = FrameGeom::of(sheet);
                let icon = VSliceCapsuleIcon {
                    slot,
                    idle: frames_of(sheet, "idle"),
                    confirm: frames_of(sheet, "confirm"),
                    hold: frames_of(sheet, "confirm-hold"),
                    origin,
                    geom,
                };
                let idx = icon.frame(0.0, None).unwrap_or(0);
                let mut sprite = sheet.sprite();
                if let Some(atlas) = sprite.texture_atlas.as_mut() {
                    atlas.index = idx;
                }
                let icon_ent = commands
                    .spawn((
                        sprite,
                        Anchor::CENTER,
                        Transform::from_translation(icon.geom.center(
                            idx,
                            ICON_POS,
                            origin,
                            [2.0, 2.0],
                            1.2,
                        ))
                        .with_scale(Vec3::new(2.0, 2.0, 1.0)),
                        icon,
                    ))
                    .id();
                commands.entity(root).add_child(icon_ent);
            }

            // BPM label + small BPM digits.
            if let Some(tex) = &bpm_tex {
                let bpm_ent = commands
                    .spawn((
                        Sprite::from_image(tex.clone()),
                        Anchor::CENTER,
                        Transform::from_translation(label_center([144.0, 87.0], bpm_size))
                            .with_scale(Vec3::new(0.9, 0.9, 1.0)),
                    ))
                    .id();
                commands.entity(root).add_child(bpm_ent);
            }
            if let (Some(sheet), Some(geom)) = (&small_num_sheet, &small_geom) {
                let bpm_val = chart.map_or(100, |c| c.bpm.round().clamp(0.0, 999.0) as u32);
                for (digit, digit_x) in capsule_bpm_digits(bpm_val) {
                    let Some(&idx) =
                        char::from_digit(digit, 10).and_then(|c| small_digit_map.get(&c))
                    else {
                        continue;
                    };
                    let digit_ent = commands
                        .spawn((
                            Sprite::from_atlas_image(
                                sheet.texture.clone(),
                                TextureAtlas {
                                    layout: sheet.layout.clone(),
                                    index: idx,
                                },
                            ),
                            Anchor::CENTER,
                            Transform::from_translation(geom.center(
                                idx,
                                [digit_x, 88.5],
                                [0.0, 0.0],
                                [0.9, 0.9],
                                1.0,
                            ))
                            .with_scale(Vec3::new(0.9, 0.9, 1.0)),
                        ))
                        .id();
                    commands.entity(root).add_child(digit_ent);
                }
            }

            // Difficulty label + big rating digits.
            if let Some(tex) = &diff_lbl_tex {
                let lbl_ent = commands
                    .spawn((
                        Sprite::from_image(tex.clone()),
                        Anchor::CENTER,
                        Transform::from_translation(label_center([414.0, 87.0], diff_lbl_size))
                            .with_scale(Vec3::new(0.9, 0.9, 1.0)),
                    ))
                    .id();
                commands.entity(root).add_child(lbl_ent);
            }
            if let (Some(sheet), Some(geom)) = (&big_num_sheet, &big_geom) {
                let rating = model.song_rating(song, diff).unwrap_or(0).clamp(0, 99) as u32;
                for place in 0..2 {
                    let digit = capsule_rating_digit(rating, place);
                    let idx = char::from_digit(digit, 10)
                        .and_then(|c| view.big_digit_frames.get(&c).copied())
                        .unwrap_or(0);
                    let r_ent = commands
                        .spawn((
                            Sprite::from_atlas_image(
                                sheet.texture.clone(),
                                TextureAtlas {
                                    layout: sheet.layout.clone(),
                                    index: idx,
                                },
                            ),
                            Anchor::CENTER,
                            Transform::from_translation(rating_digit_center(
                                geom, idx, place, digit,
                            ))
                            .with_scale(Vec3::new(0.9, 0.9, 1.0)),
                            VSliceCapsuleRatingDigit {
                                slot,
                                place,
                                geom: geom.clone(),
                            },
                        ))
                        .id();
                    commands.entity(root).add_child(r_ent);
                }
            }

            // `favIconBlurred` and `favIcon`, `setGraphicSize(50, 50)`, ADD: at x 405, or 370
            // to leave room for the rank badge. `animate_vslice_capsules` places their frame.
            if let (Some(sheet), Some(geom)) = (&fav_sheet, &fav_geom) {
                for blurred in [true, false] {
                    let fav_ent = commands
                        .spawn((
                            sheet.sprite(),
                            Anchor::CENTER,
                            Transform::default(),
                            Visibility::Hidden,
                            MenuSpriteFx::blend(FunkinBlendMode::Add),
                            VSliceCapsuleFav {
                                slot,
                                song_id: song.id.clone(),
                                blurred,
                                pos: [if rank.is_some() { 370.0 } else { 405.0 }, 40.0],
                                canvas: sheet.canvas,
                                geom: geom.clone(),
                                frames: fav_frames.clone(),
                            },
                        ))
                        .id();
                    commands.entity(root).add_child(fav_ent);
                }
            }
            // `FreeplayRank(420, 41)`, scale 0.9, ADD, resting on its last frame.
            if let (Some(sheet), Some(geom)) = (&rank_sheet, &rank_geom)
                && let Some(rank) = rank
                && let Some(idx) = last_frame_of(sheet, rank_badge_prefix(rank))
            {
                let dy = if matches!(rank, ClearRank::Good | ClearRank::Great) {
                    8.0
                } else {
                    0.0
                };
                // `ranking` and `blurredRanking`: the same badge twice (ADD), the second
                // blurred into a glow.
                for (fx, z) in [
                    (
                        MenuSpriteFx::blend(FunkinBlendMode::Add)
                            .with(SpriteFilter::GaussianBlur { amount: 1.0 }),
                        1.2,
                    ),
                    (MenuSpriteFx::blend(FunkinBlendMode::Add), 1.25),
                ] {
                    let badge = commands
                        .spawn((
                            Sprite::from_atlas_image(
                                sheet.texture.clone(),
                                TextureAtlas {
                                    layout: sheet.layout.clone(),
                                    index: idx,
                                },
                            ),
                            Anchor::CENTER,
                            Transform::from_translation(geom.center(
                                idx,
                                [420.0, 41.0 + dy],
                                [0.0, 0.0],
                                [0.9, 0.9],
                                z,
                            ))
                            .with_scale(Vec3::new(0.9, 0.9, 1.0)),
                            fx,
                            VSliceCapsuleRank { slot, z },
                        ))
                        .id();
                    commands.entity(root).add_child(badge);
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn spawn_vslice_screen(
    commands: &mut Commands,
    menu: &MainMenuState,
    model: &mut FreeplayModel,
    look: Option<&MenuScriptLook>,
    view: &mut VSliceFreeplayView,
    assets: &mut VSliceAssets,
) {
    model.start_background_ratings(&assets.mods, &menu.songs);
    // A script changing the look rebuilds the open screen: no intro, the DJ keeps going.
    let reopening = view.open;
    if !reopening {
        // A new rank plays the normal intro under a black screen (`rankCamera.fade`), then
        // `rankAnimStart` when the DJ intro ends (see `rank_anim`).
        view.transition = FreeplayTransition::default();
        if std::mem::take(&mut model.from_char_select) {
            view.transition.skip_intro = true;
            view.transition.intro_done_s = Some(0.0);
            view.transition.from_char_select_s = Some(0.0);
            view.char_select_wait_frames = 0;
            view.char_select_wait_s = 0.0;
        }
        view.rank = None;
        view.album_switch_s = None;
    }

    let style = model.style.clone();
    let style = style.as_ref();
    let bg_path = look
        .and_then(|l| l.freeplay_bg.as_deref())
        .filter(|p| !p.is_empty() && assets.mods.resolve_file(p).is_some())
        .map(ToString::to_string)
        .or_else(|| {
            style
                .map(|s| format!("{}.png", s.bg_asset.trim_end_matches(".png")))
                .filter(|p| assets.mods.resolve_file(p).is_some())
        })
        .unwrap_or_else(|| DEFAULT_BG_PATH.to_string());
    let vcr = vcr_font(&assets.mods, &assets.asset_server);
    let font_5by7: Handle<Font> = {
        let srv = assets
            .mods
            .resolve_asset_server_path(FONT_5BY7_PATH)
            .unwrap_or_else(|| FONT_5BY7_PATH.to_string());
        assets.asset_server.load(srv)
    };

    // Backing card (`back.png`, unscaled): BF's `backcard-bf` turns it `#FFD863` once the DJ
    // intro ends, and Pico's `#98A2F3`; a script may pick another colour.
    let pico_card = super::pico_card::is_used_by(&model.character_id);
    let default_card = if pico_card {
        super::pico_card::CARD_COLOR
    } else {
        Color::srgb_u8(0xFF, 0xD8, 0x63)
    };
    let card_color = look
        .and_then(|l| l.freeplay_backing_color.as_deref())
        .map_or(default_card, |hex| parse_hex_color(hex, default_card));
    let back_size = png_size(&assets.mods, BACKING_CARD_PATH);
    let back_tex = back_size
        .is_some()
        .then(|| load_menu_image(&assets.mods, &assets.asset_server, BACKING_CARD_PATH));
    if let Some(back_tex) = &back_tex {
        commands.spawn((
            Sprite {
                image: back_tex.clone(),
                color: card_color,
                ..default()
            },
            Anchor::TOP_LEFT,
            Transform::from_translation(flx(0.0, 0.0, Z_BACKING)),
            VSliceEntity,
            VSliceMover::new(MoverGroup::Card),
        ));
    } else {
        commands.spawn((
            rect_tl(
                0.0,
                0.0,
                BACKING_CARD_W,
                SCREEN_HEIGHT,
                Z_BACKING,
                card_color,
            ),
            VSliceEntity,
            VSliceMover::new(MoverGroup::Card),
        ));
    }

    // `orangeBackShit` (84, 440): a 75 px band alpha-masked by the card's top rows, plus
    // `alsoOrangeLOL` (0, 440, 100 x 75).
    if !pico_card
        && look
            .and_then(|l| l.freeplay_backing_color.as_deref())
            .is_none()
    {
        let band_w = back_size.map_or(BACKING_CARD_W, |s| s.x);
        let band = Color::srgb_u8(0xFE, 0xDA, 0x00);
        match &back_tex {
            Some(tex) => commands.spawn((
                Sprite {
                    image: tex.clone(),
                    color: band,
                    rect: Some(Rect::new(0.0, 0.0, band_w, 75.0)),
                    ..default()
                },
                Anchor::TOP_LEFT,
                Transform::from_translation(flx(84.0, 440.0, Z_BACKING + 0.1)),
                VSliceEntity,
                VSliceMover::new(MoverGroup::CardBand),
            )),
            None => commands.spawn((
                rect_tl(84.0, 440.0, band_w, 75.0, Z_BACKING + 0.1, band),
                VSliceEntity,
                VSliceMover::new(MoverGroup::CardBand),
            )),
        };
        commands.spawn((
            rect_tl(
                0.0,
                440.0,
                100.0,
                75.0,
                Z_BACKING + 0.15,
                Color::srgb_u8(0xFF, 0xD4, 0x00),
            ),
            VSliceEntity,
            VSliceMover::new(MoverGroup::CardBand),
        ));
    }
    let dj_data = model
        .characters
        .get(&model.character_id)
        .and_then(|p| p.data.freeplay_dj.as_ref());
    let txt1 = dj_data
        .and_then(|d| d.text1.as_deref())
        .unwrap_or("BOYFRIEND");
    let txt2 = dj_data
        .and_then(|d| d.text2.as_deref())
        .unwrap_or("HOT BLOODED IN MORE WAYS THAN ONE");
    let txt3 = dj_data
        .and_then(|d| d.text3.as_deref())
        .unwrap_or("PROTECT YO NUTS");
    let font_5by7_bold: Handle<Font> = {
        let srv = assets
            .mods
            .resolve_asset_server_path(FONT_5BY7_BOLD_PATH)
            .unwrap_or_else(|| FONT_5BY7_BOLD_PATH.to_string());
        assets.asset_server.load(srv)
    };
    // `backcard-bf`'s `BGScrollingText`s: (text, y, size, bold, px per 60 fps frame, colour).
    let banner_specs: [(&str, f32, f32, bool, f32, Color); 6] = [
        (
            txt2,
            160.0,
            43.0,
            true,
            6.8,
            Color::srgb_u8(0xFF, 0xF3, 0x83),
        ),
        (
            txt1,
            220.0,
            60.0,
            false,
            -3.8,
            Color::srgb_u8(0xFF, 0x99, 0x63),
        ),
        (txt3, 285.0, 43.0, true, 3.5, Color::WHITE),
        (
            txt1,
            335.0,
            60.0,
            false,
            -3.8,
            Color::srgb_u8(0xFF, 0x99, 0x63),
        ),
        (
            txt2,
            397.0,
            43.0,
            true,
            6.8,
            Color::srgb_u8(0xFF, 0xF3, 0x83),
        ),
        (
            txt1,
            450.0,
            60.0,
            false,
            -3.8,
            Color::srgb_u8(0xFE, 0xA4, 0x00),
        ),
    ];
    if pico_card {
        super::pico_card::spawn(
            commands,
            &assets.mods,
            &assets.asset_server,
            &mut assets.layouts,
        );
    }
    for (msg, y, size, bold, speed, color) in banner_specs.into_iter().filter(|_| !pico_card) {
        let font = if bold { &font_5by7_bold } else { &font_5by7 };
        for copy in 0..SCROLL_BANNER_COPIES {
            commands.spawn((
                vcr_text(
                    font,
                    msg,
                    size,
                    color,
                    Anchor::TOP_LEFT,
                    Justify::Left,
                    flx(-SCREEN_WIDTH, y, Z_BACKING_TEXT),
                ),
                VSliceEntity,
                VSliceMover::new(MoverGroup::CardDecor),
                VSliceScrollBanner {
                    y,
                    speed_px_s: speed * 60.0,
                    copy,
                },
            ));
        }
    }

    // Beat glow pulsing over the backing card (`beat-glow.png`).
    if !pico_card && assets.mods.resolve_file(BEAT_GLOW_PATH).is_some() {
        let glow_tex = load_menu_image(&assets.mods, &assets.asset_server, BEAT_GLOW_PATH);
        commands.spawn((
            Sprite {
                image: glow_tex,
                color: Color::WHITE.with_alpha(0.0),
                ..default()
            },
            Anchor::CENTER_LEFT,
            Transform::from_translation(flx(-120.0, 480.0, Z_BACKING_GLOW)),
            VSliceEntity,
            VSliceMover::new(MoverGroup::CardDecor),
            VSliceBeatGlow,
        ));
    }

    // `backingImage`: x = card width * 0.74, `setGraphicSize(0, FlxG.height + 1)`, AngleMask
    // with its default `endPosition` x of 90 texture pixels.
    let bg_tex = load_menu_image(&assets.mods, &assets.asset_server, &bg_path);
    let bg_size =
        png_size(&assets.mods, &bg_path).unwrap_or(Vec2::new(SCREEN_WIDTH, SCREEN_HEIGHT));
    let bg_scale = (SCREEN_HEIGHT + 1.0) / bg_size.y.max(1.0);
    let bg_x = back_size.map_or(BACKING_CARD_W, |s| s.x) * 0.74;
    commands.spawn((
        Sprite::from_image(bg_tex),
        Anchor::TOP_LEFT,
        Transform::from_translation(flx(bg_x, 0.0, Z_BG)).with_scale(Vec3::splat(bg_scale)),
        MenuSpriteFx::default().with(SpriteFilter::AngleMask {
            end_x_px: 90.0,
            tint: [1.0, 1.0, 1.0],
        }),
        VSliceEntity,
        VSliceMover::new(MoverGroup::BgImage),
        VSliceBgImage,
    ));
    // `blackOverlayBullshitLOLXD`: a black copy of the backing image under the same mask that
    // slides in from the right while the DJ intro plays (drawn below the backing image).
    commands.spawn((
        Sprite {
            image: load_menu_image(&assets.mods, &assets.asset_server, &bg_path),
            color: Color::BLACK,
            ..default()
        },
        Anchor::TOP_LEFT,
        Transform::from_translation(flx(bg_x, 0.0, Z_BG - 0.01)).with_scale(Vec3::splat(bg_scale)),
        MenuSpriteFx::default().with(SpriteFilter::AngleMask {
            end_x_px: 90.0,
            tint: [0.0, 0.0, 0.0],
        }),
        VSliceEntity,
        VSliceMover::new(MoverGroup::BlackOverlay),
    ));
    // `cardGlow` (-30, -30), `ADD`: flashes when the DJ intro ends and when Freeplay closes.
    if let Some(glow_size) = png_size(&assets.mods, CARD_GLOW_PATH) {
        commands.spawn((
            Sprite::from_image(load_menu_image(
                &assets.mods,
                &assets.asset_server,
                CARD_GLOW_PATH,
            )),
            Anchor::CENTER,
            Transform::from_translation(flx(
                -30.0 + glow_size.x / 2.0,
                -30.0 + glow_size.y / 2.0,
                Z_BACKING_TEXT + 0.5,
            )),
            MenuSpriteFx::blend(FunkinBlendMode::Add),
            VSliceEntity,
            VSliceMover::new(MoverGroup::CardGlow),
        ));
    }

    // What a confirmed song lights up on the card; `mover_state` fades them.
    if !pico_card {
        let add = MenuSpriteFx::blend(FunkinBlendMode::Add);
        for (path, pos, z, fx, group) in [
            (
                CONFIRM_GLOW_DARK_PATH,
                [-30.0, 240.0],
                0.0,
                MenuSpriteFx::default(),
                MoverGroup::ConfirmGlowDark,
            ),
            (
                CONFIRM_GLOW_PATH,
                [-30.0, 240.0],
                0.02,
                add.clone(),
                MoverGroup::ConfirmGlow,
            ),
            (
                CONFIRM_TEXT_PATH,
                [-8.0, 115.0],
                0.04,
                add,
                MoverGroup::ConfirmText,
            ),
        ] {
            if assets.mods.resolve_file(path).is_some() {
                commands.spawn((
                    Sprite::from_image(load_menu_image(&assets.mods, &assets.asset_server, path)),
                    Anchor::TOP_LEFT,
                    Transform::from_translation(flx(pos[0], pos[1], Z_CONFIRM + z)),
                    fx,
                    VSliceEntity,
                    VSliceMover::new(group),
                ));
            }
        }
    }

    // Top overhang black bar + FREEPLAY title + OST name + V-Slice LetterSort strip.
    commands.spawn((
        // `overhangStuff`: 164 px tall, resting at y = -100. The part above the screen shows when
        // the bar dips before leaving for the character select.
        rect_tl(
            0.0,
            OVERHANG_VISIBLE_H - OVERHANG_H,
            SCREEN_WIDTH,
            OVERHANG_H,
            Z_OVERHANG,
            Color::BLACK,
        ),
        VSliceEntity,
        VSliceMover::new(MoverGroup::Overhang),
    ));
    let title_header = look
        .and_then(|l| l.freeplay_text("title"))
        .unwrap_or("FREEPLAY");
    commands.spawn((
        vcr_text(
            &vcr,
            title_header,
            48.0,
            Color::WHITE,
            Anchor::TOP_LEFT,
            Justify::Left,
            flx(8.0, 8.0, Z_OVERHANG + 1.0),
        ),
        VSliceEntity,
        VSliceMover::new(MoverGroup::HeaderText),
    ));

    spawn_letter_strip(commands, assets, model.letter_sort, &font_5by7);

    let ost_header = model_ost_name(look, model).to_string();
    commands.spawn((
        vcr_text(
            &vcr,
            ost_header,
            48.0,
            Color::WHITE,
            Anchor::TOP_RIGHT,
            Justify::Right,
            flx(SCREEN_WIDTH - 8.0, 8.0, Z_OVERHANG + 1.0),
        ),
        VSliceOstName,
        VSliceEntity,
        VSliceMover::new(MoverGroup::HeaderText),
    ));
    commands.spawn((
        vcr_text(
            &font_5by7,
            "Press [ TAB ] to change characters",
            32.0,
            Color::srgb_u8(0x5F, 0x5F, 0x5F),
            Anchor::TOP_CENTER,
            Justify::Center,
            flx(592.0, 18.0, Z_OVERHANG + 0.9),
        ),
        VSliceCharSelectHint,
        VSliceEntity,
        VSliceMover::new(MoverGroup::HeaderText),
    ));
    // V-Slice shows no other control hints; a menu script can still set one (`"hint"` slot).
    if let Some(hint_text) = look
        .and_then(|l| l.freeplay_text("hint"))
        .filter(|t| !t.is_empty())
    {
        commands.spawn((
            vcr_text(
                &vcr,
                hint_text,
                18.0,
                Color::srgba(0.0, 0.0, 0.0, 0.72),
                Anchor::BOTTOM_LEFT,
                Justify::Left,
                flx(22.0, SCREEN_HEIGHT - 12.0, Z_HUD_TEXT - 0.1),
            ),
            VSliceEntity,
            VSliceMover::new(MoverGroup::HeaderText),
        ));
        commands.spawn((
            vcr_text(
                &vcr,
                hint_text,
                18.0,
                Color::srgba(1.0, 1.0, 1.0, 0.92),
                Anchor::BOTTOM_LEFT,
                Justify::Left,
                flx(20.0, SCREEN_HEIGHT - 14.0, Z_HUD_TEXT),
            ),
            VSliceEntity,
            VSliceMover::new(MoverGroup::HeaderText),
        ));
    }

    // Script-spawned custom sprites (`spawn_freeplay_sprite`).
    if let Some(look) = look {
        for spr in look.freeplay_sprites.values() {
            if assets.mods.resolve_file(&spr.path).is_none() {
                continue;
            }
            let tex = load_menu_image(&assets.mods, &assets.asset_server, &spr.path);
            commands.spawn((
                Sprite::from_image(tex),
                Anchor::TOP_LEFT,
                Transform::from_translation(flx(spr.x, spr.y, spr.z))
                    .with_scale(Vec3::splat(spr.scale.max(0.01))),
                VSliceEntity,
            ));
        }
    }

    // DJ Animate atlas (reads freeplayDJ from PlayableCharacterData). A rebuild keeps it unless
    // the look (and so maybe the character) changed.
    let keep_dj = reopening && view.last_look_gen == look.map_or(0, |l| l.generation);
    if !keep_dj {
        view.despawn_anims(commands);
        // Pico's card has its own confirm animation (`pico_card`).
        if !pico_card && assets.mods.resolve_dir(CONFIRM_PHRASES_ATLAS).is_some() {
            view.confirm_phrases = Some(CharacterAnim::new(
                commands,
                &assets.mods,
                &assets.asset_server,
                &mut assets.layouts,
                ResultsAnimationData {
                    render_type: "animateatlas".to_string(),
                    asset_path: Some(CONFIRM_PHRASES_ATLAS.to_string()),
                    start_frame_label: StartFrameLabel::One(MAIN_CLIP.to_string()),
                    filter: None,
                    z_index: None,
                    offsets: Some([-320.0, 120.0]),
                    delay: None,
                    scale: None,
                    looped: Some(false),
                    loop_frame: None,
                    loop_frame_label: None,
                    sound: None,
                    apply_stage_matrix: None,
                    symbol_scales: Vec::new(),
                },
                MAIN_CLIP.to_string(),
                // Loaded now, played on confirm.
                f32::INFINITY,
                Z_CONFIRM + 0.06,
            ));
        }
    }
    if !keep_dj
        && let Some(player) = model.characters.get(&model.character_id)
        && let Some(dj) = &player.data.freeplay_dj
        && let Some(asset_path) = dj.asset_path.as_deref()
    {
        // Back from the character select there is no intro either.
        let is_intro = !reopening && view.transition.from_char_select_s.is_none();
        let start_label = if !is_intro {
            dj.animation_prefix("idle").unwrap_or("Idle")
        } else {
            // `FreeplayDJ` starts in `Intro`; `onIntroDone` opens the menu.
            dj.animation_prefix("intro").unwrap_or("Intro")
        };
        view.dj_intro_label = is_intro.then(|| start_label.to_string());
        let loop_label = if is_intro {
            dj.animation_prefix("idle").unwrap_or("Idle")
        } else {
            start_label
        };
        let anim_data = ResultsAnimationData {
            render_type: "animateatlas".to_string(),
            asset_path: Some(asset_path.to_string()),
            start_frame_label: StartFrameLabel::One(start_label.to_string()),
            filter: None,
            z_index: Some(Z_DJ as i32),
            offsets: Some([0.0, 0.0]),
            delay: Some(0.0),
            scale: Some(1.0),
            looped: Some(true),
            loop_frame: None,
            loop_frame_label: Some(loop_label.to_string()),
            sound: None,
            apply_stage_matrix: Some(true),
            symbol_scales: Vec::new(),
        };
        let fist = DjFistPump {
            pump_label: dj
                .animation_prefix("fistPump")
                .unwrap_or("Fist Pump")
                .to_string(),
            loss_label: dj
                .animation_prefix("loss")
                .unwrap_or("Fist Pump Loss")
                .to_string(),
            frames: dj.fist_pump,
        };
        view.dj_confirm_label = dj
            .animation_prefix("confirm")
            .unwrap_or("Confirm")
            .to_string();
        let dj_anim = CharacterAnim::with_labels(
            commands,
            &assets.mods,
            &assets.asset_server,
            &mut assets.layouts,
            anim_data,
            start_label.to_string(),
            vec![
                fist.pump_label.clone(),
                fist.loss_label.clone(),
                view.dj_confirm_label.clone(),
                dj.animation_prefix("charSelect")
                    .unwrap_or_default()
                    .to_string(),
            ],
            0.0,
            Z_DJ,
        );
        view.dj_anim = Some(dj_anim);
        view.dj_fist = Some(fist);
    }

    // Score display with digital numbers (Sparrow sheet from FreeplayStyleData).
    let numbers_rel = style
        .map(|s| s.numbers_asset.as_str())
        .unwrap_or("ui/freeplay/styles/bf/digital-numbers");
    if let Some(num_sheet) = SparrowSheet::load(
        &assets.mods,
        &assets.asset_server,
        &mut assets.layouts,
        numbers_rel,
    ) {
        view.digit_frames = build_digit_frame_map(&num_sheet);
        let zero_idx = view
            .digit_frames
            .get(&'0')
            .and_then(|f| f.last().copied())
            .unwrap_or(0);
        let geom = FrameGeom::of(&num_sheet);
        for place in 0..7 {
            commands.spawn((
                Sprite::from_atlas_image(
                    num_sheet.texture.clone(),
                    TextureAtlas {
                        layout: num_sheet.layout.clone(),
                        index: zero_idx,
                    },
                ),
                Anchor::CENTER,
                Transform::from_translation(score_digit_center(&geom, zero_idx, place, '0'))
                    .with_scale(Vec3::splat(0.4)),
                VSliceEntity,
                VSliceMover::new(MoverGroup::Score),
                VSliceScoreDigit {
                    place,
                    digit: '0',
                    since_s: f32::NEG_INFINITY,
                    geom: geom.clone(),
                },
            ));
        }
    }
    // `fnfHighscoreSpr` (FlxG.width - 420, 70).
    if let Some(sheet) = SparrowSheet::load(
        &assets.mods,
        &assets.asset_server,
        &mut assets.layouts,
        HIGHSCORE_SHEET,
    ) {
        let idx = sheet
            .atlas
            .frames
            .iter()
            .filter(|f| f.name.starts_with("highscore small instance 1"))
            .min_by(|a, b| a.name.cmp(&b.name))
            .and_then(|f| sheet.indices.get(&f.name).copied())
            .unwrap_or(0);
        let center = FrameGeom::of(&sheet).center(
            idx,
            [SCREEN_WIDTH - 420.0, 70.0],
            [0.0, 0.0],
            [1.0, 1.0],
            0.0,
        );
        commands.spawn((
            Sprite::from_atlas_image(
                sheet.texture,
                TextureAtlas {
                    layout: sheet.layout,
                    index: idx,
                },
            ),
            Anchor::CENTER,
            Transform::from_xyz(
                center.x - SCREEN_WIDTH * 0.5,
                SCREEN_HEIGHT * 0.5 + center.y,
                Z_HUD,
            ),
            VSliceEntity,
            VSliceMover::new(MoverGroup::Highscore),
        ));
    }

    // Clear box + freeplay-clear bitmap font completion percentage.
    if assets.mods.resolve_file(CLEAR_BOX_PATH).is_some() {
        let tex = load_menu_image(&assets.mods, &assets.asset_server, CLEAR_BOX_PATH);
        commands.spawn((
            Sprite::from_image(tex),
            Anchor::TOP_LEFT,
            Transform::from_translation(flx(SCREEN_WIDTH - 115.0, 65.0, Z_HUD)),
            VSliceEntity,
            VSliceMover::new(MoverGroup::ClearBox),
        ));
    }
    let _ = spawn_completion_text(commands, assets, "0");

    // Rating stars (`freeplay-stars/spritemap1.png` + dot/star rects) and `freeplay-flame` Sparrow.
    let stars_tex = assets
        .mods
        .resolve_file(STARS_SPRITEMAP_PATH)
        .map(|_| load_menu_image(&assets.mods, &assets.asset_server, STARS_SPRITEMAP_PATH));
    let flame_sheet = SparrowSheet::load(
        &assets.mods,
        &assets.asset_server,
        &mut assets.layouts,
        FLAME_SHEET,
    );
    let fire_sheet = SparrowSheet::load(
        &assets.mods,
        &assets.asset_server,
        &mut assets.layouts,
        FIRE_SHEET,
    );
    let fire_star = fire_sheet.as_ref().and_then(|sheet| {
        let star = sheet
            .atlas
            .frames
            .iter()
            .find(|f| f.name == "lit star0000")?;
        let min = Vec2::new(star.x as f32, star.y as f32);
        let size = Vec2::new(star.width as f32, star.height as f32);
        Some((sheet.texture.clone(), Rect::from_corners(min, min + size)))
    });
    // `DifficultyStars` at (FlxG.width - 330, 209): the `diff stars` atlas timeline, one
    // 100-frame block per difficulty; a pool of sprites shows the current block's stars/dots.
    let stars_raw = assets
        .mods
        .resolve_file(STARS_ANIMATION_PATH)
        .and_then(|p| std::fs::read_to_string(p).ok())
        .unwrap_or_default();
    view.stars_layout = parse_stars_layout(&stars_raw);
    view.star_frames = parse_star_frames(&stars_raw);
    let star_slots = view.stars_layout.iter().map(Vec::len).max().unwrap_or(0);
    if let Some(tex) = &stars_tex {
        for i in 0..star_slots {
            commands.spawn((
                Sprite {
                    image: tex.clone(),
                    rect: Some(STAR_DOT_RECT),
                    ..default()
                },
                Anchor::TOP_LEFT,
                Transform::from_translation(flx(0.0, 0.0, Z_HUD)),
                Visibility::Hidden,
                VSliceEntity,
                VSliceMover::new(MoverGroup::AlbumDetails),
                VSliceRatingStar {
                    index: i,
                    blue: tex.clone(),
                    fire: fire_star.clone(),
                },
            ));
        }
    }
    // `FreeplayFlames`: one flame per rating point above 10, behind the stars.
    if let Some(sheet) = &flame_sheet {
        let blue = FlameLook::of(sheet);
        let fire = fire_sheet
            .as_ref()
            .map_or_else(|| Arc::clone(&blue), FlameLook::of);
        for index in 0..FLAME_COUNT {
            commands.spawn((
                sheet.sprite(),
                Anchor::CENTER,
                Transform::from_xyz(0.0, 0.0, Z_HUD - 0.5 + index as f32 * 0.01),
                Visibility::Hidden,
                VSliceEntity,
                VSliceMover::new(MoverGroup::AlbumDetails),
                VSliceRatingFlame {
                    index,
                    fire: Arc::clone(&fire),
                    blue: Arc::clone(&blue),
                },
            ));
        }
    }

    commands
        .spawn((
            vcr_text(
                &vcr,
                "",
                EXACT_RATING_SIZE,
                Color::WHITE.with_alpha(EXACT_RATING_ALPHA),
                Anchor::CENTER,
                Justify::Center,
                Vec3::ZERO,
            ),
            // White album covers would hide it.
            crate::ui::text_outline::TextOutline::black(1.5),
            VSliceExactRating,
            VSliceEntity,
            VSliceMover::new(MoverGroup::AlbumDetails),
        ))
        .insert(
            Transform::from_translation(flx(EXACT_RATING_POS[0], EXACT_RATING_POS[1], Z_HUD + 0.5))
                .with_rotation(Quat::from_rotation_z(EXACT_RATING_TILT_DEG.to_radians())),
        );

    commands.spawn((
        vcr_text(
            &vcr,
            "",
            RATING_PLUS_SIZE,
            Color::WHITE,
            Anchor::CENTER,
            Justify::Center,
            flx(RATING_PLUS_POS[0], RATING_PLUS_POS[1], Z_HUD + 0.5),
        ),
        crate::ui::text_outline::TextOutline {
            color: RATING_PLUS_OUTLINE,
            width_px: 3.0,
        },
        VSliceRatingPlus,
        VSliceEntity,
        VSliceMover::new(MoverGroup::AlbumDetails),
    ));

    // Difficulty selector arrows (each style has its own) + difficulty image + dots.
    let selector_sheet = style
        .map(|s| s.selector_asset.trim_end_matches(".png"))
        .filter(|p| assets.mods.resolve_file(&format!("{p}.png")).is_some())
        .unwrap_or(DIFF_SELECTOR_SHEET)
        .to_string();
    if let Some(sel_sheet) = SparrowSheet::load(
        &assets.mods,
        &assets.asset_server,
        &mut assets.layouts,
        &selector_sheet,
    ) {
        let arrow = |right| VSliceDiffArrow {
            right,
            frames: frames_of(&sel_sheet, "arrow pointer loop"),
            geom: FrameGeom::of(&sel_sheet),
            canvas: sel_sheet.canvas,
        };
        commands.spawn((
            Sprite {
                image: sel_sheet.texture.clone(),
                texture_atlas: Some(TextureAtlas {
                    layout: sel_sheet.layout.clone(),
                    index: 0,
                }),
                flip_x: false,
                ..default()
            },
            // `animate_vslice_difficulty` places them.
            Anchor::CENTER,
            Transform::from_xyz(0.0, 0.0, Z_HUD),
            MenuSpriteFx::default(),
            arrow(false),
            VSliceEntity,
            VSliceMover::new(MoverGroup::DiffArrows),
        ));
        commands.spawn((
            Sprite {
                image: sel_sheet.texture.clone(),
                texture_atlas: Some(TextureAtlas {
                    layout: sel_sheet.layout.clone(),
                    index: 0,
                }),
                flip_x: true,
                ..default()
            },
            Anchor::CENTER,
            Transform::from_xyz(0.0, 0.0, Z_HUD),
            MenuSpriteFx::default(),
            arrow(true),
            VSliceEntity,
            VSliceMover::new(MoverGroup::DiffArrows),
        ));
    }
    let diff = menu.freeplay_diff();
    let (diff_sprite, diff_anim) = difficulty_sprite(
        &assets.mods,
        &assets.asset_server,
        &mut assets.layouts,
        diff,
    );
    // `grpDifficulties` rests at (90, 80); the sprite is unscaled.
    commands.spawn((
        diff_sprite,
        Anchor::TOP_LEFT,
        Transform::from_translation(flx(DIFF_SPRITE_POS[0], DIFF_SPRITE_POS[1], Z_DIFF)),
        VSliceEntity,
        VSliceMover::new(MoverGroup::DiffSprite),
        diff_anim,
    ));
    // `DifficultyDot`s (the `separator` image), laid out by `FreeplayState.refreshDots`.
    let dot_tex = assets
        .mods
        .resolve_file(SEPARATOR_PATH)
        .map(|_| load_menu_image(&assets.mods, &assets.asset_server, SEPARATOR_PATH));
    let dot_count = menu.freeplay_diffs.len();
    for i in 0..dot_count {
        let [x, y] = difficulty_dot_pos(i, dot_count);
        let sprite = match &dot_tex {
            Some(tex) => Sprite::from_image(tex.clone()),
            None => Sprite::from_color(Color::WHITE, Vec2::new(12.0, 12.0)),
        };
        commands.spawn((
            sprite,
            Anchor::TOP_LEFT,
            Transform::from_translation(flx(x, y, Z_DIFF + 0.01)),
            VSliceEntity,
            VSliceMover::new(MoverGroup::Dots),
            VSliceDiffDot(i),
        ));
    }

    // Album roll cover art + title.
    let cur_song = menu
        .songs
        .get(menu.song_idx)
        .filter(|_| !model.random_selected);
    model.refresh_album(&assets.mods, cur_song, diff);
    spawn_album(commands, assets, model);

    // The song whose new rank is about to play (or playing, on a rebuild).
    let ranked_song = model
        .pending_return
        .as_ref()
        .filter(|r| r.play_rank_anim && !reopening)
        .map(|r| (r.song_id.clone(), r.rank))
        .or_else(|| view.rank.as_ref().map(|r| (r.song_id.clone(), r.new_rank)));
    spawn_capsules(
        commands,
        menu,
        model,
        look,
        view,
        assets,
        ranked_song.as_ref(),
    );

    // New-rank animation pieces (`rankBg`, `rankCamera.fade`, `rankVignette`, sparks).
    if let Some(ret) = model.pending_return.take()
        && ret.play_rank_anim
        && !reopening
    {
        view.rank = Some(RankState {
            new_rank: ret.rank,
            old_rank: ret.old_rank,
            song_id: ret.song_id.clone(),
            last_r: None,
            raised: false,
            seed: (ret.song_id.len() as u32).wrapping_mul(2_654_435_761) ^ 0x5bd1_e995,
        });
    }
    // A rebuild (filter, album, look) despawns everything: respawn the pieces while it runs.
    if let Some(old_rank) = view.rank.as_ref().map(|r| r.old_rank) {
        spawn_rank_parts(commands, assets, old_rank);
    }

    view.open = true;
    view.kept_images = selector_images(menu, assets);
    if !reopening {
        view.screen_time_s = 0.0;
        view.preview_due = true;
    }
    view.shown_rating = None;
    view.flames_at = [None; FLAME_COUNT];
    view.last_look_gen = look.map_or(0, |l| l.generation);
    view.last_sort = model.letter_sort;
    view.last_album_id = model.album_id.clone();
    view.last_diff = diff.to_string();
    view.last_song_id = cur_song.map_or_else(String::new, |s| s.id.clone());
}

#[allow(clippy::too_many_arguments)]
fn rebuild_replay_overlay(
    commands: &mut Commands,
    assets: &VSliceAssets,
    existing: &Query<Entity, With<VSliceReplayOverlay>>,
    song_name: &str,
    entries: &[FreeplayReplayEntry],
    selected: usize,
) {
    for ent in existing {
        commands.entity(ent).despawn();
    }
    let panel_w = 640.0;
    let panel_h = 380.0;
    let px = (SCREEN_WIDTH - panel_w) * 0.5;
    let py = (SCREEN_HEIGHT - panel_h) * 0.5;
    commands.spawn((
        rect_tl(
            px,
            py,
            panel_w,
            panel_h,
            Z_RANK_SLAM + 5.0,
            Color::srgba(0.05, 0.05, 0.1, 0.92),
        ),
        VSliceEntity,
        VSliceReplayOverlay,
    ));
    let vcr = vcr_font(&assets.mods, &assets.asset_server);
    commands.spawn((
        vcr_text(
            &vcr,
            format!("REPLAYS: {song_name}"),
            26.0,
            Color::srgb(1.0, 0.88, 0.25),
            Anchor::TOP_CENTER,
            Justify::Center,
            flx(SCREEN_WIDTH * 0.5, py + 20.0, Z_RANK_SLAM + 6.0),
        ),
        VSliceEntity,
        VSliceReplayOverlay,
    ));
    if entries.is_empty() {
        commands.spawn((
            vcr_text(
                &vcr,
                "No saved replays for this song yet.",
                20.0,
                Color::srgba(1.0, 1.0, 1.0, 0.7),
                Anchor::CENTER,
                Justify::Center,
                flx(SCREEN_WIDTH * 0.5, SCREEN_HEIGHT * 0.5, Z_RANK_SLAM + 6.0),
            ),
            VSliceEntity,
            VSliceReplayOverlay,
        ));
    } else {
        for (i, entry) in entries.iter().take(8).enumerate() {
            let color = if i == selected {
                Color::srgb(0.25, 0.95, 1.0)
            } else {
                Color::WHITE
            };
            let prefix = if i == selected { "> " } else { "  " };
            commands.spawn((
                vcr_text(
                    &vcr,
                    format!("{prefix}{}", entry.label),
                    19.0,
                    color,
                    Anchor::TOP_LEFT,
                    Justify::Left,
                    flx(px + 28.0, py + 72.0 + i as f32 * 32.0, Z_RANK_SLAM + 6.0),
                ),
                VSliceEntity,
                VSliceReplayOverlay,
            ));
        }
    }
    commands.spawn((
        vcr_text(
            &vcr,
            "[Up/Down] Select   [Enter] Watch   [R/Esc] Close",
            16.0,
            Color::srgba(1.0, 1.0, 1.0, 0.65),
            Anchor::BOTTOM_CENTER,
            Justify::Center,
            flx(SCREEN_WIDTH * 0.5, py + panel_h - 14.0, Z_RANK_SLAM + 6.0),
        ),
        VSliceEntity,
        VSliceReplayOverlay,
    ));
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
    for (banner, mut tf, layout) in &mut q.scroll_banners {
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

    // Rating shown by the stars and flames; Random has neither.
    let rating = cur_song
        .as_ref()
        .map(|song| model.song_rating(song, &diff).unwrap_or(0));
    let exact = cur_song
        .as_ref()
        .and_then(|song| model.exact_song_rating(song, &diff));
    let exact = exact_rating_text(exact);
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

type CapsuleRoots<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut VSliceCapsule,
        &'static mut Transform,
        &'static mut Visibility,
    ),
>;

/// Moves the capsules like V-Slice `SongMenuItem.update` (each eases to its own target with
/// `smoothLerpPrecision`, x over 0.256 s and y over 0.192 s), plays their 24 fps backing
/// animation with every frame's trim offset, and applies `updateSelected`'s look to unselected
/// ones: shifted 5 px right, dimmed rank. (V-Slice also sets a grayscale shader's amount, but
/// never gives that shader to the capsule.)
#[allow(clippy::type_complexity)] // Disjoint Bevy queries over the capsule parts.
pub(crate) fn animate_vslice_capsules(
    time: Res<Time>,
    view: Res<VSliceFreeplayView>,
    model: Res<FreeplayModel>,
    menu: Res<MainMenuState>,
    mut roots: CapsuleRoots,
    mut bgs: Query<(&VSliceCapsuleBg, &mut Sprite, &mut Transform), Without<VSliceCapsule>>,
    mut digits: Query<
        (&VSliceCapsuleRatingDigit, &mut Sprite, &mut Transform),
        (Without<VSliceCapsule>, Without<VSliceCapsuleBg>),
    >,
    mut ranks: Query<
        (&VSliceCapsuleRank, &mut Sprite),
        (Without<VSliceCapsuleBg>, Without<VSliceCapsuleRatingDigit>),
    >,
) {
    if !view.open {
        return;
    }
    // `initJumpIn` / `doJumpOut`: squash per 24 fps frame.
    let transition = &view.transition;
    let squash = match (transition.exit_s, view.capsule_jump_start_s) {
        (Some(exit_s), _) => capsule_jump_scale(exit_s),
        (None, Some(start_s)) => capsule_jump_scale(transition.open_s - start_s),
        (None, None) => [1.0, 1.0],
    };
    let dt = time.delta_secs().min(0.1);
    let selected_slot = view.selected_slot;

    for (mut cap, mut tf, mut vis) in &mut roots {
        let (tx, ty) = capsule_target_pos(cap.slot, selected_slot);
        if let Some(e) = transition.exit_s {
            cap.pos.x = capsule_jump_out_x(e);
        } else {
            cap.pos.x = smooth_lerp_precision(cap.pos.x, tx, dt, 0.256);
            cap.pos.y = smooth_lerp_precision(cap.pos.y, ty, dt, 0.192);
        }
        let hop_y = view
            .fav_toggle
            .as_ref()
            .filter(|f| view.slot_songs.get(&cap.slot) == Some(&f.song_id))
            .map_or(0.0, |f| f.hop_y(transition.open_s));
        let away_y = transition.char_select_offset(-250.0);
        tf.translation = flx(cap.pos.x, cap.pos.y + hop_y + away_y, Z_CAPSULE);
        let offscreen = cap.pos.y < -CAPSULE_FRAME_H * 2.0 || cap.pos.y > SCREEN_HEIGHT + 20.0;
        let want = if offscreen {
            Visibility::Hidden
        } else {
            Visibility::Visible
        };
        if *vis != want {
            *vis = want;
        }
    }

    let anim_step = (view.screen_time_s * 24.0) as usize;
    for (bg, mut spr, mut tf) in &mut bgs {
        let selected = bg.slot == selected_slot;
        let frames = if selected && !view.capsule_sel_frames.is_empty() {
            &view.capsule_sel_frames
        } else {
            &view.capsule_unsel_frames
        };
        let Some(&index) = frames.get(anim_step % frames.len().max(1)) else {
            continue;
        };
        if let Some(atlas) = spr.texture_atlas.as_mut()
            && atlas.index != index
        {
            atlas.index = index;
        }
        let offset_x = if selected { 0.0 } else { 5.0 };
        let scale = [CAPSULE_SCALE * squash[0], CAPSULE_SCALE * squash[1]];
        tf.translation = bg
            .geom
            .center(index, [offset_x, 0.0], bg.origin, scale, 0.0);
        tf.scale = Vec3::new(scale[0], scale[1], 1.0);
    }

    let diff = menu.freeplay_diff();
    for (rd, mut spr, mut tf) in &mut digits {
        let Some(song_id) = view.slot_songs.get(&rd.slot) else {
            continue;
        };
        let rating = menu
            .songs
            .iter()
            .find(|s| s.id == *song_id)
            .and_then(|song| model.song_rating(song, diff))
            .unwrap_or(0)
            .clamp(0, 99) as u32;
        let digit = capsule_rating_digit(rating, rd.place);
        let Some(index) =
            char::from_digit(digit, 10).and_then(|c| view.big_digit_frames.get(&c).copied())
        else {
            continue;
        };
        if let Some(atlas) = spr.texture_atlas.as_mut()
            && atlas.index != index
        {
            atlas.index = index;
            tf.translation = rating_digit_center(&rd.geom, index, rd.place, digit);
        }
    }

    for (rank, mut spr) in &mut ranks {
        let want = if rank.slot == selected_slot {
            Color::WHITE
        } else {
            Color::srgba_u8(0xAA, 0xAA, 0xAA, 178)
        };
        if spr.color != want {
            spr.color = want;
        }
    }
}

/// Draws the capsule titles (`CapsuleText`): clipped to the room they have, the selected one
/// sliding when it does not fit, with its glow once the entrance is over; and places the week
/// labels.
#[allow(clippy::type_complexity)] // Disjoint Bevy queries over the title parts.
pub(crate) fn animate_vslice_titles(
    view: Res<VSliceFreeplayView>,
    save: Option<Res<GameSave>>,
    roots: Query<&Transform, With<VSliceCapsule>>,
    mut titles: Query<
        (
            &VSliceCapsuleTitle,
            &TextLayoutInfo,
            &mut TextColor,
            &mut Transform,
            &mut Visibility,
            &ChildOf,
        ),
        Without<VSliceCapsule>,
    >,
    mut clips: Query<
        (
            &VSliceCapsuleTitleClip,
            &mut Sprite,
            &mut Transform,
            &mut Visibility,
        ),
        (Without<VSliceCapsule>, Without<VSliceCapsuleTitle>),
    >,
    mut glow: Query<
        (&mut Sprite, &mut Transform, &mut Visibility),
        (
            With<VSliceCapsuleGlowSprite>,
            Without<VSliceCapsule>,
            Without<VSliceCapsuleTitle>,
            Without<VSliceCapsuleTitleClip>,
        ),
    >,
    mut halos: Query<
        (
            &VSliceCapsuleTitleHalo,
            &mut Sprite,
            &mut Transform,
            &mut Visibility,
        ),
        (
            Without<VSliceCapsule>,
            Without<VSliceCapsuleTitle>,
            Without<VSliceCapsuleTitleClip>,
            Without<VSliceCapsuleGlowSprite>,
        ),
    >,
    mut weeks: Query<
        (&VSliceCapsuleWeek, &TextLayoutInfo, &mut Transform),
        (
            Without<VSliceCapsule>,
            Without<VSliceCapsuleTitle>,
            Without<VSliceCapsuleTitleClip>,
            Without<VSliceCapsuleTitleHalo>,
            Without<VSliceCapsuleGlowSprite>,
        ),
    >,
) {
    if !view.open {
        return;
    }
    let now_s = view.transition.open_s;
    // `textAppear`: the titles stretch in with the capsules' jump.
    let appear = view
        .capsule_jump_start_s
        .map_or([1.0, 1.0], |start| capsule_text_appear_scale(now_s - start));
    // The glow waits until the DJ intro and the capsules' jump are over.
    let entered = view.transition.intro_done_s.is_some()
        && view.transition.exit_s.is_none()
        && view
            .capsule_jump_start_s
            .is_none_or(|start| now_s - start >= CAPSULE_JUMP_S);
    let slide_from_s = view
        .selected_since_s
        .max(view.transition.intro_done_s.unwrap_or(now_s));
    // `flickerText`: 19 steps at 24 fps between white and light grey.
    let flicker = view
        .confirm_s
        .map(|s| (s * 24.0) as u32)
        .filter(|step| *step < 19)
        .map(|step| step % 2 == 1);

    let mut windows: HashMap<usize, (TitleWindow, Color)> = HashMap::new();
    let mut glow_at = None;
    for (title, layout, mut color, mut tf, mut vis, parent) in &mut titles {
        let selected = title.slot == view.selected_slot;
        let favorite = title
            .song_id
            .as_deref()
            .is_some_and(|id| save.as_deref().is_some_and(|s| s.is_favorite(id)));
        let clip_px = capsule_title_clip_px(title.has_rank, favorite);
        let text_w = layout.size.x / layout.scale_factor.max(1e-3);
        // A confirmed title stops at its start (`resetText`).
        let selected_s =
            (selected && view.confirm_s.is_none()).then(|| (now_s - slide_from_s).max(0.0));
        let mut window = title_window(text_w, clip_px, selected_s);
        window.clipped &= view.title_sheet.title_pos(title.slot).is_some();
        let want = match (selected, flicker) {
            (true, Some(false)) => Color::srgb_u8(0xDD, 0xDD, 0xDD),
            (true, _) => Color::WHITE,
            (false, _) => Color::WHITE.with_alpha(0.6),
        };
        if color.0 != want {
            color.0 = want;
        }
        tf.scale = Vec3::new(appear[0], appear[1], 1.0);
        let show = if window.clipped {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
        if *vis != show {
            *vis = show;
        }
        if selected && let Ok(root) = roots.get(parent.parent()) {
            glow_at = Some((window, root.translation));
        }
        windows.insert(title.slot, (window, want));
    }

    // The part of the sheet `window` shows, widened by `pad` where the title begins or ends.
    let sheet_rect = |slot: usize, window: TitleWindow, pad: f32| {
        let pos = view.title_sheet.title_pos(slot)?;
        let left = window.from - (pad - window.from).max(0.0);
        let right = window.to + if window.clipped { 0.0 } else { pad };
        Some(Rect {
            min: pos + Vec2::new(left, -pad),
            max: pos + Vec2::new(right, TITLE_CELL_H as f32 - TITLE_CELL_PAD * 2.0 + pad),
        })
    };
    for (clip, mut sprite, mut tf, mut vis) in &mut clips {
        let shown = windows
            .get(&clip.slot)
            .filter(|(window, _)| window.clipped)
            .and_then(|(window, color)| Some((sheet_rect(clip.slot, *window, 0.0)?, *color)));
        let Some((rect, color)) = shown else {
            if *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
            continue;
        };
        if *vis != Visibility::Inherited {
            *vis = Visibility::Inherited;
        }
        tf.scale = Vec3::new(appear[0], appear[1], 1.0);
        if sprite.rect != Some(rect) || sprite.color != color {
            sprite.rect = Some(rect);
            sprite.color = color;
        }
    }
    for (halo, mut sprite, mut tf, mut vis) in &mut halos {
        let shown = windows.get(&halo.slot).and_then(|(window, color)| {
            let rect = sheet_rect(halo.slot, *window, TITLE_CELL_PAD)?;
            Some((*window, *color, rect))
        });
        let Some((window, text_color, rect)) = shown else {
            if *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
            continue;
        };
        if *vis != Visibility::Inherited {
            *vis = Visibility::Inherited;
        }
        let left_pad = (TITLE_CELL_PAD - window.from).max(0.0);
        tf.translation.x = CAPSULE_TITLE_POS[0] - left_pad * appear[0];
        tf.translation.y = -CAPSULE_TITLE_POS[1] + TITLE_CELL_PAD * appear[1];
        tf.scale = Vec3::new(appear[0], appear[1], 1.0);
        // The confirm flicker takes the glow's colour with it.
        let flickers = halo.slot == view.selected_slot && flicker.is_some();
        let color = if flickers {
            text_color
        } else {
            halo.color.with_alpha(text_color.alpha().powi(2))
        };
        if sprite.rect != Some(rect) || sprite.color != color {
            sprite.rect = Some(rect);
            sprite.color = color;
        }
    }
    for (mut sprite, mut tf, mut vis) in &mut glow {
        let shown = glow_at.filter(|_| entered).and_then(|(window, root)| {
            let rect = sheet_rect(view.selected_slot, window, TITLE_CELL_PAD)?;
            Some((window, root, rect))
        });
        let Some((window, root, rect)) = shown else {
            *vis = Visibility::Hidden;
            continue;
        };
        *vis = Visibility::Visible;
        let left_pad = (TITLE_CELL_PAD - window.from).max(0.0);
        tf.translation = Vec3::new(
            root.x + CAPSULE_TITLE_POS[0] - left_pad,
            root.y - CAPSULE_TITLE_POS[1] + TITLE_CELL_PAD,
            Z_CAPSULE_TEXT - 0.1,
        );
        if sprite.rect != Some(rect) {
            sprite.rect = Some(rect);
        }
    }

    for (week, layout, mut tf) in &mut weeks {
        let size = layout.size / layout.scale_factor.max(1e-3);
        let want = Vec3::new(
            week.pos[0] + size.x * 0.5,
            -week.pos[1] - size.y * 0.5,
            tf.translation.z,
        );
        if tf.translation != want {
            tf.translation = want;
            tf.scale = Vec3::new(0.9, 0.9, 1.0);
        }
    }
}

/// Plays the capsules' pixel icons (`PixelatedIcon`) and favourite hearts.
#[allow(clippy::type_complexity)] // Disjoint Bevy queries over the capsule parts.
pub(crate) fn animate_vslice_capsule_icons(
    view: Res<VSliceFreeplayView>,
    save: Option<Res<GameSave>>,
    mut icons: Query<(&VSliceCapsuleIcon, &mut Sprite, &mut Transform)>,
    mut favs: Query<
        (
            &VSliceCapsuleFav,
            &mut Sprite,
            &mut Transform,
            &mut Visibility,
        ),
        Without<VSliceCapsuleIcon>,
    >,
) {
    if !view.open {
        return;
    }
    for (icon, mut sprite, mut tf) in &mut icons {
        let confirm_s = view.confirm_s.filter(|_| icon.slot == view.selected_slot);
        let Some(index) = icon.frame(view.screen_time_s, confirm_s) else {
            continue;
        };
        if let Some(atlas) = sprite.texture_atlas.as_mut()
            && atlas.index != index
        {
            atlas.index = index;
            tf.translation = icon
                .geom
                .center(index, ICON_POS, icon.origin, [2.0, 2.0], 1.2);
        }
    }
    for (fav, mut sprite, mut tf, mut vis) in &mut favs {
        let selected = fav.slot == view.selected_slot;
        let is_fav = save.as_deref().is_some_and(|s| s.is_favorite(&fav.song_id));
        let (frame, shown) = view
            .fav_toggle
            .as_ref()
            .filter(|t| t.song_id == fav.song_id && t.now_favorite == is_fav)
            .map_or((usize::MAX, is_fav), |t| {
                t.heart(view.transition.open_s, fav.frames.len())
            });
        let index = fav.frames.get(frame).or(fav.frames.last()).copied();
        let (Some(index), true) = (index, shown && (selected || !fav.blurred)) else {
            if *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
            continue;
        };
        if *vis != Visibility::Inherited {
            *vis = Visibility::Inherited;
        }
        if let Some(atlas) = sprite.texture_atlas.as_mut()
            && atlas.index != index
        {
            atlas.index = index;
        }
        let want = Color::WHITE.with_alpha(if selected { 1.0 } else { 0.6 });
        if sprite.color != want {
            sprite.color = want;
        }
        // `setGraphicSize(50, 50)` stretches the canvas around its centre.
        let origin = [fav.canvas[0] * 0.5, fav.canvas[1] * 0.5];
        let scale = [50.0 / fav.canvas[0].max(1.0), 50.0 / fav.canvas[1].max(1.0)];
        let z = if fav.blurred { 1.2 } else { 1.25 };
        tf.translation = fav.geom.center(index, fav.pos, origin, scale, z);
        tf.scale = Vec3::new(scale[0], scale[1], 1.0);
    }
}

/// Poses the album art (rolling in, or bumped when another album replaces it) and plays its
/// title.
#[allow(clippy::type_complexity)] // Disjoint Bevy queries over the album parts.
pub(crate) fn animate_vslice_album(
    view: Res<VSliceFreeplayView>,
    mut art: Query<&mut Transform, With<VSliceAlbumArt>>,
    mut titles: Query<(&VSliceAlbumTitle, &mut Sprite, &mut Transform), Without<VSliceAlbumArt>>,
) {
    if !view.open {
        return;
    }
    let since_s = view
        .album_switch_s
        .or(view.transition.intro_done_s)
        .map_or(0.0, |start| view.transition.open_s - start);
    let switching = view.album_switch_s.is_some();
    let (offset, clockwise_deg) = album_art_pose(since_s, switching);
    for mut tf in &mut art {
        tf.translation = flx(
            ALBUM_CENTER[0] + offset[0],
            ALBUM_CENTER[1] + offset[1],
            Z_ALBUM,
        );
        tf.rotation = Quat::from_rotation_z(-clockwise_deg.to_radians());
    }
    let title_s = if switching {
        since_s
    } else {
        since_s - ALBUM_TITLE_DELAY_S
    };
    let step = (title_s.max(0.0) * 24.0) as usize;
    for (title, mut sprite, mut tf) in &mut titles {
        let index = title.switch.get(step).or_else(|| {
            let looped = step.saturating_sub(title.switch.len());
            title.idle.get(looped % title.idle.len().max(1))
        });
        let Some(&index) = index else { continue };
        if let Some(atlas) = sprite.texture_atlas.as_mut()
            && atlas.index != index
        {
            atlas.index = index;
        }
        let center = title
            .geom
            .center(index, title.pos, [0.0, 0.0], [1.0, 1.0], Z_ALBUM + 1.0);
        tf.translation = center + flx(0.0, 0.0, 0.0);
        tf.rotation = title.geom.rotation(index);
    }
}

/// Shows the `diff stars` block of the selected rating (`DifficultyStars.set_difficulty`: 1–15
/// use block `rating - 1`, 0 or less block 15) on the star sprite pool.
/// The flames above 10 light up behind them one by one, and turn blue above 20 (see
/// [`fire_counts`]).
#[allow(clippy::type_complexity)] // Disjoint Bevy queries over the stars and flames.
pub(crate) fn animate_vslice_stars(
    view: Res<VSliceFreeplayView>,
    mut stars: Query<
        (
            &VSliceRatingStar,
            &mut Sprite,
            &mut Transform,
            &mut Visibility,
        ),
        Without<VSliceRatingFlame>,
    >,
    mut flames: Query<(
        &VSliceRatingFlame,
        &mut Sprite,
        &mut Transform,
        &mut Visibility,
    )>,
) {
    if !view.open {
        return;
    }
    let block = view.shown_rating.map(|rating| {
        if rating <= 0 {
            MAX_RATING_STARS as usize
        } else {
            (rating.min(MAX_RATING_STARS) - 1) as usize
        }
    });
    let pieces = block.and_then(|b| view.stars_layout.get(b));
    let (fire_count, blue_count) = fire_counts(view.shown_rating.unwrap_or(0));
    let now_s = view.transition.open_s;
    for (star, mut spr, mut tf, mut vis) in &mut stars {
        let Some((pieces, piece)) = pieces.and_then(|p| Some((p, p.get(star.index)?))) else {
            *vis = Visibility::Hidden;
            continue;
        };
        *vis = Visibility::Visible;
        // Past 15 the atlas has no block: its last one with more stars held lit.
        let mut piece = *piece;
        if piece.star
            && piece.looped
            && star_order(pieces, star.index) < fire_count
            && let Some(lit) = pieces.iter().find(|p| p.star && !p.looped)
        {
            piece.looped = false;
            piece.first_frame = lit.first_frame;
        }
        let (rect, top_left, scale) =
            star_piece_pose(&piece, &view.star_frames, now_s - view.rating_since_s);
        // The lit star is blue only on the last tier.
        let (image, rect) = match &star.fire {
            Some((image, fire)) if rect == STAR_LIT_RECT => {
                if star_order(pieces, star.index) < blue_count {
                    (&star.blue, rect)
                } else {
                    (image, *fire)
                }
            }
            _ => (&star.blue, rect),
        };
        if spr.image != *image {
            spr.image = image.clone();
        }
        if spr.rect != Some(rect) {
            spr.rect = Some(rect);
        }
        tf.translation = flx(
            STARS_POS[0] + top_left[0],
            STARS_POS[1] + top_left[1],
            Z_HUD + star.index as f32 * 0.01,
        );
        tf.scale = Vec3::new(scale, scale, 1.0);
    }
    for (flame, mut spr, mut tf, mut vis) in &mut flames {
        let lit_s = view
            .flames_at
            .get(flame.index)
            .copied()
            .flatten()
            .map(|at| now_s - at)
            .filter(|s| *s >= 0.0);
        let look = if flame.index < blue_count {
            &flame.blue
        } else {
            &flame.fire
        };
        let index = lit_s.and_then(|s| look.frames.get(flame_frame(s, look.frames.len())).copied());
        let Some(index) = index else {
            *vis = Visibility::Hidden;
            continue;
        };
        *vis = Visibility::Visible;
        if spr.image != look.texture {
            spr.image = look.texture.clone();
        }
        if let Some(atlas) = spr.texture_atlas.as_mut()
            && (atlas.index != index || atlas.layout != look.layout)
        {
            atlas.index = index;
            atlas.layout = look.layout.clone();
        }
        let i = flame.index as f32;
        let z = tf.translation.z;
        tf.translation = look.geom.center(
            index,
            [
                FLAME_POS[0] + FLAME_STEP[0] * i,
                FLAME_POS[1] + FLAME_STEP[1] * i,
            ],
            [look.canvas[0] * 0.5, look.canvas[1] * 0.5],
            [1.0, 1.0],
            z,
        ) + flx(0.0, 0.0, 0.0);
    }
}

/// Above the menu, below the ranked capsule: `rankBg`.
const Z_RANK_DIM: f32 = 60.0;
/// `rankVignette` (on the menu camera).
const Z_RANK_VIGNETTE: f32 = 56.0;
/// The ranked capsule, on `rankCamera`.
const Z_RANK_CAPSULE: f32 = 61.0;
const Z_RANK_SPARKS: f32 = 66.0;
const Z_RANK_BLACK: f32 = 900.0;
/// Copies in `SongMenuItem.fadeAnim`'s trail.
const RANK_GHOSTS: u8 = 15;
/// Big enough to cover the screen at any zoom of the animation.
const RANK_COVER_PX: f32 = 8000.0;

/// Spawns the pieces of the new-rank animation; the sparks only when there was an old rank.
fn spawn_rank_parts(
    commands: &mut Commands,
    assets: &mut VSliceAssets,
    old_rank: Option<ClearRank>,
) {
    let cover = |color: Color, z: f32, part: VSliceRankPart| {
        (
            Sprite {
                color,
                custom_size: Some(Vec2::splat(RANK_COVER_PX)),
                ..default()
            },
            Transform::from_xyz(0.0, 0.0, z),
            part,
            VSliceEntity,
        )
    };
    commands.spawn(cover(Color::BLACK, Z_RANK_BLACK, VSliceRankPart::Black));
    commands.spawn(cover(
        Color::srgba_u8(0, 0, 0, 0xD3),
        Z_RANK_DIM,
        VSliceRankPart::Dim,
    ));
    if let Some(size) = png_size(&assets.mods, RANK_VIGNETTE_PATH) {
        // `scale.set(2, 2)` + `updateHitbox()` at (0, 0): the image covers the screen.
        let tex = load_menu_image(&assets.mods, &assets.asset_server, RANK_VIGNETTE_PATH);
        commands.spawn((
            Sprite {
                image: tex,
                color: Color::WHITE.with_alpha(0.0),
                custom_size: Some(size * 2.0),
                ..default()
            },
            Anchor::TOP_LEFT,
            Transform::from_translation(flx(0.0, 0.0, Z_RANK_VIGNETTE)),
            MenuSpriteFx::blend(FunkinBlendMode::Add),
            VSliceRankPart::Vignette,
            VSliceEntity,
        ));
    }
    let Some(old_rank) = old_rank else {
        return;
    };
    // `sparks` at (517, 134) and `sparksADD` at (498, 116), tinted with the old rank's colour.
    for (sheet_rel, prefix, pos, color) in [
        (SPARKS_SHEET, "sparks", [517.0, 134.0], Color::WHITE),
        (
            SPARKS_ADD_SHEET,
            "sparks add",
            [498.0, 116.0],
            super::rank_anim::rank_freeplay_color(old_rank),
        ),
    ] {
        let Some(sheet) = SparrowSheet::load(
            &assets.mods,
            &assets.asset_server,
            &mut assets.layouts,
            sheet_rel,
        ) else {
            continue;
        };
        let frames = frames_of(&sheet, prefix);
        if frames.is_empty() {
            continue;
        }
        let mut sprite = sheet.sprite();
        sprite.color = color;
        commands.spawn((
            sprite,
            Anchor::CENTER,
            Transform::default(),
            Visibility::Hidden,
            MenuSpriteFx::blend(FunkinBlendMode::Add),
            VSliceRankPart::Sparks,
            VSliceRankSparks {
                frames,
                geom: FrameGeom::of(&sheet),
                pos,
                canvas: sheet.canvas,
            },
            VSliceEntity,
        ));
    }
}

/// Where Flixel screen point `p` (y down) of a camera zoomed by `zoom` around the screen centre
/// lands on screen.
fn zoomed(p: Vec2, zoom: f32) -> Vec2 {
    let centre = Vec2::new(SCREEN_WIDTH, SCREEN_HEIGHT) * 0.5;
    centre + (p - centre) * zoom
}

/// Converts a Flixel screen point to world space under the menu camera (`zoom`, `cam`).
fn screen_to_world(p: Vec2, z: f32, cam: Vec2, zoom: f32) -> Vec3 {
    let bevy = flx(p.x, p.y, z);
    (cam + bevy.truncate() / zoom).extend(z)
}

#[allow(clippy::type_complexity)]
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct RankQueries<'w, 's> {
    roots: Query<
        'w,
        's,
        (Entity, &'static mut VSliceCapsule, &'static mut Transform),
        (
            Without<VSliceCapsuleRank>,
            Without<VSliceRankPart>,
            Without<Camera>,
        ),
    >,
    bgs: Query<
        'w,
        's,
        (&'static VSliceCapsuleBg, &'static Sprite),
        (Without<VSliceRankPart>, Without<VSliceCapsuleRank>),
    >,
    badges: Query<
        'w,
        's,
        (
            &'static VSliceCapsuleRank,
            &'static mut Sprite,
            &'static mut Transform,
            &'static mut Visibility,
        ),
        (
            Without<VSliceCapsule>,
            Without<VSliceRankPart>,
            Without<Camera>,
        ),
    >,
    parts: Query<
        'w,
        's,
        (
            &'static VSliceRankPart,
            &'static mut Sprite,
            &'static mut Transform,
            &'static mut Visibility,
            Option<&'static VSliceRankSparks>,
        ),
        (
            Without<VSliceCapsule>,
            Without<VSliceCapsuleRank>,
            Without<VSliceCapsuleBg>,
            Without<Camera>,
        ),
    >,
    children: Query<'w, 's, &'static Children>,
    meshes: Query<'w, 's, &'static mut Mesh2d>,
    glow: Query<
        'w,
        's,
        &'static mut Visibility,
        (
            With<VSliceCapsuleGlowSprite>,
            Without<VSliceCapsuleRank>,
            Without<VSliceRankPart>,
        ),
    >,
    camera: Query<
        'w,
        's,
        (&'static mut Transform, &'static mut Projection),
        (
            With<Camera2d>,
            With<IsDefaultUiCamera>,
            Without<VSliceCapsule>,
            Without<VSliceCapsuleRank>,
            Without<VSliceRankPart>,
        ),
    >,
}

/// Plays V-Slice's new-rank animation once the DJ intro is over (`rankAnimStart`): runs after
/// the capsules are placed and overrides the ranked capsule, its badge and the menu camera.
#[allow(clippy::too_many_arguments)] // Audio, music and the DJ all react to the animation.
pub(crate) fn animate_vslice_rank(
    mut commands: Commands,
    time: Res<Time>,
    mut view: ResMut<VSliceFreeplayView>,
    mods: Option<Res<ModRegistry>>,
    asset_server: Option<Res<AssetServer>>,
    mut shared: ResMut<MenuSharedState>,
    mut q: RankQueries,
) {
    use super::rank_anim::{
        CAPSULE_SIZE, DISPLAY_S, RankEvent, camera_shake, covering_zoom, events_between,
        linear_add_alpha, neighbour_wobble, rank_frame, rank_freeplay_color, rank_in_sound,
        selected_capsule_shake,
    };

    let active = view.open && view.rank.is_some();
    if !active {
        if view.menu_cam_touched {
            view.menu_cam_touched = false;
            for (mut tf, mut proj) in &mut q.camera {
                tf.translation = Vec3::ZERO;
                if let Projection::Orthographic(ref mut ortho) = *proj {
                    ortho.scale = 1.0;
                }
            }
            for (_, _, mut tf) in &mut q.roots {
                tf.rotation = Quat::IDENTITY;
                tf.scale = Vec3::ONE;
            }
        }
        return;
    }
    let r = view.transition.since_intro_done().unwrap_or(-1.0);
    let Some(mut rank) = view.rank.clone() else {
        return;
    };
    let frame = rank_frame(r);
    let selected_slot = view.selected_slot;
    let loss = rank.new_rank == ClearRank::Loss;

    // One-off moments.
    if r >= 0.0 {
        for event in events_between(rank.last_r, r) {
            let sfx = |commands: &mut Commands, path: &str| {
                if let (Some(mods), Some(server)) = (mods.as_deref(), asset_server.as_deref()) {
                    play_menu_sfx(commands, mods, server, path, 1.0);
                }
            };
            match event {
                RankEvent::Start => {
                    shared.fade_menu_music(0.0, 0.05);
                    if let (Some(fist), Some(dj)) = (view.dj_fist.clone(), view.dj_anim.as_mut()) {
                        let label = if loss {
                            &fist.loss_label
                        } else {
                            &fist.pump_label
                        };
                        let (start, segment) = fist.frames.intro(loss);
                        dj.play(label, start, segment);
                    }
                }
                RankEvent::RankIn => sfx(&mut commands, rank_in_sound(rank.new_rank)),
                RankEvent::Slam => sfx(&mut commands, rank_slam_sound(rank.new_rank)),
                RankEvent::Impact => {
                    if let (Some(fist), Some(dj)) = (view.dj_fist.clone(), view.dj_anim.as_mut()) {
                        let label = if loss {
                            &fist.loss_label
                        } else {
                            &fist.pump_label
                        };
                        let (start, segment) = fist.frames.after_slam(loss);
                        dj.play(label, start, segment);
                    }
                    // `fadeAnim`: copies of the capsule fly out, tinted with the new rank.
                    if let Some((_, sprite)) = q.bgs.iter().find(|(bg, _)| bg.slot == selected_slot)
                    {
                        for n in 0..RANK_GHOSTS {
                            let mut ghost = sprite.clone();
                            ghost.color = rank_freeplay_color(rank.new_rank).with_alpha(0.0);
                            commands.spawn((
                                ghost,
                                Anchor::CENTER,
                                Transform::default(),
                                MenuSpriteFx::blend(FunkinBlendMode::Add),
                                VSliceRankPart::Ghost(n),
                                VSliceEntity,
                            ));
                        }
                    }
                }
                RankEvent::End => {}
            }
        }
        rank.last_r = Some(r);
    }
    let ended = r >= super::rank_anim::END_S;

    // `funnyCam`: zoom and the impact shake.
    let shake = camera_shake(r, (time.elapsed_secs() * 60.0) as u32);
    let menu_zoom = covering_zoom(frame.menu_zoom, shake);
    let cam = Vec2::new(shake.x, -shake.y);
    for (mut tf, mut proj) in &mut q.camera {
        tf.translation = cam.extend(tf.translation.z);
        if let Projection::Orthographic(ref mut ortho) = *proj {
            ortho.scale = 1.0 / menu_zoom;
        }
    }
    view.menu_cam_touched = true;

    // The capsules.
    let rank_zoom = frame.rank_zoom;
    let half = Vec2::new(CAPSULE_SIZE.x * 0.5, -CAPSULE_SIZE.y * 0.5);
    let raised = frame.capsule_on_rank_camera && r >= 0.0;
    let mut requeue = None;
    for (entity, mut cap, mut tf) in &mut q.roots {
        if cap.slot == selected_slot && raised != rank.raised {
            requeue = Some(entity);
        }
        if cap.slot == selected_slot && raised {
            let pos = frame.capsule_pos + selected_capsule_shake(r, rank.seed);
            cap.pos = frame.capsule_pos;
            let centre = zoomed(pos + CAPSULE_SIZE * 0.5, rank_zoom);
            let k = rank_zoom / menu_zoom;
            let rot = Quat::from_rotation_z(-frame.capsule_angle_deg.to_radians());
            let world = screen_to_world(centre, Z_RANK_CAPSULE, cam, menu_zoom);
            tf.translation = world - rot * (half * k).extend(0.0);
            tf.rotation = rot;
            tf.scale = Vec3::new(k, k, 1.0);
            continue;
        }
        tf.scale = Vec3::ONE;
        tf.rotation = Quat::IDENTITY;
        let distance = cap.slot.abs_diff(selected_slot).saturating_sub(1);
        if cap.slot != selected_slot
            && let Some((offset, angle)) =
                neighbour_wobble(r, distance, rank.seed ^ cap.slot as u32)
        {
            let rot = Quat::from_rotation_z(-angle.to_radians());
            tf.translation += Vec3::new(offset.x, -offset.y, 0.0)
                + (half - (rot * half.extend(0.0)).truncate()).extend(0.0);
            tf.rotation = rot;
        }
    }
    // Bevy sorts a 2D mesh by the z it had when queued, and queues it again only when its
    // mesh or material changes: touch the capsule's meshes when it changes layer.
    rank.raised = raised;
    if let Some(root) = requeue {
        for entity in q.children.iter_descendants(root) {
            if let Ok(mut mesh) = q.meshes.get_mut(entity) {
                mesh.set_changed();
            }
        }
    }
    for mut vis in &mut q.glow {
        if frame.capsule_on_rank_camera && *vis != Visibility::Hidden {
            *vis = Visibility::Hidden;
        }
    }

    // The badge: the old rank, then the new one landing from scale 20.
    if let Some(badges) = view.rank_badges.clone() {
        for (badge, mut sprite, mut tf, mut vis) in &mut q.badges {
            if badge.slot != selected_slot || r < 0.0 {
                continue;
            }
            let shown = match frame.rank_scale {
                Some(scale) => {
                    let frames = badges.of(rank.new_rank);
                    let step = ((r - DISPLAY_S) * 24.0) as usize;
                    frames
                        .get(step.min(frames.len().saturating_sub(1)))
                        .map(|&i| (i, scale, rank.new_rank))
                }
                None if frame.old_rank_visible => rank
                    .old_rank
                    .and_then(|old| badges.of(old).last().map(|&i| (i, 0.9, old))),
                None => None,
            };
            let Some((index, scale, shown_rank)) = shown else {
                *vis = Visibility::Hidden;
                continue;
            };
            *vis = Visibility::Inherited;
            if let Some(atlas) = sprite.texture_atlas.as_mut() {
                atlas.index = index;
            }
            let dy = if matches!(shown_rank, ClearRank::Good | ClearRank::Great) {
                8.0
            } else {
                0.0
            };
            // Scaled around the centre of its 0.9 hitbox (`updateHitbox` at 0.9).
            let c = badges.canvas;
            let pos = [
                420.0 + 0.9 * c[0] * 0.5 - c[0] * 0.5,
                41.0 + dy + 0.9 * c[1] * 0.5 - c[1] * 0.5,
            ];
            tf.translation = badges.geom.center(
                index,
                pos,
                [c[0] * 0.5, c[1] * 0.5],
                [scale, scale],
                badge.z,
            );
            tf.scale = Vec3::new(scale, scale, 1.0);
        }
    }

    // Black, dim, vignette, sparks and the capsule trail.
    let ghost_origin = frame.capsule_pos;
    // `new FlxTrail(impactThing, null, 15, 0.03, 0.01, 0.069)`: all but the newest are opaque.
    let ghost_alphas = flx_trail_alphas(usize::from(RANK_GHOSTS), 0.01, 0.069);
    let new_color = rank_freeplay_color(rank.new_rank);
    for (part, mut sprite, mut tf, mut vis, sparks) in &mut q.parts {
        match *part {
            VSliceRankPart::Black => {
                sprite.color = Color::BLACK.with_alpha(frame.black_alpha);
                tf.translation = cam.extend(Z_RANK_BLACK);
            }
            VSliceRankPart::Dim => {
                sprite.color = Color::srgba_u8(0, 0, 0, 0xD3)
                    .with_alpha(0xD3 as f32 / 255.0 * frame.dim_alpha);
                tf.translation = cam.extend(Z_RANK_DIM);
            }
            VSliceRankPart::Vignette => {
                sprite.color = new_color.with_alpha(linear_add_alpha(frame.vignette_alpha));
            }
            VSliceRankPart::Sparks => {
                let Some(sparks) = sparks else { continue };
                let step = ((r - super::rank_anim::RANK_IN_S) * 24.0).floor();
                let index = (step >= 0.0)
                    .then(|| sparks.frames.get(step as usize))
                    .flatten();
                let Some(&index) = index else {
                    *vis = Visibility::Hidden;
                    continue;
                };
                *vis = Visibility::Inherited;
                if let Some(atlas) = sprite.texture_atlas.as_mut() {
                    atlas.index = index;
                }
                let c = sparks.canvas;
                let local = sparks.geom.center(
                    index,
                    sparks.pos,
                    [c[0] * 0.5, c[1] * 0.5],
                    [0.5, 0.5],
                    0.0,
                );
                let screen = zoomed(Vec2::new(local.x, -local.y), rank_zoom);
                tf.translation = screen_to_world(screen, Z_RANK_SPARKS, cam, menu_zoom);
                let s = 0.5 * rank_zoom / menu_zoom;
                tf.scale = Vec3::new(s, s, 1.0);
            }
            VSliceRankPart::Ghost(n) => {
                // `impactThing` grows 1 -> 2.5 over 0.5 s around its centre; the trail lags
                // 0.03 s per copy and fades over 0.6 s (`quadOut`).
                let t = r - super::rank_anim::IMPACT_S - 0.03 * f32::from(n);
                if t < 0.0 {
                    *vis = Visibility::Hidden;
                    continue;
                }
                *vis = Visibility::Inherited;
                let grow = 1.0 + 1.5 * (t / 0.5).clamp(0.0, 1.0);
                let fade = 1.0
                    - crate::utils::easing::EaseKind::QuadOut.eval(f64::from(
                        ((r - super::rank_anim::IMPACT_S) / 0.6).clamp(0.0, 1.0),
                    )) as f32;
                let alpha = ghost_alphas.get(usize::from(n)).copied().unwrap_or(0.0) * fade;
                sprite.color = new_color.with_alpha(alpha);
                let centre = ghost_origin + CAPSULE_SIZE / 0.8 * 0.5;
                tf.translation = flx(
                    centre.x,
                    centre.y,
                    Z_RANK_VIGNETTE - 1.0 + f32::from(n) * 0.01,
                );
                tf.scale = Vec3::new(grow, grow, 1.0);
            }
        }
    }

    if ended {
        // `uiStateMachine.transition(Idle)` and `playCurSongPreview`.
        view.rank = None;
        for (_, _, _, mut vis, _) in &mut q.parts {
            *vis = Visibility::Hidden;
        }
    } else {
        view.rank = Some(rank);
    }
}
