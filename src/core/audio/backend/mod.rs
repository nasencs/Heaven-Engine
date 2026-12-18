//! Audio output and decoding. miniaudio opens the output device, which pulls the engine's own
//! mixer (`output`), and decodes Ogg Vorbis, WAV, MP3 and FLAC; opus-pure decodes Ogg Opus.
//! `source` is the stream interface they share. The ECS side mirrors the part of `bevy_audio`
//! the engine uses, so the rest of the engine imports these types from here.

pub mod codec;
pub mod ecs;
pub(crate) mod miniaudio;
pub mod output;
pub mod source;
mod vorbis_offset;

#[cfg(test)]
pub(crate) use vorbis_offset::timeline as vorbis_timeline;

#[cfg(test)]
pub(crate) use miniaudio::MiniaudioOutput;

pub use codec::{
    AUDIO_EXTENSIONS, AudioDecoder, AudioFormat, AudioLoader, AudioSource, Decodable, detect_format,
};
pub use ecs::{
    AddAudioSource, AudioOutput, AudioPlaybackSystems, AudioPlayer, AudioPlugin, AudioRoute,
    AudioSink, AudioSinkPlayback, GlobalVolume, PlaybackMode, PlaybackSettings, Volume,
    measured_output_latency_ms,
};
pub use source::{ChannelCount, Repeat, Sample, SampleRate, SeekError, Source};

/// The audio types Bevy's prelude used to provide, for glob import next to `bevy::prelude::*`.
pub mod prelude {
    pub use super::{
        AudioPlayer, AudioSink, AudioSinkPlayback, AudioSource, Decodable, GlobalVolume,
        PlaybackMode, PlaybackSettings, Volume,
    };
}
