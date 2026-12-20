use std::f32::consts::FRAC_PI_2;

use bevy::prelude::*;

use crate::play::notes::modchart::{ModchartState, PlaceKind, place};
use crate::play::notes::strum::Strumline;

use crate::animations::AnimationController;
use crate::play::scene::PlayState;
use crate::utils::ecs::{set_atlas_index, set_sprite_color, set_transform_full, set_visibility};

use crate::play::notes::data::NoteDirection;
use crate::play::notes::render::{AnimClipFrames, StrumlineSkins};
use crate::play::notes::strum::HoldCoverCmd;

#[derive(Default)]
pub struct EffectsScratch {
    splashes: Vec<NoteDirection>,
    covers: Vec<HoldCoverCmd>,
}

#[derive(Component)]
pub struct NoteSplashVisual {
    pub is_player: bool,
    pub lane: usize,
    pub active: bool,
    pub rng_state: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldCoverPhase {
    Hidden,
    Start,
    Hold,
    End,
}

#[derive(Component)]
pub struct HoldCoverVisual {
    pub is_player: bool,
    pub lane: usize,
    pub phase: HoldCoverPhase,
}

pub fn sync_note_effects(
    mut state: ResMut<PlayState>,
    skin_assets: Option<Res<StrumlineSkins>>,
    mut scratch: Local<EffectsScratch>,
    mut splashes: Query<(
        &mut NoteSplashVisual,
        &mut Sprite,
        &mut AnimationController,
        &mut Transform,
        &mut Visibility,
    )>,
    mut covers: Query<
        (
            &mut HoldCoverVisual,
            &mut Sprite,
            &mut AnimationController,
            &mut Transform,
            &mut Visibility,
        ),
        Without<NoteSplashVisual>,
    >,
) {
    let Some(skins) = skin_assets else {
        return;
    };
    // Splashes only play on the player strumline; hold covers use each side's own skin.
    let assets = &skins.player;
    let style = &assets.style;
    // Screen/additive splash sheets are converted to luminance alpha at load time, before the
    // GPU-only upload (`notes::render::visuals::load_splashes`).

    for (mut vis, _, anim, _, mut visibility) in &mut splashes {
        if vis.active && anim.finished {
            vis.active = false;
            set_visibility(&mut visibility, Visibility::Hidden);
        }
    }

    scratch.splashes.clear();
    scratch
        .splashes
        .append(&mut state.player_strumline.pending_splashes);
    if style.splash_enabled && state.player_strumline.show_notesplash {
        for dir in scratch.splashes.iter().copied() {
            let variants = &assets.splash_variants[dir.index()];
            if variants.is_empty() {
                continue;
            }
            let mut picked = false;
            for (mut vis, mut sprite, mut anim, _, mut visibility) in &mut splashes {
                if !vis.active {
                    activate_splash(
                        &mut vis,
                        &mut sprite,
                        &mut anim,
                        &mut visibility,
                        dir.index(),
                        variants,
                        style.splash_fps,
                        style.splash_fps_variance,
                    );
                    picked = true;
                    break;
                }
            }
            if !picked
                && let Some((mut vis, mut sprite, mut anim, _, mut visibility)) =
                    splashes.iter_mut().next()
            {
                activate_splash(
                    &mut vis,
                    &mut sprite,
                    &mut anim,
                    &mut visibility,
                    dir.index(),
                    variants,
                    style.splash_fps,
                    style.splash_fps_variance,
                );
            }
        }
    }

    let hud_alpha = state.hud_alpha.clamp(0.0, 1.0);
    let p_strum = &state.player_strumline;
    for (vis, mut sprite, anim, mut transform, mut visibility) in &mut splashes {
        if !vis.active {
            continue;
        }
        if !style.splash_enabled || !p_strum.show_notesplash || hud_alpha <= 0.001 {
            set_visibility(&mut visibility, Visibility::Hidden);
            continue;
        }
        set_visibility(&mut visibility, Visibility::Visible);
        let anchor = receptor_anchor(&state.modchart, p_strum, true, vis.lane);
        let mod_alpha = p_strum.receptors.get(vis.lane).map_or(1.0, |r| r.mod_alpha);
        set_sprite_color(
            &mut sprite,
            Color::srgba(
                1.0,
                1.0,
                1.0,
                style.splash_alpha * mod_alpha * anchor.alpha * hud_alpha,
            ),
        );
        apply_frame_transform(
            &mut transform,
            &anim,
            anchor.pos.x,
            anchor.pos.y,
            style.splash_offset,
            style.splash_scale,
            p_strum.display_scale() * anchor.scale,
        );
    }

    for is_player in [false, true] {
        let strum = if is_player {
            &mut state.player_strumline
        } else {
            &mut state.opponent_strumline
        };
        let allow = skins.side(is_player).style.hold_cover_enabled && strum.show_notesplash;
        scratch.covers.clear();
        scratch.covers.append(&mut strum.pending_hold_covers);
        for cmd in scratch.covers.iter().copied() {
            apply_cover_cmd(is_player, allow, cmd, &mut covers);
        }
    }

    for (mut cov, mut sprite, mut anim, mut transform, mut visibility) in &mut covers {
        let style = &skins.side(cov.is_player).style;
        let strum = if cov.is_player {
            &state.player_strumline
        } else {
            &state.opponent_strumline
        };
        if !style.hold_cover_enabled || !strum.show_notesplash || hud_alpha <= 0.001 {
            cov.phase = HoldCoverPhase::Hidden;
            set_visibility(&mut visibility, Visibility::Hidden);
            continue;
        }
        if cov.phase == HoldCoverPhase::Start && anim.finished {
            cov.phase = HoldCoverPhase::Hold;
            anim.play("hold", true, false, 0);
            sync_atlas_frame(&mut sprite, &anim);
        } else if cov.phase == HoldCoverPhase::End && anim.finished {
            cov.phase = HoldCoverPhase::Hidden;
            set_visibility(&mut visibility, Visibility::Hidden);
        }
        if cov.phase == HoldCoverPhase::Hidden {
            continue;
        }
        let anchor = receptor_anchor(&state.modchart, strum, cov.is_player, cov.lane);
        let mod_alpha = strum.receptors.get(cov.lane).map_or(1.0, |r| r.mod_alpha);
        set_sprite_color(
            &mut sprite,
            Color::srgba(
                1.0,
                1.0,
                1.0,
                style.hold_cover_alpha
                    * mod_alpha
                    * anchor.alpha
                    * strum.middlescroll_alpha()
                    * hud_alpha,
            ),
        );
        apply_frame_transform(
            &mut transform,
            &anim,
            anchor.pos.x,
            anchor.pos.y + strum.receptors[cov.lane].y_offset,
            style.hold_cover_offset,
            style.hold_cover_scale,
            strum.display_scale() * anchor.scale,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn activate_splash(
    vis: &mut NoteSplashVisual,
    sprite: &mut Mut<'_, Sprite>,
    anim: &mut AnimationController,
    visibility: &mut Mut<'_, Visibility>,
    lane: usize,
    variants: &[AnimClipFrames],
    splash_fps: f32,
    splash_fps_variance: f32,
) {
    let r1 = xorshift32(&mut vis.rng_state);
    let r2 = xorshift32(&mut vis.rng_state);
    let variant_idx = (r1 as usize) % variants.len();
    let base_fps = splash_fps.max(1.0);
    let var = splash_fps_variance.round().max(0.0) as u32;
    let fps_delta = if var > 0 {
        (r2 % (var * 2 + 1)) as f32 - var as f32
    } else {
        0.0
    };
    let key = super::effect_pools::splash_clip_name(lane, variant_idx);
    anim.time_scale = (base_fps + fps_delta).max(12.0) / base_fps;
    anim.play(key.as_ref(), true, false, 0);
    sync_atlas_frame(sprite, anim);
    vis.lane = lane;
    vis.active = true;
    set_visibility(visibility, Visibility::Visible);
}

fn apply_cover_cmd(
    is_player: bool,
    allow: bool,
    cmd: HoldCoverCmd,
    covers: &mut Query<
        (
            &mut HoldCoverVisual,
            &mut Sprite,
            &mut AnimationController,
            &mut Transform,
            &mut Visibility,
        ),
        Without<NoteSplashVisual>,
    >,
) {
    let (dir, target_phase) = match cmd {
        HoldCoverCmd::Start(d) => (d, HoldCoverPhase::Start),
        HoldCoverCmd::End(d) => (d, HoldCoverPhase::End),
        HoldCoverCmd::Kill(d) => (d, HoldCoverPhase::Hidden),
    };
    for (mut cov, mut sprite, mut anim, _, mut visibility) in covers.iter_mut() {
        if cov.is_player != is_player || cov.lane != dir.index() {
            continue;
        }
        match target_phase {
            HoldCoverPhase::Start if allow => {
                cov.phase = HoldCoverPhase::Start;
                anim.play("start", true, false, 0);
                sync_atlas_frame(&mut sprite, &anim);
                set_visibility(&mut visibility, Visibility::Visible);
            }
            HoldCoverPhase::End if allow && cov.phase != HoldCoverPhase::Hidden => {
                cov.phase = HoldCoverPhase::End;
                anim.play("end", true, false, 0);
                sync_atlas_frame(&mut sprite, &anim);
            }
            _ => {
                cov.phase = HoldCoverPhase::Hidden;
                set_visibility(&mut visibility, Visibility::Hidden);
            }
        }
        break;
    }
}

fn sync_atlas_frame(sprite: &mut Mut<'_, Sprite>, anim: &AnimationController) {
    if let Some(idx) = anim.current_atlas_index() {
        set_atlas_index(sprite, idx);
    }
}

/// Where a receptor's splash / hold cover is drawn: the receptor's modchart placement while
/// a modchart is active, its plain lane position otherwise.
pub(crate) struct EffectAnchor {
    pub pos: Vec2,
    pub scale: f32,
    pub alpha: f32,
}

pub(crate) fn receptor_anchor(
    modchart: &ModchartState,
    strum: &Strumline,
    is_player: bool,
    lane: usize,
) -> EffectAnchor {
    if !modchart.is_active() {
        return EffectAnchor {
            pos: Vec2::new(strum.lane_x(lane), strum.lane_y(lane)),
            scale: 1.0,
            alpha: 1.0,
        };
    }
    let p = place(
        &strum.mod_layout(lane),
        modchart.lane(is_player, lane),
        modchart.clock,
        0.0,
        0.0,
        PlaceKind::Receptor,
    );
    EffectAnchor {
        pos: p.pos,
        scale: (p.scale.x.abs() + p.scale.y.abs()) * 0.5,
        alpha: if p.visible { p.alpha } else { 0.0 },
    }
}

fn apply_frame_transform(
    transform: &mut Mut<'_, Transform>,
    anim: &AnimationController,
    base_x: f32,
    base_y: f32,
    offset: [f32; 2],
    effect_scale: f32,
    strum_scale: f32,
) {
    let scale = effect_scale * strum_scale;
    let f_off = anim.current_frame_offset();
    let z = {
        let t: &Mut<'_, Transform> = &*transform;
        t.translation.z
    };
    let flip = anim.current_flip();
    let rot = if anim.current_frame_rotated() {
        Quat::from_rotation_z(if flip[0] ^ flip[1] {
            -FRAC_PI_2
        } else {
            FRAC_PI_2
        })
    } else {
        Quat::IDENTITY
    };
    set_transform_full(
        transform,
        Vec3::new(
            base_x + (offset[0] + f_off[0]) * scale,
            base_y + (-offset[1] + f_off[1]) * scale,
            z,
        ),
        Vec3::splat(scale),
        rot,
    );
}

fn xorshift32(state: &mut u32) -> u32 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    *state = x;
    x
}
