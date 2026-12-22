//! The character select's intro video, played once per save.

use std::process::Child;
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, TryRecvError};

use bevy::prelude::*;

use crate::core::audio::backend::{
    AudioPlayer, AudioSource, PlaybackMode, PlaybackSettings, Volume,
};
use crate::mods::ModRegistry;
use crate::play::cutscene::video::{
    VIDEO_FPS, blank_video_frame, decode_video_audio_ogg, find_ffmpeg, spawn_video_frame_stream,
};

/// Over the veil that hides the scene meanwhile.
const Z_VIDEO: f32 = 890.0;

pub(crate) struct IntroVideo {
    child: Child,
    frames: Mutex<Receiver<Vec<u8>>>,
    texture: Handle<Image>,
    entities: Vec<Entity>,
    next_frame_s: f64,
}

impl IntroVideo {
    /// `None` when the video or ffmpeg is missing: the screen opens without it.
    pub(crate) fn start(
        path: &str,
        commands: &mut Commands,
        mods: &ModRegistry,
        images: &mut Assets<Image>,
        audio: &mut Assets<AudioSource>,
    ) -> Option<Self> {
        let file = mods.resolve_file(path)?;
        let ffmpeg = find_ffmpeg()?;
        let (child, frames) = spawn_video_frame_stream(&ffmpeg, &file)?;
        let texture = images.add(blank_video_frame());
        let mut entities = vec![
            commands
                .spawn((
                    Sprite::from_image(texture.clone()),
                    Transform::from_xyz(0.0, 0.0, Z_VIDEO),
                ))
                .id(),
        ];
        if let Some(ogg) = decode_video_audio_ogg(&ffmpeg, &file) {
            let sound = audio.add(AudioSource { bytes: ogg.into() });
            entities.push(
                commands
                    .spawn((
                        AudioPlayer(sound),
                        PlaybackSettings {
                            mode: PlaybackMode::Once,
                            volume: Volume::Linear(1.0),
                            ..default()
                        },
                        crate::core::audio::backend::AudioRoute::MUSIC,
                    ))
                    .id(),
            );
        }
        Some(Self {
            child,
            frames: Mutex::new(frames),
            texture,
            entities,
            next_frame_s: 0.0,
        })
    }

    /// Shows the frames due after `dt_s`; `false` when the video is over.
    pub(crate) fn step(&mut self, dt_s: f64, images: &mut Assets<Image>) -> bool {
        self.next_frame_s += dt_s;
        let Ok(frames) = self.frames.lock() else {
            return false;
        };
        let mut latest = None;
        while self.next_frame_s >= 1.0 / VIDEO_FPS {
            match frames.try_recv() {
                Ok(frame) => latest = Some(frame),
                // The decoder is behind: wait for it instead of skipping ahead later.
                Err(TryRecvError::Empty) => {
                    self.next_frame_s = 0.0;
                    break;
                }
                Err(TryRecvError::Disconnected) => return false,
            }
            self.next_frame_s -= 1.0 / VIDEO_FPS;
        }
        if let Some(frame) = latest
            && let Some(mut image) = images.get_mut(&self.texture)
        {
            image.data = Some(frame);
        }
        true
    }

    pub(crate) fn stop(mut self, commands: &mut Commands) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        for entity in self.entities {
            if let Ok(mut entity) = commands.get_entity(entity) {
                entity.despawn();
            }
        }
    }
}
