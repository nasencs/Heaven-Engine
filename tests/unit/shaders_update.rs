use crate::mods::ModRegistry;
use crate::play::PauseOverlayCamera;
use crate::play::camera::hud::{HudCamera, OverlayCamera};
use crate::play::characters::CharacterActor;
use crate::play::characters::behavior::CompositeRtCamera;
use crate::play::scene::PlayState;
use crate::play::shaders::defs::{
    CharShaderRole, SHADER_MODE_BUILDING, SHADER_MODE_DROP_SHADOW, SHADER_MODE_RAIN_SPRITE,
    SHADER_MODE_WIGGLE,
};
use crate::play::shaders::material::FunkinSpriteMaterial;
use crate::play::shaders::rain_post::RainCameraEffect;
use crate::play::shaders::stage_blend_post::{
    MAX_STAGE_POST_OVERLAYS, StageBlendPostImages, StageBlendPostUniform, StageOverlaySlot,
    StagePostOverlayProp,
};
use crate::play::shaders::systems::{
    ManagedSpriteShader, PendingShaderCommands, ShaderScriptCommand, ShaderTargetKind,
    StageShaderRuntime,
};
use crate::play::stage::schema::StageCoordMode;
use crate::play::stage::{DynamicScriptProp, StagePropVisual};
use crate::play::types::{PlayPhase, SongEventData};
use crate::ui::{LoadingOverlayCamera, SoundTrayOverlayCamera};
use crate::utils::constants::{SCREEN_HEIGHT, SCREEN_WIDTH};
use bevy::prelude::*;

use crate::play::shaders::defs::SpriteShaderConfig;
use crate::play::shaders::systems::update::*;
use crate::play::types::PlayStateParams;

#[test]
fn building_shader_syncs_sprite_alpha_generically() {
    let mut app = App::new();
    let mut state = PlayState::new(PlayStateParams::default());
    state.phase = PlayPhase::Playing;
    state.chart.stage_id = "customModStage".to_string();

    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Image>()
        .init_asset::<Shader>()
        .init_asset::<FunkinSpriteMaterial>()
        .insert_resource(state)
        .insert_resource(ModRegistry::default())
        .init_resource::<StageShaderRuntime>()
        .init_resource::<PendingShaderCommands>()
        .add_systems(Update, update_stage_shaders);

    let handle = {
        let mut mats = app
            .world_mut()
            .resource_mut::<Assets<FunkinSpriteMaterial>>();
        mats.add(FunkinSpriteMaterial::from_config(
            SpriteShaderConfig::building(1.0),
            None,
        ))
    };

    let prop_ent = app
        .world_mut()
        .spawn((
            StagePropVisual {
                name: "lights".to_string(),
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
            },
            Sprite {
                color: Color::srgba(1.0, 1.0, 1.0, 0.25),
                ..default()
            },
            ManagedSpriteShader {
                handle: handle.clone(),
                target: ShaderTargetKind::StageProp,
                char_id: String::new(),
                prop_name: "lights".to_string(),
                aux_path: None,
            },
        ))
        .id();

    app.update();
    {
        let mats = app.world().resource::<Assets<FunkinSpriteMaterial>>();
        let mat = mats.get(&handle).expect("material exists");
        assert!((mat.config.building.alpha_shit - 0.75).abs() < 1e-6);
        assert!((mat.uniform.time_and_extra.y - 0.75).abs() < 1e-6);
    }

    app.world_mut()
        .entity_mut(prop_ent)
        .get_mut::<Sprite>()
        .expect("sprite exists")
        .color
        .set_alpha(0.5);
    app.update();
    {
        let mats = app.world().resource::<Assets<FunkinSpriteMaterial>>();
        let mat = mats.get(&handle).expect("material exists");
        assert!((mat.config.building.alpha_shit - 0.5).abs() < 1e-6);
        assert!((mat.uniform.time_and_extra.y - 0.5).abs() < 1e-6);
    }

    app.world_mut()
        .entity_mut(prop_ent)
        .get_mut::<Sprite>()
        .expect("sprite exists")
        .color
        .set_alpha(0.0);
    app.update();
    {
        let mats = app.world().resource::<Assets<FunkinSpriteMaterial>>();
        let mat = mats.get(&handle).expect("material exists");
        assert!((mat.config.building.alpha_shit - 1.0).abs() < 1e-6);
        assert!((mat.uniform.time_and_extra.y - 1.0).abs() < 1e-6);
    }
}

