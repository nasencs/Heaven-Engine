//! V-Slice Freeplay intro and exit (`FreeplayState.create` / `onDJIntroDone` / `goBack`).
//!
//! Every piece of the screen belongs to a [`MoverGroup`]. [`mover_state`] says, from the
//! [`FreeplayTransition`] clock alone, where a group sits relative to its resting place, whether
//! it shows, and its tint. Two systems apply that on top of whatever the Freeplay systems set:
//! [`restore_vslice_movers`] runs first and puts back the resting values, and
//! [`apply_vslice_movers`] runs last and applies the current offsets.

use bevy::color::Mix;
use bevy::prelude::*;

use crate::play::shaders::defs::SpriteFilter;
use crate::ui::sprite_fx::MenuSpriteFx;
use crate::utils::easing::EaseKind;

/// How long the exit runs before the main menu takes over: the longest V-Slice exit mover
/// (the DJ, 0.5 s).
pub(crate) const EXIT_DURATION_S: f32 = 0.5;

/// Gives up waiting for the DJ intro after this long (missing or broken atlas).
pub(crate) const DJ_INTRO_TIMEOUT_S: f32 = 4.0;

/// `onDJIntroDone` shows the score, header texts and clear box one 24 fps frame later.
const HUD_REVEAL_DELAY_S: f32 = 1.0 / 24.0;

/// Delay of the album title and stars after the album art starts rolling in: when the art
/// lands. V-Slice waits 0.75 s, which the maintainer found too long.
pub(crate) const ALBUM_TITLE_DELAY_S: f32 = 4.0 / 24.0;

/// Duration of the capsules' squash when they jump in (`xFrames`).
pub(crate) const CAPSULE_JUMP_S: f32 = 7.0 / 24.0;

/// `freeplay-album`'s `intro`, relative to its idle pose: first 24 fps frame, offset of the
/// art's centre (Flixel pixels) and clockwise angle in degrees.
const ALBUM_ROLL: [(u32, [f32; 2], f32); 7] = [
    (0, [246.6, 51.3], -140.31),
    (1, [215.9, 23.2], 155.45),
    (2, [117.2, 7.8], 121.85),
    (3, [-11.0, 2.1], 5.74),
    (5, [-3.2, 0.5], 9.28),
    (7, [-1.1, 0.2], 9.97),
    (10, [0.0, 0.0], ALBUM_REST_DEG),
];
/// Clockwise tilt of the album art at rest.
const ALBUM_REST_DEG: f32 = 10.28;

/// Offset of the album art's centre and its clockwise angle in degrees, `elapsed_s` after it
/// started its `intro` (rolling in) or its `switch` (another album: 8 px down for two frames).
pub(crate) fn album_art_pose(elapsed_s: f32, switching: bool) -> ([f32; 2], f32) {
    let frame = (elapsed_s.max(0.0) * 24.0) as u32;
    if switching {
        let dy = if frame < 2 { 8.0 } else { 0.0 };
        return ([0.0, dy], ALBUM_REST_DEG);
    }
    ALBUM_ROLL
        .iter()
        .rev()
        .find(|(start, ..)| frame >= *start)
        .map_or(([0.0, 0.0], ALBUM_REST_DEG), |&(_, offset, deg)| {
            (offset, deg)
        })
}

/// `pinkBack.color` while the DJ intro plays; `backcard-bf` turns it yellow afterwards.
pub(crate) const CARD_INTRO_COLOR: Color =
    Color::srgb(1.0, 0xD4 as f32 / 255.0, 0xE9 as f32 / 255.0);

/// `pinkBack.color` after the intro (`BackingCard.introDone`); `disappear` tweens from it.
const CARD_REST_COLOR: Color = Color::srgb(1.0, 0xD8 as f32 / 255.0, 0x63 as f32 / 255.0);

/// `BackingCard.disappear` fades the card to this colour.
const CARD_EXIT_COLOR: Color = Color::srgb(1.0, 0xD0 as f32 / 255.0, 0xD5 as f32 / 255.0);

/// Width of the backing card (`back.png` at its own size).
const CARD_WIDTH: f32 = 524.0;

