//! Drives [`GameOverRun`] from the ECS: finds the audio, plays the dying character's
//! animations, covers the stage, moves the camera and restarts or leaves the song.

use bevy::prelude::*;

use super::{
    CONFIRM_ANIM, ConfirmReply, DyingCharacter, FOLLOW_LERP_PER_FRAME, GameOverAction,
    GameOverInput, GameOverRun, GameOverSetup, MusicPart, RETRY_FADE_IN_S, ZOOM_EASE_S,
    game_over_dirs, loss_sfx_candidates, music_candidates,
};
use crate::core::audio::backend::prelude::*;
use crate::core::audio::backend::{AudioDecoder, AudioRoute, Source};
use crate::input::{Action, Controls};
use crate::mods::ModRegistry;
use crate::play::characters::{CharacterActor, CharacterRole};
use crate::play::plugin::PendingEcsScriptCommands;
use crate::play::scene::PlayState;
use crate::play::types::PlayPhase;
use crate::scripting::ScriptCommand;
use crate::scripting::events::{HookKind, ScriptEvent};
use crate::utils::constants::{SCREEN_HEIGHT, SCREEN_WIDTH};

/// World depth of the backdrop: in front of every stage layer (they sit below zero).
const BACKDROP_Z: f32 = 400.0;
/// World depth of the dying character, just in front of the backdrop.
const CHARACTER_Z: f32 = 401.0;
/// Script target naming the player's slot.
const PLAYER_TARGET: &str = "bf";

#[derive(Component)]
pub struct GameOverBackdrop;

/// Game Over music or death quote.
#[derive(Component)]
pub struct GameOverAudio;

/// Files found for this Game Over.
#[derive(Default)]
struct Files {
    loss_sfx: Option<String>,
    start: Option<String>,
    looped: Option<String>,
    end: Option<String>,
    quote: Option<String>,
    /// Subtitles shown with the quote: their text and the path they came from.
    quote_subtitles: Option<(String, String)>,
}

struct MusicFade {
    from: f32,
    to: f32,
    elapsed_s: f64,
    duration_s: f64,
}

struct Active {
    run: GameOverRun,
    files: Files,
    music: Option<Entity>,
    music_volume: f32,
    fade: Option<MusicFade>,
    quote: Option<Entity>,
    end_handle: Option<Handle<AudioSource>>,
    end_len_s: Option<f64>,
    backdrop: Option<Entity>,
    /// Character shown instead of the player, and the player's character to bring back.
    swapped: Option<(String, String)>,
    /// The dying actor and its depth before the screen raised it.
    raised: Option<(Entity, Option<f32>)>,
    hud_alpha: f32,
    camera_target: Option<([f64; 2], f64)>,
    /// Screen fade to black: elapsed, duration, stepped (pixel songs).
    screen_fade: Option<(f64, f64, bool)>,
    /// A retry was asked of `on_game_over_confirm` and its answer has not come back yet.
    awaiting_confirm: bool,
    /// The quote's subtitles are on screen.
    showing_quote_subtitles: bool,
    /// Scripts were handed the camera (`set_gameover_follow(false)`).
    camera_released: bool,
}

/// The running Game Over, if any.
#[derive(Resource, Default)]
pub struct GameOverScreen {
    active: Option<Active>,
    /// A retry was sent: fade in from black once the song has been reset, since the reset
    /// clears the camera fades.
    retry_fade_in: bool,
    /// The player chose to leave: the screen stays as it is until the song is torn down.
    leaving: bool,
}

/// The player actor (not a reflection), preferring `wanted_id` when given.
fn dying_actor<'a>(
    actors: impl Iterator<Item = (Entity, &'a CharacterActor)>,
    wanted_id: Option<&str>,
) -> Option<Entity> {
    actors
        .filter(|(_, a)| a.role == CharacterRole::Player && a.mirror_of.is_none())
        .find(|(_, a)| wanted_id.is_none_or(|id| a.id.eq_ignore_ascii_case(id)))
        .map(|(e, _)| e)
}

fn first_existing(mods: &ModRegistry, candidates: &[String]) -> Option<String> {
    candidates
        .iter()
        .find_map(|c| mods.resolve_asset_server_path(c))
}

