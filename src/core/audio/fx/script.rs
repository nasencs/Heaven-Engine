//! Effects written as scripts: the audio-thread node that feeds them, the worker thread that
//! runs them and the native block helpers they call.
//!
//! A script never runs on the audio thread. The node cuts its input into blocks of
//! [`SCRIPT_BLOCK_FRAMES`] and hands each one to the effect's own worker thread, which runs the
//! script's `process` over it and sends it back. The node plays block `n` once
//! [`ScriptEffect::latency_frames`] have passed, so the worker has about one device period to
//! answer. A block that is not back in time (or that the script failed on) plays dry, delayed by
//! the same latency so timing never jumps; the node counts it and the game reports it.
//!
//! The scripting backends (Rhai and Lua) live in `mods::scripting::effects` and implement
//! [`DspProgram`]; this module knows nothing about either language.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TrySendError, sync_channel};
use std::sync::{Arc, Mutex, PoisonError};

use super::dsp::{Effect, FX_CHANNELS, pan_gains};
use super::param::ParamSet;

/// Frames in one block handed to a script.
pub const SCRIPT_BLOCK_FRAMES: usize = 256;
/// Delay a script effect adds, in milliseconds (rounded up to whole blocks). It must cover one
/// block plus the device period with margin: blocks are produced in bursts, one device period
/// at a time.
pub const SCRIPT_FX_LATENCY_MS: f32 = 48.0;
/// Most parameters a script effect declares.
pub const MAX_SCRIPT_PARAMS: usize = 16;
/// Blocks that can be on their way to or from the worker at once.
const QUEUE_BLOCKS: usize = 8;

/// Latency of a script effect at `sample_rate` Hz, in frames: a whole number of blocks.
pub fn script_latency_frames(sample_rate: u32) -> usize {
    let frames = (sample_rate as f32 * SCRIPT_FX_LATENCY_MS / 1000.0).ceil() as usize;
    frames.div_ceil(SCRIPT_BLOCK_FRAMES).max(2) * SCRIPT_BLOCK_FRAMES
}

/// A script's `process` over one block, run on the effect's worker thread.
pub trait DspProgram: Send + 'static {
    /// Processes `block` in place; `params` holds the current value of every declared
    /// parameter, in declaration order.
    fn process(&mut self, block: &mut DspBlock, params: &[f32]) -> Result<(), String>;
}

/// One block of interleaved audio as a script sees it, with the native helpers scripts call
/// instead of looping over samples. Indices are frame and channel numbers from 0.
#[derive(Debug, Clone, PartialEq)]
pub struct DspBlock {
    samples: Box<[f32]>,
    frames: usize,
    channels: usize,
    sample_rate: f32,
}

impl DspBlock {
    /// A block of `frames` silent frames with `channels` channels.
    pub fn new(frames: usize, channels: usize, sample_rate: f32) -> Self {
        let channels = channels.max(1);
        Self {
            samples: vec![0.0; frames * channels].into_boxed_slice(),
            frames,
            channels,
            sample_rate,
        }
    }

    pub fn frames(&self) -> usize {
        self.frames
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate
    }

    pub fn samples(&self) -> &[f32] {
        self.samples
            .get(..self.frames * self.channels)
            .unwrap_or(&[])
    }

    fn samples_mut(&mut self) -> &mut [f32] {
        let len = self.frames * self.channels;
        self.samples.get_mut(..len).unwrap_or(&mut [])
    }

    fn index(&self, frame: i64, channel: i64) -> Option<usize> {
        let frame = usize::try_from(frame).ok()?;
        let channel = usize::try_from(channel).ok()?;
        (frame < self.frames && channel < self.channels).then_some(frame * self.channels + channel)
    }

    /// Sample at `frame`, `channel`; 0 outside the block.
    pub fn get(&self, frame: i64, channel: i64) -> f32 {
        self.index(frame, channel)
            .and_then(|i| self.samples.get(i))
            .copied()
            .unwrap_or(0.0)
    }

    /// Sets the sample at `frame`, `channel`; ignored outside the block. Non-finite values
    /// write silence.
    pub fn set(&mut self, frame: i64, channel: i64, value: f32) {
        if let Some(s) = self
            .index(frame, channel)
            .and_then(|i| self.samples.get_mut(i))
        {
            *s = if value.is_finite() { value } else { 0.0 };
        }
    }

