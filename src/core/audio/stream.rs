//! Streaming song-stem decoding: a decode worker fills per-stem ring buffers a short distance
//! ahead of the playback cursor, and [`super::mixer::SyncedMixSource`] mixes from those rings.
//!
//! Decoding is separated from mixing by [`StemSource`]: the worker only needs interleaved `i16`
//! frames from a seekable source, so tests can feed synthetic PCM.
//!
//! Frame units: "source frames" are frames at a stem's own rate/channel layout; "stem frames"
//! are frames after normalisation to the mix format, counted from the stem's first frame; "mix
//! frames" are stem frames shifted by the stem's `offset_frames`.

use std::fmt;
use std::sync::atomic::{AtomicBool, AtomicI16, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, Weak};
use std::thread::Thread;
use std::time::Duration;

use crate::core::audio::backend::{ChannelCount, SampleRate};

use super::mixer::{MixTrackControl, converted_channel_sample, f32_to_i16};
use super::sound::TrackRole;

/// Marker for "not known yet" in frame counters.
pub(crate) const UNKNOWN_FRAMES: u64 = u64::MAX;

/// Seconds of normalised audio each stem ring holds ahead of the playback cursor.
pub(crate) const RING_SECONDS: u32 = 2;

/// Maximum stem frames decoded for one stem before the worker moves to the next stem, so all
/// stems advance in lockstep.
const FILL_CHUNK_FRAMES: u64 = 2048;

/// Source frames read per decoder call by the normaliser.
const SOURCE_CHUNK_FRAMES: usize = 1024;

/// Idle wait of the worker when every ring is full; seeks wake it early.
const WORKER_IDLE: Duration = Duration::from_millis(5);

/// A seekable producer of interleaved `i16` PCM frames for one stem.
pub(crate) trait StemSource: Send {
    fn channels(&self) -> ChannelCount;
    fn sample_rate(&self) -> SampleRate;
    /// Compressed bytes held in memory by this source (0 for synthetic PCM sources).
    fn compressed_bytes(&self) -> usize {
        0
    }
    /// Positions the source so the next [`StemSource::read`] starts exactly at source frame
    /// `frame`. Returns the position reached, which is smaller than `frame` only when the stream
    /// ends before `frame` (it is then the total frame count).
    fn seek(&mut self, frame: u64) -> u64;
    /// Appends up to `max_frames` whole interleaved frames to `out` and returns how many frames
    /// were appended. Returns 0 only at the end of the stream.
    fn read(&mut self, out: &mut Vec<i16>, max_frames: usize) -> usize;
}

/// In-memory [`StemSource`] over already decoded PCM (tests and synthetic input).
#[cfg(test)]
pub(crate) struct PcmStemSource {
    samples: Arc<[i16]>,
    channels: ChannelCount,
    sample_rate: SampleRate,
    pos: u64,
}

#[cfg(test)]
impl PcmStemSource {
    pub(crate) fn new(
        samples: Arc<[i16]>,
        channels: ChannelCount,
        sample_rate: SampleRate,
    ) -> Self {
        Self {
            samples,
            channels,
            sample_rate,
            pos: 0,
        }
    }

    fn total_frames(&self) -> u64 {
        (self.samples.len() / usize::from(self.channels.get())) as u64
    }
}

#[cfg(test)]
impl StemSource for PcmStemSource {
    fn channels(&self) -> ChannelCount {
        self.channels
    }

    fn sample_rate(&self) -> SampleRate {
        self.sample_rate
    }

    fn seek(&mut self, frame: u64) -> u64 {
        self.pos = frame.min(self.total_frames());
        self.pos
    }

    fn read(&mut self, out: &mut Vec<i16>, max_frames: usize) -> usize {
        let ch = usize::from(self.channels.get());
        let frames = (self.total_frames().saturating_sub(self.pos) as usize).min(max_frames);
        let start = self.pos as usize * ch;
        if let Some(slice) = self.samples.get(start..start + frames * ch) {
            out.extend_from_slice(slice);
            self.pos += frames as u64;
            frames
        } else {
            0
        }
    }
}

