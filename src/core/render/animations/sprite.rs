use bevy::prelude::*;

use crate::play::scene::PlayState;
use crate::play::types::PlayPhase;
use crate::utils::alphabet::AlphabetChar;
use crate::utils::ecs::set_atlas_index;

use super::controller::AnimationController;

pub struct AnimationsPlugin;

impl Plugin for AnimationsPlugin {
    fn build(&self, app: &mut App) {
        // Texture quality sync lives here so it is registered with the render helpers without a
        // separate plugin entry in `lib.rs`.
        app.add_plugins((
            crate::core::render::texture_quality::TextureQualityPlugin,
            crate::core::render::compositing::SrgbCompositingPlugin,
        ))
        .add_systems(Update, step_animations);
    }
}

pub fn step_animations(
    time: Res<Time>,
    play_state: Option<Res<PlayState>>,
    mut query: Query<(&mut AnimationController, Option<&mut Sprite>), Without<AlphabetChar>>,
) {
    if play_state
        .as_ref()
        .is_some_and(|s| matches!(s.phase, PlayPhase::Paused(_)))
    {
        return;
    }
    let elapsed_s = time.delta_secs();
    let song_pos_ms = play_state.map(|s| s.conductor.song_position_ms);

    for (mut controller, sprite_opt) in &mut query {
        let ctrl_ref: &AnimationController = &controller;
        if ctrl_ref.finished || ctrl_ref.current.is_none() {
            continue;
        }
        controller.update(elapsed_s, song_pos_ms);
        if let (Some(idx), Some(mut sprite)) = (controller.current_atlas_index(), sprite_opt) {
            set_atlas_index(&mut sprite, idx);
        }
    }
}
