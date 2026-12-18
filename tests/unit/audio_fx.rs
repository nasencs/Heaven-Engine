//! `core::audio::fx`: native effects, effect chains with pan, mix buses and the master limiter.

use std::f32::consts::{SQRT_2, TAU};

use crate::core::audio::backend::output::{MixerOutput, VoiceSettings, mixer};
use crate::core::audio::backend::{ChannelCount, SampleRate, Source};
use crate::core::audio::fx::dsp::{Effect, pan_gains};
use crate::core::audio::fx::{
    BusId, EffectKind, FxChain, FxError, MAX_BLOCK_FRAMES, MAX_CHAIN_EFFECTS, MixBuses,
};

const RATE: u32 = 48_000;

fn sine_stereo(freq_hz: f32, frames: usize, amp: f32) -> Vec<f32> {
    (0..frames)
        .flat_map(|i| {
            let v = amp * (TAU * freq_hz * i as f32 / RATE as f32).sin();
            [v, v]
        })
        .collect()
}

fn rms(buf: &[f32]) -> f32 {
    (buf.iter().map(|x| x * x).sum::<f32>() / buf.len().max(1) as f32).sqrt()
}

/// Runs `kind` (after `setup`) over a stereo sine and returns output RMS / input RMS, measured
/// after the filter and the parameter glide have settled.
fn gain_through(kind: EffectKind, setup: &[(&str, f32)], freq_hz: f32) -> f32 {
    let chain = FxChain::new();
    chain.insert("fx", kind, RATE).expect("insert");
    for (param, value) in setup {
        chain.set_param("fx", param, *value).expect("param");
    }
    let input = sine_stereo(freq_hz, RATE as usize / 2, 0.5);
    let mut out = input.clone();
    for block in out.chunks_mut(2 * 512) {
        chain.process(block, 2, RATE as f32);
    }
    let settle = 2 * RATE as usize / 10;
    rms(&out[settle..]) / rms(&input[settle..])
}

#[test]
fn lowpass_and_highpass_split_the_spectrum() {
    let lp = [("cutoff_hz", 500.0)];
    assert!(gain_through(EffectKind::LowPass, &lp, 100.0) > 0.95);
    assert!(gain_through(EffectKind::LowPass, &lp, 8_000.0) < 0.01);
    let hp = [("cutoff_hz", 2_000.0)];
    assert!(gain_through(EffectKind::HighPass, &hp, 100.0) < 0.01);
    assert!(gain_through(EffectKind::HighPass, &hp, 10_000.0) > 0.95);
}

#[test]
fn bandpass_notch_and_peak_act_around_their_centre() {
    let centre = [("cutoff_hz", 1_000.0), ("q", 2.0)];
    assert!(gain_through(EffectKind::BandPass, &centre, 1_000.0) > 0.95);
    assert!(gain_through(EffectKind::BandPass, &centre, 100.0) < 0.1);
    assert!(gain_through(EffectKind::Notch, &centre, 1_000.0) < 0.01);
    assert!(gain_through(EffectKind::Notch, &centre, 8_000.0) > 0.95);
    let boost = [("cutoff_hz", 1_000.0), ("gain_db", 12.0)];
    let g = gain_through(EffectKind::Peak, &boost, 1_000.0);
    assert!((g - 3.98).abs() < 0.1, "+12 dB at the centre, got x{g}");
}

#[test]
fn shelves_raise_only_their_side() {
    let low = [("cutoff_hz", 300.0), ("gain_db", -12.0)];
    assert!(gain_through(EffectKind::LowShelf, &low, 50.0) < 0.3);
    assert!(gain_through(EffectKind::LowShelf, &low, 8_000.0) > 0.95);
    let high = [("cutoff_hz", 3_000.0), ("gain_db", 6.0)];
    assert!(gain_through(EffectKind::HighShelf, &high, 100.0) < 1.05);
    assert!(gain_through(EffectKind::HighShelf, &high, 15_000.0) > 1.9);
}

