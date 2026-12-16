//! `LoopingAudio` (looping menu/pause/dialogue music) must loop forever without buffering the
//! decoded track, unlike Bevy's `PlaybackMode::Loop`.

use crate::core::audio::backend::prelude::*;
use crate::core::audio::backend::{Decodable, Source};

use crate::core::audio::LoopingAudio;

const SHORT_OGG: &str = "assets/ui/main-menu/confirm-menu.ogg";

fn load(path: &str) -> AudioSource {
    let bytes = std::fs::read(path).unwrap_or_else(|err| panic!("read {path}: {err}"));
    AudioSource {
        bytes: bytes.into(),
    }
}

/// Number of samples in one pass of the file, through the normal one-shot decoder.
fn one_pass_samples(source: &AudioSource) -> usize {
    source.decoder().count()
}

#[test]
fn looping_audio_keeps_playing_past_the_end_and_repeats_the_same_samples() {
    let source = load(SHORT_OGG);
    let pass = one_pass_samples(&source);
    assert!(pass > 0, "{SHORT_OGG} decoded to no samples");

    let looping = LoopingAudio::from_audio_source(source.clone()).expect("valid ogg");
    assert_eq!(looping.byte_len(), source.bytes.len());

    let mut decoder = looping.decoder();
    assert_eq!(
        decoder.total_duration(),
        None,
        "an endless loop has no duration"
    );
    let reference: Vec<f32> = source.decoder().collect();
    let first: Vec<f32> = decoder.by_ref().take(pass).collect();
    let second: Vec<f32> = decoder.by_ref().take(pass).collect();
    let third: Vec<f32> = decoder.by_ref().take(pass / 2).collect();
    assert_eq!(first.len(), pass);
    assert_eq!(second.len(), pass, "the source stopped after one pass");
    assert_eq!(third.len(), pass / 2, "the source stopped after two passes");
    assert_eq!(
        first, reference,
        "first pass differs from a one-shot decode"
    );
    assert_eq!(
        second, reference,
        "second pass does not restart at the beginning"
    );
}

#[test]
fn looping_audio_seeks_to_an_offset() {
    // The pause music starts at a random offset.
    let source = load(SHORT_OGG);
    let reference: Vec<f32> = source.decoder().collect();
    let looping = LoopingAudio::from_audio_source(source).expect("valid ogg");
    let mut decoder = looping.decoder();
    let channels = usize::from(decoder.channels().get());
    let rate = decoder.sample_rate().get() as usize;
    let offset = (rate / 20) * channels; // 50 ms
    assert!(
        offset < reference.len(),
        "{SHORT_OGG} is shorter than 50 ms"
    );
    decoder
        .try_seek(std::time::Duration::from_millis(50))
        .expect("seek must succeed");
    let got: Vec<f32> = decoder.by_ref().take(64).collect();
    let end = (offset + 64).min(reference.len());
    assert_eq!(
        got[..end - offset],
        reference[offset..end],
        "seek landed on the wrong sample"
    );
}

#[test]
fn looping_audio_rejects_undecodable_data() {
    let garbage = AudioSource {
        bytes: vec![0u8; 64].into(),
    };
    assert!(LoopingAudio::from_audio_source(garbage).is_err());
}
