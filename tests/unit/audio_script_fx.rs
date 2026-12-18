//! Script effects: the native block helpers, the audio-thread node with its worker thread,
//! the Rhai and Lua hosts and the latency handling of chains.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::core::audio::fx::dsp::Effect;
use crate::core::audio::fx::param::{ParamSet, ParamSpec};
use crate::core::audio::fx::script::{SCRIPT_BLOCK_FRAMES, script_latency_frames};
use crate::core::audio::fx::{DspBlock, DspProgram, FxChain, ScriptEffect, ScriptFxStatus};
use crate::scripting::effects::load_effect_source;

const RATE: u32 = 48_000;

fn block(samples: &[[f32; 2]]) -> DspBlock {
    let mut b = DspBlock::new(samples.len(), 2, RATE as f32);
    for (f, [l, r]) in samples.iter().enumerate() {
        b.set(f as i64, 0, *l);
        b.set(f as i64, 1, *r);
    }
    b
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-5
}

#[test]
fn block_helpers_shape_the_signal() {
    let mut b = block(&[[1.0, -1.0], [0.5, 0.5], [0.25, -0.25]]);
    assert_eq!(b.get(3, 0), 0.0, "outside the block reads silence");
    b.set(-1, 0, 9.0);
    b.set(0, 2, 9.0);
    b.set(1, 1, f32::NAN);
    assert_eq!(b.get(1, 1), 0.0, "non-finite writes are silenced");

    b.gain_ramp(0.0, 1.0);
    assert!(close(b.get(0, 0), 0.0) && close(b.get(1, 0), 0.25) && close(b.get(2, 0), 0.25));

    let mut d = block(&[[1.0, -1.0], [0.1, 0.0]]);
    d.drive(10.0);
    assert!(
        close(d.get(0, 0), 1.0) && close(d.get(0, 1), -1.0),
        "full scale stays"
    );
    assert!(d.get(1, 0) > 0.1, "quiet samples are pushed up");

    let mut c = block(&[[0.3, -0.3]]);
    c.crush(2.0);
    assert!(close(c.get(0, 0), 0.5) && close(c.get(0, 1), -0.5));

    let dry = block(&[[1.0, 1.0]]);
    let mut wet = block(&[[0.0, 0.0]]);
    wet.mix(&dry, 0.25);
    assert!(close(wet.get(0, 0), 0.75), "{}", wet.get(0, 0));

    let mut p = block(&[[1.0, 1.0]]);
    p.pan(1.0);
    assert!(close(p.get(0, 0), 0.0) && p.get(0, 1) > 1.4);
    assert!(close(p.peak(), p.get(0, 1)));
    p.clear();
    assert_eq!(p.peak(), 0.0);
}

/// Multiplies by its first parameter.
struct Scale;

impl DspProgram for Scale {
    fn process(&mut self, block: &mut DspBlock, params: &[f32]) -> Result<(), String> {
        block.gain(params.first().copied().unwrap_or(1.0));
        Ok(())
    }
}

/// Fails on its third block.
struct FailsLater(u32);

impl DspProgram for FailsLater {
    fn process(&mut self, block: &mut DspBlock, _: &[f32]) -> Result<(), String> {
        self.0 += 1;
        if self.0 >= 3 {
            return Err("boom".to_string());
        }
        block.gain(0.0);
        Ok(())
    }
}

fn spawn(program: Box<dyn DspProgram>, gain: f32) -> (ScriptEffect, Arc<ScriptFxStatus>) {
    let params = Arc::new(ParamSet::new(&[ParamSpec::new("gain", 0.0, 4.0, gain)]));
    ScriptEffect::spawn(program, params, RATE, "test-fx".to_string()).expect("thread")
}

/// A ramp, so every frame is distinct: frame `n` is `n / 1e5` on both channels.
fn ramp(from: usize, frames: usize) -> Vec<f32> {
    (from..from + frames)
        .flat_map(|n| {
            let v = n as f32 / 1e5;
            [v, v]
        })
        .collect()
}

