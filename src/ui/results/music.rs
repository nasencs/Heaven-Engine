//! The results music: its intro, loop and fade out.

use super::*;

#[derive(Component)]
pub(super) struct ResultsMusic;

pub(super) enum Music {
    Waiting,
    Intro { entity: Entity, loop_path: String },
    Playing,
    Off,
}

pub(super) fn start_music(
    state: &mut ScreenState,
    commands: &mut Commands,
    assets: &ResultsAssets,
) {
    let (intro, looped) = data::music_files(&state.music_dir);
    if let Some(srv) = assets.mods.resolve_asset_server_path(&intro) {
        let handle: Handle<AudioSource> = assets.asset_server.load(srv);
        let entity = spawn_music(commands, AudioPlayer(handle));
        state.music = Music::Intro {
            entity,
            loop_path: looped,
        };
    } else {
        state.music = start_loop(commands, assets, &looped);
    }
}

fn spawn_music<S: Asset + crate::core::audio::backend::Decodable>(
    commands: &mut Commands,
    player: AudioPlayer<S>,
) -> Entity
where
    AudioPlayer<S>: Component,
{
    commands
        .spawn((
            player,
            PlaybackSettings {
                mode: PlaybackMode::Once,
                volume: Volume::Linear(0.0),
                ..default()
            },
            crate::core::audio::backend::AudioRoute::MUSIC,
            ResultsMusic,
            crate::ui::soundtray::SelfManagedVolume,
            ResultsEntity,
        ))
        .id()
}

fn start_loop(commands: &mut Commands, assets: &ResultsAssets, rel: &str) -> Music {
    let Some(srv) = assets.mods.resolve_asset_server_path(rel) else {
        warn!("[Results] music '{rel}' not found");
        crate::core::missing_assets::report_unresolved(rel, "not found");
        return Music::Off;
    };
    let handle: Handle<crate::core::audio::LoopingAudio> = assets.asset_server.load(srv);
    spawn_music(commands, AudioPlayer(handle));
    Music::Playing
}

/// Starts the loop when the intro ends and applies volume and speed to the music.
pub(super) fn step_music(
    state: &mut ScreenState,
    commands: &mut Commands,
    assets: &ResultsAssets,
    q: &mut ResultsQueries,
    volume: f32,
    speed: f32,
) {
    if let Music::Intro { entity, loop_path } = &state.music
        && let Ok((_, Some(sink))) = q.music.get(*entity)
        && sink.empty()
    {
        let (entity, loop_path) = (*entity, loop_path.clone());
        commands.entity(entity).despawn();
        state.music = start_loop(commands, assets, &loop_path);
    }
    for (_, sink) in &mut q.music {
        if let Some(mut sink) = sink {
            let wanted = volume.max(0.0);
            if (sink.volume().to_linear() - wanted).abs() > 1e-4 {
                sink.set_volume(Volume::Linear(wanted));
            }
            if (sink.speed() - speed).abs() > 1e-4 {
                sink.set_speed(speed);
            }
        }
    }
}

/// The exit: music fades out over 0.8 s while its speed jumps to 3x and drops to 0.5x.
pub(super) fn fade_music_out(
    state: &mut ScreenState,
    since_s: f32,
    commands: &mut Commands,
    assets: &ResultsAssets,
    q: &mut ResultsQueries,
) {
    let volume = (1.0 - since_s / 0.8).max(0.0);
    let speed = if since_s < 0.1 {
        1.0 + 2.0 * since_s / 0.1
    } else {
        3.0 - 2.5 * ((since_s - 0.1) / 0.4).min(1.0)
    };
    if volume <= 0.0 {
        for (entity, _) in &q.music {
            commands.entity(entity).despawn();
        }
        state.music = Music::Off;
        return;
    }
    step_music(state, commands, assets, q, volume, speed);
}
