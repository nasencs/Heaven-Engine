//! ECS playback: the subset of `bevy_audio`'s API the engine uses (`AudioPlayer`,
//! `PlaybackSettings`, `AudioSink`, `Volume`, `add_audio_source`), with the same semantics,
//! playing into the engine's mixer (`output`), which the miniaudio device pulls from.
//! Adapted from `bevy_audio` 0.20 (MIT OR Apache-2.0); spatial audio and `Pitch` are left out
//! because nothing in the engine uses them.

use std::time::Duration;

use super::codec::{AudioLoader, AudioSource, Decodable};
use super::miniaudio::{MiniaudioOutput, OUTPUT_CHANNELS};
use super::output::{Mixer, Player, VoiceSettings, mixer};
use super::source::{ChannelCount, Repeat, SampleRate, SeekError};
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
}

impl AudioOutput {
    /// Opens the default playback device through miniaudio.
    pub fn open_default() -> Self {
        let mut mixer_handle = None;
        let device = MiniaudioOutput::open(|rate| {
            let channels = ChannelCount::new(OUTPUT_CHANNELS).unwrap_or(ChannelCount::MIN);
            let rate = SampleRate::new(rate).unwrap_or(SampleRate::MIN);
            let (handle, mut output) = mixer(channels, rate);
            mixer_handle = Some(handle);
            Box::new(move |out: &mut [f32]| output.render(out))
        });
        match device {
            Ok(device) => Self {
                mixer: mixer_handle,
                device: Some(device),
            },
            Err(err) => {
                warn!("No audio device found ({err}); audio is disabled.");
                Self {
                    mixer: None,
                    device: None,
                }
            }
        }
    }

    /// An output with no device: sounds never start.
    pub fn disabled() -> Self {
        Self {
            mixer: None,
            device: None,
        }
    }

    /// An output that plays into `mixer` with no device (tests drain the mixer themselves).
    #[cfg(test)]
    pub(crate) fn with_mixer(mixer: Mixer) -> Self {
        Self {
            mixer: Some(mixer),
            device: None,
        }
    }

    /// Output rate of the open device.
    pub fn sample_rate(&self) -> Option<u32> {
        self.device.as_ref().map(MiniaudioOutput::sample_rate)
    }
}

impl FromWorld for AudioOutput {
    fn from_world(_world: &mut World) -> Self {
        Self::open_default()
    }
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
    query_nonplaying: Query<(Entity, &AudioPlayer<S>, &PlaybackSettings), Without<AudioSink>>,
    mut commands: Commands,
) {
    let Some(mixer) = audio_output.as_ref().and_then(|o| o.mixer.as_ref()) else {
        return;
    };
    let global = global_volume.map_or(Volume::default(), |g| g.volume);
    for (entity, source_handle, settings) in &query_nonplaying {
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
        let player = mixer.play(
            source,
            VoiceSettings {
                volume: if settings.muted {
                    0.0
                } else {
                    volume.to_linear()
                },
                speed: settings.speed,
                paused: settings.paused,
            },
        );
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
            .init_asset_loader::<AudioLoader>();
    }
}
