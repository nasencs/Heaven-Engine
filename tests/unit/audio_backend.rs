//! `core::audio::backend`: format detection, the decoders (opus-pure for Opus, miniaudio for
//! Ogg Vorbis/WAV/MP3/FLAC), the mixer and the ECS playback layer that replaces `bevy_audio`.

use std::time::Duration;

use bevy::prelude::*;
use opus_pure::{Application, MAX_PACKET_BYTES, OggOpusWriter, OpusEncoder, OpusHead};

use crate::core::audio::LoopingAudio;
use crate::core::audio::backend::output::{MixerOutput, VoiceSettings, mixer};
use crate::core::audio::backend::prelude::*;
use crate::core::audio::backend::{
    AddAudioSource, AudioDecoder, AudioFormat, AudioOutput, AudioPlugin, ChannelCount, Repeat,
    SampleRate, SeekError, Source, detect_format,
};

const VORBIS_FILE: &str = "assets/ui/main-menu/confirm-menu.ogg";

fn source(bytes: Vec<u8>) -> AudioSource {
    AudioSource {
        bytes: bytes.into(),
    }
}

fn sine(frames: usize, channels: usize, rate: u32, amplitude: f32) -> Vec<f32> {
    (0..frames)
        .flat_map(|i| {
            let t = i as f32 / rate as f32;
            let v = amplitude * (std::f32::consts::TAU * 440.0 * t).sin();
            std::iter::repeat_n(v, channels)
        })
        .collect()
}

/// A 16-bit PCM WAV file of `samples` (interleaved).
fn wav_bytes(samples: &[i16], channels: u16, rate: u32) -> Vec<u8> {
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + samples.len() * 2);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&rate.to_le_bytes());
    out.extend_from_slice(&(rate * u32::from(channels) * 2).to_le_bytes());
    out.extend_from_slice(&(channels * 2).to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    out
}

fn wav_ramp(frames: usize, channels: u16, rate: u32) -> (Vec<i16>, Vec<u8>) {
    let samples: Vec<i16> = (0..frames * usize::from(channels))
        .map(|i| (((i * 37) % 60_000) as i32 - 30_000) as i16)
        .collect();
    let bytes = wav_bytes(&samples, channels, rate);
    (samples, bytes)
}

/// `pcm` (mono, 48 kHz) encoded as an Ogg Opus file in 20 ms packets.
fn opus_bytes(pcm: &[f32]) -> Vec<u8> {
    const RATE: i32 = 48_000;
    const FRAME: usize = 960;
    let mut encoder = OpusEncoder::new(RATE, 1, Application::Audio).expect("opus encoder");
    let head = OpusHead::for_encoder(&encoder, RATE as u32);
    let mut writer = OggOpusWriter::new(Vec::new(), head).expect("ogg opus writer");
    let mut packet = vec![0u8; MAX_PACKET_BYTES];
    for block in pcm.as_chunks::<FRAME>().0 {
        let n = encoder.encode(block, FRAME, &mut packet).expect("encode");
        writer.write_packet(&packet[..n]).expect("write packet");
    }
    writer.finish().expect("finish ogg opus")
}

fn rms(samples: &[f32]) -> f32 {
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len().max(1) as f32).sqrt()
}

#[test]
fn formats_are_detected_from_content_not_extension() {
    let vorbis = std::fs::read(VORBIS_FILE).expect("versioned vorbis asset");
    assert_eq!(detect_format(&vorbis), AudioFormat::OggVorbis);
    let opus = opus_bytes(&sine(9_600, 1, 48_000, 0.5));
    assert_eq!(detect_format(&opus), AudioFormat::OggOpus);
    let (_, wav) = wav_ramp(100, 2, 22_050);
    assert_eq!(detect_format(&wav), AudioFormat::Other);
}

