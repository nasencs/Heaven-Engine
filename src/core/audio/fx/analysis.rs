//! Audio analysis for visualizers: every bus and every song stem keeps its most recent output
//! in a lock-free [`AnalysisTap`], and [`AudioAnalyzer`] turns it into levels on the game
//! thread, so the audio thread only stores one sample per frame.
//!
//! The mixer renders ahead of what is heard by the device buffer, so reads skip that many
//! frames back ([`AudioAnalyzer::set_output_latency_s`]): the analysis matches what plays now.
//!
//! Two kinds of spectrum are offered:
//! - [`AudioAnalyzer::bands`]: log-spaced bands over a frequency range, 0 to 1 on a
//!   [`FLOOR_DB`]..0 dBFS scale, instant rise and a [`RELEASE_S`] fall in audio time;
//! - [`AudioAnalyzer::bars`]: the classic FNF speaker bars (short 256-frame FFT, octave-like
//!   bands, 16 steps over a dB range, a limit on how fast each bar moves). See [`bar_levels`].

use std::collections::HashMap;
use std::fmt;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use std::time::Instant;

use rustfft::num_complex::Complex32;
use rustfft::{Fft, FftPlanner};

use super::bus::{BusId, MixBuses};
use crate::core::audio::sound::TrackRole;

/// Frames a tap keeps (about 170 ms at 48 kHz: the device buffer plus an FFT window).
pub const TAP_FRAMES: usize = 8192;
/// FFT length used for band levels (about 43 ms at 48 kHz, 23 Hz per bin).
pub const FFT_SIZE: usize = 2048;
/// Frames measured by [`AudioAnalyzer::level`] (about 21 ms at 48 kHz).
const LEVEL_FRAMES: usize = 1024;
/// Level 0 corresponds to this many dBFS; 1 to full scale.
pub const FLOOR_DB: f32 = -60.0;
/// Time constant of the fall after a peak, in seconds.
pub const RELEASE_S: f32 = 0.12;
/// Most bands one request may ask for.
pub const MAX_BANDS: usize = 128;
/// Default frequency range of [`AudioAnalyzer::bands`].
pub const DEFAULT_MIN_HZ: f32 = 30.0;
pub const DEFAULT_MAX_HZ: f32 = 16_000.0;

/// The most recent mono output of one bus. One writer (the audio thread), any readers.
pub struct AnalysisTap {
    ring: Box<[AtomicU32]>,
    written: AtomicU64,
}

impl fmt::Debug for AnalysisTap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnalysisTap")
            .field("written", &self.written_frames())
            .finish_non_exhaustive()
    }
}

impl Default for AnalysisTap {
    fn default() -> Self {
        Self {
            ring: (0..TAP_FRAMES).map(|_| AtomicU32::new(0)).collect(),
            written: AtomicU64::new(0),
        }
    }
}

impl AnalysisTap {
    /// Starts a block of frames; they become visible to readers when the writer is dropped.
    pub(crate) fn writer(&self) -> TapWriter<'_> {
        TapWriter {
            pos: self.written.load(Ordering::Relaxed),
            tap: self,
        }
    }

    /// Frames written since the tap was created.
    pub fn written_frames(&self) -> u64 {
        self.written.load(Ordering::Acquire)
    }

    /// Writes one frame and publishes it (for writers that produce one frame at a time).
    #[inline]
    pub(crate) fn push_one(&self, sample: f32) {
        let pos = self.written.load(Ordering::Relaxed);
        if let Some(slot) = self.ring.get(pos as usize % TAP_FRAMES) {
            slot.store(sample.to_bits(), Ordering::Relaxed);
        }
        self.written.store(pos + 1, Ordering::Release);
    }

    /// Copies the last `out.len()` frames, oldest first; see [`Self::read_delayed`].
    pub fn latest(&self, out: &mut [f32]) -> u64 {
        self.read_delayed(out, 0)
    }

    /// Copies the `out.len()` frames that end `delay_frames` before the newest one, oldest
    /// first. Frames never written or no longer held read as zero. Returns the position the
    /// copy ends at. A block being written at the same time may show up partly, which is
    /// harmless for analysis.
    pub fn read_delayed(&self, out: &mut [f32], delay_frames: u64) -> u64 {
        let written = self.written_frames();
        let end = written.saturating_sub(delay_frames);
        let oldest = written.saturating_sub(TAP_FRAMES as u64);
        let len = out.len() as u64;
        for (i, slot) in out.iter_mut().enumerate() {
            let frame = (end + i as u64).checked_sub(len);
            *slot = match frame {
                Some(f) if f >= oldest => self
                    .ring
                    .get(f as usize % TAP_FRAMES)
                    .map_or(0.0, |s| f32::from_bits(s.load(Ordering::Relaxed))),
                _ => 0.0,
            };
        }
        end
    }
}

