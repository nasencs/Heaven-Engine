use bevy::ecs::world::CommandQueue;
use bevy::prelude::*;

use crate::utils::ecs::{set_sprite_color, set_visibility};

use super::judgement::Judgement;
use crate::mods::ModRegistry;
use crate::play::camera::hud::hud_render_layer;
use crate::play::characters::asset_cache::load_gpu_only_texture;
use crate::play::notes::NoteStyle;
use crate::play::scene::PlayState;
use crate::play::types::PlayPhase;
use crate::utils::easing::EaseKind;

pub const PREALLOC_RATINGS_PER_KIND: usize = 6;
pub const PREALLOC_DIGITS_PER_KIND: usize = 12;

#[derive(Debug, Clone, PartialEq)]
pub struct PopupEvent {
    pub judgement: Option<Judgement>,
    pub combo: Option<u32>,
    /// Script-defined judgement tier (`set_judgements`): its skin image (`ui.judgments.<name>`)
    /// replaces the base judgement's when the skin has one.
    pub tier: Option<String>,
}

/// How judgement popups move (`popup_style`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopupMode {
    /// V-Slice: each hit spawns a popup that jumps, falls and fades; popups stack.
    Classic,
    /// One popup at a fixed point: each hit replaces it, scales it to `pulse_scale` and back
    /// over `pulse_s`, and restarts the `hide_after_s` timer.
    Pulse,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PopupStyle {
    pub mode: PopupMode,
    /// Pulse: rating centre in screen pixels (top-left origin, y down).
    pub pos: [f32; 2],
    pub pulse_scale: f32,
    pub pulse_s: f32,
    /// Curve of the pulse from `pulse_scale` back to 1 (default `quadOut`).
    pub pulse_ease: EaseKind,
    pub hide_after_s: f32,
    /// Pulse: combo digits row, below the rating centre (screen pixels).
    pub combo_offset_y: f32,
    pub combo_spacing: f32,
}

impl Default for PopupStyle {
    fn default() -> Self {
        Self {
            mode: PopupMode::Classic,
            pos: [640.0, 160.0],
            pulse_scale: 1.2,
            pulse_s: 0.15,
            pulse_ease: EaseKind::QuadOut,
            hide_after_s: 1.5,
            combo_offset_y: 70.0,
            combo_spacing: 40.0,
        }
    }
}

/// Scale multiplier of a pulsing popup `age_s` after its hit: `peak` at the hit, going back
/// to 1 at `pulse_s` along `ease`.
pub(crate) fn pulse_scale_at(age_s: f32, pulse_s: f32, peak: f32, ease: EaseKind) -> f32 {
    if pulse_s <= 0.0 || age_s >= pulse_s {
        return 1.0;
    }
    let t = (age_s / pulse_s).clamp(0.0, 1.0);
    let remain = 1.0 - ease.eval(f64::from(t)) as f32;
    1.0 + (peak - 1.0) * remain
}

/// Screen pixels (top-left origin, y down) to HUD world coordinates (centre origin, y up).
pub(crate) fn screen_to_hud(pos: [f32; 2]) -> [f32; 2] {
    [
        pos[0] - crate::utils::constants::SCREEN_WIDTH * 0.5,
        crate::utils::constants::SCREEN_HEIGHT * 0.5 - pos[1],
    ]
}

/// Horizontal offsets of combo digits (least significant first) centred on 0.
pub(crate) fn centered_digit_offsets(len: usize, spacing: f32) -> Vec<f32> {
    let mid = (len.saturating_sub(1)) as f32 * 0.5;
    (0..len).map(|i| (mid - i as f32) * spacing).collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopupKind {
    Rating(usize),
    Digit(usize),
}

#[derive(Resource, Default, Clone)]
pub struct PopupAssets {
    pub ratings: [Option<(Handle<Image>, f32, f32, [f32; 2])>; 4],
    /// Named judgement images (skin `ui.judgments` keys beyond the four base tiers); popup
    /// kind `Rating(4 + i)`.
    pub named: Vec<(String, Handle<Image>, f32, f32, [f32; 2])>,
    pub digits: [Option<Handle<Image>>; 10],
    pub combo_scale: f32,
    pub combo_alpha: f32,
    pub combo_offset: [f32; 2],
    pub is_pixel: bool,
    pub rng_state: u32,
    pub next_z_step: u32,
}

#[derive(Component, Clone, Copy)]
pub struct PopupVisual {
    pub kind: PopupKind,
    pub active: bool,
    pub vx: f32,
    pub vy: f32,
    pub accel_y: f32,
    pub age_s: f32,
    pub delay_s: f32,
    pub fade_s: f32,
    pub base_alpha: f32,
    pub is_pixel: bool,
    pub base_scale: f32,
    pub pulse_scale: f32,
    pub pulse_s: f32,
    pub pulse_ease: EaseKind,
}

pub(super) struct PopupSpawnParams {
    pub(super) kind: PopupKind,
    pub(super) texture: Handle<Image>,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) z: f32,
    pub(super) scale: f32,
    pub(super) alpha: f32,
    pub(super) vx: f32,
    pub(super) vy: f32,
    pub(super) accel_y: f32,
    pub(super) delay_s: f32,
    pub(super) is_pixel: bool,
    pub(super) pulse_scale: f32,
    pub(super) pulse_s: f32,
    pub(super) pulse_ease: EaseKind,
}

