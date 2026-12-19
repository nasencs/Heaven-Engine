//! Audio effects, buses and pan for scripts (both backends).
//!
//! Targets name what an effect or pan applies to:
//! - a bus: `master`, `music`, `sfx`, `ui`, or a bus made with `bus_create`;
//! - a song stem: `stem:inst`, `stem:player`, `stem:opponent`, `stem:spectator`, `stem:shared`;
//! - a script sound: `snd:<tag>` (the tag given to `play_snd`).
//!
//! Effect names are chosen by the script and are unique across targets: adding an effect with a
//! name in use replaces it. A kind `script:<id>` adds the effect script `effects/<id>.rhai` or
//! `.lua` (see `mods::scripting::effects`); it runs on its own thread and delays its target by
//! about 48 ms, which stems hide (they are read ahead) and the song clock accounts for on the
//! `music` and `master` buses. A kind `wasm:<id>` adds the WebAssembly effect
//! `effects/<id>.wasm` (`core::audio::fx::wasm`): it runs on the audio thread without delay,
//! within an instruction budget, and is disabled and reported if it exceeds it or traps. Durations of `fx_tween` are in beats at the current BPM and follow the
//! song clock, so they pause with the song.
//!
//! `audio_bands`, `audio_level` and `audio_bars` read a bus's output or a stem's audio
//! (`stem:<role>`, before its volume) for visualizers, as heard now (the device buffer is
//! accounted for). `audio_bands` / `audio_level`: 0 to 1 on a -60..0 dBFS scale, instant rise,
//! about 0.12 s fall. `audio_bars`: the classic speaker bars (`core::audio::fx::analysis::
//! bar_levels`), 1/16 steps over `db_range` dB (default 40), each bar moving at most
//! `max_step_per_s` per second (default 6). A source that does not exist (yet) or a context
//! without audio reads as silence.

use crate::core::audio::fx::TapSource;
use crate::core::audio::fx::analysis::{
    DEFAULT_BARS_DB_RANGE, DEFAULT_BARS_MAX_STEP_PER_S, DEFAULT_MAX_HZ, DEFAULT_MIN_HZ, MAX_BANDS,
    MAX_BARS,
};
use crate::core::audio::fx::{EffectKind, MAX_BUSES};
use crate::core::audio::sound::TrackRole;
use crate::scripting::api::ScriptCommand;
use crate::scripting::value::ScriptValue;
use crate::utils::easing::EaseKind;

use super::bindings::{ScriptApiEntry, arg_bool, arg_f32, arg_f64, arg_str};
use super::context::ScriptContext;

/// What an effect chain belongs to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioTarget {
    Bus(String),
    Stem(TrackRole),
    Sound(String),
}

