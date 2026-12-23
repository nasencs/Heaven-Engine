use crate::core::audio::backend::prelude::*;
use std::collections::VecDeque;
use std::io::Read;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver};
use std::thread;

use crate::core::audio::backend::{AudioPlayer, AudioSink, PlaybackMode, PlaybackSettings, Volume};
use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::sprite::Anchor;

use crate::input::{Action, Controls};
use crate::mods::ModRegistry;
use crate::play::camera::hud::hud_render_layer;
use crate::play::hud::subtitles::parse_srt;
use crate::play::playlist::PlayStatePlaylist;
use crate::play::scene::PlayState;
use crate::play::types::PlayPhase;
use crate::utils::constants::{SCREEN_HEIGHT, SCREEN_WIDTH};

const VIDEO_BACKDROP_Z: f32 = 85.0;
const VIDEO_FRAME_Z: f32 = 86.0;
const VIDEO_SKIP_TEXT_Z: f32 = 87.0;
pub(crate) const VIDEO_WIDTH: u32 = 1280;
pub(crate) const VIDEO_HEIGHT: u32 = 720;
pub(crate) const VIDEO_FPS: f64 = 30.0;

#[derive(Debug, Clone)]
pub enum VideoCutsceneCmd {
    Play { path: String, is_ending: bool },
    Skip,
    Restart,
    Cleanup,
}

#[derive(Component)]
pub struct VideoBackdropVisual;

#[derive(Component)]
pub struct VideoFrameVisual;

#[derive(Component)]
pub struct VideoSkipTextVisual;

#[derive(Component)]
pub struct VideoAudioPlayer;

#[derive(Resource, Default)]
pub struct VideoCutsceneState {
    pub pending_cmds: VecDeque<VideoCutsceneCmd>,
    pub active: bool,
    pub path: String,
    pub is_ending: bool,
    pub elapsed_s: f64,
    pub frame_accum_s: f64,
    pub can_skip: bool,
    pub skip_prompt_shown: bool,
    pub stream_ended: bool,
    pub child: Option<Child>,
    pub frame_rx: Option<Mutex<Receiver<Vec<u8>>>>,
    pub texture_handle: Option<Handle<Image>>,
    pub backdrop_entity: Option<Entity>,
    pub frame_entity: Option<Entity>,
    pub skip_text_entity: Option<Entity>,
    pub audio_entity: Option<Entity>,
}

impl VideoCutsceneState {
    pub fn queue_play(&mut self, path: String, is_ending: bool) {
        self.pending_cmds
            .push_back(VideoCutsceneCmd::Play { path, is_ending });
    }

    pub fn queue_skip(&mut self) {
        self.pending_cmds.push_back(VideoCutsceneCmd::Skip);
    }

    pub fn queue_restart(&mut self) {
        self.pending_cmds.push_back(VideoCutsceneCmd::Restart);
    }

    pub fn queue_cleanup(&mut self) {
        self.pending_cmds.push_back(VideoCutsceneCmd::Cleanup);
    }

    /// Immediately terminates any running video decoder and despawns cutscene entities/handles.
    pub fn cleanup_now(&mut self, commands: &mut Commands) {
        self.pending_cmds.clear();
        cleanup_video(commands, self);
    }
}

