use crate::play::characters::behavior::{
    COMPOSITE_RT_MAX_SIZE, COMPOSITE_RT_MIN_SIZE, COMPOSITE_RT_SIZE,
    compute_composite_rt_dimensions,
};

#[test]
fn composite_rt_dimensions_fall_back_on_invalid_bounds() {
    assert_eq!(
        compute_composite_rt_dimensions([0.0, -5.0], [f32::NAN, f32::INFINITY]),
        [COMPOSITE_RT_SIZE, COMPOSITE_RT_SIZE]
    );
}

#[test]
fn composite_rt_dimensions_clamp_between_min_and_max() {
    assert_eq!(
        compute_composite_rt_dimensions([120.0, 200.0], [150.0, 220.0]),
        [COMPOSITE_RT_MIN_SIZE, COMPOSITE_RT_MIN_SIZE]
    );
    assert_eq!(
        compute_composite_rt_dimensions([2200.0, 1900.0], [2400.0, 2100.0]),
        [COMPOSITE_RT_MAX_SIZE, COMPOSITE_RT_MAX_SIZE]
    );
}

#[test]
fn composite_rt_dimensions_account_for_larger_clip_bounds_and_padding() {
    // ref = 500, max_clip = 700 -> symmetric extent = 2*700 - 500 = 900 (+ 128 pad = 1028)
    assert_eq!(
        compute_composite_rt_dimensions([500.0, 600.0], [700.0, 600.0]),
        [1028, 728]
    );
}

#[test]
fn reflection_mirrors_the_parent_pose_about_its_anchor() {
    use crate::play::characters::behavior::char_frame_top_y;
    // Animate-style frames: each anim has bounds `(top, height)`, and its offset keeps the
    // feet (symbol y = FEET) where the idle frame puts them: offset = idle_top - top.
    const FEET: f32 = 300.0;
    let (slot, data_off, s, gap) = (500.0_f32, 0.0_f32, 0.8_f32, -24.0_f32);
    let idle = (0.0_f32, 320.0_f32);
    let anims = [idle, (-40.0, 380.0), (25.0, 290.0), (-129.0, 470.0)];
    // The reflection's slot sits `idle_h * s + gap` under the parent's (`char_underlay`).
    let mirror_slot = slot + idle.1 * s + gap;

    let parent_feet = |(top, h): (f32, f32)| {
        let off = idle.0 - top;
        char_frame_top_y(slot, data_off, s, off, idle.1, h, false) + (FEET - top) * s
    };
    // A vertically flipped frame draws symbol y at `top_y + (top + h - y) * s`.
    let mirror_feet = |(top, h): (f32, f32)| {
        let off = idle.0 - top;
        char_frame_top_y(mirror_slot, data_off, s, off, idle.1, h, true) + (top + h - FEET) * s
    };

    let p0 = parent_feet(idle);
    let m0 = mirror_feet(idle);
    for anim in anims {
        assert!(
            (parent_feet(anim) - p0).abs() < 1e-3,
            "parent feet moved: {anim:?}"
        );
        assert!(
            (mirror_feet(anim) - m0).abs() < 1e-3,
            "reflection feet moved: {anim:?}"
        );
    }
    // Idle placement is unchanged: the reflection's frame starts `gap` under the idle bottom.
    let idle_bottom = char_frame_top_y(slot, data_off, s, 0.0, idle.1, idle.1, false) + idle.1 * s;
    let mirror_top = char_frame_top_y(mirror_slot, data_off, s, 0.0, idle.1, idle.1, true);
    assert!((mirror_top - (idle_bottom + gap)).abs() < 1e-3);
}

