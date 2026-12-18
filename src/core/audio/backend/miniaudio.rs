//! miniaudio through `maudio-sys`: the playback device the mixer is pulled from, and the
//! WAV/MP3/FLAC/Ogg Vorbis decoder.
//!
//! Only the device and decoder APIs are used. Both structs are self-referential once
//! initialised (miniaudio keeps pointers into them), so they live in a `Box` that never moves
//! and are uninitialised in `Drop`.

use std::ffi::c_void;
use std::mem::MaybeUninit;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;
use std::sync::Mutex;
use std::time::Duration;

use super::source::{ChannelCount, SampleRate, SeekError, Source};
use super::vorbis_offset::Timeline;
use maudio_sys::ffi;

/// Channels the device is opened with; miniaudio converts to whatever the hardware uses.
pub(crate) const OUTPUT_CHANNELS: u16 = 2;

/// Fills one device buffer (interleaved `f32`, `OUTPUT_CHANNELS` channels).
pub(crate) type Render = Box<dyn FnMut(&mut [f32]) + Send>;

/// What the device callback runs: the mixer, set once the device rate is known.
struct CallbackState {
    render: Mutex<Option<Render>>,
}

/// Fills the device buffer from the mixer, or with silence when the mixer is busy or missing.
///
/// # Safety
/// Called by miniaudio on its audio thread with the device this crate initialised, whose
/// `pUserData` points to a live [`CallbackState`], and an `f32` output buffer of
/// `frame_count * OUTPUT_CHANNELS` samples.
unsafe extern "C" fn data_callback(
    device: *mut ffi::ma_device,
    output: *mut c_void,
    _input: *const c_void,
    frame_count: ffi::ma_uint32,
) {
    if device.is_null() || output.is_null() {
        return;
    }
    let len = frame_count as usize * usize::from(OUTPUT_CHANNELS);
    // SAFETY: miniaudio hands an output buffer of `frame_count` frames in the format the
    // device was opened with (f32, `OUTPUT_CHANNELS` channels), valid for this call.
    let out = unsafe { std::slice::from_raw_parts_mut(output.cast::<f32>(), len) };
    // SAFETY: `pUserData` was set to a `CallbackState` that `MiniaudioOutput` keeps alive
    // until after `ma_device_uninit`, which waits for the callback to return.
    let state = unsafe { &*(*device).pUserData.cast::<CallbackState>() };
    // A panic must not unwind into C; the buffer is then left silent.
    let filled = catch_unwind(AssertUnwindSafe(|| {
        let Ok(mut guard) = state.render.try_lock() else {
            return false;
        };
        let Some(render) = guard.as_mut() else {
            return false;
        };
        render(out);
        true
    }));
    if !matches!(filled, Ok(true)) {
        out.fill(0.0);
    }
}

/// An open, started miniaudio playback device.
pub(crate) struct MiniaudioOutput {
    /// `None` only after a reopen failed both ways (then nothing plays).
    device: Option<Box<MaybeUninit<ffi::ma_device>>>,
    /// The context the device was opened in when it is not the default one (null backend).
    context: Option<Box<MaybeUninit<ffi::ma_context>>>,
    state: Box<CallbackState>,
    sample_rate: u32,
    buffer: DeviceBuffer,
}

// SAFETY: the device and context are only touched here at init and in `Drop`
// (`ma_device_uninit` / `ma_context_uninit`, which miniaudio allows from any thread); the
// callback state is behind a `Mutex`.
unsafe impl Send for MiniaudioOutput {}
// SAFETY: no `&self` method touches the device or context; see `Send`.
unsafe impl Sync for MiniaudioOutput {}

/// Initialises a playback device in `context` (null: miniaudio picks the platform backend).
/// `period_ms` 0 keeps miniaudio's default buffer; otherwise asks for two periods of that
/// length (backends may round it). `sample_rate` 0 opens at the device's native rate.
fn init_device(
    context: *mut ffi::ma_context,
    state: &CallbackState,
    period_ms: u32,
    sample_rate: u32,
) -> Result<Box<MaybeUninit<ffi::ma_device>>, ffi::ma_result> {
    let mut device: Box<MaybeUninit<ffi::ma_device>> = Box::new_uninit();
    // SAFETY: plain value constructor.
    let mut config =
        unsafe { ffi::ma_device_config_init(ffi::ma_device_type_ma_device_type_playback) };
    config.playback.format = ffi::ma_format_ma_format_f32;
    config.playback.channels = u32::from(OUTPUT_CHANNELS);
    config.sampleRate = sample_rate;
    if period_ms > 0 {
        config.periodSizeInMilliseconds = period_ms;
        config.periods = 2;
        config.performanceProfile = ffi::ma_performance_profile_ma_performance_profile_low_latency;
    }
    config.dataCallback = Some(data_callback);
    config.pUserData = ptr::from_ref::<CallbackState>(state).cast_mut().cast();
    // SAFETY: `config` is initialised; `device` is boxed storage that stays at this address for
    // the device's lifetime; `context` is null or an initialised context that outlives it.
    let result = unsafe { ffi::ma_device_init(context, &config, device.as_mut_ptr()) };
    if result == ffi::ma_result_MA_SUCCESS {
        Ok(device)
    } else {
        Err(result)
    }
}

