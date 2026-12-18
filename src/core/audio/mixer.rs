use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::time::Duration;

use crate::core::audio::backend::{
    AddAudioSource, AudioSource, ChannelCount, Decodable, Sample, SampleRate, SeekError, Source,
};
use bevy::prelude::{App, Asset, AssetId, Assets, Handle, Plugin, Resource, TypePath};

use super::fx::{FxChain, StemTaps};
use super::sound::TrackRole;
use super::stream::{StemRing, StreamControl, UNKNOWN_FRAMES};

/// Channels a stem effect chain sees per frame (stems beyond this are not expected).
const MAX_STEM_FX_CHANNELS: usize = 8;

#[inline]
pub(crate) fn f32_to_i16(s: f32) -> i16 {
    (s.clamp(-1.0, 1.0) * 32767.0).round() as i16
}

#[inline]
pub(crate) fn i16_to_f32(s: i16) -> f32 {
    f32::from(s) * (1.0 / 32768.0)
}

/// Decoded interleaved 16-bit PCM buffer with channel count and sample rate (50% less RAM than `f32`).
#[derive(Clone, Debug)]
pub struct PcmBuffer {
    pub samples: Arc<[i16]>,
    pub channels: ChannelCount,
    pub sample_rate: SampleRate,
}

impl PcmBuffer {
    /// Decodes an [`AudioSource`] completely into interleaved `i16` PCM samples.
    pub fn decode_from_audio_source(src: &AudioSource) -> Option<Self> {
        if src.bytes.is_empty() {
            return None;
        }
        let decoder = src.decoder();
        let channels = decoder.channels();
        let sample_rate = decoder.sample_rate();
        let mut samples: Vec<i16> = decoder.map(f32_to_i16).collect();
        let ch = usize::from(channels.get());
        let aligned_len = samples.len() - (samples.len() % ch);
        samples.truncate(aligned_len);
        if samples.is_empty() {
            return None;
        }
        samples.shrink_to_fit();
        Some(Self {
            samples: Arc::from(samples),
            channels,
            sample_rate,
        })
    }
}

/// Sample `out_ch` of `frame` (with `src_ch` channels) converted to a `dst_ch` layout.
#[inline]
pub(crate) fn converted_channel_sample(
    frame: &[i16],
    src_ch: usize,
    dst_ch: usize,
    out_ch: usize,
) -> f32 {
    if src_ch == dst_ch {
        return i16_to_f32(frame.get(out_ch).copied().unwrap_or(0));
    }
    if src_ch == 1 {
        return i16_to_f32(frame.first().copied().unwrap_or(0));
    }
    if dst_ch == 1 {
        return frame.iter().copied().map(i16_to_f32).sum::<f32>() / src_ch.max(1) as f32;
    }
    if src_ch < dst_ch {
        return if out_ch < src_ch {
            i16_to_f32(frame.get(out_ch).copied().unwrap_or(0))
        } else {
            0.0
        };
    }
    let mut sum = 0.0_f32;
    let mut count = 0usize;
    for idx in (out_ch..src_ch).step_by(dst_ch) {
        if let Some(&sample) = frame.get(idx) {
            sum += i16_to_f32(sample);
            count += 1;
        }
    }
    if count > 0 { sum / count as f32 } else { 0.0 }
}

/// Lock-free per-track volume control and stream ring inside [`SyncedSongAudio`].
#[derive(Debug)]
pub struct MixTrackControl {
    pub role: TrackRole,
    pub base_volume: f32,
    volume_bits: AtomicU32,
    /// Mix frame at which this stem's first frame plays (never negative: offsets are relative
    /// to the earliest stem).
    pub offset_frames: isize,
    compressed_bytes: usize,
    ring: Arc<StemRing>,
}

impl MixTrackControl {
    pub(crate) fn new(
        role: TrackRole,
        base_volume: f32,
        initial_volume: f32,
        offset_frames: isize,
        compressed_bytes: usize,
        ring: Arc<StemRing>,
    ) -> Self {
        let ctrl = Self {
            role,
            base_volume,
            volume_bits: AtomicU32::new(0),
            offset_frames,
            compressed_bytes,
            ring,
        };
        ctrl.set_volume(initial_volume);
        ctrl
    }

