//! Menu-screen API: which screen is open, the Story Mode selection, and the look of the
//! main menu and Story Mode (watermarks, backgrounds, difficulty images).
//!
//! Setters only take effect on menu screens; in PlayState the commands are ignored.

use crate::mods::ModRegistry;
use crate::scripting::api::ScriptCommand;
use crate::scripting::value::ScriptValue;

use super::bindings::{ScriptApiEntry, arg_bool, arg_f32, arg_str};
use super::context::ScriptContext;

/// Default main menu background scale (1.2x, as in V-Slice's `MainMenuState`).
const DEFAULT_MENU_BG_SCALE: f32 = 1.2;

/// Validates a script-supplied image path (relative, inside the mod/asset tree) and adds
/// `.png` when it has no extension. An empty path stays empty (= restore the default).
fn image_path(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(String::new());
    }
    // `{diff}` is a placeholder, not a path component; validate with it substituted.
    ModRegistry::normalize_rel_path(&trimmed.replace("{diff}", "diff"))
        .map_err(|_| format!("invalid image path '{raw}'"))?;
    let normalized = trimmed.replace('\\', "/");
    let file_name = normalized.rsplit('/').next().unwrap_or_default();
    if file_name.contains('.') {
        Ok(normalized)
    } else {
        Ok(format!("{normalized}.png"))
    }
}

fn watermark_side(raw: &str) -> Result<bool, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "left" | "l" | "0" => Ok(false),
        "right" | "r" | "1" => Ok(true),
        other => Err(format!(
            "unknown watermark side '{other}' (expected left or right)"
        )),
    }
}

fn api_menu_state(ctx: &mut ScriptContext, _: &[ScriptValue]) -> Result<ScriptValue, String> {
    Ok(ScriptValue::String(ctx.snapshot.menu_state.clone()))
}

fn api_story_level(ctx: &mut ScriptContext, _: &[ScriptValue]) -> Result<ScriptValue, String> {
    Ok(ScriptValue::String(ctx.snapshot.story_level.clone()))
}

fn api_story_diff(ctx: &mut ScriptContext, _: &[ScriptValue]) -> Result<ScriptValue, String> {
    Ok(ScriptValue::String(ctx.snapshot.story_difficulty.clone()))
}

fn api_set_story_diff_image(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
) -> Result<ScriptValue, String> {
    let (level, difficulty, path) = if args.len() >= 3 {
        (
            arg_str(args, 0)?.trim().to_string(),
            arg_str(args, 1)?.trim().to_string(),
            arg_str(args, 2)?,
        )
    } else {
        (
            ctx.snapshot.story_level.clone(),
            ctx.snapshot.story_difficulty.clone(),
            arg_str(args, 0)?,
        )
    };
    let wildcard = |s: String| if s.is_empty() { "*".to_string() } else { s };
    // Only the image of an engine difficulty can change; new difficulty ids are not allowed.
    let difficulty = match wildcard(difficulty) {
        any if any == "*" => any,
        id => crate::play::song::difficulty::canonical_difficulty(&id)
            .ok_or_else(|| crate::play::song::difficulty::unsupported_difficulty_message(&id))?,
    };
    ctx.commands.push(ScriptCommand::SetStoryDiffImage {
        level: wildcard(level),
        difficulty,
        path: image_path(path)?,
    });
    Ok(ScriptValue::Null)
}

fn api_watermark_text(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
) -> Result<ScriptValue, String> {
    let right = if args.is_empty() {
        false
    } else {
        watermark_side(arg_str(args, 0)?)?
    };
    Ok(ScriptValue::String(
        ctx.snapshot.watermark_text[usize::from(right)].clone(),
    ))
}

fn api_set_watermark_text(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
) -> Result<ScriptValue, String> {
    let (right, text) = if args.len() >= 2 {
        (watermark_side(arg_str(args, 0)?)?, arg_str(args, 1)?)
    } else {
        (false, arg_str(args, 0)?)
    };
    ctx.snapshot.watermark_text[usize::from(right)] = text.to_string();
    ctx.commands.push(ScriptCommand::SetWatermarkText {
        right,
        text: text.to_string(),
    });
    Ok(ScriptValue::Null)
}

fn push_menu_bg(ctx: &mut ScriptContext, args: &[ScriptValue], flash: bool) -> Result<(), String> {
    let path = image_path(arg_str(args, 0)?)?;
    let scale = if args.len() >= 2 {
        arg_f32(args, 1)?
    } else {
        DEFAULT_MENU_BG_SCALE
    };
    if !scale.is_finite() || scale <= 0.0 {
        return Err(format!(
            "menu background scale must be positive, got {scale}"
        ));
    }
    ctx.commands
        .push(ScriptCommand::SetMenuBg { flash, path, scale });
    Ok(())
}