/// A script-given audio path, with or without its extension.
fn resolve_script_audio(mods: &ModRegistry, path: &str) -> Option<String> {
    let path = path.trim();
    if path.is_empty() {
        return None;
    }
    mods.resolve_asset_server_path(path).or_else(|| {
        ["ogg", "opus", "wav", "mp3", "flac"]
            .iter()
            .find_map(|ext| mods.resolve_asset_server_path(&format!("{path}.{ext}")))
    })
}

fn find_files(mods: &ModRegistry, state: &mut PlayState, player_id: &str) -> Files {
    let cfg = &state.game_over_config;
    let owner = crate::ui::results::data::results_character_id(mods, player_id);
    let dirs = game_over_dirs(&owner);
    let music = |part| first_existing(mods, &music_candidates(&dirs, &cfg.music_suffix, part));
    let explicit = |p: &Option<String>| p.as_deref().and_then(|p| resolve_script_audio(mods, p));
    let files = Files {
        loss_sfx: explicit(&cfg.death_sfx)
            .or_else(|| first_existing(mods, &loss_sfx_candidates(&dirs, &cfg.sfx_suffix))),
        start: music(MusicPart::Start),
        looped: explicit(&cfg.music_path).or_else(|| music(MusicPart::Loop)),
        end: explicit(&cfg.confirm_music_path).or_else(|| music(MusicPart::End)),
        quote: cfg
            .quote
            .as_deref()
            .and_then(|q| resolve_script_audio(mods, q)),
        quote_subtitles: cfg
            .quote_subtitles
            .as_deref()
            .and_then(|path| read_subtitles(mods, path)),
    };
    for (what, found) in [("music", &files.looped), ("loss sound", &files.loss_sfx)] {
        if found.is_none() {
            warn!("[GameOver] no {what} for '{player_id}' (owner '{owner}')");
        }
    }
    // A quote is for one death only.
    state.game_over_config.quote = None;
    state.game_over_config.quote_subtitles = None;
    files
}

/// A subtitle file named by a script: `path` as given, else with `.srt` or `.lrc`.
fn read_subtitles(mods: &ModRegistry, path: &str) -> Option<(String, String)> {
    let path = path.trim();
    if path.is_empty() {
        return None;
    }
    let found = [
        path.to_string(),
        format!("{path}.srt"),
        format!("{path}.lrc"),
    ]
    .into_iter()
    .find_map(|p| mods.read_to_string_merged(&p).ok().map(|text| (text, p)));
    if found.is_none() {
        warn!("[GameOver] quote subtitles '{path}' not found");
    }
    found
}

fn spawn_music(
    commands: &mut Commands,
    asset_server: &AssetServer,
    path: &str,
    part: MusicPart,
    volume: f32,
) -> (Entity, Option<Handle<AudioSource>>) {
    let settings = PlaybackSettings {
        mode: PlaybackMode::Once,
        volume: Volume::Linear(volume),
        ..default()
    };
    let marker = (
        settings,
        AudioRoute::MUSIC,
        crate::ui::soundtray::SelfManagedVolume,
        GameOverAudio,
    );
    if part == MusicPart::Loop {
        // `LoopingAudio` + `Once` instead of `Loop`, which would buffer the decoded track.
        let handle: Handle<crate::core::audio::LoopingAudio> = asset_server.load(path.to_string());
        (commands.spawn((AudioPlayer(handle), marker)).id(), None)
    } else {
        let handle: Handle<AudioSource> = asset_server.load(path.to_string());
        let entity = commands.spawn((AudioPlayer(handle.clone()), marker)).id();
        (entity, Some(handle))
    }
}

fn audio_length_s(sources: &Assets<AudioSource>, handle: &Handle<AudioSource>) -> Option<f64> {
    let source = sources.get(handle)?;
    let decoder = AudioDecoder::try_new(source)?;
    Some(decoder.total_duration().map_or(0.0, |d| d.as_secs_f64()))
}

/// Whether a one-shot finished: its sink exists and ran dry, or it is gone.
fn finished(
    entity: Option<Entity>,
    sinks: &Query<(Entity, Option<&mut AudioSink>, &GameOverAudio)>,
) -> bool {
    match entity {
        None => true,
        Some(e) => match sinks.get(e) {
            Ok((_, Some(sink), _)) => sink.empty(),
            Ok((_, None, _)) => false,
            Err(_) => true,
        },
    }
}

