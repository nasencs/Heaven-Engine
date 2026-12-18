//! Mix buses: every voice is mixed into one bus; each bus runs its effect chain and volume,
//! then feeds the master bus, which runs its own chain and a safety limiter.
//!
//! Buses are identified by their creation index ([`BusId`]). The four built-in buses always
//! exist; scripts can add named ones (up to [`MAX_BUSES`] in total), which feed the master bus.

use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use super::analysis::AnalysisTap;
use super::chain::{FxChain, FxError};
use super::param::{FxParam, ParamSpec, Smoothed};

/// Most buses a mixer holds, built-ins included.
pub const MAX_BUSES: usize = 32;
/// Frames the mixer renders per internal block (device buffers are split into blocks).
pub const MAX_BLOCK_FRAMES: usize = 1024;

const BUS_VOLUME: ParamSpec = ParamSpec::new("volume", 0.0, 4.0, 1.0);
/// The user's volume (sound tray, mute, window focus), applied once after the master bus.
const OUTPUT_VOLUME: ParamSpec = ParamSpec::new("output_volume", 0.0, 1.0, 1.0);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BusId(pub u32);

impl BusId {
    pub const MASTER: BusId = BusId(0);
    pub const MUSIC: BusId = BusId(1);
    pub const SFX: BusId = BusId(2);
    pub const UI: BusId = BusId(3);

    #[inline]
    pub fn index(self) -> usize {
        self.0 as usize
    }
}

impl Default for BusId {
    /// Sounds that do not say otherwise are effects.
    fn default() -> Self {
        Self::SFX
    }
}

/// Names of the built-in buses, in [`BusId`] order.
pub const BUILTIN_BUSES: [&str; 4] = ["master", "music", "sfx", "ui"];

/// One bus, shared by the game thread (settings) and the audio thread (rendering).
#[derive(Debug)]
pub struct BusShared {
    name: Arc<str>,
    fx: FxChain,
    volume: FxParam,
    tap: AnalysisTap,
}

impl BusShared {
    fn new(name: &str) -> Self {
        Self {
            name: Arc::from(name),
            fx: FxChain::new(),
            volume: FxParam::new(BUS_VOLUME),
            tap: AnalysisTap::default(),
        }
    }

    /// The bus output after its effects and volume (master: before the user's volume).
    pub fn tap(&self) -> &AnalysisTap {
        &self.tap
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn fx(&self) -> &FxChain {
        &self.fx
    }

    /// Linear volume, 0 to 4; returns the clamped value.
    pub fn set_volume(&self, volume: f32) -> f32 {
        self.volume.set(volume)
    }

    pub fn volume(&self) -> f32 {
        self.volume.get()
    }

    /// Back to the state of a new bus: no effects, centred, volume 1.
    pub fn reset(&self) {
        self.fx.clear();
        self.volume.set(1.0);
    }
}

/// Audio-thread state of one bus: its block buffer (allocated by the game thread) and the
/// smoothed volume.
pub struct BusRender {
    pub(crate) shared: Arc<BusShared>,
    pub(crate) buf: Vec<f32>,
    pub(crate) volume: Smoothed,
}

impl BusRender {
    pub(crate) fn new(shared: Arc<BusShared>, channels: usize) -> Self {
        let volume = Smoothed::new(shared.volume());
        Self {
            shared,
            buf: vec![0.0; MAX_BLOCK_FRAMES * channels.max(1)],
            volume,
        }
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Game-thread handle to a mixer's buses.
#[derive(Clone)]
pub struct MixBuses {
    list: Arc<Mutex<Vec<Arc<BusShared>>>>,
    output_volume: Arc<FxParam>,
    new_buses: Option<Sender<BusRender>>,
    channels: usize,
    sample_rate: u32,
}

impl MixBuses {
    /// The built-in buses, plus their audio-side state for the mixer.
    pub(crate) fn with_builtins(
        new_buses: Option<Sender<BusRender>>,
        channels: usize,
        sample_rate: u32,
    ) -> (Self, Vec<BusRender>) {
        let shared: Vec<Arc<BusShared>> = BUILTIN_BUSES
            .iter()
            .map(|name| Arc::new(BusShared::new(name)))
            .collect();
        let mut renders = Vec::with_capacity(MAX_BUSES);
        renders.extend(
            shared
                .iter()
                .map(|bus| BusRender::new(Arc::clone(bus), channels)),
        );
        (
            Self {
                list: Arc::new(Mutex::new(shared)),
                output_volume: Arc::new(FxParam::new(OUTPUT_VOLUME)),
                new_buses,
                channels,
                sample_rate,
            },
            renders,
        )
    }

    /// Buses with no mixer behind them (audio disabled): settings are kept, nothing plays.
    pub fn detached(sample_rate: u32) -> Self {
        Self::with_builtins(None, 2, sample_rate).0
    }

    /// Sets the user's volume (0 to 1), applied to the whole mix after the master bus. Sounds
    /// start at the right level because nothing scales them one by one.
    pub fn set_output_volume(&self, volume: f32) -> f32 {
        self.output_volume.set(volume)
    }

    pub fn output_volume(&self) -> f32 {
        self.output_volume.get()
    }

    pub(crate) fn output_volume_param(&self) -> Arc<FxParam> {
        Arc::clone(&self.output_volume)
    }

    /// Rate effects are built for.
    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Bus called `name` (case-insensitive).
    pub fn find(&self, name: &str) -> Option<(BusId, Arc<BusShared>)> {
        let name = name.trim();
        lock(&self.list)
            .iter()
            .enumerate()
            .find(|(_, bus)| bus.name.eq_ignore_ascii_case(name))
            .map(|(i, bus)| (BusId(i as u32), Arc::clone(bus)))
    }

    pub fn get(&self, id: BusId) -> Option<Arc<BusShared>> {
        lock(&self.list).get(id.index()).cloned()
    }

    /// The bus called `name`, created (feeding master) when it does not exist yet.
    pub fn create(&self, name: &str) -> Result<BusId, FxError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(FxError::UnknownTarget(String::new()));
        }
        let mut list = lock(&self.list);
        if let Some(i) = list.iter().position(|b| b.name.eq_ignore_ascii_case(name)) {
            return Ok(BusId(i as u32));
        }
        if list.len() >= MAX_BUSES {
            return Err(FxError::TooManyBuses);
        }
        let bus = Arc::new(BusShared::new(name));
        let id = BusId(list.len() as u32);
        if let Some(tx) = &self.new_buses {
            // A closed channel means the output is gone; the bus still keeps its settings.
            let _ = tx.send(BusRender::new(Arc::clone(&bus), self.channels));
        }
        list.push(bus);
        Ok(id)
    }

    pub fn names(&self) -> Vec<String> {
        lock(&self.list)
            .iter()
            .map(|b| b.name.to_string())
            .collect()
    }

    /// Delay the song's path (music bus, then master) adds through script effects, in
    /// milliseconds. The song clock subtracts it so gameplay follows what is heard.
    pub fn song_latency_ms(&self) -> f64 {
        let frames: usize = [BusId::MUSIC, BusId::MASTER]
            .into_iter()
            .filter_map(|id| self.get(id))
            .map(|bus| bus.fx().latency_frames())
            .sum();
        if self.sample_rate == 0 {
            0.0
        } else {
            frames as f64 * 1000.0 / f64::from(self.sample_rate)
        }
    }

    /// Resets every bus (effects, pan, volume). Named buses stay, empty.
    pub fn reset_all(&self) {
        let list: Vec<Arc<BusShared>> = lock(&self.list).clone();
        for bus in list {
            bus.reset();
        }
    }
}
