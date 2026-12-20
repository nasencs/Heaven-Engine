use std::time::Duration;

use bevy::color::Alpha;
use bevy::prelude::*;

use crate::input::Controls;
use crate::mods::ModRegistry;
use crate::play::cutscene::dialogue::{
    DialogueBackdropVisual, DialogueBoxVisual, DialoguePhase, DialogueRuntime,
    DialogueSpeakerVisual, tick_dialogue_system,
};
use crate::play::playlist::PlayStatePlaylist;
use crate::play::scene::PlayState;
use crate::play::types::{PlayPhase, PlayStateParams};

#[test]
fn dialogue_outro_fade_leaves_stage_sprites_untouched() {
    let mut state = PlayState::new(PlayStateParams::default());
    state.phase = PlayPhase::Countdown;
    state.is_in_cutscene = true;
    state.is_in_countdown = true;
    state.countdown_paused = true;

    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_asset::<Image>()
        .init_asset::<TextureAtlasLayout>()
        .init_resource::<ModRegistry>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<Controls>()
        .insert_resource(state)
        .init_resource::<PlayStatePlaylist>()
        .init_resource::<DialogueRuntime>()
        .add_systems(Update, tick_dialogue_system);

    // Spawn a stage background sprite (no dialogue marker) and dialogue visual sprites.
    let stage_bg = app
        .world_mut()
        .spawn((
            Sprite::from_color(Color::srgba(0.5, 0.7, 0.9, 1.0), Vec2::splat(64.0)),
            Visibility::Visible,
        ))
        .id();

    let backdrop = app
        .world_mut()
        .spawn((
            Sprite::from_color(Color::srgba(0.7, 0.87, 0.85, 0.75), Vec2::splat(64.0)),
            Visibility::Visible,
            DialogueBackdropVisual,
        ))
        .id();
    let dialogue_box = app
        .world_mut()
        .spawn((
            Sprite::from_color(Color::WHITE, Vec2::splat(64.0)),
            Visibility::Visible,
            DialogueBoxVisual,
        ))
        .id();
    let speaker = app
        .world_mut()
        .spawn((
            Sprite::from_color(Color::WHITE, Vec2::splat(64.0)),
            Visibility::Visible,
            DialogueSpeakerVisual,
        ))
        .id();

    {
        let mut dlg = app.world_mut().resource_mut::<DialogueRuntime>();
        dlg.active = true;
        dlg.phase = DialoguePhase::Ending;
        dlg.outro_timer_s = 0.0;
        dlg.outro_dur_s = 0.2;
        dlg.backdrop_color = [0.7, 0.87, 0.85, 0.75];
        dlg.backdrop_entity = Some(backdrop);
        dlg.box_entity = Some(dialogue_box);
        dlg.speaker_entity = Some(speaker);
    }

    // Step midway through the outro fade: dialogue sprites fade, stage sprite stays opaque.
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(Duration::from_millis(100));
    app.world_mut().run_schedule(Update);

    let mid_stage_alpha = app
        .world()
        .get::<Sprite>(stage_bg)
        .expect("stage sprite should exist")
        .color
        .alpha();
    assert!(
        (mid_stage_alpha - 1.0).abs() < 1e-5,
        "stage sprite alpha should remain 1.0 during dialogue outro, got {mid_stage_alpha}"
    );
    let mid_box_alpha = app
        .world()
        .get::<Sprite>(dialogue_box)
        .expect("dialogue box should exist mid-outro")
        .color
        .alpha();
    assert!(
        mid_box_alpha < 1.0,
        "dialogue box should fade during outro, got {mid_box_alpha}"
    );

    // Finish the outro fade (dt is clamped to 0.1s per tick, so two ticks complete 0.2s).
    for _ in 0..2 {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(100));
        app.world_mut().run_schedule(Update);
    }

    let final_stage_alpha = app
        .world()
        .get::<Sprite>(stage_bg)
        .expect("stage sprite should still exist after dialogue ends")
        .color
        .alpha();
    assert!(
        (final_stage_alpha - 1.0).abs() < 1e-5,
        "stage sprite alpha should remain 1.0 after dialogue ends, got {final_stage_alpha}"
    );
    assert!(app.world().get_entity(backdrop).is_err());
    assert!(app.world().get_entity(dialogue_box).is_err());
    assert!(app.world().get_entity(speaker).is_err());
    assert!(!app.world().resource::<DialogueRuntime>().active);
    assert!(!app.world().resource::<PlayState>().is_in_cutscene);
}

#[test]
fn dialogue_portraits_keep_sparrow_trims() {
    use crate::play::cutscene::dialogue::{FrameTrim, dialogue_sprite_translation};

    // bf portrait frame: trimmed 1000x690 inside a 1000x720 frame, 13 px down (frameY = -13).
    let trim = FrameTrim {
        left: 0.0,
        top: 13.0,
        trimmed: [1000.0, 690.0],
        frame: [1000.0, 720.0],
    };
    assert_eq!(trim.top_left(false, false), [0.0, 13.0]);
    // Flipped, the trim is measured from the other edge.
    assert_eq!(trim.top_left(false, true), [0.0, 17.0]);
    assert_eq!(trim.top_left(true, false), [0.0, 13.0]);

    let origin = Vec2::new(-100.0, 50.0);
    let scale = 5.4;
    // Bevy y is up: the trim moves the sprite down by `top * scale`.
    let placed = dialogue_sprite_translation(origin, scale, Some(&trim), false, false, [0.0, 0.0]);
    assert!((placed - Vec2::new(-100.0, 50.0 - 13.0 * scale)).length() < 1e-4);
    // Untrimmed frames stay at the origin.
    assert_eq!(
        dialogue_sprite_translation(origin, scale, None, false, false, [0.0, 0.0]),
        origin
    );
}

#[test]
fn dialogue_animation_offsets_move_the_sprite_in_screen_pixels() {
    use crate::play::cutscene::dialogue::dialogue_sprite_translation;

    // senpai-angry's `talk` has offsets [-20, 10]: V-Slice adds them to x/y (y down), unscaled,
    // which drops the portrait onto the box instead of leaving it floating above it.
    let origin = Vec2::new(-375.5, 269.0);
    assert_eq!(
        dialogue_sprite_translation(origin, 5.4, None, false, false, [-20.0, 10.0]),
        Vec2::new(-395.5, 259.0)
    );
}

#[test]
fn speaker_portraits_start_from_the_centred_unscaled_first_frame() {
    use crate::play::cutscene::dialogue::speaker_origin;

    // V-Slice: `screenCenter()` on the unscaled 70x45 bf frame, then `offsets` [191, -88].
    // Flixel top-left (605 + 191, 337.5 - 88) is Bevy (191 - 35, 22.5 + 88).
    assert_eq!(
        speaker_origin([191.0, -88.0], [70.0, 45.0]),
        Vec2::new(156.0, 110.5)
    );
    assert_eq!(speaker_origin([0.0, 0.0], [0.0, 0.0]), Vec2::ZERO);
}