    #[inline]
    pub fn set_volume(&self, vol: f32) {
        let safe = if vol.is_finite() { vol.max(0.0) } else { 0.0 };
        self.volume_bits.store(safe.to_bits(), Ordering::Relaxed);
    }

    #[inline]
    pub fn volume(&self) -> f32 {
        f32::from_bits(self.volume_bits.load(Ordering::Relaxed))
    }

    /// Bytes of decoded PCM this stem holds (its ring buffer).
    pub fn pcm_bytes(&self) -> usize {
        self.ring.pcm_bytes()
    }

    /// Bytes of compressed audio kept in memory by this stem's decode source.
    pub fn compressed_bytes(&self) -> usize {
        self.compressed_bytes
    }

    #[inline]
    fn offset(&self) -> i64 {
        self.offset_frames as i64
    }
}

/// Sample-locked multi-track song asset. Stems are decoded incrementally by a worker thread
/// (see [`super::stream`]) and mixed on demand at one shared sample clock.
#[derive(Asset, TypePath, Clone, Debug)]
pub struct SyncedSongAudio {
    tracks: Arc<[MixTrackControl]>,
    channels: ChannelCount,
    sample_rate: SampleRate,
    cursor_frames: Arc<AtomicUsize>,
    stream: Arc<StreamControl>,
    /// Effect chain of each track (same order as `tracks`; missing entries have none).
    stem_fx: Arc<[Option<FxChain>]>,
    /// Analysis taps the stems' decoded audio is written to (visualizers).
    stem_taps: Option<StemTaps>,
}

impl SyncedSongAudio {
    /// A mix with no decode worker attached (tests).
    #[cfg(test)]
    pub fn new(
        tracks: Arc<[MixTrackControl]>,
        channels: ChannelCount,
        sample_rate: SampleRate,
        cursor_frames: Arc<AtomicUsize>,
    ) -> Self {
        Self::with_stream(
            tracks,
            channels,
            sample_rate,
            cursor_frames,
            Arc::new(StreamControl::default()),
        )
    }

    pub(crate) fn with_stream(
        tracks: Arc<[MixTrackControl]>,
        channels: ChannelCount,
        sample_rate: SampleRate,
        cursor_frames: Arc<AtomicUsize>,
        stream: Arc<StreamControl>,
    ) -> Self {
        Self {
            tracks,
            channels,
            sample_rate,
            cursor_frames,
            stream,
            stem_fx: Arc::from(Vec::new()),
            stem_taps: None,
        }
    }

    /// Writes each stem's decoded audio (mono, before volume and effects) into `taps`.
    pub fn with_stem_taps(mut self, taps: StemTaps) -> Self {
        self.stem_taps = Some(taps);
        self
    }

    /// Runs `stem_fx[i]` on track `i` inside the mix (before the tracks are summed).
    pub fn with_stem_fx(mut self, stem_fx: Arc<[Option<FxChain>]>) -> Self {
        self.stem_fx = stem_fx;
        self
    }

    /// Track roles in mix order.
    pub fn roles(&self) -> impl Iterator<Item = TrackRole> + '_ {
        self.tracks.iter().map(|t| t.role)
    }

    /// Bytes of decoded PCM held by all stems of this mix (their ring buffers).
    pub fn pcm_bytes(&self) -> usize {
        self.tracks.iter().map(MixTrackControl::pcm_bytes).sum()
    }

    /// Bytes of compressed stem audio kept in memory by this mix's decode worker.
    pub fn compressed_bytes(&self) -> usize {
        self.tracks
            .iter()
            .map(MixTrackControl::compressed_bytes)
            .sum()
    }
}

impl Decodable for SyncedSongAudio {
    type Decoder = SyncedMixSource;