    /// Multiplies every sample by `gain` (linear).
    pub fn gain(&mut self, gain: f32) {
        let g = finite_or(gain, 1.0);
        self.samples_mut().iter_mut().for_each(|s| *s *= g);
    }

    /// Multiplies by a gain that moves linearly from `from` to `to` across the block.
    pub fn gain_ramp(&mut self, from: f32, to: f32) {
        let (from, to) = (finite_or(from, 1.0), finite_or(to, 1.0));
        let (frames, channels) = (self.frames, self.channels);
        let step = if frames > 1 {
            (to - from) / (frames - 1) as f32
        } else {
            0.0
        };
        for (i, frame) in self.samples_mut().chunks_exact_mut(channels).enumerate() {
            let g = from + step * i as f32;
            frame.iter_mut().for_each(|s| *s *= g);
        }
    }

    /// Soft saturation: `tanh(x * amount)`, scaled so a full-scale input stays at full scale.
    /// `amount` below 1 leaves the block unchanged.
    pub fn drive(&mut self, amount: f32) {
        let k = finite_or(amount, 1.0);
        if k <= 1.0 {
            return;
        }
        let norm = 1.0 / k.tanh();
        self.samples_mut()
            .iter_mut()
            .for_each(|s| *s = (*s * k).tanh() * norm);
    }

    /// Quantises every sample to `bits` bits (1 to 24).
    pub fn crush(&mut self, bits: f32) {
        let bits = finite_or(bits, 24.0).clamp(1.0, 24.0);
        let steps = 2f32.powf(bits - 1.0);
        self.samples_mut()
            .iter_mut()
            .for_each(|s| *s = (*s * steps).round() / steps);
    }

    /// Blends towards `dry`: `self = dry + (self - dry) * wet`, so `wet` 0 gives `dry` back and
    /// 1 keeps this block. Frames or channels `dry` lacks are left as they are.
    pub fn mix(&mut self, dry: &DspBlock, wet: f32) {
        let wet = finite_or(wet, 1.0).clamp(0.0, 1.0);
        if dry.channels != self.channels {
            return;
        }
        for (s, d) in self.samples_mut().iter_mut().zip(dry.samples()) {
            *s = d + (*s - d) * wet;
        }
    }

    /// Equal-power pan from -1 (left) to 1 (right); mono blocks are left as they are.
    pub fn pan(&mut self, pan: f32) {
        if self.channels < 2 {
            return;
        }
        let (gl, gr) = pan_gains(finite_or(pan, 0.0));
        let channels = self.channels;
        for frame in self.samples_mut().chunks_exact_mut(channels) {
            if let [l, r, ..] = frame {
                *l *= gl;
                *r *= gr;
            }
        }
    }

    /// Silences the block.
    pub fn clear(&mut self) {
        self.samples_mut().fill(0.0);
    }

    /// A copy of the block, e.g. to keep the dry signal for [`Self::mix`].
    pub fn copy(&self) -> Self {
        self.clone()
    }

    /// Peak absolute sample of the block.
    pub fn peak(&self) -> f32 {
        self.samples().iter().fold(0.0f32, |m, s| m.max(s.abs()))
    }
}

fn finite_or(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}

/// What the game thread can see of a running script effect.
#[derive(Debug, Default)]
pub struct ScriptFxStatus {
    /// Blocks that played dry because the worker had not sent them back in time.
    late_blocks: AtomicU64,
    /// Blocks the worker processed.
    processed_blocks: AtomicU64,
    /// The script failed: every later block plays dry.
    failed: AtomicBool,
    /// The failure, until the game takes it to report it.
    error: Mutex<Option<String>>,
}

impl ScriptFxStatus {
    pub fn late_blocks(&self) -> u64 {
        self.late_blocks.load(Ordering::Relaxed)
    }

    pub fn processed_blocks(&self) -> u64 {
        self.processed_blocks.load(Ordering::Relaxed)
    }

    pub fn failed(&self) -> bool {
        self.failed.load(Ordering::Acquire)
    }

