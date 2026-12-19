use bevy::prelude::*;

use crate::mods::ModRegistry;
use crate::play::characters::{CharacterActor, CharacterRole};
use crate::play::scene::PlayState;
use crate::play::shaders::systems::StageShaderRuntime;
use crate::utils::constants::{SCREEN_HEIGHT, SCREEN_WIDTH};

use super::loader::{StageResource, load_stage_resource};
use super::schema::StageCharacterSlot;
use super::sync::{
    DynamicScriptProp, StageCompositePiece, StageCompositeProp, StageCompositeQuad,
    StagePropVisual, StageSyncState, spawn_stage_props,
};

/// Swaps the active stage at runtime: loads `stage_id`, replaces stage prop entities,
/// updates camera defaults, stage prop script state, and character stage slots.
///
/// On failure (empty id or load error), leaves the live stage untouched and returns `Err`.
// Shared by a Bevy system (hot-reload) and a world command (`swap_stage`): it takes the queries
// both already hold instead of a `SystemParam` only one of them could build.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn swap_stage_runtime(
    stage_id: &str,
    commands: &mut Commands,
    mods: &ModRegistry,
    asset_server: &AssetServer,
    mut_layouts: &mut Assets<TextureAtlasLayout>,
    mut_images: &mut Assets<Image>,
    state: &mut PlayState,
    stage_sync: &mut StageSyncState,
    stage_res: Option<&mut StageResource>,
    shader_runtime: Option<&mut StageShaderRuntime>,
    stage_props: &Query<
        '_,
        '_,
        (Entity, Option<&'static StageCompositeProp>),
        (With<StagePropVisual>, Without<DynamicScriptProp>),
    >,
    stage_quads: &Query<'_, '_, Entity, With<StageCompositeQuad>>,
    stage_pieces: &Query<'_, '_, Entity, With<StageCompositePiece>>,
    actors: &mut Query<'_, '_, (Entity, &'static mut CharacterActor)>,
) -> Result<String, String> {
    let trimmed = stage_id.trim();
    if trimmed.is_empty() {
        return Err("stage_id cannot be empty".to_string());
    }

    let new_stage = load_stage_resource(mods, trimmed, asset_server, mut_layouts, mut_images)?;

    for (entity, comp_opt) in stage_props {
        if let Some(comp) = comp_opt {
            comp.despawn_composite_rt(commands);
        }
        commands.entity(entity).despawn();
    }
    for entity in stage_quads {
        commands.entity(entity).despawn();
    }
    for entity in stage_pieces {
        commands.entity(entity).despawn();
    }

    state.camera.stage_zoom = f64::from(new_stage.camera_zoom);
    if state.camera.follow_point == [0.0, 0.0] {
        state.camera.follow_point = [
            f64::from(SCREEN_WIDTH) * 0.5,
            f64::from(SCREEN_HEIGHT) * 0.5,
        ];
    }
    state.chart.stage_id = trimmed.to_string();

    state.script_prop_positions.clear();
    state.script_prop_scales.clear();
    state.script_prop_angles.clear();
    state.script_prop_alphas.clear();
    for prop in &new_stage.props {
        state
            .script_prop_positions
            .insert(prop.data.name.clone(), prop.data.position);
        state
            .script_prop_scales
            .insert(prop.data.name.clone(), prop.data.scale);
        state
            .script_prop_angles
            .insert(prop.data.name.clone(), prop.data.angle);
        state
            .script_prop_alphas
            .insert(prop.data.name.clone(), prop.data.opacity);
    }

    for (_, mut actor) in actors.iter_mut() {
        actor.slot = match actor.role {
            CharacterRole::Spectator => new_stage.characters.spectator.clone(),
            CharacterRole::Opponent => new_stage.characters.opponent.clone(),
            CharacterRole::Player => new_stage.characters.player.clone(),
            CharacterRole::Other => StageCharacterSlot::default(),
        };
        actor.recompute_camera_focus();
    }

    stage_sync.last_step = None;
    spawn_stage_props(commands, &new_stage);

    if let Some(sr) = stage_res {
        *sr = new_stage;
    } else {
        commands.insert_resource(new_stage);
    }
    if let Some(shaders) = shader_runtime {
        shaders.attached = false;
    }

    Ok(trimmed.to_string())
}
