use bevy::prelude::*;

use crate::animations::AnimationController;
use crate::core::render::texture_quality::{TextureLoad, load_texture};
use crate::mods::ModRegistry;
use crate::play::characters::loader::CharactersResource;
use crate::play::hud::elements::HudElement;
use crate::play::notes::NoteStyle;
use crate::play::scene::PlayState;
use crate::utils::constants::{
    COLOR_HEALTH_BAR_GREEN, COLOR_HEALTH_BAR_RED, HEALTH_BAR_BORDER_PX, HEALTH_BAR_HEIGHT,
    HEALTH_BAR_WIDTH, HEALTH_BAR_Y_RATIO_DOWNSCROLL, HEALTH_BAR_Y_RATIO_UPSCROLL, HEALTH_MAX,
    SCREEN_HEIGHT, SCREEN_WIDTH,
};
use crate::utils::ecs::{set_sprite_custom_size, set_transform_pos_scale};

use super::health_icon::{HealthIcon, spawn_health_icons, update_icon_state_and_transform};
use crate::play::camera::hud::hud_render_layer;

#[derive(Component)]
pub struct HealthBarBgVisual {
    pub bg_image: Handle<Image>,
    /// Skin `ui.bars.healthFill`: the fill takes this shape and the background is drawn over
    /// it as a border.
    pub fill_mask: Option<Handle<Image>>,
    pub size: [f32; 2],
    pub scale: f32,
    pub alpha: f32,
}

#[derive(Component)]
pub struct HealthBarFillVisual {
    pub is_player: bool,
    pub base_alpha: f32,
}

#[derive(Default)]
pub struct HealthBarStepTracker {
    last_step: Option<i32>,
}

/// The skin's health fill shape (`ui.bars.healthFill`), if any.
pub(crate) fn load_health_fill_mask(
    mods: &ModRegistry,
    style: &NoteStyle,
    asset_server: &AssetServer,
) -> Option<Handle<Image>> {
    let path = style.health_fill_asset_in(mods)?;
    Some(load_texture(
        asset_server,
        path,
        TextureLoad {
            keep_uncompressed: style.is_pixel,
            ..TextureLoad::PLAIN
        },
    ))
}

/// Fill rectangle `(x, width)` in texture pixels for one side of a masked health bar:
/// the opponent takes the left `1 - pct`, the player the rest.
pub(crate) fn masked_fill_span(tex_w: f32, pct: f32, is_player: bool) -> (f32, f32) {
    let split = tex_w * (1.0 - pct.clamp(0.0, 1.0));
    if is_player {
        (split, tex_w - split)
    } else {
        (0.0, split)
    }
}

/// The health bar background is a plain sprite whose size is read on the CPU. Pixel skins keep the
/// default sampler (as before) but are never compressed.
pub(crate) fn load_health_bar_texture(
    mods: &ModRegistry,
    style: &NoteStyle,
    asset_server: &AssetServer,
) -> Handle<Image> {
    load_texture(
        asset_server,
        style.health_bar_asset_in(mods),
        TextureLoad {
            keep_uncompressed: style.is_pixel,
            ..TextureLoad::PLAIN
        },
    )
}

