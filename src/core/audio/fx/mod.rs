//! Audio effects: native DSP processors, effect scripts, WebAssembly effects, effect chains
//! with pan, mix buses and the analysis taps behind visualizers.
//!
//! Signal flow: voice → (voice chain) → bus → (bus chain, bus volume) → master → (master
//! chain, master volume, user volume, safety limiter) → device. Each bus also writes its output
//! (master: before the user volume) into an analysis tap. Song stems additionally run their own chain
//! inside the sample-locked song mix, before the song's voice.

pub mod analysis;
pub mod bus;
pub mod chain;
pub mod dsp;
pub mod kind;
pub mod param;
pub mod script;
pub mod wasm;

pub use analysis::{AudioAnalyzer, StemTaps, TapSource};
pub use bus::{BUILTIN_BUSES, BusId, BusShared, MAX_BLOCK_FRAMES, MAX_BUSES, MixBuses};
pub use chain::{FxChain, FxError, MAX_CHAIN_EFFECTS};
pub use kind::EffectKind;
pub use script::{DspBlock, DspProgram, ScriptEffect, ScriptFxStatus};
pub use wasm::WasmEffect;
