use std::fs;

use bevy::prelude::{App, ButtonInput, KeyCode, Update};

use crate::core::input::controls::Controls;
use crate::core::save::ScoreRecord;
use crate::mods::ModRegistry;
use crate::mods::manifest::load_manifest_for_dir;
use crate::play::notes::NoteDirection;
use crate::play::replay::format::{REPLAY_FORMAT_VERSION, REPLAY_MAGIC};
use crate::play::replay::{
    KeyEvent, LoadedReplay, NoteInput, Replay, ReplayError, ReplayHeader, ReplayPlayer,
    ReplayRecorder, decode_replay, drive_replay_input, encode_replay, is_recorded_key,
    not_replayable_reason, write_replay,
};
use crate::play::scene::PlayState;
use crate::play::types::{PlayPhase, PlayStateParams};
use crate::ui::menu_shared::{ActiveScene, AppScene};

fn sample_replay() -> Replay {
    Replay {
        header: ReplayHeader {
            song_id: "bopeebo".to_string(),
            difficulty: "hard".to_string(),
            score_key: "hard".to_string(),
            chart_hash: "abc".to_string(),
            rng_seed: 7,
            result: ScoreRecord {
                score: 1234,
                ..Default::default()
            },
            ..Default::default()
        },
        keys: vec![
            KeyEvent {
                song_ms: -120.5,
                key: KeyCode::Space,
                pressed: true,
            },
            KeyEvent {
                song_ms: 10.25,
                key: KeyCode::Space,
                pressed: false,
            },
            KeyEvent {
                song_ms: 400.0,
                key: KeyCode::ArrowLeft,
                pressed: true,
            },
        ],
        notes: vec![
            NoteInput {
                song_ms: 400.0,
                latency_ms: 0.0125,
                key: Some(KeyCode::ArrowLeft),
                lane: NoteDirection::Left,
                pressed: true,
            },
            NoteInput {
                song_ms: 650.0,
                latency_ms: 0.0,
                key: None,
                lane: NoteDirection::Right,
                pressed: false,
            },
        ],
    }
}

#[test]
fn replays_round_trip_through_the_file_format() {
    let replay = sample_replay();
    let bytes = encode_replay(&replay).unwrap();
    assert_eq!(&bytes[..4], REPLAY_MAGIC);
    let (decoded, dropped) = decode_replay(&bytes).unwrap();
    assert_eq!(dropped, 0);
    assert_eq!(decoded.keys, replay.keys);
    assert_eq!(decoded.notes, replay.notes);
    assert_eq!(decoded.header.song_id, "bopeebo");
    assert_eq!(decoded.header.rng_seed, 7);
    assert_eq!(decoded.header.result.score, 1234);
    assert_eq!(decoded.header.keys, vec!["Space", "ArrowLeft"]);
}

#[test]
fn damaged_or_newer_replays_are_refused() {
    let bytes = encode_replay(&sample_replay()).unwrap();
    assert!(matches!(decode_replay(b"nope"), Err(ReplayError::BadMagic)));

    let mut newer = bytes.clone();
    newer[4..6].copy_from_slice(&(REPLAY_FORMAT_VERSION + 1).to_le_bytes());
    assert!(matches!(
        decode_replay(&newer),
        Err(ReplayError::UnsupportedVersion(_))
    ));

    let truncated = &bytes[..bytes.len() / 2];
    assert!(decode_replay(truncated).is_err());
}

#[test]
fn unknown_keys_are_dropped_not_fatal() {
    // One Space press; the key table entry is then renamed to a name no engine knows.
    let mut replay = sample_replay();
    replay.keys.truncate(1);
    replay.notes.clear();
    let bytes = encode_replay(&replay).unwrap();
    let mut raw = Vec::new();
    {
        use std::io::Read;
        flate2::read::ZlibDecoder::new(&bytes[6..])
            .read_to_end(&mut raw)
            .unwrap();
    }
    let at = raw
        .windows(7)
        .position(|w| w == b"\"Space\"")
        .expect("key table entry");
    raw[at + 1] = b'Z';
    let mut patched = Vec::new();
    {
        use std::io::Write;
        let mut enc = flate2::write::ZlibEncoder::new(&mut patched, flate2::Compression::default());
        enc.write_all(&raw).unwrap();
        enc.finish().unwrap();
    }
    let mut file = bytes[..6].to_vec();
    file.extend_from_slice(&patched);
    let (decoded, dropped) = decode_replay(&file).unwrap();
    assert_eq!(dropped, 1);
    assert!(decoded.keys.is_empty());
}

