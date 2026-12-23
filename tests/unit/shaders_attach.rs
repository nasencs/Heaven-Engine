use crate::mods::ModRegistry;
use crate::play::PauseOverlayCamera;
use crate::play::camera::hud::{HudCamera, OverlayCamera};
use crate::play::characters::CharacterActor;
use crate::play::characters::behavior::{
    COMPOSITE_RT_SIZE, CompositeRenderTarget, CompositeRtCamera, compute_composite_rt_dimensions,
};
use crate::play::characters::spawn::CharacterPartVisual;
use crate::play::scene::PlayState;
use crate::play::shaders::defs::{FunkinBlendMode, SpriteShaderConfig};
use crate::play::shaders::material::FunkinSpriteMaterial;
use crate::play::shaders::rain_post::RainCameraEffect;
use crate::play::shaders::stage_blend_post::{StagePostOverlayKind, StagePostOverlayProp};
use crate::play::shaders::systems::{ManagedSpriteShader, ShaderTargetKind, StageShaderRuntime};
use crate::play::stage::schema::stage_layer_z;
use crate::play::stage::{
    DynamicScriptProp, StageCompositeProp, StageCompositeQuad, StageInitialBlend, StagePropVisual,
};
use crate::play::types::PlayPhase;
use crate::ui::{LoadingOverlayCamera, SoundTrayOverlayCamera};
use bevy::camera::RenderTarget;
use bevy::camera::visibility::RenderLayers;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::sprite_render::SpriteMaterial;

use crate::animations::AtlasSettings;
use crate::play::shaders::systems::PendingShaderCommands;
use crate::play::shaders::systems::attach::*;
use crate::play::shaders::systems::update::{sync_stage_blend_post, update_stage_shaders};
use crate::play::stage::schema::StageCoordMode;
use crate::play::types::PlayStateParams;
use std::collections::HashMap;

fn test_prop_visual(name: &str) -> StagePropVisual {
    StagePropVisual {
        name: name.to_string(),
        base_position: [0.0, 0.0],
        base_scale: [1.0, 1.0],
        scroll_factor: [1.0, 1.0],
        base_flip: [false, false],
        base_angle_deg: 0.0,
        z_layer: 0.0,
        visible: true,
        coord_mode: StageCoordMode::Center,
        raw_size: [100.0, 100.0],
        velocity: [0.0, 0.0],
        acceleration: [0.0, 0.0],
        repeat: [false, false],
        custom_affine: None,
        overlay: false,
    }
}

#[test]
fn shader_systems_have_disjoint_ecs_queries() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Image>()
        .init_asset::<Shader>()
        .init_asset::<FunkinSpriteMaterial>()
        .insert_resource(PlayState::new(PlayStateParams::default()))
        .insert_resource(ModRegistry::default())
        .init_resource::<StageShaderRuntime>()
        .init_resource::<PendingShaderCommands>()
        .init_resource::<crate::play::shaders::stage_blend_mask::StageOverlayMasks>()
        .add_systems(
            Update,
            (
                attach_stage_and_character_shaders,
                update_stage_shaders,
                crate::play::shaders::stage_blend_mask::sync_stage_overlay_masks,
                sync_stage_blend_post,
            ),
        )
        .add_systems(
            PostUpdate,
            crate::play::shaders::stage_blend_mask::follow_stage_camera_with_masks,
        );
    app.update();
}

#[test]
fn stage_initial_blend_applies_post_and_forward_modes_before_removal() {
    let mut app = App::new();
    let mut state = PlayState::new(PlayStateParams::default());
    state.phase = PlayPhase::Playing;
    state.chart.stage_id = "test_stage".to_string();

    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Image>()
        .init_asset::<Shader>()
        .init_asset::<FunkinSpriteMaterial>()
        .insert_resource(state)
        .insert_resource(ModRegistry::default())
        .init_resource::<StageShaderRuntime>()
        .init_resource::<PendingShaderCommands>()
        .add_systems(Update, attach_stage_and_character_shaders);

    let ov = app
        .world_mut()
        .spawn((test_prop_visual("ov"), StageInitialBlend("overlay".into())))
        .id();
    let hl = app
        .world_mut()
        .spawn((
            test_prop_visual("hl"),
            StageInitialBlend("hard_light".into()),
        ))
        .id();
    let sa = app
        .world_mut()
        .spawn((test_prop_visual("sa"), StageInitialBlend("srgb_add".into())))
        .id();
    let add = app
        .world_mut()
        .spawn((test_prop_visual("add"), StageInitialBlend("add".into())))
        .id();
    let mult = app
        .world_mut()
        .spawn((
            test_prop_visual("mult"),
            StageInitialBlend("multiply".into()),
        ))
        .id();
    let scr = app
        .world_mut()
        .spawn((test_prop_visual("scr"), StageInitialBlend("screen".into())))
        .id();
    let norm = app
        .world_mut()
        .spawn((test_prop_visual("norm"), StageInitialBlend("normal".into())))
        .id();

    app.update();

    let world = app.world();
    for ent in [ov, hl, sa, add, mult, scr, norm] {
        assert!(!world.entity(ent).contains::<StageInitialBlend>());
    }
    assert_eq!(
        world
            .entity(ov)
            .get::<StagePostOverlayProp>()
            .map(|p| p.kind),
        Some(StagePostOverlayKind::Overlay)
    );
    assert_eq!(
        world
            .entity(hl)
            .get::<StagePostOverlayProp>()
            .map(|p| p.kind),
        Some(StagePostOverlayKind::HardLight)
    );
    assert_eq!(
        world
            .entity(sa)
            .get::<StagePostOverlayProp>()
            .map(|p| p.kind),
        Some(StagePostOverlayKind::SrgbAdd)
    );
    assert!(!world.entity(ov).contains::<ManagedSpriteShader>());

    let mats = world.resource::<Assets<FunkinSpriteMaterial>>();
    for (ent, expected) in [
        (add, FunkinBlendMode::Add),
        (mult, FunkinBlendMode::Multiply),
        (scr, FunkinBlendMode::Screen),
    ] {
        assert!(!world.entity(ent).contains::<StagePostOverlayProp>());
        let managed = world
            .entity(ent)
            .get::<ManagedSpriteShader>()
            .expect("forward blend prop should attach ManagedSpriteShader");
        assert_eq!(
            mats.get(&managed.handle).map(|m| m.config.blend_mode),
            Some(expected)
        );
    }
    assert!(!world.entity(norm).contains::<StagePostOverlayProp>());
    assert!(!world.entity(norm).contains::<ManagedSpriteShader>());
}

#[test]
fn stage_composite_rt_size_uses_scaled_bounds_and_fallback() {
    let mut comp = StageCompositeProp {
        atlas_dir: None,
        textures: Vec::new(),
        clips: HashMap::new(),
        bounds_min: [0.0, 0.0],
        bounds_size: [400.0, 500.0],
        atlas_settings: AtlasSettings::default(),
        stage_matrix: None,
        piece_entities: Vec::new(),
        composite_rt: None,
    };
    assert_eq!(
        compute_stage_composite_rt_size(&comp, [1.5, 2.0]),
        [728, 1128]
    );
    assert_eq!(
        compute_stage_composite_rt_size(&comp, [0.0, 1.0]),
        [COMPOSITE_RT_SIZE, COMPOSITE_RT_SIZE]
    );
    comp.bounds_size = [-10.0, f32::NAN];
    assert_eq!(
        compute_stage_composite_rt_size(&comp, [1.0, 1.0]),
        [COMPOSITE_RT_SIZE, COMPOSITE_RT_SIZE]
    );
}