pub fn load_popup_assets(
    mods: &ModRegistry,
    style: &NoteStyle,
    asset_server: &AssetServer,
) -> PopupAssets {
    let mut ratings: [Option<(Handle<Image>, f32, f32, [f32; 2])>; 4] = Default::default();
    for (slot, cfg) in ratings.iter_mut().zip(&style.popup.judgments) {
        if let Some(rel) = &cfg.path {
            *slot = Some((
                load_gpu_only_texture(asset_server, style.asset_path_in(mods, rel), style.is_pixel),
                cfg.scale,
                cfg.alpha,
                cfg.offset,
            ));
        }
    }
    let named = style
        .popup
        .named
        .iter()
        .filter_map(|(name, cfg)| {
            let rel = cfg.path.as_ref()?;
            Some((
                name.clone(),
                load_gpu_only_texture(asset_server, style.asset_path_in(mods, rel), style.is_pixel),
                cfg.scale,
                cfg.alpha,
                cfg.offset,
            ))
        })
        .collect();
    let digits = std::array::from_fn(|d| {
        style.popup.combo_digits[d].as_ref().map(|rel| {
            load_gpu_only_texture(asset_server, style.asset_path_in(mods, rel), style.is_pixel)
        })
    });
    PopupAssets {
        ratings,
        named,
        digits,
        combo_scale: style.popup.combo_scale,
        combo_alpha: style.popup.combo_alpha,
        combo_offset: style.popup.combo_offset,
        is_pixel: style.is_pixel,
        rng_state: 0xA5A5_5A5A,
        next_z_step: 0,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn sync_popups(
    mut commands: Commands,
    time: Res<Time>,
    mut state: ResMut<PlayState>,
    assets_opt: Option<ResMut<PopupAssets>>,
    mut pending_buf: Local<Vec<PopupEvent>>,
    mut pool: Query<(
        &mut PopupVisual,
        &mut Sprite,
        &mut Transform,
        &mut Visibility,
    )>,
) {
    // Pixel-art popups get the nearest sampler at load time (`load_popup_assets`). V-Slice
    // stops drawing the PlayState under its Game Over screen (`persistentDraw = false`), so
    // the popups go away with it rather than freezing on top.
    if (state.is_in_countdown && state.starting_song) || state.phase == PlayPhase::GameOver {
        for (mut vis, _, _, mut visibility) in &mut pool {
            if vis.active {
                vis.active = false;
                set_visibility(&mut visibility, Visibility::Hidden);
            }
        }
        state.pending_popups.clear();
        return;
    }
    if matches!(state.phase, PlayPhase::Paused(_) | PlayPhase::Ended) {
        return;
    }

    let hud_alpha = state.hud_alpha.clamp(0.0, 1.0);
    let dt = time.delta_secs();
    let mut active_any = false;
    for (mut vis, mut sprite, mut transform, mut visibility) in &mut pool {
        if !vis.active {
            continue;
        }
        vis.vy += vis.accel_y * dt;
        transform.translation.x += vis.vx * dt;
        transform.translation.y += vis.vy * dt;
        vis.age_s += dt;
        if vis.pulse_s > 0.0 {
            let k = pulse_scale_at(vis.age_s, vis.pulse_s, vis.pulse_scale, vis.pulse_ease);
            transform.scale = Vec3::new(vis.base_scale * k, vis.base_scale * k, 1.0);
        }
        let alpha = if vis.age_s >= vis.delay_s {
            let raw_t = ((vis.age_s - vis.delay_s) / vis.fade_s).clamp(0.0, 1.0);
            let t = if vis.is_pixel {
                (raw_t * 2.0).floor() * 0.5
            } else {
                raw_t
            };
            if raw_t >= 1.0 {
                vis.active = false;
                set_visibility(&mut visibility, Visibility::Hidden);
                continue;
            }
            vis.base_alpha * (1.0 - t)
        } else {
            vis.base_alpha
        };
        if hud_alpha <= 0.001 {
            set_visibility(&mut visibility, Visibility::Hidden);
        } else {
            set_visibility(&mut visibility, Visibility::Visible);
            set_sprite_color(&mut sprite, Color::srgba(1.0, 1.0, 1.0, alpha * hud_alpha));
        }
        active_any = true;
    }

    if state.pending_popups.is_empty() {
        if !active_any && let Some(mut assets) = assets_opt {
            assets.next_z_step = 0;
        }
        return;
    }

    let Some(mut assets) = assets_opt else {
        state.pending_popups.clear();
        return;
    };
    if !active_any {
        assets.next_z_step = 0;
    }
    let beat_s = (state.conductor.beat_length_ms() / 1000.0).max(0.1) as f32;
    let style = state.popup_style;
    pending_buf.clear();
    pending_buf.extend(state.pending_popups.drain(..));

    for ev in pending_buf.iter() {
        let rating = rating_for_event(&assets, ev);
        let pulse = style.mode == PopupMode::Pulse;
        if pulse && (rating.is_some() || ev.combo.is_some()) {
            // One popup at a time: the new hit replaces whatever is on screen.
            for (mut vis, _, _, mut visibility) in &mut pool {
                if vis.active {
                    vis.active = false;
                    set_visibility(&mut visibility, Visibility::Hidden);
                }
            }
        }
        if let Some((idx, tex, scale, alpha, offset)) = rating {
            let z = next_popup_z(&mut assets.next_z_step);
            let params = if pulse {
                let [x, y] = screen_to_hud(style.pos);
                PopupSpawnParams {
                    kind: PopupKind::Rating(idx),
                    texture: tex,
                    x: x + offset[0] + state.popup_offset[0],
                    y: y - offset[1] - state.popup_offset[1],
                    z,
                    scale,
                    alpha,
                    vx: 0.0,
                    vy: 0.0,
                    accel_y: 0.0,
                    delay_s: style.hide_after_s,
                    is_pixel: assets.is_pixel,
                    pulse_scale: style.pulse_scale,
                    pulse_s: style.pulse_s,
                    pulse_ease: style.pulse_ease,
                }
            } else {
                let vx = -(rng_u32(&mut assets.rng_state, 0, 10) as f32);
                let vy = rng_u32(&mut assets.rng_state, 140, 175) as f32;
                PopupSpawnParams {
                    kind: PopupKind::Rating(idx),
                    texture: tex,
                    x: -33.28 + offset[0] + state.popup_offset[0],
                    y: 96.0 - offset[1] - state.popup_offset[1],
                    z,
                    scale,
                    alpha,
                    vx,
                    vy,
                    accel_y: -550.0,
                    delay_s: beat_s,
                    is_pixel: assets.is_pixel,
                    pulse_scale: 1.0,
                    pulse_s: 0.0,
                    pulse_ease: EaseKind::QuadOut,
                }
            };
            spawn_or_reuse(&mut commands, &mut pool, params);
        }
        if let Some(combo) = ev.combo {
            let (digits, len) = split_combo_digits(combo);
            let centred = centered_digit_offsets(len, style.combo_spacing);
            for (i, &digit) in digits[..len].iter().enumerate() {
                let Some(tex) = assets.digits[digit].clone() else {
                    continue;
                };
                let z = next_popup_z(&mut assets.next_z_step);
                let params = if pulse {
                    let [x, y] = screen_to_hud([
                        style.pos[0] + centred[i],
                        style.pos[1] + style.combo_offset_y,
                    ]);
                    PopupSpawnParams {
                        kind: PopupKind::Digit(digit),
                        texture: tex,
                        x: x + assets.combo_offset[0] + state.popup_offset[0],
                        y: y - assets.combo_offset[1] - state.popup_offset[1],
                        z,
                        scale: assets.combo_scale,
                        alpha: assets.combo_alpha,
                        vx: 0.0,
                        vy: 0.0,
                        accel_y: 0.0,
                        delay_s: style.hide_after_s,
                        is_pixel: assets.is_pixel,
                        pulse_scale: style.pulse_scale,
                        pulse_s: style.pulse_s,
                        pulse_ease: style.pulse_ease,
                    }
                } else {
                    let da_loop = (i + 1) as f32;
                    let vx = rng_f32(&mut assets.rng_state, -5.0, 5.0);
                    let vy = rng_u32(&mut assets.rng_state, 130, 150) as f32;
                    let accel_y = -(rng_u32(&mut assets.rng_state, 250, 300) as f32);
                    PopupSpawnParams {
                        kind: PopupKind::Digit(digit),
                        texture: tex,
                        x: -31.0 - 36.0 * da_loop + assets.combo_offset[0] + state.popup_offset[0],
                        y: 18.0 - assets.combo_offset[1] - state.popup_offset[1],
                        z,
                        scale: assets.combo_scale,
                        alpha: assets.combo_alpha,
                        vx,
                        vy,
                        accel_y,
                        delay_s: beat_s * 2.0,
                        is_pixel: assets.is_pixel,
                        pulse_scale: 1.0,
                        pulse_s: 0.0,
                        pulse_ease: EaseKind::QuadOut,
                    }
                };
                spawn_or_reuse(&mut commands, &mut pool, params);
            }
        }
    }
}

type RatingPick = (usize, Handle<Image>, f32, f32, [f32; 2]);

/// The popup image for an event: the skin's image named after its judgement tier, else the
/// base judgement's.
fn rating_for_event(assets: &PopupAssets, ev: &PopupEvent) -> Option<RatingPick> {
    if let Some(tier) = ev.tier.as_deref()
        && let Some((i, (_, tex, scale, alpha, offset))) = assets
            .named
            .iter()
            .enumerate()
            .find(|(_, (name, ..))| name.eq_ignore_ascii_case(tier))
    {
        return Some((4 + i, tex.clone(), *scale, *alpha, *offset));
    }
    let idx = ev.judgement.and_then(judgement_index)?;
    let (tex, scale, alpha, offset) = assets.ratings[idx].clone()?;
    Some((idx, tex, scale, alpha, offset))
}

type PopupSlotMut<'w> = (
    Mut<'w, PopupVisual>,
    Mut<'w, Sprite>,
    Mut<'w, Transform>,
    Mut<'w, Visibility>,
);

fn spawn_popup_entity(
    commands: &mut Commands,
    texture: Handle<Image>,
    tf: Transform,
    color: Color,
    visibility: Visibility,
    vis: PopupVisual,
) {
    let mut sprite = Sprite::from_image(texture);
    sprite.color = color;
    commands.spawn((sprite, tf, visibility, hud_render_layer(), vis));
}

fn spawn_pool_slots(
    commands: &mut Commands,
    kind: PopupKind,
    texture: &Handle<Image>,
    scale: f32,
    alpha: f32,
    is_pixel: bool,
    count: usize,
) {
    let color = Color::srgba(1.0, 1.0, 1.0, alpha);
    let tf = Transform::from_xyz(0.0, -900.0, 11.0).with_scale(Vec3::splat(scale));
    let vis = PopupVisual {
        kind,
        active: false,
        vx: 0.0,
        vy: 0.0,
        accel_y: 0.0,
        age_s: 0.0,
        delay_s: 0.0,
        fade_s: 0.2,
        base_alpha: alpha,
        is_pixel,
        base_scale: scale,
        pulse_scale: 1.0,
        pulse_s: 0.0,
        pulse_ease: EaseKind::QuadOut,
    };
    for _ in 0..count {
        spawn_popup_entity(
            commands,
            texture.clone(),
            tf,
            color,
            Visibility::Hidden,
            vis,
        );
    }
}

pub fn spawn_popup_pool(commands: &mut Commands, assets: &PopupAssets) {
    for (idx, entry) in assets.ratings.iter().enumerate() {
        if let Some((tex, scale, alpha, _)) = entry {
            spawn_pool_slots(
                commands,
                PopupKind::Rating(idx),
                tex,
                *scale,
                *alpha,
                assets.is_pixel,
                PREALLOC_RATINGS_PER_KIND,
            );
        }
    }
    for (i, (_, tex, scale, alpha, _)) in assets.named.iter().enumerate() {
        spawn_pool_slots(
            commands,
            PopupKind::Rating(4 + i),
            tex,
            *scale,
            *alpha,
            assets.is_pixel,
            PREALLOC_RATINGS_PER_KIND,
        );
    }
    for (digit, entry) in assets.digits.iter().enumerate() {
        if let Some(tex) = entry {
            spawn_pool_slots(
                commands,
                PopupKind::Digit(digit),
                tex,
                assets.combo_scale,
                assets.combo_alpha,
                assets.is_pixel,
                PREALLOC_DIGITS_PER_KIND,
            );
        }
    }
}

fn apply_popup_slot(
    slot: PopupSlotMut<'_>,
    texture: Handle<Image>,
    tf: Transform,
    color: Color,
    next_vis: PopupVisual,
) {
    let (mut vis, mut sprite, mut transform, mut visibility) = slot;
    *vis = next_vis;
    if sprite.image.id() != texture.id() {
        sprite.image = texture;
    }
    set_sprite_color(&mut sprite, color);
    *transform = tf;
    set_visibility(&mut visibility, Visibility::Visible);
}

fn next_popup_z(step: &mut u32) -> f32 {
    let z = 11.0 + ((*step % 900) as f32) * 0.001;
    *step = step.saturating_add(1);
    z
}

pub(super) fn spawn_or_reuse(
    commands: &mut Commands,
    pool: &mut Query<(
        &mut PopupVisual,
        &mut Sprite,
        &mut Transform,
        &mut Visibility,
    )>,
    p: PopupSpawnParams,
) {
    let color = Color::srgba(1.0, 1.0, 1.0, p.alpha);
    let start_scale = p.scale * pulse_scale_at(0.0, p.pulse_s, p.pulse_scale, p.pulse_ease);
    let tf = Transform::from_xyz(p.x, p.y, p.z).with_scale(Vec3::splat(start_scale));
    let next_vis = PopupVisual {
        kind: p.kind,
        active: true,
        vx: p.vx,
        vy: p.vy,
        accel_y: p.accel_y,
        age_s: 0.0,
        delay_s: p.delay_s,
        fade_s: 0.2,
        base_alpha: p.alpha,
        is_pixel: p.is_pixel,
        base_scale: p.scale,
        pulse_scale: p.pulse_scale,
        pulse_s: p.pulse_s,
        pulse_ease: p.pulse_ease,
    };

    let mut oldest_active: Option<PopupSlotMut<'_>> = None;
    for item in pool.iter_mut() {
        if item.0.kind != p.kind {
            continue;
        }
        if !item.0.active {
            apply_popup_slot(item, p.texture, tf, color, next_vis);
            return;
        }
        let is_older = oldest_active
            .as_ref()
            .is_none_or(|cur| item.0.age_s > cur.0.age_s);
        if is_older {
            oldest_active = Some(item);
        }
    }

    if let Some(slot) = oldest_active {
        apply_popup_slot(slot, p.texture, tf, color, next_vis);
        return;
    }

    spawn_popup_entity(
        commands,
        p.texture,
        tf,
        color,
        Visibility::Visible,
        next_vis,
    );
}

fn judgement_index(j: Judgement) -> Option<usize> {
    match j {
        Judgement::Sick => Some(0),
        Judgement::Good => Some(1),
        Judgement::Bad => Some(2),
        Judgement::Shit => Some(3),
        Judgement::Miss => None,
    }
}

fn split_combo_digits(mut combo: u32) -> ([usize; 10], usize) {
    let mut out = [0usize; 10];
    let mut len = 0;
    while combo != 0 && len < 10 {
        out[len] = (combo % 10) as usize;
        len += 1;
        combo /= 10;
    }
    (out, len.max(3))
}

fn xorshift32(state: &mut u32) -> u32 {
    let mut x = *state;
    x ^= x << 13;
    x ^= x >> 17;
    x ^= x << 5;
    *state = x;
    x
}

fn rng_u32(state: &mut u32, min: u32, max: u32) -> u32 {
    let span = max.saturating_sub(min) + 1;
    min + (xorshift32(state) % span)
}

fn rng_f32(state: &mut u32, min: f32, max: f32) -> f32 {
    let t = (xorshift32(state) & 0xFFFF) as f32 / 65535.0;
    min + (max - min) * t
}

/// Swaps the popup graphics. Popups on screen finish with the old textures; idle pool slots
/// are rebuilt for the new noteskin's ratings and digits.
pub fn replace_popup_skin(world: &mut World, popups: PopupAssets) {
    // Before the song's HUD step there is no pool yet; that step reads `popup_skin`.
    if !world.contains_resource::<PopupAssets>() {
        return;
    }
    let idle: Vec<Entity> = world
        .query::<(Entity, &PopupVisual)>()
        .iter(world)
        .filter(|(_, v)| !v.active)
        .map(|(e, _)| e)
        .collect();
    for entity in idle {
        world.despawn(entity);
    }
    let mut queue = CommandQueue::default();
    {
        let mut cmds = Commands::new(&mut queue, world);
        spawn_popup_pool(&mut cmds, &popups);
    }
    queue.apply(world);
    world.insert_resource(popups);
}