    fn decoder(&self) -> Self::Decoder {
        self.cursor_frames.store(0, Ordering::Relaxed);
        let epoch = self.stream.attach_at_start();
        let ch = usize::from(self.channels.get());
        SyncedMixSource {
            tracks: Arc::clone(&self.tracks),
            channels: self.channels,
            sample_rate: self.sample_rate,
            cursor_frames: Arc::clone(&self.cursor_frames),
            stream: Arc::clone(&self.stream),
            stem_fx: Arc::clone(&self.stem_fx),
            stem_taps: self.stem_taps.clone(),
            epoch,
            cursors: vec![TrackCursor::default(); self.tracks.len()],
            frame: vec![0.0; ch],
            stalled: false,
            local_frame: 0,
            channel_idx: 0,
        }
    }
}

/// Mixer-side view of one stem ring.
#[derive(Debug, Clone, Copy)]
struct TrackCursor {
    /// The ring holds data of the mixer's current seek epoch.
    synced: bool,
    start: u64,
    available: u64,
    total: u64,
}

impl Default for TrackCursor {
    fn default() -> Self {
        Self {
            synced: false,
            start: 0,
            available: 0,
            total: UNKNOWN_FRAMES,
        }
    }
}

enum FrameState {
    Ready,
    Stall,
    End,
}

/// Audio-thread source produced by [`SyncedSongAudio`], mixing all stems at a shared sample
/// clock. It never blocks: if a stem's data is not decoded yet it outputs silence without
/// advancing the clock.
#[derive(Debug)]
pub struct SyncedMixSource {
    tracks: Arc<[MixTrackControl]>,
    channels: ChannelCount,
    sample_rate: SampleRate,
    cursor_frames: Arc<AtomicUsize>,
    stream: Arc<StreamControl>,
    stem_fx: Arc<[Option<FxChain>]>,
    stem_taps: Option<StemTaps>,
    epoch: u64,
    cursors: Vec<TrackCursor>,
    frame: Vec<f32>,
    stalled: bool,
    local_frame: usize,
    channel_idx: usize,
}

impl SyncedMixSource {
    /// Mixes mix frame `local_frame` into `self.frame`.
    fn render_frame(&mut self) -> FrameState {
        self.frame.fill(0.0);
        let f = self.local_frame as i64;
        // A stem is active while it has frames left, including stems that start later. A stalled
        // stem is not finished either; `stall` takes precedence below.
        let mut active = false;
        let mut stall = false;
        let mut late = false;
        let rate = self.sample_rate.get() as f32;
        for (i, (track, cur)) in self.tracks.iter().zip(self.cursors.iter_mut()).enumerate() {
            let ring = &track.ring;
            let rel = f - track.offset();
            if cur.total != UNKNOWN_FRAMES && (cur.total == 0 || rel >= cur.total as i64) {
                continue;
            }
            if rel < 0 {
                active = true;
                continue;
            }
            let rel = rel as u64;
            if !cur.synced {
                if ring.epoch() != self.epoch {
                    stall = true;
                    continue;
                }
                cur.synced = true;
                cur.start = ring.start();
                cur.available = ring.written();
            }
            if rel >= cur.available {
                cur.available = ring.written();
                if rel >= cur.available {
                    let total = ring.total();
                    if total != UNKNOWN_FRAMES {
                        cur.total = total;
                        if rel >= total {
                            continue;
                        }
                    }
                    stall = true;
                    late = true;
                    continue;
                }
            }
            active = true;
            if rel < cur.start {
                continue;
            }
            if let Some(tap) = self.stem_taps.as_ref().and_then(|t| t.tap(track.role)) {
                let ch = self.frame.len().max(1);
                let sum: f32 = (0..ch).map(|c| i16_to_f32(ring.sample(rel, c))).sum();
                tap.push_one(sum / ch as f32);
            }
            let vol = track.volume();
            match self.stem_fx.get(i).and_then(Option::as_ref) {
                Some(fx) if fx.is_active() => {
                    let mut tf = [0.0f32; MAX_STEM_FX_CHANNELS];
                    let ch = self.frame.len().min(MAX_STEM_FX_CHANNELS);
                    // A chain with latency (script effects) is fed that far ahead, so what
                    // comes out lines up with the other stems and the song clock. Frames not
                    // decoded yet, or past the end, feed silence.
                    let lookahead = fx.latency_frames() as u64;
                    let src = rel.saturating_add(lookahead);
                    let readable = lookahead == 0
                        || (src >= cur.start && src < ring.written() && src < ring.total());
                    if readable {
                        for (c, v) in tf.iter_mut().take(ch).enumerate() {
                            *v = i16_to_f32(ring.sample(src, c)) * vol;
                        }
                    }
                    if let Some(tf) = tf.get_mut(..ch) {
                        fx.process(tf, ch, rate);
                    }
                    for (out, v) in self.frame.iter_mut().zip(tf.iter()) {
                        *out += *v;
                    }
                }
                _ => {
                    for (c, out) in self.frame.iter_mut().enumerate() {
                        *out += i16_to_f32(ring.sample(rel, c)) * vol;
                    }
                }
            }
        }
        if stall {
            self.frame.fill(0.0);
            if late {
                self.stream.note_underrun();
            }
            FrameState::Stall
        } else if active {
            FrameState::Ready
        } else {
            FrameState::End
        }
    }

