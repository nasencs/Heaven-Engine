//! The mixer the output device pulls from, and the [`Player`] handle that controls one sound.
//!
//! Each sound is a voice: a [`Source`] converted on the fly to the output format (channel
//! mapping and linear-interpolation resampling, which also implements playback speed), with
//! its volume, speed, pause and stop state. The game thread starts voices through [`Mixer`]
//! (a channel, so the audio thread never waits for it) and controls them through [`Player`].
//! The audio thread renders with [`MixerOutput::render`]; it only `try_lock`s a voice, so a
//! game-thread call that holds one (a seek) costs that voice one buffer of silence, never a
//! blocked audio thread.
//!
//! Every voice is routed to a mix bus ([`BusId`]) and may run its own effect chain; buses run
//! their chains and volume into the master bus, which ends in a safety limiter (see
//! [`crate::core::audio::fx`]).

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use super::source::{ChannelCount, SampleRate, SeekError, Source};
use crate::core::audio::fx::bus::BusRender;
use crate::core::audio::fx::dsp::{Effect, Limiter};
use crate::core::audio::fx::param::{FxParam, Smoothed};
use crate::core::audio::fx::{BusId, FxChain, MAX_BLOCK_FRAMES, MixBuses};

/// The master bus limiter: only touches samples that would otherwise clip.
const MASTER_LIMITER_THRESHOLD_DB: f32 = 0.0;
const MASTER_LIMITER_RELEASE_MS: f32 = 120.0;

/// Most channels a voice reads from a frame; extra source channels are dropped.
const MAX_SOURCE_CHANNELS: usize = 8;

/// One playing sound.
struct Voice {
    source: Box<dyn Source + Send>,
    src_channels: usize,
    src_rate: f64,
    volume: f32,
    speed: f32,
    paused: bool,
    /// Stopped by the game, or the source ended: the voice is dropped from the mix.
    finished: bool,
    /// Source frames played (advanced past), for [`Player::get_pos`].
    frames_played: u64,
    /// Resampler: the frame at the playhead and the one after it, and the playhead's
    /// fractional position between them.
    cur: [f32; MAX_SOURCE_CHANNELS],
    next: [f32; MAX_SOURCE_CHANNELS],
    frac: f64,
    /// `cur`/`next` hold real frames (false after start and seeks).
    primed: bool,
    /// The source has no frame for `next`: the voice ends once the playhead passes `cur`.
    source_done: bool,
    bus: BusId,
    fx: Option<FxChain>,
}

impl Voice {
    fn new(source: Box<dyn Source + Send>) -> Self {
        let src_channels = usize::from(source.channels().get());
        let src_rate = f64::from(source.sample_rate().get());
        Self {
            source,
            src_channels,
            src_rate,
            volume: 1.0,
            speed: 1.0,
            paused: false,
            finished: false,
            frames_played: 0,
            cur: [0.0; MAX_SOURCE_CHANNELS],
            next: [0.0; MAX_SOURCE_CHANNELS],
            frac: 0.0,
            primed: false,
            source_done: false,
            bus: BusId::default(),
            fx: None,
        }
    }

    /// Reads the next whole source frame into `frame`; `false` at the end of the source.
    fn pull_frame(&mut self, frame: &mut [f32; MAX_SOURCE_CHANNELS]) -> bool {
        for c in 0..self.src_channels {
            let Some(sample) = self.source.next() else {
                return false;
            };
            if let Some(slot) = frame.get_mut(c) {
                *slot = sample;
            }
        }
        true
    }

    fn prime(&mut self) {
        let mut cur = [0.0; MAX_SOURCE_CHANNELS];
        let mut next = [0.0; MAX_SOURCE_CHANNELS];
        if !self.pull_frame(&mut cur) {
            self.finished = true;
            return;
        }
        self.source_done = !self.pull_frame(&mut next);
        self.cur = cur;
        self.next = next;
        self.frac = 0.0;
        self.primed = true;
    }

    /// Value of output channel `c` at the playhead.
    fn sample_at(&self, c: usize) -> f32 {
        // Mono plays on every channel; otherwise channel to channel, silence past the source's.
        let src = if self.src_channels == 1 {
            0
        } else if c < self.src_channels {
            c
        } else {
            return 0.0;
        };
        let a = self.cur.get(src).copied().unwrap_or(0.0);
        let b = self.next.get(src).copied().unwrap_or(0.0);
        a + (b - a) * self.frac as f32
    }

    /// Adds this voice into `out` (interleaved, `out_channels` channels at `out_rate`).
    fn mix_into(&mut self, out: &mut [f32], out_channels: usize, out_rate: f64) {
        if self.paused || self.finished {
            return;
        }
        if !self.primed {
            self.prime();
            if self.finished {
                return;
            }
        }
        let step = self.src_rate * f64::from(self.speed.max(0.0)) / out_rate;
        let gain = self.volume;
        for frame in out.chunks_exact_mut(out_channels) {
            for (c, slot) in frame.iter_mut().enumerate() {
                *slot += self.sample_at(c) * gain;
            }
            self.frac += step;
            while self.frac >= 1.0 {
                self.frac -= 1.0;
                self.frames_played += 1;
                if self.source_done {
                    self.finished = true;
                    return;
                }
                self.cur = self.next;
                let mut next = [0.0; MAX_SOURCE_CHANNELS];
                self.source_done = !self.pull_frame(&mut next);
                self.next = next;
            }
        }
    }
}