/// Spawns a player character whose animations are `anims` (name, frame count, looped).
fn spawned_actor(anims: &[(&str, usize, bool)]) -> (bevy::prelude::World, bevy::prelude::Entity) {
    use std::collections::HashMap;
    use std::path::PathBuf;

    use bevy::prelude::{Commands, World};

    use crate::animations::AnimationController;
    use crate::play::characters::schema::CharacterData;
    use crate::play::characters::{CharacterRole, LoadedCharacter, spawn_single_character};
    use crate::play::stage::schema::StageCharacterSlot;

    let mut ctrl = AnimationController::default();
    for &(name, frames, looped) in anims {
        ctrl.add_anim(name, (0..frames).collect(), 24.0, looped);
    }
    ctrl.play("idle", true, false, 0);
    let loaded = LoadedCharacter {
        id: "bf-qt".to_string(),
        role: CharacterRole::Player,
        slot: StageCharacterSlot::default(),
        json_path: PathBuf::from("gameplay/characters/bf-qt/bf-qt.json"),
        data: CharacterData::default(),
        controller: ctrl,
        sources: Vec::new(),
        clips: HashMap::new(),
        deferred_gameover_anims: Vec::new(),
        idle_size: [100.0, 200.0],
        max_composite_pieces: 0,
        facing_flip_x: false,
    };
    let mut world = World::new();
    let mut queue = bevy::ecs::world::CommandQueue::default();
    let entity = spawn_single_character(&mut Commands::new(&mut queue, &world), &loaded);
    queue.apply(&mut world);
    (world, entity)
}

#[test]
fn notes_do_not_cut_an_animation_played_with_ignore_other() {
    use crate::play::characters::CharacterActor;
    use crate::play::notes::NoteDirection;

    let (mut world, entity) = spawned_actor(&[
        ("idle", 1, true),
        ("dodge", 12, false),
        ("singLEFT", 4, false),
        ("singRIGHT", 4, false),
    ]);
    let mut actor = world.get_mut::<CharacterActor>(entity).expect("actor");
    let actor = &mut *actor;

    // A forced `play_anim` locks the character, as V-Slice's `playAnimation(ignoreOther)`.
    actor
        .bopper
        .play_animation(&mut actor.controller, "dodge", true, true);
    actor.play_sing(NoteDirection::Left, false, "");
    assert_eq!(actor.controller.current_name(), Some("dodge"));

    // Once it has finished, notes sing again.
    actor.on_update(1.0, None, 125.0, false);
    actor.play_sing(NoteDirection::Right, false, "");
    assert_eq!(actor.controller.current_name(), Some("singRIGHT"));
}

#[test]
fn a_paused_animation_holds_its_frame_until_another_plays() {
    use crate::animations::AnimationController;

    let mut ctrl = AnimationController::default();
    ctrl.add_anim("intro", (0..8).collect(), 10.0, false);
    ctrl.add_anim("idle", (0..2).collect(), 10.0, true);
    ctrl.play("intro", true, false, 0);
    ctrl.update(0.15, None);
    assert_eq!(ctrl.frame_cursor, 1);

    ctrl.paused = true;
    ctrl.update(0.5, None);
    assert_eq!(ctrl.frame_cursor, 1, "a paused animation keeps its frame");
    assert!(!ctrl.is_finished());

    // Resuming continues from the held frame.
    ctrl.paused = false;
    ctrl.update(0.1, None);
    assert_eq!(ctrl.frame_cursor, 2);

    // Playing another animation releases the pause, like Flixel's `animation.play`.
    ctrl.paused = true;
    ctrl.play("idle", true, false, 0);
    assert!(!ctrl.paused);
}

#[test]
fn the_idle_suffix_and_dance_alternation_change_only_the_dance() {
    use crate::play::characters::CharacterActor;
    use crate::play::notes::NoteDirection;

    let (mut world, entity) = spawned_actor(&[
        ("idle", 1, true),
        ("danceLeft-alt", 2, false),
        ("danceRight-alt", 2, false),
        ("singLEFT", 2, false),
        ("singLEFT-alt", 2, false),
    ]);
    let mut actor = world.get_mut::<CharacterActor>(entity).expect("actor");
    let actor = &mut *actor;

    // The character has no `danceLeft`, so it only alternates when told to.
    actor.bopper.should_alternate = Some(true);
    actor.bopper.idle_suffix = "-alt".to_string();
    actor.dance(true);
    assert_eq!(actor.controller.current_name(), Some("danceLeft-alt"));
    actor.dance(true);
    assert_eq!(actor.controller.current_name(), Some("danceRight-alt"));

    // The sing animations keep their own suffix.
    actor.play_sing(NoteDirection::Left, false, "");
    assert_eq!(actor.controller.current_name(), Some("singLEFT"));

    // A reset goes back to picking the dance from the animations.
    actor.reset_character();
    assert_eq!(actor.bopper.should_alternate, Some(false));
    assert!(actor.bopper.idle_suffix.is_empty());
    assert_eq!(actor.controller.current_name(), Some("idle"));
}

