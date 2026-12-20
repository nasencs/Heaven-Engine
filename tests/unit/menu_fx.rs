use std::sync::Arc;
use std::time::Duration;

use bevy::prelude::*;
use bevy::sprite_render::SpriteMaterial;
use bevy::time::TimeUpdateStrategy;

use crate::play::shaders::defs::{
    FunkinBlendMode, SHADER_MODE_ANGLE_MASK, SHADER_MODE_BLUE_FADE, SHADER_MODE_FADE_BOTTOM,
    SHADER_MODE_FADE_TOP, SHADER_MODE_GAUSSIAN_BLUR, SHADER_MODE_HSV, SHADER_MODE_PURE_COLOR,
    SpriteFilter,
};
use crate::play::shaders::material::{FunkinSpriteMaterial, FunkinSpriteUniform};
use crate::ui::results::sprites::FlxSparrow;
use crate::ui::sprite_fx::{MenuSpriteFx, sync_menu_sprite_fx};
use crate::ui::trail::{SpriteTrail, TrailGhost, flx_trail_alphas, update_sprite_trails};
use crate::ui::tween::{
    CharSelectExitMover, ExitMover, FlxTween, FlxTweenProp, FlxTweens,
    start_char_select_exit_movers, start_exit_movers, step_flx_tweens,
};
use crate::utils::easing::EaseKind;

fn fade(top: bool, bottom: bool) -> SpriteFilter {
    SpriteFilter::VerticalFade {
        top,
        bottom,
        threshold: 0.3,
        spread: 0.2,
    }
}

#[test]
fn menu_sprite_effects_combine_filters_and_a_blend_mode() {
    assert_eq!(MenuSpriteFx::default().config(), None);

    let glow = MenuSpriteFx::blend(FunkinBlendMode::Add)
        .with(SpriteFilter::GaussianBlur { amount: 1.0 })
        .with(SpriteFilter::Hsv {
            hue: 1.0,
            saturation: 0.5,
            value: 1.0,
        });
    let config = glow.config().unwrap();
    assert_eq!(config.blend_mode, FunkinBlendMode::Add);
    assert_eq!(
        config.mode_flags,
        SHADER_MODE_GAUSSIAN_BLUR | SHADER_MODE_HSV
    );
    assert_eq!(config.filter.blur_amount, 1.0);
    assert_eq!(config.filter.hsv, [1.0, 0.5, 1.0]);

    // A blend mode alone still needs the material.
    assert!(MenuSpriteFx::blend(FunkinBlendMode::Add).config().is_some());

    // A later vertical fade replaces which edges fade.
    let edges = MenuSpriteFx::default()
        .with(fade(true, true))
        .with(fade(false, true))
        .config()
        .unwrap();
    assert_eq!(edges.mode_flags, SHADER_MODE_FADE_BOTTOM);
}

#[test]
fn vslice_menu_shader_settings_reach_the_uniform() {
    let config = MenuSpriteFx::default()
        .with(SpriteFilter::AngleMask {
            end_x_px: 90.0,
            tint: [0.5, 0.25, 1.0],
        })
        .with(SpriteFilter::PureColor {
            color: [1.0, 0.0, 0.0, 0.5],
        })
        .with(SpriteFilter::BlueFade { amount: 0.25 })
        .with(fade(true, false))
        .config()
        .unwrap();
    assert_eq!(
        config.mode_flags,
        SHADER_MODE_ANGLE_MASK
            | SHADER_MODE_PURE_COLOR
            | SHADER_MODE_BLUE_FADE
            | SHADER_MODE_FADE_TOP
    );
    let uniform = FunkinSpriteUniform::from_config(&config, 0.0, false, false);
    assert_eq!(uniform.flags.x, config.mode_flags);
    assert_eq!(uniform.filter_2, Vec4::new(90.0, 0.5, 0.25, 1.0));
    assert_eq!(uniform.filter_3, Vec4::new(1.0, 0.0, 0.0, 0.5));
    assert_eq!(uniform.filter_4, Vec4::new(0.25, 0.3, 0.2, 0.0));

    // Defaults leave a sprite unchanged when a mode is on without settings.
    let plain = FunkinSpriteUniform::default();
    assert_eq!(plain.filter_3, Vec4::ONE);
    assert_eq!(plain.filter_4.x, 1.0);
}

fn fx_app() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Image>()
        .init_asset::<FunkinSpriteMaterial>()
        .add_systems(Update, sync_menu_sprite_fx);
    app
}

