//! Unit tests for the audio_streaming work package (see docs/PERFORMANCE-PLAN.md, Phase 2).
//!
//! The streaming mixer must output exactly the samples the former full-decode path produced:
//! every stem decoded to `i16`, normalised to the instrumental's channel count/rate by
//! whole-buffer linear interpolation, then mixed at frame offsets. That former path is embedded
//! below as the reference.

use crate::core::audio::backend::prelude::*;
use std::num::{NonZeroU16, NonZeroU32};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crate::core::audio::backend::{Decodable, Source};

use crate::audio::decode::CompressedStemSource;
use crate::audio::mixer::{
    MixTrackControl, PcmBuffer, SyncedMixSource, SyncedSongAudio, converted_channel_sample,
    f32_to_i16, i16_to_f32,
};
use crate::audio::sound::TrackRole;
use crate::audio::stream::{
    PcmStemSource, StemInput, StemSource, StreamControl, StreamWorker, build_stream_mix,
};

// ---------------------------------------------------------------------------------------------
// Reference: the former full-decode path (normalize_pcm + SyncedMixSource over full buffers).
// ---------------------------------------------------------------------------------------------

fn ref_normalize(
    samples: &[i16],
    src_ch: usize,
    src_rate: u32,
    dst_ch: usize,
    dst_rate: u32,
) -> Vec<i16> {
    let src_frames = samples.len() / src_ch;
    if src_frames == 0 {
        return Vec::new();
    }
    if src_ch == dst_ch && src_rate == dst_rate && samples.len() == src_frames * src_ch {
        return samples.to_vec();
    }
    let dst_frames = if src_rate == dst_rate {
        src_frames
    } else {
        ((src_frames as f64 * f64::from(dst_rate)) / f64::from(src_rate))
            .round()
            .max(1.0) as usize
    };
    let mut out = Vec::with_capacity(dst_frames * dst_ch);
    for dst_idx in 0..dst_frames {
        if src_rate == dst_rate {
            let frame = &samples[dst_idx * src_ch..(dst_idx + 1) * src_ch];
            for c in 0..dst_ch {
                out.push(f32_to_i16(converted_channel_sample(
                    frame, src_ch, dst_ch, c,
                )));
            }
        } else {
            let src_pos = (dst_idx as f64 * f64::from(src_rate)) / f64::from(dst_rate);
            let i0 = (src_pos.floor() as usize).min(src_frames - 1);
            let i1 = (i0 + 1).min(src_frames - 1);
            let frac = (src_pos - i0 as f64).clamp(0.0, 1.0) as f32;
            let f0 = &samples[i0 * src_ch..(i0 + 1) * src_ch];
            let f1 = &samples[i1 * src_ch..(i1 + 1) * src_ch];
            for c in 0..dst_ch {
                let s0 = converted_channel_sample(f0, src_ch, dst_ch, c);
                let s1 = converted_channel_sample(f1, src_ch, dst_ch, c);
                out.push(f32_to_i16(s0 + (s1 - s0) * frac));
            }
        }
    }
    out
}

#[derive(Clone)]
struct Stem {
    role: TrackRole,
    offset_ms: f64,
    volume: f32,
    channels: u16,
    rate: u32,
    samples: Arc<[i16]>,
}

struct RefMix {
    channels: usize,
    rate: u32,
    origin_ms: f64,
    /// (normalised samples, offset frames, volume)
    tracks: Vec<(Vec<i16>, isize, f32)>,
    total_frames: usize,
}

fn ref_mix_setup(stems: &[Stem]) -> RefMix {
    let target = stems
        .iter()
        .find(|s| s.role == TrackRole::Instrumental)
        .unwrap_or(&stems[0]);
    let (channels, rate) = (usize::from(target.channels), target.rate);
    let origin_ms = stems.iter().map(|s| s.offset_ms).fold(0.0_f64, f64::min);
    let mut tracks = Vec::new();
    for s in stems {
        let samples = ref_normalize(&s.samples, usize::from(s.channels), s.rate, channels, rate);
        let offset = ((s.offset_ms - origin_ms) / 1000.0 * f64::from(rate)).round() as isize;
        tracks.push((samples, offset, s.volume));
    }
    let total_frames = tracks
        .iter()
        .filter_map(|(samples, offset, _)| {
            let end = offset + (samples.len() / channels) as isize;
            (end > 0).then_some(end as usize)
        })
        .max()
        .unwrap_or(0);
    RefMix {
        channels,
        rate,
        origin_ms,
        tracks,
        total_frames,
    }
}

