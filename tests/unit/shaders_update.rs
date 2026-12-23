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
        .init_resource::<crate::play::shaders::stage_blend_mask::StageOverlayMasks>()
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
        .init_resource::<crate::play::shaders::stage_blend_mask::StageOverlayMasks>()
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

#[test]
fn shader_commands_wait_for_the_warmup_and_set_glsl_uniforms_by_name() {
    let mut app = App::new();
    let mut state = PlayState::new(PlayStateParams::default());
    state.phase = PlayPhase::Loading;
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Image>()
        .init_asset::<Shader>()
        .init_asset::<FunkinSpriteMaterial>()
        .insert_resource(state)
        .insert_resource(ModRegistry::default())
        .init_resource::<StageShaderRuntime>()
        .init_resource::<crate::play::shaders::stage_blend_mask::StageOverlayMasks>()
        .init_resource::<PendingShaderCommands>()
        .add_systems(Update, update_stage_shaders);

    let converted = crate::play::shaders::glsl::convert(
        "#pragma header\nuniform float strength;\nuniform vec2 shift;\nvoid main() { gl_FragColor = flixel_texture2D(bitmap, openfl_TextureCoordv + shift) * strength; }\n",
    )
    .expect("converts");
    let handle = {
        let mut material = FunkinSpriteMaterial::from_config(SpriteShaderConfig::default(), None);
        material.glsl = Some(std::sync::Arc::new(converted));
        app.world_mut()
            .resource_mut::<Assets<FunkinSpriteMaterial>>()
            .add(material)
    };
    app.world_mut().spawn((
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
        Sprite::default(),
        ManagedSpriteShader {
            handle: handle.clone(),
            target: ShaderTargetKind::StageProp,
            char_id: String::new(),
            prop_name: "lights".to_string(),
            aux_path: None,
        },
    ));
    let custom = |app: &App| {
        app.world()
            .resource::<Assets<FunkinSpriteMaterial>>()
            .get(&handle)
            .expect("material")
            .config
            .custom_params
    };
    {
        let mut pending = app.world_mut().resource_mut::<PendingShaderCommands>();
        pending.0.push(ShaderScriptCommand::SetShaderParam {
            target: "lights".to_string(),
            key: "shift".to_string(),
            values: [0.25, -0.5, 9.0, 9.0],
        });
        pending.0.push(ShaderScriptCommand::SetShaderParam {
            target: "lights".to_string(),
            key: "strength".to_string(),
            values: [0.75, 0.0, 0.0, 0.0],
        });
    }

    // Still loading: the commands wait.
    app.update();
    assert_eq!(custom(&app), [[0.0; 4]; 4]);
    assert_eq!(app.world().resource::<PendingShaderCommands>().0.len(), 2);

    // The loading screen's last step applies them while it still covers the stage.
    app.world_mut().resource_mut::<PlayState>().shader_warmup = true;
    app.update();
    // `strength` is the first uniform, `shift` the next two floats.
    assert_eq!(custom(&app)[0], [0.75, 0.25, -0.5, 0.0]);
    assert!(app.world().resource::<PendingShaderCommands>().0.is_empty());
}

#[test]
fn camera_effects_attach_during_the_loading_warmup() {
    use crate::play::shaders::systems::attach::attach_stage_and_character_shaders;

    let mut app = App::new();
    let mut state = PlayState::new(PlayStateParams::default());
    state.phase = PlayPhase::Loading;
    state.chart.stage_id = "phillyStreets".to_string();
    state.chart.song_id = "lit-up".to_string();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Image>()
        .init_asset::<Shader>()
        .init_asset::<FunkinSpriteMaterial>()
        .insert_resource(state)
        .insert_resource(ModRegistry::default())
        .init_resource::<StageShaderRuntime>()
        .init_resource::<crate::play::shaders::stage_blend_mask::StageOverlayMasks>()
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
    let cam = app.world_mut().spawn((Camera2d, IsDefaultUiCamera)).id();
    app.world_mut()
        .resource_mut::<PendingShaderCommands>()
        .0
        .push(ShaderScriptCommand::SetCameraRain {
            scale: 3.6,
            start_intensity: 0.1,
            end_intensity: 0.3,
            color: [0.4, 0.5, 0.8],
            time_scale_decay: false,
        });

    // Loading: nothing attaches yet.
    app.update();
    assert!(app.world().entity(cam).get::<RainCameraEffect>().is_none());

    // The loading screen's warm-up: the stage attaches under it, so the pipeline compiles
    // before the screen hides.
    app.world_mut().resource_mut::<PlayState>().shader_warmup = true;
    app.update();
    assert!(app.world().resource::<StageShaderRuntime>().attached);
    assert!(app.world().entity(cam).get::<RainCameraEffect>().is_some());
}

#[test]
fn copy_shader_gives_a_prop_the_source_config_or_clears_it() {
    let mut app = App::new();
    let mut state = PlayState::new(PlayStateParams::default());
    state.phase = PlayPhase::Playing;
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Image>()
        .init_asset::<Shader>()
        .init_asset::<FunkinSpriteMaterial>()
        .insert_resource(state)
        .insert_resource(ModRegistry::default())
        .init_resource::<StageShaderRuntime>()
        .init_resource::<crate::play::shaders::stage_blend_mask::StageOverlayMasks>()
        .init_resource::<PendingShaderCommands>()
        .add_systems(Update, update_stage_shaders);

    let spawn_prop = |app: &mut App, name: &str| {
        app.world_mut()
            .spawn((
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
                },
                Sprite::default(),
            ))
            .id()
    };
    let src = spawn_prop(&mut app, "src");
    let dst = spawn_prop(&mut app, "dst");
    let push = |app: &mut App, cmd: ShaderScriptCommand| {
        app.world_mut()
            .resource_mut::<PendingShaderCommands>()
            .0
            .push(cmd);
    };
    let config_of = |app: &App, ent: Entity| {
        let handle = app
            .world()
            .entity(ent)
            .get::<ManagedSpriteShader>()
            .map(|m| m.handle.clone())?;
        app.world()
            .resource::<Assets<FunkinSpriteMaterial>>()
            .get(&handle)
            .map(|mat| mat.config.clone())
    };

    push(
        &mut app,
        ShaderScriptCommand::SetAdjustColor {
            target: "src".to_string(),
            hue: -30.0,
            saturation: -65.0,
            brightness: -60.0,
            contrast: 10.0,
        },
    );
    app.update();
    push(
        &mut app,
        ShaderScriptCommand::CopyShader {
            from: "src".to_string(),
            to: "dst".to_string(),
        },
    );
    app.update();
    let src_cfg = config_of(&app, src).expect("source has a shader");
    assert_eq!(config_of(&app, dst), Some(src_cfg));

    // Copying from a target without a shader removes the destination's.
    push(
        &mut app,
        ShaderScriptCommand::CopyShader {
            from: "none".to_string(),
            to: "dst".to_string(),
        },
    );
    app.update();
    assert!(config_of(&app, dst).is_none());
}