/// A context with only miniaudio's null backend: a device that consumes audio in real time
/// without hardware.
fn init_null_context() -> Result<Box<MaybeUninit<ffi::ma_context>>, ffi::ma_result> {
    let mut context: Box<MaybeUninit<ffi::ma_context>> = Box::new_uninit();
    let backends = [ffi::ma_backend_ma_backend_null];
    // SAFETY: `backends` holds one valid backend id; a null config means defaults; `context` is
    // boxed storage that stays in place.
    let result = unsafe {
        ffi::ma_context_init(
            backends.as_ptr(),
            backends.len() as u32,
            ptr::null(),
            context.as_mut_ptr(),
        )
    };
    if result == ffi::ma_result_MA_SUCCESS {
        Ok(context)
    } else {
        Err(result)
    }
}

/// Buffer the device was opened with, as miniaudio reports it after `ma_device_init`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DeviceBuffer {
    pub period_frames: u32,
    pub periods: u32,
    pub sample_rate: u32,
}

impl DeviceBuffer {
    /// Length of one period in milliseconds (the granularity of the mixer callback).
    pub(crate) fn period_ms(self) -> f64 {
        if self.sample_rate == 0 {
            return 0.0;
        }
        f64::from(self.period_frames) * 1000.0 / f64::from(self.sample_rate)
    }

    /// Length of the whole device buffer in milliseconds: an upper bound of the output
    /// latency the engine adds before the operating system's own mixer.
    pub(crate) fn buffer_ms(self) -> f64 {
        self.period_ms() * f64::from(self.periods)
    }
}

/// Logs the backend, device and buffer the default device was opened with.
fn log_device_buffer(device: &MaybeUninit<ffi::ma_device>) -> DeviceBuffer {
    // SAFETY: called only after `ma_device_init` succeeded, so the device and its context
    // pointer are initialised; `ma_get_backend_name` returns a static C string or null.
    let (buffer, backend, name) = unsafe {
        let dev = device.assume_init_ref();
        let pb = &dev.playback;
        let backend = if dev.pContext.is_null() {
            String::from("unknown")
        } else {
            let ptr = ffi::ma_get_backend_name((*dev.pContext).backend);
            if ptr.is_null() {
                String::from("unknown")
            } else {
                std::ffi::CStr::from_ptr(ptr).to_string_lossy().into_owned()
            }
        };
        let name = std::ffi::CStr::from_bytes_until_nul(std::slice::from_raw_parts(
            pb.name.as_ptr().cast::<u8>(),
            pb.name.len(),
        ))
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
        (
            DeviceBuffer {
                period_frames: pb.internalPeriodSizeInFrames,
                periods: pb.internalPeriods,
                sample_rate: pb.internalSampleRate,
            },
            backend,
            name,
        )
    };
    bevy::log::info!(
        "Audio output: {backend} \"{name}\" at {} Hz, {} frames x {} periods \
         ({:.1} ms per period, {:.1} ms buffer)",
        buffer.sample_rate,
        buffer.period_frames,
        buffer.periods,
        buffer.period_ms(),
        buffer.buffer_ms(),
    );
    buffer
}

impl MiniaudioOutput {
    /// Opens the default playback device at its native rate and starts pulling samples from
    /// the mixer `make_render` builds for that rate. Without a usable device (no sound card,
    /// CI), falls back to miniaudio's null device so playback still advances in real time.
    pub(crate) fn open<F>(period_ms: u32, make_render: F) -> Result<Self, String>
    where
        F: FnOnce(u32) -> Render,
    {
        Self::open_in(true, period_ms, make_render)
    }

    /// The null-device fallback of [`open`](Self::open), opened directly.
    #[cfg(test)]
    pub(crate) fn open_null<F>(make_render: F) -> Result<Self, String>
    where
        F: FnOnce(u32) -> Render,
    {
        Self::open_in(false, 0, make_render)
    }

