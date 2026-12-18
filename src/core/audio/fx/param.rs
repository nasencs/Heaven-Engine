//! Effect parameters: written by the game thread, read by the audio thread without locks.

use std::borrow::Cow;
use std::sync::atomic::{AtomicU32, Ordering};

/// Time constant of parameter smoothing on the audio thread, in seconds. Long enough to avoid
/// clicks ("zipper noise") when a script jumps a value, short enough to feel immediate.
pub const SMOOTHING_TIME_S: f32 = 0.005;

/// Description of one parameter of an effect kind. Native effects name their parameters with
/// static strings; script effects declare theirs at load time.
#[derive(Debug, Clone, PartialEq)]
pub struct ParamSpec {
    pub name: Cow<'static, str>,
    pub min: f32,
    pub max: f32,
    pub default: f32,
}

impl ParamSpec {
    pub const fn new(name: &'static str, min: f32, max: f32, default: f32) -> Self {
        Self {
            name: Cow::Borrowed(name),
            min,
            max,
            default,
        }
    }

    /// `value` clamped to the range; non-finite values give the default.
    pub fn clamp(&self, value: f32) -> f32 {
        if value.is_finite() {
            value.clamp(self.min, self.max)
        } else {
            self.default
        }
    }
}

/// Target value of one parameter, shared between threads.
#[derive(Debug)]
pub struct FxParam {
    spec: ParamSpec,
    bits: AtomicU32,
}

impl FxParam {
    pub fn new(spec: ParamSpec) -> Self {
        let bits = AtomicU32::new(spec.default.to_bits());
        Self { spec, bits }
    }

    pub fn spec(&self) -> &ParamSpec {
        &self.spec
    }

    /// Sets the target (clamped to the parameter's range) and returns the stored value.
    pub fn set(&self, value: f32) -> f32 {
        let v = self.spec.clamp(value);
        self.bits.store(v.to_bits(), Ordering::Relaxed);
        v
    }

    #[inline]
    pub fn get(&self) -> f32 {
        f32::from_bits(self.bits.load(Ordering::Relaxed))
    }
}

/// The parameters of one effect instance, in the order of its kind's specs.
#[derive(Debug)]
pub struct ParamSet {
    params: Box<[FxParam]>,
}

impl ParamSet {
    pub fn new(specs: &[ParamSpec]) -> Self {
        Self {
            params: specs.iter().cloned().map(FxParam::new).collect(),
        }
    }

    /// Index of the parameter called `name` (case-insensitive).
    pub fn index_of(&self, name: &str) -> Option<usize> {
        let name = name.trim();
        self.params
            .iter()
            .position(|p| p.spec.name.eq_ignore_ascii_case(name))
    }

    pub fn get(&self, index: usize) -> Option<&FxParam> {
        self.params.get(index)
    }

    /// Target value of parameter `index`, or 0 when out of range.
    #[inline]
    pub fn value(&self, index: usize) -> f32 {
        self.params.get(index).map_or(0.0, FxParam::get)
    }

    pub fn names(&self) -> impl Iterator<Item = &str> + '_ {
        self.params.iter().map(|p| p.spec.name.as_ref())
    }

    pub fn len(&self) -> usize {
        self.params.len()
    }

    pub fn is_empty(&self) -> bool {
        self.params.is_empty()
    }
}

/// One-pole smoother run per frame on the audio thread.
#[derive(Debug, Clone, Copy)]
pub struct Smoothed {
    current: f32,
    coef: f32,
    rate: f32,
}

impl Smoothed {
    pub fn new(initial: f32) -> Self {
        Self {
            current: initial,
            coef: 1.0,
            rate: 0.0,
        }
    }

    fn update_rate(&mut self, sample_rate: f32) {
        if self.rate != sample_rate {
            self.rate = sample_rate;
            self.coef = if sample_rate > 0.0 {
                1.0 - (-1.0 / (SMOOTHING_TIME_S * sample_rate)).exp()
            } else {
                1.0
            };
        }
    }

    /// Advances one frame towards `target` and returns the new value.
    #[inline]
    pub fn next(&mut self, target: f32, sample_rate: f32) -> f32 {
        self.update_rate(sample_rate);
        let diff = target - self.current;
        let next = self.current + diff * self.coef;
        // Snap once close, or once a step no longer moves the value (f32 resolution).
        if diff.abs() <= 1e-6 * target.abs().max(1.0) || next == self.current {
            self.current = target;
        } else {
            self.current = next;
        }
        self.current
    }

    #[inline]
    pub fn current(&self) -> f32 {
        self.current
    }

    /// Jumps to `value` without smoothing.
    pub fn snap(&mut self, value: f32) {
        self.current = value;
    }
}