/// Removes what the screen spawned.
fn despawn_parts(commands: &mut Commands, active: &mut Active) {
    for entity in [
        active.backdrop.take(),
        active.quote.take(),
        active.music.take(),
    ]
    .into_iter()
    .flatten()
    {
        commands.entity(entity).despawn();
    }
}

/// Puts the stage back the way the screen found it.
fn restore(
    commands: &mut Commands,
    active: &mut Active,
    state: &mut PlayState,
    actors: &mut Query<(Entity, &mut CharacterActor)>,
    pending: &mut PendingEcsScriptCommands,
) {
    despawn_parts(commands, active);
    if std::mem::take(&mut active.showing_quote_subtitles) {
        state.clear_subtitles();
    }
    if let Some((entity, z)) = active.raised.take()
        && let Ok((_, mut actor)) = actors.get_mut(entity)
    {
        actor.mod_z = z;
    }
    if let Some((_, original)) = active.swapped.take() {
        pending.0.push(ScriptCommand::SwapChar {
            role: PLAYER_TARGET.to_string(),
            char_id: original,
        });
    }
    state.fade_hud(active.hud_alpha, 0.0, None);
    state.camera.overlay_fade_hold = false;
    state.camera.overlay_fade_timer_s = 0.0;
}

#[allow(clippy::too_many_arguments)] // One Bevy system reading its inputs; no shared state to group.
pub fn drive_game_over(
    mut commands: Commands,
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    controls: Res<Controls>,
    mods: Res<ModRegistry>,
    asset_server: Res<AssetServer>,
    audio_sources: Res<Assets<AudioSource>>,
    mut screen: ResMut<GameOverScreen>,
    mut state: ResMut<PlayState>,
    mut pending: ResMut<PendingEcsScriptCommands>,
    mut app_scene: ResMut<crate::ui::AppScene>,
    mut app_exit: MessageWriter<AppExit>,
    mut actors: Query<(Entity, &mut CharacterActor)>,
    mut sinks: Query<(Entity, Option<&mut AudioSink>, &GameOverAudio)>,
) {
    if state.phase != PlayPhase::GameOver {
        if screen.retry_fade_in && !state.needs_reset {
            screen.retry_fade_in = false;
            state.camera.overlay_fade_color = [0.0, 0.0, 0.0, 1.0];
            state.camera.overlay_fade_in = true;
            state.camera.overlay_fade_hold = false;
            state.camera.overlay_fade_duration_s = RETRY_FADE_IN_S;
            state.camera.overlay_fade_timer_s = RETRY_FADE_IN_S;
        }
        if let Some(mut active) = screen.active.take() {
            if screen.leaving {
                // The song is gone: `state` and the actors already belong to the next one.
                despawn_parts(&mut commands, &mut active);
            } else {
                restore(
                    &mut commands,
                    &mut active,
                    &mut state,
                    &mut actors,
                    &mut pending,
                );
            }
        }
        screen.leaving = false;
        return;
    }
    if screen.leaving {
        // The stickers are covering the screen.
        return;
    }
    let dt_s = f64::from(time.delta_secs()).min(0.1);

    if screen.active.is_none() {
        let player = dying_actor(actors.iter(), None)
            .and_then(|e| actors.get(e).ok())
            .map(|(_, a)| (a.id.clone(), a.death_pre_transition_delay_s()));
        let player_id = player
            .as_ref()
            .map(|(id, _)| id.clone())
            .unwrap_or_else(|| PLAYER_TARGET.to_string());
        let files = find_files(&mods, &mut state, &player_id);
        let swapped = state
            .game_over_config
            .character
            .clone()
            .filter(|c| !c.eq_ignore_ascii_case(&player_id))
            .map(|c| (c, player_id.clone()));
        if let Some((death_char, _)) = &swapped {
            pending.0.push(ScriptCommand::SwapChar {
                role: PLAYER_TARGET.to_string(),
                char_id: death_char.clone(),
            });
        }
        let setup = GameOverSetup {
            pre_delay_s: player.map_or(0.0, |(_, d)| d),
            has_start_music: files.start.is_some(),
            has_quote: files.quote.is_some(),
            quote_delay_s: std::mem::take(&mut state.game_over_config.quote_delay_s),
            waits_for_character: swapped.is_some(),
            fakeout_roll: roll(time.elapsed().as_nanos(), state.death_counter),
        };
        screen.active = Some(Active {
            run: GameOverRun::new(setup),
            files,
            music: None,
            music_volume: 1.0,
            fade: None,
            quote: None,
            end_handle: None,
            end_len_s: None,
            backdrop: None,
            swapped,
            raised: None,
            hud_alpha: state.hud_alpha,
            camera_target: None,
            screen_fade: None,
            awaiting_confirm: false,
            showing_quote_subtitles: false,
            camera_released: false,
        });
        state.game_over_confirm_reply = None;
    }
    let Some(active) = screen.active.as_mut() else {
        return;
    };

    let wanted = active.swapped.as_ref().map(|(c, _)| c.as_str());
    let dying = dying_actor(actors.iter(), wanted);

    if active.end_len_s.is_none() {
        active.end_len_s = match (&active.files.end, &active.end_handle) {
            (None, _) => Some(0.0),
            (Some(_), Some(handle)) => audio_length_s(&audio_sources, handle),
            (Some(_), None) => None,
        };
    }
    let music_part = active.run.music();
    let start_music_done = music_part == Some(MusicPart::Start) && finished(active.music, &sinks);
    let quote_done = active.quote.is_some() && finished(active.quote, &sinks);
    let anim_suffix = state.game_over_config.anim_suffix.clone();
    let input_anim = dying.and_then(|e| actors.get(e).ok()).map(|(_, a)| {
        (
            a.controller.current_name().map(str::to_string),
            a.controller.is_finished(),
            a.controller
                .has_animation(&death_anim(&a.controller, "firstDeath", &anim_suffix)),
            a.controller.has_animation("fakeoutDeath"),
        )
    });
    // A retry asks `on_game_over_confirm` first; its answer comes back on a later frame.
    let pressed_accept = controls.just_pressed(&keys, Action::Accept);
    if pressed_accept
        && !active.awaiting_confirm
        && state.game_over_config.can_retry
        && active.run.can_confirm()
    {
        active.awaiting_confirm = true;
        state.game_over_confirm_reply = None;
        state.pending_hooks.push((
            HookKind::GameOverConfirm,
            ScriptEvent::new(HookKind::GameOverConfirm).with_field("anim", CONFIRM_ANIM),
        ));
    }
    let reply = if active.awaiting_confirm {
        state.game_over_confirm_reply.take()
    } else {
        None
    };
    if reply.is_some() {
        active.awaiting_confirm = false;
    }
    let (accept, confirm_anim, confirm_delay_s) = match &reply {
        Some(ConfirmReply::Confirm { anim, delay_s }) => (true, Some(anim.as_str()), *delay_s),
        _ => (false, None, None),
    };
    let input = GameOverInput {
        dt_s,
        accept,
        confirm_anim,
        confirm_delay_s,
        back: controls.just_pressed(&keys, Action::Back),
        can_exit: state.game_over_config.can_exit,
        character: input_anim
            .as_ref()
            .map(|(anim, finished, first, fakeout)| DyingCharacter {
                anim: anim.as_deref(),
                finished: *finished,
                has_first_death: *first,
                has_fakeout: *fakeout,
            }),
        start_music_done,
        quote_done,
        end_music_len_s: active.end_len_s,
    };
    let actions = active.run.tick(&input);

    let mut finish = None;
    for action in actions {
        match action {
            GameOverAction::Show => {
                let bg = state.game_over_config.bg_color;
                active.backdrop = Some(
                    commands
                        .spawn((
                            Sprite::from_color(
                                Color::srgba(bg[0], bg[1], bg[2], bg[3]),
                                Vec2::new(SCREEN_WIDTH * 4.0, SCREEN_HEIGHT * 4.0),
                            ),
                            Transform::from_xyz(0.0, 0.0, BACKDROP_Z),
                            GameOverBackdrop,
                        ))
                        .id(),
                );
                active.hud_alpha = state.hud_alpha;
                state.fade_hud(0.0, 0.0, None);
                if let Some(color) = state.game_over_config.flash_color {
                    let duration_s = f64::from(state.game_over_config.flash_duration.max(0.0));
                    state.camera.overlay_flash_color = color;
                    state.camera.overlay_flash_duration_s = duration_s;
                    state.camera.overlay_flash_timer_s = duration_s;
                }
            }
            GameOverAction::PlayAnim(name) => {
                if let Some(entity) = dying
                    && let Ok((_, mut actor)) = actors.get_mut(entity)
                {
                    let actor = &mut *actor;
                    let name = death_anim(&actor.controller, &name, &anim_suffix);
                    if actor.controller.has_animation(&name) {
                        actor.bopper.can_play_other_anims = true;
                        actor
                            .bopper
                            .play_animation(&mut actor.controller, &name, true, true);
                        actor.hold_timer = 0.0;
                    }
                }
            }
            GameOverAction::PlayLossSfx => {
                if let Some(path) = &active.files.loss_sfx {
                    let handle: Handle<AudioSource> = asset_server.load(path.clone());
                    commands.spawn((
                        AudioPlayer(handle),
                        PlaybackSettings {
                            mode: PlaybackMode::Despawn,
                            ..default()
                        },
                    ));
                }
            }
            GameOverAction::StartMusic { part, volume } => {
                if let Some(old) = active.music.take() {
                    commands.entity(old).despawn();
                }
                active.fade = None;
                active.music_volume = volume;
                let path = match part {
                    MusicPart::Start => active.files.start.clone(),
                    MusicPart::Loop => active.files.looped.clone(),
                    MusicPart::End => active.files.end.clone(),
                };
                if let Some(path) = path {
                    let (entity, handle) =
                        spawn_music(&mut commands, &asset_server, &path, part, volume);
                    active.music = Some(entity);
                    if part == MusicPart::End {
                        active.end_handle = handle;
                    }
                }
            }
            GameOverAction::FadeMusic { to, duration_s } => {
                active.fade = Some(MusicFade {
                    from: active.music_volume,
                    to,
                    elapsed_s: 0.0,
                    duration_s,
                });
            }
            GameOverAction::PlayQuote => {
                if let Some((text, path)) = &active.files.quote_subtitles {
                    state.load_subtitles_from_text(text, Some(path), false);
                    active.showing_quote_subtitles = true;
                }
                if let Some(path) = &active.files.quote {
                    let handle: Handle<AudioSource> = asset_server.load(path.clone());
                    active.quote = Some(
                        commands
                            .spawn((
                                AudioPlayer(handle),
                                PlaybackSettings {
                                    mode: PlaybackMode::Once,
                                    ..default()
                                },
                                GameOverAudio,
                            ))
                            .id(),
                    );
                }
            }
            GameOverAction::StopQuote => {
                if let Some(quote) = active.quote.take() {
                    commands.entity(quote).despawn();
                }
                if std::mem::take(&mut active.showing_quote_subtitles) {
                    state.clear_subtitles();
                }
            }
            GameOverAction::StopMusic => {
                if let Some(music) = active.music.take() {
                    commands.entity(music).despawn();
                }
            }
            GameOverAction::FadeOut { duration_s } => {
                let pixel = state.game_over_config.music_suffix.contains("-pixel");
                active.screen_fade = Some((0.0, duration_s, pixel));
            }
            GameOverAction::Retry => {
                finish = Some(true);
                break;
            }
            GameOverAction::Exit => {
                finish = Some(false);
                break;
            }
        }
    }

    if finish == Some(false) && !app_scene.started_from_cli {
        // Stays on screen until the exit transition covers it and the song is torn down.
        state.death_counter = 0;
        app_scene.exit_to_menu_requested = true;
        screen.leaving = true;
        return;
    }
    if let Some(retry) = finish {
        if let Some(mut active) = screen.active.take() {
            restore(
                &mut commands,
                &mut active,
                &mut state,
                &mut actors,
                &mut pending,
            );
        }
        if retry {
            // Stay black until the reset, which also puts the camera back.
            state.camera.overlay_fade_color = [0.0, 0.0, 0.0, 1.0];
            state.camera.overlay_fade_hold = true;
            state.camera.overlay_fade_timer_s = 0.0;
            screen.retry_fade_in = true;
            state.needs_reset = true;
            state.phase = PlayPhase::Playing;
        } else {
            state.death_counter = 0;
            app_exit.write(AppExit::Success);
        }
        return;
    }

    if !active.run.is_shown() {
        return;
    }

    // The dying character in front of the backdrop.
    if let Some(entity) = dying {
        if active.raised.is_some_and(|(e, _)| e != entity) {
            // A swap replaced the raised actor: it is gone, so is its depth.
            active.raised = None;
        }
        if let Ok((_, mut actor)) = actors.get_mut(entity) {
            if active.raised.is_none() {
                active.raised = Some((entity, actor.mod_z));
                if active.camera_target.is_none() {
                    let zoom = state.camera.stage_zoom * actor.death_camera_zoom();
                    active.camera_target = Some((actor.death_camera_point(), zoom));
                }
            }
            actor.mod_z = Some(CHARACTER_Z);
        }
    }

    // Camera: drift to the death point at half the gameplay follow rate, ease the zoom; or,
    // once scripts took it, run their camera moves (tweens, follow, zoom, shake).
    if !state.game_over_config.camera_follow {
        if !std::mem::replace(&mut active.camera_released, true) {
            // Stop following the gameplay focus, as `FlxG.camera.target = null`.
            state.camera.follow_target = None;
        }
        state.advance_camera_motion(dt_s);
    } else if let Some((point, zoom)) = active.camera_target {
        let follow = 1.0 - (1.0 - FOLLOW_LERP_PER_FRAME).powf(dt_s * 60.0);
        for (current, target) in state.camera.follow_point.iter_mut().zip(point) {
            *current += (target - *current) * follow;
        }
        let ease = 1.0 - 0.01_f64.powf(dt_s / ZOOM_EASE_S);
        state.camera.current_zoom += (zoom - state.camera.current_zoom) * ease;
        state.camera.bop_multiplier = 1.0;
    }

    // Music fades.
    if let Some(fade) = active.fade.as_mut() {
        fade.elapsed_s += dt_s;
        let t = (fade.elapsed_s / fade.duration_s.max(1e-6)).min(1.0) as f32;
        active.music_volume = fade.from + (fade.to - fade.from) * t;
        if t >= 1.0 {
            active.fade = None;
        }
    }
    if let Some(music) = active.music
        && let Ok((_, Some(mut sink), _)) = sinks.get_mut(music)
        && (sink.volume().to_linear() - active.music_volume).abs() > 1e-4
    {
        sink.set_volume(Volume::Linear(active.music_volume));
    }

    // The gameplay camera tweens are stopped on this screen; flashes and fades still run.
    state.advance_screen_effects(dt_s);

    // Screen fade to black, held until the retry; pixel songs fade in ten steps.
    if let Some((elapsed_s, duration_s, pixel)) = active.screen_fade.as_mut() {
        *elapsed_s += dt_s;
        let mut alpha = (*elapsed_s / duration_s.max(1e-6)).min(1.0) as f32;
        if *pixel {
            alpha = (alpha * 10.0).floor() / 10.0;
        }
        state.camera.overlay_fade_color = [0.0, 0.0, 0.0, alpha];
        state.camera.overlay_fade_hold = true;
        state.camera.overlay_fade_timer_s = 0.0;
    }
}

/// `name` with the Game Over animation suffix when the character has that variant.
fn death_anim(
    controller: &crate::animations::AnimationController,
    name: &str,
    suffix: &str,
) -> String {
    let suffixed = format!("{name}{suffix}");
    if !suffix.is_empty() && controller.has_animation(&suffixed) {
        suffixed
    } else {
        name.to_string()
    }
}

/// A roll in `[0, 1)` for the rare fakeout animation, mixed from the clock and the deaths.
fn roll(nanos: u128, deaths: u32) -> f64 {
    let mut x = (nanos as u64) ^ (u64::from(deaths) << 32) ^ 0x9E37_79B9_7F4A_7C15;
    x ^= x >> 33;
    x = x.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    x ^= x >> 33;
    (x >> 11) as f64 / (1u64 << 53) as f64
}
