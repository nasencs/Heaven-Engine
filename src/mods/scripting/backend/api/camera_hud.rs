use crate::play::hud::elements::HudElement;
use crate::scripting::api::{ScriptCommand, TweenProp, TweenTarget, parse_hex_rgba};
use crate::scripting::value::ScriptValue;

use super::bindings::{
    ScriptApiEntry, arg_bool, arg_f32, arg_f64, arg_i64, arg_str, vec2_f32_list, vec2_f64_list,
};
use super::context::ScriptContext;

fn api_cam_zoom(ctx: &mut ScriptContext, _: &[ScriptValue]) -> Result<ScriptValue, String> {
    Ok(ScriptValue::Float(ctx.mutable.cam_zoom))
}

fn api_stage_zoom(ctx: &mut ScriptContext, _: &[ScriptValue]) -> Result<ScriptValue, String> {
    Ok(ScriptValue::Float(ctx.snapshot.stage_zoom))
}

fn api_set_zoom(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    ctx.mutable.cam_zoom = arg_f64(args, 0)?;
    ctx.mutable.dirty_cam_zoom = true;
    Ok(ScriptValue::Null)
}

fn api_zoom(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let target = arg_f64(args, 0)?;
    let dur = arg_f64(args, 1)?.max(0.0);
    let ease = if args.len() >= 3 {
        arg_str(args, 2)?
    } else {
        "quadOut"
    };
    ctx.commands.push(ScriptCommand::TweenCameraZoom {
        target,
        duration_s: dur,
        ease: ease.to_string(),
    });
    Ok(ScriptValue::Null)
}

fn api_hud_zoom(ctx: &mut ScriptContext, _: &[ScriptValue]) -> Result<ScriptValue, String> {
    Ok(ScriptValue::Float(ctx.mutable.hud_zoom))
}

fn api_set_hud_zoom(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    ctx.mutable.hud_zoom = arg_f64(args, 0)?;
    ctx.mutable.dirty_hud_zoom = true;
    Ok(ScriptValue::Null)
}

fn api_default_hud_zoom(ctx: &mut ScriptContext, _: &[ScriptValue]) -> Result<ScriptValue, String> {
    Ok(ScriptValue::Float(ctx.mutable.default_hud_zoom))
}

/// `set_default_hud_zoom(z)`: the zoom the HUD settles back to after bops and `set_hud_zoom`
/// (V-Slice's `defaultHUDCameraZoom`). Tween it with `tween("cam", "default_hud_zoom", …)`.
fn api_set_default_hud_zoom(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
) -> Result<ScriptValue, String> {
    ctx.mutable.default_hud_zoom = arg_f64(args, 0)?;
    ctx.mutable.dirty_default_hud_zoom = true;
    Ok(ScriptValue::Null)
}

fn api_cam_pos(ctx: &mut ScriptContext, _: &[ScriptValue]) -> Result<ScriptValue, String> {
    Ok(vec2_f64_list([ctx.mutable.cam_x, ctx.mutable.cam_y]))
}

fn api_set_cam(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let x = arg_f64(args, 0)?;
    let y = arg_f64(args, 1)?;
    ctx.mutable.cam_x = x;
    ctx.mutable.cam_y = y;
    ctx.mutable.dirty_cam_pos = true;
    ctx.snapshot.cam_follow = [x, y];
    Ok(ScriptValue::Null)
}

fn api_cam_follow(ctx: &mut ScriptContext, _: &[ScriptValue]) -> Result<ScriptValue, String> {
    Ok(vec2_f64_list(ctx.snapshot.cam_follow))
}

fn api_set_cam_follow(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
) -> Result<ScriptValue, String> {
    let x = arg_f64(args, 0)?;
    let y = arg_f64(args, 1)?;
    if x.is_finite() && y.is_finite() {
        ctx.snapshot.cam_follow = [x, y];
        ctx.commands.push(ScriptCommand::SetCameraFollow { x, y });
    }
    Ok(ScriptValue::Null)
}