#[test]
fn pause_restart_and_global_keys_stay_out_of_replays() {
    let controls = Controls::default();
    for key in [
        KeyCode::Escape,
        KeyCode::Enter,
        KeyCode::KeyP,
        KeyCode::KeyR,
        KeyCode::F3,
        KeyCode::F5,
        KeyCode::F11,
        KeyCode::Tab,
        KeyCode::Equal,
    ] {
        assert!(!is_recorded_key(&controls, key), "{key:?}");
    }
    for key in [
        KeyCode::ArrowLeft,
        KeyCode::KeyD,
        KeyCode::Space,
        KeyCode::KeyX,
        KeyCode::KeyQ,
        KeyCode::ShiftLeft,
    ] {
        assert!(is_recorded_key(&controls, key), "{key:?}");
    }
}

/// Pressed / just pressed / just released keys of a frame, for comparing.
fn snapshot(keys: &ButtonInput<KeyCode>) -> (Vec<String>, Vec<String>, Vec<String>) {
    let names = |it: &mut dyn Iterator<Item = &KeyCode>| {
        let mut v: Vec<String> = it.map(|k| format!("{k:?}")).collect();
        v.sort();
        v
    };
    (
        names(&mut keys.get_pressed()),
        names(&mut keys.get_just_pressed()),
        names(&mut keys.get_just_released()),
    )
}

#[test]
fn recorded_keys_play_back_frame_by_frame() {
    let controls = Controls::default();
    // (song ms, keys pressed this frame, keys released this frame)
    let frames: [(f64, &[KeyCode], &[KeyCode]); 5] = [
        (-50.0, &[KeyCode::Space], &[]),
        (0.0, &[KeyCode::ArrowLeft], &[]),
        (16.0, &[], &[KeyCode::Space]),
        (
            32.0,
            &[KeyCode::KeyX, KeyCode::Escape],
            &[KeyCode::ArrowLeft],
        ),
        (48.0, &[], &[KeyCode::KeyX, KeyCode::Escape]),
    ];

    let mut live = ButtonInput::<KeyCode>::default();
    let mut recorder = ReplayRecorder::default();
    crate::play::replay::test_support::start_recording(&mut recorder, 1);
    let mut recorded_frames = Vec::new();
    for (ms, down, up) in frames {
        live.clear();
        for k in down {
            live.press(*k);
        }
        for k in up {
            live.release(*k);
        }
        crate::play::replay::test_support::record_frame(&mut recorder, &live, &controls, ms);
        let mut snap = snapshot(&live);
        for list in [&mut snap.0, &mut snap.1, &mut snap.2] {
            list.retain(|k| k != "Escape");
        }
        recorded_frames.push(snap);
    }
    assert!(
        recorder
            .key_events()
            .iter()
            .all(|e| e.key != KeyCode::Escape),
        "pause keys are not recorded"
    );

    let replay = Replay {
        keys: recorder.key_events().to_vec(),
        ..Default::default()
    };
    let mut player = ReplayPlayer::default();
    player.start(std::sync::Arc::new(LoadedReplay {
        path: "test.hrp".into(),
        replay,
    }));
    crate::play::replay::test_support::restart_player(&mut player, 1);
    let mut keys = ButtonInput::<KeyCode>::default();
    for (i, (ms, _, _)) in frames.iter().enumerate() {
        keys.clear();
        // Live input while watching is ignored, except keys replays leave alone.
        keys.press(KeyCode::KeyD);
        crate::play::replay::test_support::apply_keys(&mut player, &mut keys, &controls, *ms);
        assert_eq!(snapshot(&keys), recorded_frames[i], "frame {i}");
    }
}

