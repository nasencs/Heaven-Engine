use bevy::prelude::*;

use crate::animations::AnimationController;
use crate::play::scene::PlayState;
use crate::utils::constants::{HIT_WINDOW_MS, KEY_COUNT};

use super::visuals::{
    NoteVisual, NoteskinAssets, ReceptorVisual, StrumlineSkins, SustainBodyVisual, SustainEndVisual,
};
use crate::play::camera::hud::hud_render_layer;
use crate::play::notes::strum::Strumline;

/// Most note-head sprites spawned up front per strumline.
const MAX_WARM_NOTE_VISUALS: usize = 512;
/// Most sustain body + end pairs spawned up front per strumline.
const MAX_WARM_HOLD_VISUALS: usize = 256;

/// Initial pool sizes (note heads, hold pairs) for one strumline, from the densest window of
/// its chart. Pools still grow at runtime when a frame needs more sprites (see
/// `render_sync::sync_arrow_visuals`); the upper clamp only bounds what is spawned up front.
pub fn warm_pool_counts(strum: &Strumline) -> (usize, usize) {
    let window = strum.render_distance_ms() + HIT_WINDOW_MS;
    let mut note_start = 0usize;
    let mut live_notes = 0usize;
    let mut peak_notes = 0usize;
    let mut hold_ends: Vec<f64> = Vec::new();
    let mut peak_holds = 0usize;

    for (i, note) in strum.notes.iter().enumerate() {
        while note_start < i {
            if strum.notes[note_start].data.time_ms + window >= note.data.time_ms {
                break;
            }
            live_notes = live_notes.saturating_sub(1);
            note_start += 1;
        }
        live_notes += 1;
        peak_notes = peak_notes.max(live_notes);
        if note.is_hold_note() {
            hold_ends.retain(|&end_ms| end_ms >= note.data.time_ms);
            hold_ends.push(note.data.time_ms + note.data.sustain_length_ms + window);
            peak_holds = peak_holds.max(hold_ends.len());
        }
    }

    let note_cap =
        ((peak_notes as f64 * 1.25).ceil() as usize + 4).clamp(16, MAX_WARM_NOTE_VISUALS);
    let hold_cap = if peak_holds > 0 {
        ((peak_holds as f64 * 1.25).ceil() as usize + 2).clamp(8, MAX_WARM_HOLD_VISUALS)
    } else {
        0
    };
    (note_cap, hold_cap)
}

pub fn spawn_strumline_and_pools(
    commands: &mut Commands,
    state: &PlayState,
    skins: &StrumlineSkins,
) {
    for (is_player, strum) in [
        (false, &state.opponent_strumline),
        (true, &state.player_strumline),
    ] {
        spawn_strumline_side(commands, strum, skins.side(is_player), is_player);
    }
}

/// Spawns the receptors and warm note/sustain pools of one strumline with `assets`.
pub fn spawn_strumline_side(
    commands: &mut Commands,
    strum: &Strumline,
    assets: &NoteskinAssets,
    is_player: bool,
) {
    spawn_receptors(commands, strum, assets, is_player);
    let (note_cap, hold_cap) = warm_pool_counts(strum);
    spawn_note_visuals(commands, assets, is_player, note_cap);
    spawn_hold_visuals(commands, assets, is_player, hold_cap);
}

/// Adds `count` hidden note-head sprites to the pool of one strumline.
pub(super) fn spawn_note_visuals(
    commands: &mut Commands,
    assets: &NoteskinAssets,
    is_player: bool,
    count: usize,
) {
    let style = &assets.style;
    for _ in 0..count {
        let mut sprite = Sprite::from_atlas_image(
            assets.notes_texture.clone(),
            TextureAtlas {
                layout: assets.notes_layout.clone(),
                index: assets.note_frames[0].0,
            },
        );
        sprite.color = Color::srgba(1.0, 1.0, 1.0, style.notes_alpha);
        commands.spawn((
            sprite,
            Transform::from_xyz(0.0, -900.0, 14.0).with_scale(Vec3::splat(style.notes_scale)),
            Visibility::Hidden,
            hud_render_layer(),
            NoteVisual {
                is_player,
                lane: 0,
                assigned_idx: None,
                assigned_id: 0,
            },
        ));
    }
}

