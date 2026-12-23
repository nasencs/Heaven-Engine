//! Video props (`spawn_video`): script controls, pausing with the song and `on_video_end`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use bevy::prelude::*;

use crate::play::cutscene::video::{blank_video_frame, find_ffmpeg};
use crate::play::cutscene::video_sprite::{VideoSprite, tick_video_sprites_system};
use crate::play::scene::PlayState;
use crate::play::types::{PlayPhase, PlayStateParams};
use crate::scripting::events::HookKind;
use crate::scripting::{ScriptCommand, ScriptStateSnapshot, VideoControl};

use super::scripting_runtime_apis::run_create;

fn video_app(file: Option<PathBuf>) -> (App, Entity, Handle<Image>) {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    let mut state = PlayState::new(PlayStateParams::default());
    state.phase = PlayPhase::Playing;
    app.insert_resource(state);
    let mut images = Assets::<Image>::default();
    let texture = images.add(blank_video_frame());
    app.insert_resource(images);
    let video = app
        .world_mut()
        .spawn(VideoSprite::new("clip".to_string(), file, texture.clone()))
        .id();
    app.add_systems(Update, tick_video_sprites_system);
    (app, video, texture)
}

fn queue(app: &mut App, video: Entity, control: VideoControl) {
    app.world_mut()
        .get_mut::<VideoSprite>(video)
        .expect("video sprite")
        .queue(control);
}

/// Takes the `on_video_end` events queued so far and returns their ids.
fn take_video_ends(app: &mut App) -> Vec<String> {
    let mut state = app.world_mut().resource_mut::<PlayState>();
    let hooks = std::mem::take(&mut state.pending_hooks);
    hooks
        .into_iter()
        .filter(|(kind, _)| *kind == HookKind::VideoEnd)
        .map(|(_, ev)| ev.get_str("id").unwrap_or_default().to_string())
        .collect()
}

#[test]
fn video_calls_queue_their_commands_in_rhai_and_lua() {
    let rhai = r#"
fn on_create() {
    spawn_hud_video("clip", "videos/cutscene", 0, 0, 50);
    spawn_video("wall", "videos/wall.mp4", 640, 360, 2);
    resume_video("clip");
    pause_video("clip");
    seek_video("clip", 1500);
}
"#;
    let lua = r#"
function on_create()
    spawn_hud_video("clip", "videos/cutscene", 0, 0, 50)
    spawn_video("wall", "videos/wall.mp4", 640, 360, 2)
    resume_video("clip")
    pause_video("clip")
    seek_video("clip", 1500)
end
"#;
    for (ext, code) in [("rhai", rhai), ("lua", lua)] {
        let cmds = run_create(ext, code, ScriptStateSnapshot::default());
        let videos: Vec<String> = cmds
            .iter()
            .filter_map(|c| match c {
                ScriptCommand::SpawnVideo {
                    id,
                    path,
                    pos,
                    z,
                    hud,
                } => Some(format!("spawn {id} {path} {pos:?} {z} {hud}")),
                ScriptCommand::ControlVideo { id, control } => Some(format!("{id} {control:?}")),
                _ => None,
            })
            .collect();
        assert_eq!(
            videos,
            [
                "spawn clip videos/cutscene [0.0, 0.0] 50 true",
                "spawn wall videos/wall.mp4 [640.0, 360.0] 2 false",
                "clip Resume",
                "clip Pause",
                "clip Seek { time_ms: 1500.0 }",
            ],
            "{ext}"
        );
    }
}

#[test]
fn a_video_that_cannot_decode_ends_once_when_played() {
    let (mut app, video, _) = video_app(None);
    app.update();
    assert!(take_video_ends(&mut app).is_empty(), "not played yet");

    queue(&mut app, video, VideoControl::Resume);
    app.update();
    assert_eq!(take_video_ends(&mut app), ["clip"]);

    // Ended: playing it again does nothing until it is rewound.
    queue(&mut app, video, VideoControl::Resume);
    app.update();
    assert!(take_video_ends(&mut app).is_empty());
    queue(&mut app, video, VideoControl::Seek { time_ms: 0.0 });
    queue(&mut app, video, VideoControl::Resume);
    app.update();
    assert_eq!(take_video_ends(&mut app), ["clip"]);
}

/// Writes a 0.3 s, 30 fps test picture with ffmpeg's `testsrc` into `dir`.
fn write_test_video(ffmpeg: &str, dir: &Path) -> PathBuf {
    let out = dir.join("clip.mp4");
    let status = Command::new(ffmpeg)
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=320x240:rate=30:duration=0.3",
            "-c:v",
            "mpeg4",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&out)
        .status()
        .expect("ffmpeg runs");
    assert!(status.success(), "ffmpeg could not write the test video");
    out
}

/// Runs frames until `done` or `limit` passes.
fn run_until(app: &mut App, limit: Duration, mut done: impl FnMut(&mut App) -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < limit {
        app.update();
        if done(app) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    false
}

#[test]
#[ignore = "needs a working ffmpeg; run with `cargo test-all`"]
fn a_video_shows_its_first_frame_holds_while_paused_and_ends() {
    let ffmpeg = find_ffmpeg().expect("no working ffmpeg found beside the exe or in PATH");
    let dir = std::env::temp_dir().join(format!("heaven-video-sprite-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let file = write_test_video(&ffmpeg, &dir);
    let (mut app, video, texture) = video_app(Some(file));

    let shows_picture = |app: &mut App| {
        app.world()
            .resource::<Assets<Image>>()
            .get(&texture)
            .and_then(|img| img.data.as_ref())
            .is_some_and(|data| data.iter().any(|&b| b != 0))
    };
    assert!(
        run_until(&mut app, Duration::from_secs(5), shows_picture),
        "the first frame never arrived"
    );

    // The song is paused: the video does not move on.
    app.world_mut().resource_mut::<PlayState>().phase =
        PlayPhase::Paused(crate::play::types::PauseMode::Standard);
    queue(&mut app, video, VideoControl::Resume);
    assert!(
        !run_until(&mut app, Duration::from_millis(600), |app| {
            !take_video_ends(app).is_empty()
        }),
        "a video ended while the song was paused"
    );

    app.world_mut().resource_mut::<PlayState>().phase = PlayPhase::Playing;
    let mut ends = Vec::new();
    assert!(
        run_until(&mut app, Duration::from_secs(5), |app| {
            ends.extend(take_video_ends(app));
            !ends.is_empty()
        }),
        "the video never ended"
    );
    assert_eq!(ends, ["clip"]);
    let _ = std::fs::remove_dir_all(&dir);
}
