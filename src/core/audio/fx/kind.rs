//! The catalogue of native effects: names scripts use, parameters and construction.

use std::sync::Arc;

use super::dsp::{Biquad, Bitcrush, Delay, Drive, Effect, FilterShape, Gain, Limiter, Reverb};
use super::param::{ParamSet, ParamSpec};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectKind {
    LowPass,
    HighPass,
    BandPass,
    Notch,
    Peak,
    LowShelf,
    HighShelf,
    Delay,
    Reverb,
    Drive,
    Bitcrush,
    Gain,
    Limiter,
}

const CUTOFF_MIN_HZ: f32 = 10.0;
const CUTOFF_MAX_HZ: f32 = 22_000.0;
const Q_MIN: f32 = 0.1;
const Q_MAX: f32 = 20.0;
const BUTTERWORTH_Q: f32 = std::f32::consts::FRAC_1_SQRT_2;

const fn cutoff(default: f32) -> ParamSpec {
    ParamSpec::new("cutoff_hz", CUTOFF_MIN_HZ, CUTOFF_MAX_HZ, default)
}
const fn q(default: f32) -> ParamSpec {
    ParamSpec::new("q", Q_MIN, Q_MAX, default)
}
const GAIN_DB_EQ: ParamSpec = ParamSpec::new("gain_db", -36.0, 36.0, 0.0);
const MIX_FULL: ParamSpec = ParamSpec::new("mix", 0.0, 1.0, 1.0);

const LOWPASS: &[ParamSpec] = &[cutoff(20_000.0), q(BUTTERWORTH_Q)];
const HIGHPASS: &[ParamSpec] = &[cutoff(20.0), q(BUTTERWORTH_Q)];
const BANDPASS: &[ParamSpec] = &[cutoff(1_000.0), q(1.0)];
const NOTCH: &[ParamSpec] = &[cutoff(1_000.0), q(1.0)];
const PEAK: &[ParamSpec] = &[cutoff(1_000.0), q(1.0), GAIN_DB_EQ];
const LOWSHELF: &[ParamSpec] = &[cutoff(200.0), q(BUTTERWORTH_Q), GAIN_DB_EQ];
const HIGHSHELF: &[ParamSpec] = &[cutoff(4_000.0), q(BUTTERWORTH_Q), GAIN_DB_EQ];
const DELAY: &[ParamSpec] = &[
    ParamSpec::new("time_ms", 1.0, 2_000.0, 250.0),
    ParamSpec::new("feedback", 0.0, 0.95, 0.35),
    ParamSpec::new("mix", 0.0, 1.0, 0.3),
];
const REVERB: &[ParamSpec] = &[
    ParamSpec::new("room", 0.0, 1.0, 0.5),
    ParamSpec::new("damping", 0.0, 1.0, 0.5),
    ParamSpec::new("width", 0.0, 1.0, 1.0),
    ParamSpec::new("mix", 0.0, 1.0, 0.25),
];
const DRIVE: &[ParamSpec] = &[ParamSpec::new("drive", 1.0, 50.0, 4.0), MIX_FULL];
const BITCRUSH: &[ParamSpec] = &[
    ParamSpec::new("bits", 1.0, 16.0, 8.0),
    ParamSpec::new("downsample", 1.0, 64.0, 1.0),
    MIX_FULL,
];
const GAIN: &[ParamSpec] = &[ParamSpec::new("gain_db", -60.0, 24.0, 0.0)];
const LIMITER: &[ParamSpec] = &[
    ParamSpec::new("threshold_db", -24.0, 0.0, 0.0),
    ParamSpec::new("release_ms", 10.0, 1_000.0, 120.0),
];

impl EffectKind {
    pub const ALL: [EffectKind; 13] = [
        Self::LowPass,
        Self::HighPass,
        Self::BandPass,
        Self::Notch,
        Self::Peak,
        Self::LowShelf,
        Self::HighShelf,
        Self::Delay,
        Self::Reverb,
        Self::Drive,
        Self::Bitcrush,
        Self::Gain,
        Self::Limiter,
    ];