fn api_cam_target_offset(
    ctx: &mut ScriptContext,
    _: &[ScriptValue],
) -> Result<ScriptValue, String> {
    Ok(vec2_f64_list(ctx.snapshot.cam_target_offset))
}

fn api_set_cam_target_offset(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
) -> Result<ScriptValue, String> {
    let x = arg_f64(args, 0)?;
    let y = arg_f64(args, 1)?;
    if x.is_finite() && y.is_finite() {
        ctx.snapshot.cam_target_offset = [x, y];
        ctx.commands
            .push(ScriptCommand::SetCameraTargetOffset { x, y });
    }
    Ok(ScriptValue::Null)
}

fn api_pan_cam(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    ctx.commands.push(ScriptCommand::TweenCameraPos {
        x: arg_f64(args, 0)?,
        y: arg_f64(args, 1)?,
        duration_s: arg_f64(args, 2)?.max(0.0),
        ease: arg_str(args, 3)?.to_string(),
    });
    Ok(ScriptValue::Null)
}

fn api_focus(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    ctx.commands.push(ScriptCommand::FocusCameraTarget(
        arg_str(args, 0)?.to_string(),
    ));
    Ok(ScriptValue::Null)
}

fn api_focus_at(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    ctx.commands.push(ScriptCommand::TweenCameraPos {
        x: arg_f64(args, 0)?,
        y: arg_f64(args, 1)?,
        duration_s: 0.4,
        ease: "quadOut".to_string(),
    });
    Ok(ScriptValue::Null)
}

fn api_reset_cam(ctx: &mut ScriptContext, _: &[ScriptValue]) -> Result<ScriptValue, String> {
    ctx.snapshot.cam_follow = [ctx.mutable.cam_x, ctx.mutable.cam_y];
    ctx.snapshot.cam_target_offset = [0.0, 0.0];
    ctx.commands.push(ScriptCommand::ResetCamera {
        zoom: true,
        tweens: true,
        snap: true,
    });
    Ok(ScriptValue::Null)
}

fn api_stop_cam(ctx: &mut ScriptContext, _: &[ScriptValue]) -> Result<ScriptValue, String> {
    ctx.commands.push(ScriptCommand::CancelCameraTweens);
    Ok(ScriptValue::Null)
}

fn api_cam_bop(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    ctx.commands.push(ScriptCommand::CameraBop {
        game_delta: arg_f64(args, 0)?,
        hud_delta: arg_f64(args, 1)?,
    });
    Ok(ScriptValue::Null)
}

fn api_set_bop(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    ctx.commands.push(ScriptCommand::SetCameraBopConfig {
        intensity: arg_f64(args, 0)?,
        rate: arg_f64(args, 1)?,
    });
    Ok(ScriptValue::Null)
}

fn api_cam_angle(ctx: &mut ScriptContext, _: &[ScriptValue]) -> Result<ScriptValue, String> {
    Ok(ScriptValue::Float(f64::from(ctx.mutable.cam_angle_deg)))
}

fn api_set_cam_angle(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    ctx.mutable.cam_angle_deg = arg_f32(args, 0)?;
    ctx.mutable.dirty_cam_angle = true;
    Ok(ScriptValue::Null)
}

fn api_cam_turn(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let ease = if args.len() >= 3 {
        arg_str(args, 2)?
    } else {
        "quadOut"
    };
    ctx.push_tween(
        TweenTarget::Camera,
        TweenProp::Angle,
        arg_f64(args, 0)?,
        arg_f64(args, 1)?,
        ease,
    );
    Ok(ScriptValue::Null)
}

fn api_hud_angle(ctx: &mut ScriptContext, _: &[ScriptValue]) -> Result<ScriptValue, String> {
    Ok(ScriptValue::Float(f64::from(ctx.mutable.hud_angle_deg)))
}

fn api_set_hud_angle(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    ctx.mutable.hud_angle_deg = arg_f32(args, 0)?;
    ctx.mutable.dirty_hud_angle = true;
    Ok(ScriptValue::Null)
}

