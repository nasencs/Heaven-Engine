//! ECS playback: the subset of `bevy_audio`'s API the engine uses (`AudioPlayer`,
//! `PlaybackSettings`, `AudioSink`, `Volume`, `add_audio_source`), with the same semantics,
//! playing into the engine's mixer (`output`), which the miniaudio device pulls from.
//! Adapted from `bevy_audio` 0.20 (MIT OR Apache-2.0); spatial audio and `Pitch` are left out
//! because nothing in the engine uses them.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use super::codec::{AudioLoader, AudioSource, Decodable};
use super::miniaudio::{MiniaudioOutput, OUTPUT_CHANNELS};
use super::output::{Mixer, Player, VoiceSettings, mixer};
use super::source::{ChannelCount, Repeat, SampleRate, SeekError};
use crate::core::audio::fx::{AudioAnalyzer, BusId, FxChain, MixBuses};
use crate::core::preferences::UserPreferences;
use bevy::app::{App, Plugin, PostUpdate};
use bevy::asset::{Asset, AssetApp, Assets, Handle};
use bevy::ecs::prelude::*;
use bevy::log::warn;

/// Linear or decibel volume, as `bevy_audio::Volume`.
#[derive(Clone, Copy, Debug)]
pub enum Volume {
    Linear(f32),
    Decibels(f32),
}

impl Default for Volume {
    fn default() -> Self {
        Self::Linear(1.0)
    }
}

impl PartialEq for Volume {
    fn eq(&self, other: &Self) -> bool {
        self.to_linear() == other.to_linear()
    }
}

impl Volume {
    pub const SILENT: Self = Volume::Linear(0.0);

    pub fn to_linear(&self) -> f32 {
        match self {
            Self::Linear(v) => v.abs(),
            Self::Decibels(db) => 10.0f32.powf(db / 20.0),
        }
    }
}

impl std::ops::Mul<Self> for Volume {
    type Output = Self;

    fn mul(self, rhs: Self) -> Self {
        Volume::Linear(self.to_linear() * rhs.to_linear())
    }
}

/// Volume applied to every sink when it starts, as `bevy_audio::GlobalVolume`.
#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct GlobalVolume {
    pub volume: Volume,
}

/// What happens when a sound reaches its end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackMode {
    /// Stop; the entity and its sink stay (`AudioSink::empty()` turns true).
    Once,
    /// Start again from the beginning, forever.
    Loop,
    /// Despawn the entity.
    Despawn,
    /// Remove the audio components from the entity.
    Remove,
}

/// Initial settings of an [`AudioPlayer`]; read once, when playback starts.
#[derive(Component, Clone, Copy, Debug)]
pub struct PlaybackSettings {
    pub mode: PlaybackMode,
    pub volume: Volume,
    pub speed: f32,
    pub paused: bool,
    pub muted: bool,
    /// Where playback starts (Bevy's `start_position`); `None` starts at the beginning.
    pub start_position: Option<Duration>,
}

impl Default for PlaybackSettings {
    fn default() -> Self {
        Self::ONCE
    }
}

impl PlaybackSettings {
    pub const ONCE: PlaybackSettings = PlaybackSettings {
        mode: PlaybackMode::Once,
        volume: Volume::Linear(1.0),
        speed: 1.0,
        paused: false,
        muted: false,
        start_position: None,
    };
    pub const LOOP: PlaybackSettings = PlaybackSettings {
        mode: PlaybackMode::Loop,
        ..PlaybackSettings::ONCE
    };
    pub const DESPAWN: PlaybackSettings = PlaybackSettings {
        mode: PlaybackMode::Despawn,
        ..PlaybackSettings::ONCE
    };
    pub const REMOVE: PlaybackSettings = PlaybackSettings {
        mode: PlaybackMode::Remove,
        ..PlaybackSettings::ONCE
    };
}