    /// Canonical name, as scripts write it.
    pub fn name(self) -> &'static str {
        match self {
            Self::LowPass => "lowpass",
            Self::HighPass => "highpass",
            Self::BandPass => "bandpass",
            Self::Notch => "notch",
            Self::Peak => "peak",
            Self::LowShelf => "lowshelf",
            Self::HighShelf => "highshelf",
            Self::Delay => "delay",
            Self::Reverb => "reverb",
            Self::Drive => "drive",
            Self::Bitcrush => "bitcrush",
            Self::Gain => "gain",
            Self::Limiter => "limiter",
        }
    }

    /// Parses a kind name; case, `_`, `-` and spaces are ignored, and short aliases
    /// (`lpf`, `hpf`, `bpf`, `eq`, `echo`, `distortion`, `crush`) are accepted.
    pub fn parse(raw: &str) -> Option<Self> {
        let name: String = raw
            .chars()
            .filter(|c| !matches!(c, '_' | '-' | ' '))
            .flat_map(char::to_lowercase)
            .collect();
        Some(match name.as_str() {
            "lowpass" | "lpf" => Self::LowPass,
            "highpass" | "hpf" => Self::HighPass,
            "bandpass" | "bpf" => Self::BandPass,
            "notch" | "bandstop" => Self::Notch,
            "peak" | "peaking" | "eq" => Self::Peak,
            "lowshelf" => Self::LowShelf,
            "highshelf" => Self::HighShelf,
            "delay" | "echo" => Self::Delay,
            "reverb" => Self::Reverb,
            "drive" | "distortion" | "overdrive" => Self::Drive,
            "bitcrush" | "bitcrusher" | "crush" => Self::Bitcrush,
            "gain" | "volume" => Self::Gain,
            "limiter" => Self::Limiter,
            _ => return None,
        })
    }

    pub fn params(self) -> &'static [ParamSpec] {
        match self {
            Self::LowPass => LOWPASS,
            Self::HighPass => HIGHPASS,
            Self::BandPass => BANDPASS,
            Self::Notch => NOTCH,
            Self::Peak => PEAK,
            Self::LowShelf => LOWSHELF,
            Self::HighShelf => HIGHSHELF,
            Self::Delay => DELAY,
            Self::Reverb => REVERB,
            Self::Drive => DRIVE,
            Self::Bitcrush => BITCRUSH,
            Self::Gain => GAIN,
            Self::Limiter => LIMITER,
        }
    }

    /// Builds a processor for `sample_rate` Hz (sizes delay lines) and its shared parameters.
    /// Allocates: call it on the game thread, never on the audio thread.
    pub fn create(self, sample_rate: u32) -> (Box<dyn Effect>, Arc<ParamSet>) {
        let params = Arc::new(ParamSet::new(self.params()));
        let p = Arc::clone(&params);
        let effect: Box<dyn Effect> = match self {
            Self::LowPass => Box::new(Biquad::new(FilterShape::LowPass, p)),
            Self::HighPass => Box::new(Biquad::new(FilterShape::HighPass, p)),
            Self::BandPass => Box::new(Biquad::new(FilterShape::BandPass, p)),
            Self::Notch => Box::new(Biquad::new(FilterShape::Notch, p)),
            Self::Peak => Box::new(Biquad::new(FilterShape::Peak, p)),
            Self::LowShelf => Box::new(Biquad::new(FilterShape::LowShelf, p)),
            Self::HighShelf => Box::new(Biquad::new(FilterShape::HighShelf, p)),
            Self::Delay => Box::new(Delay::new(p, sample_rate)),
            Self::Reverb => Box::new(Reverb::new(p, sample_rate)),
            Self::Drive => Box::new(Drive::new(p)),
            Self::Bitcrush => Box::new(Bitcrush::new(p)),
            Self::Gain => Box::new(Gain::new(p)),
            Self::Limiter => Box::new(Limiter::new(p)),
        };
        (effect, params)
    }
}