fn api_hud_pos(ctx: &mut ScriptContext, _: &[ScriptValue]) -> Result<ScriptValue, String> {
    Ok(vec2_f32_list(ctx.mutable.hud_pos))
}

/// `set_hud_pos(x, y)`: moves the whole HUD layer (strumlines, health bar, score…) by screen
/// pixels, x right and y down. Tween it with `tween("cam", "hud_x" | "hud_y", …)`.
fn api_set_hud_pos(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    ctx.mutable.hud_pos = [arg_f32(args, 0)?, arg_f32(args, 1)?];
    ctx.mutable.dirty_hud_pos = true;
    Ok(ScriptValue::Null)
}

fn api_hud_turn(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let ease = if args.len() >= 3 {
        arg_str(args, 2)?
    } else {
        "quadOut"
    };
    ctx.push_tween(
        TweenTarget::Camera,
        TweenProp::HudAngle,
        arg_f64(args, 0)?,
        arg_f64(args, 1)?,
        ease,
    );
    Ok(ScriptValue::Null)
}

fn push_shake(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
    hud: bool,
) -> Result<ScriptValue, String> {
    ctx.commands.push(ScriptCommand::CameraShake {
        intensity: arg_f32(args, 0)?,
        duration_s: arg_f64(args, 1)?.max(0.0),
        hud,
    });
    Ok(ScriptValue::Null)
}

fn api_shake(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    push_shake(ctx, args, false)
}
fn api_hud_shake(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    push_shake(ctx, args, true)
}

fn push_flash(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
    hud: bool,
) -> Result<ScriptValue, String> {
    ctx.commands.push(ScriptCommand::CameraFlash {
        color: parse_hex_rgba(arg_str(args, 0)?),
        duration_s: arg_f64(args, 1)?.max(0.0),
        hud,
    });
    Ok(ScriptValue::Null)
}

fn api_flash(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    push_flash(ctx, args, true)
}
fn api_game_flash(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    push_flash(ctx, args, false)
}

fn api_fade(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let hud = if args.len() >= 4 {
        arg_bool(args, 3)?
    } else {
        true
    };
    ctx.commands.push(ScriptCommand::CameraFade {
        color: parse_hex_rgba(arg_str(args, 0)?),
        duration_s: arg_f64(args, 1)?.max(0.0),
        fade_in: arg_bool(args, 2)?,
        hud,
    });
    Ok(ScriptValue::Null)
}

fn api_overlay_flash(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    ctx.commands.push(ScriptCommand::OverlayFlash {
        color: parse_hex_rgba(arg_str(args, 0)?),
        duration_s: arg_f64(args, 1)?.max(0.0),
    });
    Ok(ScriptValue::Null)
}

fn api_overlay_fade(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    ctx.commands.push(ScriptCommand::OverlayFade {
        color: parse_hex_rgba(arg_str(args, 0)?),
        duration_s: arg_f64(args, 1)?.max(0.0),
        fade_in: arg_bool(args, 2)?,
    });
    Ok(ScriptValue::Null)
}

fn api_bar_colors(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    ctx.commands.push(ScriptCommand::SetBarColors {
        opp: parse_hex_rgba(arg_str(args, 0)?),
        ply: parse_hex_rgba(arg_str(args, 1)?),
    });
    Ok(ScriptValue::Null)
}

fn api_set_icon(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    ctx.commands.push(ScriptCommand::SetIcon {
        side: arg_str(args, 0)?.to_string(),
        char_id: arg_str(args, 1)?.to_string(),
    });
    Ok(ScriptValue::Null)
}

fn api_icon_flip(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    ctx.commands.push(ScriptCommand::SetIconFlip {
        side: arg_str(args, 0)?.to_string(),
        flip_x: arg_bool(args, 1)?,
    });
    Ok(ScriptValue::Null)
}

fn api_icon_visible(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    ctx.commands.push(ScriptCommand::SetIconVisible {
        side: arg_str(args, 0)?.to_string(),
        visible: arg_bool(args, 1)?,
    });
    Ok(ScriptValue::Null)
}