#[test]
fn miniaudio_decodes_wav_exactly_and_seeks_natively() {
    let (samples, bytes) = wav_ramp(5_000, 2, 22_050);
    let src = source(bytes);
    let decoder = AudioDecoder::try_new(&src).expect("miniaudio opens 16-bit PCM WAV");
    assert_eq!(decoder.format(), Some(AudioFormat::Other));
    assert_eq!(decoder.channels().get(), 2);
    assert_eq!(decoder.sample_rate().get(), 22_050);
    let decoded: Vec<f32> = decoder.collect();
    assert_eq!(decoded.len(), samples.len());
    for (i, (got, want)) in decoded.iter().zip(&samples).enumerate() {
        let want = f32::from(*want) / 32768.0;
        assert!((got - want).abs() < 1e-4, "sample {i}: {got} vs {want}");
    }

    let mut seeking = AudioDecoder::new(&src);
    assert!(seeking.seek_to_frame(3_000), "WAV seeks natively");
    let after: Vec<f32> = seeking.by_ref().take(10).collect();
    assert_eq!(after, decoded[6_000..6_010]);
    // Seeking backwards after reading works too.
    seeking.try_seek(Duration::ZERO).expect("seek to start");
    assert_eq!(seeking.next(), decoded.first().copied());
}

#[test]
fn opus_decodes_at_48_khz_with_pre_skip_trimmed_and_seeks() {
    let pcm = sine(24_000, 1, 48_000, 0.5);
    let src = source(opus_bytes(&pcm));
    let decoder = AudioDecoder::try_new(&src).expect("opus-pure opens Ogg Opus");
    assert_eq!(decoder.format(), Some(AudioFormat::OggOpus));
    assert_eq!(decoder.channels().get(), 1);
    assert_eq!(decoder.sample_rate().get(), 48_000);
    let decoded: Vec<f32> = decoder.collect();
    // The last granule covers the 25 packets; the encoder delay (pre-skip) is cut from the front.
    assert!(
        (23_000..=24_000).contains(&decoded.len()),
        "decoded {} samples",
        decoded.len()
    );
    let level = rms(&decoded[2_000..20_000]);
    assert!(
        (0.3..0.4).contains(&level),
        "a 0.5 sine has RMS ~0.354, got {level}"
    );

    let mut seeking = AudioDecoder::new(&src);
    let _ = seeking.by_ref().take(15_000).count();
    assert!(seeking.seek_to_frame(10_000), "Opus seeks");
    let after: Vec<f32> = seeking.by_ref().take(64).collect();
    assert_eq!(
        after,
        decoded[10_000..10_064],
        "seek is sample exact (backwards)"
    );
    assert!(seeking.seek_to_frame(12_000));
    let after: Vec<f32> = seeking.take(64).collect();
    assert_eq!(
        after,
        decoded[12_000..12_064],
        "seek is sample exact (forwards)"
    );
}

#[test]
fn vorbis_decodes_through_miniaudio_and_seeks_natively() {
    let src = source(std::fs::read(VORBIS_FILE).expect("versioned vorbis asset"));
    let decoder = AudioDecoder::try_new(&src).expect("miniaudio (stb_vorbis) opens Vorbis");
    assert_eq!(decoder.format(), Some(AudioFormat::OggVorbis));
    let channels = usize::from(decoder.channels().get());
    let total = decoder.total_frames().expect("Vorbis reports its length");
    let decoded: Vec<f32> = decoder.collect();
    assert_eq!(decoded.len() as u64, total * channels as u64);

    let mut seeking = AudioDecoder::new(&src);
    let _ = seeking.by_ref().take(decoded.len() / 2).count();
    for frame in [total / 3, total / 10, total - 50] {
        assert!(seeking.seek_to_frame(frame), "seek to {frame}");
        let from = frame as usize * channels;
        let got: Vec<f32> = seeking.by_ref().take(32).collect();
        let to = (from + 32).min(decoded.len());
        assert_eq!(got, decoded[from..to], "seek to {frame} is sample exact");
    }
}

