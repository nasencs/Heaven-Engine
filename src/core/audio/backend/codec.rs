//! Encoded audio assets and the decoders behind them.
//!
//! [`AudioSource`] keeps the encoded file; [`AudioDecoder`] picks a decoder by content: Ogg
//! Opus through opus-pure, everything else (Ogg Vorbis, WAV, MP3, FLAC) through miniaudio. Every
//! decoder seeks natively. Files no decoder recognises play as silence instead of panicking.

use std::io::Cursor;
use std::ops::Range;
use std::sync::Arc;
use std::time::Duration;

use bevy::asset::io::Reader;
use bevy::asset::{Asset, AssetLoader, LoadContext};
use bevy::prelude::TypePath;
use opus_pure::{MAX_PACKET_SAMPLES, OggOpusReader, OggPacket, OpusDecoder, Trim};

use super::miniaudio::MiniaudioDecoder;
use super::source::{ChannelCount, Sample, SampleRate, SeekError, Source};

/// An encoded audio file held in memory.
#[derive(Asset, Debug, Clone, TypePath)]
pub struct AudioSource {
    pub bytes: Arc<[u8]>,
}

impl AsRef<[u8]> for AudioSource {
    fn as_ref(&self) -> &[u8] {
        &self.bytes
    }
}

/// File extensions [`AudioLoader`] (and the looping music loader) accept.
pub const AUDIO_EXTENSIONS: &[&str] = &["ogg", "oga", "opus", "wav", "mp3", "flac"];

#[derive(Default, TypePath)]
pub struct AudioLoader;

impl AssetLoader for AudioLoader {
    type Asset = AudioSource;
    type Settings = ();
    type Error = std::io::Error;

    async fn load(
        &self,
        reader: &mut dyn Reader,
        _settings: &Self::Settings,
        _load_context: &mut LoadContext<'_>,
    ) -> Result<AudioSource, Self::Error> {
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).await?;
        Ok(AudioSource {
            bytes: bytes.into(),
        })
    }

    fn extensions(&self) -> &[&str] {
        AUDIO_EXTENSIONS
    }
}

/// An asset that can be played: it builds a fresh decoder for every playback.
pub trait Decodable: Send + Sync + 'static {
    type Decoder: Source + Send + 'static;

    fn decoder(&self) -> Self::Decoder;
}

/// Container/codec of an encoded file, from its first bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioFormat {
    OggVorbis,
    OggOpus,
    /// Anything else: miniaudio decides (WAV, MP3, FLAC) or rejects it.
    Other,
}

/// Sniffs the codec: Ogg streams name it in their first packet (`\x01vorbis` / `OpusHead`).
pub fn detect_format(bytes: &[u8]) -> AudioFormat {
    if !bytes.starts_with(b"OggS") {
        return AudioFormat::Other;
    }
    // The identification packet sits on the first page, right after its segment table.
    let head = bytes.get(..bytes.len().min(512)).unwrap_or(bytes);
    if head.windows(8).any(|w| w == b"OpusHead") {
        AudioFormat::OggOpus
    } else {
        AudioFormat::OggVorbis
    }
}

/// Decoder for one playback of an [`AudioSource`].
pub struct AudioDecoder {
    kind: DecoderKind,
    format: AudioFormat,
}

enum DecoderKind {
    Opus(Box<OpusStream>),
    Miniaudio(Box<MiniaudioDecoder>),
    /// Undecodable data: ends at once.
    Silent,
}

const SILENT_RATE: SampleRate = match SampleRate::new(44_100) {
    Some(rate) => rate,
    None => SampleRate::MIN,
};

/// Calls `$body` with the active decoder bound to `$d`, or evaluates `$silent`.
macro_rules! dispatch {
    ($self:expr, $d:ident => $body:expr, $silent:expr) => {
        match $self {
            DecoderKind::Opus($d) => $body,
            DecoderKind::Miniaudio($d) => $body,
            DecoderKind::Silent => $silent,
        }
    };
}

