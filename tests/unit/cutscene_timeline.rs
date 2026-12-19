//! Cutscene timelines (`play::cutscene::timeline` / `runner`): file format, track playback,
//! triggers and the countdown / song end they hold.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use serde_json::json;

use crate::input::Controls;
use crate::mods::{ModRegistry, ModStore};
use crate::play::cutscene::runner::tick_cutscene_timeline;
use crate::play::cutscene::timeline::{
    ApiCall, CutsceneAction, CutsceneError, CutsceneFrame, CutsceneOrigin, CutscenePlayer,
    CutsceneQueue, CutsceneSource, MEDIA_START_FRAMES, StepWait, TriggerAt, load_cutscene,
    parse_cutscene, trigger_matches_difficulty_variation,
};
use crate::play::playlist::PlayStatePlaylist;
use crate::play::scene::PlayState;
use crate::play::types::{PlayPhase, PlayStateParams};
use crate::scripting::ScriptHost;
use crate::scripting::events::HookKind;
use crate::scripting::value::ScriptValue;

fn frame(dt_s: f64) -> CutsceneFrame {
    CutsceneFrame {
        dt_s,
        beat_length_ms: 500.0,
        ..Default::default()
    }
}

fn calls(actions: &[CutsceneAction]) -> Vec<String> {
    actions
        .iter()
        .filter_map(|a| match a {
            CutsceneAction::Call(c) => Some(c.func.clone()),
            CutsceneAction::StepStarted { .. } => None,
        })
        .collect()
}

#[test]
fn steps_become_scripting_api_calls_and_bad_steps_are_errors() {
    let c = parse_cutscene(
        "intro",
        &json!({
            "unknown_field": 1,
            "steps": [
                { "type": "camera", "zoom": 1.2, "x": 10, "y": 20, "duration_s": 0.5, "wait": true },
                { "type": "anim", "target": "dad", "anim": "singUP" },
                { "type": "sound", "path": "sounds/thunder", "volume": 0.5 },
                { "type": "audio_fx", "op": "add", "args": ["music", "lp", "lowpass"] },
                { "type": "call", "fn": "set_hp", "args": [1.5] },
                { "type": "dialogue", "id": "intro" },
                { "type": "video", "path": "videos/intro" },
                { "type": "wait_beats", "beats": 2 },
                { "type": "wait_input" }
            ],
            "triggers": [{ "song": "Ugh", "at": "start", "story_only": true }]
        }),
    )
    .expect("parses");
    assert!(c.skippable, "skippable by default");
    assert_eq!(c.hide_hud, None);
    let steps = &c.tracks[0];
    let funcs: Vec<Vec<&str>> = steps
        .iter()
        .map(|s| s.calls.iter().map(|c| c.func.as_str()).collect())
        .collect();
    assert_eq!(
        funcs,
        vec![
            vec!["pan_cam", "zoom"],
            vec!["play_anim"],
            vec!["play_snd"],
            vec!["fx_add"],
            vec!["set_hp"],
            vec!["start_dialogue"],
            vec!["play_video"],
            vec![],
            vec![],
        ]
    );
    assert_eq!(steps[0].wait, StepWait::Seconds(0.5));
    assert_eq!(
        steps[2].calls[0].args,
        vec![
            ScriptValue::String("cutscene".into()),
            ScriptValue::String("sounds/thunder".into()),
            ScriptValue::Float(0.5),
        ]
    );
    assert_eq!(steps[5].wait, StepWait::Dialogue);
    assert_eq!(steps[6].wait, StepWait::Video);
    assert_eq!(steps[7].wait, StepWait::Beats(2.0));
    assert_eq!(steps[8].wait, StepWait::Input);
    assert_eq!(c.triggers[0].song, "ugh");
    assert_eq!(c.triggers[0].at, TriggerAt::Start);
    assert!(c.triggers[0].story_only);

    for (bad, needle) in [
        (
            json!({ "steps": [{ "type": "explode" }] }),
            "unknown step type 'explode'",
        ),
        (
            json!({ "steps": [{ "type": "call", "fn": "no_such_fn" }] }),
            "unknown scripting function 'no_such_fn'",
        ),
        (
            json!({ "steps": [{ "type": "call", "fn": "set_hp", "args": [] }] }),
            "'set_hp' takes",
        ),
        (
            json!({ "tracks": [[], [{ "type": "camera", "x": 1 }]] }),
            "track 2, step 1: 'camera' step needs both 'x' and 'y'",
        ),
        (
            json!({ "steps": [], "triggers": [{ "song": "a", "at": "noon" }] }),
            "unknown trigger",
        ),
        (json!({}), "needs 'tracks' or 'steps'"),
    ] {
        let err = parse_cutscene("bad", &bad).expect_err("rejected");
        assert!(
            err.to_string().contains(needle),
            "{err} should mention {needle}"
        );
    }
}