/// Where a sound is mixed: its bus and, optionally, an effect chain of its own. Read once,
/// when playback starts. Sounds without it play on the SFX bus.
#[derive(Component, Clone, Debug, Default)]
pub struct AudioRoute {
    pub bus: BusId,
    pub fx: Option<FxChain>,
}

impl AudioRoute {
    pub const MUSIC: AudioRoute = AudioRoute {
        bus: BusId::MUSIC,
        fx: None,
    };
    pub const SFX: AudioRoute = AudioRoute {
        bus: BusId::SFX,
        fx: None,
    };
    pub const UI: AudioRoute = AudioRoute {
        bus: BusId::UI,
        fx: None,
    };
}

/// Plays the asset `S` (an [`AudioSource`] unless stated) once it has loaded.
#[derive(Component, Debug)]
#[require(PlaybackSettings)]
pub struct AudioPlayer<S = AudioSource>(pub Handle<S>)
where
    S: Asset + Decodable;

impl<S: Asset + Decodable> Clone for AudioPlayer<S> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl AudioPlayer<AudioSource> {
    pub fn new(source: Handle<AudioSource>) -> Self {
        Self(source)
    }
}

/// Playback control of a playing [`AudioPlayer`], as `bevy_audio::AudioSinkPlayback`.
pub trait AudioSinkPlayback {
    fn volume(&self) -> Volume;
    fn set_volume(&mut self, volume: Volume);
    fn speed(&self) -> f32;
    fn set_speed(&self, speed: f32);
    fn play(&self);
    /// Time played so far (at speed 1, in source time).
    fn position(&self) -> Duration;
    fn try_seek(&self, pos: Duration) -> Result<(), SeekError>;
    fn pause(&self);
    fn is_paused(&self) -> bool;
    fn stop(&self);
    /// Whether the sound has ended (or was stopped).
    fn empty(&self) -> bool;
    fn is_muted(&self) -> bool;
    fn mute(&mut self);
    fn unmute(&mut self);
}

/// Inserted on an [`AudioPlayer`] entity when its sound starts.
#[derive(Component)]
pub struct AudioSink {
    player: Player,
    /// Volume to restore on unmute while muted.
    managed_volume: Option<Volume>,
}

impl AudioSink {
    /// Moves this sound to another bus.
    pub fn set_bus(&self, bus: BusId) {
        self.player.set_bus(bus);
    }

    /// Replaces this sound's own effect chain.
    pub fn set_fx(&self, fx: Option<FxChain>) {
        self.player.set_fx(fx);
    }
}

impl AudioSinkPlayback for AudioSink {
    fn volume(&self) -> Volume {
        self.managed_volume
            .unwrap_or_else(|| Volume::Linear(self.player.volume()))
    }

    fn set_volume(&mut self, volume: Volume) {
        if self.is_muted() {
            self.managed_volume = Some(volume);
        } else {
            self.player.set_volume(volume.to_linear());
        }
    }

    fn speed(&self) -> f32 {
        self.player.speed()
    }

    fn set_speed(&self, speed: f32) {
        self.player.set_speed(speed);
    }

    fn play(&self) {
        self.player.play();
    }

    fn position(&self) -> Duration {
        self.player.get_pos()
    }

    fn try_seek(&self, pos: Duration) -> Result<(), SeekError> {
        self.player.try_seek(pos)
    }

    fn pause(&self) {
        self.player.pause();
    }

    fn is_paused(&self) -> bool {
        self.player.is_paused()
    }

    fn stop(&self) {
        self.player.stop();
    }

    fn empty(&self) -> bool {
        self.player.empty()
    }

    fn is_muted(&self) -> bool {
        self.managed_volume.is_some()
    }

    fn mute(&mut self) {
        self.managed_volume = Some(self.volume());
        self.player.set_volume(0.0);
    }

    fn unmute(&mut self) {
        if let Some(volume) = self.managed_volume.take() {
            self.player.set_volume(volume.to_linear());
        }
    }
}