/// `backingImage.x` (card width * 0.74).
const BG_IMAGE_X: f32 = CARD_WIDTH * 0.74;

/// The intro/exit clock of one opening of the V-Slice Freeplay.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct FreeplayTransition {
    /// Seconds since the screen opened.
    pub(crate) open_s: f32,
    /// `open_s` when the DJ finished its intro (`onDJIntroDone`).
    pub(crate) intro_done_s: Option<f32>,
    /// Seconds since `goBack` started.
    pub(crate) exit_s: Option<f32>,
    /// Seconds since a song was confirmed (`BackingCard.confirm`).
    pub(crate) confirm_s: Option<f32>,
    /// Opened without the sliding intro (returning from a rank slam).
    pub(crate) skip_intro: bool,
    /// The card is Pico's, with its own colours and confirm animation.
    pub(crate) pico_card: bool,
    /// Seconds since everything started leaving for the character select.
    pub(crate) to_char_select_s: Option<f32>,
    /// Seconds since the character select gave way to this opening; stays at 0 while it loads.
    pub(crate) from_char_select_s: Option<f32>,
}

impl FreeplayTransition {
    /// Seconds since the DJ intro finished.
    pub(crate) fn since_intro_done(&self) -> Option<f32> {
        self.intro_done_s.map(|at| (self.open_s - at).max(0.0))
    }

    /// The intro has not finished or the exit runs: Freeplay takes no input.
    pub(crate) fn busy(&self) -> bool {
        self.intro_done_s.is_none()
            || self.exit_s.is_some()
            || self.to_char_select_s.is_some()
            || self.from_char_select_s == Some(0.0)
    }

    /// How far a sprite that travels `distance` px to the character select is (`backIn` on the
    /// way there, `expoOut` on the way back).
    pub(crate) fn char_select_offset(&self, distance: f32) -> f32 {
        if let Some(s) = self.to_char_select_s {
            distance * tween(s, CHAR_SELECT_MOVE_S, EaseKind::BackIn)
        } else if let Some(s) = self.from_char_select_s {
            distance * (1.0 - tween(s, CHAR_SELECT_MOVE_S * 1.2, EaseKind::ExpoOut))
        } else {
            0.0
        }
    }

    /// `BlueFade` and the gradient's y while Freeplay and the character select replace each
    /// other; `None` the rest of the time.
    pub(crate) fn char_select_veil(&self) -> Option<(f32, f32)> {
        if let Some(s) = self.to_char_select_s {
            Some((
                1.0 - tween(s, CHAR_SELECT_MOVE_S, EaseKind::QuadIn),
                SCREEN_H + self.char_select_offset(-SCREEN_H),
            ))
        } else {
            let s = self.from_char_select_s.filter(|s| *s < 1.8)?;
            Some((
                tween(s, CHAR_SELECT_MOVE_S, EaseKind::QuadIn),
                SCREEN_H * tween(s, 1.8, EaseKind::ExpoOut),
            ))
        }
    }

    /// The main menu under Freeplay is not drawn: black shows wherever Freeplay leaves a gap.
    pub(crate) fn covers_main_menu(&self) -> bool {
        self.exit_s.is_none() && (self.intro_done_s.is_some() || self.from_char_select_s.is_some())
    }

    /// The exit is over and the main menu can come back.
    pub(crate) fn exit_finished(&self) -> bool {
        self.exit_s.is_some_and(|e| e >= EXIT_DURATION_S)
    }
}

