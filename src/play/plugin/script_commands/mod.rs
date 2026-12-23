mod chars;
mod hud_audio;
mod props;
#[cfg(test)]
pub(crate) use props::suffixed_dance_anim;
mod skins;
pub(crate) mod text;

use std::collections::{HashMap, HashSet, VecDeque};

use bevy::prelude::*;

use crate::animations::AnimationController;
use crate::play::playlist::PlayStatePlaylist;
use crate::play::scene::PlayState;
use crate::play::stage::{
    DynamicScriptProp, DynamicScriptText, StageCompositeProp, StagePropVisual,
};
use crate::scripting::{LogLevel, ScriptCommand};

use super::super::shaders::systems::{ShaderScriptCommand, parse_wiggle_effect_type};
use super::{AudioTickParams, ScriptHudAndTextParams, ScriptTickParams};
use chars::handle_char_cmd;
use hud_audio::handle_hud_audio_cmd;
pub(crate) use props::ScriptSparrowData;
use props::build_prop_index_ci;
pub(crate) use props::handle_prop_cmd;
use skins::handle_skin_cmd;
use text::handle_text_cmd;

pub(super) fn apply_ecs_script_commands(
    commands: &mut Commands,
    state: &mut PlayState,
    playlist: &mut PlayStatePlaylist,
    audio_res: &mut AudioTickParams,
    scripts: &mut ScriptTickParams,
    hud_texts: &mut ScriptHudAndTextParams,
    cmds: &[ScriptCommand],
) {
    // Build an indexed lookup when batches address props repeatedly (e.g. per-note visualizers)
    // and invalidate if a spawn/despawn mutates prop entities mid-batch.
    let mut prop_index: Option<HashMap<String, Vec<Entity>>> =
        (cmds.len() >= 2).then(|| build_prop_index_ci(&scripts.props));
    let mut pending_spawned: HashMap<String, Entity> = HashMap::new();
    let mut pending_chars: HashMap<String, Entity> = HashMap::new();
    let mut despawned_chars: HashSet<Entity> = HashSet::new();
    let mut pending_texts: HashMap<String, Entity> = HashMap::new();
    let mut queue: VecDeque<ScriptCommand> = cmds.iter().cloned().collect();
    let mut follow_up: Vec<ScriptCommand> = Vec::new();

    while let Some(cmd_owned) = queue.pop_front() {
        let cmd = &cmd_owned;
        match cmd {
            ScriptCommand::SetDiscordPresence { .. } | ScriptCommand::ClearDiscordPresence => {
                if let Some(rpc) = scripts.discord_rpc.as_deref_mut() {
                    rpc.apply_script_command(cmd, crate::ui::ActiveScene::Play);
                }
            }
            ScriptCommand::Log {
                level,
                mod_id,
                message,
            } => match level {
                LogLevel::Info => info!("[mod:{mod_id}] {message}"),
                LogLevel::Warn => warn!("[mod:{mod_id}] {message}"),
                LogLevel::Error => error!("[mod:{mod_id}] {message}"),
            },
            ScriptCommand::SpawnProp { .. }
            | ScriptCommand::SpawnVideo { .. }
            | ScriptCommand::ControlVideo { .. }
            | ScriptCommand::SpawnAnimatedProp { .. }
            | ScriptCommand::DespawnProp(_)
            | ScriptCommand::SetPropNumber { .. }
            | ScriptCommand::SetPropTint { .. }
            | ScriptCommand::SetPropVisible { .. }
            | ScriptCommand::SetPropFlip { .. }
            | ScriptCommand::SetPropScroll { .. }
            | ScriptCommand::SetPropZ { .. }
            | ScriptCommand::SetPropSize { .. }
            | ScriptCommand::SetPropClip { .. }
            | ScriptCommand::SetPropVelocity { .. }
            | ScriptCommand::SetPropRepeat { .. }
            | ScriptCommand::SetPropAffine { .. }
            | ScriptCommand::SetPropTexture { .. }
            | ScriptCommand::AddPropAnim { .. }
            | ScriptCommand::SetPropIdleSuffix { .. } => {
                handle_prop_cmd(
                    cmd,
                    commands,
                    &scripts.asset_server,
                    &mut scripts.layouts,
                    &mut scripts.images,
                    &scripts.mods,
                    scripts.preload.as_deref_mut(),
                    &mut scripts.props,
                    &scripts.sparrows,
                    &mut hud_texts.texts,
                    &mut prop_index,
                    &mut pending_spawned,
                    &pending_texts,
                );
            }
            ScriptCommand::SetPropOverlay { .. } => {
                handle_prop_cmd(
                    cmd,
                    commands,
                    &scripts.asset_server,
                    &mut scripts.layouts,
                    &mut scripts.images,
                    &scripts.mods,
                    scripts.preload.as_deref_mut(),
                    &mut scripts.props,
                    &scripts.sparrows,
                    &mut hud_texts.texts,
                    &mut prop_index,
                    &mut pending_spawned,
                    &pending_texts,
                );
                handle_text_cmd(
                    cmd,
                    commands,
                    &scripts.asset_server,
                    &scripts.mods,
                    &mut hud_texts.texts,
                    &mut pending_texts,
                );
            }
            ScriptCommand::SpawnText { .. }
            | ScriptCommand::SetText { .. }
            | ScriptCommand::SetTextSpans { .. }
            | ScriptCommand::SetTextStyle { .. }
            | ScriptCommand::SetTextFont { .. } => {
                handle_text_cmd(
                    cmd,
                    commands,
                    &scripts.asset_server,
                    &scripts.mods,
                    &mut hud_texts.texts,
                    &mut pending_texts,
                );
            }
            ScriptCommand::StartDialogue(id) => {
                hud_texts.dialogue.queue_start(id.clone());
            }
            ScriptCommand::SkipDialogue => {
                hud_texts.dialogue.queue_skip();
            }
            ScriptCommand::SetDialogueMusic(playing) => {
                hud_texts.dialogue.pending_cmds.push_back(
                    super::super::cutscene::DialogueRuntimeCmd::SetMusicPlaying(*playing),
                );
            }
            ScriptCommand::PlayDialogueBoxAnim(anim) => {
                hud_texts.dialogue.pending_cmds.push_back(
                    super::super::cutscene::DialogueRuntimeCmd::PlayBoxAnim(anim.clone()),
                );
            }
            ScriptCommand::PlayVideo { path, is_ending } => {
                hud_texts.video.queue_play(path.clone(), *is_ending);
            }
            ScriptCommand::SkipVideo => {
                hud_texts.video.queue_skip();
            }
            ScriptCommand::SetShaderAdjustColor {
                target,
                hue,
                saturation,
                brightness,
                contrast,
            } => {
                scripts
                    .pending_shaders
                    .0
                    .push(ShaderScriptCommand::SetAdjustColor {
                        target: target.clone(),
                        hue: *hue,
                        saturation: *saturation,
                        brightness: *brightness,
                        contrast: *contrast,
                    });
            }
            ScriptCommand::SetShaderDropShadow {
                target,
                color,
                angle_deg,
                distance,
                strength,
                threshold,
                hue,
                saturation,
                brightness,
                contrast,
                use_alt_mask,
                alt_mask_path,
                mask_threshold,
            } => {
                scripts
                    .pending_shaders
                    .0
                    .push(ShaderScriptCommand::SetDropShadow {
                        target: target.clone(),
                        color: *color,
                        angle_deg: *angle_deg,
                        distance: *distance,
                        strength: *strength,
                        threshold: *threshold,
                        hue: *hue,
                        saturation: *saturation,
                        brightness: *brightness,
                        contrast: *contrast,
                        use_alt_mask: *use_alt_mask,
                        alt_mask_path: alt_mask_path.clone(),
                        mask_threshold: *mask_threshold,
                    });
            }
            ScriptCommand::SetShaderWiggle {
                target,
                effect,
                speed,
                frequency,
                amplitude,
            } => {
                scripts
                    .pending_shaders
                    .0
                    .push(ShaderScriptCommand::SetWiggle {
                        target: target.clone(),
                        effect_type: parse_wiggle_effect_type(effect),
                        speed: *speed,
                        frequency: *frequency,
                        amplitude: *amplitude,
                    });
            }
            ScriptCommand::SetCameraRain {
                scale,
                start_intensity,
                end_intensity,
                color,
                time_scale_decay,
            } => {
                scripts
                    .pending_shaders
                    .0
                    .push(ShaderScriptCommand::SetCameraRain {
                        scale: *scale,
                        start_intensity: *start_intensity,
                        end_intensity: *end_intensity,
                        color: *color,
                        time_scale_decay: *time_scale_decay,
                    });
            }
            ScriptCommand::SetShaderOverlayBlend { target, aux_path } => {
                scripts
                    .pending_shaders
                    .0
                    .push(ShaderScriptCommand::SetOverlayBlend {
                        target: target.clone(),
                        aux_path: aux_path.clone(),
                    });
            }
            ScriptCommand::SetShaderRainSprite {
                target,
                scale,
                intensity,
                color,
            } => {
                scripts
                    .pending_shaders
                    .0
                    .push(ShaderScriptCommand::SetRainSprite {
                        target: target.clone(),
                        scale: *scale,
                        intensity: *intensity,
                        color: *color,
                    });
            }
            ScriptCommand::SetShaderBuilding { target, alpha_shit } => {
                scripts
                    .pending_shaders
                    .0
                    .push(ShaderScriptCommand::SetBuilding {
                        target: target.clone(),
                        alpha_shit: *alpha_shit,
                    });
            }
            ScriptCommand::SetShaderFilter { target, filter } => {
                scripts
                    .pending_shaders
                    .0
                    .push(ShaderScriptCommand::SetFilter {
                        target: target.clone(),
                        filter: *filter,
                    });
            }
            ScriptCommand::SetBlendMode { target, mode } => {
                scripts
                    .pending_shaders
                    .0
                    .push(ShaderScriptCommand::SetBlendMode {
                        target: target.clone(),
                        mode: mode.clone(),
                    });
            }
            ScriptCommand::SetCustomShader { target, path } => {
                // GLSL shaders are converted here, where their errors can reach the overlay.
                let glsl = match crate::play::shaders::glsl::load_mod_shader(&scripts.mods, path) {
                    Ok(glsl) => glsl,
                    Err((file, err)) => {
                        warn!("shader({target}): {file}: {err}");
                        scripts.script_host.report_runtime_message(
                            &file,
                            Some("shader"),
                            err.to_string(),
                        );
                        continue;
                    }
                };
                scripts
                    .pending_shaders
                    .0
                    .push(ShaderScriptCommand::SetCustomShader {
                        target: target.clone(),
                        path: path.clone(),
                        glsl,
                    });
            }
            ScriptCommand::SetShaderParam {
                target,
                key,
                values,
            } => {
                scripts
                    .pending_shaders
                    .0
                    .push(ShaderScriptCommand::SetShaderParam {
                        target: target.clone(),
                        key: key.clone(),
                        values: *values,
                    });
            }
            ScriptCommand::SetShaderTex { target, path } => {
                scripts
                    .pending_shaders
                    .0
                    .push(ShaderScriptCommand::SetShaderTex {
                        target: target.clone(),
                        path: path.clone(),
                    });
            }
            ScriptCommand::ClearShader { target } => {
                scripts
                    .pending_shaders
                    .0
                    .push(ShaderScriptCommand::ClearShader {
                        target: target.clone(),
                    });
            }
            ScriptCommand::CopyShader { from, to } => {
                scripts
                    .pending_shaders
                    .0
                    .push(ShaderScriptCommand::CopyShader {
                        from: from.clone(),
                        to: to.clone(),
                    });
            }
            ScriptCommand::SetCamShader { camera, path } => {
                let glsl =
                    match crate::play::shaders::glsl::load_mod_post_shader(&scripts.mods, path) {
                        Ok(glsl) => glsl,
                        Err((file, err)) => {
                            warn!("set_cam_shader({camera}): {file}: {err}");
                            scripts.script_host.report_runtime_message(
                                &file,
                                Some("set_cam_shader"),
                                err.to_string(),
                            );
                            continue;
                        }
                    };
                scripts
                    .pending_shaders
                    .0
                    .push(ShaderScriptCommand::SetCamShader {
                        camera: camera.clone(),
                        path: path.clone(),
                        glsl,
                    });
            }
            ScriptCommand::SetCamShaderVal {
                camera,
                key,
                values,
            } => {
                scripts
                    .pending_shaders
                    .0
                    .push(ShaderScriptCommand::SetCamShaderVal {
                        camera: camera.clone(),
                        key: key.clone(),
                        values: *values,
                    });
            }
            ScriptCommand::ClearCamShader { camera } => {
                scripts
                    .pending_shaders
                    .0
                    .push(ShaderScriptCommand::ClearCamShader {
                        camera: camera.clone(),
                    });
            }
            ScriptCommand::CreateCam {
                id,
                rect,
                zoom,
                pos,
                layer,
                order,
            } => {
                let id = id.clone();
                let rect = *rect;
                let zoom = *zoom;
                let pos = *pos;
                let layer = *layer;
                let order = *order;
                commands.queue(move |world: &mut World| {
                    let window_physical = world
                        .query_filtered::<&Window, With<bevy::window::PrimaryWindow>>()
                        .iter(world)
                        .next()
                        .map_or([1280, 720], |w| [w.physical_width(), w.physical_height()]);
                    let mut existing = None;
                    {
                        let mut q =
                            world.query::<(Entity, &crate::play::camera::sub_camera::SubCamera)>();
                        for (ent, sub) in q.iter(world) {
                            if sub.id.eq_ignore_ascii_case(&id) {
                                existing = Some(ent);
                                break;
                            }
                        }
                    }
                    if let Some(ent) = existing {
                        if let Some(mut sub) =
                            world.get_mut::<crate::play::camera::sub_camera::SubCamera>(ent)
                        {
                            sub.viewport_logical = rect;
                            sub.zoom = zoom;
                            sub.pos = pos;
                            sub.layer = layer;
                            sub.order = order;
                        }
                    } else {
                        let mut cmds = world.commands();
                        crate::play::camera::sub_camera::spawn_sub_camera(
                            &mut cmds,
                            id,
                            rect,
                            zoom,
                            pos,
                            layer,
                            order,
                            window_physical,
                        );
                        world.flush();
                    }
                });
            }
            ScriptCommand::SetCamViewport { id, rect } => {
                let id = id.clone();
                let rect = *rect;
                commands.queue(move |world: &mut World| {
                    let mut q = world.query::<&mut crate::play::camera::sub_camera::SubCamera>();
                    for mut sub in q.iter_mut(world) {
                        if sub.id.eq_ignore_ascii_case(&id) {
                            sub.viewport_logical = rect;
                        }
                    }
                });
            }
            ScriptCommand::SetCamPosId { id, x, y } => {
                let id = id.clone();
                let pos = [*x, *y];
                commands.queue(move |world: &mut World| {
                    let mut q = world.query::<&mut crate::play::camera::sub_camera::SubCamera>();
                    for mut sub in q.iter_mut(world) {
                        if sub.id.eq_ignore_ascii_case(&id) {
                            sub.pos = pos;
                        }
                    }
                });
            }
            ScriptCommand::SetCamZoomId { id, zoom } => {
                let id = id.clone();
                let zoom = *zoom;
                commands.queue(move |world: &mut World| {
                    let mut q = world.query::<&mut crate::play::camera::sub_camera::SubCamera>();
                    for mut sub in q.iter_mut(world) {
                        if sub.id.eq_ignore_ascii_case(&id) {
                            sub.zoom = zoom;
                        }
                    }
                });
            }
            ScriptCommand::SetCamAngleId { id, angle_deg } => {
                let id = id.clone();
                let angle_deg = *angle_deg;
                commands.queue(move |world: &mut World| {
                    let mut q = world.query::<&mut crate::play::camera::sub_camera::SubCamera>();
                    for mut sub in q.iter_mut(world) {
                        if sub.id.eq_ignore_ascii_case(&id) {
                            sub.angle_deg = angle_deg;
                        }
                    }
                });
            }
            ScriptCommand::DestroyCam { id } => {
                let id = id.clone();
                commands.queue(move |world: &mut World| {
                    let mut doomed = Vec::new();
                    {
                        let mut q =
                            world.query::<(Entity, &crate::play::camera::sub_camera::SubCamera)>();
                        for (ent, sub) in q.iter(world) {
                            if sub.id.eq_ignore_ascii_case(&id) {
                                doomed.push(ent);
                            }
                        }
                    }
                    for ent in doomed {
                        let _ = world.despawn(ent);
                    }
                });
            }
            ScriptCommand::SetAtlasSymbolFrame {
                target,
                symbol,
                frame,
            } => {
                for (_, mut actor) in scripts.actors.iter_mut() {
                    if super::actor_matches_target(&actor, target) {
                        actor.set_symbol_frame(symbol, *frame);
                    }
                }
            }
            ScriptCommand::SwapStage { stage_id } => {
                let stage_id = stage_id.clone();
                commands.queue(move |world: &mut World| {
                    use bevy::ecs::system::SystemState;
                    type SwapParams<'w, 's> = (
                        Commands<'w, 's>,
                        Res<'w, crate::mods::ModRegistry>,
                        Res<'w, AssetServer>,
                        ResMut<'w, Assets<TextureAtlasLayout>>,
                        ResMut<'w, Assets<Image>>,
                        ResMut<'w, PlayState>,
                        ResMut<'w, crate::play::stage::StageSyncState>,
                        Option<ResMut<'w, crate::play::stage::StageResource>>,
                        Option<ResMut<'w, crate::play::shaders::systems::StageShaderRuntime>>,
                        Query<
                            'w,
                            's,
                            (Entity, Option<&'static StageCompositeProp>),
                            (With<StagePropVisual>, Without<DynamicScriptProp>),
                        >,
                        Query<'w, 's, Entity, With<crate::play::stage::StageCompositeQuad>>,
                        Query<'w, 's, Entity, With<crate::play::stage::StageCompositePiece>>,
                        Query<
                            'w,
                            's,
                            (Entity, &'static mut crate::play::characters::CharacterActor),
                        >,
                    );
                    let mut sys_state: SystemState<SwapParams> = SystemState::new(world);
                    let Ok((
                        mut cmds,
                        mods,
                        asset_server,
                        mut layouts,
                        mut images,
                        mut st,
                        mut stage_sync,
                        mut stage_res,
                        mut shader_rt,
                        stage_props,
                        stage_quads,
                        stage_pieces,
                        mut actors,
                    )) = sys_state.get_mut(world)
                    else {
                        return;
                    };
                    if let Err(err) = crate::play::stage::swap_stage_runtime(
                        &stage_id,
                        &mut cmds,
                        &mods,
                        &asset_server,
                        &mut layouts,
                        &mut images,
                        &mut st,
                        &mut stage_sync,
                        stage_res.as_deref_mut(),
                        shader_rt.as_deref_mut(),
                        &stage_props,
                        &stage_quads,
                        &stage_pieces,
                        &mut actors,
                    ) {
                        warn!("swap_stage({stage_id}): {err}");
                        sys_state.apply(world);
                        if let Some(mut host) =
                            world.get_resource_mut::<crate::scripting::ScriptHost>()
                        {
                            host.report_runtime_message(
                                &format!("gameplay/stages/{stage_id}"),
                                Some("swap_stage"),
                                err.to_string(),
                            );
                        }
                        return;
                    }
                    sys_state.apply(world);
                });
            }
            ScriptCommand::SetGameOverSuffix { music, sfx, anim } => {
                state.game_over_config.music_suffix = music.clone();
                state.game_over_config.sfx_suffix = sfx.clone();
                state.game_over_config.anim_suffix = anim.clone();
            }
            ScriptCommand::Vibrate {
                duration_s,
                amplitude,
            } => {
                let request = crate::core::input::gamepad::RumbleRequest {
                    duration_s: *duration_s,
                    amplitude: *amplitude,
                };
                commands.queue(move |world: &mut World| {
                    if let Some(mut pending) =
                        world.get_resource_mut::<crate::core::input::gamepad::PendingRumble>()
                    {
                        pending.0.push(request);
                    }
                });
            }
            ScriptCommand::SetGameOverQuote {
                path,
                subtitles,
                delay_s,
            } => {
                state.game_over_config.quote = path.clone();
                state.game_over_config.quote_subtitles = subtitles.clone();
                state.game_over_config.quote_delay_s = *delay_s;
            }
            ScriptCommand::SetGameOverChar(id) => {
                state.game_over_config.character = id.clone();
            }
            ScriptCommand::SetGameOverBg(color) => {
                state.game_over_config.bg_color = *color;
            }
            ScriptCommand::SetGameOverMusic { music, confirm } => {
                state.game_over_config.music_path = music.clone();
                if confirm.is_some() {
                    state.game_over_config.confirm_music_path = confirm.clone();
                }
            }
            ScriptCommand::SetGameOverSound(sfx) => {
                state.game_over_config.death_sfx = sfx.clone();
            }
            ScriptCommand::SetGameOverFlash { color, duration_s } => {
                state.game_over_config.flash_color = *color;
                state.game_over_config.flash_duration = *duration_s;
            }
            ScriptCommand::SetGameOverCanExit(can_exit) => {
                state.game_over_config.can_exit = *can_exit;
            }
            ScriptCommand::SetGameOverCanRetry(can_retry) => {
                state.game_over_config.can_retry = *can_retry;
            }
            ScriptCommand::SetGameOverFollow(follow) => {
                state.game_over_config.camera_follow = *follow;
            }
            ScriptCommand::AudioFx(fx_cmd) => {
                let env = super::audio_fx::AudioFxEnv {
                    buses: super::audio_fx::output_buses(audio_res.output.as_deref()),
                    song: &audio_res.audio,
                    sounds: Some(&hud_texts.tagged_sounds),
                    sinks: Some(&audio_res.sinks),
                    mods: Some(&scripts.mods),
                };
                if let Err(err) = audio_res.fx.apply(fx_cmd, &env) {
                    warn!("[audio_fx] {err}");
                    // Effect scripts are mod code: their load errors belong in the overlay.
                    if let crate::core::audio::fx::FxError::Script { id, message } = &err {
                        scripts.script_host.report_runtime_message(
                            &format!("effects/{id}"),
                            Some("fx_add"),
                            message.clone(),
                        );
                    }
                }
            }
            ScriptCommand::PreloadNoteskins(_)
            | ScriptCommand::SetStrumSkin { .. }
            | ScriptCommand::SetPopupSkin(_) => {
                handle_skin_cmd(cmd, commands, state, audio_res, scripts);
            }
            ScriptCommand::SetBarColors { .. }
            | ScriptCommand::SetIcon { .. }
            | ScriptCommand::SetIconFlip { .. }
            | ScriptCommand::SetIconVisible { .. }
            | ScriptCommand::SetHudElementVisible { .. }
            | ScriptCommand::SetIconScale { .. }
            | ScriptCommand::SetIconBop { .. }
            | ScriptCommand::PlaySfx { .. }
            | ScriptCommand::PreloadSound { .. }
            | ScriptCommand::PlaySound { .. }
            | ScriptCommand::StopSound(_)
            | ScriptCommand::PauseSound { .. }
            | ScriptCommand::SetSoundParam { .. }
            | ScriptCommand::SeekSong(_)
            | ScriptCommand::TakeScreenshot(_)
            | ScriptCommand::LoadSong { .. } => {
                handle_hud_audio_cmd(cmd, commands, audio_res, scripts, hud_texts);
            }
            _ => {
                handle_char_cmd(
                    cmd,
                    commands,
                    state,
                    playlist,
                    scripts,
                    &pending_spawned,
                    &mut pending_chars,
                    &mut despawned_chars,
                    &mut follow_up,
                );
                if !follow_up.is_empty() {
                    for f in follow_up.drain(..).rev() {
                        queue.push_front(f);
                    }
                }
            }
        }
    }
}

pub(crate) type PropsQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut StagePropVisual,
        &'static mut Sprite,
        Option<&'static mut AnimationController>,
        Option<&'static DynamicScriptProp>,
        Option<&'static mut StageCompositeProp>,
    ),
>;

pub(crate) type TextsQuery<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut DynamicScriptText,
        &'static mut Text2d,
        &'static mut TextFont,
        &'static mut TextColor,
        &'static mut bevy::sprite::Anchor,
        Option<&'static mut bevy::sprite::Text2dShadow>,
    ),
>;