impl RefMix {
    /// Mixed samples of frames `[from, from + frames)` (clipped to the mix end).
    fn render(&self, from: usize, frames: usize) -> Vec<f32> {
        let ch = self.channels;
        let mut out = Vec::new();
        for frame in from..(from + frames).min(self.total_frames) {
            for c in 0..ch {
                let mut mixed = 0.0_f32;
                for (samples, offset, vol) in &self.tracks {
                    let rel = frame as isize - offset;
                    let len = (samples.len() / ch) as isize;
                    if rel >= 0 && rel < len {
                        mixed += i16_to_f32(samples[rel as usize * ch + c]) * vol;
                    }
                }
                out.push(mixed.clamp(-1.0, 1.0));
            }
        }
        out
    }

    fn seek_frame(&self, ms_into_mix: f64) -> usize {
        ((ms_into_mix / 1000.0 * f64::from(self.rate)).round() as usize).min(self.total_frames)
    }
}

// ---------------------------------------------------------------------------------------------
// Streaming harness: the worker is pumped synchronously so the output is deterministic.
// ---------------------------------------------------------------------------------------------

struct Harness {
    source: SyncedMixSource,
    worker: StreamWorker,
    control: Arc<StreamControl>,
    controls: Arc<[MixTrackControl]>,
    cursor: Arc<AtomicUsize>,
    synced: SyncedSongAudio,
    channels: usize,
    rate: u32,
    origin_ms: f64,
}

const READ_CHUNK_FRAMES: usize = 701;

fn stem_inputs(stems: &[Stem]) -> Vec<StemInput> {
    stems
        .iter()
        .map(|s| StemInput {
            role: s.role,
            base_volume: 1.0,
            initial_volume: s.volume,
            offset_ms: s.offset_ms,
            source: Box::new(PcmStemSource::new(
                Arc::clone(&s.samples),
                NonZeroU16::new(s.channels).unwrap(),
                NonZeroU32::new(s.rate).unwrap(),
            )),
        })
        .collect()
}

fn harness_from(inputs: Vec<StemInput>, ring_seconds: u32) -> Harness {
    let mix = build_stream_mix(inputs, ring_seconds).expect("at least one stem");
    let controls: Arc<[MixTrackControl]> = Arc::from(mix.controls);
    let cursor = Arc::new(AtomicUsize::new(0));
    let synced = SyncedSongAudio::with_stream(
        Arc::clone(&controls),
        mix.channels,
        mix.sample_rate,
        Arc::clone(&cursor),
        Arc::clone(&mix.control),
    );
    let source = synced.decoder();
    let mut worker = mix.worker;
    worker.prefill(&mix.control);
    Harness {
        source,
        worker,
        control: mix.control,
        controls,
        cursor,
        synced,
        channels: usize::from(mix.channels.get()),
        rate: mix.sample_rate.get(),
        origin_ms: mix.mix_origin_ms,
    }
}

fn harness(stems: &[Stem], ring_seconds: u32) -> Harness {
    harness_from(stem_inputs(stems), ring_seconds)
}

impl Harness {
    /// Reads up to `frames` frames, refilling the rings between chunks. Stops at the mix end.
    fn read(&mut self, frames: usize) -> Vec<f32> {
        let mut out = Vec::new();
        let mut left = frames;
        while left > 0 {
            self.worker.prefill(&self.control);
            let chunk = left.min(READ_CHUNK_FRAMES);
            for _ in 0..chunk * self.channels {
                match self.source.next() {
                    Some(s) => out.push(s),
                    None => return out,
                }
            }
            left -= chunk;
        }
        out
    }

    fn read_to_end(&mut self) -> Vec<f32> {
        self.read(usize::MAX / 4)
    }

    fn seek_ms(&mut self, ms_into_mix: f64) {
        self.source
            .try_seek(Duration::from_secs_f64(ms_into_mix / 1000.0))
            .unwrap();
    }
}