/// Single-producer/single-consumer ring of normalised stem frames.
///
/// The decode worker is the only writer of `epoch`, `start`, `write` and `total`; the mixer
/// only reads them. Frame `f` lives in slot `f % capacity`. The worker never writes frame `f`
/// before the mixer has consumed frame `f - capacity` (see [`StreamControl::play_frame`]).
pub(crate) struct StemRing {
    samples: Box<[AtomicI16]>,
    channels: usize,
    capacity_frames: u64,
    /// Seek epoch the current contents belong to.
    epoch: AtomicU64,
    /// First valid stem frame of the current epoch.
    start: AtomicU64,
    /// One past the last written stem frame of the current epoch.
    write: AtomicU64,
    /// Total stem frames once the end of the stream was reached; persists across seeks.
    total: AtomicU64,
}

impl fmt::Debug for StemRing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StemRing")
            .field("channels", &self.channels)
            .field("capacity_frames", &self.capacity_frames)
            .field("epoch", &self.epoch.load(Ordering::Relaxed))
            .field("start", &self.start.load(Ordering::Relaxed))
            .field("write", &self.write.load(Ordering::Relaxed))
            .field("total", &self.total.load(Ordering::Relaxed))
            .finish()
    }
}

impl StemRing {
    pub(crate) fn new(channels: usize, capacity_frames: u64) -> Self {
        let capacity_frames = capacity_frames.max(1);
        let len = (capacity_frames as usize).saturating_mul(channels.max(1));
        Self {
            samples: (0..len).map(|_| AtomicI16::new(0)).collect(),
            channels: channels.max(1),
            capacity_frames,
            epoch: AtomicU64::new(0),
            start: AtomicU64::new(0),
            write: AtomicU64::new(0),
            total: AtomicU64::new(UNKNOWN_FRAMES),
        }
    }

    /// Bytes of PCM storage held by this ring.
    pub(crate) fn pcm_bytes(&self) -> usize {
        self.samples.len() * std::mem::size_of::<i16>()
    }

    #[inline]
    pub(crate) fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }

    #[inline]
    pub(crate) fn start(&self) -> u64 {
        self.start.load(Ordering::Relaxed)
    }

    #[inline]
    pub(crate) fn written(&self) -> u64 {
        self.write.load(Ordering::Acquire)
    }

    #[inline]
    pub(crate) fn total(&self) -> u64 {
        self.total.load(Ordering::Acquire)
    }

    /// Reads one sample of a frame the caller has checked is in `[start, written())`.
    #[inline]
    pub(crate) fn sample(&self, frame: u64, channel: usize) -> i16 {
        let slot = (frame % self.capacity_frames) as usize * self.channels + channel;
        self.samples
            .get(slot)
            .map_or(0, |s| s.load(Ordering::Relaxed))
    }

    /// Prepares the ring for a new seek epoch without publishing `epoch` yet. Callers must only
    /// call this after the mixer moved past the previous epoch, then publish via
    /// [`Self::publish_epoch`].
    fn prepare_reset(&self, start: u64) {
        self.start.store(start, Ordering::Relaxed);
        self.write.store(start, Ordering::Relaxed);
    }

    /// Publishes `epoch` after the reset (and any initial chunk) is ready for the mixer.
    fn publish_epoch(&self, epoch: u64) {
        self.epoch.store(epoch, Ordering::Release);
    }

    /// Appends whole frames after the current write position.
    fn push(&self, frames: &[i16]) {
        let mut w = self.write.load(Ordering::Relaxed);
        for frame in frames.chunks_exact(self.channels) {
            let base = (w % self.capacity_frames) as usize * self.channels;
            for (c, &s) in frame.iter().enumerate() {
                if let Some(slot) = self.samples.get(base + c) {
                    slot.store(s, Ordering::Relaxed);
                }
            }
            w += 1;
        }
        self.write.store(w, Ordering::Release);
    }

    fn set_total(&self, total: u64) {
        self.total.store(total, Ordering::Release);
    }
}

/// Shared playback/seek state between one mix source (audio thread) and its decode worker.
#[derive(Debug)]
pub(crate) struct StreamControl {
    /// Incremented by the mixer for every seek; the worker refills all rings for it.
    epoch: AtomicU64,
    /// Mix frame the latest seek targets.
    seek_frame: AtomicU64,
    /// Next mix frame the mixer will read; frames before it are consumed.
    play_frame: AtomicU64,
    /// Frames of silence output because a stem's data was late (not counting seek refills).
    underrun_frames: AtomicU64,
    underrun_logged: AtomicBool,
    worker_alive: AtomicBool,
    worker_thread: OnceLock<Thread>,
}