    fn open_in<F>(try_default: bool, period_ms: u32, make_render: F) -> Result<Self, String>
    where
        F: FnOnce(u32) -> Render,
    {
        let state = Box::new(CallbackState {
            render: Mutex::new(None),
        });
        let default = if try_default {
            // A buffer the backend refuses falls back to its default one.
            init_device(ptr::null_mut(), &state, period_ms, 0)
                .or_else(|_| init_device(ptr::null_mut(), &state, 0, 0))
        } else {
            Err(ffi::ma_result_MA_NO_BACKEND)
        };
        let (device, context) = match default {
            Ok(device) => (device, None),
            Err(default_err) => {
                let mut context = init_null_context()
                    .map_err(|err| format!("no audio device ({default_err}, null: {err})"))?;
                match init_device(context.as_mut_ptr(), &state, 0, 0) {
                    Ok(device) => {
                        bevy::log::warn!(
                            "No audio device ({default_err}); playing through the null device."
                        );
                        (device, Some(context))
                    }
                    Err(err) => {
                        // SAFETY: initialised above, no device uses it.
                        unsafe { ffi::ma_context_uninit(context.as_mut_ptr()) };
                        return Err(format!("no audio device ({default_err}, null: {err})"));
                    }
                }
            }
        };
        // SAFETY: `init_device` succeeded, so the device is initialised.
        let sample_rate = unsafe { (*device.as_ptr()).sampleRate };
        let buffer = log_device_buffer(&device);
        let mut output = Self {
            device: Some(device),
            context,
            state,
            sample_rate,
            buffer,
        };
        if let Ok(mut render) = output.state.render.lock() {
            *render = Some(make_render(sample_rate));
        }
        output.start()?;
        Ok(output)
    }

    fn start(&mut self) -> Result<(), String> {
        let Some(device) = self.device.as_mut() else {
            return Err("no audio device".to_string());
        };
        // SAFETY: the device is initialised and not started.
        let result = unsafe { ffi::ma_device_start(device.as_mut_ptr()) };
        if result == ffi::ma_result_MA_SUCCESS {
            Ok(())
        } else {
            Err(format!("ma_device_start failed ({result})"))
        }
    }

    /// Closes the device and opens it again with periods of `period_ms` (0: the default),
    /// at the same sample rate, playing the same mixer: sounds keep playing after a short gap.
    /// A buffer the backend refuses falls back to its default one.
    pub(crate) fn reopen(&mut self, period_ms: u32) -> Result<(), String> {
        if let Some(mut old) = self.device.take() {
            // SAFETY: initialised; uninit stops it and waits for the callback to return.
            unsafe { ffi::ma_device_uninit(old.as_mut_ptr()) };
        }
        let context = self
            .context
            .as_mut()
            .map_or(ptr::null_mut(), |c| c.as_mut_ptr());
        let device = init_device(context, &self.state, period_ms, self.sample_rate)
            .or_else(|_| init_device(context, &self.state, 0, self.sample_rate))
            .map_err(|err| format!("cannot reopen the audio device ({err})"))?;
        self.buffer = log_device_buffer(&device);
        self.device = Some(device);
        self.start()
    }

    pub(crate) fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    /// Time from when the mixer renders a frame until the device plays it, in seconds: the
    /// device buffer minus half a period (the callback refills one period at a time).
    pub(crate) fn output_latency_s(&self) -> f64 {
        let period_s = self.buffer.period_ms() / 1000.0;
        (self.buffer.buffer_ms() / 1000.0 - period_s * 0.5).max(0.0)
    }
}

impl Drop for MiniaudioOutput {
    fn drop(&mut self) {
        if let Some(device) = self.device.as_mut() {
            // SAFETY: a device held here is initialised; uninit stops it and waits for the
            // callback, so `state` outlives every callback.
            unsafe { ffi::ma_device_uninit(device.as_mut_ptr()) };
        }
        if let Some(context) = self.context.as_mut() {
            // SAFETY: initialised in `open`; its only device was uninitialised just above.
            unsafe { ffi::ma_context_uninit(context.as_mut_ptr()) };
        }
    }
}

/// Frames decoded per `ma_decoder_read_pcm_frames` call.
const DECODE_CHUNK_FRAMES: usize = 1024;