/// A set of sprites that enters and leaves together (V-Slice `exitMovers` entries).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MoverGroup {
    /// `pinkBack`: slides in from the left, pink until the DJ intro ends.
    Card,
    /// `orangeBackShit` and `alsoOrangeLOL`: shown once the DJ intro ends.
    CardBand,
    /// `backcard-bf`'s scrolling texts and beat glows: shown between intro and exit.
    CardDecor,
    /// `cardGlow`: flashes when the intro ends and when the exit starts.
    CardGlow,
    /// `backingImage`: fades in from black when the DJ intro ends.
    BgImage,
    /// `blackOverlayBullshitLOLXD`: slides in from the right, hides the backing image's intro.
    BlackOverlay,
    /// `overhangStuff`, the black bar on top.
    Overhang,
    /// `FREEPLAY` and the OST name.
    HeaderText,
    LetterSort,
    /// `FreeplayScore` digits.
    Score,
    /// `fnfHighscoreSpr`.
    Highscore,
    /// `clearBoxSprite`.
    ClearBox,
    /// `txtCompletion`.
    Completion,
    /// Album art.
    AlbumArt,
    /// Album title, difficulty stars and flames.
    AlbumDetails,
    /// The difficulty image.
    DiffSprite,
    /// `diffSelLeft` / `diffSelRight`.
    DiffArrows,
    /// `DifficultyDot`s.
    Dots,
    /// `confirmGlow2`, `confirmGlow` and `confirmTextGlow`: only while a song is confirmed.
    ConfirmGlowDark,
    ConfirmGlow,
    ConfirmText,
    /// Pico's card (`backcard-pico`): its strips, bar and glows.
    PicoTop,
    PicoMiddle,
    PicoBar,
    PicoLower,
    PicoBack,
    PicoGlow,
}

/// Seconds of the `exitMoversCharSel` tweens.
const CHAR_SELECT_MOVE_S: f32 = 0.8;
/// Seconds between the start of those tweens and the change of screen.
pub(crate) const CHAR_SELECT_SWITCH_S: f32 = 0.9;

/// `exitMoversCharSel`: how far each group travels, in px (up is negative).
fn char_select_distance(group: MoverGroup) -> f32 {
    match group {
        MoverGroup::Card | MoverGroup::BgImage | MoverGroup::BlackOverlay => -100.0,
        MoverGroup::CardBand => -40.0,
        MoverGroup::PicoTop => -90.0,
        MoverGroup::PicoMiddle => -80.0,
        MoverGroup::PicoBar => -70.0,
        MoverGroup::PicoLower => -60.0,
        MoverGroup::PicoBack => -50.0,
        MoverGroup::PicoGlow => 0.0,
        MoverGroup::Overhang | MoverGroup::HeaderText => -300.0,
        MoverGroup::LetterSort
        | MoverGroup::Score
        | MoverGroup::Highscore
        | MoverGroup::ClearBox
        | MoverGroup::Completion
        | MoverGroup::DiffSprite
        | MoverGroup::DiffArrows => -270.0,
        MoverGroup::AlbumArt | MoverGroup::AlbumDetails => -175.0,
        MoverGroup::CardDecor
        | MoverGroup::CardGlow
        | MoverGroup::Dots
        | MoverGroup::ConfirmGlowDark
        | MoverGroup::ConfirmGlow
        | MoverGroup::ConfirmText => 0.0,
    }
}

/// When the confirm glows flash and the backing image starts its second fade.
pub(crate) const CONFIRM_FLASH_S: f32 = 0.33;

/// Colour of the backing card `c` seconds after a song was confirmed.
fn confirm_card_color(c: f32) -> Color {
    // `FlxTween.color(pinkBack, 0.33, 0xFFFFD0D5, 0xFF171831, quadOut)`.
    let dark = Color::srgb_u8(0x17, 0x18, 0x31);
    CARD_EXIT_COLOR.mix(&dark, tween(c, CONFIRM_FLASH_S, EaseKind::QuadOut))
}

/// Colour of the backing image `c` seconds after a song was confirmed: it dims, brightens a
/// little with the flash and dims again.
fn confirm_image_color(c: f32) -> Color {
    let gray = |from: u8, to: u8, p: f32| {
        let v = (f32::from(from) + (f32::from(to) - f32::from(from)) * p) / 255.0;
        Color::srgb(v, v, v)
    };
    if c < CONFIRM_FLASH_S {
        gray(0xA8, 0x64, tween(c, 0.5, EaseKind::Linear))
    } else {
        gray(
            0xCD,
            0x55,
            tween(c - CONFIRM_FLASH_S, 2.0, EaseKind::ExpoOut),
        )
    }
}