/// Runs `fx` over `frames` frames of the ramp in device-sized chunks, waiting between chunks
/// like a device would, and returns the output.
fn run_paced(fx: &mut dyn Effect, frames: usize) -> Vec<f32> {
    let chunk = 512;
    let mut out = Vec::with_capacity(frames * 2);
    let mut at = 0;
    while at < frames {
        let n = chunk.min(frames - at);
        let mut buf = ramp(at, n);
        fx.process(&mut buf, 2, RATE as f32);
        out.extend_from_slice(&buf);
        at += n;
        std::thread::sleep(Duration::from_millis(4));
    }
    out
}

#[test]
fn a_script_effect_plays_its_blocks_after_a_fixed_latency() {
    let (mut fx, status) = spawn(Box::new(Scale), 0.5);
    let latency = script_latency_frames(RATE);
    assert_eq!(fx.latency_frames(), latency);
    assert_eq!(latency % SCRIPT_BLOCK_FRAMES, 0);
    assert!(latency as f32 >= RATE as f32 * 0.048);

    let frames = latency + 40 * SCRIPT_BLOCK_FRAMES;
    let out = run_paced(&mut fx, frames);
    for n in 0..latency {
        assert_eq!(
            out[n * 2],
            0.0,
            "silent before the first block is due (frame {n})"
        );
    }
    let mut wet = 0;
    for n in latency..frames {
        let input = (n - latency) as f32 / 1e5;
        let got = out[n * 2];
        // Each frame is the input of `latency` frames ago: processed, or dry if late.
        assert!(
            close(got, input * 0.5) || close(got, input),
            "frame {n}: {got} vs {input}"
        );
        if close(got, input * 0.5) && input != 0.0 {
            wet += 1;
        }
    }
    assert!(wet > (frames - latency) / 2, "most blocks processed: {wet}");
    assert!(status.processed_blocks() > 0);
    assert!(!status.failed());
}

#[test]
fn a_failing_script_plays_dry_with_the_same_latency_and_reports_once() {
    let (mut fx, status) = spawn(Box::new(FailsLater(0)), 1.0);
    let latency = fx.latency_frames();
    let frames = latency + 20 * SCRIPT_BLOCK_FRAMES;
    let out = run_paced(&mut fx, frames);
    assert!(status.failed());
    assert_eq!(status.take_error().as_deref(), Some("boom"));
    assert_eq!(status.take_error(), None, "the error is taken once");
    // After the failure every block is dry, still delayed by the latency.
    let tail = frames - 4 * SCRIPT_BLOCK_FRAMES;
    for n in tail..frames {
        let input = (n - latency) as f32 / 1e5;
        assert!(close(out[n * 2], input), "frame {n}");
    }
}

#[test]
fn a_bypassed_script_effect_keeps_its_latency() {
    let chain = FxChain::new();
    let params = Arc::new(ParamSet::new(&[ParamSpec::new("gain", 0.0, 4.0, 0.0)]));
    let (fx, _status) = ScriptEffect::spawn(Box::new(Scale), Arc::clone(&params), RATE, "t".into())
        .expect("thread");
    let latency = fx.latency_frames();
    chain
        .insert_effect("mute", "script:test".into(), Box::new(fx), params)
        .expect("insert");
    assert_eq!(chain.latency_frames(), latency);
    chain.set_bypass("mute", true).expect("bypass");
    assert_eq!(chain.latency_frames(), latency, "bypass keeps the timing");

    let frames = latency + 8 * SCRIPT_BLOCK_FRAMES;
    let mut buf = ramp(0, frames);
    chain.process(&mut buf, 2, RATE as f32);
    for n in latency..frames {
        let input = (n - latency) as f32 / 1e5;
        assert!(close(buf[n * 2], input), "frame {n}: dry and delayed");
    }
    chain.remove("mute");
    assert_eq!(chain.latency_frames(), 0);
}

