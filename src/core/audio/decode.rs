//! [`StemSource`] over a compressed song stem kept in memory, decoded incrementally with the
//! engine's [`AudioSource`] decoder (`core::audio::backend`).
//!
//! Every codec seeks natively (miniaudio for Ogg Vorbis/WAV/MP3/FLAC, opus-pure for Opus), so a
//! far seek jumps straight to the target; short forward seeks decode and discard instead. If a
//! decoder refuses a seek, it is reopened and decoded forward from the start.

use std::sync::Arc;

use crate::core::audio::backend::{AudioDecoder, AudioSource, ChannelCount, SampleRate, Source};

use super::mixer::f32_to_i16;
use super::stream::StemSource;

/// Forward distance (in seconds) up to which a seek just decodes and discards frames.
const SKIP_FORWARD_SECONDS: u64 = 2;

/// Incrementally decoded compressed stem.
pub(crate) struct CompressedStemSource {
    bytes: Arc<[u8]>,
    decoder: AudioDecoder,
    channels: ChannelCount,
    sample_rate: SampleRate,
    /// Source frame the next `read` returns.
    pos: u64,
    eof: bool,
    /// Seeks served by the decoder's own seek (tests check the native path is used).
    #[cfg(test)]
    pub(crate) native_seeks: usize,
}

impl CompressedStemSource {
    /// Opens a stem from its compressed bytes. Returns `None` for empty or undecodable data.
    pub(crate) fn open(bytes: Arc<[u8]>) -> Option<Self> {
        if bytes.is_empty() {
            return None;
        }
        let decoder = AudioDecoder::try_new(&AudioSource {
            bytes: Arc::clone(&bytes),
        })?;
        let channels = decoder.channels();
        let sample_rate = decoder.sample_rate();
        Some(Self {
            bytes,
            decoder,
            channels,
            sample_rate,
            pos: 0,
            eof: false,
            #[cfg(test)]
            native_seeks: 0,
        })
    }

    fn restart(&mut self) {
        self.decoder = AudioDecoder::new(&AudioSource {
            bytes: Arc::clone(&self.bytes),
        });
        self.pos = 0;
        self.eof = false;
    }

    /// Decodes and discards frames until `pos == target` or the stream ends.
    fn skip_to(&mut self, target: u64) {
        let ch = usize::from(self.channels.get());
        while self.pos < target && !self.eof {
            for _ in 0..ch {
                if self.decoder.next().is_none() {
                    self.eof = true;
                    return;
                }
            }
            self.pos += 1;
        }
    }
}

impl StemSource for CompressedStemSource {
    fn channels(&self) -> ChannelCount {
        self.channels
    }

    fn sample_rate(&self) -> SampleRate {
        self.sample_rate
    }

    fn compressed_bytes(&self) -> usize {
        self.bytes.len()
    }

    fn seek(&mut self, frame: u64) -> u64 {
        let frame = self.decoder.total_frames().map_or(frame, |t| frame.min(t));
        if frame == self.pos && !self.eof {
            return self.pos;
        }
        let skip_limit = u64::from(self.sample_rate.get()) * SKIP_FORWARD_SECONDS;
        let near_ahead = frame > self.pos && frame - self.pos <= skip_limit && !self.eof;
        if !near_ahead {
            if self.decoder.seek_to_frame(frame) {
                self.pos = frame;
                self.eof = false;
                #[cfg(test)]
                {
                    self.native_seeks += 1;
                }
                return self.pos;
            }
            if frame < self.pos || self.eof {
                self.restart();
            }
        }
        self.skip_to(frame);
        self.pos
    }

    fn read(&mut self, out: &mut Vec<i16>, max_frames: usize) -> usize {
        let ch = usize::from(self.channels.get());
        let mut frames = 0;
        while frames < max_frames && !self.eof {
            let frame_start = out.len();
            for _ in 0..ch {
                match self.decoder.next() {
                    Some(s) => out.push(f32_to_i16(s)),
                    None => {
                        // Drop a trailing partial frame, like the former full decode did.
                        out.truncate(frame_start);
                        self.eof = true;
                        break;
                    }
                }
            }
            if !self.eof {
                frames += 1;
            }
        }
        self.pos += frames as u64;
        frames
    }
}
