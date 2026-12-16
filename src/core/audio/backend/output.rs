//! The mixer the output device pulls from, and the [`Player`] handle that controls one sound.
//!
//! Each sound is a voice: a [`Source`] converted on the fly to the output format (channel
//! mapping and linear-interpolation resampling, which also implements playback speed), with
//! its volume, speed, pause and stop state. The game thread starts voices through [`Mixer`]
//! (a channel, so the audio thread never waits for it) and controls them through [`Player`].
//! The audio thread renders with [`MixerOutput::render`]; it only `try_lock`s a voice, so a
//! game-thread call that holds one (a seek) costs that voice one buffer of silence, never a
//! blocked audio thread.

use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use super::source::{ChannelCount, SampleRate, SeekError, Source};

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

/// Game-side handle of the mix: starts sounds.
#[derive(Clone)]
pub struct Mixer {
    new_voices: Sender<SharedVoice>,
}

/// Audio-thread side of the mix.
pub struct MixerOutput {
    new_voices: Receiver<SharedVoice>,
    voices: Vec<SharedVoice>,
    channels: usize,
    rate: f64,
}

/// A mixer producing `channels` interleaved channels at `rate`.
pub fn mixer(channels: ChannelCount, rate: SampleRate) -> (Mixer, MixerOutput) {
    let (tx, rx) = channel();
    (
        Mixer { new_voices: tx },
        MixerOutput {
            new_voices: rx,
            voices: Vec::new(),
            channels: usize::from(channels.get()),
            rate: f64::from(rate.get()),
        },
    )
}

/// Initial state of a sound started with [`Mixer::play`].
#[derive(Debug, Clone, Copy)]
pub struct VoiceSettings {
    pub volume: f32,
    pub speed: f32,
    pub paused: bool,
}

impl Default for VoiceSettings {
    fn default() -> Self {
        Self {
            volume: 1.0,
            speed: 1.0,
            paused: false,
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
        let voice = Arc::new(Mutex::new(voice));
        if self.new_voices.send(Arc::clone(&voice)).is_err()
            && let Ok(mut v) = voice.lock()
        {
            // The output is gone: nothing will ever play this.
            v.finished = true;
        }
        Player { voice }
    }
}

impl MixerOutput {
    /// Fills `out` (interleaved) with the mix of every playing sound.
    pub fn render(&mut self, out: &mut [f32]) {
        out.fill(0.0);
        while let Ok(voice) = self.new_voices.try_recv() {
            self.voices.push(voice);
        }
        let channels = self.channels.max(1);
        let usable = out.len() - out.len() % channels;
        let Some(out) = out.get_mut(..usable) else {
            return;
        };
        self.voices.retain(|voice| {
            let Ok(mut v) = voice.try_lock() else {
                // Held by the game thread for a moment: silent this buffer, kept.
                return true;
            };
            v.mix_into(out, channels, self.rate);
            !v.finished
        });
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