#[test]
fn tracks_run_in_parallel_and_waits_hold_only_their_track() {
    let c = Arc::new(
        parse_cutscene(
            "t",
            &json!({ "tracks": [
                [ { "type": "wait", "seconds": 0.25 }, { "type": "call", "fn": "set_hp", "args": [1] } ],
                [ { "type": "wait_beats", "beats": 1 }, { "type": "call", "fn": "set_hp", "args": [2] } ],
                [ { "type": "call", "fn": "set_hp", "args": [0.5] }, { "type": "call", "fn": "set_hp", "args": [0.6] } ]
            ]}),
        )
        .expect("parses"),
    );
    let mut player = CutscenePlayer::new(c, CutsceneOrigin::Other);

    // Frame 1: every track starts; the third has no waits and finishes at once. A wait that
    // starts this frame does not count this frame's time.
    let first = player.advance(&frame(1.0));
    assert_eq!(calls(&first), vec!["set_hp", "set_hp"]);
    assert!(first.contains(&CutsceneAction::StepStarted {
        track: 1,
        step: 0,
        kind: "wait_beats".into(),
    }));
    assert!(!player.finished());

    // 0.25 s later the first track goes on; one beat at 120 BPM is 0.5 s.
    let second = player.advance(&frame(0.25));
    assert_eq!(calls(&second), vec!["set_hp"]);
    assert!(!player.finished());
    assert!(calls(&player.advance(&frame(0.2))).is_empty());
    assert_eq!(calls(&player.advance(&frame(0.1))), vec!["set_hp"]);
    assert!(player.finished());

    player.restart();
    assert!(!player.finished());
    assert_eq!(calls(&player.advance(&frame(0.0))).len(), 2);
}

#[test]
fn input_and_media_waits_follow_the_key_and_the_dialogue_or_video() {
    let c = Arc::new(
        parse_cutscene(
            "m",
            &json!({ "steps": [
                { "type": "wait_input" },
                { "type": "dialogue", "id": "talk" },
                { "type": "video", "path": "missing" }
            ]}),
        )
        .expect("parses"),
    );
    let mut player = CutscenePlayer::new(c, CutsceneOrigin::Other);
    let pressed = CutsceneFrame {
        accept_pressed: true,
        ..frame(0.016)
    };
    // The press of the frame the wait starts does not count.
    assert!(calls(&player.advance(&pressed)).is_empty());
    assert!(calls(&player.advance(&frame(0.016))).is_empty());
    assert_eq!(calls(&player.advance(&pressed)), vec!["start_dialogue"]);

    // The dialogue starts a frame later, plays, then ends: the video step follows.
    let talking = CutsceneFrame {
        dialogue_active: true,
        ..frame(0.016)
    };
    assert!(calls(&player.advance(&frame(0.016))).is_empty());
    for _ in 0..(MEDIA_START_FRAMES * 2) {
        assert!(calls(&player.advance(&talking)).is_empty());
    }
    assert_eq!(calls(&player.advance(&frame(0.016))), vec!["play_video"]);

    // A video that never starts (missing file) ends the step after MEDIA_START_FRAMES frames.
    for _ in 1..MEDIA_START_FRAMES {
        player.advance(&frame(0.016));
        assert!(!player.finished());
    }
    player.advance(&frame(0.016));
    assert!(player.finished());
}