/// A WAV, MP3, FLAC or Ogg Vorbis stream decoded by miniaudio from memory, as an `f32` source
/// at the file's own channel count and rate.
pub(crate) struct MiniaudioDecoder {
    decoder: Box<MaybeUninit<ffi::ma_decoder>>,
    /// The encoded file; miniaudio reads it in place, so it must outlive `decoder`.
    bytes: std::sync::Arc<[u8]>,
    channels: ChannelCount,
    sample_rate: SampleRate,
    total_frames: Option<u64>,
    /// Ogg Vorbis granule numbering (see `vorbis_offset`): seeks and the length are shifted by
    /// its offset so they match sequential decoding.
    vorbis: Option<Timeline>,
    buf: Vec<f32>,
    buf_pos: usize,
    eof: bool,
}

// SAFETY: the decoder is owned exclusively and only used through `&mut self`; miniaudio
// decoders have no thread affinity.
unsafe impl Send for MiniaudioDecoder {}

impl MiniaudioDecoder {
    /// Opens `bytes` with miniaudio's built-in decoders; `None` if no decoder recognises it.
    pub(crate) fn open(bytes: std::sync::Arc<[u8]>) -> Option<Self> {
        if bytes.is_empty() {
            return None;
        }
        let vorbis = if bytes.starts_with(b"OggS") {
            super::vorbis_offset::timeline(&bytes).filter(|t| t.offset != 0)
        } else {
            None
        };
        let frame_offset = vorbis.map_or(0, |t| t.offset);
        let mut decoder: Box<MaybeUninit<ffi::ma_decoder>> = Box::new_uninit();
        // SAFETY: plain value constructor; 0 channels / 0 rate keep the file's own.
        let config = unsafe { ffi::ma_decoder_config_init(ffi::ma_format_ma_format_f32, 0, 0) };
        // SAFETY: `bytes` is kept alive in `Self` and never moves (it is an `Arc<[u8]>`);
        // `decoder` is boxed storage that stays in place.
        let result = unsafe {
            ffi::ma_decoder_init_memory(
                bytes.as_ptr().cast(),
                bytes.len(),
                &config,
                decoder.as_mut_ptr(),
            )
        };
        if result != ffi::ma_result_MA_SUCCESS {
            return None;
        }
        let mut format: ffi::ma_format = 0;
        let mut channels: ffi::ma_uint32 = 0;
        let mut rate: ffi::ma_uint32 = 0;
        // SAFETY: the decoder is initialised; the channel map is not requested.
        let result = unsafe {
            ffi::ma_decoder_get_data_format(
                decoder.as_mut_ptr(),
                &mut format,
                &mut channels,
                &mut rate,
                ptr::null_mut(),
                0,
            )
        };
        let mut total: ffi::ma_uint64 = 0;
        // SAFETY: the decoder is initialised.
        let length_ok =
            unsafe { ffi::ma_decoder_get_length_in_pcm_frames(decoder.as_mut_ptr(), &mut total) }
                == ffi::ma_result_MA_SUCCESS;
        let channels = u16::try_from(channels).ok().and_then(ChannelCount::new);
        let sample_rate = SampleRate::new(rate);
        let (Some(channels), Some(sample_rate)) = (channels, sample_rate) else {
            // SAFETY: initialised above and not used afterwards.
            unsafe { ffi::ma_decoder_uninit(decoder.as_mut_ptr()) };
            return None;
        };
        if result != ffi::ma_result_MA_SUCCESS || format != ffi::ma_format_ma_format_f32 {
            // SAFETY: initialised above and not used afterwards.
            unsafe { ffi::ma_decoder_uninit(decoder.as_mut_ptr()) };
            return None;
        }
        Some(Self {
            decoder,
            bytes,
            channels,
            sample_rate,
            total_frames: (length_ok && total > 0)
                .then(|| total.saturating_add_signed(-frame_offset))
                .filter(|&t| t > 0),
            vorbis,
            buf: Vec::with_capacity(DECODE_CHUNK_FRAMES * usize::from(channels.get())),
            buf_pos: 0,
            eof: false,
        })
    }

    fn refill(&mut self) {
        let ch = usize::from(self.channels.get());
        self.buf.resize(DECODE_CHUNK_FRAMES * ch, 0.0);
        let mut read: ffi::ma_uint64 = 0;
        // SAFETY: the decoder is initialised; `buf` holds `DECODE_CHUNK_FRAMES` frames of
        // `ch` f32 samples, the output format the decoder was opened with.
        let result = unsafe {
            ffi::ma_decoder_read_pcm_frames(
                self.decoder.as_mut_ptr(),
                self.buf.as_mut_ptr().cast(),
                DECODE_CHUNK_FRAMES as u64,
                &mut read,
            )
        };
        let frames = usize::try_from(read).unwrap_or(0).min(DECODE_CHUNK_FRAMES);
        self.buf.truncate(frames * ch);
        self.buf_pos = 0;
        if frames == 0 || (result != ffi::ma_result_MA_SUCCESS && frames < DECODE_CHUNK_FRAMES) {
            self.eof = frames == 0;
        }
    }