#[test]
fn undecodable_data_is_rejected_or_plays_as_silence() {
    let junk = source(b"definitely not audio, just some bytes".to_vec());
    assert!(AudioDecoder::try_new(&junk).is_none());
    assert_eq!(AudioDecoder::new(&junk).count(), 0);
    let broken_ogg = source(b"OggS\0\x02 not really an ogg stream".to_vec());
    assert!(AudioDecoder::try_new(&broken_ogg).is_none());
    assert!(AudioDecoder::try_new(&source(Vec::new())).is_none());
}

#[test]
fn looping_audio_loops_opus_and_wav() {
    let opus = source(opus_bytes(&sine(9_600, 1, 48_000, 0.5)));
    let pass = opus.decoder().count();
    let looping = LoopingAudio::from_audio_source(opus).expect("opus loops");
    let mut decoder = looping.decoder();
    let first: Vec<f32> = decoder.by_ref().take(pass).collect();
    let second: Vec<f32> = decoder.by_ref().take(pass).collect();
    assert_eq!(first.len(), pass);
    assert_eq!(first, second, "the second pass repeats the first");

    let (_, wav) = wav_ramp(1_000, 1, 8_000);
    let looping = LoopingAudio::from_audio_source(source(wav)).expect("wav loops");
    let mut decoder = looping.decoder();
    assert_eq!(decoder.by_ref().take(2_500).count(), 2_500);
    // Seeking past the end wraps around the loop.
    decoder
        .try_seek(Duration::from_millis(125 + 1_000 * 1_000 / 8_000))
        .expect("seek");
    let wrapped = decoder.next();
    let mut fresh = looping.decoder();
    fresh.try_seek(Duration::from_millis(125)).expect("seek");
    assert_eq!(wrapped, fresh.next());
}

fn headless_app() -> (App, MixerOutput) {
    let (mixer, output) = mixer(
        ChannelCount::new(2).expect("2 channels"),
        SampleRate::new(48_000).expect("48 kHz"),
    );
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .add_plugins(AudioPlugin {
            without_device: true,
            ..Default::default()
        })
        .insert_resource(AudioOutput::with_mixer(mixer));
    (app, output)
}

#[test]
fn players_start_with_their_settings_and_despawn_when_finished() {
    let (mut app, mut output) = headless_app();
    let (_, wav) = wav_ramp(480, 2, 48_000);
    let handle = app
        .world_mut()
        .resource_mut::<Assets<AudioSource>>()
        .add(source(wav));
    let once = app
        .world_mut()
        .spawn((
            AudioPlayer::new(handle.clone()),
            PlaybackSettings {
                volume: Volume::Linear(0.5),
                speed: 1.5,
                paused: true,
                ..PlaybackSettings::ONCE
            },
        ))
        .id();
    let despawn = app
        .world_mut()
        .spawn((AudioPlayer::new(handle), PlaybackSettings::DESPAWN))
        .id();
    app.update();

    let sink = app.world().get::<AudioSink>(once).expect("sink inserted");
    assert!(sink.is_paused());
    assert_eq!(sink.volume(), Volume::Linear(0.5));
    assert!((sink.speed() - 1.5).abs() < f32::EPSILON);
    assert!(app.world().get::<AudioSink>(despawn).is_some());

    // Play the mix through: the DESPAWN sound (10 ms) ends, the paused one does not.
    let mut buf = vec![0.0f32; 48_000];
    output.render(&mut buf);
    let played = buf.iter().filter(|s| **s != 0.0).count();
    assert!(played > 0, "the unpaused sound reached the mixer");
    app.update();
    assert!(app.world().get_entity(despawn).is_err(), "despawned at end");
    let sink = app
        .world()
        .get::<AudioSink>(once)
        .expect("ONCE keeps its sink");
    assert!(!sink.empty(), "paused sound has not played");
}