fn cutscene(value: serde_json::Value) -> Arc<crate::play::cutscene::timeline::Cutscene> {
    Arc::new(parse_cutscene("c", &value).expect("parses"))
}

#[test]
fn triggers_queue_once_per_song_and_story_only_needs_story_mode() {
    let start = cutscene(json!({ "steps": [], "triggers": [
        { "song": "ugh", "at": "start", "story_only": true },
        { "song": "ugh", "at": "beat", "beat": 8 },
        { "song": "ugh", "at": "end" },
        { "song": "guns", "at": "start" }
    ]}));

    let mut freeplay = CutsceneQueue::default();
    freeplay.register("Ugh", false, vec![Arc::clone(&start)]);
    assert!(
        !freeplay.trigger_start(),
        "story_only skipped outside story mode"
    );

    let mut q = CutsceneQueue::default();
    q.register("ugh", true, vec![start]);
    assert!(q.trigger_start());
    assert!(!q.trigger_start(), "start plays once");
    assert!(q.has_queued(CutsceneOrigin::SongStart));
    assert!(q.take_next().is_some());

    q.trigger_beats(7.5);
    assert!(!q.is_busy());
    q.trigger_beats(8.0);
    q.trigger_beats(9.0);
    assert!(q.take_next().is_some());
    assert!(q.take_next().is_none(), "a beat fires once");

    assert!(q.trigger_end());
    assert!(!q.trigger_end());
    assert!(q.take_next().is_some());

    // A retry plays `end` and `beat` cutscenes again, not `start` ones.
    q.rearm_for_retry();
    assert!(!q.trigger_start());
    q.trigger_beats(8.0);
    assert!(q.trigger_end());
}

#[test]
fn skips_need_a_skippable_cutscene_and_can_be_canceled() {
    let mut q = CutsceneQueue::default();
    assert!(!q.request_skip(), "nothing playing");
    q.playing = Some(CutscenePlayer::new(
        cutscene(json!({ "skippable": false, "steps": [] })),
        CutsceneOrigin::Other,
    ));
    assert!(!q.request_skip());
    q.playing = Some(CutscenePlayer::new(
        cutscene(json!({ "steps": [] })),
        CutsceneOrigin::Other,
    ));
    assert!(q.request_skip());
    assert!(!q.request_skip(), "already asked");
    q.cancel_skip();
    assert!(!q.take_skip());
    assert!(q.request_skip());
    assert!(q.take_skip());
}

fn temp_mods(tag: &str, files: &[(&str, serde_json::Value)]) -> (PathBuf, ModRegistry) {
    let dir = std::env::temp_dir().join(format!("heaven-cutscene-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let cut_dir = dir.join("gameplay/cutscenes");
    fs::create_dir_all(&cut_dir).expect("temp dir");
    for (name, value) in files {
        fs::write(cut_dir.join(name), value.to_string()).expect("write cutscene");
    }
    let mods = ModRegistry::discover(dir.clone(), dir.join("mods-missing"));
    (dir, mods)
}

fn timeline_app(mods: &ModRegistry, song_id: &str) -> App {
    let mut state = PlayState::new(PlayStateParams::default());
    state.chart.song_id = song_id.to_string();
    state.phase = PlayPhase::Loading;
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            100,
        )))
        .init_resource::<ButtonInput<KeyCode>>()
        .insert_resource(Controls::default())
        .insert_resource(mods.clone())
        .insert_resource(ScriptHost::with_registry(mods.clone()))
        .insert_resource(PlayStatePlaylist::default())
        .insert_resource(state)
        .add_systems(Update, tick_cutscene_timeline);
    app
}