#[test]
fn menu_sprites_get_and_lose_their_material_with_the_component() {
    let mut app = fx_app();
    let sprite = app
        .world_mut()
        .spawn((Sprite::default(), MenuSpriteFx::blend(FunkinBlendMode::Add)))
        .id();
    let plain = app
        .world_mut()
        .spawn((Sprite::default(), MenuSpriteFx::default()))
        .id();
    app.update();

    let handle = app
        .world()
        .get::<SpriteMaterial<FunkinSpriteMaterial>>(sprite)
        .expect("material")
        .0
        .clone();
    assert!(
        app.world()
            .get::<SpriteMaterial<FunkinSpriteMaterial>>(plain)
            .is_none()
    );

    app.world_mut().entity_mut(sprite).insert(
        MenuSpriteFx::blend(FunkinBlendMode::Add).with(SpriteFilter::BlueFade { amount: 0.5 }),
    );
    app.update();
    let materials = app.world().resource::<Assets<FunkinSpriteMaterial>>();
    let material = materials.get(&handle).expect("same material");
    assert_eq!(material.config.mode_flags, SHADER_MODE_BLUE_FADE);
    assert_eq!(material.uniform.filter_4.x, 0.5);

    app.world_mut().entity_mut(sprite).remove::<MenuSpriteFx>();
    app.update();
    assert!(
        app.world()
            .get::<SpriteMaterial<FunkinSpriteMaterial>>(sprite)
            .is_none()
    );
}

#[test]
fn menu_sprite_effects_do_nothing_without_the_shader_plugin() {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .add_systems(Update, sync_menu_sprite_fx);
    let sprite = app
        .world_mut()
        .spawn((Sprite::default(), MenuSpriteFx::blend(FunkinBlendMode::Add)))
        .id();
    app.update();
    assert!(
        app.world()
            .get::<SpriteMaterial<FunkinSpriteMaterial>>(sprite)
            .is_none()
    );
}

#[test]
fn a_tween_waits_its_delay_starts_from_the_current_value_and_ends_on_target() {
    let mut tween = FlxTween::to(FlxTweenProp::X, 100.0, 1.0).delay(0.5);
    assert_eq!(tween.step(0.25, 10.0), (None, false));
    // Starts at 0.5 s from the value it finds then (20), not the one before (10).
    let (value, done) = tween.step(0.5, 20.0);
    assert!(!done);
    assert!((value.unwrap() - (20.0 + 80.0 * 0.25)).abs() < 1e-4);
    assert_eq!(tween.step(5.0, 999.0), (Some(100.0), true));

    let mut eased = FlxTween::to(FlxTweenProp::Alpha, 0.0, 1.0)
        .from(1.0)
        .ease(EaseKind::QuadOut);
    let (value, _) = eased.step(0.5, 0.3);
    assert!((value.unwrap() - 0.25).abs() < 1e-4, "{value:?}");

    let mut instant = FlxTween::to(FlxTweenProp::Y, 5.0, 0.0);
    assert_eq!(instant.step(0.0, 0.0), (Some(5.0), true));
}

fn sparrow(top_left: [f32; 2]) -> FlxSparrow {
    FlxSparrow {
        top_left,
        origin: [0.0, 0.0],
        frame_offsets: Arc::new(Vec::new()),
        scale: 1.0,
        z: 0.0,
        color: Color::WHITE,
        clip_left_x: None,
    }
}

fn timed_app(step_s: f32) -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
            step_s,
        )));
    app
}

#[test]
fn tweens_move_flixel_sprites_and_the_newest_tween_wins() {
    let mut app = timed_app(0.1);
    app.add_systems(Update, step_flx_tweens);
    let mut tweens = FlxTweens::default();
    tweens.add(FlxTween::to(FlxTweenProp::X, 200.0, 0.4));
    tweens.add(FlxTween::to(FlxTweenProp::X, -50.0, 0.2));
    tweens.add(FlxTween::to(FlxTweenProp::Alpha, 0.0, 0.2));
    tweens.add(FlxTween::to(FlxTweenProp::Scale, 2.0, 0.2));
    let entity = app.world_mut().spawn((sparrow([0.0, 30.0]), tweens)).id();
    for _ in 0..8 {
        app.update();
    }
    let flx = app.world().get::<FlxSparrow>(entity).unwrap();
    // The 0.2 s tween ended at -50, then the longer one (added first) kept going to 200.
    assert_eq!(flx.top_left, [200.0, 30.0]);
    assert_eq!(flx.color.alpha(), 0.0);
    assert_eq!(flx.scale, 2.0);
    assert!(!app.world().get::<FlxTweens>(entity).unwrap().is_running());
}