    /// The failure message, once.
    pub fn take_error(&self) -> Option<String> {
        self.error
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    /// One more block processed (effects run on the audio thread).
    pub(super) fn count_processed(&self) {
        self.processed_blocks.fetch_add(1, Ordering::Relaxed);
    }

    pub(super) fn fail(&self, message: String) {
        *self.error.lock().unwrap_or_else(PoisonError::into_inner) = Some(message);
        self.failed.store(true, Ordering::Release);
    }
}

/// A block on its way to the worker and back.
struct Job {
    seq: u64,
    block: DspBlock,
    params: [f32; MAX_SCRIPT_PARAMS],
    /// The worker processed it (otherwise it carries the dry input back).
    wet: bool,
}

/// The audio-thread side of a script effect. Never blocks and never allocates in `process`.
pub struct ScriptEffect {
    params: Arc<ParamSet>,
    status: Arc<ScriptFxStatus>,
    to_worker: SyncSender<Job>,
    from_worker: Receiver<Job>,
    /// Free blocks, so no block is allocated on the audio thread.
    pool: Vec<DspBlock>,
    /// The block being filled.
    filling: Option<DspBlock>,
    filled: usize,
    next_seq: u64,
    /// Blocks back from the worker, waiting for their turn, in order.
    ready: std::collections::VecDeque<Job>,
    /// The block being played and its sequence number (`None`: play dry).
    playing: Option<Job>,
    play_seq: u64,
    /// Ring of the last `latency` input frames: the dry signal, delayed.
    dry: Box<[f32]>,
    latency: usize,
    frames_in: u64,
}

impl ScriptEffect {
    /// Starts the worker thread `thread_name` running `program`. `params` are the effect's
    /// declared parameters (at most [`MAX_SCRIPT_PARAMS`] are passed to the script).
    /// Allocates: call it on the game thread.
    pub fn spawn(
        program: Box<dyn DspProgram>,
        params: Arc<ParamSet>,
        sample_rate: u32,
        thread_name: String,
    ) -> std::io::Result<(Self, Arc<ScriptFxStatus>)> {
        let status = Arc::new(ScriptFxStatus::default());
        let (to_worker, worker_rx) = sync_channel::<Job>(QUEUE_BLOCKS);
        let (worker_tx, from_worker) = sync_channel::<Job>(QUEUE_BLOCKS);
        let worker_status = Arc::clone(&status);
        let param_count = params.len().min(MAX_SCRIPT_PARAMS);
        std::thread::Builder::new()
            .name(thread_name)
            .spawn(move || {
                run_worker(program, param_count, &worker_rx, &worker_tx, &worker_status);
            })?;
        let rate = sample_rate as f32;
        let latency = script_latency_frames(sample_rate);
        // Every block that can be in flight, in the ready queue, playing or filling.
        let blocks = QUEUE_BLOCKS * 2 + 3;
        let pool = (0..blocks)
            .map(|_| DspBlock::new(SCRIPT_BLOCK_FRAMES, FX_CHANNELS, rate))
            .collect();
        Ok((
            Self {
                params,
                status: Arc::clone(&status),
                to_worker,
                from_worker,
                pool,
                filling: None,
                filled: 0,
                next_seq: 0,
                ready: std::collections::VecDeque::with_capacity(blocks),
                playing: None,
                play_seq: u64::MAX,
                dry: vec![0.0; latency * FX_CHANNELS].into_boxed_slice(),
                latency,
                frames_in: 0,
            },
            status,
        ))
    }

    fn recycle(&mut self, job: Job) {
        if self.pool.len() < self.pool.capacity() {
            let mut block = job.block;
            // The script may have resized nothing, but must hand back a full stereo block.
            if block.samples.len() == SCRIPT_BLOCK_FRAMES * FX_CHANNELS {
                block.frames = SCRIPT_BLOCK_FRAMES;
                block.channels = FX_CHANNELS;
                self.pool.push(block);
            }
        }
    }

    /// Sends the full block to the worker; a block it cannot take will play dry.
    fn submit(&mut self, block: DspBlock) {
        let mut params = [0.0; MAX_SCRIPT_PARAMS];
        for (i, p) in params.iter_mut().enumerate() {
            *p = self.params.value(i);
        }
        let job = Job {
            seq: self.next_seq,
            block,
            params,
            wet: false,
        };
        self.next_seq += 1;
        match self.to_worker.try_send(job) {
            Ok(()) => {}
            Err(TrySendError::Full(job) | TrySendError::Disconnected(job)) => self.recycle(job),
        }
    }