#[test]
fn gain_drive_and_bitcrush_shape_the_level() {
    let g = gain_through(EffectKind::Gain, &[("gain_db", -6.0)], 440.0);
    assert!((g - 0.501).abs() < 0.01, "-6 dB, got x{g}");
    // Drive compresses peaks: a loud sine comes out with a higher RMS-to-peak ratio but
    // never above full scale.
    let chain = FxChain::new();
    chain.insert("d", EffectKind::Drive, RATE).expect("insert");
    chain.set_param("d", "drive", 20.0).expect("drive");
    let mut buf = sine_stereo(440.0, 4_800, 1.0);
    chain.process(&mut buf, 2, RATE as f32);
    assert!(buf.iter().all(|x| x.abs() <= 1.0 + 1e-6));
    // 1-bit crush leaves only a few levels.
    let chain = FxChain::new();
    chain
        .insert("c", EffectKind::Bitcrush, RATE)
        .expect("insert");
    chain.set_param("c", "bits", 1.0).expect("bits");
    let mut buf = sine_stereo(440.0, 4_800, 0.9);
    chain.process(&mut buf, 2, RATE as f32);
    let mut levels: Vec<i32> = buf[2_000..]
        .iter()
        .map(|x| (x * 1000.0).round() as i32)
        .collect();
    levels.sort_unstable();
    levels.dedup();
    assert!(levels.len() <= 3, "levels: {levels:?}");
}

#[test]
fn delay_repeats_an_impulse_after_its_time() {
    let chain = FxChain::new();
    chain
        .insert("echo", EffectKind::Delay, RATE)
        .expect("insert");
    // Parameters at their final values from the first frame: set before any processing and
    // let the smoothers start there by processing silence first.
    chain.set_param("echo", "time_ms", 10.0).expect("time");
    chain.set_param("echo", "feedback", 0.0).expect("fb");
    chain.set_param("echo", "mix", 1.0).expect("mix");
    let mut warm = vec![0.0f32; 2 * 4_800];
    chain.process(&mut warm, 2, RATE as f32);
    let mut buf = vec![0.0f32; 2 * 2_000];
    buf[0] = 1.0;
    buf[1] = 1.0;
    chain.process(&mut buf, 2, RATE as f32);
    let echo_frame = 480; // 10 ms at 48 kHz
    assert!(
        buf[0].abs() < 1e-6,
        "fully wet: no dry impulse, got {}",
        buf[0]
    );
    assert!((buf[2 * echo_frame] - 1.0).abs() < 1e-3, "echo after 10 ms");
    let elsewhere: f32 = buf
        .iter()
        .enumerate()
        .filter(|(i, _)| i / 2 != echo_frame)
        .map(|(_, x)| x.abs())
        .sum();
    assert!(elsewhere < 1e-3, "no other repeats without feedback");
}

#[test]
fn reverb_leaves_a_tail() {
    let chain = FxChain::new();
    chain
        .insert("room", EffectKind::Reverb, RATE)
        .expect("insert");
    let mut buf = vec![0.0f32; 2 * RATE as usize];
    buf[0] = 1.0;
    buf[1] = 1.0;
    chain.process(&mut buf, 2, RATE as f32);
    let tail = rms(&buf[2 * 4_800..2 * 24_000]);
    assert!(tail > 1e-4, "a tail after 100 ms, rms {tail}");
    assert!(buf.iter().all(|x| x.is_finite()));
}

#[test]
fn every_effect_stays_finite_at_its_extremes() {
    for kind in EffectKind::ALL {
        for pick_max in [false, true] {
            let chain = FxChain::new();
            chain.insert("x", kind, RATE).expect("insert");
            for spec in kind.params() {
                let v = if pick_max { spec.max } else { spec.min };
                chain.set_param("x", &spec.name, v).expect("param");
            }
            // Loud input with NaN and infinity mixed in must not poison the state.
            let mut buf = sine_stereo(3_000.0, 9_600, 4.0);
            buf[100] = f32::NAN;
            buf[201] = f32::INFINITY;
            chain.process(&mut buf, 2, RATE as f32);
            let mut after = sine_stereo(500.0, 4_800, 0.5);
            chain.process(&mut after, 2, RATE as f32);
            if kind == EffectKind::Limiter || kind == EffectKind::Drive {
                assert!(
                    after.iter().all(|x| x.is_finite()),
                    "{kind:?} max={pick_max}"
                );
            }
            assert!(
                after[2 * 4_000..].iter().all(|x| x.is_finite()),
                "{kind:?} (max={pick_max}) recovers from bad input"
            );
        }
    }
}