fn api_set_menu_bg(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    push_menu_bg(ctx, args, false)?;
    Ok(ScriptValue::Null)
}

fn api_set_menu_flash_bg(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
) -> Result<ScriptValue, String> {
    push_menu_bg(ctx, args, true)?;
    Ok(ScriptValue::Null)
}

/// Validates a sticker pack or playable character id: a single folder name.
fn plain_id(raw: &str, what: &str) -> Result<String, String> {
    let id = raw.trim();
    if id.contains(['/', '\\']) || id == "." || id == ".." {
        return Err(format!("invalid {what} id '{raw}'"));
    }
    Ok(id.to_string())
}

fn api_set_sticker_pack(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
) -> Result<ScriptValue, String> {
    let id = plain_id(arg_str(args, 0)?, "sticker pack")?;
    ctx.commands.push(ScriptCommand::SetStickerPack(id));
    Ok(ScriptValue::Null)
}

fn api_set_results_character(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
) -> Result<ScriptValue, String> {
    let id = plain_id(arg_str(args, 0)?, "playable character")?;
    ctx.commands.push(ScriptCommand::SetResultsCharacter(id));
    Ok(ScriptValue::Null)
}

fn api_skip_results(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let skip = if args.is_empty() {
        true
    } else {
        arg_bool(args, 0)?
    };
    ctx.commands.push(ScriptCommand::SkipResults(skip));
    Ok(ScriptValue::Null)
}

fn opt_str_arg(args: &[ScriptValue], idx: usize) -> Result<Option<String>, String> {
    match args.get(idx) {
        None | Some(ScriptValue::Null) => Ok(None),
        Some(_) => {
            let s = arg_str(args, idx)?.trim();
            Ok((!s.is_empty()).then(|| s.to_string()))
        }
    }
}

fn api_set_discord_presence(
    ctx: &mut ScriptContext,
    args: &[ScriptValue],
) -> Result<ScriptValue, String> {
    let details = arg_str(args, 0)?.to_string();
    let state = opt_str_arg(args, 1)?.unwrap_or_default();
    let large_image = opt_str_arg(args, 2)?;
    let large_text = opt_str_arg(args, 3)?;
    let small_image = opt_str_arg(args, 4)?;
    let small_text = opt_str_arg(args, 5)?;
    ctx.commands.push(ScriptCommand::SetDiscordPresence {
        details,
        state,
        large_image,
        large_text,
        small_image,
        small_text,
    });
    Ok(ScriptValue::Null)
}

fn api_clear_discord_presence(
    ctx: &mut ScriptContext,
    _: &[ScriptValue],
) -> Result<ScriptValue, String> {
    ctx.commands.push(ScriptCommand::ClearDiscordPresence);
    Ok(ScriptValue::Null)
}

pub fn api_entries() -> Vec<ScriptApiEntry> {
    vec![
        ScriptApiEntry::new(&["menu_state"], &[0], api_menu_state),
        ScriptApiEntry::new(&["story_level"], &[0], api_story_level),
        ScriptApiEntry::new(&["story_diff"], &[0], api_story_diff),
        ScriptApiEntry::new(&["set_story_diff_image"], &[1, 3], api_set_story_diff_image),
        ScriptApiEntry::new(&["watermark_text"], &[0, 1], api_watermark_text),
        ScriptApiEntry::new(&["set_watermark_text"], &[1, 2], api_set_watermark_text),
        ScriptApiEntry::new(&["set_menu_bg"], &[1, 2], api_set_menu_bg),
        ScriptApiEntry::new(
            &["set_menu_flash_bg", "set_menu_magenta"],
            &[1, 2],
            api_set_menu_flash_bg,
        ),
        ScriptApiEntry::new(&["set_sticker_pack"], &[1], api_set_sticker_pack),
        ScriptApiEntry::new(&["set_results_character"], &[1], api_set_results_character),
        ScriptApiEntry::new(&["skip_results"], &[0, 1], api_skip_results),
        ScriptApiEntry::new(
            &["set_discord_presence", "discord_rpc"],
            &[1, 2, 3, 4, 5, 6],
            api_set_discord_presence,
        ),
        ScriptApiEntry::new(
            &["clear_discord_presence", "reset_discord_presence"],
            &[0],
            api_clear_discord_presence,
        ),
    ]
}
