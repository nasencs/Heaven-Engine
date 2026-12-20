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
    /// Optional normalized `[start_frac, end_frac]` range within the track (`0.0..=1.0`).
    range_frac: Option<(f64, f64)>,
}

impl LoopingAudio {
    /// Wraps an encoded file, or returns an error if it cannot be decoded.
    pub fn from_audio_source(source: AudioSource) -> Result<Self, String> {
        AudioDecoder::try_new(&source).ok_or("cannot decode looping audio")?;
        Ok(Self {
            source,
            range_frac: None,
        })
    }

    /// Wraps an encoded file to loop over normalized fractions `[start_frac, end_frac]`.
    pub fn from_audio_source_range(
        source: AudioSource,
        start_frac: f64,
        end_frac: f64,
    ) -> Result<Self, String> {
        AudioDecoder::try_new(&source).ok_or("cannot decode looping audio")?;
        let start = start_frac.clamp(0.0, 1.0);
        let end = end_frac.clamp(0.0, 1.0);
        let range_frac = (start < end && (start > 0.0 || end < 1.0)).then_some((start, end));
        Ok(Self { source, range_frac })
    }

    /// Returns the total duration of `source` in milliseconds, if the decoder can report it.
    pub fn source_duration_ms(source: &AudioSource) -> Option<f64> {
        let dec = AudioDecoder::try_new(source)?;
        let total = dec.total_frames()?;
        let rate = f64::from(dec.sample_rate().get());
        if rate <= 0.0 {
            return None;
        }
        Some((total as f64 / rate) * 1000.0)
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
    /// Resolved frame bounds `[start_frame, end_frame)` (populated when range is active).
    start_frame: u64,
    end_frame: Option<u64>,
    /// Current sample index within the current frame window (`0..channels * clip_frames`).
    sample_cursor: u64,
}

impl LoopingDecoder {
    fn clip_sample_limit(&self) -> Option<u64> {
        let end = self.end_frame?;
        let frames = end.checked_sub(self.start_frame)?;
        let ch = u64::from(self.inner.as_ref()?.channels().get());
        Some(frames.saturating_mul(ch))
    }

    /// Back to the loop start frame; a decoder that refuses the seek is reopened.
    fn restart(&mut self) {
        self.sample_cursor = 0;
        let target = self.start_frame;
        if !self.inner.as_mut().is_some_and(|d| d.seek_to_frame(target)) {
            self.inner = AudioDecoder::try_new(&self.source);
            if target > 0 {
                let _ = self.inner.as_mut().is_some_and(|d| d.seek_to_frame(target));
            }
        }
    }

    /// Frames in one pass of the full file.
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
        if let Some(limit) = self.clip_sample_limit()
            && self.sample_cursor >= limit
        {
            self.restart();
        }
        if let Some(sample) = self.inner.as_mut()?.next() {
            if self.end_frame.is_some() {
                self.sample_cursor = self.sample_cursor.saturating_add(1);
            }
            return Some(sample);
        }
        self.restart();
        // An empty stream ends instead of spinning.
        let sample = self.inner.as_mut()?.next()?;
        if self.end_frame.is_some() {
            self.sample_cursor = self.sample_cursor.saturating_add(1);
        }
        Some(sample)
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
        let Some((rate, channels)) = self.inner.as_ref().map(|d| {
            (
                f64::from(d.sample_rate().get()),
                u64::from(d.channels().get()),
            )
        }) else {
            return Ok(());
        };
        let frames = (pos.as_secs_f64() * rate).round() as u64;
        let (base, len) = match (self.end_frame, self.loop_frames()) {
            (Some(end), _) if end > self.start_frame => {
                (self.start_frame, Some(end - self.start_frame))
            }
            (_, total) => (0, total),
        };
        let rel = match len {
            Some(total) if total > 0 => frames % total,
            _ => frames,
        };
        let target = base.saturating_add(rel);
        if !self.inner.as_mut().is_some_and(|d| d.seek_to_frame(target)) {
            return Err(SeekError::NotSupported {
                underlying_source: "looping audio",
            });
        }
        self.sample_cursor = rel.saturating_mul(channels);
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
        let mut inner = AudioDecoder::try_new(&self.source);
        let total = inner.as_ref().and_then(|d| d.total_frames());
        let (start_frame, end_frame) = match (self.range_frac, total) {
            (Some((start_f, end_f)), Some(total)) if total > 0 => {
                let s = ((total as f64) * start_f).round() as u64;
                let e = ((total as f64) * end_f).round().clamp(0.0, total as f64) as u64;
                if s < e {
                    if s > 0 {
                        let _ = inner.as_mut().is_some_and(|d| d.seek_to_frame(s));
                    }
                    (s, Some(e))
                } else {
                    (0, None)
                }
            }
            _ => (0, None),
        };
        LoopingDecoder {
            source: self.source.clone(),
            inner,
            loop_frames: total,
            start_frame,
            end_frame,
            sample_cursor: 0,
        }
    }
}

/// Registers [`LoopingAudio`] as a playable asset with its loader.
pub(crate) fn register(app: &mut App) {
    app.add_audio_source::<LoopingAudio>()
        .init_asset_loader::<LoopingAudioLoader>();
}