impl AudioTarget {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let raw = raw.trim();
        if let Some(stem) = raw.strip_prefix("stem:") {
            let role = match stem.trim().to_ascii_lowercase().as_str() {
                "inst" | "instrumental" => TrackRole::Instrumental,
                "player" | "bf" | "boyfriend" => TrackRole::PlayerVocal,
                "opponent" | "dad" => TrackRole::OpponentVocal,
                "spectator" | "gf" | "girlfriend" => TrackRole::SpectatorVocal,
                "shared" | "voices" | "vocals" => TrackRole::SharedVocal,
                other => {
                    return Err(format!(
                        "unknown stem '{other}' (inst, player, opponent, spectator, shared)"
                    ));
                }
            };
            return Ok(Self::Stem(role));
        }
        if let Some(tag) = raw.strip_prefix("snd:") {
            let tag = tag.trim();
            if tag.is_empty() {
                return Err("empty sound tag in 'snd:'".to_string());
            }
            return Ok(Self::Sound(tag.to_string()));
        }
        if raw.is_empty() {
            return Err("empty audio target".to_string());
        }
        Ok(Self::Bus(raw.to_ascii_lowercase()))
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum AudioFxCommand {
    Add {
        target: AudioTarget,
        name: String,
        kind: EffectKind,
    },
    /// Adds the effect script `effects/<id>`.
    AddScript {
        target: AudioTarget,
        name: String,
        id: String,
    },
    /// Adds the WebAssembly effect `effects/<id>.wasm`.
    AddWasm {
        target: AudioTarget,
        name: String,
        id: String,
    },
    Remove {
        name: String,
    },
    Clear {
        target: AudioTarget,
    },
    Set {
        name: String,
        param: String,
        value: f32,
    },
    Tween {
        name: String,
        param: String,
        value: f32,
        /// Song position when the tween was requested.
        start_song_ms: f64,
        duration_ms: f64,
        ease: EaseKind,
    },
    Bypass {
        name: String,
        bypass: bool,
    },
    Pan {
        target: AudioTarget,
        pan: f32,
    },
    CreateBus {
        name: String,
    },
    BusVolume {
        name: String,
        volume: f32,
    },
    SoundBus {
        tag: String,
        bus: String,
    },
}

fn push(ctx: &mut ScriptContext, cmd: AudioFxCommand) -> Result<ScriptValue, String> {
    ctx.commands.push(ScriptCommand::AudioFx(cmd));
    Ok(ScriptValue::Null)
}

fn effect_name(args: &[ScriptValue], i: usize) -> Result<String, String> {
    let name = arg_str(args, i)?.trim();
    if name.is_empty() {
        return Err("empty effect name".to_string());
    }
    Ok(name.to_string())
}

fn api_fx_add(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let target = AudioTarget::parse(arg_str(args, 0)?)?;
    let name = effect_name(args, 1)?;
    let raw_kind = arg_str(args, 2)?;
    if let Some(id) = raw_kind.trim().strip_prefix("script:") {
        let id = id.trim();
        if id.is_empty() {
            return Err("empty effect script id in 'script:'".to_string());
        }
        let id = id.to_string();
        return push(ctx, AudioFxCommand::AddScript { target, name, id });
    }
    if let Some(id) = raw_kind.trim().strip_prefix("wasm:") {
        let id = id.trim();
        if id.is_empty() {
            return Err("empty effect module id in 'wasm:'".to_string());
        }
        let id = id.to_string();
        return push(ctx, AudioFxCommand::AddWasm { target, name, id });
    }
    let kind = EffectKind::parse(raw_kind).ok_or_else(|| {
        let known: Vec<&str> = EffectKind::ALL.iter().map(|k| k.name()).collect();
        format!(
            "unknown effect kind '{raw_kind}'; known: {}, script:<id> or wasm:<id>",
            known.join(", ")
        )
    })?;
    push(ctx, AudioFxCommand::Add { target, name, kind })
}

fn api_fx_remove(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let name = effect_name(args, 0)?;
    push(ctx, AudioFxCommand::Remove { name })
}

fn api_fx_clear(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let target = AudioTarget::parse(arg_str(args, 0)?)?;
    push(ctx, AudioFxCommand::Clear { target })
}

fn api_fx_set(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let name = effect_name(args, 0)?;
    let param = arg_str(args, 1)?.trim().to_string();
    let value = arg_f32(args, 2)?;
    push(ctx, AudioFxCommand::Set { name, param, value })
}

fn api_fx_tween(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let name = effect_name(args, 0)?;
    let param = arg_str(args, 1)?.trim().to_string();
    let value = arg_f32(args, 2)?;
    let beats = arg_f64(args, 3)?;
    if !beats.is_finite() || beats < 0.0 {
        return Err(format!("fx_tween: beats must be 0 or more, got {beats}"));
    }
    let ease_name = if args.len() >= 5 {
        arg_str(args, 4)?
    } else {
        "linear"
    };
    // `instant` (or zero beats) sets the value at once.
    let Some(ease) = EaseKind::from_name(ease_name, "") else {
        return push(ctx, AudioFxCommand::Set { name, param, value });
    };
    if ease == EaseKind::Linear
        && !matches!(
            ease_name.trim().to_ascii_lowercase().as_str(),
            "" | "linear"
        )
    {
        return Err(format!("unknown ease '{ease_name}'"));
    }
    let duration_ms = beats * ctx.snapshot.beat_length_ms.max(0.0);
    if duration_ms <= 0.0 {
        return push(ctx, AudioFxCommand::Set { name, param, value });
    }
    push(
        ctx,
        AudioFxCommand::Tween {
            name,
            param,
            value,
            start_song_ms: ctx.snapshot.song_position_ms,
            duration_ms,
            ease,
        },
    )
}

fn api_fx_bypass(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let name = effect_name(args, 0)?;
    let bypass = arg_bool(args, 1)?;
    push(ctx, AudioFxCommand::Bypass { name, bypass })
}

fn api_audio_pan(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let target = AudioTarget::parse(arg_str(args, 0)?)?;
    let pan = arg_f32(args, 1)?;
    push(ctx, AudioFxCommand::Pan { target, pan })
}

fn bus_name(args: &[ScriptValue], i: usize) -> Result<String, String> {
    let name = arg_str(args, i)?.trim().to_ascii_lowercase();
    if name.is_empty() || name.contains(':') {
        return Err(format!(
            "invalid bus name '{name}' (not empty, no ':'; at most {MAX_BUSES} buses)"
        ));
    }
    Ok(name)
}

fn api_bus_create(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let name = bus_name(args, 0)?;
    push(ctx, AudioFxCommand::CreateBus { name })
}

fn api_bus_volume(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let name = bus_name(args, 0)?;
    let volume = arg_f32(args, 1)?;
    push(ctx, AudioFxCommand::BusVolume { name, volume })
}

fn api_snd_bus(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let tag = arg_str(args, 0)?.trim().to_string();
    let bus = bus_name(args, 1)?;
    push(ctx, AudioFxCommand::SoundBus { tag, bus })
}

/// Bus or stem an analysis reads; script sounds cannot be analysed.
fn analysis_source(raw: &str) -> Result<AudioTarget, String> {
    match AudioTarget::parse(raw)? {
        AudioTarget::Sound(tag) => Err(format!(
            "snd:{tag}: script sounds cannot be analysed (use a bus or a stem)"
        )),
        AudioTarget::Bus(name) if name.contains(':') => Err(format!("invalid bus name '{name}'")),
        target => Ok(target),
    }
}

fn tap_source(target: &AudioTarget) -> Option<TapSource<'_>> {
    match target {
        AudioTarget::Bus(name) => Some(TapSource::Bus(name)),
        AudioTarget::Stem(role) => Some(TapSource::Stem(*role)),
        AudioTarget::Sound(_) => None,
    }
}