/// Position of a stem in [`StemTaps`] (and in the per-stem effect chains).
pub(crate) fn stem_slot(role: TrackRole) -> usize {
    match role {
        TrackRole::Instrumental => 0,
        TrackRole::PlayerVocal => 1,
        TrackRole::OpponentVocal => 2,
        TrackRole::SpectatorVocal => 3,
        TrackRole::SharedVocal => 4,
    }
}

/// One tap per song stem, written by the song mix with each stem's decoded audio (before its
/// volume and effects, mono) at the song's sample rate.
#[derive(Clone)]
pub struct StemTaps {
    taps: Arc<[AnalysisTap]>,
    rate_hz: Arc<AtomicU32>,
}

impl Default for StemTaps {
    fn default() -> Self {
        Self {
            taps: (0..5).map(|_| AnalysisTap::default()).collect(),
            rate_hz: Arc::new(AtomicU32::new(0)),
        }
    }
}

impl fmt::Debug for StemTaps {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StemTaps").finish_non_exhaustive()
    }
}

impl StemTaps {
    pub fn tap(&self, role: TrackRole) -> Option<&AnalysisTap> {
        self.taps.get(stem_slot(role))
    }

    /// Rate the song mix runs at (0 before a song is loaded).
    pub fn sample_rate(&self) -> u32 {
        self.rate_hz.load(Ordering::Relaxed)
    }

    pub(crate) fn set_sample_rate(&self, rate_hz: u32) {
        self.rate_hz.store(rate_hz, Ordering::Relaxed);
    }

    pub(crate) fn same_as(&self, other: &StemTaps) -> bool {
        Arc::ptr_eq(&self.taps, &other.taps)
    }
}

/// Writes one block into a tap; publishes it on drop.
pub(crate) struct TapWriter<'a> {
    tap: &'a AnalysisTap,
    pos: u64,
}

impl TapWriter<'_> {
    #[inline]
    pub(crate) fn push(&mut self, sample: f32) {
        if let Some(slot) = self.tap.ring.get(self.pos as usize % TAP_FRAMES) {
            slot.store(sample.to_bits(), Ordering::Relaxed);
        }
        self.pos += 1;
    }
}

impl Drop for TapWriter<'_> {
    fn drop(&mut self) {
        self.tap.written.store(self.pos, Ordering::Release);
    }
}

/// Maps a linear amplitude to 0..1 on the [`FLOOR_DB`]..0 dBFS scale.
pub fn amplitude_to_level(amplitude: f32) -> f32 {
    if amplitude.is_nan() || amplitude <= 0.0 {
        return 0.0;
    }
    let db = 20.0 * amplitude.log10();
    ((db - FLOOR_DB) / -FLOOR_DB).clamp(0.0, 1.0)
}

/// Band edges, log-spaced from `min_hz` to `max_hz`.
pub fn band_edges_hz(count: usize, min_hz: f32, max_hz: f32) -> Vec<f32> {
    let ratio = (max_hz / min_hz).max(1.0);
    (0..=count)
        .map(|i| min_hz * ratio.powf(i as f32 / count.max(1) as f32))
        .collect()
}

/// FFT magnitudes of the latest [`FFT_SIZE`] frames, as amplitudes (a full-scale sine reads 1
/// in its bin).
struct Spectrum {
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    samples: Vec<f32>,
    buf: Vec<Complex32>,
    scratch: Vec<Complex32>,
}