#[test]
fn limiter_holds_peaks_at_the_threshold() {
    let chain = FxChain::new();
    chain
        .insert("lim", EffectKind::Limiter, RATE)
        .expect("insert");
    chain.set_param("lim", "threshold_db", -6.0).expect("thr");
    let mut buf = sine_stereo(200.0, 9_600, 1.5);
    chain.process(&mut buf, 2, RATE as f32);
    let ceiling = 10f32.powf(-6.0 / 20.0);
    assert!(buf.iter().all(|x| x.abs() <= ceiling + 1e-5));
}

#[test]
fn pan_is_equal_power_with_unity_at_the_centre() {
    let (l, r) = pan_gains(0.0);
    assert!((l - 1.0).abs() < 1e-6 && (r - 1.0).abs() < 1e-6);
    let (l, r) = pan_gains(-1.0);
    assert!((l - SQRT_2).abs() < 1e-6 && r.abs() < 1e-6);
    let (l, r) = pan_gains(1.0);
    assert!(l.abs() < 1e-6 && (r - SQRT_2).abs() < 1e-6);
    let (l, r) = pan_gains(0.3);
    assert!((l * l + r * r - 2.0).abs() < 1e-5, "constant power");
    assert_eq!(pan_gains(f32::NAN), pan_gains(0.0));
}

#[test]
fn chain_pan_moves_a_signal_to_one_side() {
    let chain = FxChain::new();
    assert!(!chain.is_active());
    chain.set_pan(1.0);
    assert!(chain.is_active());
    let mut buf = vec![0.5f32; 2 * 4_800];
    chain.process(&mut buf, 2, RATE as f32);
    let last = &buf[buf.len() - 2..];
    assert!(last[0].abs() < 1e-4, "left silent, got {}", last[0]);
    assert!((last[1] - 0.5 * SQRT_2).abs() < 1e-4);
    // Back to the centre: the chain switches itself off once settled.
    chain.set_pan(0.0);
    let mut buf = vec![0.5f32; 2 * 4_800];
    chain.process(&mut buf, 2, RATE as f32);
    assert!(!chain.is_active());
}

#[test]
fn chain_edits_keep_order_names_and_report_bad_params() {
    let chain = FxChain::new();
    chain.insert("a", EffectKind::LowPass, RATE).expect("a");
    chain.insert("b", EffectKind::Delay, RATE).expect("b");
    chain
        .insert("a", EffectKind::HighPass, RATE)
        .expect("replace a");
    assert_eq!(chain.effect_names(), ["a", "b"]);
    assert_eq!(
        chain.set_param("a", "cutoff_hz", 1e9),
        Ok(22_000.0),
        "clamped"
    );
    match chain.set_param("b", "cutoff_hz", 1.0) {
        Err(FxError::UnknownParam { known, kind, .. }) => {
            assert_eq!(kind, "delay");
            assert_eq!(known, "time_ms, feedback, mix");
        }
        other => panic!("expected UnknownParam, got {other:?}"),
    }
    assert_eq!(
        chain.set_param("zzz", "q", 1.0),
        Err(FxError::NoSuchEffect("zzz".into()))
    );
    assert!(chain.remove("a"));
    assert!(!chain.remove("a"));
    assert_eq!(chain.effect_names(), ["b"]);
    for i in 1..MAX_CHAIN_EFFECTS {
        chain
            .insert(&format!("e{i}"), EffectKind::Gain, RATE)
            .expect("fits");
    }
    assert_eq!(
        chain.insert("one-too-many", EffectKind::Gain, RATE),
        Err(FxError::ChainFull)
    );
    chain.clear();
    assert!(chain.effect_names().is_empty());
    assert!(!chain.is_active());
}

#[test]
fn bypassed_effects_pass_the_signal_through() {
    let chain = FxChain::new();
    chain
        .insert("mute", EffectKind::Gain, RATE)
        .expect("insert");
    chain.set_param("mute", "gain_db", -60.0).expect("gain");
    chain.set_bypass("mute", true).expect("bypass");
    let input = sine_stereo(440.0, 1_000, 0.5);
    let mut out = input.clone();
    chain.process(&mut out, 2, RATE as f32);
    assert_eq!(out, input);
}