fn float_list(values: Vec<f32>) -> ScriptValue {
    ScriptValue::List(
        values
            .into_iter()
            .map(|v| ScriptValue::Float(f64::from(v)))
            .collect(),
    )
}

fn count_arg(args: &[ScriptValue], i: usize, func: &str, max: usize) -> Result<usize, String> {
    let count = arg_f64(args, i)?;
    if !(1.0..=max as f64).contains(&count) {
        return Err(format!("{func}: count must be 1 to {max}, got {count}"));
    }
    Ok(count as usize)
}

fn api_audio_bands(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let target = analysis_source(arg_str(args, 0)?)?;
    let count = count_arg(args, 1, "audio_bands", MAX_BANDS)?;
    let (min_hz, max_hz) = if args.len() >= 4 {
        (arg_f32(args, 2)?, arg_f32(args, 3)?)
    } else {
        (DEFAULT_MIN_HZ, DEFAULT_MAX_HZ)
    };
    if !(min_hz.is_finite() && max_hz.is_finite() && min_hz > 0.0 && max_hz > min_hz) {
        return Err(format!(
            "audio_bands: need 0 < min_hz < max_hz, got {min_hz} and {max_hz}"
        ));
    }
    let levels = ctx
        .snapshot
        .audio
        .as_ref()
        .zip(tap_source(&target))
        .and_then(|(a, src)| a.bands(src, count, min_hz, max_hz))
        .unwrap_or_else(|| vec![0.0; count]);
    Ok(float_list(levels))
}

fn api_audio_bars(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let target = analysis_source(arg_str(args, 0)?)?;
    let count = count_arg(args, 1, "audio_bars", MAX_BARS)?;
    let (db_range, max_step) = if args.len() >= 4 {
        (arg_f32(args, 2)?, arg_f32(args, 3)?)
    } else {
        (DEFAULT_BARS_DB_RANGE, DEFAULT_BARS_MAX_STEP_PER_S)
    };
    if !(db_range.is_finite() && db_range > 0.0 && max_step.is_finite() && max_step >= 0.0) {
        return Err(format!(
            "audio_bars: need db_range > 0 and max_step_per_s >= 0, got {db_range} and {max_step}"
        ));
    }
    let levels = ctx
        .snapshot
        .audio
        .as_ref()
        .zip(tap_source(&target))
        .and_then(|(a, src)| a.bars(src, count, db_range, max_step))
        .unwrap_or_else(|| vec![0.0; count]);
    Ok(float_list(levels))
}

fn api_audio_level(ctx: &mut ScriptContext, args: &[ScriptValue]) -> Result<ScriptValue, String> {
    let target = analysis_source(arg_str(args, 0)?)?;
    let level = ctx
        .snapshot
        .audio
        .as_ref()
        .zip(tap_source(&target))
        .and_then(|(a, src)| a.level(src))
        .unwrap_or(0.0);
    Ok(ScriptValue::Float(f64::from(level)))
}

pub(crate) fn api_entries() -> Vec<ScriptApiEntry> {
    vec![
        ScriptApiEntry::new(&["fx_add"], &[3], api_fx_add),
        ScriptApiEntry::new(&["fx_remove"], &[1], api_fx_remove),
        ScriptApiEntry::new(&["fx_clear"], &[1], api_fx_clear),
        ScriptApiEntry::new(&["fx_set"], &[3], api_fx_set),
        ScriptApiEntry::new(&["fx_tween"], &[4, 5], api_fx_tween),
        ScriptApiEntry::new(&["fx_bypass"], &[2], api_fx_bypass),
        ScriptApiEntry::new(&["audio_pan"], &[2], api_audio_pan),
        ScriptApiEntry::new(&["bus_create"], &[1], api_bus_create),
        ScriptApiEntry::new(&["bus_volume"], &[2], api_bus_volume),
        ScriptApiEntry::new(&["snd_bus"], &[2], api_snd_bus),
        ScriptApiEntry::new(&["audio_bands"], &[2, 4], api_audio_bands),
        ScriptApiEntry::new(&["audio_level"], &[1], api_audio_level),
        ScriptApiEntry::new(&["audio_bars"], &[2, 4], api_audio_bars),
    ]
}