impl AudioDecoder {
    /// Decoder for `source`, or `None` when no decoder recognises the data.
    pub fn try_new(source: &AudioSource) -> Option<Self> {
        let format = detect_format(&source.bytes);
        let kind = match format {
            AudioFormat::OggOpus => {
                OpusStream::open(source.clone()).map(|d| DecoderKind::Opus(Box::new(d)))
            }
            AudioFormat::OggVorbis | AudioFormat::Other => {
                MiniaudioDecoder::open(Arc::clone(&source.bytes))
                    .map(|d| DecoderKind::Miniaudio(Box::new(d)))
            }
        };
        kind.map(|kind| Self { kind, format })
    }

    /// Like [`try_new`](Self::try_new), but undecodable data plays as silence (with a warning).
    pub fn new(source: &AudioSource) -> Self {
        Self::try_new(source).unwrap_or_else(|| {
            bevy::log::warn!(
                "audio: cannot decode a {} byte file ({:?})",
                source.bytes.len(),
                detect_format(&source.bytes)
            );
            Self {
                kind: DecoderKind::Silent,
                format: detect_format(&source.bytes),
            }
        })
    }

    /// Positions the decoder at source frame `frame`; `false` if the decoder refused (the
    /// position is then unchanged).
    pub fn seek_to_frame(&mut self, frame: u64) -> bool {
        match &mut self.kind {
            DecoderKind::Opus(d) => {
                d.seek_to_frame(frame);
                true
            }
            DecoderKind::Miniaudio(d) => d.seek_to_frame(frame),
            DecoderKind::Silent => true,
        }
    }

    /// Length in frames, when the file reports it.
    pub fn total_frames(&self) -> Option<u64> {
        match &self.kind {
            DecoderKind::Miniaudio(d) => d.total_frames(),
            DecoderKind::Opus(d) => d.total_frames(),
            DecoderKind::Silent => Some(0),
        }
    }

    /// The codec in use; `None` for undecodable data.
    pub fn format(&self) -> Option<AudioFormat> {
        (!matches!(self.kind, DecoderKind::Silent)).then_some(self.format)
    }
}

impl Iterator for AudioDecoder {
    type Item = Sample;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        dispatch!(&mut self.kind, d => d.next(), None)
    }
}

impl Source for AudioDecoder {
    fn current_span_len(&self) -> Option<usize> {
        dispatch!(&self.kind, d => d.current_span_len(), Some(0))
    }

    fn channels(&self) -> ChannelCount {
        dispatch!(&self.kind, d => d.channels(), ChannelCount::MIN)
    }

    fn sample_rate(&self) -> SampleRate {
        dispatch!(&self.kind, d => d.sample_rate(), SILENT_RATE)
    }

    fn total_duration(&self) -> Option<Duration> {
        dispatch!(&self.kind, d => d.total_duration(), Some(Duration::ZERO))
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        dispatch!(&mut self.kind, d => d.try_seek(pos), Ok(()))
    }
}

impl Decodable for AudioSource {
    type Decoder = AudioDecoder;

    fn decoder(&self) -> Self::Decoder {
        AudioDecoder::new(self)
    }
}

/// Opus always decodes at 48 kHz (every rate it supports divides it; 48 kHz is lossless).
pub const OPUS_RATE: u32 = 48_000;

const OPUS_SAMPLE_RATE: SampleRate = match SampleRate::new(OPUS_RATE) {
    Some(rate) => rate,
    None => SampleRate::MIN,
};

/// An Ogg Opus file decoded packet by packet by opus-pure, with the header's pre-skip and
/// end trim applied. Mono and stereo streams (channel mapping family 0).
pub struct OpusStream {
    reader: OggOpusReader<Cursor<AudioSource>>,
    decoder: OpusDecoder,
    trim: Trim,
    channels: ChannelCount,
    packet: OggPacket,
    block: Vec<f32>,
    /// Decoded audio of `block` not handed out yet.
    pending: Range<usize>,
    /// Interleaved samples handed out since the start (for seeks).
    emitted_samples: u64,
    eof: bool,
    /// Frames of audio (48 kHz), from the last page's granule position.
    total_frames: Option<u64>,
}

