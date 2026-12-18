//! Native effect processors. All of them run on the audio thread: no allocation, no locks and
//! no panics in `process`. Buffers are interleaved `f32`; only the first [`FX_CHANNELS`]
//! channels are processed and any further channels pass through unchanged.

use std::f32::consts::{FRAC_PI_4, PI, SQRT_2};
use std::sync::Arc;

use super::param::{ParamSet, Smoothed};

/// Channels an effect processes (the engine's output is stereo).
pub const FX_CHANNELS: usize = 2;
/// Longest delay a delay effect can hold, in seconds.
pub const MAX_DELAY_S: f32 = 2.0;

/// An effect in a chain.
pub trait Effect: Send {
    /// Processes interleaved `buf` (`channels` per frame) in place at `sample_rate` Hz.
    fn process(&mut self, buf: &mut [f32], channels: usize, sample_rate: f32);

    /// Frames by which the effect delays its output (0 for every native effect).
    fn latency_frames(&self) -> usize {
        0
    }

    /// Runs while the effect is bypassed: leaves `buf` dry, but an effect with latency must
    /// still delay it by the same amount.
    fn process_bypassed(&mut self, _buf: &mut [f32], _channels: usize, _sample_rate: f32) {}
}

#[inline]
fn flush_denormal(x: f32) -> f32 {
    if x.abs() < 1e-20 { 0.0 } else { x }
}

#[inline]
fn db_to_linear(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

/// Equal-power pan gains for the left and right channel; `pan` is -1 (left) to 1 (right).
/// Both gains are 1 at the centre; a hard pan raises the remaining side by 3 dB.
pub fn pan_gains(pan: f32) -> (f32, f32) {
    let p = if pan.is_finite() {
        pan.clamp(-1.0, 1.0)
    } else {
        0.0
    };
    let angle = (p + 1.0) * FRAC_PI_4;
    (angle.cos() * SQRT_2, angle.sin() * SQRT_2)
}

// ---------------------------------------------------------------------------------------------
// Biquad filters (RBJ audio EQ cookbook formulas, transposed direct form II).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterShape {
    LowPass,
    HighPass,
    BandPass,
    Notch,
    Peak,
    LowShelf,
    HighShelf,
}

#[derive(Debug, Clone, Copy, Default)]
struct Coefs {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
}

impl Coefs {
    fn compute(shape: FilterShape, cutoff_hz: f32, q: f32, gain_db: f32, rate: f32) -> Self {
        let nyquist_safe = (rate * 0.49).max(1.0);
        let f0 = cutoff_hz.clamp(1.0, nyquist_safe);
        let q = q.max(0.01);
        let w0 = 2.0 * PI * f0 / rate.max(1.0);
        let (sin_w, cos_w) = w0.sin_cos();
        let alpha = sin_w / (2.0 * q);
        let a = 10f32.powf(gain_db / 40.0);
        let (b0, b1, b2, a0, a1, a2) = match shape {
            FilterShape::LowPass => {
                let b = (1.0 - cos_w) / 2.0;
                (b, 1.0 - cos_w, b, 1.0 + alpha, -2.0 * cos_w, 1.0 - alpha)
            }
            FilterShape::HighPass => {
                let b = (1.0 + cos_w) / 2.0;
                (b, -(1.0 + cos_w), b, 1.0 + alpha, -2.0 * cos_w, 1.0 - alpha)
            }
            FilterShape::BandPass => (alpha, 0.0, -alpha, 1.0 + alpha, -2.0 * cos_w, 1.0 - alpha),
            FilterShape::Notch => (
                1.0,
                -2.0 * cos_w,
                1.0,
                1.0 + alpha,
                -2.0 * cos_w,
                1.0 - alpha,
            ),
            FilterShape::Peak => (
                1.0 + alpha * a,
                -2.0 * cos_w,
                1.0 - alpha * a,
                1.0 + alpha / a,
                -2.0 * cos_w,
                1.0 - alpha / a,
            ),
            FilterShape::LowShelf => {
                let s = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) - (a - 1.0) * cos_w + s),
                    2.0 * a * ((a - 1.0) - (a + 1.0) * cos_w),
                    a * ((a + 1.0) - (a - 1.0) * cos_w - s),
                    (a + 1.0) + (a - 1.0) * cos_w + s,
                    -2.0 * ((a - 1.0) + (a + 1.0) * cos_w),
                    (a + 1.0) + (a - 1.0) * cos_w - s,
                )
            }
            FilterShape::HighShelf => {
                let s = 2.0 * a.sqrt() * alpha;
                (
                    a * ((a + 1.0) + (a - 1.0) * cos_w + s),
                    -2.0 * a * ((a - 1.0) + (a + 1.0) * cos_w),
                    a * ((a + 1.0) + (a - 1.0) * cos_w - s),
                    (a + 1.0) - (a - 1.0) * cos_w + s,
                    2.0 * ((a - 1.0) - (a + 1.0) * cos_w),
                    (a + 1.0) - (a - 1.0) * cos_w - s,
                )
            }
        };
        let inv = if a0.abs() > f32::EPSILON {
            1.0 / a0
        } else {
            1.0
        };
        Self {
            b0: b0 * inv,
            b1: b1 * inv,
            b2: b2 * inv,
            a1: a1 * inv,
            a2: a2 * inv,
        }
    }
}

