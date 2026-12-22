//! Shader effects for menu sprites, in any scene: a blend mode and filters (V-Slice's
//! `blend = ADD`, `HSVShader`, `GaussianBlurShader`, `AngleMask`, `PureColor`, `BlueFade`,
//! `VerticalFadeShader`, …) drawn by the same sprite material as gameplay sprites.
//!
//! Put [`MenuSpriteFx`] on an entity with a `Sprite`; changing it updates the material, and
//! removing it (or setting no effect) draws the sprite plainly again. With the shader plugin
//! off (`--no-shaders`) the sprite is drawn without effects.

use bevy::prelude::*;
use bevy::sprite_render::SpriteMaterial;

use crate::play::shaders::defs::{FunkinBlendMode, SpriteFilter, SpriteShaderConfig};
use crate::play::shaders::material::FunkinSpriteMaterial;

/// Blend mode and filters of a menu sprite.
#[derive(Component, Debug, Clone, PartialEq, Default)]
pub struct MenuSpriteFx {
    pub blend: FunkinBlendMode,
    /// Applied together; a later filter of the same kind replaces an earlier one.
    pub filters: Vec<SpriteFilter>,
}

impl MenuSpriteFx {
    pub fn blend(blend: FunkinBlendMode) -> Self {
        Self {
            blend,
            filters: Vec::new(),
        }
    }

    pub fn with(mut self, filter: SpriteFilter) -> Self {
        self.filters.push(filter);
        self
    }

    /// The material settings, or `None` when the sprite needs no material.
    pub fn config(&self) -> Option<SpriteShaderConfig> {
        let mut config = self
            .filters
            .iter()
            .fold(SpriteShaderConfig::default(), |config, filter| {
                config.with_filter(*filter)
            });
        config.blend_mode = self.blend;
        (config.mode_flags != 0 || config.blend_mode != FunkinBlendMode::Normal).then_some(config)
    }
}

/// Two invisible sprites that make the renderer compile the effects' pipelines (normal and ADD).
/// They compile in the background, and a sprite with effects does not draw until its own is ready:
/// spawn these on a screen before the one that needs them.
pub(crate) fn pipeline_warm_up_sprites() -> [(Sprite, MenuSpriteFx); 2] {
    [FunkinBlendMode::Normal, FunkinBlendMode::Add].map(|blend| {
        (
            Sprite::from_color(Color::WHITE.with_alpha(0.0), Vec2::ONE),
            MenuSpriteFx::blend(blend).with(SpriteFilter::Grayscale { amount: 1.0 }),
        )
    })
}

/// The material [`sync_menu_sprite_fx`] made for an entity.
#[derive(Component, Debug, Clone)]
pub struct MenuSpriteFxMaterial(Handle<FunkinSpriteMaterial>);

type ChangedFx<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static MenuSpriteFx,
        Option<&'static MenuSpriteFxMaterial>,
    ),
    (Changed<MenuSpriteFx>, With<Sprite>),
>;

/// Creates, updates and removes the materials of [`MenuSpriteFx`] sprites.
pub fn sync_menu_sprite_fx(
    mut commands: Commands,
    materials: Option<ResMut<Assets<FunkinSpriteMaterial>>>,
    changed: ChangedFx,
    mut removed: RemovedComponents<MenuSpriteFx>,
    owned: Query<(), With<MenuSpriteFxMaterial>>,
) {
    let Some(mut materials) = materials else {
        return;
    };
    for entity in removed.read() {
        if owned.contains(entity)
            && let Ok(mut entity) = commands.get_entity(entity)
        {
            entity.remove::<(SpriteMaterial<FunkinSpriteMaterial>, MenuSpriteFxMaterial)>();
        }
    }
    for (entity, fx, existing) in &changed {
        match (fx.config(), existing) {
            (None, Some(_)) => {
                commands
                    .entity(entity)
                    .remove::<(SpriteMaterial<FunkinSpriteMaterial>, MenuSpriteFxMaterial)>();
            }
            (None, None) => {}
            (Some(config), Some(MenuSpriteFxMaterial(handle))) => {
                if let Some(mut material) = materials.get_mut(handle) {
                    material.config = config;
                    material.sync_uniform();
                }
            }
            (Some(config), None) => {
                let handle = materials.add(FunkinSpriteMaterial::from_config(config, None));
                commands
                    .entity(entity)
                    .insert((SpriteMaterial(handle.clone()), MenuSpriteFxMaterial(handle)));
            }
        }
    }
}