pub fn spawn_health_bar(
    mods: &ModRegistry,
    commands: &mut Commands,
    chars: Option<&CharactersResource>,
    style: &NoteStyle,
    asset_server: &AssetServer,
    layouts: &mut Assets<TextureAtlasLayout>,
) {
    let bg_image = load_health_bar_texture(mods, style, asset_server);
    let bg_scale = style.health_bar.scale.max(0.01);
    let default_w = HEALTH_BAR_WIDTH * bg_scale;
    let default_h = HEALTH_BAR_HEIGHT * bg_scale;

    let bg_alpha = style.health_bar.alpha.clamp(0.0, 1.0);
    let mut bg_sprite = Sprite::from_image(bg_image.clone());
    bg_sprite.color = Color::srgba(1.0, 1.0, 1.0, bg_alpha);
    commands.spawn((
        bg_sprite,
        Transform::from_xyz(0.0, 0.0, 10.0).with_scale(Vec3::splat(bg_scale)),
        hud_render_layer(),
        HealthBarBgVisual {
            bg_image,
            fill_mask: load_health_fill_mask(mods, style, asset_server),
            size: [default_w, default_h],
            scale: bg_scale,
            alpha: bg_alpha,
        },
    ));

    let opp_color = Color::srgb_u8(
        COLOR_HEALTH_BAR_RED[0],
        COLOR_HEALTH_BAR_RED[1],
        COLOR_HEALTH_BAR_RED[2],
    );
    let ply_color = Color::srgb_u8(
        COLOR_HEALTH_BAR_GREEN[0],
        COLOR_HEALTH_BAR_GREEN[1],
        COLOR_HEALTH_BAR_GREEN[2],
    );

    let inner_w = default_w - HEALTH_BAR_BORDER_PX * 2.0;
    let inner_h = default_h - HEALTH_BAR_BORDER_PX * 2.0;

    let mut opp_sprite = Sprite::from_color(opp_color, Vec2::new(inner_w * 0.5, inner_h));
    opp_sprite.custom_size = Some(Vec2::new(inner_w * 0.5, inner_h));
    commands.spawn((
        opp_sprite,
        Transform::from_xyz(-inner_w * 0.25, 0.0, 10.1),
        hud_render_layer(),
        HealthBarFillVisual {
            is_player: false,
            base_alpha: 1.0,
        },
    ));

    let mut ply_sprite = Sprite::from_color(ply_color, Vec2::new(inner_w * 0.5, inner_h));
    ply_sprite.custom_size = Some(Vec2::new(inner_w * 0.5, inner_h));
    commands.spawn((
        ply_sprite,
        Transform::from_xyz(inner_w * 0.25, 0.0, 10.15),
        hud_render_layer(),
        HealthBarFillVisual {
            is_player: true,
            base_alpha: 1.0,
        },
    ));

    spawn_health_icons(mods, commands, chars, asset_server, layouts);
}