/// Parameter indices of every biquad: `cutoff_hz`, `q` and (peak/shelf only) `gain_db`.
const BQ_CUTOFF: usize = 0;
const BQ_Q: usize = 1;
const BQ_GAIN: usize = 2;

pub struct Biquad {
    shape: FilterShape,
    params: Arc<ParamSet>,
    cutoff: Smoothed,
    q: Smoothed,
    gain_db: Smoothed,
    computed: Option<[f32; 4]>,
    coefs: Coefs,
    state: [[f32; 2]; FX_CHANNELS],
}

impl Biquad {
    pub fn new(shape: FilterShape, params: Arc<ParamSet>) -> Self {
        Self {
            shape,
            cutoff: Smoothed::new(params.value(BQ_CUTOFF)),
            q: Smoothed::new(params.value(BQ_Q)),
            gain_db: Smoothed::new(params.value(BQ_GAIN)),
            params,
            computed: None,
            coefs: Coefs::default(),
            state: [[0.0; 2]; FX_CHANNELS],
        }
    }

    fn refresh(&mut self, rate: f32) {
        let now = [
            self.cutoff.current(),
            self.q.current(),
            self.gain_db.current(),
            rate,
        ];
        let stale = self.computed.is_none_or(|c| {
            c.iter()
                .zip(now.iter())
                .any(|(a, b)| (a - b).abs() > 1e-4 * b.abs().max(1.0))
        });
        if stale {
            self.coefs = Coefs::compute(self.shape, now[0], now[1], now[2], rate);
            self.computed = Some(now);
        }
    }
}