#[test]
fn players_can_start_part_way_through() {
    let (mut app, _output) = headless_app();
    let (_, wav) = wav_ramp(4_800, 2, 48_000);
    let handle = app
        .world_mut()
        .resource_mut::<Assets<AudioSource>>()
        .add(source(wav));
    let started = |app: &mut App, start_position, paused| {
        let id = app
            .world_mut()
            .spawn((
                AudioPlayer::new(handle.clone()),
                PlaybackSettings {
                    start_position,
                    paused,
                    ..PlaybackSettings::ONCE
                },
            ))
            .id();
        app.update();
        let sink = app.world().get::<AudioSink>(id).expect("sink inserted");
        (sink.position(), sink.is_paused())
    };
    let (pos, paused) = started(&mut app, Some(std::time::Duration::from_millis(50)), false);
    assert_eq!(pos, std::time::Duration::from_millis(50));
    assert!(!paused, "seeking does not leave the sound paused");
    let (pos, paused) = started(&mut app, Some(std::time::Duration::from_millis(20)), true);
    assert_eq!(pos, std::time::Duration::from_millis(20));
    assert!(paused);
    let (pos, _) = started(&mut app, None, false);
    assert_eq!(pos, std::time::Duration::ZERO);
}

#[test]
fn mute_keeps_the_volume_to_restore() {
    let (mut app, _output) = headless_app();
    let (_, wav) = wav_ramp(480, 1, 48_000);
    let handle = app
        .world_mut()
        .resource_mut::<Assets<AudioSource>>()
        .add(source(wav));
    let entity = app
        .world_mut()
        .spawn((
            AudioPlayer::new(handle),
            PlaybackSettings {
                muted: true,
                volume: Volume::Linear(0.25),
                ..PlaybackSettings::LOOP
            },
        ))
        .id();
    app.update();
    let mut sink = app
        .world_mut()
        .get_mut::<AudioSink>(entity)
        .expect("sink inserted");
    assert!(sink.is_muted());
    assert_eq!(sink.volume(), Volume::Linear(0.25));
    sink.unmute();
    assert!(!sink.is_muted());
    assert_eq!(sink.volume(), Volume::Linear(0.25));
}

#[test]
fn without_an_output_nothing_starts() {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .add_plugins(AudioPlugin {
            without_device: true,
            ..Default::default()
        })
        .add_audio_source::<LoopingAudio>();
    let (_, wav) = wav_ramp(480, 1, 48_000);
    let handle = app
        .world_mut()
        .resource_mut::<Assets<AudioSource>>()
        .add(source(wav));
    let entity = app.world_mut().spawn(AudioPlayer::new(handle)).id();
    app.update();
    assert!(app.world().get::<AudioSink>(entity).is_none());
}

#[test]
fn the_null_device_consumes_audio_in_real_time() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};

    let pulled = Arc::new(AtomicU64::new(0));
    let counter = Arc::clone(&pulled);
    let output = crate::core::audio::backend::MiniaudioOutput::open_null(move |_| {
        Box::new(move |out: &mut [f32]| {
            counter.fetch_add(out.len() as u64, Ordering::Relaxed);
            out.fill(0.0);
        })
    })
    .expect("miniaudio's null backend is always available");
    assert!(output.sample_rate() > 0);
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while pulled.load(Ordering::Relaxed) == 0 && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        pulled.load(Ordering::Relaxed) > 0,
        "the null device pulls samples"
    );
    drop(output);
}

#[test]
fn reopening_the_device_keeps_the_same_mixer_and_rate() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};

    let pulled = Arc::new(AtomicU64::new(0));
    let builds = Arc::new(AtomicU64::new(0));
    let (counter, built) = (Arc::clone(&pulled), Arc::clone(&builds));
    let mut output = crate::core::audio::backend::MiniaudioOutput::open_null(move |_| {
        built.fetch_add(1, Ordering::Relaxed);
        Box::new(move |out: &mut [f32]| {
            counter.fetch_add(out.len() as u64, Ordering::Relaxed);
            out.fill(0.0);
        })
    })
    .expect("null device");
    let rate = output.sample_rate();
    let wait_for_more = |from: u64| {
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while pulled.load(Ordering::Relaxed) <= from && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        pulled.load(Ordering::Relaxed) > from
    };
    assert!(wait_for_more(0));
    for period_ms in [10, 5, 0] {
        output.reopen(period_ms).expect("reopens");
        assert_eq!(output.sample_rate(), rate);
        let now = pulled.load(Ordering::Relaxed);
        assert!(wait_for_more(now), "the same render keeps being pulled");
        assert!(output.output_latency_s() >= 0.0);
    }
    assert_eq!(
        builds.load(Ordering::Relaxed),
        1,
        "the mixer is never rebuilt"
    );
}