impl Spectrum {
    fn new() -> Self {
        let fft = FftPlanner::new().plan_fft_forward(FFT_SIZE);
        let scratch = vec![Complex32::default(); fft.get_inplace_scratch_len()];
        // Hann window; its coherent gain (0.5) is undone in `analyze`.
        let window = (0..FFT_SIZE)
            .map(|i| {
                let x = std::f32::consts::TAU * i as f32 / FFT_SIZE as f32;
                0.5 - 0.5 * x.cos()
            })
            .collect();
        Self {
            fft,
            window,
            samples: vec![0.0; FFT_SIZE],
            buf: vec![Complex32::default(); FFT_SIZE],
            scratch,
        }
    }

    /// Fills `mags` (FFT_SIZE / 2 bins) from the tap; returns the tap position analysed.
    fn analyze(&mut self, tap: &AnalysisTap, delay_frames: u64, mags: &mut Vec<f32>) -> u64 {
        let end = tap.read_delayed(&mut self.samples, delay_frames);
        for ((c, s), w) in self.buf.iter_mut().zip(&self.samples).zip(&self.window) {
            *c = Complex32::new(s * w, 0.0);
        }
        self.fft
            .process_with_scratch(&mut self.buf, &mut self.scratch);
        let scale = 4.0 / FFT_SIZE as f32;
        mags.clear();
        mags.extend(self.buf.iter().take(FFT_SIZE / 2).map(|c| c.norm() * scale));
        end
    }
}

/// Peak amplitude of each band: the loudest bin inside it, or the nearest bin when the band is
/// narrower than one bin.
fn band_amplitudes(mags: &[f32], sample_rate: f32, edges_hz: &[f32], out: &mut Vec<f32>) {
    out.clear();
    let bin_hz = sample_rate / FFT_SIZE as f32;
    let last = mags.len().saturating_sub(1);
    for pair in edges_hz.windows(2) {
        let (lo, hi) = (pair[0] / bin_hz, pair[1] / bin_hz);
        let first = (lo.ceil() as usize).min(last);
        let end = (hi.floor() as usize).min(last);
        let peak = if end >= first && hi.floor() >= lo.ceil() {
            mags.get(first..=end)
                .map_or(0.0, |m| m.iter().copied().fold(0.0, f32::max))
        } else {
            let centre = ((lo + hi) * 0.5).round() as usize;
            mags.get(centre.min(last)).copied().unwrap_or(0.0)
        };
        out.push(peak);
    }
}

#[derive(Default)]
struct Smoothing {
    values: Vec<f32>,
    at: u64,
}

impl Smoothing {
    /// Rises to `raw` at once; otherwise falls by the audio time since the last update.
    fn update(&mut self, raw: &[f32], at: u64, sample_rate: f32) -> &[f32] {
        if self.values.len() != raw.len() {
            self.values = raw.to_vec();
            self.at = at;
            return &self.values;
        }
        let dt_s = at.saturating_sub(self.at) as f32 / sample_rate.max(1.0);
        self.at = at;
        let fall = (-dt_s / RELEASE_S).exp();
        for (v, r) in self.values.iter_mut().zip(raw) {
            *v = r.max(*v * fall);
        }
        &self.values
    }
}

// ---------------------------------------------------------------------------------------------
// Speaker bars.

/// FFT length of [`bar_levels`] (about 5.8 ms at 44.1 kHz): short, so bars react at once.
pub const BARS_FFT_SIZE: usize = 256;
/// Steps a bar is quantised to.
const BARS_STEPS: f32 = 16.0;
/// Default dB span of the bars: a band this far below full scale reads 0.
pub const DEFAULT_BARS_DB_RANGE: f32 = 40.0;
/// Default fastest a bar moves, in levels per second (0.1 per frame at 60 fps).
pub const DEFAULT_BARS_MAX_STEP_PER_S: f32 = 6.0;
/// Most bars one request may ask for.
pub const MAX_BARS: usize = 32;
/// Longest frame gap the bar speed limit accounts for, so a hitch does not snap the bars.
const BARS_MAX_DT_S: f32 = 0.25;

