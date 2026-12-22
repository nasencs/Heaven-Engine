//! V-Slice Freeplay's new-rank animation (`rankAnimStart` → `rankDisplayNew` →
//! `rankAnimSlam`), played when Results returns with a personal best.
//!
//! Everything is a function of `r`, the seconds since `rankAnimStart` (the end of the DJ
//! intro). V-Slice draws the ranked capsule on a second camera (`rankCamera`) above a dark
//! `rankBg`; here that camera's zoom is folded into the capsule's own transform, and
//! `funnyCam` (everything else) is the menu camera.

use bevy::prelude::*;

use crate::play::hud::judgement::ClearRank;
use crate::utils::easing::EaseKind;

/// `rankDisplayNew` runs 0.5 s after the start.
pub(crate) const DISPLAY_S: f32 = 0.5;
/// The rank lands (`rankDisplayNew`'s 0.1 s timer): sound, sparks, capsule nudge.
pub(crate) const RANK_IN_S: f32 = 0.6;
/// The capsule starts falling back towards the list.
const FALL_S: f32 = 0.9;
/// `rankAnimSlam` starts: `rankBg` fades, slam sound.
pub(crate) const SLAM_S: f32 = 1.1;
/// The capsule hits the list (`rankAnimSlam`'s 0.5 s timer).
pub(crate) const IMPACT_S: f32 = 1.6;
/// The selected capsule's 0.6 s shake ends: the menu takes input and the preview plays.
pub(crate) const END_S: f32 = IMPACT_S + 0.6;

/// Size of a `SongMenuItem` (`capsule.width`/`height` at scale 0.8 and the group's width, which
/// `IntervalShake` scales its intensity by).
pub(crate) const CAPSULE_SIZE: Vec2 = Vec2::new(612.0 * 0.8, 132.0 * 0.8);

/// Where the selected capsule rests in the list (`originalPos`: `intendedX/Y` of index 1).
pub(crate) const ORIGINAL_POS: Vec2 = Vec2::new(320.488, 235.6);

/// One-off moments of the animation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RankEvent {
    /// `rankAnimStart`: the DJ starts its fist pump intro, the music goes quiet.
    Start,
    /// `rankDisplayNew` + 0.1 s: the rank sound and the sparks.
    RankIn,
    /// `rankAnimSlam`: the slam sound.
    Slam,
    /// The capsule lands: the DJ pumps, the camera shakes, the capsules wobble.
    Impact,
    /// The menu is usable again and the song preview starts.
    End,
}

const EVENTS: [(f32, RankEvent); 5] = [
    (0.0, RankEvent::Start),
    (RANK_IN_S, RankEvent::RankIn),
    (SLAM_S, RankEvent::Slam),
    (IMPACT_S, RankEvent::Impact),
    (END_S, RankEvent::End),
];

/// Events reached when the animation goes from `before_s` (exclusive, `None` = not started)
/// to `now_s` (inclusive).
pub(crate) fn events_between(before_s: Option<f32>, now_s: f32) -> Vec<RankEvent> {
    EVENTS
        .iter()
        .filter(|(at, _)| before_s.is_none_or(|b| *at > b) && *at <= now_s)
        .map(|&(_, e)| e)
        .collect()
}

fn ease(t: f32, ease: EaseKind) -> f32 {
    ease.eval(f64::from(t.clamp(0.0, 1.0))) as f32
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// How everything looks `r` seconds into the animation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct RankFrame {
    /// `rankCamera.fade`: black over the whole screen.
    pub(crate) black_alpha: f32,
    /// `rankBg` (`0xD3000000`): dims everything but the ranked capsule.
    pub(crate) dim_alpha: f32,
    /// `funnyCam.zoom` (the menu).
    pub(crate) menu_zoom: f32,
    /// `rankCamera.zoom` (the ranked capsule and the sparks).
    pub(crate) rank_zoom: f32,
    /// The ranked capsule is on `rankCamera` (above the dimming).
    pub(crate) capsule_on_rank_camera: bool,
    /// Top-left of the ranked capsule, Flixel pixels, before its shake.
    pub(crate) capsule_pos: Vec2,
    pub(crate) capsule_angle_deg: f32,
    /// Scale of the new rank badge; `None` while hidden.
    pub(crate) rank_scale: Option<f32>,
    /// The old rank (`fakeRanking`) shows.
    pub(crate) old_rank_visible: bool,
    /// `rankVignette` alpha.
    pub(crate) vignette_alpha: f32,
}