impl Default for StreamControl {
    fn default() -> Self {
        Self {
            epoch: AtomicU64::new(0),
            seek_frame: AtomicU64::new(0),
            play_frame: AtomicU64::new(0),
            underrun_frames: AtomicU64::new(0),
            underrun_logged: AtomicBool::new(false),
            worker_alive: AtomicBool::new(true),
            worker_thread: OnceLock::new(),
        }
    }
}

impl Drop for StreamControl {
    fn drop(&mut self) {
        if let Some(thread) = self.worker_thread.get() {
            thread.unpark();
        }
    }
}

impl StreamControl {
    /// Called by the mixer: discard ring contents and continue from `mix_frame`.
    /// Returns the new epoch. Never blocks (wakes the worker with `unpark`).
    pub(crate) fn request_seek(&self, mix_frame: u64) -> u64 {
        self.seek_frame.store(mix_frame, Ordering::Relaxed);
        self.play_frame.store(mix_frame, Ordering::Release);
        let epoch = self.epoch.fetch_add(1, Ordering::AcqRel) + 1;
        if let Some(thread) = self.worker_thread.get() {
            thread.unpark();
        }
        epoch
    }

    /// Called by a new mix source: returns the epoch to read, seeking to 0 if the stream was
    /// already moved away from the start.
    pub(crate) fn attach_at_start(&self) -> u64 {
        if self.play_frame.load(Ordering::Acquire) != 0
            || self.seek_frame.load(Ordering::Relaxed) != 0
        {
            self.request_seek(0)
        } else {
            self.epoch.load(Ordering::Acquire)
        }
    }

    #[inline]
    pub(crate) fn set_play_frame(&self, mix_frame: u64) {
        self.play_frame.store(mix_frame, Ordering::Release);
    }