type SharedVoice = Arc<Mutex<Voice>>;

/// Game-side handle of the mix: starts sounds and owns the bus settings.
#[derive(Clone)]
pub struct Mixer {
    new_voices: Sender<SharedVoice>,
    buses: MixBuses,
}

/// Audio-thread side of the mix.
pub struct MixerOutput {
    new_voices: Receiver<SharedVoice>,
    new_buses: Receiver<BusRender>,
    voices: Vec<SharedVoice>,
    buses: Vec<BusRender>,
    /// A voice with effects is rendered here before it joins its bus.
    scratch: Vec<f32>,
    limiter: Limiter,
    output_volume: Arc<FxParam>,
    output_gain: Smoothed,
    channels: usize,
    rate: f64,
}

/// A mixer producing `channels` interleaved channels at `rate`.
pub fn mixer(channels: ChannelCount, rate: SampleRate) -> (Mixer, MixerOutput) {
    let (tx, rx) = channel();
    let (bus_tx, bus_rx) = channel();
    let ch = usize::from(channels.get());
    let (buses, renders) = MixBuses::with_builtins(Some(bus_tx), ch, rate.get());
    let output_volume = buses.output_volume_param();
    let output_gain = Smoothed::new(output_volume.get());
    (
        Mixer {
            new_voices: tx,
            buses,
        },
        MixerOutput {
            new_voices: rx,
            new_buses: bus_rx,
            voices: Vec::new(),
            buses: renders,
            scratch: vec![0.0; MAX_BLOCK_FRAMES * ch.max(1)],
            limiter: Limiter::fixed(MASTER_LIMITER_THRESHOLD_DB, MASTER_LIMITER_RELEASE_MS),
            output_volume,
            output_gain,
            channels: ch,
            rate: f64::from(rate.get()),
        },
    )
}

/// Initial state of a sound started with [`Mixer::play`].
#[derive(Debug, Clone)]
pub struct VoiceSettings {
    pub volume: f32,
    pub speed: f32,
    pub paused: bool,
    /// Bus the voice is mixed into.
    pub bus: BusId,
    /// Effects run on this voice alone, before its bus.
    pub fx: Option<FxChain>,
}

impl Default for VoiceSettings {
    fn default() -> Self {
        Self {
            volume: 1.0,
            speed: 1.0,
            paused: false,
            bus: BusId::default(),
            fx: None,
        }
    }
}

impl Mixer {
    /// Starts `source` with `settings` and returns its handle. Dropping the handle stops it.
    pub fn play(&self, source: Box<dyn Source + Send>, settings: VoiceSettings) -> Player {
        let mut voice = Voice::new(source);
        voice.volume = settings.volume;
        voice.speed = settings.speed;
        voice.paused = settings.paused;
        voice.bus = settings.bus;
        voice.fx = settings.fx;
        let voice = Arc::new(Mutex::new(voice));
        if self.new_voices.send(Arc::clone(&voice)).is_err()
            && let Ok(mut v) = voice.lock()
        {
            // The output is gone: nothing will ever play this.
            v.finished = true;
        }
        Player { voice }
    }

    /// The mix buses of this mixer.
    pub fn buses(&self) -> &MixBuses {
        &self.buses
    }
}

impl MixerOutput {
    /// Fills `out` (interleaved) with the mix of every playing sound.
    pub fn render(&mut self, out: &mut [f32]) {
        out.fill(0.0);
        // Buses first: a voice sent after its bus was created always finds it.
        while let Ok(bus) = self.new_buses.try_recv() {
            self.buses.push(bus);
        }
        while let Ok(voice) = self.new_voices.try_recv() {
            self.voices.push(voice);
        }
        let channels = self.channels.max(1);
        let usable = out.len() - out.len() % channels;
        let Some(out) = out.get_mut(..usable) else {
            return;
        };
        for block in out.chunks_mut(MAX_BLOCK_FRAMES * channels) {
            self.render_block(block, channels);
        }
    }