    /// Mix length in frames once every stem's length is known.
    fn known_total_frames(&self) -> Option<usize> {
        let mut end = 0i64;
        for track in self.tracks.iter() {
            let total = track.ring.total();
            if total == UNKNOWN_FRAMES {
                return None;
            }
            if total > 0 {
                end = end.max(track.offset().saturating_add(total as i64));
            }
        }
        Some(end.max(0) as usize)
    }
}

impl Iterator for SyncedMixSource {
    type Item = Sample;

    fn next(&mut self) -> Option<Self::Item> {
        if self.channel_idx == 0 {
            match self.render_frame() {
                FrameState::Ready => self.stalled = false,
                FrameState::Stall => {
                    if !self.stream.worker_alive() {
                        return None;
                    }
                    self.stalled = true;
                }
                FrameState::End => return None,
            }
        }
        let out = self
            .frame
            .get(self.channel_idx)
            .copied()
            .unwrap_or(0.0)
            .clamp(-1.0, 1.0);

        self.channel_idx += 1;
        if self.channel_idx >= self.frame.len() {
            self.channel_idx = 0;
            if !self.stalled {
                self.local_frame += 1;
                self.cursor_frames
                    .store(self.local_frame, Ordering::Relaxed);
                self.stream.set_play_frame(self.local_frame as u64);
            }
        }

        Some(out)
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        match self.known_total_frames() {
            Some(total) => {
                let ch = usize::from(self.channels.get());
                let remaining = total
                    .saturating_sub(self.local_frame)
                    .saturating_mul(ch)
                    .saturating_sub(self.channel_idx);
                (remaining, Some(remaining))
            }
            None => (0, None),
        }
    }
}

impl Source for SyncedMixSource {
    #[inline]
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    #[inline]
    fn channels(&self) -> ChannelCount {
        self.channels
    }

    #[inline]
    fn sample_rate(&self) -> SampleRate {
        self.sample_rate
    }

    fn total_duration(&self) -> Option<Duration> {
        self.known_total_frames().map(|frames| {
            Duration::from_secs_f64(frames as f64 / f64::from(self.sample_rate.get()))
        })
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        let mut target_frame =
            (pos.as_secs_f64() * f64::from(self.sample_rate.get())).round() as usize;
        if let Some(total) = self.known_total_frames() {
            target_frame = target_frame.min(total);
        }
        self.local_frame = target_frame;
        self.channel_idx = 0;
        self.stalled = false;
        self.cursor_frames.store(target_frame, Ordering::Relaxed);
        self.epoch = self.stream.request_seek(target_frame as u64);
        for cur in &mut self.cursors {
            cur.synced = false;
        }
        Ok(())
    }
}

/// Pre-decoded PCM sound effect asset supporting O(1) sample-accurate seeking.
#[derive(Asset, TypePath, Clone, Debug)]
pub struct PcmSfxAudio {
    pub buffer: PcmBuffer,
}

impl PcmSfxAudio {
    pub fn new(buffer: PcmBuffer) -> Self {
        Self { buffer }
    }

    pub fn from_audio_source(src: &AudioSource) -> Option<Self> {
        PcmBuffer::decode_from_audio_source(src).map(Self::new)
    }
}