    #[inline]
    pub(crate) fn note_underrun(&self) {
        self.underrun_frames.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn underrun_frames(&self) -> u64 {
        self.underrun_frames.load(Ordering::Relaxed)
    }

    #[inline]
    pub(crate) fn worker_alive(&self) -> bool {
        self.worker_alive.load(Ordering::Acquire)
    }

    /// Latest (epoch, seek target) pair, read consistently.
    fn current_seek(&self) -> (u64, u64) {
        loop {
            let epoch = self.epoch.load(Ordering::Acquire);
            let frame = self.seek_frame.load(Ordering::Relaxed);
            if self.epoch.load(Ordering::Acquire) == epoch {
                return (epoch, frame);
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NormalizeMode {
    Identity,
    Channels,
    Linear,
}

/// Streaming equivalent of the former whole-buffer `normalize_pcm`: converts a stem to the mix
/// channel count and sample rate chunk by chunk, keeping interpolation state across chunks and
/// producing exactly the same samples as the whole-buffer conversion.
pub(crate) struct StemNormalizer {
    mode: NormalizeMode,
    src_ch: usize,
    dst_ch: usize,
    src_rate: u32,
    dst_rate: u32,
    /// Buffered source frames, starting at source frame `buf_base`.
    buf: Vec<i16>,
    buf_base: u64,
    /// Total source frames once the end of the source was reached (persists across seeks).
    src_total: Option<u64>,
    /// The source returned end-of-stream since the last seek.
    exhausted: bool,
    /// Next stem (output) frame to produce.
    next_dst: u64,
}

impl StemNormalizer {
    pub(crate) fn new(
        src_channels: ChannelCount,
        src_rate: SampleRate,
        dst_channels: ChannelCount,
        dst_rate: SampleRate,
    ) -> Self {
        let mode = if src_rate != dst_rate {
            NormalizeMode::Linear
        } else if src_channels != dst_channels {
            NormalizeMode::Channels
        } else {
            NormalizeMode::Identity
        };
        Self {
            mode,
            src_ch: usize::from(src_channels.get()),
            dst_ch: usize::from(dst_channels.get()),
            src_rate: src_rate.get(),
            dst_rate: dst_rate.get(),
            buf: Vec::new(),
            buf_base: 0,
            src_total: None,
            exhausted: false,
            next_dst: 0,
        }
    }

    /// Total output frames, known once the source end was reached.
    pub(crate) fn total_frames(&self) -> Option<u64> {
        let n = self.src_total?;
        Some(match self.mode {
            NormalizeMode::Identity | NormalizeMode::Channels => n,
            NormalizeMode::Linear if n == 0 => 0,
            NormalizeMode::Linear => ((n as f64 * f64::from(self.dst_rate))
                / f64::from(self.src_rate))
            .round()
            .max(1.0) as u64,
        })
    }

    /// True once every output frame was produced.
    pub(crate) fn finished(&self) -> bool {
        self.total_frames().is_some_and(|t| self.next_dst >= t)
    }

    fn buf_end(&self) -> u64 {
        self.buf_base + (self.buf.len() / self.src_ch) as u64
    }

    /// Continues output at stem frame `dst_frame`.
    pub(crate) fn seek(&mut self, dst_frame: u64, source: &mut dyn StemSource) {
        self.buf.clear();
        self.next_dst = dst_frame;
        self.exhausted = false;
        if self.finished() {
            self.exhausted = true;
            return;
        }
        let want = match self.mode {
            NormalizeMode::Identity | NormalizeMode::Channels => dst_frame,
            NormalizeMode::Linear => {
                let src_pos =
                    (dst_frame as f64 * f64::from(self.src_rate)) / f64::from(self.dst_rate);
                // Keep enough frames before the interpolation point that the end-of-stream
                // clamp (which reads the last source frame) always finds its frame buffered.
                let margin =
                    (f64::from(self.src_rate) / f64::from(self.dst_rate)).ceil() as u64 + 2;
                (src_pos.floor() as u64).saturating_sub(margin)
            }
        };
        let reached = source.seek(want);
        self.buf_base = reached;
        if reached < want {
            self.src_total = Some(reached);
            self.exhausted = true;
        }
    }

    /// Reads up to one chunk of source frames into the buffer; returns false at end of stream.
    fn fill_source(&mut self, source: &mut dyn StemSource) -> bool {
        if self.exhausted {
            return false;
        }
        let got = source.read(&mut self.buf, SOURCE_CHUNK_FRAMES);
        if got == 0 {
            self.exhausted = true;
            self.src_total = Some(self.buf_end());
            return false;
        }
        true
    }

    /// Appends up to `max_frames` normalised frames to `out`; returns the count appended.
    pub(crate) fn produce(
        &mut self,
        out: &mut Vec<i16>,
        max_frames: u64,
        source: &mut dyn StemSource,
    ) -> u64 {
        match self.mode {
            NormalizeMode::Identity => self.produce_identity(out, max_frames, source),
            NormalizeMode::Channels => self.produce_channels(out, max_frames, source),
            NormalizeMode::Linear => self.produce_linear(out, max_frames, source),
        }
    }

    fn produce_identity(
        &mut self,
        out: &mut Vec<i16>,
        max_frames: u64,
        source: &mut dyn StemSource,
    ) -> u64 {
        let mut produced = 0;
        while produced < max_frames && !self.exhausted {
            let want = (max_frames - produced).min(SOURCE_CHUNK_FRAMES as u64) as usize;
            let got = source.read(out, want) as u64;
            if got == 0 {
                self.exhausted = true;
                self.src_total = Some(self.next_dst);
                break;
            }
            produced += got;
            self.next_dst += got;
        }
        self.buf_base = self.next_dst;
        produced
    }

    fn produce_channels(
        &mut self,
        out: &mut Vec<i16>,
        max_frames: u64,
        source: &mut dyn StemSource,
    ) -> u64 {
        let mut produced = 0;
        while produced < max_frames && !self.exhausted {
            self.buf.clear();
            self.buf_base = self.next_dst;
            let want = (max_frames - produced).min(SOURCE_CHUNK_FRAMES as u64) as usize;
            let got = source.read(&mut self.buf, want);
            if got == 0 {
                self.exhausted = true;
                self.src_total = Some(self.next_dst);
                break;
            }
            for frame in self.buf.chunks_exact(self.src_ch) {
                for c in 0..self.dst_ch {
                    out.push(f32_to_i16(converted_channel_sample(
                        frame,
                        self.src_ch,
                        self.dst_ch,
                        c,
                    )));
                }
            }
            produced += got as u64;
            self.next_dst += got as u64;
        }
        self.buf.clear();
        self.buf_base = self.next_dst;
        produced
    }

    fn produce_linear(
        &mut self,
        out: &mut Vec<i16>,
        max_frames: u64,
        source: &mut dyn StemSource,
    ) -> u64 {
        let src_rate = f64::from(self.src_rate);
        let dst_rate = f64::from(self.dst_rate);
        let mut produced = 0;
        while produced < max_frames {
            if let Some(total) = self.total_frames()
                && self.next_dst >= total
            {
                break;
            }
            // Same expression as the whole-buffer resampler: multiply before dividing.
            let src_pos = (self.next_dst as f64 * src_rate) / dst_rate;
            let i0_raw = src_pos.floor() as u64;
            if !self.exhausted && i0_raw + 1 >= self.buf_end() {
                // Needs more input (or discovers the end of the stream, then clamps below).
                self.fill_source(source);
                continue;
            }
            let (i0, i1) = match self.src_total {
                Some(n) => {
                    let last = n.saturating_sub(1);
                    let i0 = i0_raw.min(last);
                    (i0, (i0 + 1).min(last))
                }
                None => (i0_raw, i0_raw + 1),
            };
            let frac = (src_pos - i0 as f64).clamp(0.0, 1.0) as f32;
            let f0 = self.buffered_frame(i0);
            let f1 = self.buffered_frame(i1);
            match (f0, f1) {
                (Some(f0), Some(f1)) => {
                    for c in 0..self.dst_ch {
                        let s0 = converted_channel_sample(f0, self.src_ch, self.dst_ch, c);
                        let s1 = converted_channel_sample(f1, self.src_ch, self.dst_ch, c);
                        out.push(f32_to_i16(s0 + (s1 - s0) * frac));
                    }
                }
                // Unreachable by construction (see the seek margin); emit silence rather than
                // stalling the stream.
                _ => out.extend(std::iter::repeat_n(0, self.dst_ch)),
            }
            self.next_dst += 1;
            produced += 1;
            self.compact(i0);
        }
        produced
    }

    fn buffered_frame(&self, frame: u64) -> Option<&[i16]> {
        let idx = usize::try_from(frame.checked_sub(self.buf_base)?).ok()?;
        self.buf.get(idx * self.src_ch..(idx + 1) * self.src_ch)
    }

    /// Drops buffered frames before `keep_from` once enough have accumulated.
    fn compact(&mut self, keep_from: u64) {
        let stale = keep_from.saturating_sub(self.buf_base);
        if stale >= 4 * SOURCE_CHUNK_FRAMES as u64 && keep_from < self.buf_end() {
            self.buf.drain(..stale as usize * self.src_ch);
            self.buf_base = keep_from;
        }
    }
}

/// Worker-side state of one stem.
struct WorkerStem {
    source: Box<dyn StemSource>,
    normalizer: StemNormalizer,
    ring: Arc<StemRing>,
    offset_frames: i64,
    scratch: Vec<i16>,
    done: bool,
}

impl WorkerStem {
    fn seek(&mut self, mix_frame: u64, epoch: u64) {
        let rel = i64::try_from(mix_frame)
            .unwrap_or(i64::MAX)
            .saturating_sub(self.offset_frames)
            .max(0) as u64;
        self.normalizer.seek(rel, self.source.as_mut());
        self.ring.prepare_reset(rel);
        self.done = self.publish_end();
        if !self.done {
            self.fill(mix_frame);
        }
        self.ring.publish_epoch(epoch);
    }

    fn publish_end(&self) -> bool {
        if let Some(total) = self.normalizer.total_frames() {
            self.ring.set_total(total);
        }
        self.normalizer.finished()
    }

    /// Decodes up to one chunk if the ring has room. Returns true if anything changed.
    fn fill(&mut self, play_frame: u64) -> bool {
        if self.done {
            return false;
        }
        let ring = &self.ring;
        let consumed = i64::try_from(play_frame)
            .unwrap_or(i64::MAX)
            .saturating_sub(self.offset_frames)
            .max(0) as u64;
        let limit = consumed.max(ring.start()) + ring.capacity_frames;
        let written = ring.write.load(Ordering::Relaxed);
        let room = limit.saturating_sub(written).min(FILL_CHUNK_FRAMES);
        if room == 0 {
            return false;
        }
        self.scratch.clear();
        let got = self
            .normalizer
            .produce(&mut self.scratch, room, self.source.as_mut());
        if got > 0 {
            ring.push(&self.scratch);
        }
        if got < room {
            self.done = self.publish_end();
        }
        got > 0 || self.done
    }
}

/// Decode worker for one song: keeps every stem ring filled ahead of the playback cursor.
pub(crate) struct StreamWorker {
    control: Weak<StreamControl>,
    stems: Vec<WorkerStem>,
    epoch: u64,
}

impl StreamWorker {
    /// One scheduling pass: handles a pending seek, then decodes one chunk per stem with room.
    /// Returns true if any work was done.
    pub(crate) fn pump(&mut self, control: &StreamControl) -> bool {
        let (epoch, seek_frame) = control.current_seek();
        let mut worked = false;
        if epoch != self.epoch {
            self.epoch = epoch;
            for stem in &mut self.stems {
                stem.seek(seek_frame, epoch);
            }
            worked = true;
        }
        let play_frame = control.play_frame.load(Ordering::Acquire);
        for stem in &mut self.stems {
            worked |= stem.fill(play_frame);
        }
        if control.underrun_frames() > 0 && !control.underrun_logged.swap(true, Ordering::Relaxed) {
            bevy::log::warn!(
                "song audio underrun: decoding fell behind playback; silence was output while waiting"
            );
        }
        worked
    }

    /// Fills every ring until it is full or its stem ended.
    pub(crate) fn prefill(&mut self, control: &StreamControl) {
        while self.pump(control) {}
    }

    /// Runs until the mix (every holder of the [`StreamControl`]) is dropped.
    pub(crate) fn run(mut self) {
        struct AliveGuard(Weak<StreamControl>);
        impl Drop for AliveGuard {
            fn drop(&mut self) {
                if let Some(control) = self.0.upgrade() {
                    control.worker_alive.store(false, Ordering::Release);
                }
            }
        }
        let _guard = AliveGuard(self.control.clone());
        if let Some(control) = self.control.upgrade() {
            let _ = control.worker_thread.set(std::thread::current());
        }
        loop {
            let Some(control) = self.control.upgrade() else {
                break;
            };
            let worked = self.pump(&control);
            drop(control);
            if !worked {
                std::thread::park_timeout(WORKER_IDLE);
            }
        }
    }
}

/// One stem to stream.
pub(crate) struct StemInput {
    pub role: TrackRole,
    pub base_volume: f32,
    pub initial_volume: f32,
    pub offset_ms: f64,
    pub source: Box<dyn StemSource>,
}

/// Everything needed to build a [`super::mixer::SyncedSongAudio`] plus its (not yet started)
/// decode worker.
pub(crate) struct StreamMix {
    pub controls: Vec<MixTrackControl>,
    pub channels: ChannelCount,
    pub sample_rate: SampleRate,
    pub mix_origin_ms: f64,
    pub control: Arc<StreamControl>,
    pub worker: StreamWorker,
}

/// Builds the streaming mix: picks the instrumental's format as the mix format, computes the
/// frame offsets exactly like the former full-decode path, and allocates one ring per stem.
pub(crate) fn build_stream_mix(stems: Vec<StemInput>, ring_seconds: u32) -> Option<StreamMix> {
    let first = stems.first()?;
    let (channels, sample_rate) = stems
        .iter()
        .find(|s| s.role == TrackRole::Instrumental)
        .map_or((first.source.channels(), first.source.sample_rate()), |s| {
            (s.source.channels(), s.source.sample_rate())
        });
    let mix_origin_ms = stems.iter().map(|s| s.offset_ms).fold(0.0_f64, f64::min);
    let rate_f64 = f64::from(sample_rate.get());
    let capacity = u64::from(sample_rate.get()) * u64::from(ring_seconds.max(1));
    let dst_ch = usize::from(channels.get());

    let control = Arc::new(StreamControl::default());
    let mut controls = Vec::with_capacity(stems.len());
    let mut worker_stems = Vec::with_capacity(stems.len());
    for stem in stems {
        let offset_frames = ((stem.offset_ms - mix_origin_ms) / 1000.0 * rate_f64).round() as isize;
        let compressed_bytes = stem.source.compressed_bytes();
        let ring = Arc::new(StemRing::new(dst_ch, capacity));
        controls.push(MixTrackControl::new(
            stem.role,
            stem.base_volume,
            stem.initial_volume,
            offset_frames,
            compressed_bytes,
            Arc::clone(&ring),
        ));
        let normalizer = StemNormalizer::new(
            stem.source.channels(),
            stem.source.sample_rate(),
            channels,
            sample_rate,
        );
        worker_stems.push(WorkerStem {
            source: stem.source,
            normalizer,
            ring,
            offset_frames: offset_frames as i64,
            scratch: Vec::with_capacity(FILL_CHUNK_FRAMES as usize * dst_ch),
            done: false,
        });
    }
    let worker = StreamWorker {
        control: Arc::downgrade(&control),
        stems: worker_stems,
        epoch: 0,
    };
    Some(StreamMix {
        controls,
        channels,
        sample_rate,
        mix_origin_ms,
        control,
        worker,
    })
}