fn assert_same(actual: &[f32], expected: &[f32], what: &str) {
    if let Some(i) = actual.iter().zip(expected).position(|(a, b)| a != b) {
        panic!(
            "{what}: first mismatch at sample {i}: streamed {} vs reference {}",
            actual[i], expected[i]
        );
    }
    assert_eq!(actual.len(), expected.len(), "{what}: length differs");
}

/// Deterministic test signal: a sine sweep plus LCG noise, with occasional full-scale samples.
fn signal(frames: usize, channels: u16, seed: u32) -> Arc<[i16]> {
    let mut state = seed.wrapping_mul(2_654_435_761).wrapping_add(1);
    let mut out = Vec::with_capacity(frames * usize::from(channels));
    for f in 0..frames {
        for c in 0..channels {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = ((state >> 16) as i32 - 32768) / 4;
            let phase = f as f32 * (0.01 + 0.003 * f32::from(c)) + seed as f32;
            let tone = (phase.sin() * 16000.0) as i32;
            let s = if state.is_multiple_of(997) {
                if state & 1 == 0 { 32767 } else { -32768 }
            } else {
                (tone + noise).clamp(-32768, 32767)
            };
            out.push(s as i16);
        }
    }
    Arc::from(out)
}

fn stem(role: TrackRole, offset_ms: f64, volume: f32, ch: u16, rate: u32, secs: f64) -> Stem {
    let frames = (secs * f64::from(rate)).round() as usize;
    Stem {
        role,
        offset_ms,
        volume,
        channels: ch,
        rate,
        samples: signal(
            frames,
            ch,
            rate ^ (offset_ms.abs() as u32) ^ (u32::from(ch) * 7919),
        ),
    }
}

fn check_full_and_seeks(stems: &[Stem], ring_seconds: u32, seeks_ms: &[f64]) {
    let reference = ref_mix_setup(stems);
    let mut h = harness(stems, ring_seconds);
    assert_eq!(h.channels, reference.channels);
    assert_eq!(h.rate, reference.rate);
    assert_eq!(h.origin_ms, reference.origin_ms);

    let streamed = h.read_to_end();
    assert_same(&streamed, &reference.render(0, usize::MAX / 4), "full play");
    assert_eq!(h.cursor.load(Ordering::Relaxed), reference.total_frames);

    for &ms in seeks_ms {
        h.seek_ms(ms);
        let from = reference.seek_frame(ms);
        assert_eq!(
            h.cursor.load(Ordering::Relaxed),
            from,
            "cursor after seek to {ms} ms"
        );
        let streamed = h.read(3000);
        assert_same(
            &streamed,
            &reference.render(from, 3000),
            &format!("after seek to {ms} ms"),
        );
    }
    assert_eq!(h.control.underrun_frames(), 0, "no underruns while pumped");
}

// ---------------------------------------------------------------------------------------------
// Equivalence with the full-decode path.
// ---------------------------------------------------------------------------------------------

#[test]
fn streamed_mix_matches_full_decode_with_positive_offsets() {
    let stems = [
        stem(TrackRole::Instrumental, 0.0, 1.0, 2, 8000, 3.0),
        stem(TrackRole::PlayerVocal, 37.5, 0.8, 2, 8000, 2.6),
        stem(TrackRole::OpponentVocal, 250.0, 1.0, 2, 8000, 2.9),
    ];
    check_full_and_seeks(&stems, 1, &[1500.0, 200.0, 2999.0, 0.0]);
}

#[test]
fn streamed_mix_matches_full_decode_with_negative_offset() {
    let stems = [
        stem(TrackRole::Instrumental, 12.0, 1.0, 2, 8000, 2.5),
        stem(TrackRole::PlayerVocal, -120.0, 0.7, 2, 8000, 2.5),
        stem(TrackRole::OpponentVocal, 0.0, 0.5, 2, 8000, 2.0),
    ];
    check_full_and_seeks(&stems, 1, &[60.0, 1234.5, 30.0]);
}