/// Granule position of the last Ogg page in `bytes` (the stream's end, in 48 kHz samples for
/// Opus), or `None` if no page header with one is found.
fn last_ogg_granule(bytes: &[u8]) -> Option<u64> {
    let start = bytes.windows(4).rposition(|w| w == b"OggS")?;
    let granule = bytes.get(start + 6..start + 14)?;
    let granule = i64::from_le_bytes(granule.try_into().ok()?);
    u64::try_from(granule).ok()
}

impl OpusStream {
    pub fn open(source: AudioSource) -> Option<Self> {
        let total_frames = last_ogg_granule(&source.bytes);
        let reader = OggOpusReader::new(Cursor::new(source)).ok()?;
        let head = reader.head().clone();
        let channels = usize::from(head.channel_count);
        let decoder = head.decoder(OPUS_RATE as i32).ok()?;
        let trim = Trim::new(&head, OPUS_RATE as i32, channels).ok()?;
        let total_frames = total_frames.map(|g| g.saturating_sub(u64::from(head.pre_skip)));
        Some(Self {
            reader,
            decoder,
            trim,
            channels: u16::try_from(channels).ok().and_then(ChannelCount::new)?,
            packet: OggPacket::default(),
            block: vec![0.0; MAX_PACKET_SAMPLES * channels],
            pending: 0..0,
            emitted_samples: 0,
            eof: false,
            total_frames,
        })
    }

    /// Length in 48 kHz frames, from the stream's final granule position.
    pub fn total_frames(&self) -> Option<u64> {
        self.total_frames
    }

    /// Decodes the next packet into `block`; `false` at the end of the stream or on a bad
    /// packet (the stream then ends).
    fn decode_next_packet(&mut self) -> bool {
        loop {
            match self.reader.read_packet_into(&mut self.packet) {
                Ok(true) => {}
                Ok(false) | Err(_) => return false,
            }
            let Ok(frames) =
                self.decoder
                    .decode(&self.packet.data, MAX_PACKET_SAMPLES, &mut self.block)
            else {
                return false;
            };
            let ch = usize::from(self.channels.get());
            let kept = self.trim.keep_range(&self.packet, frames * ch);
            if !kept.is_empty() {
                self.pending = kept;
                return true;
            }
        }
    }

    /// Restarts from the first audio page and decodes forward to `frame` (48 kHz frames).
    pub fn seek_to_frame(&mut self, frame: u64) {
        let frame = self.total_frames.map_or(frame, |t| frame.min(t));
        let ch = u64::from(self.channels.get());
        let target = frame.saturating_mul(ch);
        if target < self.emitted_samples || self.eof {
            let rewound = self.reader.rewind().is_ok() && self.decoder.reset_state().is_ok();
            let trim = Trim::new(
                self.reader.head(),
                OPUS_RATE as i32,
                usize::from(self.channels.get()),
            );
            match (rewound, trim) {
                (true, Ok(trim)) => self.trim = trim,
                _ => {
                    self.eof = true;
                    return;
                }
            }
            self.pending = 0..0;
            self.emitted_samples = 0;
            self.eof = false;
        }
        while self.emitted_samples < target {
            if self.pending.is_empty() && !self.decode_next_packet() {
                self.eof = true;
                return;
            }
            let skip = (target - self.emitted_samples).min(self.pending.len() as u64);
            self.pending.start += skip as usize;
            self.emitted_samples += skip;
        }
    }
}

impl Iterator for OpusStream {
    type Item = Sample;

    fn next(&mut self) -> Option<Self::Item> {
        if self.pending.is_empty() && (self.eof || !self.decode_next_packet()) {
            self.eof = true;
            return None;
        }
        let sample = self.block.get(self.pending.start).copied();
        self.pending.start += 1;
        self.emitted_samples += 1;
        sample
    }
}

impl Source for OpusStream {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        self.channels
    }

    fn sample_rate(&self) -> SampleRate {
        OPUS_SAMPLE_RATE
    }

    fn total_duration(&self) -> Option<Duration> {
        self.total_frames
            .map(|f| Duration::from_secs_f64(f as f64 / f64::from(OPUS_RATE)))
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        let frame = (pos.as_secs_f64() * f64::from(OPUS_RATE)).round() as u64;
        self.seek_to_frame(frame);
        Ok(())
    }
}