    /// Makes block `seq` the one playing, if it is back from the worker.
    fn start_block(&mut self, seq: u64, count_late: bool) {
        if let Some(old) = self.playing.take() {
            self.recycle(old);
        }
        self.play_seq = seq;
        while let Ok(job) = self.from_worker.try_recv() {
            if self.ready.len() < self.ready.capacity() {
                self.ready.push_back(job);
            } else {
                self.recycle(job);
            }
        }
        while self.ready.front().is_some_and(|j| j.seq < seq) {
            if let Some(stale) = self.ready.pop_front() {
                self.recycle(stale);
            }
        }
        if self.ready.front().is_some_and(|j| j.seq == seq) {
            self.playing = self.ready.pop_front();
        }
        let wet = self.playing.as_ref().is_some_and(|j| j.wet);
        if !wet && count_late && !self.status.failed() {
            self.status.late_blocks.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Feeds one frame in and replaces it with the frame `latency` frames ago: processed if its
    /// block is back, dry otherwise. While bypassed (`wet` false) the script keeps running, so
    /// turning it back on is seamless, but the output is the delayed dry signal.
    fn step(&mut self, frame: &mut [f32], wet: bool) {
        let ch = frame.len().min(FX_CHANNELS);
        let slot = (self.frames_in % self.latency as u64) as usize * FX_CHANNELS;
        let mut input = [0.0f32; FX_CHANNELS];
        for (c, v) in input.iter_mut().enumerate() {
            // A mono input fills both channels of the block.
            *v = frame
                .get(c.min(ch.saturating_sub(1)))
                .copied()
                .unwrap_or(0.0);
        }
        let mut dry = [0.0f32; FX_CHANNELS];
        if let Some(ring) = self.dry.get_mut(slot..slot + FX_CHANNELS) {
            dry.copy_from_slice(ring);
            ring.copy_from_slice(&input);
        }

        if self.filling.is_none() && self.filled == 0 {
            self.filling = self.pool.pop();
        }
        let base = self.filled * FX_CHANNELS;
        if let Some(dst) = self
            .filling
            .as_mut()
            .and_then(|b| b.samples.get_mut(base..base + FX_CHANNELS))
        {
            dst.copy_from_slice(&input);
        }
        self.filled += 1;
        if self.filled >= SCRIPT_BLOCK_FRAMES {
            self.filled = 0;
            match self.filling.take() {
                Some(block) => self.submit(block),
                // There was no free block: this one is lost and plays dry.
                None => self.next_seq += 1,
            }
        }

        let out_frame = self.frames_in.checked_sub(self.latency as u64);
        self.frames_in += 1;
        let Some(m) = out_frame else {
            frame.iter_mut().take(ch).for_each(|s| *s = 0.0);
            return;
        };
        let seq = m / SCRIPT_BLOCK_FRAMES as u64;
        let offset = (m % SCRIPT_BLOCK_FRAMES as u64) as usize;
        if seq != self.play_seq {
            self.start_block(seq, wet);
        }
        let block = self
            .playing
            .as_ref()
            .filter(|j| wet && j.wet && j.seq == seq)
            .map(|j| &j.block);
        for (c, s) in frame.iter_mut().take(ch).enumerate() {
            *s = match block {
                Some(block) => block.get(offset as i64, c as i64),
                None => dry.get(c).copied().unwrap_or(0.0),
            };
        }
    }
}

impl Effect for ScriptEffect {
    fn process(&mut self, buf: &mut [f32], channels: usize, _sample_rate: f32) {
        if channels == 0 {
            return;
        }
        for frame in buf.chunks_exact_mut(channels) {
            self.step(frame, true);
        }
    }

    fn process_bypassed(&mut self, buf: &mut [f32], channels: usize, _sample_rate: f32) {
        if channels == 0 {
            return;
        }
        for frame in buf.chunks_exact_mut(channels) {
            self.step(frame, false);
        }
    }

    fn latency_frames(&self) -> usize {
        self.latency
    }
}

fn run_worker(
    mut program: Box<dyn DspProgram>,
    param_count: usize,
    rx: &Receiver<Job>,
    tx: &SyncSender<Job>,
    status: &ScriptFxStatus,
) {
    // Ends when the effect is dropped (its channels close).
    while let Ok(mut job) = rx.recv() {
        if !status.failed() {
            let params = job.params.get(..param_count).unwrap_or(&[]);
            match program.process(&mut job.block, params) {
                Ok(()) => {
                    // NaN or infinity must never reach the mix.
                    for s in job.block.samples_mut() {
                        if !s.is_finite() {
                            *s = 0.0;
                        }
                    }
                    job.wet = true;
                    status.processed_blocks.fetch_add(1, Ordering::Relaxed);
                }
                Err(message) => status.fail(message),
            }
        }
        if tx.send(job).is_err() {
            break;
        }
    }
}