/// The frame `r` seconds into the animation; `r < 0` is before it starts (black screen).
pub(crate) fn rank_frame(r: f32) -> RankFrame {
    let center = Vec2::new(640.0, 360.0) - CAPSULE_SIZE / 2.0;
    let nudged = center + Vec2::new(-10.0, -20.0);
    let fall_to = ORIGINAL_POS + Vec2::new(-7.0, -80.0);
    let capsule_pos = if r < RANK_IN_S {
        center
    } else if r < FALL_S {
        nudged
    } else if r < IMPACT_S {
        nudged.lerp(fall_to, ease((r - FALL_S) / 1.3, EaseKind::QuartIn))
    } else {
        ORIGINAL_POS
    };
    // Newer tweens of a property win, as with overlapping `FlxTween`s.
    let rank_zoom = if r < RANK_IN_S {
        lerp(1.85, 1.8, ease(r / 0.6, EaseKind::SineIn))
    } else if r < FALL_S {
        lerp(1.3, 1.5, ease((r - RANK_IN_S) / 0.3, EaseKind::BackInOut))
    } else if r < IMPACT_S {
        lerp(1.5, 1.2, ease((r - FALL_S) / 0.8, EaseKind::BackIn))
    } else {
        lerp(0.8, 1.0, ease((r - IMPACT_S) / 1.0, EaseKind::ElasticOut))
    };
    let menu_zoom = if r < RANK_IN_S {
        lerp(1.15, 1.1, ease(r / 0.6, EaseKind::SineIn))
    } else if r < FALL_S {
        lerp(1.1, 1.05, ease((r - RANK_IN_S) / 0.3, EaseKind::ElasticOut))
    } else if r < IMPACT_S {
        lerp(1.05, 1.0, ease((r - FALL_S) / 0.8, EaseKind::SineIn))
    } else {
        lerp(0.8, 1.0, ease((r - IMPACT_S) / 0.8, EaseKind::ElasticOut))
    };
    let capsule_angle_deg = if (RANK_IN_S..SLAM_S).contains(&r) {
        -3.0 * (1.0 - ease((r - RANK_IN_S) / 0.5, EaseKind::BackOut))
    } else {
        0.0
    };
    let rank_scale = if r < DISPLAY_S {
        None
    } else {
        Some(lerp(20.0, 0.9, ((r - DISPLAY_S) / 0.1).clamp(0.0, 1.0)))
    };
    RankFrame {
        black_alpha: 1.0 - (r / 0.5).clamp(0.0, 1.0),
        dim_alpha: if r < SLAM_S {
            1.0
        } else {
            1.0 - ease((r - SLAM_S) / 0.5, EaseKind::ExpoIn)
        },
        menu_zoom: if r < 0.0 { 1.0 } else { menu_zoom },
        rank_zoom,
        capsule_on_rank_camera: r < END_S,
        capsule_pos,
        capsule_angle_deg,
        rank_scale,
        old_rank_visible: r < RANK_IN_S,
        vignette_alpha: if r < IMPACT_S {
            0.0
        } else {
            1.0 - ease((r - IMPACT_S) / 0.6, EaseKind::ExpoOut)
        },
    }
}

/// `IntervalShake`: every `interval_s` a random offset up to `intensity * width` on each axis,
/// fading with `quadOut`; `None` outside `[0, duration_s)`. `seed` picks the random sequence.
pub(crate) fn interval_shake(
    elapsed_s: f32,
    duration_s: f32,
    interval_s: f32,
    intensity: f32,
    width: f32,
    seed: u32,
) -> Option<Vec2> {
    if !(0.0..duration_s).contains(&elapsed_s) || interval_s <= 0.0 {
        return None;
    }
    // The first offset is applied after one interval.
    let step = (elapsed_s / interval_s) as u32;
    if step == 0 {
        return Some(Vec2::ZERO);
    }
    let progress = step as f32 * interval_s / duration_s;
    let current = intensity * (1.0 - ease(progress, EaseKind::QuadOut));
    let range = current * width;
    Some(Vec2::new(
        (unit_random(seed, step * 2) * 2.0 - 1.0) * range,
        (unit_random(seed, step * 2 + 1) * 2.0 - 1.0) * range,
    ))
}