/// Where and how a [`MoverGroup`] draws at one point of the transition.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct MoverState {
    /// Offset from the resting place, Flixel pixels (y down).
    pub(crate) offset: Vec2,
    pub(crate) visible: bool,
    /// Multiplies the sprite's alpha.
    pub(crate) alpha: f32,
    /// Multiplies the sprite's scale.
    pub(crate) scale: f32,
    /// Replaces the sprite's colour (keeping its alpha).
    pub(crate) tint: Option<Color>,
}

impl Default for MoverState {
    fn default() -> Self {
        Self {
            offset: Vec2::ZERO,
            visible: true,
            alpha: 1.0,
            scale: 1.0,
            tint: None,
        }
    }
}

/// `FlxTween` progress: `ease(elapsed / duration)`, clamped.
fn tween(elapsed_s: f32, duration_s: f32, ease: EaseKind) -> f32 {
    let t = (elapsed_s / duration_s.max(1e-4)).clamp(0.0, 1.0);
    ease.eval(f64::from(t)) as f32
}

/// An exit mover: `expoIn` from rest to `to` (Flixel pixels) over `speed_s`.
fn exit_offset(exit_s: f32, to: Vec2, speed_s: f32) -> Vec2 {
    to * tween(exit_s, speed_s, EaseKind::ExpoIn)
}

