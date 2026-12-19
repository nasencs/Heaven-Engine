//! WebAssembly audio effects (`core::audio::fx::wasm`): the module contract, the sandbox
//! (imports, memory, fuel) and their handling by the script audio-fx handler.

use std::fs;
use std::sync::Arc;

use crate::audio::SongAudioPlayer;
use crate::core::audio::fx::dsp::Effect;
use crate::core::audio::fx::param::{ParamSet, ParamSpec};
use crate::core::audio::fx::wasm::{MAX_WASM_MEMORY_BYTES, WasmEffect};
use crate::core::audio::fx::{BusId, FxError, MixBuses};
use crate::mods::ModRegistry;
use crate::play::plugin::audio_fx::{AudioFxEnv, ScriptAudioFx};
use crate::scripting::effects::wasm_param_specs;
use crate::scripting::{AudioFxCommand, AudioTarget};

/// A gain effect: `set_param(0, v)` sets the gain, `init` records the rate in a global.
const GAIN: &str = r#"
(module
  (memory (export "memory") 1)
  (global $gain (mut f32) (f32.const 1))
  (global $rate (export "rate") (mut f32) (f32.const 0))
  (func (export "buffer") (result i32) (i32.const 1024))
  (func (export "init") (param f32) (global.set $rate (local.get 0)))
  (func (export "set_param") (param i32 f32)
    (if (i32.eqz (local.get 0)) (then (global.set $gain (local.get 1)))))
  (func (export "process") (param $frames i32) (param $ch i32)
    (local $i i32) (local $n i32) (local $p i32)
    (local.set $n (i32.mul (local.get $frames) (local.get $ch)))
    (block $done
      (loop $next
        (br_if $done (i32.ge_u (local.get $i) (local.get $n)))
        (local.set $p (i32.add (i32.const 1024) (i32.shl (local.get $i) (i32.const 2))))
        (f32.store (local.get $p) (f32.mul (f32.load (local.get $p)) (global.get $gain)))
        (local.set $i (i32.add (local.get $i) (i32.const 1)))
        (br $next)))))
"#;

fn module(wat_src: &str) -> Vec<u8> {
    wat::parse_str(wat_src).expect("valid wat")
}

fn gain_params() -> Arc<ParamSet> {
    Arc::new(ParamSet::new(&[ParamSpec::new("gain", 0.0, 4.0, 0.5)]))
}

/// A module with the given extra body that otherwise satisfies the contract.
fn with_process(body: &str) -> Vec<u8> {
    module(&format!(
        r#"(module
          (memory (export "memory") 1)
          (func (export "buffer") (result i32) (i32.const 0))
          (func (export "process") (param $frames i32) (param $ch i32) {body}))"#
    ))
}

#[test]
fn a_wasm_effect_processes_in_place_with_its_parameters() {
    let params = gain_params();
    let (mut fx, status) =
        WasmEffect::new(&module(GAIN), Arc::clone(&params), 48_000).expect("loads");
    assert_eq!(fx.latency_frames(), 0, "no worker, no latency");

    // The declared default (0.5) was sent at load.
    let mut buf = vec![0.4f32; 2 * 300];
    fx.process(&mut buf, 2, 48_000.0);
    assert!(
        buf.iter().all(|s| (s - 0.2).abs() < 1e-6),
        "{:?}",
        &buf[..4]
    );

    // A changed parameter reaches the module before the next block.
    params.get(0).expect("gain").set(2.0);
    let mut buf = vec![0.25f32; 2 * 2048];
    fx.process(&mut buf, 2, 48_000.0);
    assert!(
        buf.iter().all(|s| (s - 0.5).abs() < 1e-6),
        "longer than one buffer too"
    );
    assert!(!status.failed());
    assert!(status.processed_blocks() >= 3);
}

#[test]
fn a_module_that_runs_out_of_fuel_or_traps_is_disabled_and_plays_dry() {
    for (body, needle) in [
        ("(loop $l (br $l))", "budget"),
        ("(unreachable)", "trapped"),
    ] {
        // `process(0, ..)` at load must succeed: misbehave only on real blocks.
        let wasm = with_process(&format!(
            "(if (i32.gt_u (local.get $frames) (i32.const 0)) (then {body}))"
        ));
        let (mut fx, status) =
            WasmEffect::new(&wasm, Arc::new(ParamSet::new(&[])), 48_000).expect("loads");
        let mut buf = vec![0.3f32; 2 * 64];
        fx.process(&mut buf, 2, 48_000.0);
        assert!(status.failed(), "{body}");
        let message = status.take_error().expect("an error to report");
        assert!(
            message.contains(needle) && message.contains("disabled"),
            "{message}"
        );
        assert!(status.take_error().is_none(), "reported once");
        assert!(buf.iter().all(|s| *s == 0.3), "the failed block stays dry");
        fx.process(&mut buf, 2, 48_000.0);
        assert!(buf.iter().all(|s| *s == 0.3), "later blocks play dry");
    }
}

#[test]
fn non_finite_output_is_silenced() {
    let wasm = with_process(
        "(f32.store (i32.const 0) (f32.div (f32.const 0) (f32.const 0)))
         (f32.store (i32.const 4) (f32.div (f32.const 1) (f32.const 0)))",
    );
    let (mut fx, _) = WasmEffect::new(&wasm, Arc::new(ParamSet::new(&[])), 48_000).expect("loads");
    let mut buf = vec![0.5f32; 4];
    fx.process(&mut buf, 2, 48_000.0);
    assert_eq!(buf, vec![0.0, 0.0, 0.5, 0.5]);
}

