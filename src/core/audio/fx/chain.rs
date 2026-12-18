//! An ordered chain of named effects plus a pan stage, shared between the game thread (which
//! edits it) and the audio thread (which runs it).
//!
//! Parameter and pan changes are lock-free (atomics). Adding or removing an effect takes a short
//! lock; the audio thread only ever `try_lock`s and plays the block dry if the game thread holds
//! it at that instant. Effects are built and dropped on the game thread.

use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError};

use thiserror::Error;

use super::dsp::{Effect, pan_gains};
use super::kind::EffectKind;
use super::param::{FxParam, ParamSet, ParamSpec, Smoothed};

/// Most effects one chain holds.
pub const MAX_CHAIN_EFFECTS: usize = 16;

const PAN_SPEC: ParamSpec = ParamSpec::new("pan", -1.0, 1.0, 0.0);

#[derive(Debug, Error, Clone, PartialEq)]
pub enum FxError {
    #[error("unknown effect kind '{0}'")]
    UnknownKind(String),
    #[error("an effect chain holds at most {MAX_CHAIN_EFFECTS} effects")]
    ChainFull,
    #[error("no effect named '{0}'")]
    NoSuchEffect(String),
    #[error("effect '{effect}' ({kind}) has no parameter '{param}'; it has: {known}")]
    UnknownParam {
        effect: String,
        kind: String,
        param: String,
        known: String,
    },
    #[error("unknown audio target '{0}'")]
    UnknownTarget(String),
    #[error("too many audio buses")]
    TooManyBuses,
    #[error("effect script '{id}': {message}")]
    Script { id: String, message: String },
}

struct Slot {
    name: Arc<str>,
    effect: Box<dyn Effect>,
    bypass: Arc<AtomicBool>,
}

struct Entry {
    name: Arc<str>,
    /// Kind name for messages: a native kind, or `script:<id>`.
    kind: Cow<'static, str>,
    params: Arc<ParamSet>,
    bypass: Arc<AtomicBool>,
}

struct AudioSide {
    slots: Vec<Slot>,
    pan: Smoothed,
}

struct Shared {
    has_effects: AtomicBool,
    /// Sum of the effects' latencies in frames (see [`Effect::latency_frames`]).
    latency_frames: AtomicUsize,
    pan: FxParam,
    /// Pan is off centre, or still gliding back to it.
    pan_engaged: AtomicBool,
    audio: Mutex<AudioSide>,
    /// Game-thread index of the effects (never touched by the audio thread).
    index: Mutex<Vec<Entry>>,
}

#[derive(Clone)]
pub struct FxChain(Arc<Shared>);

impl std::fmt::Debug for FxChain {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FxChain")
            .field("effects", &self.effect_names())
            .field("pan", &self.pan())
            .finish()
    }
}