/// The state of `group` at `t`.
pub(crate) fn mover_state(group: MoverGroup, t: &FreeplayTransition) -> MoverState {
    let open = t.open_s;
    let done = t.since_intro_done();
    let shown_after = |delay_s: f32| done.is_some_and(|d| d >= delay_s);
    let mut s = MoverState::default();
    let intro = !t.skip_intro;
    match group {
        MoverGroup::Card => {
            if intro {
                // `FlxTween.tween(pinkBack, {x: 0}, 0.6, quartOut)` from `-width`.
                s.offset.x = -CARD_WIDTH * (1.0 - tween(open, 0.6, EaseKind::QuartOut));
                if done.is_none() {
                    s.tint = Some(CARD_INTRO_COLOR);
                }
            }
            if let Some(e) = t.exit_s {
                s.offset.x = exit_offset(e, Vec2::new(-CARD_WIDTH, 0.0), 0.4).x;
                // `FlxTween.color(pinkBack, 0.25, 0xFFFFD863, 0xFFFFD0D5, quadOut)`.
                let p = tween(e, 0.25, EaseKind::QuadOut);
                let rest = if t.pico_card {
                    super::pico_card::CARD_COLOR
                } else {
                    CARD_REST_COLOR
                };
                s.tint = Some(rest.mix(&CARD_EXIT_COLOR, p));
            }
            // Pico's confirm animation covers the card instead.
            if let Some(c) = t.confirm_s.filter(|_| !t.pico_card) {
                s.tint = Some(confirm_card_color(c));
            }
        }
        MoverGroup::CardBand | MoverGroup::CardDecor => {
            s.visible = done.is_some() && t.exit_s.is_none() && t.confirm_s.is_none();
        }
        MoverGroup::PicoTop
        | MoverGroup::PicoMiddle
        | MoverGroup::PicoBar
        | MoverGroup::PicoLower
        | MoverGroup::PicoBack
        | MoverGroup::PicoGlow => {
            s.visible = done.is_some() && t.exit_s.is_none();
        }
        MoverGroup::CardGlow => {
            // `alpha: 0, scale: 1.2` over 0.45 s (intro) or 0.25 s (exit), `sineOut`.
            let flash = match (t.exit_s, done) {
                (Some(e), _) => Some(tween(e, 0.25, EaseKind::SineOut)),
                (None, Some(d)) if intro => Some(tween(d, 0.45, EaseKind::SineOut)),
                _ => None,
            };
            match flash {
                Some(p) if p < 1.0 => {
                    s.alpha = 1.0 - p;
                    s.scale = 1.0 + 0.2 * p;
                }
                _ => s.visible = false,
            }
        }
        MoverGroup::BgImage => {
            s.visible = done.is_some();
            if let (Some(d), true) = (done, intro) {
                // `FlxTween.color(backingImage, 0.6, black, white, expoOut)`.
                let v = tween(d, 0.6, EaseKind::ExpoOut);
                s.tint = Some(Color::srgb(v, v, v));
            }
            if let Some(e) = t.exit_s {
                s.offset.x = exit_offset(e, Vec2::new(SCREEN_W * 1.5 - BG_IMAGE_X, 0.0), 0.4).x;
            }
            if let Some(c) = t.confirm_s {
                s.tint = Some(if t.pico_card {
                    super::pico_card::confirm_image_color(c)
                } else {
                    confirm_image_color(c)
                });
            }
        }
        MoverGroup::BlackOverlay => {
            // Slides from `FlxG.width` to the backing image over 0.7 s (`quintOut`) and hides
            // once the backing image's colour tween is over.
            s.visible = intro && t.exit_s.is_none() && !shown_after(0.6);
            s.offset.x = (SCREEN_W - BG_IMAGE_X) * (1.0 - tween(open, 0.7, EaseKind::QuintOut));
        }
        MoverGroup::Overhang => {
            if intro {
                // 164 px bar from y -164 to -100 over 0.3 s (`quartOut`).
                s.offset.y = -64.0 * (1.0 - tween(open, 0.3, EaseKind::QuartOut));
            }
            if let Some(e) = t.exit_s {
                s.offset.y = exit_offset(e, Vec2::new(0.0, -64.0), 0.2).y;
            }
        }
        MoverGroup::HeaderText => {
            s.visible = shown_after(HUD_REVEAL_DELAY_S);
            if let Some(e) = t.exit_s {
                s.offset = exit_offset(e, Vec2::new(0.0, -172.0), 0.2);
            }
        }
        MoverGroup::LetterSort => {
            s.visible = done.is_some();
            if let Some(e) = t.exit_s {
                s.offset = exit_offset(e, Vec2::new(0.0, -175.0), 0.3);
            }
        }
        MoverGroup::Score
        | MoverGroup::Highscore
        | MoverGroup::ClearBox
        | MoverGroup::Completion => {
            s.visible = shown_after(HUD_REVEAL_DELAY_S);
            // To `x: FlxG.width` (completion: `FlxG.width * 1.05`) from their resting x.
            let (dx, speed_s) = match group {
                MoverGroup::Score => (353.0, 0.3),
                MoverGroup::Highscore => (420.0, 0.3),
                MoverGroup::ClearBox => (115.0, 0.3),
                _ => (SCREEN_W * 0.05 + 100.0, 0.315),
            };
            if let Some(e) = t.exit_s {
                s.offset = exit_offset(e, Vec2::new(dx, 0.0), speed_s);
            }
        }
        MoverGroup::AlbumArt | MoverGroup::AlbumDetails => {
            s.visible = if group == MoverGroup::AlbumArt || !intro {
                done.is_some()
            } else {
                shown_after(ALBUM_TITLE_DELAY_S)
            };
            if let Some(e) = t.exit_s {
                s.offset = exit_offset(e, Vec2::new(330.0, 0.0), 0.4);
            }
        }
        MoverGroup::DiffSprite => {
            s.visible = done.is_some();
            if let (Some(d), true) = (done, intro) {
                // `grpDifficulties` tweens from x -300 to 90 over 0.6 s (`quartOut`).
                s.offset.x = -390.0 * (1.0 - tween(d, 0.6, EaseKind::QuartOut));
            }
            if let Some(e) = t.exit_s {
                s.offset = exit_offset(e, Vec2::new(-390.0, 0.0), 0.25);
            }
        }
        MoverGroup::DiffArrows => {
            s.visible = done.is_some();
            if let Some(e) = t.exit_s {
                s.offset = exit_offset(e, Vec2::new(-400.0, 0.0), 0.26);
            }
        }
        MoverGroup::Dots => {
            // `DifficultyDot.fadeIn`/`fadeOut`: 0.5 s, `quartOut`.
            s.visible = done.is_some();
            s.alpha = match (t.exit_s.or(t.confirm_s).or(t.to_char_select_s), done) {
                (Some(e), _) => 1.0 - tween(e, 0.5, EaseKind::QuartOut),
                (None, Some(d)) => tween(d, 0.5, EaseKind::QuartOut),
                _ => 0.0,
            };
        }
        MoverGroup::ConfirmGlowDark | MoverGroup::ConfirmGlow | MoverGroup::ConfirmText => {
            let c = t.confirm_s.unwrap_or(-1.0);
            let after = c - CONFIRM_FLASH_S;
            let fade = tween(after, 0.5, EaseKind::Linear);
            s.alpha = match group {
                MoverGroup::ConfirmGlowDark if after < 0.0 => {
                    0.5 * tween(c, CONFIRM_FLASH_S, EaseKind::QuadOut)
                }
                MoverGroup::ConfirmGlowDark => 0.6,
                _ if after < 0.0 => 0.0,
                MoverGroup::ConfirmGlow => 1.0 - fade,
                _ => 1.0 - 0.6 * fade,
            };
            s.visible = c >= 0.0 && s.alpha > 0.0;
        }
    }
    s.offset.y += t.char_select_offset(char_select_distance(group));
    s
}