fn take_hooks(app: &mut App) -> Vec<HookKind> {
    std::mem::take(&mut app.world_mut().resource_mut::<PlayState>().pending_hooks)
        .into_iter()
        .map(|(k, _)| k)
        .collect()
}

#[test]
fn a_start_cutscene_holds_the_countdown_and_its_calls_run_as_script_calls() {
    let (dir, mods) = temp_mods(
        "start",
        &[
            (
                "intro.json",
                json!({
                    "triggers": [{ "song": "test-song", "at": "start" }],
                    "tracks": [
                        [ { "type": "camera", "zoom": 1.3, "duration_s": 0.25, "wait": true } ],
                        [ { "type": "wait", "seconds": 0.15 } ]
                    ]
                }),
            ),
            ("broken.json", json!({ "steps": [{ "type": "nope" }] })),
        ],
    );
    let mut app = timeline_app(&mods, "test-song");
    app.update();
    {
        let host = app.world().resource::<ScriptHost>();
        assert!(
            host.runtime_errors.iter().any(|e| e.contains("broken")),
            "broken file reported: {:?}",
            host.runtime_errors
        );
    }

    take_hooks(&mut app);
    app.world_mut()
        .resource_mut::<PlayState>()
        .start_countdown();
    {
        let state = app.world().resource::<PlayState>();
        assert!(state.countdown_paused && state.is_in_cutscene);
        assert!(
            !state
                .pending_hooks
                .iter()
                .any(|(k, _)| *k == HookKind::CountdownStart),
            "the countdown waits for the cutscene"
        );
    }
    take_hooks(&mut app);

    // First frame: the cutscene starts and the camera step queues a `zoom` call.
    app.update();
    let hooks = take_hooks(&mut app);
    assert!(hooks.contains(&HookKind::CutsceneStart));
    assert_eq!(
        hooks
            .iter()
            .filter(|k| **k == HookKind::CutsceneStep)
            .count(),
        2
    );
    let pending = app
        .world()
        .resource::<PlayState>()
        .cutscenes
        .pending_calls
        .clone();
    assert_eq!(
        pending,
        vec![(
            "intro".to_string(),
            ApiCall {
                func: "zoom".into(),
                args: vec![
                    ScriptValue::Float(1.3),
                    ScriptValue::Float(0.25),
                    ScriptValue::String("quadOut".into()),
                ],
            }
        )]
    );

    // The play tick runs the calls with the scripts: the zoom becomes a camera tween.
    let world = app.world_mut();
    let mut state = world.remove_resource::<PlayState>().expect("state");
    let mut host = world.remove_resource::<ScriptHost>().expect("host");
    let mut playlist = PlayStatePlaylist::default();
    let mut store = ModStore::with_root(&dir);
    assert!(state.camera.zoom_tween.is_none());
    let cmds = state.run_script_hooks(
        Vec::new(),
        false,
        0.0,
        &mut playlist,
        &mut host,
        &mods,
        &mut store,
    );
    assert!(cmds.is_empty(), "{cmds:?}");
    assert!(
        state.camera.zoom_tween.is_some(),
        "the zoom call started the camera tween"
    );
    assert!(state.cutscenes.pending_calls.is_empty());
    world.insert_resource(state);
    world.insert_resource(host);

    // 0.1 s frames: the camera wait (0.25 s) ends on the third frame after it started, then
    // the countdown starts.
    for _ in 0..2 {
        app.update();
        assert!(app.world().resource::<PlayState>().cutscenes.is_playing());
    }
    take_hooks(&mut app);
    app.update();
    let hooks = take_hooks(&mut app);
    assert!(hooks.contains(&HookKind::CutsceneEnd), "{hooks:?}");
    assert!(hooks.contains(&HookKind::CountdownStart), "{hooks:?}");
    let state = app.world().resource::<PlayState>();
    assert!(!state.countdown_paused && !state.is_in_cutscene);
    assert!(!state.cutscenes.is_playing());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn an_end_cutscene_ends_the_song_and_a_missing_id_is_reported() {
    let (dir, mods) = temp_mods(
        "end",
        &[(
            "outro.json",
            json!({ "steps": [{ "type": "wait", "seconds": 0.05 }] }),
        )],
    );
    assert_eq!(
        load_cutscene(&mods, "nope"),
        Err(CutsceneError::NotFound { id: "nope".into() })
    );
    let mut app = timeline_app(&mods, "test-song");
    {
        let mut state = app.world_mut().resource_mut::<PlayState>();
        state.phase = PlayPhase::Playing;
        state.is_in_cutscene = true;
        state
            .cutscenes
            .request(CutsceneSource::Id("nope".into()), CutsceneOrigin::Other);
        state
            .cutscenes
            .request(CutsceneSource::Id("outro".into()), CutsceneOrigin::SongEnd);
    }
    app.update();
    assert!(
        app.world()
            .resource::<ScriptHost>()
            .runtime_errors
            .iter()
            .any(|e| e.contains("'nope' not found"))
    );
    assert!(app.world().resource::<PlayState>().cutscenes.is_playing());
    for _ in 0..3 {
        app.update();
    }
    let state = app.world().resource::<PlayState>();
    assert_eq!(state.phase, PlayPhase::Ended);
    assert!(!state.is_in_cutscene && !state.cutscenes.is_busy());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_skip_waits_one_frame_for_the_hook_then_ends_the_cutscene_and_starts_the_countdown() {
    let (dir, mods) = temp_mods(
        "skip",
        &[(
            "long.json",
            json!({
                "triggers": [{ "song": "test-song", "at": "start" }],
                "steps": [{ "type": "wait", "seconds": 60 }]
            }),
        )],
    );
    let mut app = timeline_app(&mods, "test-song");
    app.update();
    app.world_mut()
        .resource_mut::<PlayState>()
        .start_countdown();
    app.update();
    take_hooks(&mut app);

    // A script canceled the skip: the cutscene keeps playing.
    app.world_mut()
        .resource_mut::<PlayState>()
        .request_cutscene_skip();
    assert_eq!(take_hooks(&mut app), vec![HookKind::CutsceneSkip]);
    app.world_mut()
        .resource_mut::<PlayState>()
        .cutscenes
        .cancel_skip();
    app.update();
    assert!(app.world().resource::<PlayState>().cutscenes.is_playing());

    app.world_mut()
        .resource_mut::<PlayState>()
        .request_cutscene_skip();
    take_hooks(&mut app);
    app.update();
    let hooks = take_hooks(&mut app);
    assert!(hooks.contains(&HookKind::CutsceneEnd), "{hooks:?}");
    assert!(hooks.contains(&HookKind::CountdownStart), "{hooks:?}");
    let state = app.world().resource::<PlayState>();
    assert!(!state.cutscenes.is_playing() && !state.countdown_paused && !state.is_in_cutscene);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_song_end_waits_for_end_cutscenes() {
    let outro = cutscene(json!({
        "steps": [],
        "triggers": [{ "song": "test-song", "at": "end" }]
    }));
    let mut params = PlayStateParams::default();
    params.chart.length_ms = 1000.0;
    let mut state = PlayState::new(params);
    state.cutscenes.register("test-song", false, vec![outro]);
    let mut playlist = PlayStatePlaylist::default();
    state.start_song();
    state.audio_finished = true;

    state.update(0.016, Some(1500.0), &mut playlist);
    assert_ne!(state.phase, PlayPhase::Ended, "the outro plays first");
    assert!(state.is_in_cutscene);
    assert!(state.cutscenes.has_queued(CutsceneOrigin::SongEnd));

    // While it is queued or playing, the song does not end on its own.
    state.update(0.016, Some(1600.0), &mut playlist);
    assert_ne!(state.phase, PlayPhase::Ended);

    // Without end cutscenes the song ends at once.
    let mut plain = PlayState::new({
        let mut p = PlayStateParams::default();
        p.chart.length_ms = 1000.0;
        p
    });
    plain.start_song();
    plain.audio_finished = true;
    plain.update(0.016, Some(1500.0), &mut playlist);
    assert_eq!(plain.phase, PlayPhase::Ended);
}

fn filtered_cutscene(
    id: &str,
    trigger: serde_json::Value,
) -> Arc<crate::play::cutscene::timeline::Cutscene> {
    let value = json!({
        "steps": [{ "type": "wait", "seconds": 0.1 }],
        "triggers": [trigger]
    });
    Arc::new(parse_cutscene(id, &value).expect("valid cutscene"))
}

#[test]
fn parse_trigger_reads_difficulties_and_variations() {
    let c = filtered_cutscene(
        "intro",
        json!({
            "song": "darnell",
            "at": "start",
            "difficulties": ["Pico-Hard", "erect"],
            "variations": ["Pico", ""]
        }),
    );
    let t = &c.triggers[0];
    assert_eq!(t.difficulties, vec!["pico-hard", "erect"]);
    assert_eq!(t.variations, vec!["pico", ""]);
}

#[test]
fn filter_by_difficulties_requires_case_insensitive_exact_match() {
    let c = filtered_cutscene(
        "diff_only",
        json!({
            "song": "test",
            "at": "start",
            "difficulties": ["Pico-Hard", "hard"]
        }),
    );
    let t = &c.triggers[0];
    assert!(trigger_matches_difficulty_variation(t, "pico-hard", "pico"));
    assert!(trigger_matches_difficulty_variation(t, "HARD", "default"));
    assert!(!trigger_matches_difficulty_variation(
        t,
        "pico-normal",
        "pico"
    ));
    assert!(!trigger_matches_difficulty_variation(t, "easy", ""));
}

#[test]
fn filter_by_variations_matches_pico_and_default() {
    let pico = filtered_cutscene(
        "pico_only",
        json!({
            "song": "test",
            "at": "start",
            "variations": ["pico"]
        }),
    );
    let tp = &pico.triggers[0];
    assert!(trigger_matches_difficulty_variation(
        tp,
        "pico-easy",
        "pico"
    ));
    assert!(trigger_matches_difficulty_variation(
        tp,
        "pico-normal",
        "pico"
    ));
    assert!(trigger_matches_difficulty_variation(tp, "pico-hard", ""));
    assert!(!trigger_matches_difficulty_variation(tp, "hard", "default"));
    assert!(!trigger_matches_difficulty_variation(tp, "erect", ""));

    let def = filtered_cutscene(
        "default_only",
        json!({
            "song": "test",
            "at": "start",
            "variations": ["default"]
        }),
    );
    let td = &def.triggers[0];
    assert!(trigger_matches_difficulty_variation(td, "easy", ""));
    assert!(trigger_matches_difficulty_variation(
        td, "normal", "default"
    ));
    assert!(trigger_matches_difficulty_variation(td, "hard", ""));
    assert!(trigger_matches_difficulty_variation(td, "erect", ""));
    assert!(trigger_matches_difficulty_variation(
        td,
        "nightmare",
        "default"
    ));
    assert!(!trigger_matches_difficulty_variation(
        td,
        "pico-hard",
        "pico"
    ));
    assert!(!trigger_matches_difficulty_variation(td, "pico-hard", ""));
}

#[test]
fn queue_triggered_respects_context() {
    let pico = filtered_cutscene(
        "pico_intro",
        json!({ "song": "bopeebo", "at": "start", "variations": ["pico"] }),
    );
    let base = filtered_cutscene(
        "base_intro",
        json!({ "song": "bopeebo", "at": "start", "variations": ["default"] }),
    );

    let mut q = CutsceneQueue::default();
    q.set_context("pico-hard", "pico");
    q.register("bopeebo", false, vec![pico, base]);
    assert!(q.trigger_start());
    let (played, _) = q.take_next().expect("queued pico cutscene");
    assert_eq!(played.id, "pico_intro");
    assert!(q.take_next().is_none());
}
