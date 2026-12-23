//! Strumline bookkeeping under dense or malformed charts: sorted dynamic inserts, overlapping
//! holds and render-pool growth; and the middlescroll layout.

use bevy::ecs::system::RunSystemOnce;
use bevy::prelude::*;

use crate::play::notes::NoteStyle;
use crate::play::notes::data::{ActiveHold, NoteDirection, NoteSprite, SongNoteData};
use crate::play::notes::render::sync_arrow_visuals;
use crate::play::notes::render::visual_pools::{spawn_strumline_and_pools, warm_pool_counts};
use crate::play::notes::render::visuals::{
    AnimClipFrames, NoteVisual, NoteskinAssets, ReceptorVisual, StrumlineSkins,
};
use crate::play::notes::skin_swap::replace_strumline_skin;
use crate::play::notes::strum::Strumline;
use crate::play::playlist::PlayStatePlaylist;
use crate::play::scene::PlayState;
use crate::play::types::PlayStateParams;

fn note(id: usize, time_ms: f64, direction: usize, sustain_length_ms: f64) -> SongNoteData {
    SongNoteData {
        id,
        time_ms,
        direction,
        sustain_length_ms,
        kind: None,
        low_priority: false,
        scoreable: true,
        params: None,
    }
}

fn sprite(id: usize, time_ms: f64, direction: usize) -> NoteSprite {
    NoteSprite::from_data(note(id, time_ms, direction, 0.0)).expect("lane 0..4 is valid")
}

fn strumline_with(times_ms: &[f64]) -> Strumline {
    let mut strum = Strumline::new(true, 1.0, NoteStyle::default());
    strum.notes = times_ms
        .iter()
        .enumerate()
        .map(|(i, &t)| sprite(i, t, i % 4))
        .collect();
    strum
}

fn times(strum: &Strumline) -> Vec<f64> {
    strum.notes.iter().map(|n| n.data.time_ms).collect()
}

#[test]
fn insert_note_sorted_keeps_time_order_and_shifts_stored_indices() {
    let mut strum = strumline_with(&[100.0, 200.0, 300.0, 400.0, 500.0]);
    strum.active_start_index = 1;
    strum.next_note_index = 4;
    strum.pending_incoming_notes = vec![3];
    strum.active_holds[2] = Some(ActiveHold {
        note_idx: 2,
        note_id: 2,
        lane: NoteDirection::Up,
        strum_time_ms: 300.0,
        full_length_ms: 0.0,
        end_ms: 300.0,
        remaining_ms: 0.0,
        dropped: false,
        handled_miss: false,
        scoreable: true,
        hit_base: true,
        body_judged: false,
        body_broken: false,
    });

    // Inside the spawned window: the window grows by one, later indices shift.
    assert_eq!(strum.insert_note_sorted(sprite(10, 250.0, 0)), 2);
    assert_eq!(times(&strum), [100.0, 200.0, 250.0, 300.0, 400.0, 500.0]);
    assert_eq!((strum.active_start_index, strum.next_note_index), (1, 5));
    assert_eq!(strum.pending_incoming_notes, [4]);
    assert_eq!(strum.active_holds[2].map(|h| h.note_idx), Some(3));
    assert_eq!(strum.notes[3].data.time_ms, 300.0);

    // Same time as an existing note: goes after it.
    assert_eq!(strum.insert_note_sorted(sprite(11, 300.0, 1)), 4);
    assert_eq!(strum.notes[3].data.id, 2);
    assert_eq!(strum.notes[4].data.id, 11);

    // Behind the active window: the window widens back to include it.
    assert_eq!(strum.insert_note_sorted(sprite(12, 50.0, 2)), 0);
    assert_eq!((strum.active_start_index, strum.next_note_index), (0, 7));

    // Not spawned yet: the spawn window will reach it; nothing moves.
    assert_eq!(strum.insert_note_sorted(sprite(13, 900.0, 3)), 8);
    assert_eq!((strum.active_start_index, strum.next_note_index), (0, 7));
    assert!(
        strum
            .notes
            .windows(2)
            .all(|w| w[0].data.time_ms <= w[1].data.time_ms)
    );
}

