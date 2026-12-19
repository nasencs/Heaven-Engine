//! Script audio-effect API (`api::audio_fx`) in both backends, and its game-side handler
//! (`play::plugin::audio_fx`).

use std::fs;
use std::path::PathBuf;

use crate::audio::SongAudioPlayer;
use crate::core::audio::fx::{BusId, EffectKind, FxError, MixBuses};
use crate::core::audio::sound::TrackRole;
use crate::mods::{ModRegistry, ModStore};
use crate::play::plugin::audio_fx::{AudioFxEnv, ScriptAudioFx};
use crate::scripting::api::{ScriptCommand, ScriptStateSnapshot};
use crate::scripting::events::{HookKind, ScriptEvent};
use crate::scripting::{AudioFxCommand, AudioTarget, ScriptHost, ScriptSource};
use crate::utils::easing::EaseKind;

fn temp_registry(tag: &str) -> (PathBuf, ModRegistry) {
    let dir = std::env::temp_dir().join(format!("heaven-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("temp dir");
    let mods = ModRegistry::discover(dir.clone(), dir.join("mods-missing"));
    (dir, mods)
}

/// Runs the `create` hook of `code`; returns the audio-fx commands and the runtime errors.
fn run(ext: &str, code: &str, snapshot: ScriptStateSnapshot) -> (Vec<AudioFxCommand>, Vec<String>) {
    let (dir, mods) = temp_registry(&format!("audio-fx-{ext}"));
    let mut host = ScriptHost::with_registry(mods.clone());
    host.load_source(
        ext,
        ScriptSource::inline(format!("fx.{ext}"), format!("fx-{ext}"), code),
    )
    .expect("load");
    let mut store = ModStore::with_root(&dir);
    let mut ctx = host.make_context(snapshot, &mods, &mut store);
    let mut ev = ScriptEvent::new(HookKind::Create);
    host.dispatch(&HookKind::Create, &mut ev, &mut ctx);
    let errors = host.runtime_errors.clone();
    let ctx = host.finalize_context(ctx, &mut store);
    let _ = fs::remove_dir_all(&dir);
    let cmds = ctx
        .commands
        .into_iter()
        .filter_map(|c| match c {
            ScriptCommand::AudioFx(fx) => Some(fx),
            _ => None,
        })
        .collect();
    (cmds, errors)
}

fn snapshot_at(song_ms: f64, beat_ms: f64) -> ScriptStateSnapshot {
    ScriptStateSnapshot {
        song_position_ms: song_ms,
        beat_length_ms: beat_ms,
        ..ScriptStateSnapshot::default()
    }
}

#[test]
fn both_backends_queue_the_same_audio_fx_commands() {
    let rhai = r#"
fn on_create() {
    fx_add("stem:opponent", "radio_hp", "hpf");
    fx_set("radio_hp", "cutoff_hz", 400);
    fx_tween("radio_hp", "cutoff_hz", 1200, 2, "quadOut");
    fx_tween("radio_hp", "q", 2, 0);
    fx_bypass("radio_hp", true);
    audio_pan("snd:laser", -0.5);
    bus_create("Radio");
    bus_volume("radio", 0.5);
    snd_bus("laser", "radio");
    fx_remove("radio_hp");
    fx_clear("music");
}
"#;
    let lua = r#"
function on_create()
    fx_add("stem:opponent", "radio_hp", "hpf")
    fx_set("radio_hp", "cutoff_hz", 400)
    fx_tween("radio_hp", "cutoff_hz", 1200, 2, "quadOut")
    fx_tween("radio_hp", "q", 2, 0)
    fx_bypass("radio_hp", true)
    audio_pan("snd:laser", -0.5)
    bus_create("Radio")
    bus_volume("radio", 0.5)
    snd_bus("laser", "radio")
    fx_remove("radio_hp")
    fx_clear("music")
end
"#;
    let expected = vec![
        AudioFxCommand::Add {
            target: AudioTarget::Stem(TrackRole::OpponentVocal),
            name: "radio_hp".into(),
            kind: EffectKind::HighPass,
        },
        AudioFxCommand::Set {
            name: "radio_hp".into(),
            param: "cutoff_hz".into(),
            value: 400.0,
        },
        AudioFxCommand::Tween {
            name: "radio_hp".into(),
            param: "cutoff_hz".into(),
            value: 1200.0,
            start_song_ms: 1_000.0,
            duration_ms: 1_000.0,
            ease: EaseKind::QuadOut,
        },
        // Zero beats set the value at once.
        AudioFxCommand::Set {
            name: "radio_hp".into(),
            param: "q".into(),
            value: 2.0,
        },
        AudioFxCommand::Bypass {
            name: "radio_hp".into(),
            bypass: true,
        },
        AudioFxCommand::Pan {
            target: AudioTarget::Sound("laser".into()),
            pan: -0.5,
        },
        AudioFxCommand::CreateBus {
            name: "radio".into(),
        },
        AudioFxCommand::BusVolume {
            name: "radio".into(),
            volume: 0.5,
        },
        AudioFxCommand::SoundBus {
            tag: "laser".into(),
            bus: "radio".into(),
        },
        AudioFxCommand::Remove {
            name: "radio_hp".into(),
        },
        AudioFxCommand::Clear {
            target: AudioTarget::Bus("music".into()),
        },
    ];
    for (ext, code) in [("rhai", rhai), ("lua", lua)] {
        // 120 BPM: two beats are one second.
        let (cmds, errors) = run(ext, code, snapshot_at(1_000.0, 500.0));
        assert!(errors.is_empty(), "{ext}: {errors:?}");
        assert_eq!(cmds, expected, "{ext}");
    }
}

#[test]
fn bad_kinds_targets_and_eases_are_script_errors() {
    let cases = [
        (
            "fx_add(\"music\", \"x\", \"flanger\")",
            "unknown effect kind 'flanger'",
        ),
        (
            "fx_add(\"stem:drums\", \"x\", \"lpf\")",
            "unknown stem 'drums'",
        ),
        ("fx_add(\"snd:\", \"x\", \"lpf\")", "empty sound tag"),
        ("fx_add(\"music\", \"\", \"lpf\")", "empty effect name"),
        (
            "fx_tween(\"x\", \"q\", 1, 1, \"wobble\")",
            "unknown ease 'wobble'",
        ),
        ("fx_tween(\"x\", \"q\", 1, -1)", "beats must be 0 or more"),
        ("bus_create(\"a:b\")", "invalid bus name"),
    ];
    for (call, want) in cases {
        let rhai = format!("fn on_create() {{ {call}; }}");
        let lua = format!("function on_create() {call} end");
        for (ext, code) in [("rhai", rhai.as_str()), ("lua", lua.as_str())] {
            let (cmds, errors) = run(ext, code, snapshot_at(0.0, 500.0));
            assert!(cmds.is_empty(), "{ext} {call}: no command queued");
            assert!(
                errors.iter().any(|e| e.contains(want)),
                "{ext} {call}: expected '{want}' in {errors:?}"
            );
        }
    }
}

#[test]
fn audio_targets_parse_buses_stems_and_sounds() {
    assert_eq!(
        AudioTarget::parse(" Music "),
        Ok(AudioTarget::Bus("music".into()))
    );
    assert_eq!(
        AudioTarget::parse("stem:bf"),
        Ok(AudioTarget::Stem(TrackRole::PlayerVocal))
    );
    assert_eq!(
        AudioTarget::parse("stem:inst"),
        Ok(AudioTarget::Stem(TrackRole::Instrumental))
    );
    assert_eq!(
        AudioTarget::parse("snd:Laser"),
        Ok(AudioTarget::Sound("Laser".into())),
        "sound tags keep their case"
    );
    assert!(AudioTarget::parse("").is_err());
}

fn env<'a>(buses: &'a MixBuses, song: &'a SongAudioPlayer) -> AudioFxEnv<'a, 'static, 'static> {
    AudioFxEnv {
        buses: Some(buses),
        song,
        sounds: None,
        sinks: None,
        mods: None,
    }
}

#[test]
fn the_handler_adds_tweens_and_resets_effects() {
    let buses = MixBuses::detached(48_000);
    let song = SongAudioPlayer::default();
    let env = env(&buses, &song);
    let mut fx = ScriptAudioFx::default();

    fx.apply(
        &AudioFxCommand::Add {
            target: AudioTarget::Bus("music".into()),
            name: "lp".into(),
            kind: EffectKind::LowPass,
        },
        &env,
    )
    .expect("add");
    let music = buses.get(BusId::MUSIC).expect("music");
    assert_eq!(music.fx().effect_names(), ["lp"]);

    fx.apply(
        &AudioFxCommand::Tween {
            name: "lp".into(),
            param: "cutoff_hz".into(),
            value: 1_000.0,
            start_song_ms: 0.0,
            duration_ms: 1_000.0,
            ease: EaseKind::Linear,
        },
        &env,
    )
    .expect("tween");
    fx.advance(500.0);
    let mid = music.fx().param("lp", "cutoff_hz").expect("param");
    assert!(
        (mid - 10_500.0).abs() < 1.0,
        "halfway from 20 kHz to 1 kHz: {mid}"
    );
    fx.advance(2_000.0);
    assert_eq!(music.fx().param("lp", "cutoff_hz"), Ok(1_000.0));
    assert_eq!(fx.tween_count(), 0, "finished tweens are dropped");

    // A name is unique: adding it to another target moves it.
    fx.apply(
        &AudioFxCommand::Add {
            target: AudioTarget::Stem(TrackRole::Instrumental),
            name: "lp".into(),
            kind: EffectKind::LowPass,
        },
        &env,
    )
    .expect("move");
    assert!(music.fx().effect_names().is_empty());
    assert_eq!(
        song.stem_fx.chain(TrackRole::Instrumental).effect_names(),
        ["lp"]
    );

    assert_eq!(
        fx.apply(
            &AudioFxCommand::Set {
                name: "lp".into(),
                param: "time_ms".into(),
                value: 1.0,
            },
            &env,
        ),
        Err(FxError::UnknownParam {
            effect: "lp".into(),
            kind: "lowpass".into(),
            param: "time_ms".into(),
            known: "cutoff_hz, q".into(),
        })
    );
    assert_eq!(
        fx.apply(
            &AudioFxCommand::Pan {
                target: AudioTarget::Bus("nope".into()),
                pan: 1.0,
            },
            &env,
        ),
        Err(FxError::UnknownTarget("nope".into()))
    );

    fx.apply(
        &AudioFxCommand::CreateBus {
            name: "radio".into(),
        },
        &env,
    )
    .expect("bus");
    fx.apply(
        &AudioFxCommand::BusVolume {
            name: "radio".into(),
            volume: 0.25,
        },
        &env,
    )
    .expect("volume");
    fx.apply(
        &AudioFxCommand::SoundBus {
            tag: "laser".into(),
            bus: "radio".into(),
        },
        &env,
    )
    .expect("route");
    fx.apply(
        &AudioFxCommand::Pan {
            target: AudioTarget::Sound("laser".into()),
            pan: 0.5,
        },
        &env,
    )
    .expect("pan");
    let route = fx.sound_route("laser");
    assert_eq!(route.bus, BusId(4));
    assert_eq!(route.fx.as_ref().map(|c| c.pan()), Some(0.5));
    assert_eq!(fx.sound_route("other").bus, BusId::SFX);

    fx.reset(Some(&buses), &song);
    assert!(
        song.stem_fx
            .chain(TrackRole::Instrumental)
            .effect_names()
            .is_empty()
    );
    assert_eq!(buses.find("radio").map(|(_, b)| b.volume()), Some(1.0));
    assert_eq!(fx.sound_route("laser").bus, BusId::SFX);
    assert!(
        fx.apply(&AudioFxCommand::Remove { name: "lp".into() }, &env)
            .is_ok(),
        "removing an unknown effect is not an error"
    );
}

#[test]
fn audio_bands_read_silence_without_audio_and_check_their_arguments() {
    for (ext, code) in [
        (
            "rhai",
            "fn on_create() { let b = audio_bands(\"music\", 7); if b.len() != 7 || b[0] != 0.0 || audio_level(\"music\") != 0.0 { throw \"bad\"; } audio_bands(\"music\", 4, 50.0, 8000.0); }",
        ),
        (
            "lua",
            "function on_create() local b = audio_bands(\"music\", 7); if #b ~= 7 or b[1] ~= 0 or audio_level(\"music\") ~= 0 then error(\"bad\") end audio_bands(\"music\", 4, 50, 8000) end",
        ),
    ] {
        let (_, errors) = run(ext, code, snapshot_at(0.0, 500.0));
        assert!(errors.is_empty(), "{ext}: {errors:?}");
    }
    for (call, want) in [
        ("audio_bands(\"music\", 0)", "count must be 1 to 128"),
        ("audio_bands(\"music\", 200)", "count must be 1 to 128"),
        (
            "audio_bands(\"music\", 4, 900, 100)",
            "need 0 < min_hz < max_hz",
        ),
        ("audio_level(\"\")", "empty audio target"),
    ] {
        let rhai = format!("fn on_create() {{ {call}; }}");
        let lua = format!("function on_create() {call} end");
        for (ext, code) in [("rhai", rhai.as_str()), ("lua", lua.as_str())] {
            let (_, errors) = run(ext, code, snapshot_at(0.0, 500.0));
            assert!(
                errors.iter().any(|e| e.contains(want)),
                "{ext} {call}: expected '{want}' in {errors:?}"
            );
        }
    }
}

#[test]
fn audio_bars_read_silence_without_audio_and_check_their_arguments() {
    for (ext, code) in [
        (
            "rhai",
            "fn on_create() { let b = audio_bars(\"stem:inst\", 7); if b.len() != 7 || b[6] != 0.0 { throw \"bad\"; } audio_bars(\"music\", 3, 30.0, 0.0); audio_level(\"stem:player\"); }",
        ),
        (
            "lua",
            "function on_create() local b = audio_bars(\"stem:inst\", 7); if #b ~= 7 or b[7] ~= 0 then error(\"bad\") end audio_bars(\"music\", 3, 30, 0) audio_level(\"stem:player\") end",
        ),
    ] {
        let (_, errors) = run(ext, code, snapshot_at(0.0, 500.0));
        assert!(errors.is_empty(), "{ext}: {errors:?}");
    }
    for (call, want) in [
        ("audio_bars(\"stem:inst\", 0)", "count must be 1 to 32"),
        ("audio_bars(\"stem:inst\", 7, 0, 6)", "need db_range > 0"),
        ("audio_bars(\"snd:boom\", 7)", "cannot be analysed"),
        ("audio_bands(\"stem:drums\", 7)", "unknown stem 'drums'"),
    ] {
        let rhai = format!("fn on_create() {{ {call}; }}");
        let lua = format!("function on_create() {call} end");
        for (ext, code) in [("rhai", rhai.as_str()), ("lua", lua.as_str())] {
            let (_, errors) = run(ext, code, snapshot_at(0.0, 500.0));
            assert!(
                errors.iter().any(|e| e.contains(want)),
                "{ext} {call}: expected '{want}' in {errors:?}"
            );
        }
    }
}

#[test]
fn fx_add_takes_effect_scripts_in_both_backends() {
    for (ext, code) in [
        (
            "rhai",
            "fn on_create() { fx_add(\"stem:inst\", \"wobble\", \"script: tremolo \"); }",
        ),
        (
            "lua",
            "function on_create() fx_add(\"stem:inst\", \"wobble\", \"script: tremolo \") end",
        ),
    ] {
        let (cmds, errors) = run(ext, code, ScriptStateSnapshot::default());
        assert!(errors.is_empty(), "{ext}: {errors:?}");
        assert_eq!(
            cmds,
            vec![AudioFxCommand::AddScript {
                target: AudioTarget::Stem(TrackRole::Instrumental),
                name: "wobble".into(),
                id: "tremolo".into(),
            }],
            "{ext}"
        );
        let wasm = if ext == "rhai" {
            "fn on_create() { fx_add(\"music\", \"crunch\", \"wasm: bitcrush \"); }"
        } else {
            "function on_create() fx_add(\"music\", \"crunch\", \"wasm: bitcrush \") end"
        };
        let (cmds, errors) = run(ext, wasm, ScriptStateSnapshot::default());
        assert!(errors.is_empty(), "{ext}: {errors:?}");
        assert_eq!(
            cmds,
            vec![AudioFxCommand::AddWasm {
                target: AudioTarget::Bus("music".into()),
                name: "crunch".into(),
                id: "bitcrush".into(),
            }],
            "{ext}"
        );
        let bad = if ext == "rhai" {
            "fn on_create() { fx_add(\"music\", \"x\", \"script:\"); }"
        } else {
            "function on_create() fx_add(\"music\", \"x\", \"script:\") end"
        };
        let (cmds, errors) = run(ext, bad, ScriptStateSnapshot::default());
        assert!(cmds.is_empty(), "{ext}");
        assert!(
            errors.iter().any(|e| e.contains("empty effect script id")),
            "{ext}: {errors:?}"
        );
    }
}

#[test]
fn the_handler_runs_effect_scripts_and_reports_their_failures() {
    let (dir, mods) = temp_registry("effect-scripts");
    fs::create_dir_all(dir.join("effects")).expect("effects dir");
    fs::write(
        dir.join("effects/half.rhai"),
        "fn params() { #{ amount: [0.0, 1.0, 0.5] } } fn process(buf, p) { dsp_gain(buf, p.amount); }",
    )
    .expect("write");
    fs::write(
        dir.join("effects/broken.lua"),
        "function process(buf, p) error('nope') end",
    )
    .expect("write");
    let buses = MixBuses::detached(48_000);
    let song = SongAudioPlayer::default();
    let env = AudioFxEnv {
        mods: Some(&mods),
        ..env(&buses, &song)
    };
    let mut fx = ScriptAudioFx::default();
    let add = |name: &str, id: &str, target: &str| AudioFxCommand::AddScript {
        target: AudioTarget::Bus(target.into()),
        name: name.into(),
        id: id.into(),
    };

    fx.apply(&add("half", "half", "music"), &env).expect("adds");
    let music = buses.get(BusId::MUSIC).expect("music bus");
    let latency = crate::core::audio::fx::script::script_latency_frames(48_000);
    assert_eq!(music.fx().latency_frames(), latency);
    assert!((buses.song_latency_ms() - latency as f64 / 48.0).abs() < 1e-9);
    // Declared parameters work with fx_set and report their names.
    fx.apply(
        &AudioFxCommand::Set {
            name: "half".into(),
            param: "amount".into(),
            value: 2.0,
        },
        &env,
    )
    .expect("set");
    assert_eq!(music.fx().param("half", "amount"), Ok(1.0), "clamped");
    assert!(matches!(
        fx.apply(
            &AudioFxCommand::Set {
                name: "half".into(),
                param: "nope".into(),
                value: 0.0,
            },
            &env,
        ),
        Err(FxError::UnknownParam { kind, .. }) if kind == "script:half"
    ));

    // A missing or invalid script is a script error naming the id.
    for id in ["missing", "../escape"] {
        assert!(matches!(
            fx.apply(&add("x", id, "sfx"), &env),
            Err(FxError::Script { id: got, .. }) if got == id
        ));
    }

    // A script that fails at run time is reported once, with its file.
    fx.apply(&add("bad", "broken", "sfx"), &env).expect("adds");
    let sfx = buses.get(BusId::SFX).expect("sfx bus");
    let mut buf = vec![0.25f32; 2 * 8 * 1024];
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    // Under load "too slow" may come first: collect until the failure shows up.
    let mut issues = Vec::new();
    while !issues
        .iter()
        .any(|(_, m): &(String, String)| m.contains("nope"))
        && std::time::Instant::now() < deadline
    {
        sfx.fx().process(&mut buf, 2, 48_000.0);
        issues.extend(fx.effect_script_issues());
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(
        issues
            .iter()
            .any(|(file, msg)| file.ends_with("broken.lua") && msg.contains("nope")),
        "{issues:?}"
    );
    assert_eq!(
        issues.iter().filter(|(_, m)| m.contains("nope")).count(),
        1,
        "the failure is reported once: {issues:?}"
    );

    // Removing an effect stops tracking it; a reset clears everything and the latency.
    fx.apply(&AudioFxCommand::Remove { name: "bad".into() }, &env)
        .expect("remove");
    assert_eq!(sfx.fx().latency_frames(), 0);
    fx.reset(Some(&buses), &song);
    assert_eq!(fx.effect_script_count(), 0);
    assert_eq!(buses.song_latency_ms(), 0.0);
    let _ = fs::remove_dir_all(dir);
}