#[test]
fn streamed_mix_matches_full_decode_with_sample_rate_mismatch() {
    // Darnell mixes 44.1 kHz and 48 kHz stems.
    let stems = [
        stem(TrackRole::Instrumental, 0.0, 1.0, 2, 48_000, 1.6),
        stem(TrackRole::PlayerVocal, 15.0, 0.9, 2, 44_100, 1.5),
        stem(TrackRole::OpponentVocal, -7.0, 1.0, 2, 32_000, 1.55),
    ];
    check_full_and_seeks(&stems, 1, &[777.7, 100.0, 1590.0, 3.0]);
}

#[test]
fn streamed_mix_matches_full_decode_with_downsampling_and_channel_changes() {
    let stems = [
        stem(TrackRole::Instrumental, 0.0, 1.0, 2, 22_050, 2.0),
        // Mono -> stereo at the same rate.
        stem(TrackRole::PlayerVocal, 40.0, 1.0, 1, 22_050, 1.8),
        // Mono 44.1 kHz -> stereo 22.05 kHz (2:1, exercises the end-of-stream clamp margin).
        stem(TrackRole::OpponentVocal, 0.0, 0.6, 1, 44_100, 1.9),
        // Four channels -> stereo.
        stem(TrackRole::SpectatorVocal, 5.0, 0.5, 4, 22_050, 1.0),
    ];
    check_full_and_seeks(&stems, 1, &[1000.0, 1999.0, 950.0, 10.0]);
}

#[test]
fn streamed_mix_matches_full_decode_with_mono_mix_format() {
    let stems = [
        stem(TrackRole::Instrumental, 0.0, 1.0, 1, 11_025, 2.0),
        stem(TrackRole::PlayerVocal, 20.0, 1.0, 2, 11_025, 1.5),
        stem(TrackRole::OpponentVocal, 20.0, 1.0, 2, 16_000, 1.5),
    ];
    check_full_and_seeks(&stems, 1, &[1500.0, 0.0]);
}

#[test]
fn streamed_mix_matches_full_decode_when_a_stem_ends_early() {
    let stems = [
        stem(TrackRole::Instrumental, 0.0, 1.0, 2, 8000, 3.0),
        stem(TrackRole::PlayerVocal, 0.0, 1.0, 2, 8000, 0.4),
        stem(TrackRole::OpponentVocal, 100.0, 1.0, 2, 12_000, 0.3),
    ];
    // Seek past the short stems' ends and back into them.
    check_full_and_seeks(&stems, 1, &[2000.0, 350.0, 50.0]);
}

#[test]
fn streamed_mix_ends_where_the_longest_stem_ends_even_if_it_is_not_the_instrumental() {
    let stems = [
        stem(TrackRole::Instrumental, 0.0, 1.0, 2, 8000, 1.0),
        stem(TrackRole::PlayerVocal, 500.0, 1.0, 2, 8000, 1.5),
    ];
    check_full_and_seeks(&stems, 1, &[1900.0, 5000.0]);
}

#[test]
fn seek_past_the_end_finishes_the_mix() {
    let stems = [
        stem(TrackRole::Instrumental, 0.0, 1.0, 2, 8000, 1.0),
        stem(TrackRole::PlayerVocal, 0.0, 1.0, 2, 8000, 0.5),
    ];
    let mut h = harness(&stems, 1);
    h.seek_ms(10_000.0);
    assert!(h.read(10).is_empty());
    // Once the stream knows every stem's length, seeks clamp to the end like the old mixer.
    h.seek_ms(10_000.0);
    assert_eq!(h.cursor.load(Ordering::Relaxed), 8000);
    assert_eq!(
        h.source.total_duration(),
        Some(Duration::from_secs(1)),
        "length known after the end was decoded"
    );
}

#[test]
fn volume_changes_apply_to_the_streamed_mix() {
    let stems = [
        stem(TrackRole::Instrumental, 0.0, 1.0, 2, 8000, 1.0),
        stem(TrackRole::PlayerVocal, 0.0, 1.0, 2, 8000, 1.0),
    ];
    let mut reference = ref_mix_setup(&stems);
    let mut h = harness(&stems, 1);
    let first = h.read(2000);
    assert_same(&first, &reference.render(0, 2000), "before volume change");
    h.controls[1].set_volume(0.25);
    reference.tracks[1].2 = 0.25;
    let rest = h.read(3000);
    assert_same(&rest, &reference.render(2000, 3000), "after volume change");
}