#[test]
fn a_hidden_character_stops_its_render_target_camera() {
    use bevy::ecs::system::RunSystemOnce;
    use bevy::prelude::{Camera, Entity, Handle};

    use crate::play::characters::CharacterActor;
    use crate::play::characters::behavior::{CompositeRenderTarget, CompositeRtCamera};
    use crate::play::characters::sync_character_rt_cameras;

    let (mut world, entity) = spawned_actor(&[("idle", 1, true)]);
    let camera = world.spawn((Camera::default(), CompositeRtCamera)).id();
    {
        let mut actor = world.get_mut::<CharacterActor>(entity).expect("actor");
        actor.composite_rt = Some(CompositeRenderTarget {
            image: Handle::default(),
            camera_entity: camera,
            quad_entity: Entity::PLACEHOLDER,
            render_layer: 1,
        });
        actor.mod_visible = false;
    }
    world
        .run_system_once(sync_character_rt_cameras)
        .expect("system runs");
    assert!(!world.get::<Camera>(camera).expect("camera").is_active);

    world
        .get_mut::<CharacterActor>(entity)
        .expect("actor")
        .mod_visible = true;
    world
        .run_system_once(sync_character_rt_cameras)
        .expect("system runs");
    assert!(world.get::<Camera>(camera).expect("camera").is_active);
}

#[test]
fn an_attachment_can_hide_what_its_placeholder_draws() {
    use std::collections::HashMap;

    use crate::animations::atlas_composite::{CompositePiece, SymbolAnchor};
    use crate::play::characters::CharacterActor;
    use crate::play::characters::behavior::SymbolAtlasAttachment;
    use crate::play::characters::sync::render::build_merged_composite_pieces;

    let piece = |sprite_index| CompositePiece {
        sprite_index,
        spritemap_idx: 0,
        atlas_size: [1, 1],
        rotated: false,
        matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        color: [1.0; 4],
        attachment_idx: None,
    };
    // Piece 1 is what the placeholder symbol draws (CG5's guide mouth in QT: Rewired).
    let base = vec![piece(0), piece(1), piece(2)];
    let anchor = SymbolAnchor {
        first_piece_idx: 1,
        after_piece_idx: 2,
        matrix: [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        color: [1.0; 4],
    };
    let (mut world, ent) = spawned_actor(&[("idle", 1, false)]);
    let mut actor = world.get_mut::<CharacterActor>(ent).expect("actor");
    actor.attachments.push(SymbolAtlasAttachment {
        id: "lips".to_string(),
        textures: Vec::new(),
        frames: vec![vec![piece(9)]],
        bounds_min: [0.0, 0.0],
        bounds_size: [1.0, 1.0],
        cur_frame: 0,
        offset: [0.0, 0.0],
        angle_deg: 0.0,
        scale: [1.0, 1.0],
        flip_x: false,
        alpha: 1.0,
        visible: true,
        hide_placeholder: false,
        per_clip_anchors: HashMap::from([("idle".to_string(), vec![vec![anchor]])]),
    });
    let sprites = |actor: &CharacterActor| {
        build_merged_composite_pieces(actor, "idle", 0, &base)
            .iter()
            .map(|p| p.sprite_index)
            .collect::<Vec<_>>()
    };
    assert_eq!(sprites(&actor), vec![0, 1, 9, 2]);
    actor.attachments[0].hide_placeholder = true;
    assert_eq!(sprites(&actor), vec![0, 9, 2]);
    // The placeholder stays hidden while the attachment itself is hidden.
    actor.attachments[0].visible = false;
    assert_eq!(sprites(&actor), vec![0, 2]);
}
