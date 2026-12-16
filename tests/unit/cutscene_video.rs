use crate::core::audio::backend::{AudioPlayer, AudioSink, PlaybackMode, PlaybackSettings, Volume};
use crate::input::{Action, Controls};
use crate::mods::ModRegistry;
use crate::play::camera::hud::hud_render_layer;
use crate::play::playlist::PlayStatePlaylist;
use crate::play::scene::PlayState;
use crate::play::types::PlayPhase;
use crate::ui::SoundTrayState;
use crate::utils::constants::{SCREEN_HEIGHT, SCREEN_WIDTH};
use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::sprite::Anchor;
use std::collections::VecDeque;
use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver};
use std::thread;

use crate::play::cutscene::video::{extract_embedded_subtitles_srt, find_ffmpeg};
use crate::play::hud::subtitles::parse_srt;
use std::path::PathBuf;

#[test]
#[ignore = "needs a working ffmpeg; run with `cargo test-all`"]
fn extracts_embedded_mkv_subtitles_for_week7_cutscenes() {
    let ffmpeg_bin = find_ffmpeg().expect("no working ffmpeg found beside the exe or in PATH");
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/gameplay/songs");
    for (rel, expected_first) in [
        ("ugh/cutscene.mkv", "Well, well, well, whadda we got here?"),
        ("guns/cutscene.mkv", "Heheh, pretty tight bars"),
        ("stress/story/cutscene.mkv", "God effing damn it."),
        (
            "stress/pico/cutscene.mkv",
            "Back for some tasty revenge, huh?",
        ),
    ] {
        let path = root.join(rel);
        assert!(path.is_file(), "missing versioned cutscene {rel}");
        let raw = extract_embedded_subtitles_srt(&ffmpeg_bin, &path)
            .unwrap_or_else(|| panic!("expected embedded subtitles in {rel}"));
        let cues = parse_srt(&raw);
        assert!(!cues.is_empty(), "expected parsed cues for {rel}");
        assert_eq!(cues[0].text, expected_first);
    }
}