/// Interleaved samples in memory, for mixer tests.
struct VecSource {
    data: Vec<f32>,
    pos: usize,
    channels: ChannelCount,
    rate: SampleRate,
}

impl VecSource {
    fn boxed(data: Vec<f32>, channels: u16, rate: u32) -> Box<dyn Source + Send> {
        Box::new(Self {
            data,
            pos: 0,
            channels: ChannelCount::new(channels).expect("channels"),
            rate: SampleRate::new(rate).expect("rate"),
        })
    }
}

impl Iterator for VecSource {
    type Item = f32;
    fn next(&mut self) -> Option<f32> {
        let s = self.data.get(self.pos).copied();
        self.pos += 1;
        s
    }
}

impl Source for VecSource {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> ChannelCount {
        self.channels
    }
    fn sample_rate(&self) -> SampleRate {
        self.rate
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
    fn try_seek(&mut self, pos: Duration) -> Result<(), SeekError> {
        let frame = (pos.as_secs_f64() * f64::from(self.rate.get())).round() as usize;
        self.pos = frame * usize::from(self.channels.get());
        Ok(())
    }
}

fn stereo_mixer(rate: u32) -> (crate::core::audio::backend::output::Mixer, MixerOutput) {
    mixer(
        ChannelCount::new(2).expect("2"),
        SampleRate::new(rate).expect("rate"),
    )
}

#[test]
fn the_mixer_plays_mono_on_both_channels_at_the_output_rate() {
    let (mixer, mut output) = stereo_mixer(48_000);
    // A 24 kHz mono ramp: every source frame spans two output frames, the second interpolated.
    let ramp: Vec<f32> = (0..100).map(|i| i as f32 / 100.0).collect();
    let player = mixer.play(VecSource::boxed(ramp, 1, 24_000), VoiceSettings::default());
    let mut buf = vec![0.0f32; 2 * 220];
    output.render(&mut buf);
    for (i, frame) in buf.as_chunks::<2>().0.iter().take(198).enumerate() {
        let want = i as f32 / 200.0;
        assert_eq!(frame[0], frame[1], "frame {i}: both channels");
        assert!(
            (frame[0] - want).abs() < 1e-5,
            "frame {i}: {} vs {want}",
            frame[0]
        );
    }
    assert!(
        buf[2 * 200..].iter().all(|s| *s == 0.0),
        "silence after the end"
    );
    assert!(player.empty());
    assert_eq!(player.get_pos(), Duration::from_secs_f64(100.0 / 24_000.0));
    assert_eq!(output.voice_count(), 0);
}

#[test]
fn speed_volume_pause_and_seek_control_a_voice() {
    let (mixer, mut output) = stereo_mixer(1_000);
    let ones = vec![1.0f32; 2 * 1_000];
    let player = mixer.play(
        VecSource::boxed(ones, 2, 1_000),
        VoiceSettings {
            volume: 0.5,
            speed: 2.0,
            paused: true,
            ..VoiceSettings::default()
        },
    );
    let mut buf = vec![0.0f32; 2 * 100];
    output.render(&mut buf);
    assert!(buf.iter().all(|s| *s == 0.0), "paused voices are silent");
    assert_eq!(player.get_pos(), Duration::ZERO, "and do not advance");

    player.play();
    output.render(&mut buf);
    assert!(buf.iter().all(|s| (*s - 0.5).abs() < 1e-6), "volume 0.5");
    // 100 output frames at speed 2 consume 200 source frames (0.2 s of source time).
    assert_eq!(player.get_pos(), Duration::from_millis(200));

    player.try_seek(Duration::from_millis(900)).expect("seek");
    assert_eq!(player.get_pos(), Duration::from_millis(900));
    output.render(&mut buf);
    // 100 source frames left = 50 output frames at speed 2.
    assert!(player.empty(), "played to the end after the seek");
    assert!(buf[2 * 60..].iter().all(|s| *s == 0.0));
}

#[test]
fn dropping_or_stopping_a_player_removes_its_voice() {
    let (mixer, mut output) = stereo_mixer(1_000);
    let a = mixer.play(
        VecSource::boxed(vec![0.25; 2_000], 1, 1_000),
        VoiceSettings::default(),
    );
    let b = mixer.play(
        VecSource::boxed(vec![0.25; 2_000], 1, 1_000),
        VoiceSettings::default(),
    );
    let mut buf = vec![0.0f32; 20];
    output.render(&mut buf);
    assert_eq!(output.voice_count(), 2);
    assert!((buf[0] - 0.5).abs() < 1e-6, "two voices add up");
    drop(a);
    b.stop();
    output.render(&mut buf);
    assert_eq!(output.voice_count(), 0);
    assert!(buf.iter().all(|s| *s == 0.0));
}

#[test]
fn repeat_restarts_a_source_and_ends_an_empty_one() {
    let looped: Vec<f32> = Repeat::new(VecSource::boxed(vec![1.0, 2.0, 3.0], 1, 1_000))
        .take(7)
        .collect();
    assert_eq!(looped, [1.0, 2.0, 3.0, 1.0, 2.0, 3.0, 1.0]);
    assert_eq!(
        Repeat::new(VecSource::boxed(Vec::new(), 1, 1_000)).count(),
        0
    );
}

/// Starts at granule 721 rather than 0: stb_vorbis seeks by granule, sequential decoding counts
/// from the first sample.
const OFFSET_VORBIS_FILE: &str = "assets/gameplay/songs/spookeez/song/Inst.ogg";

#[test]
fn vorbis_seeks_and_length_follow_sequential_decoding_when_granules_start_late() {
    let bytes = std::fs::read(OFFSET_VORBIS_FILE).expect("versioned vorbis asset");
    assert_eq!(
        crate::core::audio::backend::vorbis_timeline(&bytes).map(|t| t.offset),
        Some(721)
    );
    let src = source(bytes);
    let decoder = AudioDecoder::try_new(&src).expect("vorbis");
    let channels = usize::from(decoder.channels().get());
    let total = decoder.total_frames().expect("length");
    let decoded: Vec<f32> = decoder.collect();
    assert_eq!(decoded.len(), total as usize * channels);
    let mut seeking = AudioDecoder::new(&src);
    for frame in [total / 2, 1_000, 0, 5_000, 100_000, total - 10] {
        assert!(seeking.seek_to_frame(frame));
        let from = frame as usize * channels;
        let got: Vec<f32> = seeking.by_ref().take(16).collect();
        assert_eq!(
            got,
            decoded[from..(from + 16).min(decoded.len())],
            "seek to {frame}"
        );
    }
}

#[test]
fn device_buffer_reports_period_and_buffer_length_in_ms() {
    use crate::core::audio::backend::miniaudio::DeviceBuffer;

    let buffer = DeviceBuffer {
        period_frames: 480,
        periods: 3,
        sample_rate: 48_000,
    };
    assert!((buffer.period_ms() - 10.0).abs() < 1e-9);
    assert!((buffer.buffer_ms() - 30.0).abs() < 1e-9);

    let unknown_rate = DeviceBuffer {
        sample_rate: 0,
        ..buffer
    };
    assert_eq!(unknown_rate.period_ms(), 0.0);
    assert_eq!(unknown_rate.buffer_ms(), 0.0);
}