    /// Mixes one block (at most [`MAX_BLOCK_FRAMES`] frames) through the buses into `out`.
    fn render_block(&mut self, out: &mut [f32], channels: usize) {
        let n = out.len();
        let rate = self.rate;
        let rate_f32 = rate as f32;
        let inv_channels = 1.0 / channels.max(1) as f32;
        for bus in &mut self.buses {
            if let Some(buf) = bus.buf.get_mut(..n) {
                buf.fill(0.0);
            }
        }
        let buses = &mut self.buses;
        let Some(scratch) = self.scratch.get_mut(..n) else {
            return;
        };
        self.voices.retain(|voice| {
            let Ok(mut v) = voice.try_lock() else {
                // Held by the game thread for a moment: silent this buffer, kept.
                return true;
            };
            let idx = if v.bus.index() < buses.len() {
                v.bus.index()
            } else {
                BusId::MASTER.index()
            };
            let Some(target) = buses.get_mut(idx).and_then(|b| b.buf.get_mut(..n)) else {
                return !v.finished;
            };
            let with_fx = v.fx.as_ref().is_some_and(FxChain::is_active);
            if with_fx {
                scratch.fill(0.0);
                v.mix_into(scratch, channels, rate);
                if let Some(fx) = &v.fx {
                    fx.process(scratch, channels, rate_f32);
                }
                for (t, s) in target.iter_mut().zip(scratch.iter()) {
                    *t += *s;
                }
            } else {
                v.mix_into(target, channels, rate);
            }
            !v.finished
        });

        let Some((master, others)) = self.buses.split_first_mut() else {
            return;
        };
        let Some(master_buf) = master.buf.get_mut(..n) else {
            return;
        };
        for bus in others {
            let Some(buf) = bus.buf.get_mut(..n) else {
                continue;
            };
            bus.shared.fx().process(buf, channels, rate_f32);
            let target = bus.shared.volume();
            let mut tap = bus.shared.tap().writer();
            for (frame, mframe) in buf
                .chunks_exact(channels)
                .zip(master_buf.chunks_exact_mut(channels))
            {
                let g = bus.volume.next(target, rate_f32);
                let mut mono = 0.0;
                for (m, x) in mframe.iter_mut().zip(frame.iter()) {
                    *m += *x * g;
                    mono += *x;
                }
                tap.push(mono * g * inv_channels);
            }
        }
        master.shared.fx().process(master_buf, channels, rate_f32);
        let target = master.shared.volume();
        let user_target = self.output_volume.get();
        let mut tap = master.shared.tap().writer();
        for (oframe, mframe) in out
            .chunks_exact_mut(channels)
            .zip(master_buf.chunks_exact(channels))
        {
            let gm = master.volume.next(target, rate_f32);
            let g = gm * self.output_gain.next(user_target, rate_f32);
            let mut mono = 0.0;
            for (o, m) in oframe.iter_mut().zip(mframe.iter()) {
                *o = *m * g;
                mono += *m;
            }
            tap.push(mono * gm * inv_channels);
        }
        drop(tap);
        self.limiter.process(out, channels, rate_f32);
    }

    /// Sounds currently in the mix (tests).
    #[cfg(test)]
    pub(crate) fn voice_count(&self) -> usize {
        self.voices.len()
    }
}

/// Controls one sound started with [`Mixer::play`]. Dropping it stops the sound.
pub struct Player {
    voice: SharedVoice,
}

impl Player {
    fn lock(&self) -> MutexGuard<'_, Voice> {
        // A panic while holding the lock leaves only plain values behind: keep using them.
        self.voice
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn volume(&self) -> f32 {
        self.lock().volume
    }

    pub fn set_volume(&self, volume: f32) {
        self.lock().volume = volume;
    }

    pub fn speed(&self) -> f32 {
        self.lock().speed
    }

    pub fn set_speed(&self, speed: f32) {
        self.lock().speed = speed;
    }

    /// Moves the sound to another bus (takes effect from the next buffer).
    pub fn set_bus(&self, bus: BusId) {
        self.lock().bus = bus;
    }

    pub fn bus(&self) -> BusId {
        self.lock().bus
    }

    /// Replaces the effect chain of this sound; the old one is dropped on this thread.
    pub fn set_fx(&self, fx: Option<FxChain>) {
        let old = std::mem::replace(&mut self.lock().fx, fx);
        drop(old);
    }

    pub fn play(&self) {
        self.lock().paused = false;
    }

    pub fn pause(&self) {
        self.lock().paused = true;
    }

    pub fn is_paused(&self) -> bool {
        self.lock().paused
    }

    /// Ends the sound; it cannot be resumed.
    pub fn stop(&self) {
        self.lock().finished = true;
    }

    /// Whether the sound has ended (played to its end or stopped).
    pub fn empty(&self) -> bool {
        self.lock().finished
    }

    /// Position in the source (at speed 1), advanced as the output plays.
    pub fn get_pos(&self) -> Duration {
        let v = self.lock();
        Duration::from_secs_f64(v.frames_played as f64 / v.src_rate.max(1.0))
    }

    /// Seeks the source; playback continues from `pos`. An ended sound stays ended.
    pub fn try_seek(&self, pos: Duration) -> Result<(), SeekError> {
        let mut v = self.lock();
        v.source.try_seek(pos)?;
        v.frames_played = (pos.as_secs_f64() * v.src_rate).round() as u64;
        v.primed = false;
        v.source_done = false;
        Ok(())
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.lock().finished = true;
    }
}