fn parse_hud_element(name: &str) -> Result<HudElement, String> {
    HudElement::parse(name).ok_or_else(|| {
        let known: Vec<&str> = HudElement::ALL.iter().map(|e| e.key()).collect();
        format!(
            "unknown HUD element '{name}' (expected one of: {})",
            known.join(", ")
        )
    })
}

fn api_hud_element_visible(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
) -> Result<ScriptValue, String> {
    let element = parse_hud_element(arg_str(args, 0)?)?;
    if args.len() < 2 {
        let shown = ctx
            .snapshot
            .hud_elements
            .get(element)
            .unwrap_or(ctx.snapshot.popups_visible);
        return Ok(ScriptValue::Bool(shown));
    }
    let visible = arg_bool(args, 1)?;
    // Later reads in the same hook see the new value.
    if !ctx.snapshot.hud_elements.set(element, visible) {
        ctx.snapshot.popups_visible = visible;
    }
    ctx.commands
        .push(ScriptCommand::SetHudElementVisible { element, visible });
    Ok(ScriptValue::Null)
}

/// Index of a non-popup element in `ScriptStateSnapshot::hud_element_alpha`.
fn hud_alpha_slot(name: &str) -> Result<(HudElement, usize), String> {
    let element = parse_hud_element(name)?;
    HudElement::ALL[..5]
        .iter()
        .position(|e| *e == element)
        .map(|i| (element, i))
        .ok_or_else(|| "the popups have no alpha of their own (use popups_vis)".to_string())
}

fn api_hud_element_alpha(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
) -> Result<ScriptValue, String> {
    let (_, i) = hud_alpha_slot(arg_str(args, 0)?)?;
    Ok(ScriptValue::Float(f64::from(
        ctx.snapshot.hud_element_alpha[i],
    )))
}

fn api_set_hud_element_alpha(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
) -> Result<ScriptValue, String> {
    let (element, i) = hud_alpha_slot(arg_str(args, 0)?)?;
    let alpha = arg_f32(args, 1)?;
    if !alpha.is_finite() {
        return Err("set_hud_element_alpha: alpha must be a number".to_string());
    }
    let duration_s = if args.len() >= 3 {
        arg_f64(args, 2)?.max(0.0)
    } else {
        0.0
    };
    let ease = if args.len() >= 4 {
        arg_str(args, 3)?.to_string()
    } else {
        "linear".to_string()
    };
    if duration_s <= 0.0 {
        // Later reads in the same hook see the new value.
        ctx.snapshot.hud_element_alpha[i] = alpha.clamp(0.0, 1.0);
    }
    ctx.commands.push(ScriptCommand::SetHudElementAlpha {
        element,
        alpha,
        duration_s,
        ease,
    });
    Ok(ScriptValue::Null)
}

fn api_icon_scale(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    ctx.commands.push(ScriptCommand::SetIconScale {
        side: arg_str(args, 0)?.to_string(),
        scale: arg_f32(args, 1)?,
    });
    Ok(ScriptValue::Null)
}

fn api_icon_bop(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let (every, angle_deg) = if args.len() >= 4 {
        (arg_i64(args, 2)? as i32, arg_f32(args, 3)?)
    } else {
        (4, 0.0)
    };
    ctx.commands.push(ScriptCommand::SetIconBop {
        side: arg_str(args, 0)?.to_string(),
        enabled: arg_bool(args, 1)?,
        every,
        angle_deg,
    });
    Ok(ScriptValue::Null)
}

fn api_popup(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let combo = if args.len() >= 2 {
        let cmb = arg_i64(args, 1)?;
        (cmb >= 0).then_some(cmb as u32)
    } else {
        None
    };
    ctx.commands.push(ScriptCommand::SpawnPopup {
        judgement: arg_str(args, 0)?.to_string(),
        combo,
    });
    Ok(ScriptValue::Null)
}