#[test]
fn exit_movers_follow_vslice() {
    let movers = [
        ExitMover {
            x: Some(-400.0),
            y: None,
            speed_s: 0.4,
            wait_s: 0.0,
        },
        ExitMover {
            x: None,
            y: Some(800.0),
            speed_s: 0.2,
            wait_s: 0.5,
        },
    ];
    let mut tweens = [FlxTweens::default(), FlxTweens::default()];
    let total_s = start_exit_movers(movers.iter().zip(tweens.iter_mut()));
    assert!((total_s - 0.7).abs() < 1e-6);
    assert_eq!(
        tweens[0].0,
        [FlxTween::to(FlxTweenProp::X, -400.0, 0.4).ease(EaseKind::ExpoIn)]
    );
    // `wait` only lengthens the exit: the tween itself starts at once.
    assert_eq!(
        tweens[1].0,
        [FlxTween::to(FlxTweenProp::Y, 800.0, 0.2).ease(EaseKind::ExpoIn)]
    );

    let char_select = CharSelectExitMover {
        y: -100.0,
        speed_s: 0.8,
    };
    let mut moved = FlxTweens::default();
    start_char_select_exit_movers([(&char_select, 300.0, &mut moved)]);
    assert_eq!(
        moved.0,
        [FlxTween::to(FlxTweenProp::Y, 200.0, 0.8).ease(EaseKind::BackIn)]
    );
}

#[test]
fn trail_alphas_match_flxtrail_including_revived_ghosts() {
    let alphas = flx_trail_alphas(4, 0.4, 0.05);
    let expected = [0.4, 0.35, 0.3, 0.25];
    for (a, e) in alphas.iter().zip(expected) {
        assert!((a - e).abs() < 1e-6, "{alphas:?}");
    }
    // V-Slice's capsule trail: FlxTrail(…, 15, 0.03, 0.01, 0.069).
    let capsule = flx_trail_alphas(15, 0.01, 0.069);
    assert_eq!(capsule.len(), 15);
    assert_eq!(capsule[0], 0.01);
    assert!(capsule[1..].iter().all(|a| *a == 1.0));
}

#[test]
fn a_trail_shows_the_targets_recent_frames_newest_first() {
    let mut app = timed_app(0.05);
    app.add_systems(Update, update_sprite_trails);
    let target = app
        .world_mut()
        .spawn((
            Sprite::default(),
            Transform::default(),
            GlobalTransform::default(),
        ))
        .id();
    let mut trail = SpriteTrail::new(target, 3, 0.04, 0.5, 0.1);
    trail.alpha = 0.5;
    trail.color = Color::srgb(1.0, 0.0, 0.0);
    trail.blend = FunkinBlendMode::Add;
    trail.z_offset = -1.0;
    let trail = app
        .world_mut()
        .spawn((trail, Transform::default(), Visibility::default()))
        .id();

    for x in [10.0, 20.0, 30.0, 40.0] {
        *app.world_mut().get_mut::<GlobalTransform>(target).unwrap() =
            GlobalTransform::from_xyz(x, 0.0, 5.0);
        app.update();
    }

    let mut ghosts: Vec<(f32, f32, f32, f32)> = app
        .world_mut()
        .query::<(&TrailGhost, &Sprite, &Transform, &MenuSpriteFx, &ChildOf)>()
        .iter(app.world())
        .map(|(_, sprite, tf, fx, parent)| {
            assert_eq!(parent.parent(), trail);
            assert_eq!(fx.blend, FunkinBlendMode::Add);
            (
                tf.translation.x,
                tf.translation.z,
                sprite.color.alpha(),
                sprite.color.to_srgba().green,
            )
        })
        .collect();
    ghosts.sort_by(|a, b| b.0.total_cmp(&a.0));
    // Three ghosts at the last three recorded spots, 1 below the target, alphas 0.5/0.4/0.3
    // times the trail's 0.5, tinted red.
    let expected = [(40.0, 0.25), (30.0, 0.2), (20.0, 0.15)];
    assert_eq!(ghosts.len(), 3, "{ghosts:?}");
    for ((x, z, alpha, green), (ex, ea)) in ghosts.iter().zip(expected) {
        assert_eq!(*x, ex);
        assert_eq!(*z, 4.0);
        assert!((alpha - ea).abs() < 1e-5, "{ghosts:?}");
        assert_eq!(*green, 0.0);
    }
}