#[test]
fn a_stem_effect_chain_changes_only_its_stem() {
    use crate::core::audio::fx::{EffectKind, FxChain};

    let stems = [
        stem(TrackRole::Instrumental, 0.0, 1.0, 2, 8000, 1.0),
        stem(TrackRole::PlayerVocal, 0.0, 1.0, 2, 8000, 1.0),
    ];
    let mut reference = ref_mix_setup(&stems);
    let mut h = harness(&stems, 1);
    let vocal_fx = FxChain::new();
    vocal_fx
        .insert("quiet", EffectKind::Gain, 8000)
        .expect("insert");
    vocal_fx.set_param("quiet", "gain_db", -60.0).expect("gain");
    let fx: Arc<[Option<FxChain>]> = Arc::from(vec![None, Some(vocal_fx)]);
    h.source = h.synced.clone().with_stem_fx(fx).decoder();
    // -60 dB on the vocal stem is the reference mix with that stem at volume 0.001.
    reference.tracks[1].2 = 0.001;
    let out = h.read(4000);
    let expected = reference.render(0, 4000);
    // Skip the first 50 ms, while the gain glides from 0 dB to -60 dB.
    let settled = 2 * 400;
    for (i, (a, b)) in out.iter().zip(&expected).enumerate().skip(settled) {
        assert!((a - b).abs() < 2e-4, "sample {i}: {a} vs {b}");
    }
    assert_eq!(out.len(), expected.len());
}

#[test]
fn a_stem_with_a_script_effect_is_read_ahead_and_stays_in_time() {
    use crate::core::audio::fx::param::ParamSet;
    use crate::core::audio::fx::{DspBlock, DspProgram, FxChain, ScriptEffect};

    /// Leaves the audio as it is: processed or dry, the output must match the reference.
    struct Identity;
    impl DspProgram for Identity {
        fn process(&mut self, _: &mut DspBlock, _: &[f32]) -> Result<(), String> {
            Ok(())
        }
    }

    let stems = [
        stem(TrackRole::Instrumental, 0.0, 1.0, 2, 8000, 1.0),
        stem(TrackRole::PlayerVocal, 0.0, 1.0, 2, 8000, 1.0),
    ];
    let reference = ref_mix_setup(&stems);
    let mut h = harness(&stems, 1);
    let vocal_fx = FxChain::new();
    let params = Arc::new(ParamSet::new(&[]));
    let (effect, _status) =
        ScriptEffect::spawn(Box::new(Identity), Arc::clone(&params), 8000, "t".into())
            .expect("thread");
    let latency = crate::core::audio::fx::dsp::Effect::latency_frames(&effect);
    vocal_fx
        .insert_effect("id", "script:identity".into(), Box::new(effect), params)
        .expect("insert");
    let fx: Arc<[Option<FxChain>]> = Arc::from(vec![None, Some(vocal_fx)]);
    h.source = h.synced.clone().with_stem_fx(fx).decoder();
    let out = h.read_to_end();
    let expected = reference.render(0, usize::MAX / 4);
    assert_eq!(out.len(), expected.len(), "the song keeps its length");
    // The vocal is fed `latency` frames ahead, so after the effect's start-up silence the mix
    // matches the reference exactly, with no delay, up to its very end.
    let from = latency * h.channels;
    assert_same(&out[from..], &expected[from..], "script effect on a stem");
}

// ---------------------------------------------------------------------------------------------
// Underrun, restart and lifecycle.
// ---------------------------------------------------------------------------------------------

#[test]
fn underrun_outputs_silence_without_advancing_the_clock() {
    let stems = [stem(TrackRole::Instrumental, 0.0, 1.0, 2, 8000, 1.0)];
    let reference = ref_mix_setup(&stems);
    let mix = build_stream_mix(stem_inputs(&stems), 1).unwrap();
    let controls: Arc<[MixTrackControl]> = Arc::from(mix.controls);
    let cursor = Arc::new(AtomicUsize::new(0));
    let synced = SyncedSongAudio::with_stream(
        controls,
        mix.channels,
        mix.sample_rate,
        Arc::clone(&cursor),
        Arc::clone(&mix.control),
    );
    let mut source = synced.decoder();
    let mut worker = mix.worker;

    // Nothing decoded yet: silence, clock held, never blocks.
    let starved: Vec<f32> = (0..200).filter_map(|_| source.next()).collect();
    assert_eq!(starved.len(), 200);
    assert!(starved.iter().all(|&s| s == 0.0));
    assert_eq!(cursor.load(Ordering::Relaxed), 0);
    assert!(mix.control.underrun_frames() > 0);

    // Once data arrives the song continues exactly where the clock stopped.
    worker.prefill(&mix.control);
    let played: Vec<f32> = (0..1000).filter_map(|_| source.next()).collect();
    assert_same(&played, &reference.render(0, 500), "after underrun");
    assert_eq!(cursor.load(Ordering::Relaxed), 500);
}