impl Decodable for PcmSfxAudio {
    type Decoder = PcmSfxSource;

    fn decoder(&self) -> Self::Decoder {
        let ch = usize::from(self.buffer.channels.get());
        let total_frames = self.buffer.samples.len() / ch;
        PcmSfxSource {
            samples: Arc::clone(&self.buffer.samples),
            channels: self.buffer.channels,
            sample_rate: self.buffer.sample_rate,
            total_frames,
            local_frame: 0,
            channel_idx: 0,
        }
    }
}

/// Streaming decoder over a [`PcmSfxAudio`] buffer.
#[derive(Clone, Debug)]
pub struct PcmSfxSource {
    samples: Arc<[i16]>,
    channels: ChannelCount,
    sample_rate: SampleRate,
    total_frames: usize,
    local_frame: usize,
    channel_idx: usize,
}

impl Iterator for PcmSfxSource {
    type Item = Sample;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        if self.local_frame >= self.total_frames {
            return None;
        }
        let ch = usize::from(self.channels.get());
        let idx = self.local_frame * ch + self.channel_idx;
        let sample = i16_to_f32(self.samples.get(idx).copied()?);
        self.channel_idx += 1;
        if self.channel_idx >= ch {
            self.channel_idx = 0;
            self.local_frame += 1;
        }
        Some(sample)
    }

    #[inline]
    fn size_hint(&self) -> (usize, Option<usize>) {
        let ch = usize::from(self.channels.get());
        let remaining = self
            .total_frames
            .saturating_sub(self.local_frame)
            .saturating_mul(ch)
            .saturating_sub(self.channel_idx);
        (remaining, Some(remaining))
    }
}

impl Source for PcmSfxSource {
    #[inline]
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    #[inline]
    fn channels(&self) -> ChannelCount {
        self.channels
    }

    #[inline]
    fn sample_rate(&self) -> SampleRate {
        self.sample_rate
    }

    #[inline]
    fn total_duration(&self) -> Option<Duration> {
        Some(Duration::from_secs_f64(
            self.total_frames as f64 / f64::from(self.sample_rate.get()),
        ))
    }

    #[inline]
    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        let target_frame = ((pos.as_secs_f64() * f64::from(self.sample_rate.get())).round()
            as usize)
            .min(self.total_frames);
        self.local_frame = target_frame;
        self.channel_idx = 0;
        Ok(())
    }
}

/// Cache mapping raw [`AudioSource`] handles to pre-decoded [`PcmSfxAudio`] assets.
#[derive(Resource, Default, Debug)]
pub struct PcmSfxCache {
    cache: HashMap<AssetId<AudioSource>, Handle<PcmSfxAudio>>,
}

impl PcmSfxCache {
    pub fn clear(&mut self, pcm_assets: &mut Assets<PcmSfxAudio>) {
        for (_, handle) in self.cache.drain() {
            pcm_assets.remove(&handle);
        }
    }

    pub fn get_or_insert(
        &mut self,
        handle: &Handle<AudioSource>,
        audio_sources: &Assets<AudioSource>,
        pcm_assets: &mut Assets<PcmSfxAudio>,
    ) -> Option<Handle<PcmSfxAudio>> {
        let id = handle.id();
        if let Some(existing) = self.cache.get(&id)
            && pcm_assets.contains(existing.id())
        {
            return Some(existing.clone());
        }
        let source = audio_sources.get(id)?;
        let pcm = PcmSfxAudio::from_audio_source(source)?;
        let pcm_handle = pcm_assets.add(pcm);
        self.cache.insert(id, pcm_handle.clone());
        Some(pcm_handle)
    }
}

/// Registers custom PCM audio sources and the [`PcmSfxCache`] resource with Bevy.
pub struct HeavenAudioPlugin;

impl Plugin for HeavenAudioPlugin {
    fn build(&self, app: &mut App) {
        app.add_audio_source::<SyncedSongAudio>()
            .add_audio_source::<PcmSfxAudio>()
            .init_resource::<PcmSfxCache>();
        super::looping::register(app);
    }
}