fn api_popups_vis(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    ctx.commands.push(ScriptCommand::SetPopupsConfig {
        visible: Some(arg_bool(args, 0)?),
        offset: None,
    });
    Ok(ScriptValue::Null)
}

fn api_popups_off(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    ctx.commands.push(ScriptCommand::SetPopupsConfig {
        visible: None,
        offset: Some([arg_f32(args, 0)?, arg_f32(args, 1)?]),
    });
    Ok(ScriptValue::Null)
}

fn api_create_cam(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let id = arg_str(args, 0)?.to_string();
    let rect = [
        arg_f32(args, 1)?,
        arg_f32(args, 2)?,
        arg_f32(args, 3)?,
        arg_f32(args, 4)?,
    ];
    let zoom = if args.len() >= 6 {
        arg_f32(args, 5)?.max(0.01)
    } else {
        1.0
    };
    let layer = if args.len() >= 7 {
        arg_i64(args, 6)?.clamp(0, 2) as u8
    } else {
        0
    };
    let order = if args.len() >= 8 {
        arg_i64(args, 7)? as isize
    } else {
        1
    };
    ctx.commands.push(ScriptCommand::CreateCam {
        id,
        rect,
        zoom,
        pos: [0.0, 0.0],
        layer,
        order,
    });
    Ok(ScriptValue::Null)
}

fn api_set_cam_viewport(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
) -> Result<ScriptValue, String> {
    ctx.commands.push(ScriptCommand::SetCamViewport {
        id: arg_str(args, 0)?.to_string(),
        rect: [
            arg_f32(args, 1)?,
            arg_f32(args, 2)?,
            arg_f32(args, 3)?,
            arg_f32(args, 4)?,
        ],
    });
    Ok(ScriptValue::Null)
}

fn api_set_cam_pos_id(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
) -> Result<ScriptValue, String> {
    ctx.commands.push(ScriptCommand::SetCamPosId {
        id: arg_str(args, 0)?.to_string(),
        x: arg_f32(args, 1)?,
        y: arg_f32(args, 2)?,
    });
    Ok(ScriptValue::Null)
}

fn api_set_cam_zoom_id(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
) -> Result<ScriptValue, String> {
    ctx.commands.push(ScriptCommand::SetCamZoomId {
        id: arg_str(args, 0)?.to_string(),
        zoom: arg_f32(args, 1)?.max(0.01),
    });
    Ok(ScriptValue::Null)
}

fn api_set_cam_angle_id(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
) -> Result<ScriptValue, String> {
    ctx.commands.push(ScriptCommand::SetCamAngleId {
        id: arg_str(args, 0)?.to_string(),
        angle_deg: arg_f32(args, 1)?,
    });
    Ok(ScriptValue::Null)
}

fn api_destroy_cam(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    ctx.commands.push(ScriptCommand::DestroyCam {
        id: arg_str(args, 0)?.to_string(),
    });
    Ok(ScriptValue::Null)
}