#[test]
fn a_press_and_release_in_one_frame_keep_their_order_when_played_back() {
    let controls = Controls::default();
    let mut live = ButtonInput::<KeyCode>::default();
    let mut recorder = ReplayRecorder::default();
    crate::play::replay::test_support::start_recording(&mut recorder, 1);
    live.press(KeyCode::Space);
    live.release(KeyCode::Space);
    crate::play::replay::test_support::record_frame(&mut recorder, &live, &controls, 5.0);
    let pressed: Vec<bool> = recorder.key_events().iter().map(|e| e.pressed).collect();
    assert_eq!(pressed, vec![true, false]);

    let mut player = ReplayPlayer::default();
    player.start(std::sync::Arc::new(LoadedReplay {
        path: "test.hrp".into(),
        replay: Replay {
            keys: recorder.key_events().to_vec(),
            ..Default::default()
        },
    }));
    crate::play::replay::test_support::restart_player(&mut player, 1);
    let mut keys = ButtonInput::<KeyCode>::default();
    crate::play::replay::test_support::apply_keys(&mut player, &mut keys, &controls, 100.0);
    assert!(keys.just_pressed(KeyCode::Space) && keys.pressed(KeyCode::Space));
    keys.clear();
    crate::play::replay::test_support::apply_keys(&mut player, &mut keys, &controls, 116.0);
    assert!(keys.just_released(KeyCode::Space) && !keys.pressed(KeyCode::Space));
}

#[test]
fn note_inputs_come_out_in_order_up_to_the_song_time() {
    let mut player = ReplayPlayer::default();
    player.start(std::sync::Arc::new(LoadedReplay {
        path: "test.hrp".into(),
        replay: sample_replay(),
    }));
    assert!(player.take_note_inputs(399.0).is_empty());
    let first = player.take_note_inputs(500.0);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].latency_ms, 0.0125);
    assert_eq!(player.take_note_inputs(1000.0).len(), 1);
    assert!(player.take_note_inputs(5000.0).is_empty());
    assert_eq!(player.label(), "REPLAY");
}