/// Two holds on one lane overlap, on both strumlines. The replaced hold used to stay alive
/// forever, which pinned `active_start_index` and made every later frame walk more notes.
#[test]
fn overlapping_holds_on_one_lane_do_not_pin_the_active_window() {
    for lazer in [false, true] {
        let mut params = PlayStateParams {
            bot_play_mode: true,
            lazer_scoring: lazer,
            ..Default::default()
        };
        let chart = vec![
            note(1, 1000.0, 0, 1000.0),
            note(2, 1200.0, 0, 1000.0),
            note(3, 1500.0, 1, 0.0),
        ];
        let mut taps: Vec<SongNoteData> = (0..40)
            .map(|i| note(10 + i, 3000.0 + i as f64 * 100.0, i % 4, 0.0))
            .collect();
        params.chart.player_notes = chart.clone();
        params.chart.player_notes.append(&mut taps.clone());
        params.chart.opponent_notes = chart;
        params.chart.opponent_notes.append(&mut taps);
        params.chart.length_ms = 9000.0;

        let mut state = PlayState::new(params);
        state.start_song();
        let mut playlist = PlayStatePlaylist::default();
        let mut pos_ms = 0.0;
        while pos_ms < 8500.0 {
            state.update(1.0 / 60.0, Some(pos_ms), &mut playlist);
            pos_ms += 1000.0 / 60.0;
        }

        for (side, strum) in [
            ("player", &state.player_strumline),
            ("opponent", &state.opponent_strumline),
        ] {
            assert!(
                strum.notes.iter().all(|n| !n.is_hold_alive()),
                "{side} (lazer={lazer}): a hold is still alive after the song"
            );
            assert_eq!(
                strum.active_start_index,
                strum.notes.len(),
                "{side} (lazer={lazer}): retired notes must leave the active window"
            );
        }
    }
}

fn test_skin_assets() -> NoteskinAssets {
    let clip = || AnimClipFrames::default();
    NoteskinAssets {
        style: NoteStyle::default(),
        strum_texture: Handle::default(),
        strum_layout: Handle::default(),
        strum_frames: std::array::from_fn(|_| (clip(), clip(), clip(), clip())),
        notes_texture: Handle::default(),
        notes_layout: Handle::default(),
        note_frames: [(0, [0.0, 0.0], false); 4],
        sustain_texture: None,
        sustain_layout: None,
        sustain_indices: [(0, 0, 52.0, 44.0); 4],
        splash_texture: None,
        splash_layout: None,
        splash_variants: std::array::from_fn(|_| Vec::new()),
        hold_cover_textures: std::array::from_fn(|_| None),
        hold_cover_layouts: std::array::from_fn(|_| None),
        hold_cover_frames: std::array::from_fn(|_| (clip(), clip(), clip())),
    }
}

/// A chart denser than the warm pool (here: notes added by a script after the pool was
/// sized) must still get a sprite for every visible note instead of dropping the extras.
#[test]
fn note_pool_grows_when_more_notes_are_visible_than_sprites() {
    let mut state = PlayState::new(PlayStateParams::default());
    let (warm_notes, _) = warm_pool_counts(&state.player_strumline);
    let dense = warm_notes * 4;

    let mut world = World::new();
    world.insert_resource(StrumlineSkins::uniform(test_skin_assets()));
    world.insert_resource(state);
    world
        .run_system_once(
            |mut commands: Commands, state: Res<PlayState>, skins: Res<StrumlineSkins>| {
                spawn_strumline_and_pools(&mut commands, &state, &skins);
            },
        )
        .expect("pool spawn system runs");

    state = world
        .remove_resource::<PlayState>()
        .expect("PlayState inserted above");
    for i in 0..dense {
        state.add_dynamic_note(1000.0 + i as f64, i % 4, 0.0, None, None);
    }
    state.player_strumline.update_notes(1.0 / 60.0, 900.0, 0.0);
    let visible_heads =
        state.player_strumline.next_note_index - state.player_strumline.active_start_index;
    assert_eq!(
        visible_heads, dense,
        "all notes are inside the render window"
    );
    world.insert_resource(state);

    let player_pool = |world: &mut World| {
        let mut q = world.query::<&NoteVisual>();
        let pool: Vec<&NoteVisual> = q.iter(world).filter(|v| v.is_player).collect();
        (
            pool.len(),
            pool.iter().filter(|v| v.assigned_idx.is_some()).count(),
        )
    };
    assert_eq!(player_pool(&mut world).0, warm_notes);

    for _ in 0..2 {
        world
            .run_system_once(sync_arrow_visuals)
            .expect("arrow sync runs");
    }
    let (pool_len, assigned) = player_pool(&mut world);
    assert!(pool_len >= dense, "pool grew to {pool_len}, need {dense}");
    assert_eq!(assigned, dense, "every visible note has a sprite");
}