fn run_program(program: &mut dyn DspProgram, params: &[f32], samples: &[[f32; 2]]) -> DspBlock {
    let mut b = block(samples);
    program.process(&mut b, params).expect("process");
    b
}

const RHAI_EFFECT: &str = r#"
fn params() { #{ level: [0.0, 2.0, 0.5], crush_bits: [1, 24, 24] } }
fn init(rate) { this.rate = rate; this.calls = 0; }
fn process(buf, p) {
    this.calls += 1;
    dsp_gain(buf, p.level);
    // Per-sample access: the last frame of the left channel counts the calls.
    buf.set(buf.frames - 1, 0, this.calls);
    if buf.rate != this.rate { throw "rate"; }
}
"#;

const LUA_EFFECT: &str = r#"
params = { level = {0.0, 2.0, 0.5}, crush_bits = {1, 24, 24} }
local rate, calls = 0, 0
function init(r) rate = r end
function process(buf, p)
  calls = calls + 1
  dsp_gain(buf, p.level)
  buf:set(buf.frames, 1, calls)
  if buf.rate ~= rate then error("rate") end
end
"#;

fn check_host(ext: &str, source: &str) {
    let path = format!("effects/test.{ext}");
    let (mut program, params) = load_effect_source(Path::new(&path), source, RATE).expect("loads");
    let names: Vec<&str> = params.iter().map(|p| p.name.as_ref()).collect();
    assert_eq!(names, ["crush_bits", "level"], "{ext}: sorted names");
    assert_eq!(params[1].default, 0.5);
    for call in 1..=3 {
        let out = run_program(program.as_mut(), &[24.0, 2.0], &[[0.25, -0.25], [0.0, 0.0]]);
        assert!(
            close(out.get(0, 0), 0.5) && close(out.get(0, 1), -0.5),
            "{ext}"
        );
        assert_eq!(
            out.get(1, 0),
            call as f32,
            "{ext}: state kept between blocks"
        );
    }
}

#[test]
fn rhai_and_lua_effect_scripts_share_one_contract() {
    check_host("rhai", RHAI_EFFECT);
    check_host("lua", LUA_EFFECT);
}

#[test]
fn effect_scripts_report_bad_declarations_and_errors() {
    let load = |ext: &str, src: &str| load_effect_source(Path::new(&format!("x.{ext}")), src, RATE);
    let err = |ext: &str, src: &str| load(ext, src).err().unwrap_or_default();
    assert!(err("rhai", "fn init(r) {}").contains("process"));
    assert!(err("lua", "x = 1").contains("process"));
    assert!(
        err(
            "rhai",
            "fn params() { #{ a: [2, 1, 0] } } fn process(b, p) {}"
        )
        .contains("'a'")
    );
    assert!(err("lua", "params = { a = {0, 1} } function process() end").contains("'a'"));
    assert!(err("txt", "").contains(".rhai or .lua"));

    let (mut p, _) = load("rhai", "fn process(b, p) { throw \"bad\"; }").expect("loads");
    let mut b = block(&[[0.0, 0.0]]);
    assert!(p.process(&mut b, &[]).unwrap_err().contains("bad"));
    let (mut p, _) = load("lua", "function process(b, p) error('bad') end").expect("loads");
    assert!(p.process(&mut b, &[]).unwrap_err().contains("bad"));
}

#[test]
fn runaway_effect_scripts_are_stopped() {
    let started = Instant::now();
    let (mut p, _) = load_effect_source(Path::new("x.rhai"), "fn process(b, p) { loop {} }", RATE)
        .expect("loads");
    let mut b = block(&[[0.0, 0.0]]);
    assert!(p.process(&mut b, &[]).is_err());
    let (mut p, _) = load_effect_source(
        Path::new("x.lua"),
        "local n = 0 function process(b, p) while true do n = n + 1 end end",
        RATE,
    )
    .expect("loads");
    assert!(p.process(&mut b, &[]).is_err());
    assert!(started.elapsed() < Duration::from_secs(10));
}