#[test]
fn replayable_false_in_a_mod_that_ran_scripts_blocks_the_replay() {
    let base = std::env::temp_dir().join(format!("heaven-replayable-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let mods_dir = base.join("mods");
    let assets = base.join("assets");
    fs::create_dir_all(&assets).unwrap();
    for (id, replayable) in [("fair", true), ("tricky", false)] {
        let dir = mods_dir.join(id);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("mod.toml"),
            format!("id = \"{id}\"\nreplayable = {replayable}\n"),
        )
        .unwrap();
    }
    let (manifest, _) = load_manifest_for_dir(&mods_dir.join("tricky")).unwrap();
    assert!(!manifest.replayable);
    let (manifest, _) = load_manifest_for_dir(&mods_dir.join("fair")).unwrap();
    assert!(manifest.replayable);

    let mods = ModRegistry::discover(assets, mods_dir);
    let state = PlayState::new(PlayStateParams::default());
    let mut recorder = ReplayRecorder::default();
    crate::play::replay::test_support::start_recording(&mut recorder, state.attempt);

    assert_eq!(
        not_replayable_reason(&recorder, &state, &["fair".to_string()], &mods),
        None
    );
    let reason = not_replayable_reason(&recorder, &state, &["fair".into(), "tricky".into()], &mods);
    assert!(reason.unwrap().contains("tricky"));
    // A mod without scripts in the song does not matter.
    assert_eq!(not_replayable_reason(&recorder, &state, &[], &mods), None);
    let _ = fs::remove_dir_all(&base);
}

#[test]
fn replays_are_written_under_the_song_folder_without_overwriting() {
    let dir = std::env::temp_dir().join(format!("heaven-replay-write-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let replay = sample_replay();
    let first = write_replay(&dir, &replay).unwrap();
    let second = write_replay(&dir, &replay).unwrap();
    assert_ne!(first, second);
    assert!(first.starts_with(dir.join("bopeebo")));
    assert_eq!(first.extension().unwrap(), "hrp");
    let loaded = crate::play::replay::load_replay_file(&second).unwrap();
    assert_eq!(loaded.replay.notes, replay.notes);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_replay_that_ends_differently_is_reported() {
    let mut state = PlayState::new(PlayStateParams::default());
    state.song_score = 1500.0;
    state.tallies.sick = 10;
    state.tallies.missed = 1;
    let recorded = ScoreRecord::new(1500, &state.tallies, None);
    assert_eq!(
        crate::play::replay::result_mismatch(&state, &recorded),
        None
    );
    // Hold bonuses depend on the frame times: a few points apart is the same play.
    state.song_score = 1495.0;
    assert_eq!(
        crate::play::replay::result_mismatch(&state, &recorded),
        None
    );
    state.tallies.missed = 2;
    let message = crate::play::replay::result_mismatch(&state, &recorded).unwrap();
    assert!(message.contains("1500"), "{message}");
    state.tallies.missed = 1;
    state.song_score = 1400.0;
    assert!(crate::play::replay::result_mismatch(&state, &recorded).is_some());
}

#[test]
fn old_replays_keep_only_the_last_song_of_the_session() {
    // Engines without `singleAttempt` recorded the songs played before this one too.
    let key = |song_ms, pressed| KeyEvent {
        song_ms,
        key: KeyCode::ArrowLeft,
        pressed,
    };
    let note = |song_ms, pressed| NoteInput {
        song_ms,
        latency_ms: 0.0,
        key: Some(KeyCode::ArrowLeft),
        lane: NoteDirection::Left,
        pressed,
    };
    let mut replay = sample_replay();
    replay.keys = vec![
        key(900.0, true),
        key(90_000.0, false),
        key(600.0, true),
        key(80_000.0, false),
        key(-125.0, true),
        // Out of order by less than a restart: the same play.
        key(-130.0, false),
        key(700.0, true),
    ];
    replay.notes = vec![note(90_000.0, true), note(517.0, true), note(600.0, false)];
    let (old, _) = decode_replay(&encode_replay(&replay).unwrap()).unwrap();
    assert_eq!(old.keys, replay.keys[4..]);
    assert_eq!(old.notes, replay.notes[1..]);

    // New replays hold one play by construction and are read as they are.
    replay.header.single_attempt = true;
    let (new, _) = decode_replay(&encode_replay(&replay).unwrap()).unwrap();
    assert_eq!(new.keys, replay.keys);
    assert_eq!(new.notes, replay.notes);
}

#[test]
fn leaving_a_song_forgets_its_recorded_keys() {
    let mut app = App::new();
    app.init_resource::<ButtonInput<KeyCode>>()
        .insert_resource(Controls::default())
        .insert_resource(AppScene {
            current: ActiveScene::Play,
            ..Default::default()
        })
        .insert_resource(PlayState::new(PlayStateParams::default()))
        .init_resource::<ReplayRecorder>()
        .init_resource::<ReplayPlayer>()
        .add_systems(Update, drive_replay_input);
    let play = |app: &mut App, key: KeyCode| {
        app.world_mut().resource_mut::<AppScene>().current = ActiveScene::Play;
        {
            // Every song a menu launches is attempt 1 of a new state.
            let mut state = app.world_mut().resource_mut::<PlayState>();
            state.attempt = 1;
            state.phase = PlayPhase::Playing;
        }
        app.update();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(key);
        app.update();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        let recorded = app.world().resource::<ReplayRecorder>().key_events();
        recorded.iter().map(|ev| ev.key).collect::<Vec<_>>()
    };
    assert_eq!(play(&mut app, KeyCode::ArrowLeft), [KeyCode::ArrowLeft]);
    app.world_mut().resource_mut::<AppScene>().current = ActiveScene::MainMenu;
    app.update();
    assert_eq!(play(&mut app, KeyCode::ArrowUp), [KeyCode::ArrowUp]);
}