#[test]
fn a_new_decoder_restarts_from_the_beginning() {
    let stems = [stem(TrackRole::Instrumental, 0.0, 1.0, 2, 8000, 2.0)];
    let reference = ref_mix_setup(&stems);
    let mut h = harness(&stems, 1);
    let _ = h.read(5000);
    let mut again = h.synced.decoder();
    assert_eq!(h.cursor.load(Ordering::Relaxed), 0);
    h.worker.prefill(&h.control);
    let samples: Vec<f32> = (0..2000).filter_map(|_| again.next()).collect();
    assert_same(&samples, &reference.render(0, 1000), "restart");
}

#[test]
fn ring_memory_is_bounded_by_the_ring_length() {
    let stems = [
        stem(TrackRole::Instrumental, 0.0, 1.0, 2, 8000, 6.0),
        stem(TrackRole::PlayerVocal, 0.0, 1.0, 1, 8000, 6.0),
    ];
    let h = harness(&stems, 1);
    // Two stereo rings of one second each, regardless of the 6 s stem length.
    assert_eq!(h.synced.pcm_bytes(), 2 * 8000 * 2 * 2);
    assert_eq!(h.synced.compressed_bytes(), 0);
    let full_decode_bytes: usize = ref_mix_setup(&stems)
        .tracks
        .iter()
        .map(|(s, _, _)| s.len() * 2)
        .sum();
    assert_eq!(full_decode_bytes, 6 * h.synced.pcm_bytes());
}

#[test]
fn seek_refill_stalls_silently_without_counting_an_underrun() {
    let stems = [
        stem(TrackRole::Instrumental, 0.0, 1.0, 2, 8000, 2.0),
        stem(TrackRole::PlayerVocal, 0.0, 1.0, 2, 8000, 2.0),
    ];
    let reference = ref_mix_setup(&stems);
    let mut h = harness(&stems, 1);
    let _ = h.read(500);
    h.seek_ms(1000.0);
    let target = reference.seek_frame(1000.0);

    // Before the worker services the seek, reads output silence without advancing the clock or
    // counting an underrun.
    let waiting: Vec<f32> = (0..100).filter_map(|_| h.source.next()).collect();
    assert_eq!(waiting.len(), 100);
    assert!(waiting.iter().all(|&s| s == 0.0));
    assert_eq!(h.cursor.load(Ordering::Relaxed), target);
    assert_eq!(h.control.underrun_frames(), 0);

    // One worker pump seeks and fills the first chunk before publishing the new epoch.
    assert!(h.worker.pump(&h.control));
    let played: Vec<f32> = (0..400).filter_map(|_| h.source.next()).collect();
    assert_same(&played, &reference.render(target, 200), "after seek refill");
    assert_eq!(h.control.underrun_frames(), 0);
}