const SCREEN_W: f32 = crate::utils::constants::SCREEN_WIDTH;
const SCREEN_H: f32 = crate::utils::constants::SCREEN_HEIGHT;

/// `SongMenuItem.xFrames`: the capsule's x squash per 24 fps frame of its jump.
const CAPSULE_JUMP_SCALE: [f32; 7] = [1.7, 1.8, 0.85, 0.85, 0.97, 0.97, 1.0];

/// `SongMenuItem.xPosOutLerpLol`: the capsule's x (fraction of the screen) per frame of its
/// jump out.
const CAPSULE_JUMP_OUT_X: [f32; 5] = [0.245, 0.75, 0.98, 0.98, 1.2];

/// The capsule body's squash `(x, y)` `elapsed_s` into a jump.
pub(crate) fn capsule_jump_scale(elapsed_s: f32) -> [f32; 2] {
    let frame = ((elapsed_s.max(0.0) * 24.0) as usize).min(CAPSULE_JUMP_SCALE.len() - 1);
    let sx = CAPSULE_JUMP_SCALE.get(frame).copied().unwrap_or(1.0);
    [sx, 1.0 / sx]
}

/// The capsule's x `elapsed_s` into its jump out (`this.x = FlxG.width * xPosOutLerpLol[f]`).
pub(crate) fn capsule_jump_out_x(elapsed_s: f32) -> f32 {
    let frame = ((elapsed_s.max(0.0) * 24.0) as usize).min(CAPSULE_JUMP_OUT_X.len() - 1);
    SCREEN_W * CAPSULE_JUMP_OUT_X.get(frame).copied().unwrap_or(1.2)
}

/// `CapsuleText.initMove`: how far a title `overflow_px` wider than its capsule has slid,
/// `elapsed_s` after it was selected. It waits 0.6 s, then slides to its end and back (2 s each,
/// `sineInOut`) with a 0.3 s pause at both ends.
pub(crate) fn capsule_title_slide(elapsed_s: f32, overflow_px: f32) -> f32 {
    const WAIT_S: f32 = 0.6;
    const MOVE_S: f32 = 2.0;
    const PAUSE_S: f32 = 0.3;
    if elapsed_s <= WAIT_S || overflow_px <= 0.0 {
        return 0.0;
    }
    let t = (elapsed_s - WAIT_S) % (2.0 * (MOVE_S + PAUSE_S));
    let back_s = t - MOVE_S - PAUSE_S;
    let progress = if back_s < 0.0 {
        tween(t, MOVE_S, EaseKind::SineInOut)
    } else {
        1.0 - tween(back_s, MOVE_S, EaseKind::SineInOut)
    };
    overflow_px * progress
}

/// `SongMenuItem.checkClip`: width the title may use, by how many of the rank badge and the
/// favourite heart the capsule shows.
pub(crate) fn capsule_title_clip_px(has_rank: bool, favorite: bool) -> f32 {
    match (has_rank, favorite) {
        (false, false) => 290.0,
        (true, true) => 210.0,
        _ => 245.0,
    }
}

/// `SongMenuItem.textAppear`: the title's scale `elapsed_s` after it shows.
pub(crate) fn capsule_text_appear_scale(elapsed_s: f32) -> [f32; 2] {
    if elapsed_s < 1.0 / 24.0 {
        [1.7, 0.2]
    } else if elapsed_s < 3.0 / 24.0 {
        [0.4, 1.4]
    } else {
        [1.0, 1.0]
    }
}