#[test]
fn camera_rain_advances_after_loading_and_clear_all() {
    use crate::play::shaders::systems::attach::attach_stage_and_character_shaders;
    use bevy::time::TimeUpdateStrategy;
    use std::time::Duration;

    let mut app = App::new();
    let mut state = PlayState::new(PlayStateParams::default());
    state.phase = PlayPhase::Loading;
    state.chart.stage_id = "phillyStreets".to_string();
    state.chart.song_id = "lit-up".to_string();
    state.chart.length_ms = 100_000.0;
    state.conductor.song_position_ms = 50_000.0;

    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            100,
        )))
        .init_asset::<Image>()
        .init_asset::<Shader>()
        .init_asset::<FunkinSpriteMaterial>()
        .insert_resource(state)
        .insert_resource(ModRegistry::default())
        .init_resource::<StageShaderRuntime>()
        .init_resource::<PendingShaderCommands>()
        .add_systems(
            Update,
            (
                attach_stage_and_character_shaders,
                ApplyDeferred,
                update_stage_shaders,
            )
                .chain(),
        );

    let cam = app
        .world_mut()
        .spawn((Camera2d, IsDefaultUiCamera, RainCameraEffect::default()))
        .id();

    // During Loading, stale camera rain from a previous song must be cleared.
    app.update();
    assert!(app.world().entity(cam).get::<RainCameraEffect>().is_none());

    // Queue ClearShader("all") followed by SetCameraRain (same-frame clear + setup)
    // and transition to Playing.
    {
        let mut cmds = app.world_mut().resource_mut::<PendingShaderCommands>();
        cmds.0.push(ShaderScriptCommand::ClearShader {
            target: "all".to_string(),
        });
        cmds.0.push(ShaderScriptCommand::SetCameraRain {
            scale: 3.6,
            start_intensity: 0.1,
            end_intensity: 0.3,
            color: [0.4, 0.5, 0.8],
            time_scale_decay: false,
        });
    }
    app.world_mut().resource_mut::<PlayState>().phase = PlayPhase::Playing;

    // Frame 1: attach + process pending commands (inserts RainCameraEffect).
    app.update();
    assert!(
        app.world()
            .resource::<StageShaderRuntime>()
            .rain_spec
            .is_some()
    );
    assert!(app.world().entity(cam).get::<RainCameraEffect>().is_some());

    // Frame 2: attach must NOT wipe rain_spec; RainCameraEffect updates from runtime.
    app.update();
    assert!(
        app.world()
            .resource::<StageShaderRuntime>()
            .rain_spec
            .is_some()
    );
    let fx2 = *app
        .world()
        .entity(cam)
        .get::<RainCameraEffect>()
        .expect("rain effect attached");
    assert!(
        (fx2.screen_and_scale.w - 0.2).abs() < 1e-4,
        "expected interpolated rain intensity 0.2 at 50% progress, got {}",
        fx2.screen_and_scale.w
    );

    // Frame 3: u_time must keep advancing (not frozen at initial 1.0).
    app.update();
    let fx3 = *app
        .world()
        .entity(cam)
        .get::<RainCameraEffect>()
        .expect("rain effect attached");
    assert!(
        fx3.time_and_color.x > fx2.time_and_color.x + 0.05,
        "expected rain u_time to advance: frame2={}, frame3={}",
        fx2.time_and_color.x,
        fx3.time_and_color.x
    );

    // Retry reset must preserve rain_spec so rain continues animating afterward.
    app.world_mut().resource_mut::<PlayState>().needs_reset = true;
    app.update();
    assert!(
        app.world()
            .resource::<StageShaderRuntime>()
            .rain_spec
            .is_some()
    );
    app.world_mut().resource_mut::<PlayState>().needs_reset = false;
    app.update();
    let fx_after_reset_1 = *app
        .world()
        .entity(cam)
        .get::<RainCameraEffect>()
        .expect("rain effect attached");
    app.update();
    let fx_after_reset_2 = *app
        .world()
        .entity(cam)
        .get::<RainCameraEffect>()
        .expect("rain effect attached");
    assert!(
        fx_after_reset_2.time_and_color.x > fx_after_reset_1.time_and_color.x + 0.05,
        "expected rain u_time to advance after retry reset: {} -> {}",
        fx_after_reset_1.time_and_color.x,
        fx_after_reset_2.time_and_color.x
    );
}