#[test]
fn threaded_worker_streams_the_same_audio_and_exits_when_the_mix_is_dropped() {
    let stems = [
        stem(TrackRole::Instrumental, 0.0, 1.0, 2, 48_000, 1.5),
        stem(TrackRole::PlayerVocal, 20.0, 1.0, 2, 44_100, 1.4),
    ];
    let reference = ref_mix_setup(&stems);
    let mix = build_stream_mix(stem_inputs(&stems), 1).unwrap();
    let controls: Arc<[MixTrackControl]> = Arc::from(mix.controls);
    let cursor = Arc::new(AtomicUsize::new(0));
    let control = mix.control;
    let synced = SyncedSongAudio::with_stream(
        controls,
        mix.channels,
        mix.sample_rate,
        Arc::clone(&cursor),
        Arc::clone(&control),
    );
    let mut source = synced.decoder();
    let worker = mix.worker;
    let thread = std::thread::spawn(move || worker.run());

    let ch = reference.channels;
    let mut played = Vec::new();
    let mut seeked = false;
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        assert!(Instant::now() < deadline, "threaded stream did not finish");
        let before = cursor.load(Ordering::Relaxed);
        let mut frame = Vec::with_capacity(ch);
        for _ in 0..ch {
            match source.next() {
                Some(s) => frame.push(s),
                None => break,
            }
        }
        if frame.is_empty() {
            break;
        }
        if cursor.load(Ordering::Relaxed) == before + 1 {
            played.extend(frame);
        } else {
            assert!(frame.iter().all(|&s| s == 0.0), "stall frames are silent");
        }
        if !seeked && played.len() == 10_000 * ch {
            source.try_seek(Duration::from_millis(400)).unwrap();
            seeked = true;
        }
    }
    let mut expected = reference.render(0, 10_000);
    let from = reference.seek_frame(400.0);
    expected.extend(reference.render(from, usize::MAX / 4));
    assert_same(&played, &expected, "threaded stream");

    drop(source);
    drop(synced);
    drop(control);
    let deadline = Instant::now() + Duration::from_secs(5);
    while !thread.is_finished() {
        assert!(
            Instant::now() < deadline,
            "worker kept running after the mix was dropped"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    thread.join().unwrap();
}

// ---------------------------------------------------------------------------------------------
// Compressed (Ogg Vorbis) stems: incremental decode and exact native seeking.
// ---------------------------------------------------------------------------------------------

fn test_ogg() -> Arc<[u8]> {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/assets/ui/input-offsets/sound-test.ogg"
    );
    Arc::from(std::fs::read(path).expect("tracked test asset"))
}

fn read_frames(source: &mut dyn StemSource, frames: usize) -> Vec<i16> {
    let mut out = Vec::new();
    let mut left = frames;
    while left > 0 {
        let got = source.read(&mut out, left.min(997));
        if got == 0 {
            break;
        }
        left -= got;
    }
    out
}

#[test]
fn compressed_stem_decodes_incrementally_like_the_full_decode() {
    let bytes = test_ogg();
    let full = PcmBuffer::decode_from_audio_source(&AudioSource {
        bytes: Arc::clone(&bytes),
    })
    .unwrap();
    let mut source = CompressedStemSource::open(bytes).unwrap();
    assert_eq!(source.channels(), full.channels);
    assert_eq!(source.sample_rate(), full.sample_rate);
    let streamed = read_frames(&mut source, usize::MAX / 4);
    assert_eq!(streamed.len(), full.samples.len());
    assert!(streamed == full.samples[..], "incremental decode differs");
}

#[test]
fn compressed_stem_seeks_are_sample_exact() {
    let bytes = test_ogg();
    let full = PcmBuffer::decode_from_audio_source(&AudioSource {
        bytes: Arc::clone(&bytes),
    })
    .unwrap();
    let ch = usize::from(full.channels.get());
    let total = (full.samples.len() / ch) as u64;
    let rate = u64::from(full.sample_rate.get());
    assert!(
        total > 6 * rate,
        "the test asset must be long enough for far seeks"
    );

    let mut source = CompressedStemSource::open(bytes).unwrap();
    let targets = [
        total / 2,          // far forward: native seek
        total / 5,          // backward: native seek
        total / 5 + rate,   // near forward: decode and skip
        3,                  // backward to the start
        total * 3 / 4 + 17, // far forward again
        total - 100,        // close to the end
        total / 3 + 4321,   // backward
        total + 500,        // past the end
    ];
    // Plus pseudo-random far jumps in both directions.
    let mut state = 0x2545_f491_u64;
    let random_targets = (0..40).map(|_| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (state >> 33) % total
    });
    for target in targets.into_iter().chain(random_targets) {
        let reached = source.seek(target);
        assert_eq!(reached, target.min(total), "seek to {target}");
        let got = read_frames(&mut source, 4000);
        let from = (target.min(total) as usize) * ch;
        let to = (from + 4000 * ch).min(full.samples.len());
        assert!(
            got == full.samples[from..to],
            "decoded frames after seek to {target} differ from the full decode"
        );
    }
    assert!(
        source.native_seeks >= 30,
        "most far seeks must use the decoder's own seek (got {})",
        source.native_seeks
    );
}