impl Default for FxChain {
    fn default() -> Self {
        Self::new()
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    // Only plain values live behind these locks: keep using them after a panic elsewhere.
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

impl FxChain {
    pub fn new() -> Self {
        Self(Arc::new(Shared {
            has_effects: AtomicBool::new(false),
            latency_frames: AtomicUsize::new(0),
            pan: FxParam::new(PAN_SPEC),
            pan_engaged: AtomicBool::new(false),
            audio: Mutex::new(AudioSide {
                slots: Vec::with_capacity(MAX_CHAIN_EFFECTS),
                pan: Smoothed::new(0.0),
            }),
            index: Mutex::new(Vec::with_capacity(MAX_CHAIN_EFFECTS)),
        }))
    }

    /// Whether `other` is a handle to this same chain.
    pub fn same_as(&self, other: &FxChain) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }

    /// Adds effect `name` of `kind` at the end of the chain, built for `sample_rate` Hz. An
    /// effect with the same name is replaced in place (its position is kept).
    pub fn insert(&self, name: &str, kind: EffectKind, sample_rate: u32) -> Result<(), FxError> {
        let (effect, params) = kind.create(sample_rate);
        self.insert_effect(name, Cow::Borrowed(kind.name()), effect, params)
    }

    /// Adds an already built processor as effect `name` (see [`Self::insert`]); `kind` names it
    /// in messages.
    pub fn insert_effect(
        &self,
        name: &str,
        kind: Cow<'static, str>,
        effect: Box<dyn Effect>,
        params: Arc<ParamSet>,
    ) -> Result<(), FxError> {
        let name: Arc<str> = Arc::from(name.trim());
        let bypass = Arc::new(AtomicBool::new(false));
        let slot = Slot {
            name: Arc::clone(&name),
            effect,
            bypass: Arc::clone(&bypass),
        };
        let mut index = lock(&self.0.index);
        let replaced = {
            let mut audio = lock(&self.0.audio);
            let replaced = match audio.slots.iter_mut().find(|s| s.name == name) {
                Some(existing) => Some(std::mem::replace(existing, slot)),
                None => {
                    if audio.slots.len() >= MAX_CHAIN_EFFECTS {
                        return Err(FxError::ChainFull);
                    }
                    audio.slots.push(slot);
                    None
                }
            };
            self.update_latency(&audio);
            replaced
        };
        self.0.has_effects.store(true, Ordering::Release);
        let entry = Entry {
            name: Arc::clone(&name),
            kind,
            params,
            bypass,
        };
        match index.iter_mut().find(|e| e.name == name) {
            Some(e) => *e = entry,
            None => index.push(entry),
        }
        // The old processor is dropped here, on the game thread, after the audio lock is free.
        drop(replaced);
        Ok(())
    }

    /// Removes effect `name`; `false` when there is none.
    pub fn remove(&self, name: &str) -> bool {
        let name = name.trim();
        let mut index = lock(&self.0.index);
        let removed = {
            let mut audio = lock(&self.0.audio);
            let pos = audio.slots.iter().position(|s| &*s.name == name);
            let removed = pos.map(|p| audio.slots.remove(p));
            self.0
                .has_effects
                .store(!audio.slots.is_empty(), Ordering::Release);
            self.update_latency(&audio);
            removed
        };
        index.retain(|e| &*e.name != name);
        removed.is_some()
    }

    /// Removes every effect and recentres the pan.
    pub fn clear(&self) {
        let mut index = lock(&self.0.index);
        let removed = {
            let mut audio = lock(&self.0.audio);
            self.0.has_effects.store(false, Ordering::Release);
            self.0.latency_frames.store(0, Ordering::Release);
            std::mem::take(&mut audio.slots)
        };
        index.clear();
        self.set_pan(0.0);
        drop(removed);
        // Give the audio side its capacity back (allocated here, not on the audio thread).
        lock(&self.0.audio).slots.reserve(MAX_CHAIN_EFFECTS);
    }

    fn with_param<R>(
        &self,
        effect: &str,
        param: &str,
        f: impl FnOnce(&FxParam) -> R,
    ) -> Result<R, FxError> {
        let index = lock(&self.0.index);
        let effect = effect.trim();
        let entry = index
            .iter()
            .find(|e| &*e.name == effect)
            .ok_or_else(|| FxError::NoSuchEffect(effect.to_string()))?;
        let p = entry
            .params
            .index_of(param)
            .and_then(|i| entry.params.get(i))
            .ok_or_else(|| FxError::UnknownParam {
                effect: effect.to_string(),
                kind: entry.kind.to_string(),
                param: param.trim().to_string(),
                known: entry.params.names().collect::<Vec<_>>().join(", "),
            })?;
        Ok(f(p))
    }

    /// Sets a parameter target (the audio thread glides to it); returns the clamped value.
    pub fn set_param(&self, effect: &str, param: &str, value: f32) -> Result<f32, FxError> {
        self.with_param(effect, param, |p| p.set(value))
    }

    /// Current target of a parameter.
    pub fn param(&self, effect: &str, param: &str) -> Result<f32, FxError> {
        self.with_param(effect, param, FxParam::get)
    }

    pub fn set_bypass(&self, effect: &str, bypass: bool) -> Result<(), FxError> {
        let index = lock(&self.0.index);
        let effect = effect.trim();
        let entry = index
            .iter()
            .find(|e| &*e.name == effect)
            .ok_or_else(|| FxError::NoSuchEffect(effect.to_string()))?;
        entry.bypass.store(bypass, Ordering::Relaxed);
        Ok(())
    }

    pub fn contains(&self, effect: &str) -> bool {
        let effect = effect.trim();
        lock(&self.0.index).iter().any(|e| &*e.name == effect)
    }

    pub fn effect_names(&self) -> Vec<String> {
        lock(&self.0.index)
            .iter()
            .map(|e| e.name.to_string())
            .collect()
    }

    /// Pan from -1 (left) to 1 (right); returns the clamped value.
    pub fn set_pan(&self, pan: f32) -> f32 {
        let v = self.0.pan.set(pan);
        if v != 0.0 {
            self.0.pan_engaged.store(true, Ordering::Release);
        }
        v
    }

    pub fn pan(&self) -> f32 {
        self.0.pan.get()
    }

    fn update_latency(&self, audio: &AudioSide) {
        let total = audio.slots.iter().map(|s| s.effect.latency_frames()).sum();
        self.0.latency_frames.store(total, Ordering::Release);
    }

    /// Frames by which this chain delays its signal: the sum of its effects' latencies (only
    /// script effects have one). Bypassing an effect keeps its latency, so timing stays put.
    #[inline]
    pub fn latency_frames(&self) -> usize {
        self.0.latency_frames.load(Ordering::Acquire)
    }

    /// Whether `process` would change the signal (cheap; one or two atomic loads).
    #[inline]
    pub fn is_active(&self) -> bool {
        self.0.has_effects.load(Ordering::Acquire) || self.0.pan_engaged.load(Ordering::Acquire)
    }

    /// Audio thread: runs pan and every effect that is not bypassed over `buf` in place.
    pub fn process(&self, buf: &mut [f32], channels: usize, sample_rate: f32) {
        if channels == 0 || !self.is_active() {
            return;
        }
        let mut audio = match self.0.audio.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::Poisoned(p)) => p.into_inner(),
            // The game thread is editing the chain right now: this block plays dry.
            Err(TryLockError::WouldBlock) => return,
        };
        // NaN or infinity would stay in filter and delay state forever: silence them here.
        for x in buf.iter_mut() {
            if !x.is_finite() {
                *x = 0.0;
            }
        }
        if channels >= 2 && self.0.pan_engaged.load(Ordering::Acquire) {
            let target = self.0.pan.get();
            for frame in buf.chunks_exact_mut(channels) {
                let (gl, gr) = pan_gains(audio.pan.next(target, sample_rate));
                if let Some(l) = frame.get_mut(0) {
                    *l *= gl;
                }
                if let Some(r) = frame.get_mut(1) {
                    *r *= gr;
                }
            }
            if self.0.pan.get() == 0.0 && audio.pan.current() == 0.0 {
                self.0.pan_engaged.store(false, Ordering::Release);
                // A pan set between the check and the store must not be lost.
                if self.0.pan.get() != 0.0 {
                    self.0.pan_engaged.store(true, Ordering::Release);
                }
            }
        }
        for slot in audio.slots.iter_mut() {
            if slot.bypass.load(Ordering::Relaxed) {
                slot.effect.process_bypassed(buf, channels, sample_rate);
            } else {
                slot.effect.process(buf, channels, sample_rate);
            }
        }
    }
}
