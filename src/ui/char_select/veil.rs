//! Darkness between Freeplay and the character select: `BlueFade` over the whole screen and the
//! black gradient that sweeps across it. Both screens write to the same [`CharSelectVeil`], so
//! nothing shows through while one is replaced by the other.

use bevy::prelude::*;
use bevy::sprite::Anchor;

use crate::mods::ModRegistry;
use crate::play::shaders::defs::FunkinBlendMode;
use crate::play::shaders::material::FunkinSpriteMaterial;
use crate::ui::genesis_style::{flx, load_menu_image};
use crate::ui::sprite_fx::MenuSpriteFx;
use crate::utils::constants::{SCREEN_HEIGHT, SCREEN_WIDTH};

const GRADIENT_PATH: &str = "ui/freeplay/interface/transition-gradient.png";
/// Over every sprite of both screens, under the shared flash.
const Z_VEIL: f32 = 880.0;

/// State of the veil.
#[derive(Resource, Debug, Clone, PartialEq)]
pub(crate) struct CharSelectVeil {
    /// Everything black: a screen is loading behind it.
    pub(crate) covered: bool,
    /// `BlueFade.fadeVal`: 1 = plain image, 0 = black.
    pub(crate) fade: f32,
    /// Flixel y of the gradient's top, and whether it is upside down.
    pub(crate) gradient: Option<(f32, bool)>,
}

impl Default for CharSelectVeil {
    fn default() -> Self {
        Self {
            covered: false,
            fade: 1.0,
            gradient: None,
        }
    }
}

impl CharSelectVeil {
    pub(crate) fn is_active(&self) -> bool {
        *self != Self::default()
    }
}

/// What `BlueFade` multiplies the image by: it keeps the blue channel longer than the others.
pub(crate) fn blue_fade_factor(fade: f32) -> [f32; 3] {
    let fade = fade.clamp(0.0, 1.0);
    [fade * fade, fade * fade, fade]
}

#[derive(Component, Clone, Copy, PartialEq, Eq)]
pub(crate) enum VeilPart {
    Fade,
    Gradient,
    Cover,
}

pub(crate) fn tick_char_select_veil(
    mut commands: Commands,
    veil: Res<CharSelectVeil>,
    mods: Option<Res<ModRegistry>>,
    asset_server: Option<Res<AssetServer>>,
    materials: Option<Res<Assets<FunkinSpriteMaterial>>>,
    mut parts: Query<(
        Entity,
        &VeilPart,
        &mut Sprite,
        &mut Transform,
        &mut Visibility,
    )>,
) {
    if !veil.is_active() {
        for (entity, ..) in &parts {
            commands.entity(entity).despawn();
        }
        return;
    }
    let multiply = materials.is_some();
    if parts.is_empty() {
        let (Some(mods), Some(asset_server)) = (mods.as_deref(), asset_server.as_deref()) else {
            return;
        };
        // Wider than the screen, so no border shows.
        let screen = Vec2::new(SCREEN_WIDTH * 2.0, SCREEN_HEIGHT * 2.0);
        let mut fade = commands.spawn((
            Sprite::from_color(Color::BLACK, screen),
            Transform::from_xyz(0.0, 0.0, Z_VEIL),
            Visibility::Hidden,
            VeilPart::Fade,
        ));
        if multiply {
            fade.insert(MenuSpriteFx::blend(FunkinBlendMode::Multiply));
        }
        commands.spawn((
            Sprite {
                custom_size: Some(Vec2::new(SCREEN_WIDTH, SCREEN_HEIGHT)),
                ..Sprite::from_image(load_menu_image(mods, asset_server, GRADIENT_PATH))
            },
            Anchor::TOP_LEFT,
            Transform::from_xyz(0.0, 0.0, Z_VEIL + 1.0),
            Visibility::Hidden,
            VeilPart::Gradient,
        ));
        commands.spawn((
            Sprite::from_color(Color::BLACK, screen),
            Transform::from_xyz(0.0, 0.0, Z_VEIL + 2.0),
            if veil.covered {
                Visibility::Visible
            } else {
                Visibility::Hidden
            },
            VeilPart::Cover,
        ));
        return;
    }
    for (_, part, mut sprite, mut tf, mut vis) in &mut parts {
        let shown = match part {
            VeilPart::Fade => {
                let [r, g, b] = blue_fade_factor(veil.fade);
                sprite.color = if multiply {
                    Color::srgb(r, g, b)
                } else {
                    Color::BLACK.with_alpha(1.0 - g)
                };
                veil.fade < 1.0
            }
            VeilPart::Gradient => {
                if let Some((y, flipped)) = veil.gradient {
                    sprite.flip_y = flipped;
                    tf.translation = flx(0.0, y, Z_VEIL + 1.0);
                }
                veil.gradient.is_some()
            }
            VeilPart::Cover => veil.covered,
        };
        let wanted = if shown {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
        if *vis != wanted {
            *vis = wanted;
        }
    }
}