#[test]
fn effect_kind_names_and_aliases_parse() {
    for kind in EffectKind::ALL {
        assert_eq!(EffectKind::parse(kind.name()), Some(kind));
    }
    assert_eq!(EffectKind::parse("Low_Pass"), Some(EffectKind::LowPass));
    assert_eq!(EffectKind::parse("HPF"), Some(EffectKind::HighPass));
    assert_eq!(EffectKind::parse("echo"), Some(EffectKind::Delay));
    assert_eq!(EffectKind::parse("bit-crusher"), Some(EffectKind::Bitcrush));
    assert_eq!(EffectKind::parse("flanger"), None);
    // Every parameter default lies inside its range.
    for kind in EffectKind::ALL {
        for spec in kind.params() {
            assert!(
                spec.min <= spec.default && spec.default <= spec.max,
                "{kind:?}"
            );
        }
    }
    let (mut effect, _) = EffectKind::Gain.create(RATE);
    let mut empty: [f32; 0] = [];
    effect.process(&mut empty, 2, RATE as f32);
}

// ---------------------------------------------------------------------------------------------
// Mixer routing.

struct Constant {
    value: f32,
    channels: ChannelCount,
}

impl Iterator for Constant {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        Some(self.value)
    }
}

impl Source for Constant {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> ChannelCount {
        self.channels
    }
    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(RATE).expect("rate")
    }
    fn total_duration(&self) -> Option<std::time::Duration> {
        None
    }
    fn try_seek(
        &mut self,
        _: std::time::Duration,
    ) -> Result<(), crate::core::audio::backend::SeekError> {
        Ok(())
    }
}

fn constant(value: f32) -> Box<Constant> {
    Box::new(Constant {
        value,
        channels: ChannelCount::new(2).expect("2"),
    })
}

fn stereo_mixer() -> (crate::core::audio::backend::output::Mixer, MixerOutput) {
    mixer(
        ChannelCount::new(2).expect("2"),
        SampleRate::new(RATE).expect("rate"),
    )
}

fn settle(output: &mut MixerOutput) -> Vec<f32> {
    let mut buf = vec![0.0f32; 2 * 4_800];
    output.render(&mut buf);
    output.render(&mut buf);
    buf
}

#[test]
fn bus_volumes_scale_only_their_own_voices() {
    let (mixer, mut output) = stereo_mixer();
    let _music = mixer.play(
        constant(0.25),
        VoiceSettings {
            bus: BusId::MUSIC,
            ..VoiceSettings::default()
        },
    );
    let _sfx = mixer.play(constant(0.125), VoiceSettings::default());
    let buses = mixer.buses();
    buses.get(BusId::MUSIC).expect("music bus").set_volume(0.0);
    let buf = settle(&mut output);
    let last = buf[buf.len() - 1];
    assert!((last - 0.125).abs() < 1e-4, "only sfx left, got {last}");
    buses.get(BusId::MASTER).expect("master").set_volume(2.0);
    let buf = settle(&mut output);
    assert!((buf[buf.len() - 1] - 0.25).abs() < 1e-4);
}

#[test]
fn named_buses_feed_master_and_carry_their_effects() {
    let (mixer, mut output) = stereo_mixer();
    let buses = mixer.buses();
    let id = buses.create("Radio").expect("create");
    assert_eq!(
        buses.create("radio").expect("same bus"),
        id,
        "names ignore case"
    );
    assert_eq!(id, BusId(4));
    let (_, radio) = buses.find("radio").expect("find");
    radio
        .fx()
        .insert("quiet", EffectKind::Gain, RATE)
        .expect("insert");
    radio
        .fx()
        .set_param("quiet", "gain_db", -6.0)
        .expect("gain");
    let _voice = mixer.play(
        constant(0.5),
        VoiceSettings {
            bus: id,
            ..VoiceSettings::default()
        },
    );
    let buf = settle(&mut output);
    let last = buf[buf.len() - 1];
    assert!(
        (last - 0.5 * 0.501).abs() < 1e-3,
        "-6 dB on the bus, got {last}"
    );
    buses.reset_all();
    let buf = settle(&mut output);
    assert!(
        (buf[buf.len() - 1] - 0.5).abs() < 1e-3,
        "reset removes the effect"
    );
    assert_eq!(
        buses.names(),
        ["master", "music", "sfx", "ui", "Radio"],
        "names keep the case they were created with"
    );
}

