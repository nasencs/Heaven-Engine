pub mod custom_post;
pub mod defs;
pub mod glsl;
pub mod material;
pub mod rain_post;
pub mod stage_blend_mask;
pub mod stage_blend_post;
pub mod systems;

use bevy::asset::embedded_asset;
use bevy::core_pipeline::fullscreen_material::FullscreenMaterialPlugin;
use bevy::prelude::*;
use bevy::sprite_render::{SpriteMaterial, SpriteMaterialPlugin};

use crate::play::characters::sync_characters;
use crate::play::stage::sync_stage_props;

use custom_post::CustomCameraPostPlugin;
use material::FunkinSpriteMaterial;
use rain_post::RainCameraEffect;
use stage_blend_post::StageBlendPostPlugin;
use systems::{
    ManagedSpriteShader, PendingShaderCommands, StageShaderRuntime,
    attach_stage_and_character_shaders, ensure_character_composite_rt, sync_stage_blend_post,
    update_stage_shaders,
};

pub struct FunkinShadersPlugin {
    pub enabled: bool,
}

impl Default for FunkinShadersPlugin {
    fn default() -> Self {
        Self { enabled: true }
    }
}

fn drain_disabled_shader_queues(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut state: ResMut<crate::play::scene::PlayState>,
    mut pending_cmds: ResMut<PendingShaderCommands>,
    mut runtime: ResMut<StageShaderRuntime>,
    mut actors: Query<&mut crate::play::characters::CharacterActor>,
) {
    if state.phase == crate::play::types::PlayPhase::Loading {
        return;
    }
    state.pending_shader_events.clear();
    pending_cmds.0.clear();
    for mut actor in &mut actors {
        if actor.mirror_of.is_some() {
            continue;
        }
        if !actor.piece_entities.is_empty()
            && actor.data.effective_atlas_settings().use_render_texture
            && actor.composite_rt.is_none()
        {
            ensure_character_composite_rt(&mut actor, &mut commands, &mut images, &mut runtime);
        }
    }
}

type ExitShaderCamerasQuery<'w, 's> = Query<
    'w,
    's,
    Entity,
    (
        With<Camera2d>,
        Or<(
            With<RainCameraEffect>,
            With<stage_blend_post::StageBlendPostUniform>,
            With<stage_blend_post::StageBlendPostImages>,
            With<custom_post::CustomCameraPost>,
            With<custom_post::CustomCameraPostShader>,
            With<custom_post::CustomCameraPostUniform>,
        )>,
    ),
>;

fn cleanup_stage_shaders_when_exited(
    mut commands: Commands,
    mut pending_cmds: ResMut<PendingShaderCommands>,
    mut runtime: ResMut<StageShaderRuntime>,
    managed: Query<Entity, With<ManagedSpriteShader>>,
    overlays: Query<Entity, With<stage_blend_post::StagePostOverlayProp>>,
    cameras: ExitShaderCamerasQuery,
    mask_cameras: Query<Entity, With<stage_blend_mask::StageOverlayMaskCamera>>,
    mut masks: ResMut<stage_blend_mask::StageOverlayMasks>,
) {
    for entity in &mask_cameras {
        commands.entity(entity).despawn();
    }
    if !mask_cameras.is_empty() {
        *masks = stage_blend_mask::StageOverlayMasks::default();
    }
    if !runtime.attached
        && runtime.rain_spec.is_none()
        && runtime.stage_id.is_empty()
        && runtime.song_id.is_empty()
        && pending_cmds.0.is_empty()
        && cameras.is_empty()
        && managed.is_empty()
        && overlays.is_empty()
    {
        return;
    }
    pending_cmds.0.clear();
    runtime.attached = false;
    runtime.reset_for_stage("", "");
    for cam_entity in &cameras {
        commands.entity(cam_entity).remove::<(
            RainCameraEffect,
            stage_blend_post::StageBlendPostUniform,
            stage_blend_post::StageBlendPostImages,
            custom_post::CustomCameraPost,
            custom_post::CustomCameraPostShader,
            custom_post::CustomCameraPostUniform,
        )>();
    }
    for ent in &overlays {
        commands
            .entity(ent)
            .remove::<stage_blend_post::StagePostOverlayProp>();
    }
    for ent in &managed {
        commands
            .entity(ent)
            .remove::<(SpriteMaterial<FunkinSpriteMaterial>, ManagedSpriteShader)>();
    }
}

impl Plugin for FunkinShadersPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<PendingShaderCommands>()
            .init_resource::<StageShaderRuntime>()
            .init_resource::<stage_blend_mask::StageOverlayMasks>();

        if !self.enabled {
            app.add_systems(
                Update,
                (
                    drain_disabled_shader_queues
                        .run_if(crate::ui::in_play_scene)
                        .run_if(crate::play::plugin::play_not_paused),
                    cleanup_stage_shaders_when_exited.run_if(not(crate::ui::in_play_scene)),
                ),
            );
            return;
        }

        embedded_asset!(app, "funkin_sprite.wesl");
        embedded_asset!(app, "funkin_rain_post.wesl");
        embedded_asset!(app, "funkin_stage_blend_post.wesl");

        app.add_plugins((
            SpriteMaterialPlugin::<FunkinSpriteMaterial>::default(),
            FullscreenMaterialPlugin::<RainCameraEffect>::default(),
            StageBlendPostPlugin,
            CustomCameraPostPlugin,
        ))
        .add_systems(
            Update,
            (
                (
                    attach_stage_and_character_shaders,
                    ApplyDeferred,
                    update_stage_shaders,
                    stage_blend_mask::sync_stage_overlay_masks,
                    sync_stage_blend_post,
                )
                    .chain()
                    .after(sync_stage_props)
                    .after(sync_characters)
                    .run_if(crate::ui::in_play_scene)
                    .run_if(crate::play::plugin::play_not_paused),
                cleanup_stage_shaders_when_exited.run_if(not(crate::ui::in_play_scene)),
            ),
        )
        .add_systems(
            PostUpdate,
            stage_blend_mask::follow_stage_camera_with_masks
                .before(bevy::transform::TransformSystems::Propagate),
        );
    }
}