#[allow(clippy::too_many_arguments)]
pub fn sync_health_bar(
    time: Res<Time>,
    state: Res<PlayState>,
    mut images: ResMut<Assets<Image>>,
    mut layouts: ResMut<Assets<TextureAtlasLayout>>,
    mut step_tracker: Local<HealthBarStepTracker>,
    mut bg_query: Query<(
        &mut HealthBarBgVisual,
        &mut Sprite,
        &mut Transform,
        &mut Visibility,
    )>,
    mut fill_query: Query<
        (
            &HealthBarFillVisual,
            &mut Sprite,
            &mut Transform,
            &mut Visibility,
        ),
        Without<HealthBarBgVisual>,
    >,
    mut icons: Query<
        (
            &mut HealthIcon,
            &mut AnimationController,
            &mut Sprite,
            &mut Transform,
            &mut Visibility,
        ),
        (Without<HealthBarBgVisual>, Without<HealthBarFillVisual>),
    >,
) {
    if state.is_minimal_mode || state.critical_failure {
        return;
    }

    let hud_alpha = state.hud_alpha.clamp(0.0, 1.0);
    let hud_vis = if hud_alpha > 0.001 {
        Visibility::Visible
    } else {
        Visibility::Hidden
    };

    let dt = time.delta_secs().min(0.1);
    let cur_step = state.conductor.current_step;
    let step_hit = step_tracker.last_step != Some(cur_step);
    step_tracker.last_step = Some(cur_step);

    let downscroll = state.player_strumline.is_downscroll;
    let bg_y_flx = if downscroll {
        SCREEN_HEIGHT * HEALTH_BAR_Y_RATIO_DOWNSCROLL
    } else {
        SCREEN_HEIGHT * HEALTH_BAR_Y_RATIO_UPSCROLL
    };

    let mut bg_size = [HEALTH_BAR_WIDTH, HEALTH_BAR_HEIGHT];
    let mut fill_mask: Option<(Handle<Image>, f32)> = None;
    let element_vis = |shown: bool| {
        if shown { hud_vis } else { Visibility::Hidden }
    };
    let bg_vis = element_vis(state.hud_elements.health_bar_bg);
    let fill_vis = element_vis(state.hud_elements.health_bar);
    let element_alpha = |element| state.hud_element_alpha.get(element).unwrap_or(1.0);
    let bg_alpha = hud_alpha * element_alpha(HudElement::HealthBarBg);
    let fill_alpha = hud_alpha * element_alpha(HudElement::HealthBar);
    let icon_alpha = [
        hud_alpha * element_alpha(HudElement::IconPlayer),
        hud_alpha * element_alpha(HudElement::IconOpponent),
    ];
    for (mut bg, mut sprite, mut tf, mut vis) in &mut bg_query {
        if *vis != bg_vis {
            *vis = bg_vis;
        }
        sprite.color = Color::srgba(1.0, 1.0, 1.0, bg.alpha * bg_alpha);
        if let Some(img) = images.get(&bg.bg_image) {
            bg.size = [
                img.width() as f32 * bg.scale,
                img.height() as f32 * bg.scale,
            ];
        }
        bg_size = bg.size;
        fill_mask = bg.fill_mask.clone().map(|m| (m, bg.scale));
        // A masked fill goes under the background, which is its border.
        let z = if bg.fill_mask.is_some() { 10.2 } else { 10.0 };
        let bg_by = SCREEN_HEIGHT * 0.5 - (bg_y_flx + bg_size[1] * 0.5);
        set_transform_pos_scale(&mut tf, Vec3::new(0.0, bg_by, z), Vec3::splat(bg.scale));
    }

    let border_px = if fill_mask.is_some() {
        0.0
    } else {
        HEALTH_BAR_BORDER_PX
    };
    let inner_w = (bg_size[0] - border_px * 2.0).max(1.0);
    let inner_h = (bg_size[1] - border_px * 2.0).max(1.0);
    let bar_x_flx = (SCREEN_WIDTH - bg_size[0]) * 0.5 + border_px;
    let bar_y_flx = bg_y_flx + border_px;
    let mask_info = fill_mask.as_ref().and_then(|(handle, scale)| {
        images.get(handle).map(|img| {
            (
                handle.clone(),
                img.width() as f32,
                img.height() as f32,
                *scale,
            )
        })
    });
    let bar_by = SCREEN_HEIGHT * 0.5 - (bar_y_flx + inner_h * 0.5);

    let pct = (state.health_lerp / HEALTH_MAX).clamp(0.0, 1.0) as f32;
    let ply_w = inner_w * pct;
    let opp_w = inner_w * (1.0 - pct);

    for (fill, mut sprite, mut tf, mut vis) in &mut fill_query {
        if *vis != fill_vis {
            *vis = fill_vis;
        }
        sprite.color = sprite.color.with_alpha(fill.base_alpha * fill_alpha);
        let (w, bx) = if fill.is_player {
            (ply_w, inner_w * 0.5 - ply_w * 0.5)
        } else {
            (opp_w, -inner_w * 0.5 + opp_w * 0.5)
        };
        if let Some((handle, tex_w, tex_h, scale)) = &mask_info {
            let (x, span) = masked_fill_span(*tex_w, pct, fill.is_player);
            if sprite.image != *handle {
                sprite.image = handle.clone();
            }
            sprite.rect = Some(Rect::new(x, 0.0, x + span, *tex_h));
            let w = span * scale;
            let bx = -bg_size[0] * 0.5 + (x + span * 0.5) * scale;
            set_sprite_custom_size(&mut sprite, Some(Vec2::new(w.max(0.0), tex_h * scale)));
            let z = if fill.is_player { 10.15 } else { 10.1 };
            set_transform_pos_scale(&mut tf, Vec3::new(bx, bar_by, z), Vec3::ONE);
            continue;
        }
        if sprite.rect.is_some() {
            sprite.rect = None;
            sprite.image = Handle::default();
        }
        set_sprite_custom_size(&mut sprite, Some(Vec2::new(w.max(0.0), inner_h)));
        set_transform_pos_scale(&mut tf, Vec3::new(bx, bar_by, 10.1), Vec3::ONE);
    }

    let split_x_flx = bar_x_flx + inner_w * (1.0 - pct);
    let step_len_ms = state.conductor.step_length_ms();
    for (mut icon, mut anim, mut sprite, mut tf, mut vis) in &mut icons {
        let icon_vis = if hud_alpha > 0.001 && icon.visible {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
        if *vis != icon_vis {
            *vis = icon_vis;
        }
        let alpha = icon_alpha[usize::from(icon.player_id.min(1))];
        sprite.color = sprite.color.with_alpha(icon.base_alpha * alpha);
        if step_hit {
            icon.on_step_hit(cur_step, step_len_ms);
        }
        icon.update_bop(dt);
        update_icon_state_and_transform(
            &mut icon,
            &mut anim,
            &mut sprite,
            &mut tf,
            &mut images,
            &mut layouts,
            state.health,
            split_x_flx,
            bar_y_flx,
        );
    }
}