#[test]
fn a_voice_chain_affects_that_voice_only_and_can_be_swapped_live() {
    let (mixer, mut output) = stereo_mixer();
    let chain = FxChain::new();
    chain.set_pan(-1.0);
    let panned = mixer.play(
        constant(0.25),
        VoiceSettings {
            fx: Some(chain.clone()),
            ..VoiceSettings::default()
        },
    );
    let _plain = mixer.play(constant(0.25), VoiceSettings::default());
    let buf = settle(&mut output);
    let (l, r) = (buf[buf.len() - 2], buf[buf.len() - 1]);
    assert!((l - (0.25 * SQRT_2 + 0.25)).abs() < 1e-4, "left {l}");
    assert!((r - 0.25).abs() < 1e-4, "right {r}");
    panned.set_fx(None);
    panned.set_bus(BusId::UI);
    assert_eq!(panned.bus(), BusId::UI);
    let buf = settle(&mut output);
    assert!((buf[buf.len() - 2] - 0.5).abs() < 1e-4);
}

#[test]
fn the_master_limiter_keeps_the_output_from_clipping() {
    let (mixer, mut output) = stereo_mixer();
    let _a = mixer.play(constant(0.8), VoiceSettings::default());
    let _b = mixer.play(constant(0.8), VoiceSettings::default());
    // Longer than one internal block, so block splitting is covered too.
    let mut buf = vec![0.0f32; 2 * (MAX_BLOCK_FRAMES * 3 + 17)];
    output.render(&mut buf);
    assert!(buf.iter().all(|x| x.abs() <= 1.0 + 1e-6));
    assert!((buf[buf.len() - 1] - 1.0).abs() < 1e-4);
}

#[test]
fn detached_buses_keep_settings_without_a_mixer() {
    let buses = MixBuses::detached(RATE);
    assert_eq!(buses.sample_rate(), RATE);
    let id = buses.create("extra").expect("create");
    assert_eq!(id, BusId(4));
    let bus = buses.get(id).expect("bus");
    assert_eq!(bus.set_volume(9.0), 4.0, "volume is clamped");
    assert!(buses.find("nope").is_none());
}

#[test]
fn a_new_sound_plays_at_the_user_volume_from_its_first_sample() {
    let (mixer, mut output) = stereo_mixer();
    mixer.buses().set_output_volume(0.25);
    // Let the output gain settle, as it has long before any sound starts in the game.
    settle(&mut output);
    let _voice = mixer.play(constant(1.0), VoiceSettings::default());
    let mut buf = vec![0.0f32; 2 * 64];
    output.render(&mut buf);
    assert!(
        buf.iter().all(|x| (x - 0.25).abs() < 1e-6),
        "no sample above the user volume: {:?}",
        &buf[..4]
    );
    assert_eq!(mixer.buses().set_output_volume(3.0), 1.0, "clamped to 0..1");
}

// ---------------------------------------------------------------------------------------------
// Analysis (visualizers).

use crate::core::audio::fx::analysis::{
    AnalysisTap, BARS_FFT_SIZE, BarsFft, TAP_FRAMES, amplitude_to_level, band_edges_hz, bar_levels,
    limit_bar_speed,
};
use crate::core::audio::fx::{AudioAnalyzer, StemTaps, TapSource};
use crate::core::audio::sound::TrackRole;
use std::time::{Duration, Instant};

/// Writes a mono sine into the tap of `bus`, as the mixer would.
fn feed(buses: &MixBuses, bus: &str, freq_hz: f32, amp: f32, frames: usize) {
    let (_, shared) = buses.find(bus).expect("bus");
    let start = shared.tap().written_frames();
    let mut w = shared.tap().writer();
    for i in 0..frames as u64 {
        let t = (start + i) as f32 / RATE as f32;
        w.push(amp * (TAU * freq_hz * t).sin());
    }
}

#[test]
fn the_tap_returns_the_latest_frames_oldest_first() {
    let tap = AnalysisTap::default();
    let mut out = [9.0f32; 4];
    assert_eq!(tap.latest(&mut out), 0);
    assert_eq!(out, [0.0; 4], "nothing written reads as silence");
    {
        let mut w = tap.writer();
        for v in 1..=3 {
            w.push(v as f32);
        }
    }
    assert_eq!(tap.latest(&mut out), 3);
    assert_eq!(out, [0.0, 1.0, 2.0, 3.0]);
    {
        let mut w = tap.writer();
        for v in 0..TAP_FRAMES + 2 {
            w.push(v as f32);
        }
    }
    let mut big = vec![0.0f32; TAP_FRAMES + 1];
    tap.latest(&mut big);
    assert_eq!(big[0], 0.0, "more than the tap holds is padded");
    assert_eq!(big[TAP_FRAMES], (TAP_FRAMES + 1) as f32);
    assert_eq!(big[1], 2.0, "wrapped around the ring in order");
}