impl Effect for Biquad {
    fn process(&mut self, buf: &mut [f32], channels: usize, rate: f32) {
        if channels == 0 {
            return;
        }
        let targets = [
            self.params.value(BQ_CUTOFF),
            self.params.value(BQ_Q),
            self.params.value(BQ_GAIN),
        ];
        for frame in buf.chunks_exact_mut(channels) {
            self.cutoff.next(targets[0], rate);
            self.q.next(targets[1], rate);
            self.gain_db.next(targets[2], rate);
            self.refresh(rate);
            let c = self.coefs;
            for (x, z) in frame.iter_mut().zip(self.state.iter_mut()) {
                let input = *x;
                let y = c.b0 * input + z[0];
                z[0] = flush_denormal(c.b1 * input - c.a1 * y + z[1]);
                z[1] = flush_denormal(c.b2 * input - c.a2 * y);
                if y.is_finite() {
                    *x = y;
                } else {
                    // Out-of-range input blew the filter up: restart it from silence.
                    *z = [0.0; 2];
                    *x = 0.0;
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Delay with feedback and fractional (interpolated) read position.

pub struct Delay {
    params: Arc<ParamSet>,
    time_ms: Smoothed,
    feedback: Smoothed,
    mix: Smoothed,
    line: Vec<[f32; FX_CHANNELS]>,
    write: usize,
}

impl Delay {
    pub fn new(params: Arc<ParamSet>, sample_rate: u32) -> Self {
        let frames = (MAX_DELAY_S * sample_rate.max(8_000) as f32).ceil() as usize + 2;
        Self {
            time_ms: Smoothed::new(params.value(0)),
            feedback: Smoothed::new(params.value(1)),
            mix: Smoothed::new(params.value(2)),
            params,
            line: vec![[0.0; FX_CHANNELS]; frames],
            write: 0,
        }
    }
}

impl Effect for Delay {
    fn process(&mut self, buf: &mut [f32], channels: usize, rate: f32) {
        let len = self.line.len();
        if channels == 0 || len < 2 {
            return;
        }
        let targets = [
            self.params.value(0),
            self.params.value(1),
            self.params.value(2),
        ];
        for frame in buf.chunks_exact_mut(channels) {
            let time_ms = self.time_ms.next(targets[0], rate);
            let feedback = self.feedback.next(targets[1], rate);
            let mix = self.mix.next(targets[2], rate);
            let delay = (time_ms * 0.001 * rate).clamp(1.0, (len - 2) as f32);
            let whole = delay.floor();
            let frac = delay - whole;
            let i0 = (self.write + len - whole as usize) % len;
            let i1 = (i0 + len - 1) % len;
            let (a, b) = match (self.line.get(i0), self.line.get(i1)) {
                (Some(a), Some(b)) => (*a, *b),
                _ => ([0.0; FX_CHANNELS], [0.0; FX_CHANNELS]),
            };
            let mut written = [0.0; FX_CHANNELS];
            for (c, x) in frame.iter_mut().take(FX_CHANNELS).enumerate() {
                let delayed = a[c] + (b[c] - a[c]) * frac;
                written[c] = flush_denormal(*x + delayed * feedback);
                *x = *x * (1.0 - mix) + delayed * mix;
            }
            if let Some(slot) = self.line.get_mut(self.write) {
                *slot = written;
            }
            self.write = (self.write + 1) % len;
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Reverb: a Schroeder/Moorer network (parallel damped combs into series all-passes), with the
// public-domain "Freeverb" tunings scaled to the sample rate.

const COMB_TUNING_44K: [usize; 8] = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617];
const ALLPASS_TUNING_44K: [usize; 4] = [556, 441, 341, 225];
const STEREO_SPREAD_44K: usize = 23;
const REVERB_INPUT_GAIN: f32 = 0.015;
const REVERB_WET_SCALE: f32 = 3.0;

struct Comb {
    buf: Vec<f32>,
    idx: usize,
    store: f32,
}

impl Comb {
    fn new(len: usize) -> Self {
        Self {
            buf: vec![0.0; len.max(1)],
            idx: 0,
            store: 0.0,
        }
    }

    #[inline]
    fn process(&mut self, input: f32, feedback: f32, damp: f32) -> f32 {
        let Some(slot) = self.buf.get_mut(self.idx) else {
            return 0.0;
        };
        let out = *slot;
        self.store = flush_denormal(out * (1.0 - damp) + self.store * damp);
        *slot = input + self.store * feedback;
        self.idx = (self.idx + 1) % self.buf.len();
        out
    }
}

struct AllPass {
    buf: Vec<f32>,
    idx: usize,
}

impl AllPass {
    fn new(len: usize) -> Self {
        Self {
            buf: vec![0.0; len.max(1)],
            idx: 0,
        }
    }

    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        let Some(slot) = self.buf.get_mut(self.idx) else {
            return input;
        };
        let stored = *slot;
        *slot = flush_denormal(input + stored * 0.5);
        self.idx = (self.idx + 1) % self.buf.len();
        stored - input
    }
}

pub struct Reverb {
    params: Arc<ParamSet>,
    room: Smoothed,
    damping: Smoothed,
    width: Smoothed,
    mix: Smoothed,
    combs: [Vec<Comb>; FX_CHANNELS],
    allpasses: [Vec<AllPass>; FX_CHANNELS],
}

impl Reverb {
    pub fn new(params: Arc<ParamSet>, sample_rate: u32) -> Self {
        let scale = sample_rate.max(8_000) as f32 / 44_100.0;
        let len = |n: usize, side: usize| {
            ((n + side * STEREO_SPREAD_44K) as f32 * scale).round() as usize
        };
        let combs = [0, 1].map(|side| {
            COMB_TUNING_44K
                .iter()
                .map(|&n| Comb::new(len(n, side)))
                .collect()
        });
        let allpasses = [0, 1].map(|side| {
            ALLPASS_TUNING_44K
                .iter()
                .map(|&n| AllPass::new(len(n, side)))
                .collect()
        });
        Self {
            room: Smoothed::new(params.value(0)),
            damping: Smoothed::new(params.value(1)),
            width: Smoothed::new(params.value(2)),
            mix: Smoothed::new(params.value(3)),
            params,
            combs,
            allpasses,
        }
    }
}

impl Effect for Reverb {
    fn process(&mut self, buf: &mut [f32], channels: usize, rate: f32) {
        if channels == 0 {
            return;
        }
        let targets = [
            self.params.value(0),
            self.params.value(1),
            self.params.value(2),
            self.params.value(3),
        ];
        for frame in buf.chunks_exact_mut(channels) {
            let room = self.room.next(targets[0], rate);
            let damping = self.damping.next(targets[1], rate);
            let width = self.width.next(targets[2], rate);
            let mix = self.mix.next(targets[3], rate);
            let feedback = 0.7 + 0.28 * room;
            let damp = 0.4 * damping;
            let left = frame.first().copied().unwrap_or(0.0);
            let right = if channels > 1 {
                frame.get(1).copied().unwrap_or(0.0)
            } else {
                left
            };
            let input = (left + right) * REVERB_INPUT_GAIN;
            let mut wet = [0.0f32; FX_CHANNELS];
            for (side, out) in wet.iter_mut().enumerate() {
                let (Some(combs), Some(aps)) =
                    (self.combs.get_mut(side), self.allpasses.get_mut(side))
                else {
                    continue;
                };
                let mut acc = 0.0;
                for comb in combs.iter_mut() {
                    acc += comb.process(input, feedback, damp);
                }
                for ap in aps.iter_mut() {
                    acc = ap.process(acc);
                }
                *out = acc;
            }
            let wet1 = width * 0.5 + 0.5;
            let wet2 = (1.0 - width) * 0.5;
            let out_l = (wet[0] * wet1 + wet[1] * wet2) * REVERB_WET_SCALE;
            let out_r = (wet[1] * wet1 + wet[0] * wet2) * REVERB_WET_SCALE;
            if channels == 1 {
                if let Some(x) = frame.first_mut() {
                    *x = *x * (1.0 - mix) + (out_l + out_r) * 0.5 * mix;
                }
            } else {
                if let Some(x) = frame.get_mut(0) {
                    *x = *x * (1.0 - mix) + out_l * mix;
                }
                if let Some(x) = frame.get_mut(1) {
                    *x = *x * (1.0 - mix) + out_r * mix;
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Waveshaping and level effects.

/// Soft saturation: `tanh(x * drive) / tanh(drive)`, blended with the dry signal by `mix`.
pub struct Drive {
    params: Arc<ParamSet>,
    drive: Smoothed,
    mix: Smoothed,
}

impl Drive {
    pub fn new(params: Arc<ParamSet>) -> Self {
        Self {
            drive: Smoothed::new(params.value(0)),
            mix: Smoothed::new(params.value(1)),
            params,
        }
    }
}

impl Effect for Drive {
    fn process(&mut self, buf: &mut [f32], channels: usize, rate: f32) {
        if channels == 0 {
            return;
        }
        let targets = [self.params.value(0), self.params.value(1)];
        for frame in buf.chunks_exact_mut(channels) {
            let drive = self.drive.next(targets[0], rate).max(1.0);
            let mix = self.mix.next(targets[1], rate);
            let norm = 1.0 / drive.tanh().max(1e-6);
            for x in frame.iter_mut().take(FX_CHANNELS) {
                let shaped = (*x * drive).tanh() * norm;
                *x = *x * (1.0 - mix) + shaped * mix;
            }
        }
    }
}

/// Bit-depth and sample-rate reduction.
pub struct Bitcrush {
    params: Arc<ParamSet>,
    mix: Smoothed,
    held: [f32; FX_CHANNELS],
    counter: u32,
}

impl Bitcrush {
    pub fn new(params: Arc<ParamSet>) -> Self {
        Self {
            mix: Smoothed::new(params.value(2)),
            params,
            held: [0.0; FX_CHANNELS],
            counter: 0,
        }
    }
}

impl Effect for Bitcrush {
    fn process(&mut self, buf: &mut [f32], channels: usize, rate: f32) {
        if channels == 0 {
            return;
        }
        // Bit depth and hold length are step values: they change at once, never glide.
        let bits = self.params.value(0).max(1.0);
        let levels = 2f32.powf(bits - 1.0);
        let hold = self.params.value(1).round().max(1.0) as u32;
        let mix_target = self.params.value(2);
        for frame in buf.chunks_exact_mut(channels) {
            let mix = self.mix.next(mix_target, rate);
            if self.counter == 0 {
                for (h, x) in self.held.iter_mut().zip(frame.iter()) {
                    *h = (x.clamp(-1.0, 1.0) * levels).round() / levels;
                }
            }
            self.counter = (self.counter + 1) % hold;
            for (x, h) in frame.iter_mut().zip(self.held.iter()) {
                *x = *x * (1.0 - mix) + *h * mix;
            }
        }
    }
}

/// Plain gain in decibels.
pub struct Gain {
    params: Arc<ParamSet>,
    gain_db: Smoothed,
}

impl Gain {
    pub fn new(params: Arc<ParamSet>) -> Self {
        Self {
            gain_db: Smoothed::new(params.value(0)),
            params,
        }
    }
}

impl Effect for Gain {
    fn process(&mut self, buf: &mut [f32], channels: usize, rate: f32) {
        if channels == 0 {
            return;
        }
        let target = self.params.value(0);
        for frame in buf.chunks_exact_mut(channels) {
            let g = db_to_linear(self.gain_db.next(target, rate));
            for x in frame.iter_mut().take(FX_CHANNELS) {
                *x *= g;
            }
        }
    }
}

/// Peak limiter without look-ahead: instant attack, exponential release. Keeps every sample
/// at or under the threshold.
pub struct Limiter {
    params: Option<Arc<ParamSet>>,
    threshold_db: f32,
    release_ms: f32,
    gain: f32,
}

impl Limiter {
    pub fn new(params: Arc<ParamSet>) -> Self {
        Self {
            threshold_db: params.value(0),
            release_ms: params.value(1),
            params: Some(params),
            gain: 1.0,
        }
    }

    /// A limiter with fixed settings (the master bus safety limiter).
    pub fn fixed(threshold_db: f32, release_ms: f32) -> Self {
        Self {
            params: None,
            threshold_db,
            release_ms,
            gain: 1.0,
        }
    }
}

impl Effect for Limiter {
    fn process(&mut self, buf: &mut [f32], channels: usize, rate: f32) {
        if channels == 0 {
            return;
        }
        if let Some(params) = &self.params {
            self.threshold_db = params.value(0);
            self.release_ms = params.value(1);
        }
        let threshold = db_to_linear(self.threshold_db);
        let release = if rate > 0.0 {
            1.0 - (-1.0 / (self.release_ms.max(1.0) * 0.001 * rate)).exp()
        } else {
            1.0
        };
        for frame in buf.chunks_exact_mut(channels) {
            let peak = frame.iter().take(FX_CHANNELS).fold(0.0f32, |m, x| {
                if x.is_finite() { m.max(x.abs()) } else { m }
            });
            let wanted = if peak > threshold {
                threshold / peak
            } else {
                1.0
            };
            if wanted < self.gain {
                self.gain = wanted;
            } else {
                self.gain += (wanted - self.gain) * release;
            }
            for x in frame.iter_mut().take(FX_CHANNELS) {
                *x = if x.is_finite() { *x * self.gain } else { 0.0 };
            }
        }
    }
}