/// The open output device and the mixer it plays. Without a device (none found, or a
/// headless machine) nothing plays and no `AudioSink` is inserted, as with `bevy_audio`.
#[derive(Resource)]
pub struct AudioOutput {
    mixer: Option<Mixer>,
    device: Option<MiniaudioOutput>,
    /// The mixer's buses, or detached ones without a mixer.
    buses: MixBuses,
    analyzer: AudioAnalyzer,
    /// Device period asked for, in milliseconds (0: the backend's default).
    period_ms: u32,
    /// The song clock subtracts the output latency (`compensateOutputLatency`).
    compensate_latency: bool,
}

/// Measured output latency in milliseconds as `f64` bits (NaN: no device), for the Options
/// screen, which has no access to the output.
static OUTPUT_LATENCY_MS_BITS: AtomicU64 = AtomicU64::new(0x7ff8_0000_0000_0000);

/// Output latency of the open device in milliseconds, if one is open.
pub fn measured_output_latency_ms() -> Option<f64> {
    let ms = f64::from_bits(OUTPUT_LATENCY_MS_BITS.load(Ordering::Relaxed));
    ms.is_finite().then_some(ms)
}

/// Rate detached buses build effects for when there is no device.
const DETACHED_RATE: u32 = 48_000;

impl AudioOutput {
    /// Opens the default playback device through miniaudio with the default buffer.
    pub fn open_default() -> Self {
        Self::open_with(0, true)
    }

    /// Opens the default playback device asking for periods of `period_ms` (0: default).
    pub fn open_with(period_ms: u32, compensate_latency: bool) -> Self {
        let mut mixer_handle = None;
        let device = MiniaudioOutput::open(period_ms, |rate| {
            let channels = ChannelCount::new(OUTPUT_CHANNELS).unwrap_or(ChannelCount::MIN);
            let rate = SampleRate::new(rate).unwrap_or(SampleRate::MIN);
            let (handle, mut output) = mixer(channels, rate);
            mixer_handle = Some(handle);
            Box::new(move |out: &mut [f32]| output.render(out))
        });
        match device {
            Ok(device) => {
                let buses = mixer_handle.as_ref().map_or_else(
                    || MixBuses::detached(device.sample_rate()),
                    |m| m.buses().clone(),
                );
                // Silent until the user's volume is applied (the sound tray sets it every
                // frame), so nothing plays louder than configured at startup.
                buses.set_output_volume(0.0);
                let analyzer = AudioAnalyzer::new(buses.clone());
                let mut output = Self {
                    mixer: mixer_handle,
                    device: Some(device),
                    analyzer,
                    buses,
                    period_ms,
                    compensate_latency,
                };
                output.publish_latency();
                output
            }
            Err(err) => {
                warn!("No audio device found ({err}); audio is disabled.");
                Self::disabled()
            }
        }
    }

    /// An output with no device: sounds never start.
    pub fn disabled() -> Self {
        let buses = MixBuses::detached(DETACHED_RATE);
        OUTPUT_LATENCY_MS_BITS.store(f64::NAN.to_bits(), Ordering::Relaxed);
        Self {
            mixer: None,
            device: None,
            analyzer: AudioAnalyzer::new(buses.clone()),
            buses,
            period_ms: 0,
            compensate_latency: true,
        }
    }

    /// An output that plays into `mixer` with no device (tests drain the mixer themselves).
    #[cfg(test)]
    pub(crate) fn with_mixer(mixer: Mixer) -> Self {
        let buses = mixer.buses().clone();
        Self {
            mixer: Some(mixer),
            device: None,
            analyzer: AudioAnalyzer::new(buses.clone()),
            buses,
            period_ms: 0,
            compensate_latency: true,
        }
    }

    /// The mix buses (master, music, sfx, ui and any named ones).
    pub fn buses(&self) -> &MixBuses {
        &self.buses
    }

    /// Spectrum and level analysis of the buses, for visualizers.
    pub fn analyzer(&self) -> &AudioAnalyzer {
        &self.analyzer
    }