#[test]
fn levels_use_a_minus_60_db_scale_and_bands_are_log_spaced() {
    assert_eq!(amplitude_to_level(1.0), 1.0);
    assert!((amplitude_to_level(0.001) - 0.0).abs() < 1e-6);
    assert!(
        (amplitude_to_level(0.031_622_8) - 0.5).abs() < 1e-3,
        "-30 dB"
    );
    assert_eq!(amplitude_to_level(0.0), 0.0);
    assert_eq!(amplitude_to_level(f32::NAN), 0.0);
    let edges = band_edges_hz(3, 100.0, 10_000.0);
    for (got, want) in edges.iter().zip([100.0, 464.16, 2154.4, 10_000.0]) {
        assert!((got - want).abs() / want < 1e-3, "{edges:?}");
    }
}

#[test]
fn a_sine_lights_only_its_band_and_reads_near_full_scale() {
    let buses = MixBuses::detached(RATE);
    let analyzer = AudioAnalyzer::new(buses.clone());
    assert_eq!(
        analyzer.bands(TapSource::Bus("music"), 8, 30.0, 16_000.0),
        Some(vec![0.0; 8]),
        "silence before anything plays"
    );
    feed(&buses, "music", 1_000.0, 1.0, 4_096);
    let bands = analyzer
        .bands(TapSource::Bus("music"), 8, 30.0, 16_000.0)
        .expect("bands");
    let edges = band_edges_hz(8, 30.0, 16_000.0);
    let lit = edges
        .windows(2)
        .position(|e| (e[0]..e[1]).contains(&1_000.0));
    let lit = lit.expect("1 kHz is in range");
    assert!(bands[lit] > 0.97, "full-scale sine ~ 0 dBFS: {bands:?}");
    for (i, v) in bands.iter().enumerate() {
        if i.abs_diff(lit) > 1 {
            assert!(*v < 0.35, "band {i} stays low: {bands:?}");
        }
    }
    assert!(
        analyzer
            .bands(TapSource::Bus("sfx"), 8, 30.0, 16_000.0)
            .expect("sfx")
            .iter()
            .all(|v| *v == 0.0),
        "other buses are separate"
    );
    let level = analyzer.level(TapSource::Bus("music")).expect("level");
    assert!(level > 0.97, "{level}");
    assert_eq!(
        analyzer.bands(TapSource::Bus("nope"), 8, 30.0, 16_000.0),
        None
    );
    assert_eq!(analyzer.level(TapSource::Bus("nope")), None);
}

#[test]
fn levels_fall_over_audio_time_after_the_sound_stops() {
    let buses = MixBuses::detached(RATE);
    let analyzer = AudioAnalyzer::new(buses.clone());
    feed(&buses, "music", 440.0, 0.5, 4_096);
    let loud = analyzer.level(TapSource::Bus("music")).expect("level");
    // No new audio: no time has passed for the analyser, so the level holds.
    assert_eq!(analyzer.level(TapSource::Bus("music")), Some(loud));
    // 24 ms of silence (fewer frames than the RMS window still contain the sine's tail).
    feed(&buses, "music", 440.0, 0.0, 1_152);
    let falling = analyzer.level(TapSource::Bus("music")).expect("level");
    assert!(
        falling < loud && falling > 0.5 * loud,
        "{loud} -> {falling}"
    );
    feed(&buses, "music", 440.0, 0.0, RATE as usize);
    assert!(analyzer.level(TapSource::Bus("music")).expect("level") < 0.01);
}

#[test]
fn the_mixer_writes_each_bus_output_into_its_tap() {
    let (mixer, mut output) = stereo_mixer();
    mixer.buses().set_output_volume(0.1);
    let music = VoiceSettings {
        bus: BusId::MUSIC,
        ..VoiceSettings::default()
    };
    let _voice = mixer.play(constant(0.5), music);
    settle(&mut output);
    let mut last = [0.0f32; 4];
    let (_, music_bus) = mixer.buses().find("music").expect("music");
    music_bus.tap().latest(&mut last);
    assert!(last.iter().all(|v| (v - 0.5).abs() < 1e-6), "{last:?}");
    let (_, master) = mixer.buses().find("master").expect("master");
    master.tap().latest(&mut last);
    assert!(
        last.iter().all(|v| (v - 0.5).abs() < 1e-6),
        "master is tapped before the user volume: {last:?}"
    );
    let (_, sfx) = mixer.buses().find("sfx").expect("sfx");
    sfx.tap().latest(&mut last);
    assert_eq!(last, [0.0; 4]);
}