/// A repeatable pseudo-random number in `[0, 1)`.
pub(crate) fn unit_random(seed: u32, n: u32) -> f32 {
    let mut x = seed
        .wrapping_mul(0x9E37_79B9)
        .wrapping_add(n.wrapping_mul(0x85EB_CA6B));
    x ^= x >> 16;
    x = x.wrapping_mul(0x7FEB_352D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846C_A68B);
    x ^= x >> 16;
    (x >> 8) as f32 / (1u32 << 24) as f32
}

/// The ranked capsule's shake offset `r` seconds in: a light one when the rank lands, a strong
/// one on impact.
pub(crate) fn selected_capsule_shake(r: f32, seed: u32) -> Vec2 {
    interval_shake(r - RANK_IN_S, 0.3, 1.0 / 30.0, 0.1, CAPSULE_SIZE.x, seed)
        .or_else(|| interval_shake(r - IMPACT_S, 0.6, 1.0 / 24.0, 0.12, CAPSULE_SIZE.x, seed))
        .unwrap_or(Vec2::ZERO)
}

/// Another capsule `distance` places away (`|index - selected| - 1`, under 5) wobbles after the
/// impact: `(shake offset, angle)`, `None` when it is not moving.
pub(crate) fn neighbour_wobble(r: f32, distance: usize, seed: u32) -> Option<(Vec2, f32)> {
    if distance >= 5 {
        return None;
    }
    let d = distance as f32;
    let t = r - IMPACT_S - d / 20.0;
    if !(0.0..0.6).contains(&t) {
        return None;
    }
    let max_angle = 10.0 - d * 2.0;
    let start_angle = (unit_random(seed, 7_919) * 2.0 - 1.0) * max_angle;
    let angle = start_angle * (1.0 - ease(t / 0.5, EaseKind::BackOut));
    let offset = interval_shake(t, 0.6, 1.0 / 24.0, 0.12 / (d + 1.0), CAPSULE_SIZE.x, seed)
        .unwrap_or(Vec2::ZERO);
    Some((offset, angle))
}

/// `funnyCam.shake(0.0045, 0.35)` on impact: a new random offset every frame.
pub(crate) fn camera_shake(r: f32, frame: u32) -> Vec2 {
    let t = r - IMPACT_S;
    if !(0.0..0.35).contains(&t) {
        return Vec2::ZERO;
    }
    let screen = Vec2::new(
        crate::utils::constants::SCREEN_WIDTH,
        crate::utils::constants::SCREEN_HEIGHT,
    );
    Vec2::new(
        (unit_random(frame, 1) * 2.0 - 1.0) * 0.0045 * screen.x,
        (unit_random(frame, 2) * 2.0 - 1.0) * 0.0045 * screen.y,
    )
}

/// `zoom`, raised as needed for the menu to cover the whole screen under a shake of `shake`
/// pixels. The impact bounces from 0.8, but V-Slice never shows a frame with the main menu
/// around Freeplay.
pub(crate) fn covering_zoom(zoom: f32, shake: Vec2) -> f32 {
    let half = Vec2::new(
        crate::utils::constants::SCREEN_WIDTH,
        crate::utils::constants::SCREEN_HEIGHT,
    ) * 0.5;
    let margin = (shake.abs() / half).max_element().clamp(0.0, 0.5);
    zoom.max(1.0 / (1.0 - margin))
}

/// Alpha that makes an ADD sprite, blended here in linear light, look like Flixel's `alpha`,
/// which is applied to sRGB values. Without it a fading flash stays bright for too long.
pub(crate) fn linear_add_alpha(alpha: f32) -> f32 {
    alpha.clamp(0.0, 1.0).powf(2.2)
}

/// `ScoringRank.getRankingFreeplayColor`.
pub(crate) fn rank_freeplay_color(rank: ClearRank) -> Color {
    let rgb = match rank {
        ClearRank::Loss => 0x6044FF,
        ClearRank::Good => 0xEF8764,
        ClearRank::Great => 0xEAF6FF,
        ClearRank::Excellent => 0xFDCB42,
        ClearRank::Perfect => 0xFF58B4,
        ClearRank::Marvelous => 0xFFB619,
    };
    Color::srgb_u8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// `rankDisplayNew`'s sound for the new rank.
pub(crate) fn rank_in_sound(rank: ClearRank) -> &'static str {
    match rank {
        ClearRank::Loss => "ui/freeplay/ranks/in/bad.ogg",
        ClearRank::Perfect | ClearRank::Marvelous => "ui/freeplay/ranks/in/perfect.ogg",
        _ => "ui/freeplay/ranks/in/normal.ogg",
    }
}