#[test]
fn compressed_stem_streams_through_the_mixer_with_resampling_and_seeks() {
    let bytes = test_ogg();
    let full = PcmBuffer::decode_from_audio_source(&AudioSource {
        bytes: Arc::clone(&bytes),
    })
    .unwrap();
    let ogg_rate = full.sample_rate.get();
    let inst_rate = if ogg_rate == 48_000 { 44_100 } else { 48_000 };
    let ogg_secs = full.samples.len() as f64 / f64::from(full.channels.get()) / f64::from(ogg_rate);
    let inst = stem(
        TrackRole::Instrumental,
        0.0,
        0.7,
        2,
        inst_rate,
        ogg_secs.min(8.0),
    );
    let vocal = Stem {
        role: TrackRole::PlayerVocal,
        offset_ms: -30.0,
        volume: 0.9,
        channels: full.channels.get(),
        rate: ogg_rate,
        samples: Arc::clone(&full.samples),
    };
    let reference = ref_mix_setup(&[inst.clone(), vocal.clone()]);

    let compressed_len = bytes.len();
    let mut inputs = stem_inputs(std::slice::from_ref(&inst));
    inputs.push(StemInput {
        role: vocal.role,
        base_volume: 1.0,
        initial_volume: vocal.volume,
        offset_ms: vocal.offset_ms,
        source: Box::new(CompressedStemSource::open(bytes).unwrap()),
    });
    let mut h = harness_from(inputs, 1);
    assert_eq!(h.synced.compressed_bytes(), compressed_len);
    let head = h.read(20_000);
    assert_same(&head, &reference.render(0, 20_000), "compressed head");
    for ms in [ogg_secs * 600.0, 1000.0, ogg_secs * 900.0] {
        h.seek_ms(ms);
        let from = reference.seek_frame(ms);
        let got = h.read(6000);
        assert_same(
            &got,
            &reference.render(from, 6000),
            &format!("compressed after seek to {ms} ms"),
        );
    }
    let _ = h.read_to_end();
    assert_eq!(h.cursor.load(Ordering::Relaxed), reference.total_frames);
}

/// Exhaustive check over every song stem in `assets/` (slow: decodes each stem fully).
/// Run with `cargo test-all every_song_stem`.
#[test]
#[ignore = "slow: decodes every song stem in assets/; run with `cargo test-all`"]
fn every_song_stem_seeks_sample_exactly() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/assets/gameplay/songs");
    let mut stems = Vec::new();
    for song in std::fs::read_dir(root).unwrap().flatten() {
        if let Ok(files) = std::fs::read_dir(song.path().join("song")) {
            stems.extend(
                files
                    .flatten()
                    .map(|f| f.path())
                    .filter(|p| p.extension().is_some_and(|e| e == "ogg")),
            );
        }
    }
    stems.sort();
    assert!(!stems.is_empty());
    let mut native = 0;
    let mut seeks = 0;
    for path in &stems {
        let bytes: Arc<[u8]> = Arc::from(std::fs::read(path).unwrap());
        let full = PcmBuffer::decode_from_audio_source(&AudioSource {
            bytes: Arc::clone(&bytes),
        })
        .unwrap();
        let ch = usize::from(full.channels.get());
        let total = (full.samples.len() / ch) as u64;
        let mut source = CompressedStemSource::open(bytes).unwrap();
        let mut state = total ^ 0x9e37_79b9;
        for _ in 0..12 {
            state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1);
            let target = (state >> 33) % (total + 1000);
            let reached = source.seek(target);
            assert_eq!(reached, target.min(total), "{}", path.display());
            let got = read_frames(&mut source, 2000);
            let from = target.min(total) as usize * ch;
            let to = (from + 2000 * ch).min(full.samples.len());
            assert!(
                got == full.samples[from..to],
                "{}: seek to {target} differs",
                path.display()
            );
            seeks += 1;
        }
        native += source.native_seeks;
    }
    eprintln!(
        "{} stems, {seeks} seeks, {native} native seeks",
        stems.len()
    );
    assert!(native * 2 > seeks, "native seeks must serve most far seeks");
}