#[test]
fn modules_outside_the_contract_or_the_sandbox_are_refused() {
    let none = || Arc::new(ParamSet::new(&[]));
    let pages = MAX_WASM_MEMORY_BYTES / 65_536 + 1;
    for (wasm, needle) in [
        (b"not wasm".to_vec(), "invalid module"),
        (
            module(
                r#"(module (import "env" "log" (func)) (memory (export "memory") 1)
                   (func (export "buffer") (result i32) (i32.const 0))
                   (func (export "process") (param i32 i32)))"#,
            ),
            "may not import anything, it imports env.log",
        ),
        (
            module(
                r#"(module (memory (export "memory") 1) (func (export "buffer") (result i32) (i32.const 0)))"#,
            ),
            "process",
        ),
        (
            module(
                r#"(module (memory (export "memory") 1)
                   (func (export "buffer") (result i32) (i32.const 60000))
                   (func (export "process") (param i32 i32)))"#,
            ),
            "does not fit",
        ),
        (
            module(&format!(
                r#"(module (memory (export "memory") {pages})
                   (func (export "buffer") (result i32) (i32.const 0))
                   (func (export "process") (param i32 i32)))"#
            )),
            "instantiate",
        ),
        (
            module(
                r#"(module (memory (export "memory") 1)
                   (func (export "buffer") (result i32) (i32.const 0))
                   (func (export "process") (param i32 i32))
                   (func (export "set_param") (param i32)))"#,
            ),
            "set_param",
        ),
    ] {
        let err = WasmEffect::new(&wasm, none(), 48_000)
            .err()
            .expect("refused");
        assert!(err.contains(needle), "{err} should mention {needle}");
    }

    // Growing memory past the limit fails inside the module (memory.grow gives -1).
    let grows = with_process(&format!(
        "(if (i32.ne (memory.grow (i32.const {pages})) (i32.const -1)) (then (unreachable)))"
    ));
    let (mut fx, status) = WasmEffect::new(&grows, none(), 48_000).expect("loads");
    let mut buf = vec![0.1f32; 8];
    fx.process(&mut buf, 2, 48_000.0);
    assert!(!status.failed(), "{:?}", status.take_error());
}

#[test]
fn parameter_files_keep_their_order_and_check_ranges() {
    let specs = wasm_param_specs(r#"{ "params": [["mix", 0, 1, 0.5], ["drive", 1, 10, 2]] }"#)
        .expect("parses");
    let names: Vec<&str> = specs.iter().map(|s| s.name.as_ref()).collect();
    assert_eq!(
        names,
        vec!["mix", "drive"],
        "declaration order = set_param index"
    );
    assert!(wasm_param_specs("{}").expect("none").is_empty());
    for bad in [
        r#"{ "params": [["x", 1, 0, 0]] }"#,
        r#"{ "params": [["x", 0, 1]] }"#,
        r#"{ "params": [[1, 0, 1, 0]] }"#,
        r#"{ "params": {"x": [0, 1, 0]} }"#,
        "{",
    ] {
        assert!(wasm_param_specs(bad).is_err(), "{bad}");
    }
}

#[test]
fn the_handler_adds_wasm_effects_from_mod_files() {
    let dir = std::env::temp_dir().join(format!("heaven-wasm-fx-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("effects")).expect("effects dir");
    fs::write(dir.join("effects/gain.wasm"), module(GAIN)).expect("write");
    fs::write(
        dir.join("effects/gain.json"),
        r#"{ "params": [["gain", 0, 4, 0.5]] }"#,
    )
    .expect("write");
    fs::write(dir.join("effects/broken.wasm"), b"nope").expect("write");
    let mods = ModRegistry::discover(dir.clone(), dir.join("mods-missing"));
    let buses = MixBuses::detached(48_000);
    let song = SongAudioPlayer::default();
    let env = AudioFxEnv {
        mods: Some(&mods),
        buses: Some(&buses),
        song: &song,
        sounds: None,
        sinks: None,
    };
    let mut fx = ScriptAudioFx::default();
    let add = |name: &str, id: &str| AudioFxCommand::AddWasm {
        target: AudioTarget::Bus("music".into()),
        name: name.into(),
        id: id.into(),
    };
    fx.apply(&add("g", "gain"), &env).expect("adds");
    let music = buses.get(BusId::MUSIC).expect("music bus");
    assert_eq!(music.fx().latency_frames(), 0);
    fx.apply(
        &AudioFxCommand::Set {
            name: "g".into(),
            param: "gain".into(),
            value: 9.0,
        },
        &env,
    )
    .expect("set");
    assert_eq!(
        music.fx().param("g", "gain"),
        Ok(4.0),
        "clamped to the declared range"
    );
    for id in ["broken", "missing", "../escape"] {
        let err = fx.apply(&add("x", id), &env).expect_err("refused");
        assert!(
            matches!(&err, FxError::Script { id: got, .. } if *got == format!("wasm:{id}")),
            "{err:?}"
        );
    }
    assert_eq!(fx.effect_script_count(), 1);
    let _ = fs::remove_dir_all(dir);
}