/// Returns the first ffmpeg binary that actually runs (`ffmpeg -version` exits 0).
///
/// Candidates, in order: next to the game executable, then every `PATH` entry. A broken
/// wrapper earlier in `PATH` (e.g. missing shared libraries) is skipped instead of being
/// returned and failing later. The result is probed once per process and cached.
pub(crate) fn find_ffmpeg() -> Option<String> {
    static FFMPEG: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    FFMPEG
        .get_or_init(|| {
            let name = if cfg!(windows) {
                "ffmpeg.exe"
            } else {
                "ffmpeg"
            };
            let beside_exe = std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(|dir| dir.join(name)));
            let in_path = std::env::var_os("PATH")
                .map(|paths| {
                    std::env::split_paths(&paths)
                        .map(|dir| dir.join(name))
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            beside_exe
                .into_iter()
                .chain(in_path)
                .filter(|candidate| candidate.is_file())
                .find(|candidate| ffmpeg_runs(candidate))
                .map(|found| found.to_string_lossy().into_owned())
        })
        .clone()
}

fn ffmpeg_runs(bin: &Path) -> bool {
    let mut cmd = Command::new(bin);
    cmd.arg("-version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    cmd.status().is_ok_and(|status| status.success())
}

pub(crate) fn extract_embedded_subtitles_srt(
    ffmpeg_bin: &str,
    video_path: &Path,
) -> Option<String> {
    let mut cmd = Command::new(ffmpeg_bin);
    cmd.args([
        "-v",
        "error",
        "-i",
        &video_path.to_string_lossy(),
        "-map",
        "0:s:0",
        "-f",
        "srt",
        "pipe:1",
    ])
    .stdout(Stdio::piped())
    .stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let out = cmd.output().ok()?;
    if out.status.success() && !out.stdout.is_empty() {
        String::from_utf8(out.stdout).ok()
    } else {
        None
    }
}

pub(crate) fn decode_video_audio_ogg(ffmpeg_bin: &str, video_path: &Path) -> Option<Vec<u8>> {
    let mut cmd = Command::new(ffmpeg_bin);
    cmd.args([
        "-v",
        "error",
        "-i",
        &video_path.to_string_lossy(),
        "-vn",
        "-ac",
        "2",
        "-ar",
        "44100",
        "-c:a",
        "libvorbis",
        "-q:a",
        "4",
        "-f",
        "ogg",
        "pipe:1",
    ])
    .stdout(Stdio::piped())
    .stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let out = cmd.output().ok()?;
    if out.status.success() && !out.stdout.is_empty() {
        Some(out.stdout)
    } else {
        None
    }
}

/// A video file named by a script or chart: `path` as given, else with `.mp4` or `.mkv`.
pub(crate) fn resolve_video_file(mods: &ModRegistry, path: &str) -> Option<std::path::PathBuf> {
    mods.resolve_file(path)
        .or_else(|| mods.resolve_file(&format!("{path}.mp4")))
        .or_else(|| mods.resolve_file(&format!("{path}.mkv")))
}

pub(crate) fn spawn_video_frame_stream(
    ffmpeg_bin: &str,
    video_path: &Path,
) -> Option<(Child, Receiver<Vec<u8>>)> {
    spawn_video_frame_stream_from(ffmpeg_bin, video_path, 0.0)
}

/// [`spawn_video_frame_stream`] starting `start_s` seconds into the video.
pub(crate) fn spawn_video_frame_stream_from(
    ffmpeg_bin: &str,
    video_path: &Path,
    start_s: f64,
) -> Option<(Child, Receiver<Vec<u8>>)> {
    let filter = format!(
        "fps={VIDEO_FPS},scale={VIDEO_WIDTH}:{VIDEO_HEIGHT}:force_original_aspect_ratio=decrease,pad={VIDEO_WIDTH}:{VIDEO_HEIGHT}:(ow-iw)/2:(oh-ih)/2"
    );
    let start = format!("{:.3}", start_s.max(0.0));
    let mut cmd = Command::new(ffmpeg_bin);
    cmd.args([
        "-v",
        "error",
        "-ss",
        &start,
        "-i",
        &video_path.to_string_lossy(),
        "-an",
        "-vf",
        &filter,
        "-f",
        "rawvideo",
        "-pix_fmt",
        "rgba",
        "pipe:1",
    ])
    .stdout(Stdio::piped())
    .stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000);
    let mut child = cmd.spawn().ok()?;

    let mut stdout = child.stdout.take()?;
    let (tx, rx) = mpsc::sync_channel::<Vec<u8>>(4);
    let frame_bytes = (VIDEO_WIDTH * VIDEO_HEIGHT * 4) as usize;
    thread::spawn(move || {
        loop {
            let mut buf = vec![0_u8; frame_bytes];
            let mut read_total = 0;
            while read_total < frame_bytes {
                match stdout.read(&mut buf[read_total..]) {
                    Ok(0) => return,
                    Ok(n) => read_total += n,
                    Err(_) => return,
                }
            }
            if tx.send(buf).is_err() {
                return;
            }
        }
    });
    Some((child, rx))
}

/// A transparent image the size of the decoded frames, rewritten with each one.
pub(crate) fn blank_video_frame() -> Image {
    Image::new(
        Extent3d {
            width: VIDEO_WIDTH,
            height: VIDEO_HEIGHT,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        vec![0_u8; (VIDEO_WIDTH * VIDEO_HEIGHT * 4) as usize],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    )
}

fn cleanup_video(commands: &mut Commands, vid: &mut VideoCutsceneState) {
    if let Some(mut child) = vid.child.take() {
        let _ = child.kill();
        let _ = child.wait();
    }
    vid.frame_rx = None;
    for slot in [
        &mut vid.backdrop_entity,
        &mut vid.frame_entity,
        &mut vid.skip_text_entity,
        &mut vid.audio_entity,
    ] {
        if let Some(ent) = slot.take() {
            commands.entity(ent).despawn();
        }
    }
    vid.texture_handle = None;
    vid.path.clear();
    vid.active = false;
    vid.is_ending = false;
    vid.elapsed_s = 0.0;
    vid.frame_accum_s = 0.0;
    vid.can_skip = false;
    vid.skip_prompt_shown = false;
    vid.stream_ended = false;
}

fn finish_video(
    commands: &mut Commands,
    state: &mut PlayState,
    playlist: &mut PlayStatePlaylist,
    vid: &mut VideoCutsceneState,
) {
    let is_ending = vid.is_ending;
    cleanup_video(commands, vid);
    state.clear_subtitles();
    state.is_in_cutscene = false;
    if is_ending {
        state.end_song(playlist);
    } else if state.may_resume_countdown() {
        state.set_hud_visible(true, false);
        state.start_countdown();
    }
}

#[allow(clippy::too_many_arguments)]
pub fn tick_video_cutscene_system(
    time: Res<Time>,
    mut commands: Commands,
    mods: Res<ModRegistry>,
    asset_server: Res<AssetServer>,
    mut images: ResMut<Assets<Image>>,
    mut audio_sources: ResMut<Assets<AudioSource>>,
    keys: Res<ButtonInput<KeyCode>>,
    controls: Res<Controls>,
    mut state: ResMut<PlayState>,
    mut playlist: ResMut<PlayStatePlaylist>,
    mut vid: ResMut<VideoCutsceneState>,
    mut skip_texts: Query<(&mut TextColor, &mut Visibility), With<VideoSkipTextVisual>>,
    mut sinks: Query<&mut AudioSink, With<VideoAudioPlayer>>,
) {
    let dt = f64::from(time.delta_secs()).min(0.1);
    let paused = matches!(
        state.phase,
        PlayPhase::Loading | PlayPhase::Paused(_) | PlayPhase::GameOver | PlayPhase::Ended
    );

    let cmds: Vec<VideoCutsceneCmd> = vid.pending_cmds.drain(..).collect();
    for cmd in cmds {
        match cmd {
            VideoCutsceneCmd::Cleanup => {
                cleanup_video(&mut commands, &mut vid);
            }
            VideoCutsceneCmd::Skip => {
                if vid.active {
                    finish_video(&mut commands, &mut state, &mut playlist, &mut vid);
                }
            }
            VideoCutsceneCmd::Restart => {
                if vid.active {
                    let path = vid.path.clone();
                    let is_ending = vid.is_ending;
                    vid.pending_cmds
                        .push_back(VideoCutsceneCmd::Play { path, is_ending });
                }
            }
            VideoCutsceneCmd::Play { path, is_ending } => {
                cleanup_video(&mut commands, &mut vid);
                vid.path = path.clone();
                vid.is_ending = is_ending;
                state.is_in_cutscene = true;
                state.set_hud_visible(false, true);

                if state.skip_cutscenes {
                    info!("play_video('{path}'): skipped (--skip-cutscenes)");
                    finish_video(&mut commands, &mut state, &mut playlist, &mut vid);
                    continue;
                }
                let Some(video_file) = resolve_video_file(&mods, &path) else {
                    warn!("play_video('{path}'): video file not found, finishing cutscene");
                    crate::core::missing_assets::report_unresolved(path.clone(), "video not found");
                    finish_video(&mut commands, &mut state, &mut playlist, &mut vid);
                    continue;
                };

                let Some(ffmpeg_bin) = find_ffmpeg() else {
                    warn!("play_video('{path}'): ffmpeg not found, skipping video playback");
                    finish_video(&mut commands, &mut state, &mut playlist, &mut vid);
                    continue;
                };

                let Some((child, rx)) = spawn_video_frame_stream(&ffmpeg_bin, &video_file) else {
                    warn!("play_video('{path}'): failed to start ffmpeg, skipping video playback");
                    finish_video(&mut commands, &mut state, &mut playlist, &mut vid);
                    continue;
                };

                vid.active = true;
                vid.child = Some(child);
                vid.frame_rx = Some(Mutex::new(rx));
                vid.elapsed_s = 0.0;
                vid.frame_accum_s = 0.0;
                vid.can_skip = false;
                vid.skip_prompt_shown = false;
                vid.stream_ended = false;

                // Backdrop
                let bd_ent = commands
                    .spawn((
                        Sprite::from_color(
                            Color::BLACK,
                            Vec2::new(SCREEN_WIDTH * 2.0, SCREEN_HEIGHT * 2.0),
                        ),
                        Transform::from_xyz(0.0, 0.0, VIDEO_BACKDROP_Z),
                        Visibility::Visible,
                        hud_render_layer(),
                        VideoBackdropVisual,
                    ))
                    .id();
                vid.backdrop_entity = Some(bd_ent);

                // Video frame texture
                let tex_handle = images.add(blank_video_frame());
                let frame_ent = commands
                    .spawn((
                        Sprite::from_image(tex_handle.clone()),
                        Transform::from_xyz(0.0, 0.0, VIDEO_FRAME_Z),
                        Visibility::Visible,
                        hud_render_layer(),
                        VideoFrameVisual,
                    ))
                    .id();
                vid.texture_handle = Some(tex_handle);
                vid.frame_entity = Some(frame_ent);

                // Skip text
                let mut skip_font = TextFont {
                    font_size: FontSize::Px(28.0),
                    ..default()
                };
                if let Some(font_srv) = mods.resolve_asset_server_path("ui/fonts/VCR OSD Mono.ttf")
                {
                    let h: Handle<Font> = asset_server.load(font_srv);
                    skip_font.font = h.into();
                }
                let skip_ent = commands
                    .spawn((
                        Text2d::new("Skip [Enter]"),
                        skip_font,
                        TextColor(Color::srgba(1.0, 1.0, 1.0, 0.0)),
                        Anchor::BOTTOM_RIGHT,
                        Transform::from_xyz(
                            SCREEN_WIDTH * 0.5 - 32.0,
                            -SCREEN_HEIGHT * 0.5 + 24.0,
                            VIDEO_SKIP_TEXT_Z,
                        ),
                        Visibility::Hidden,
                        hud_render_layer(),
                        VideoSkipTextVisual,
                    ))
                    .id();
                vid.skip_text_entity = Some(skip_ent);

                // Audio (re-encoded to Ogg Vorbis, which miniaudio decodes cleanly)
                if let Some(ogg_bytes) = decode_video_audio_ogg(&ffmpeg_bin, &video_file) {
                    let audio_handle = audio_sources.add(AudioSource {
                        bytes: ogg_bytes.into(),
                    });
                    let audio_ent = commands
                        .spawn((
                            AudioPlayer(audio_handle),
                            PlaybackSettings {
                                mode: PlaybackMode::Despawn,
                                volume: Volume::Linear(1.0),
                                ..default()
                            },
                            crate::core::audio::backend::AudioRoute::MUSIC,
                            VideoAudioPlayer,
                            crate::ui::soundtray::SelfManagedVolume,
                        ))
                        .id();
                    vid.audio_entity = Some(audio_ent);
                }

                // Optional matching .srt subtitles, falling back to embedded MKV/container subtitle stream
                let srt_rel = Path::new(&path)
                    .with_extension("srt")
                    .to_string_lossy()
                    .replace('\\', "/");
                if let Ok(raw_srt) = mods.read_to_string_merged(&srt_rel) {
                    state.load_subtitles(parse_srt(&raw_srt));
                } else if let Some(raw_srt) =
                    extract_embedded_subtitles_srt(&ffmpeg_bin, &video_file)
                {
                    let cues = parse_srt(&raw_srt);
                    if !cues.is_empty() {
                        state.load_subtitles(cues);
                    }
                }
            }
        }
    }

    if !vid.active {
        return;
    }

    for mut sink in &mut sinks {
        if paused {
            sink.pause();
        } else {
            sink.play();
            let desired = 1.0;
            if (sink.volume().to_linear() - desired).abs() > 1e-4 {
                sink.set_volume(Volume::Linear(desired));
            }
        }
    }

    if paused {
        return;
    }

    vid.elapsed_s += dt;
    vid.frame_accum_s += dt;
    let frame_period = 1.0 / VIDEO_FPS;
    while vid.frame_accum_s >= frame_period {
        vid.frame_accum_s -= frame_period;
        let mut ended = false;
        if let Some(rx_lock) = vid.frame_rx.as_ref()
            && let Ok(rx) = rx_lock.lock()
        {
            match rx.try_recv() {
                Ok(bytes) => {
                    if let Some(tex_h) = vid.texture_handle.as_ref()
                        && let Some(mut img) = images.get_mut(tex_h)
                    {
                        img.data = Some(bytes);
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    ended = true;
                }
                Err(mpsc::TryRecvError::Empty) => break,
            }
        }
        if ended {
            vid.stream_ended = true;
            break;
        }
    }

    // Skip input: first press reveals prompt, second press skips
    let accept_pressed = controls.just_pressed(&keys, Action::Accept)
        || keys.just_pressed(KeyCode::Space)
        || keys.just_pressed(KeyCode::Enter);
    if accept_pressed {
        if !vid.skip_prompt_shown {
            vid.skip_prompt_shown = true;
            vid.can_skip = true;
            for (mut tc, mut vis) in &mut skip_texts {
                tc.0 = Color::srgba(1.0, 1.0, 1.0, 1.0);
                *vis = Visibility::Visible;
            }
        } else if vid.can_skip {
            finish_video(&mut commands, &mut state, &mut playlist, &mut vid);
            return;
        }
    }

    if vid.stream_ended {
        finish_video(&mut commands, &mut state, &mut playlist, &mut vid);
    }
}