/// Window of the bar FFT: a Blackman window shaped once more by a raised cosine, which keeps
/// the bars focused on their own band.
fn bars_window() -> Vec<f32> {
    let n = BARS_FFT_SIZE as f32;
    (0..BARS_FFT_SIZE)
        .map(|i| {
            let i = i as f32;
            let blackman = 0.42 - 0.5 * (std::f32::consts::TAU * i / (n - 1.0)).cos()
                + 0.08 * (2.0 * std::f32::consts::TAU * i / (n - 1.0)).cos();
            let shape = 1.0 - 0.85 * (std::f32::consts::TAU * i / n).cos();
            blackman * shape
        })
        .collect()
}

/// Raw (not speed-limited) bar levels of a stereo-sourced mono signal `samples`
/// ([`BARS_FFT_SIZE`] frames, mono = mean of the channels): `count` values in 0..=1, in 1/16
/// steps, from bass to treble.
///
/// The spectrum is split into `count + 1` bands whose edges grow geometrically over the bin
/// index (each band spans a fixed ratio of bins, about an octave for 7 bars); the last band is
/// dropped because it only holds the top bin. Each band sums its bin magnitudes (partial bins
/// at the edges by their share), is scaled by `bands / 12` so the overall height does not
/// depend on the band count, and is mapped from `-db_range..0` dB to 0..1.
pub fn bar_levels(samples: &[f32], count: usize, db_range: f32, scratch: &mut BarsFft) -> Vec<f32> {
    let n = BARS_FFT_SIZE;
    for ((c, s), w) in scratch
        .buf
        .iter_mut()
        .zip(samples.iter().chain(std::iter::repeat(&0.0)))
        .zip(&scratch.window)
    {
        // The mono mix is weighted 0.7 per channel (1.4 times the mean of two channels).
        *c = Complex32::new(1.4 * s * w, 0.0);
    }
    scratch
        .fft
        .process_with_scratch(&mut scratch.buf, &mut scratch.scratch);
    let half = n / 2;
    // Magnitude of bins 1..=half (no DC), as amplitudes; the Nyquist bin is not doubled.
    let mags: Vec<f32> = (0..half)
        .map(|i| {
            let c = scratch.buf.get(i + 1).copied().unwrap_or_default();
            let scale = if i + 1 == half { 1.0 } else { 2.0 };
            scale * c.norm() / n as f32
        })
        .collect();
    let mag = |i: i64| -> f32 {
        usize::try_from(i)
            .ok()
            .and_then(|i| mags.get(i))
            .copied()
            .unwrap_or(0.0)
    };
    let bands = count + 1;
    let edge = |i: usize| -> f32 {
        if i >= bands {
            0.0
        } else {
            256f32.powf(i as f32 / bands as f32) - 0.5
        }
    };
    (0..count)
        .map(|band| {
            let (lo, hi) = (edge(band), edge(band + 1));
            let (a, b) = (lo.ceil() as i64, hi.floor() as i64);
            let mut sum = 0.0;
            if b < a {
                sum += mag(b) * (hi - lo);
            } else {
                if a > 0 {
                    sum += mag(a - 1) * (a as f32 - lo);
                }
                for i in a..b {
                    sum += mag(i);
                }
                if b < 256 {
                    sum += mag(b) * (hi - b as f32);
                }
            }
            sum *= bands as f32 / 12.0;
            if sum.is_nan() || sum <= 0.0 {
                return 0.0;
            }
            let db = 20.0 * sum.log10();
            let steps = ((1.0 + db / db_range) * BARS_STEPS).trunc();
            steps.clamp(0.0, BARS_STEPS) / BARS_STEPS
        })
        .collect()
}

/// Buffers of the bar FFT, reused between calls.
pub struct BarsFft {
    fft: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    buf: Vec<Complex32>,
    scratch: Vec<Complex32>,
}

impl Default for BarsFft {
    fn default() -> Self {
        let fft = FftPlanner::new().plan_fft_forward(BARS_FFT_SIZE);
        let scratch = vec![Complex32::default(); fft.get_inplace_scratch_len()];
        Self {
            fft,
            window: bars_window(),
            buf: vec![Complex32::default(); BARS_FFT_SIZE],
            scratch,
        }
    }
}

/// Moves `values` toward `target`, each by at most `max_step`.
pub fn limit_bar_speed(values: &mut [f32], target: &[f32], max_step: f32) {
    for (v, t) in values.iter_mut().zip(target) {
        *v += (t - *v).clamp(-max_step, max_step);
    }
}