/// A sprite that follows its [`MoverGroup`]. It remembers what [`apply_vslice_movers`] changed so
/// [`restore_vslice_movers`] can put it back.
#[derive(Component, Debug, Clone, PartialEq)]
pub(crate) struct VSliceMover {
    pub(crate) group: MoverGroup,
    applied_offset: Vec2,
    applied_scale: f32,
    /// Colour the sprite had before the mover tinted it.
    saved_color: Option<Color>,
    /// Visibility the sprite had before the mover hid it.
    saved_visibility: Option<Visibility>,
}

impl VSliceMover {
    pub(crate) fn new(group: MoverGroup) -> Self {
        Self {
            group,
            applied_offset: Vec2::ZERO,
            applied_scale: 1.0,
            saved_color: None,
            saved_visibility: None,
        }
    }
}

/// The transition clock the mover systems read (written by the Freeplay view).
#[derive(Resource, Debug, Default, Clone, Copy)]
pub(crate) struct FreeplayTransitionClock(pub(crate) FreeplayTransition);

/// Puts every mover back at rest before the Freeplay systems run.
pub(crate) fn restore_vslice_movers(
    mut movers: Query<(&mut VSliceMover, &mut Transform, Option<&mut Sprite>)>,
) {
    for (mut mover, mut tf, sprite) in &mut movers {
        if mover.applied_offset != Vec2::ZERO {
            // Flixel y points down, Bevy's up.
            tf.translation.x -= mover.applied_offset.x;
            tf.translation.y += mover.applied_offset.y;
            mover.applied_offset = Vec2::ZERO;
        }
        if mover.applied_scale != 1.0 {
            let s = mover.applied_scale;
            tf.scale.x /= s;
            tf.scale.y /= s;
            mover.applied_scale = 1.0;
        }
        if let (Some(color), Some(mut sprite)) = (mover.saved_color.take(), sprite) {
            sprite.color = color;
        }
    }
}

/// Applies the current [`mover_state`] of every mover after the Freeplay systems ran.
pub(crate) fn apply_vslice_movers(
    clock: Res<FreeplayTransitionClock>,
    mut movers: Query<(
        &mut VSliceMover,
        &mut Transform,
        &mut Visibility,
        Option<&mut Sprite>,
        Option<&mut MenuSpriteFx>,
    )>,
) {
    for (mut mover, mut tf, mut vis, sprite, fx) in &mut movers {
        let state = mover_state(mover.group, &clock.0);
        // The backing image's colour reaches its mask shader as `extraColor`.
        if mover.group == MoverGroup::BgImage
            && let Some(mut fx) = fx
        {
            let rgb = state.tint.unwrap_or(Color::WHITE).to_srgba();
            let tint = [rgb.red, rgb.green, rgb.blue];
            for filter in &mut fx.filters {
                if let SpriteFilter::AngleMask { tint: current, .. } = filter
                    && *current != tint
                {
                    *current = tint;
                }
            }
        }
        if !state.visible {
            if *vis != Visibility::Hidden {
                mover.saved_visibility = Some(*vis);
                *vis = Visibility::Hidden;
            }
            continue;
        }
        if let Some(saved) = mover.saved_visibility.take() {
            *vis = saved;
        }
        if state.offset != Vec2::ZERO {
            tf.translation.x += state.offset.x;
            tf.translation.y -= state.offset.y;
            mover.applied_offset = state.offset;
        }
        if state.scale != 1.0 && state.scale > 0.0 {
            tf.scale.x *= state.scale;
            tf.scale.y *= state.scale;
            mover.applied_scale = state.scale;
        }
        let tint = state.tint.filter(|_| mover.group != MoverGroup::BgImage);
        if let Some(mut sprite) = sprite
            && (tint.is_some() || state.alpha != 1.0)
        {
            let base = sprite.color;
            let alpha = base.alpha() * state.alpha;
            sprite.color = tint.unwrap_or(base).with_alpha(alpha);
            mover.saved_color = Some(base);
        }
    }
}