/// `set_noteskin` on one side rebuilds only that strumline's sprites, without leaving
/// duplicates behind, and the other side keeps its skin.
#[test]
fn swapping_one_strumline_skin_rebuilds_only_that_side() {
    let state = PlayState::new(PlayStateParams::default());
    let (opp_notes, _) = warm_pool_counts(&state.opponent_strumline);
    let mut world = World::new();
    world.insert_resource(StrumlineSkins::uniform(test_skin_assets()));
    world.insert_resource(state);
    world
        .run_system_once(
            |mut commands: Commands, state: Res<PlayState>, skins: Res<StrumlineSkins>| {
                spawn_strumline_and_pools(&mut commands, &state, &skins);
            },
        )
        .expect("pool spawn system runs");
    let mut player_receptors: Vec<Entity> = world
        .query::<(Entity, &ReceptorVisual)>()
        .iter(&world)
        .filter(|(_, r)| r.is_player)
        .map(|(e, _)| e)
        .collect();
    player_receptors.sort();

    let mut swapped = test_skin_assets();
    swapped.style.id = "pixel".to_string();
    swapped.style.notes_scale = 6.0;
    replace_strumline_skin(&mut world, false, swapped);

    let count = |world: &mut World, player: bool| {
        let receptors = world
            .query::<&ReceptorVisual>()
            .iter(world)
            .filter(|r| r.is_player == player)
            .count();
        let notes = world
            .query::<&NoteVisual>()
            .iter(world)
            .filter(|n| n.is_player == player)
            .count();
        (receptors, notes)
    };
    assert_eq!(count(&mut world, false), (4, opp_notes));
    let mut still_there = world
        .query::<(Entity, &ReceptorVisual)>()
        .iter(&world)
        .filter(|(_, r)| r.is_player)
        .map(|(e, _)| e)
        .collect::<Vec<_>>();
    still_there.sort();
    assert_eq!(
        still_there, player_receptors,
        "player sprites are untouched"
    );
    let skins = world.resource::<StrumlineSkins>();
    assert_eq!(skins.opponent.style.id, "pixel");
    assert_ne!(skins.player.style.id, "pixel");
    let opp_scale = world
        .query::<(&NoteVisual, &Transform)>()
        .iter(&world)
        .find(|(n, _)| !n.is_player)
        .map(|(_, t)| t.scale.x);
    assert_eq!(opp_scale, Some(6.0));
}

#[test]
fn middlescroll_centres_the_player_and_shrinks_the_opponent_on_the_left() {
    use crate::utils::constants::{
        MIDDLESCROLL_OPPONENT_ALPHA, MIDDLESCROLL_OPPONENT_SCALE, STRUMLINE_SIZE,
    };

    let mut player = Strumline::new(true, 1.0, NoteStyle::default());
    let mut opponent = Strumline::new(false, 1.0, NoteStyle::default());
    let normal_gap = opponent.lane_x(1) - opponent.lane_x(0);
    let normal_left = opponent.lane_x(0);
    player.middlescroll = true;
    opponent.middlescroll = true;

    let centre = (player.lane_x(0) + player.lane_x(3)) * 0.5;
    assert!(centre.abs() < 1e-3, "{centre}");
    assert_eq!(player.display_scale(), 1.0);
    assert_eq!(player.middlescroll_alpha(), 1.0);

    assert_eq!(opponent.display_scale(), MIDDLESCROLL_OPPONENT_SCALE);
    assert_eq!(opponent.middlescroll_alpha(), MIDDLESCROLL_OPPONENT_ALPHA);
    let gap = opponent.lane_x(1) - opponent.lane_x(0);
    assert!((gap - normal_gap * MIDDLESCROLL_OPPONENT_SCALE).abs() < 1e-3);
    assert!(opponent.lane_x(0) < normal_left);
    // On screen, and clear of the player's strumline.
    let half_note = STRUMLINE_SIZE * MIDDLESCROLL_OPPONENT_SCALE * 0.5;
    assert!(opponent.lane_x(0) - half_note >= -640.0);
    assert!(opponent.lane_x(3) + half_note < player.lane_x(0) - STRUMLINE_SIZE * 0.5);
}

#[test]
fn a_retry_keeps_the_middlescroll_preference() {
    use crate::play::scene::PlayState;
    use crate::play::types::PlayStateParams;

    let mut state = PlayState::new(PlayStateParams {
        middlescroll: true,
        ..PlayStateParams::default()
    });
    assert!(state.player_strumline.middlescroll && state.opponent_strumline.middlescroll);
    // A script turns it off for one attempt; the retry goes back to the preference.
    state.player_strumline.middlescroll = false;
    state.opponent_strumline.middlescroll = false;
    state.reset_song();
    assert!(state.player_strumline.middlescroll && state.opponent_strumline.middlescroll);

    state.set_middlescroll_default(false);
    state.reset_song();
    assert!(!state.player_strumline.middlescroll);
}
