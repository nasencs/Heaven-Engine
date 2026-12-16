//! Looping music that keeps only the compressed file in memory.
//!
//! [`LoopingAudio`] plays through [`LoopingDecoder`], which seeks the decoder back to the start
//! at the end of the stream, so memory stays at the size of the compressed file. (It predates
//! the engine's own `PlaybackMode::Loop`, which now loops the same way; `bevy_audio`'s buffered
//! every decoded sample of the first pass, ~40 MB for a 113 s stereo 44.1 kHz menu track.) On
//! top of that, the loader rejects undecodable files, and seeks past the end wrap around the
//! loop (the pause music starts at a random offset).
//!
//! Spawn it with `PlaybackMode::Once`: the source never ends, so playback never stops or despawns
//! it on its own.

use std::time::Duration;

use crate::core::audio::backend::{AddAudioSource, AudioDecoder, AudioSource, Decodable};
use crate::core::audio::backend::{ChannelCount, Sample, SampleRate, SeekError, Source};
use bevy::asset::io::Reader;
use bevy::asset::{AssetLoader, LoadContext};
use bevy::prelude::*;

/// A music file played as an endless loop without buffering decoded PCM.
#[derive(Asset, TypePath, Clone, Debug)]
pub struct LoopingAudio {
    source: AudioSource,
}

impl LoopingAudio {
    /// Wraps an encoded file, or returns an error if it cannot be decoded.
    pub fn from_audio_source(source: AudioSource) -> Result<Self, String> {
        AudioDecoder::try_new(&source).ok_or("cannot decode looping audio")?;
        Ok(Self { source })
    }

    /// Size of the compressed file kept in memory.
    pub fn byte_len(&self) -> usize {
        self.source.bytes.len()
    }
}

/// Loads the same formats as [`crate::core::audio::backend::AudioLoader`]. Bevy picks a loader by asset type before
/// extension, so `asset_server.load::<LoopingAudio>("x.ogg")` uses this one.
#[derive(Default, TypePath)]
pub struct LoopingAudioLoader;

impl AssetLoader for LoopingAudioLoader {
    type Asset = LoopingAudio;
    type Settings = ();
    type Error = std::io::Error;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _settings: &Self::Settings,
        _load_context: &mut LoadContext<'_>,
    ) -> Result<LoopingAudio, Self::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        // Reject undecodable files at load time, so playback never has to handle them.
        LoopingAudio::from_audio_source(AudioSource {
            bytes: bytes.into(),
        })
        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))
    }

    fn extensions(&self) -> &[&str] {
        crate::core::audio::backend::AUDIO_EXTENSIONS
    }
}

/// Endless source returned to the audio output. Silent if the decoder cannot be built (the
/// loader already rejected such files, so this only guards against a panic).
pub struct LoopingDecoder {
    source: AudioSource,
    inner: Option<AudioDecoder>,
    /// Loop length in frames, once known (counted on demand if the file does not report it).
    loop_frames: Option<u64>,
}

impl LoopingDecoder {
    /// Back to the first frame; a decoder that refuses the seek is reopened.
    fn restart(&mut self) {
        if !self.inner.as_mut().is_some_and(|d| d.seek_to_frame(0)) {
            self.inner = AudioDecoder::try_new(&self.source);
        }
    }

    /// Frames in one pass of the loop.
    fn loop_frames(&mut self) -> Option<u64> {
        if self.loop_frames.is_none() {
            let inner = self.inner.as_ref()?;
            self.loop_frames = inner.total_frames().or_else(|| {
                let fresh = AudioDecoder::try_new(&self.source)?;
                let channels = u64::from(fresh.channels().get());
                Some(fresh.count() as u64 / channels)
            });
        }
        self.loop_frames
    }
}

impl Iterator for LoopingDecoder {
    type Item = Sample;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        if let Some(sample) = self.inner.as_mut()?.next() {
            return Some(sample);
        }
        self.restart();
        // An empty stream ends instead of spinning.
        self.inner.as_mut()?.next()
    }
}

impl Source for LoopingDecoder {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        self.inner
            .as_ref()
            .map_or(ChannelCount::MIN, Source::channels)
    }

    fn sample_rate(&self) -> SampleRate {
        self.inner
            .as_ref()
            .map_or(SAMPLE_RATE_FALLBACK, Source::sample_rate)
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }

    /// Seeks within the loop: positions past the end wrap around.
    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        let Some(rate) = self
            .inner
            .as_ref()
            .map(|d| f64::from(d.sample_rate().get()))
        else {
            return Ok(());
        };
        let frames = (pos.as_secs_f64() * rate).round() as u64;
        let target = match self.loop_frames() {
            Some(total) if total > 0 => frames % total,
            _ => frames,
        };
        if !self.inner.as_mut().is_some_and(|d| d.seek_to_frame(target)) {
            return Err(SeekError::NotSupported {
                underlying_source: "looping audio",
            });
        }
        Ok(())
    }
}

const SAMPLE_RATE_FALLBACK: SampleRate = match SampleRate::new(44_100) {
    Some(rate) => rate,
    None => SampleRate::MIN,
};

impl Decodable for LoopingAudio {
    type Decoder = LoopingDecoder;

    fn decoder(&self) -> Self::Decoder {
        LoopingDecoder {
            source: self.source.clone(),
            inner: AudioDecoder::try_new(&self.source),
            loop_frames: None,
        }
    }
}

/// Registers [`LoopingAudio`] as a playable asset with its loader.
pub(crate) fn register(app: &mut App) {
    app.add_audio_source::<LoopingAudio>()
        .init_asset_loader::<LoopingAudioLoader>();
}