struct BarsState {
    values: Vec<f32>,
    last: Option<Instant>,
}

// ---------------------------------------------------------------------------------------------
// Analyzer.

/// What to analyse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TapSource<'a> {
    /// A bus, by name (case-insensitive).
    Bus(&'a str),
    /// A song stem's decoded audio.
    Stem(TrackRole),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum SourceKey {
    Bus(BusId),
    Stem(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct BandsKey {
    source: SourceKey,
    count: usize,
    min_hz_bits: u32,
    max_hz_bits: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct BarsKey {
    source: SourceKey,
    count: usize,
    db_range_bits: u32,
    max_step_bits: u32,
}

struct AnalyzerState {
    spectrum: Spectrum,
    bars_fft: BarsFft,
    /// Latest magnitudes per source, with the tap position they were computed at.
    mags: HashMap<SourceKey, (u64, Vec<f32>)>,
    bands: HashMap<BandsKey, Smoothing>,
    levels: HashMap<SourceKey, Smoothing>,
    bars: HashMap<BarsKey, BarsState>,
    stems: Option<StemTaps>,
    output_latency_s: f64,
    scratch: Vec<f32>,
}

/// Game-thread analyser over a mixer's buses and the song's stems. Cheap to clone; spectra are
/// cached until the source has new audio, so several scripts asking for the same source in one
/// frame share one FFT.
#[derive(Clone)]
pub struct AudioAnalyzer {
    buses: MixBuses,
    state: Arc<Mutex<AnalyzerState>>,
}

impl fmt::Debug for AudioAnalyzer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AudioAnalyzer").finish_non_exhaustive()
    }
}

impl AudioAnalyzer {
    pub fn new(buses: MixBuses) -> Self {
        Self {
            buses,
            state: Arc::new(Mutex::new(AnalyzerState {
                spectrum: Spectrum::new(),
                bars_fft: BarsFft::default(),
                mags: HashMap::new(),
                bands: HashMap::new(),
                levels: HashMap::new(),
                bars: HashMap::new(),
                stems: None,
                output_latency_s: 0.0,
                scratch: Vec::new(),
            })),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, AnalyzerState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Time between the mixer rendering a frame and the device playing it; reads go back this
    /// far so the analysis follows what is heard.
    pub fn set_output_latency_s(&self, latency_s: f64) {
        self.lock().output_latency_s = latency_s.max(0.0);
    }

    /// Uses `stems` for `TapSource::Stem` (the song player's taps).
    pub fn attach_stems(&self, stems: &StemTaps) {
        let mut state = self.lock();
        if state.stems.as_ref().is_some_and(|s| s.same_as(stems)) {
            return;
        }
        state.stems = Some(stems.clone());
    }

    /// Runs `f` on the tap of `source` with its key, sample rate and read delay in frames.
    fn with_source<R>(
        &self,
        source: TapSource<'_>,
        state: &mut AnalyzerState,
        f: impl FnOnce(&mut AnalyzerState, &AnalysisTap, SourceKey, f32, u64) -> R,
    ) -> Option<R> {
        let latency_s = state.output_latency_s;
        let delay = |rate: f32| (latency_s * f64::from(rate)).round() as u64;
        match source {
            TapSource::Bus(name) => {
                let (id, shared) = self.buses.find(name)?;
                let rate = self.buses.sample_rate() as f32;
                Some(f(
                    state,
                    shared.tap(),
                    SourceKey::Bus(id),
                    rate,
                    delay(rate),
                ))
            }
            TapSource::Stem(role) => {
                let stems = state.stems.clone()?;
                let rate = stems.sample_rate() as f32;
                let tap = stems.tap(role)?;
                let rate = if rate > 0.0 { rate } else { 44_100.0 };
                Some(f(
                    state,
                    tap,
                    SourceKey::Stem(stem_slot(role)),
                    rate,
                    delay(rate),
                ))
            }
        }
    }

    /// `count` band levels (0 to 1) of `source`, log-spaced from `min_hz` to `max_hz`. `None`
    /// when the source does not exist.
    pub fn bands(
        &self,
        source: TapSource<'_>,
        count: usize,
        min_hz: f32,
        max_hz: f32,
    ) -> Option<Vec<f32>> {
        let count = count.clamp(1, MAX_BANDS);
        let mut guard = self.lock();
        self.with_source(source, &mut guard, |state, tap, key, rate, delay| {
            let nyquist = rate * 0.5;
            let min_hz = min_hz.clamp(1.0, nyquist);
            let max_hz = max_hz.clamp(min_hz, nyquist);
            let written = tap.written_frames();
            let cached = state
                .mags
                .get(&key)
                .is_some_and(|(at, _)| *at == written.saturating_sub(delay));
            let (at, mags) = state.mags.entry(key).or_default();
            if !cached {
                *at = state.spectrum.analyze(tap, delay, mags);
            }
            let at = *at;
            let edges = band_edges_hz(count, min_hz, max_hz);
            band_amplitudes(mags, rate, &edges, &mut state.scratch);
            for v in &mut state.scratch {
                *v = amplitude_to_level(*v);
            }
            let key = BandsKey {
                source: key,
                count,
                min_hz_bits: min_hz.to_bits(),
                max_hz_bits: max_hz.to_bits(),
            };
            let smooth = state.bands.entry(key).or_default();
            smooth.update(&state.scratch, at, rate).to_vec()
        })
    }

    /// Overall level (0 to 1, RMS on the dB scale) of `source`.
    pub fn level(&self, source: TapSource<'_>) -> Option<f32> {
        let mut guard = self.lock();
        self.with_source(source, &mut guard, |state, tap, key, rate, delay| {
            state.scratch.resize(LEVEL_FRAMES, 0.0);
            let at = tap.read_delayed(&mut state.scratch, delay);
            let power = state.scratch.iter().map(|s| s * s).sum::<f32>() / LEVEL_FRAMES as f32;
            // RMS of a full-scale sine is 1/sqrt(2); scale so it reads as full scale.
            let raw = [amplitude_to_level(power.sqrt() * std::f32::consts::SQRT_2)];
            let smooth = state.levels.entry(key).or_default();
            smooth
                .update(&raw, at, rate)
                .first()
                .copied()
                .unwrap_or(0.0)
        })
    }

    /// Speaker bars of `source` (see [`bar_levels`]), each moving at most `max_step_per_s`
    /// levels per second of real time.
    pub fn bars(
        &self,
        source: TapSource<'_>,
        count: usize,
        db_range: f32,
        max_step_per_s: f32,
    ) -> Option<Vec<f32>> {
        self.bars_at(source, count, db_range, max_step_per_s, Instant::now())
    }

    /// [`Self::bars`] at a given time (tests).
    pub fn bars_at(
        &self,
        source: TapSource<'_>,
        count: usize,
        db_range: f32,
        max_step_per_s: f32,
        now: Instant,
    ) -> Option<Vec<f32>> {
        let count = count.clamp(1, MAX_BARS);
        let db_range = if db_range > 0.0 {
            db_range
        } else {
            DEFAULT_BARS_DB_RANGE
        };
        let mut guard = self.lock();
        self.with_source(source, &mut guard, |state, tap, key, _, delay| {
            state.scratch.resize(BARS_FFT_SIZE, 0.0);
            tap.read_delayed(&mut state.scratch, delay);
            let raw = bar_levels(&state.scratch, count, db_range, &mut state.bars_fft);
            let key = BarsKey {
                source: key,
                count,
                db_range_bits: db_range.to_bits(),
                max_step_bits: max_step_per_s.to_bits(),
            };
            let bars = state.bars.entry(key).or_insert_with(|| BarsState {
                values: vec![0.0; count],
                last: None,
            });
            if max_step_per_s > 0.0 {
                // The first read moves one 60 fps frame's worth.
                let dt_s = bars.last.map_or(1.0 / 60.0, |t| {
                    now.saturating_duration_since(t)
                        .as_secs_f32()
                        .min(BARS_MAX_DT_S)
                });
                limit_bar_speed(&mut bars.values, &raw, max_step_per_s * dt_s);
            } else {
                bars.values.copy_from_slice(&raw);
            }
            bars.last = Some(now);
            bars.values.clone()
        })
    }
}