    /// Length in frames, when the format reports it.
    pub(crate) fn total_frames(&self) -> Option<u64> {
        self.total_frames
    }

    /// Moves to source frame `frame`; the next sample is that frame's first channel.
    pub(crate) fn seek_to_frame(&mut self, frame: u64) -> bool {
        let target = match self.vorbis {
            Some(t) => {
                let granule = frame.saturating_add_signed(t.offset);
                if granule <= t.start_region {
                    // stb_vorbis would count this one from the start, unshifted: do it here.
                    return self.restart_and_skip(frame);
                }
                granule
            }
            None => frame,
        };
        // SAFETY: the decoder is initialised.
        let ok = unsafe { ffi::ma_decoder_seek_to_pcm_frame(self.decoder.as_mut_ptr(), target) }
            == ffi::ma_result_MA_SUCCESS;
        if ok {
            self.buf.clear();
            self.buf_pos = 0;
            self.eof = false;
        }
        ok
    }

    /// Reopens the decoder at the first frame and decodes and discards `frames` frames.
    fn restart_and_skip(&mut self, frames: u64) -> bool {
        let mut fresh: Box<MaybeUninit<ffi::ma_decoder>> = Box::new_uninit();
        // SAFETY: plain value constructor; 0 channels / 0 rate keep the file's own.
        let config = unsafe { ffi::ma_decoder_config_init(ffi::ma_format_ma_format_f32, 0, 0) };
        // SAFETY: as in `open`: `bytes` outlives the decoder and `fresh` is boxed storage.
        let result = unsafe {
            ffi::ma_decoder_init_memory(
                self.bytes.as_ptr().cast(),
                self.bytes.len(),
                &config,
                fresh.as_mut_ptr(),
            )
        };
        if result != ffi::ma_result_MA_SUCCESS {
            return false;
        }
        let mut old = std::mem::replace(&mut self.decoder, fresh);
        // SAFETY: `old` was initialised and is no longer used.
        unsafe { ffi::ma_decoder_uninit(old.as_mut_ptr()) };
        self.buf.clear();
        self.buf_pos = 0;
        self.eof = false;
        let ch = usize::from(self.channels.get());
        let mut left = frames;
        while left > 0 {
            let chunk = left.min(DECODE_CHUNK_FRAMES as u64);
            self.buf.resize(DECODE_CHUNK_FRAMES * ch, 0.0);
            let mut read: ffi::ma_uint64 = 0;
            // SAFETY: the decoder is initialised; `buf` holds `DECODE_CHUNK_FRAMES >= chunk`
            // frames of `ch` f32 samples.
            unsafe {
                ffi::ma_decoder_read_pcm_frames(
                    self.decoder.as_mut_ptr(),
                    self.buf.as_mut_ptr().cast(),
                    chunk,
                    &mut read,
                )
            };
            if read == 0 {
                self.eof = true;
                break;
            }
            left = left.saturating_sub(read);
        }
        self.buf.clear();
        true
    }
}

impl Drop for MiniaudioDecoder {
    fn drop(&mut self) {
        // SAFETY: `Self` only exists for a successfully initialised decoder.
        unsafe { ffi::ma_decoder_uninit(self.decoder.as_mut_ptr()) };
    }
}

impl Iterator for MiniaudioDecoder {
    type Item = super::source::Sample;

    fn next(&mut self) -> Option<Self::Item> {
        if self.buf_pos >= self.buf.len() {
            if self.eof {
                return None;
            }
            self.refill();
            if self.buf.is_empty() {
                self.eof = true;
                return None;
            }
        }
        let sample = self.buf.get(self.buf_pos).copied();
        self.buf_pos += 1;
        sample
    }
}

impl Source for MiniaudioDecoder {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        self.channels
    }

    fn sample_rate(&self) -> SampleRate {
        self.sample_rate
    }

    fn total_duration(&self) -> Option<Duration> {
        self.total_frames
            .map(|f| Duration::from_secs_f64(f as f64 / f64::from(self.sample_rate.get())))
    }

    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        let frame = (pos.as_secs_f64() * f64::from(self.sample_rate.get())).round() as u64;
        let frame = self.total_frames.map_or(frame, |t| frame.min(t));
        if self.seek_to_frame(frame) {
            Ok(())
        } else {
            Err(SeekError::NotSupported {
                underlying_source: "miniaudio decoder",
            })
        }
    }
}
