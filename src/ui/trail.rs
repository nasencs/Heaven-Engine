//! Ghost copies of a sprite's recent frames (Flixel's `FlxTrail`), as V-Slice Freeplay draws
//! behind a capsule that gets a new rank.

// Nothing outside the tests builds these yet: the V-Slice Freeplay view will. `expect` fails
// the build once everything is in use.
#![cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "used by the V-Slice Freeplay view, not written yet"
    )
)]

use std::collections::VecDeque;

use bevy::prelude::*;

use crate::play::shaders::defs::FunkinBlendMode;
use crate::ui::sprite_fx::MenuSpriteFx;

/// Records where `target` was every `delay_s` and draws ghosts of those frames as children of
/// this entity (give it an identity `Transform`). Ghost `i` shows the frame `i` records ago.
#[derive(Component, Debug, Clone)]
pub struct SpriteTrail {
    pub target: Entity,
    pub delay_s: f32,
    /// Alpha of each ghost, newest first, before [`Self::alpha`] (see [`flx_trail_alphas`]).
    pub ghost_alphas: Vec<f32>,
    /// Alpha of the whole trail (tweened to fade it out).
    pub alpha: f32,
    /// Tint of the ghosts; its alpha is ignored.
    pub color: Color,
    pub blend: FunkinBlendMode,
    /// Added to the recorded depth of each ghost (negative draws it behind the target).
    pub z_offset: f32,
    counter_s: f32,
    history: VecDeque<GhostFrame>,
    ghosts: Vec<Entity>,
}

impl SpriteTrail {
    /// `FlxTrail(target, null, length, delay, alpha, diff)`.
    pub fn new(target: Entity, length: usize, delay_s: f32, alpha: f32, diff: f32) -> Self {
        Self {
            target,
            delay_s: delay_s.max(0.0),
            ghost_alphas: flx_trail_alphas(length, alpha, diff),
            alpha: 1.0,
            color: Color::WHITE,
            blend: FunkinBlendMode::Normal,
            z_offset: 0.0,
            counter_s: 0.0,
            history: VecDeque::new(),
            ghosts: Vec::new(),
        }
    }
}

/// Ghost alphas of an `FlxTrail`: `alpha`, then `diff` less for each older ghost. A ghost
/// that would reach 0 or less is killed in Flixel, but the trail's alpha tween revives it at
/// full alpha (`FlxSpriteGroup` sets a zero alpha to `1 / factor`), so it counts as 1.
pub fn flx_trail_alphas(length: usize, alpha: f32, diff: f32) -> Vec<f32> {
    (0..length)
        .map(|i| {
            let value = (alpha - diff * i as f32).min(1.0);
            if value <= 0.0 { 1.0 } else { value }
        })
        .collect()
}

#[derive(Debug, Clone)]
struct GhostFrame {
    transform: Transform,
    image: Handle<Image>,
    atlas: Option<TextureAtlas>,
    rect: Option<Rect>,
    custom_size: Option<Vec2>,
    flip_x: bool,
    flip_y: bool,
}

/// Records target frames and places the ghosts.
pub fn update_sprite_trails(
    time: Res<Time>,
    mut commands: Commands,
    mut trails: Query<(Entity, &mut SpriteTrail)>,
    targets: Query<(&Sprite, &GlobalTransform), Without<TrailGhost>>,
    mut ghosts: Query<(&mut Sprite, &mut Transform), With<TrailGhost>>,
) {
    let dt = time.delta_secs();
    for (entity, mut trail) in &mut trails {
        trail.counter_s += dt;
        if trail.counter_s >= trail.delay_s && !trail.ghost_alphas.is_empty() {
            trail.counter_s = 0.0;
            if let Ok((sprite, global)) = targets.get(trail.target) {
                let frame = GhostFrame {
                    transform: global.compute_transform(),
                    image: sprite.image.clone(),
                    atlas: sprite.texture_atlas.clone(),
                    rect: sprite.rect,
                    custom_size: sprite.custom_size,
                    flip_x: sprite.flip_x,
                    flip_y: sprite.flip_y,
                };
                trail.history.push_front(frame);
                let length = trail.ghost_alphas.len();
                trail.history.truncate(length);
            }
        }
        let tint = trail.color.to_srgba();
        for i in 0..trail.history.len() {
            let Some(frame) = trail.history.get(i) else {
                continue;
            };
            let alpha = trail.ghost_alphas.get(i).copied().unwrap_or(0.0) * trail.alpha;
            let color = Color::srgba(tint.red, tint.green, tint.blue, alpha.clamp(0.0, 1.0));
            let (sprite, mut tf) = frame.ghost(color);
            tf.translation.z += trail.z_offset;
            match trail.ghosts.get(i) {
                Some(&ghost) => {
                    if let Ok((mut ghost_sprite, mut ghost_tf)) = ghosts.get_mut(ghost) {
                        *ghost_sprite = sprite;
                        *ghost_tf = tf;
                    }
                }
                None => {
                    let fx = MenuSpriteFx::blend(trail.blend);
                    let ghost = commands.spawn((TrailGhost, sprite, tf, fx)).id();
                    commands.entity(entity).add_child(ghost);
                    trail.ghosts.push(ghost);
                }
            }
        }
    }
}

impl GhostFrame {
    fn ghost(&self, color: Color) -> (Sprite, Transform) {
        let sprite = Sprite {
            image: self.image.clone(),
            texture_atlas: self.atlas.clone(),
            rect: self.rect,
            custom_size: self.custom_size,
            flip_x: self.flip_x,
            flip_y: self.flip_y,
            color,
            ..Default::default()
        };
        (sprite, self.transform)
    }
}

/// A ghost sprite of a [`SpriteTrail`].
#[derive(Component, Debug, Clone, Copy)]
pub struct TrailGhost;