pub(crate) fn api_entries() -> Vec<ScriptApiEntry> {
    vec![
        ScriptApiEntry::new(&["cam_zoom"], &[0], api_cam_zoom),
        ScriptApiEntry::new(&["stage_zoom"], &[0], api_stage_zoom),
        ScriptApiEntry::new(&["set_zoom"], &[1], api_set_zoom),
        ScriptApiEntry::new(&["zoom"], &[2, 3], api_zoom),
        ScriptApiEntry::new(&["hud_zoom"], &[0], api_hud_zoom),
        ScriptApiEntry::new(&["set_hud_zoom"], &[1], api_set_hud_zoom),
        ScriptApiEntry::new(&["default_hud_zoom"], &[0], api_default_hud_zoom),
        ScriptApiEntry::new(&["set_default_hud_zoom"], &[1], api_set_default_hud_zoom),
        ScriptApiEntry::new(&["cam_pos"], &[0], api_cam_pos),
        ScriptApiEntry::new(&["set_cam"], &[2], api_set_cam),
        ScriptApiEntry::new(&["cam_follow"], &[0], api_cam_follow),
        ScriptApiEntry::new(&["set_cam_follow"], &[2], api_set_cam_follow),
        ScriptApiEntry::new(&["cam_target_offset"], &[0], api_cam_target_offset),
        ScriptApiEntry::new(&["set_cam_target_offset"], &[2], api_set_cam_target_offset),
        ScriptApiEntry::new(&["pan_cam"], &[4], api_pan_cam),
        ScriptApiEntry::new(&["focus"], &[1], api_focus),
        ScriptApiEntry::new(&["focus_at"], &[2], api_focus_at),
        ScriptApiEntry::new(&["reset_cam"], &[0], api_reset_cam),
        ScriptApiEntry::new(&["stop_cam"], &[0], api_stop_cam),
        ScriptApiEntry::new(&["cam_bop"], &[2], api_cam_bop),
        ScriptApiEntry::new(&["set_bop"], &[2], api_set_bop),
        ScriptApiEntry::new(&["cam_angle"], &[0], api_cam_angle),
        ScriptApiEntry::new(&["set_cam_angle"], &[1], api_set_cam_angle),
        ScriptApiEntry::new(&["cam_turn"], &[2, 3], api_cam_turn),
        ScriptApiEntry::new(&["hud_angle"], &[0], api_hud_angle),
        ScriptApiEntry::new(&["set_hud_angle"], &[1], api_set_hud_angle),
        ScriptApiEntry::new(&["hud_turn"], &[2, 3], api_hud_turn),
        ScriptApiEntry::new(&["hud_pos"], &[0], api_hud_pos),
        ScriptApiEntry::new(&["set_hud_pos"], &[2], api_set_hud_pos),
        ScriptApiEntry::new(&["shake"], &[2], api_shake),
        ScriptApiEntry::new(&["hud_shake"], &[2], api_hud_shake),
        ScriptApiEntry::new(&["flash"], &[2], api_flash),
        ScriptApiEntry::new(&["game_flash"], &[2], api_game_flash),
        ScriptApiEntry::new(&["fade"], &[3, 4], api_fade),
        ScriptApiEntry::new(&["overlay_flash"], &[2], api_overlay_flash),
        ScriptApiEntry::new(&["overlay_fade"], &[3], api_overlay_fade),
        ScriptApiEntry::new(&["bar_colors"], &[2], api_bar_colors),
        ScriptApiEntry::new(&["set_icon"], &[2], api_set_icon),
        ScriptApiEntry::new(&["icon_flip"], &[2], api_icon_flip),
        ScriptApiEntry::new(&["icon_visible"], &[2], api_icon_visible),
        ScriptApiEntry::new(&["icon_scale"], &[2], api_icon_scale),
        ScriptApiEntry::new(&["hud_element_visible"], &[1, 2], api_hud_element_visible),
        ScriptApiEntry::new(&["hud_element_alpha"], &[1], api_hud_element_alpha),
        ScriptApiEntry::new(
            &["set_hud_element_alpha"],
            &[2, 3, 4],
            api_set_hud_element_alpha,
        ),
        ScriptApiEntry::new(&["icon_bop"], &[2, 4], api_icon_bop),
        ScriptApiEntry::new(&["popup"], &[1, 2], api_popup),
        ScriptApiEntry::new(&["popups_vis"], &[1], api_popups_vis),
        ScriptApiEntry::new(&["popups_off"], &[2], api_popups_off),
        ScriptApiEntry::new(&["create_cam"], &[5, 6, 7, 8], api_create_cam),
        ScriptApiEntry::new(&["set_cam_viewport"], &[5], api_set_cam_viewport),
        ScriptApiEntry::new(&["set_cam_pos_id"], &[3], api_set_cam_pos_id),
        ScriptApiEntry::new(&["set_cam_zoom_id"], &[2], api_set_cam_zoom_id),
        ScriptApiEntry::new(&["set_cam_angle_id"], &[2], api_set_cam_angle_id),
        ScriptApiEntry::new(&["destroy_cam"], &[1], api_destroy_cam),
    ]
}
