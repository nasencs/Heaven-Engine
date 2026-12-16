//! The audio stream interface every decoder and engine source implements: interleaved `f32`
//! samples with a channel count, a sample rate and optional seeking.

use std::num::{NonZeroU16, NonZeroU32};
use std::time::Duration;

/// One audio sample, nominally in `-1.0..=1.0`.
pub type Sample = f32;
/// Interleaved channels per frame.
pub type ChannelCount = NonZeroU16;
/// Frames per second.
pub type SampleRate = NonZeroU32;

/// Why a [`Source::try_seek`] failed.
#[derive(Debug, Clone, thiserror::Error)]
pub enum SeekError {
    #[error("seeking is not supported by {underlying_source}")]
    NotSupported { underlying_source: &'static str },
}

/// A stream of interleaved samples. `next()` returning `None` ends the stream.
pub trait Source: Iterator<Item = Sample> {
    /// Samples until the channel count or rate may change; `None` = never (all engine
    /// sources keep one format for their whole length).
    fn current_span_len(&self) -> Option<usize>;
    fn channels(&self) -> ChannelCount;
    fn sample_rate(&self) -> SampleRate;
    /// Length of the whole stream, when known.
    fn total_duration(&self) -> Option<Duration>;
    /// Moves to `pos` (from the start of the stream); the next sample is that frame's first.
    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError>;
}

impl<S: Source + ?Sized> Source for Box<S> {
    fn current_span_len(&self) -> Option<usize> {
        (**self).current_span_len()
    }

    fn channels(&self) -> ChannelCount {
        (**self).channels()
    }

    fn sample_rate(&self) -> SampleRate {
        (**self).sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        (**self).total_duration()
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        (**self).try_seek(pos)
    }
}

/// Plays `inner` forever by seeking it back to the start at its end. Ends instead if the
/// source cannot seek or has nothing to play.
pub struct Repeat<S> {
    inner: S,
}

impl<S: Source> Repeat<S> {
    pub fn new(inner: S) -> Self {
        Self { inner }
    }
}

impl<S: Source> Iterator for Repeat<S> {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        if let Some(sample) = self.inner.next() {
            return Some(sample);
        }
        self.inner.try_seek(Duration::ZERO).ok()?;
        // Empty right after the restart: end rather than spin.
        self.inner.next()
    }
}

impl<S: Source> Source for Repeat<S> {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        self.inner.channels()
    }

    fn sample_rate(&self) -> SampleRate {
        self.inner.sample_rate()
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        self.inner.try_seek(pos)
    }
}