/// Adds `count` hidden sustain body + end sprite pairs to the pool of one strumline. Does
/// nothing when the noteskin has no sustain texture.
pub(super) fn spawn_hold_visuals(
    commands: &mut Commands,
    assets: &NoteskinAssets,
    is_player: bool,
    count: usize,
) {
    let style = &assets.style;
    if let (Some(s_tex), Some(s_layout)) = (&assets.sustain_texture, &assets.sustain_layout) {
        let (body_idx, end_idx, body_raw_w, end_raw_h) = assets.sustain_indices[0];
        for _ in 0..count {
            let mut body_sprite = Sprite::from_atlas_image(
                s_tex.clone(),
                TextureAtlas {
                    layout: s_layout.clone(),
                    index: body_idx,
                },
            );
            body_sprite.color = Color::srgba(1.0, 1.0, 1.0, style.sustains_alpha);
            commands.spawn((
                body_sprite,
                Transform::from_xyz(0.0, -900.0, 13.0)
                    .with_scale(Vec3::splat(style.sustains_scale)),
                Visibility::Hidden,
                hud_render_layer(),
                SustainBodyVisual {
                    is_player,
                    lane: 0,
                    assigned_idx: None,
                    assigned_id: 0,
                    raw_width_px: body_raw_w,
                    end_raw_h,
                },
            ));

            let mut end_sprite = Sprite::from_atlas_image(
                s_tex.clone(),
                TextureAtlas {
                    layout: s_layout.clone(),
                    index: end_idx,
                },
            );
            end_sprite.color = Color::srgba(1.0, 1.0, 1.0, style.sustains_alpha);
            commands.spawn((
                end_sprite,
                Transform::from_xyz(0.0, -900.0, 13.0)
                    .with_scale(Vec3::splat(style.sustains_scale)),
                Visibility::Hidden,
                hud_render_layer(),
                SustainEndVisual {
                    is_player,
                    lane: 0,
                    assigned_idx: None,
                    assigned_id: 0,
                    end_raw_w: body_raw_w,
                    end_raw_h,
                },
            ));
        }
    }
}

fn spawn_receptors(
    commands: &mut Commands,
    strum: &Strumline,
    assets: &NoteskinAssets,
    is_player: bool,
) {
    let style = &assets.style;
    let rec_y = strum.receptor_y();
    for lane in 0..KEY_COUNT {
        let (st, pr, cf, ch) = &assets.strum_frames[lane];
        let static_idx = st.indices.first().copied().unwrap_or(0);
        let mut anim = AnimationController::default();
        anim.add_anim_frames(
            "static",
            st.indices.clone(),
            st.offsets.clone(),
            st.rotated.clone(),
            24.0,
            true,
        );
        anim.add_anim_frames(
            "press",
            pr.indices.clone(),
            pr.offsets.clone(),
            pr.rotated.clone(),
            24.0,
            false,
        );
        anim.add_anim_frames(
            "confirm",
            cf.indices.clone(),
            cf.offsets.clone(),
            cf.rotated.clone(),
            24.0,
            false,
        );
        anim.add_anim_frames(
            "confirm-hold",
            ch.indices.clone(),
            ch.offsets.clone(),
            ch.rotated.clone(),
            24.0,
            true,
        );
        anim.play("static", true, false, 0);

        let mut sprite = Sprite::from_atlas_image(
            assets.strum_texture.clone(),
            TextureAtlas {
                layout: assets.strum_layout.clone(),
                index: static_idx,
            },
        );
        sprite.color = Color::srgba(1.0, 1.0, 1.0, style.strum_alpha);
        commands.spawn((
            sprite,
            Transform::from_xyz(strum.lane_x(lane), rec_y, 12.0)
                .with_scale(Vec3::splat(style.strum_scale * strum.strumline_scale)),
            anim,
            hud_render_layer(),
            ReceptorVisual {
                lane,
                is_player,
                last_anim_gen: 0,
            },
        ));
    }
}