#[test]
fn delayed_reads_end_before_the_newest_frames() {
    let tap = AnalysisTap::default();
    for v in 0..10 {
        tap.push_one(v as f32);
    }
    let mut out = [0.0f32; 3];
    assert_eq!(tap.read_delayed(&mut out, 4), 6);
    assert_eq!(out, [3.0, 4.0, 5.0]);
    assert_eq!(tap.read_delayed(&mut out, 9), 1);
    assert_eq!(
        out,
        [0.0, 0.0, 0.0],
        "before the first frame reads as silence"
    );
}

fn mono_sine(freq_hz: f32, amp: f32, rate: f32, frames: usize) -> Vec<f32> {
    (0..frames)
        .map(|i| amp * (TAU * freq_hz * i as f32 / rate).sin())
        .collect()
}

#[test]
fn speaker_bars_light_the_band_of_a_tone_in_sixteenth_steps() {
    let mut fft = BarsFft::default();
    let silent = bar_levels(&[0.0; BARS_FFT_SIZE], 7, 40.0, &mut fft);
    assert_eq!(silent, vec![0.0; 7]);
    // At 44.1 kHz a bin is 172 Hz; band 3 spans bins 8.5..16.5 (about 1.4-2.8 kHz).
    let tone = mono_sine(2_000.0, 0.5, 44_100.0, BARS_FFT_SIZE);
    let bars = bar_levels(&tone, 7, 40.0, &mut fft);
    let loudest = bars
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map(|(i, _)| i);
    assert_eq!(loudest, Some(3), "{bars:?}");
    assert!(bars[3] > 0.6, "{bars:?}");
    for v in &bars {
        assert_eq!((v * 16.0).fract(), 0.0, "quantised to 1/16: {bars:?}");
        assert!((0.0..=1.0).contains(v));
    }
    let quiet = bar_levels(
        &mono_sine(2_000.0, 0.005, 44_100.0, BARS_FFT_SIZE),
        7,
        40.0,
        &mut fft,
    );
    assert!(quiet[3] < bars[3], "40 dB lower reads lower: {quiet:?}");
}

#[test]
fn bars_move_at_a_limited_speed() {
    let mut values = vec![0.0, 1.0, 0.5];
    limit_bar_speed(&mut values, &[1.0, 0.0, 0.55], 0.1);
    assert_eq!(values, vec![0.1, 0.9, 0.55]);
}

#[test]
fn stem_bars_follow_the_stem_tap_with_a_speed_limit_in_real_time() {
    let analyzer = AudioAnalyzer::new(MixBuses::detached(RATE));
    let inst = TapSource::Stem(TrackRole::Instrumental);
    assert_eq!(
        analyzer.bars(inst, 7, 40.0, 6.0),
        None,
        "no song attached yet"
    );
    let stems = StemTaps::default();
    analyzer.attach_stems(&stems);
    let tap = stems.tap(TrackRole::Instrumental).expect("inst tap");
    for v in mono_sine(2_000.0, 0.5, 44_100.0, 1_024) {
        tap.push_one(v);
    }
    let t0 = Instant::now();
    let first = analyzer.bars_at(inst, 7, 40.0, 6.0, t0).expect("bars");
    assert!(
        (first[3] - 0.1).abs() < 1e-6,
        "first read moves one 60 fps frame: {first:?}"
    );
    let same_frame = analyzer.bars_at(inst, 7, 40.0, 6.0, t0).expect("bars");
    assert_eq!(
        same_frame, first,
        "a second call in the same instant changes nothing"
    );
    let later = analyzer
        .bars_at(inst, 7, 40.0, 6.0, t0 + Duration::from_millis(100))
        .expect("bars");
    assert!((later[3] - 0.7).abs() < 1e-5 || later[3] > 0.6, "{later:?}");
    let other = analyzer
        .bars(TapSource::Stem(TrackRole::PlayerVocal), 7, 40.0, 0.0)
        .expect("bars");
    assert_eq!(other, vec![0.0; 7], "other stems are separate");
}