    /// Time from rendering a frame to hearing it, in milliseconds, if a device is open.
    pub fn output_latency_ms(&self) -> Option<f64> {
        self.device.as_ref().map(|d| d.output_latency_s() * 1000.0)
    }

    /// What the song clock subtracts for the device: its latency when compensation is on.
    pub fn clock_latency_ms(&self) -> f64 {
        if self.compensate_latency {
            self.output_latency_ms().unwrap_or(0.0)
        } else {
            0.0
        }
    }

    fn publish_latency(&mut self) {
        let latency_s = self.device.as_ref().map(MiniaudioOutput::output_latency_s);
        if let Some(s) = latency_s {
            self.analyzer.set_output_latency_s(s);
        }
        let ms = latency_s.map_or(f64::NAN, |s| s * 1000.0);
        OUTPUT_LATENCY_MS_BITS.store(ms.to_bits(), Ordering::Relaxed);
    }

    /// Applies the audio preferences: reopens the device when the buffer changed (sounds keep
    /// playing after a short gap) and sets latency compensation.
    pub fn apply_preferences(&mut self, period_ms: u32, compensate_latency: bool) {
        self.compensate_latency = compensate_latency;
        if period_ms == self.period_ms {
            return;
        }
        self.period_ms = period_ms;
        if let Some(device) = self.device.as_mut()
            && let Err(err) = device.reopen(period_ms)
        {
            warn!("Audio buffer change failed: {err}; audio is disabled.");
        }
        self.publish_latency();
    }

    /// Output rate of the open device.
    pub fn sample_rate(&self) -> Option<u32> {
        self.device.as_ref().map(MiniaudioOutput::sample_rate)
    }
}

impl FromWorld for AudioOutput {
    fn from_world(world: &mut World) -> Self {
        let (period_ms, compensate) =
            world
                .get_resource::<UserPreferences>()
                .map_or((0, true), |p| {
                    let snap = p.snapshot();
                    (snap.audio_buffer_ms, snap.compensate_output_latency)
                });
        Self::open_with(period_ms, compensate)
    }
}

/// Follows the audio preferences (buffer size, latency compensation) when they change.
fn sync_audio_preferences(
    prefs: Option<Res<UserPreferences>>,
    output: Option<ResMut<AudioOutput>>,
    mut seen_revision: Local<Option<u64>>,
) {
    let (Some(prefs), Some(mut output)) = (prefs, output) else {
        return;
    };
    let revision = prefs.revision();
    if *seen_revision == Some(revision) {
        return;
    }
    *seen_revision = Some(revision);
    let snap = prefs.snapshot();
    output.apply_preferences(snap.audio_buffer_ms, snap.compensate_output_latency);
}

/// Marker: despawn the entity when its sound ends.
#[derive(Component, Default)]
pub struct PlaybackDespawnMarker;

/// Marker: remove the audio components when the sound ends.
#[derive(Component, Default)]
pub struct PlaybackRemoveMarker;

#[derive(SystemSet, Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AudioPlaybackSystems;

/// Starts every [`AudioPlayer`] whose asset has loaded and that has no sink yet.
pub fn play_queued_audio_system<S: Asset + Decodable>(
    audio_output: Option<Res<AudioOutput>>,
    audio_sources: Res<Assets<S>>,
    global_volume: Option<Res<GlobalVolume>>,
    query_nonplaying: Query<
        (
            Entity,
            &AudioPlayer<S>,
            &PlaybackSettings,
            Option<&AudioRoute>,
        ),
        Without<AudioSink>,
    >,
    mut commands: Commands,
) {
    let Some(mixer) = audio_output.as_ref().and_then(|o| o.mixer.as_ref()) else {
        return;
    };
    let global = global_volume.map_or(Volume::default(), |g| g.volume);
    for (entity, source_handle, settings, route) in &query_nonplaying {
        let Some(audio_source) = audio_sources.get(&source_handle.0) else {
            continue;
        };
        let decoder = audio_source.decoder();
        let source: Box<dyn super::source::Source + Send> = match settings.mode {
            PlaybackMode::Loop => Box::new(Repeat::new(decoder)),
            PlaybackMode::Once | PlaybackMode::Despawn | PlaybackMode::Remove => Box::new(decoder),
        };
        // Start with the final volume/speed/pause, so no sample plays with the defaults.
        let volume = settings.volume * global;
        // Seek before the first sample: start paused, move, then play.
        let start_at = settings.start_position.filter(|pos| !pos.is_zero());
        let player = mixer.play(
            source,
            VoiceSettings {
                volume: if settings.muted {
                    0.0
                } else {
                    volume.to_linear()
                },
                speed: settings.speed,
                paused: settings.paused || start_at.is_some(),
                bus: route.map_or_else(BusId::default, |r| r.bus),
                fx: route.and_then(|r| r.fx.clone()),
            },
        );
        if let Some(pos) = start_at {
            // A position past the end leaves the sound where it was; it then plays from the start.
            let _ = player.try_seek(pos);
            if !settings.paused {
                player.play();
            }
        }
        let sink = AudioSink {
            player,
            managed_volume: settings.muted.then_some(volume),
        };
        match settings.mode {
            PlaybackMode::Loop | PlaybackMode::Once => {
                commands.entity(entity).insert(sink);
            }
            PlaybackMode::Despawn => {
                commands
                    .entity(entity)
                    .insert((sink, PlaybackDespawnMarker));
            }
            PlaybackMode::Remove => {
                commands.entity(entity).insert((sink, PlaybackRemoveMarker));
            }
        }
    }
}

/// Despawns or strips entities whose `Despawn` / `Remove` sound has ended.
#[allow(clippy::type_complexity)] // Bevy query filters; aliases would only hide them.
pub fn cleanup_finished_audio<S: Asset + Decodable>(
    mut commands: Commands,
    despawn: Query<(Entity, &AudioSink), (With<PlaybackDespawnMarker>, With<AudioPlayer<S>>)>,
    remove: Query<(Entity, &AudioSink), (With<PlaybackRemoveMarker>, With<AudioPlayer<S>>)>,
) {
    for (entity, sink) in &despawn {
        if sink.empty() {
            commands.entity(entity).despawn();
        }
    }
    for (entity, sink) in &remove {
        if sink.empty() {
            commands.entity(entity).remove::<(
                AudioPlayer<S>,
                AudioSink,
                PlaybackSettings,
                PlaybackRemoveMarker,
            )>();
        }
    }
}

/// Registers a playable asset type, as `bevy_audio::AddAudioSource`.
pub trait AddAudioSource {
    fn add_audio_source<S: Asset + Decodable>(&mut self) -> &mut Self;
}

impl AddAudioSource for App {
    fn add_audio_source<S: Asset + Decodable>(&mut self) -> &mut Self {
        self.init_asset::<S>().add_systems(
            PostUpdate,
            (play_queued_audio_system::<S>, cleanup_finished_audio::<S>)
                .in_set(AudioPlaybackSystems),
        );
        self
    }
}

/// Audio output through miniaudio plus the [`AudioSource`] asset and loader. Replaces
/// `bevy_audio::AudioPlugin`.
#[derive(Default)]
pub struct AudioPlugin {
    pub global_volume: GlobalVolume,
    /// Skip opening a device (tests and tools that only need the assets and systems).
    pub without_device: bool,
}

impl Plugin for AudioPlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(self.global_volume);
        if self.without_device {
            app.insert_resource(AudioOutput::disabled());
        } else {
            app.init_resource::<AudioOutput>();
        }
        app.add_audio_source::<AudioSource>()
            .init_asset_loader::<AudioLoader>()
            .add_systems(PostUpdate, sync_audio_preferences);
    }
}
