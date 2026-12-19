//! Game side of the script audio-effect API (`api::audio_fx`): resolves targets to effect
//! chains, keeps which chain each named effect lives in, runs beat tweens on the song clock and
//! resets everything scripts changed when the song is unloaded. Effect scripts are loaded here
//! and their failures and late blocks are reported to the script error overlay.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;

use bevy::prelude::*;

use crate::audio::SongAudioPlayer;
use crate::core::audio::backend::{AudioOutput, AudioRoute, AudioSink};
use crate::core::audio::fx::param::ParamSet;
use crate::core::audio::fx::{BusId, FxChain, FxError, MixBuses, ScriptEffect, ScriptFxStatus};
use crate::mods::ModRegistry;
use crate::scripting::effects::{load_effect_script, load_effect_wasm};
use crate::scripting::{AudioFxCommand, AudioTarget, ScriptHost};
use crate::utils::easing::EaseKind;

use super::hud_audio::TaggedScriptSound;

/// A parameter glide driven by the song position.
#[derive(Debug, Clone)]
pub(crate) struct FxTween {
    chain: FxChain,
    effect: String,
    param: String,
    from: f32,
    to: f32,
    start_song_ms: f64,
    duration_ms: f64,
    ease: EaseKind,
}

impl FxTween {
    /// Value at song position `song_ms`, and whether the tween has finished.
    pub(crate) fn sample(&self, song_ms: f64) -> (f32, bool) {
        let t = if self.duration_ms > 0.0 {
            ((song_ms - self.start_song_ms) / self.duration_ms).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let k = self.ease.eval(t) as f32;
        (self.from + (self.to - self.from) * k, t >= 1.0)
    }
}

/// Effects, sound routes and tweens created by scripts during the current song.
#[derive(Resource, Default)]
pub(crate) struct ScriptAudioFx {
    /// Effect name → target it was added to.
    effects: HashMap<String, AudioTarget>,
    /// Script sound tag → its chain and bus, applied to every sound played with that tag.
    sounds: HashMap<String, (FxChain, BusId)>,
    tweens: Vec<FxTween>,
    /// Running effect scripts, by effect name.
    scripts: HashMap<String, RunningEffectScript>,
}

/// What the game watches of a running effect script.
pub(crate) struct RunningEffectScript {
    file: String,
    status: Arc<ScriptFxStatus>,
    /// Late blocks already reported.
    late_reported: u64,
}

/// A problem of an effect script for the script error overlay: `(file, message)`.
pub(crate) type EffectScriptIssue = (String, String);

impl ScriptAudioFx {
    /// Route for a script sound about to be spawned with `tag`.
    pub(crate) fn sound_route(&self, tag: &str) -> AudioRoute {
        match self.sounds.get(tag) {
            Some((chain, bus)) => AudioRoute {
                bus: *bus,
                fx: Some(chain.clone()),
            },
            None => AudioRoute::SFX,
        }
    }

    /// Advances every tween to `song_ms`, dropping finished ones.
    pub(crate) fn advance(&mut self, song_ms: f64) {
        self.tweens.retain(|tw| {
            let (value, done) = tw.sample(song_ms);
            // The effect may have been removed meanwhile: then the tween just ends.
            tw.chain.set_param(&tw.effect, &tw.param, value).is_ok() && !done
        });
    }

    pub(crate) fn tween_count(&self) -> usize {
        self.tweens.len()
    }

    /// Undoes everything scripts set up: bus and stem effects, pan, bus volumes, sound routes.
    pub(crate) fn reset(&mut self, buses: Option<&MixBuses>, song: &SongAudioPlayer) {
        if let Some(buses) = buses {
            buses.reset_all();
        }
        song.stem_fx.reset();
        for (chain, _) in self.sounds.values() {
            chain.clear();
        }
        self.effects.clear();
        self.sounds.clear();
        self.tweens.clear();
        self.scripts.clear();
    }

    /// Failures and new late blocks of running effect scripts since the last call.
    pub(crate) fn effect_script_issues(&mut self) -> Vec<EffectScriptIssue> {
        let mut out = Vec::new();
        for script in self.scripts.values_mut() {
            if let Some(err) = script.status.take_error() {
                out.push((
                    script.file.clone(),
                    format!("{err} (the effect now plays dry)"),
                ));
            }
            let late = script.status.late_blocks();
            if late > script.late_reported {
                script.late_reported = late;
                out.push((
                    script.file.clone(),
                    "effect script too slow: some blocks played dry".to_string(),
                ));
            }
        }
        out
    }

    pub(crate) fn effect_script_count(&self) -> usize {
        self.scripts.len()
    }
}

/// Everything a command needs from the world.
pub(crate) struct AudioFxEnv<'a, 'w, 's> {
    pub(crate) buses: Option<&'a MixBuses>,
    pub(crate) song: &'a SongAudioPlayer,
    /// Playing script sounds and their sinks (`None` outside a running app, e.g. in tests).
    pub(crate) sounds: Option<&'a Query<'w, 's, (Entity, &'static mut TaggedScriptSound)>>,
    pub(crate) sinks: Option<&'a Query<'w, 's, &'static mut AudioSink>>,
    /// Where effect scripts are found (`None`: they cannot be loaded).
    pub(crate) mods: Option<&'a ModRegistry>,
}

impl AudioFxEnv<'_, '_, '_> {
    fn bus(&self, name: &str) -> Result<(BusId, FxChain), FxError> {
        self.buses
            .and_then(|b| b.find(name))
            .map(|(id, bus)| (id, bus.fx().clone()))
            .ok_or_else(|| FxError::UnknownTarget(name.to_string()))
    }

    fn output_rate(&self) -> u32 {
        self.buses.map_or(48_000, MixBuses::sample_rate)
    }

    /// Applies `f` to the sink of every playing script sound tagged `tag`.
    fn each_sound_sink(&self, tag: &str, f: impl Fn(&AudioSink)) {
        let (Some(sounds), Some(sinks)) = (self.sounds, self.sinks) else {
            return;
        };
        for (ent, tagged) in sounds {
            if tagged.tag == tag
                && let Ok(sink) = sinks.get(ent)
            {
                f(sink);
            }
        }
    }
}

impl ScriptAudioFx {
    /// Chain and the rate to build effects for, creating a sound's chain on first use.
    fn resolve(
        &mut self,
        target: &AudioTarget,
        env: &AudioFxEnv,
    ) -> Result<(FxChain, u32), FxError> {
        match target {
            AudioTarget::Bus(name) => env.bus(name).map(|(_, c)| (c, env.output_rate())),
            AudioTarget::Stem(role) => Ok((
                env.song.stem_fx.chain(*role).clone(),
                env.song
                    .mix_sample_rate()
                    .unwrap_or_else(|| env.output_rate()),
            )),
            AudioTarget::Sound(tag) => {
                let chain = match self.sounds.get(tag) {
                    Some((chain, _)) => chain.clone(),
                    None => {
                        let chain = FxChain::new();
                        self.sounds.insert(tag.clone(), (chain.clone(), BusId::SFX));
                        // Sounds already playing with this tag pick the chain up now.
                        env.each_sound_sink(tag, |sink| sink.set_fx(Some(chain.clone())));
                        chain
                    }
                };
                Ok((chain, env.output_rate()))
            }
        }
    }

    fn chain_of(&mut self, effect: &str, env: &AudioFxEnv) -> Result<FxChain, FxError> {
        let target = self
            .effects
            .get(effect)
            .cloned()
            .ok_or_else(|| FxError::NoSuchEffect(effect.to_string()))?;
        self.resolve(&target, env).map(|(c, _)| c)
    }

    /// Applies one script command.
    pub(crate) fn apply(&mut self, cmd: &AudioFxCommand, env: &AudioFxEnv) -> Result<(), FxError> {
        match cmd {
            AudioFxCommand::Add { target, name, kind } => {
                // A name is unique across targets: moving it removes it from the old chain.
                if let Some(old) = self.effects.get(name).cloned()
                    && &old != target
                    && let Ok((chain, _)) = self.resolve(&old, env)
                {
                    chain.remove(name);
                }
                let (chain, rate) = self.resolve(target, env)?;
                chain.insert(name, *kind, rate)?;
                self.effects.insert(name.clone(), target.clone());
                self.scripts.remove(name);
            }
            AudioFxCommand::AddScript { target, name, id } => {
                let script_err = |message: String| FxError::Script {
                    id: id.clone(),
                    message,
                };
                let mods = env
                    .mods
                    .ok_or_else(|| script_err("no mod files available".to_string()))?;
                if let Some(old) = self.effects.get(name).cloned()
                    && &old != target
                    && let Ok((chain, _)) = self.resolve(&old, env)
                {
                    chain.remove(name);
                }
                let (chain, rate) = self.resolve(target, env)?;
                let loaded = load_effect_script(mods, id, rate).map_err(script_err)?;
                let params = Arc::new(ParamSet::new(&loaded.params));
                let (effect, status) = ScriptEffect::spawn(
                    loaded.program,
                    Arc::clone(&params),
                    rate,
                    format!("heaven-fx-{name}"),
                )
                .map_err(|e| script_err(format!("cannot start its thread: {e}")))?;
                chain.insert_effect(
                    name,
                    Cow::Owned(format!("script:{id}")),
                    Box::new(effect),
                    params,
                )?;
                self.effects.insert(name.clone(), target.clone());
                self.scripts.insert(
                    name.clone(),
                    RunningEffectScript {
                        file: loaded.file,
                        status,
                        late_reported: 0,
                    },
                );
            }
            AudioFxCommand::AddWasm { target, name, id } => {
                let wasm_err = |message: String| FxError::Script {
                    id: format!("wasm:{id}"),
                    message,
                };
                let mods = env
                    .mods
                    .ok_or_else(|| wasm_err("no mod files available".to_string()))?;
                if let Some(old) = self.effects.get(name).cloned()
                    && &old != target
                    && let Ok((chain, _)) = self.resolve(&old, env)
                {
                    chain.remove(name);
                }
                let (chain, rate) = self.resolve(target, env)?;
                let loaded = load_effect_wasm(mods, id, rate).map_err(wasm_err)?;
                chain.insert_effect(
                    name,
                    Cow::Owned(format!("wasm:{id}")),
                    Box::new(loaded.effect),
                    loaded.params,
                )?;
                self.effects.insert(name.clone(), target.clone());
                // Reported like effect scripts (a failure disables it; it is never late).
                self.scripts.insert(
                    name.clone(),
                    RunningEffectScript {
                        file: loaded.file,
                        status: loaded.status,
                        late_reported: 0,
                    },
                );
            }
            AudioFxCommand::Remove { name } => {
                if let Ok(chain) = self.chain_of(name, env) {
                    chain.remove(name);
                }
                self.effects.remove(name);
                self.scripts.remove(name);
                self.tweens.retain(|t| &t.effect != name);
            }
            AudioFxCommand::Clear { target } => {
                let (chain, _) = self.resolve(target, env)?;
                for name in chain.effect_names() {
                    self.effects.remove(&name);
                    self.scripts.remove(&name);
                    self.tweens.retain(|t| t.effect != name);
                }
                chain.clear();
            }
            AudioFxCommand::Set { name, param, value } => {
                let chain = self.chain_of(name, env)?;
                // A set overrides any glide still running on that parameter.
                self.tweens
                    .retain(|t| !(&t.effect == name && t.param.eq_ignore_ascii_case(param)));
                chain.set_param(name, param, *value)?;
            }
            AudioFxCommand::Tween {
                name,
                param,
                value,
                start_song_ms,
                duration_ms,
                ease,
            } => {
                let chain = self.chain_of(name, env)?;
                let from = chain.param(name, param)?;
                self.tweens
                    .retain(|t| !(&t.effect == name && t.param.eq_ignore_ascii_case(param)));
                self.tweens.push(FxTween {
                    chain,
                    effect: name.clone(),
                    param: param.clone(),
                    from,
                    to: *value,
                    start_song_ms: *start_song_ms,
                    duration_ms: *duration_ms,
                    ease: *ease,
                });
            }
            AudioFxCommand::Bypass { name, bypass } => {
                self.chain_of(name, env)?.set_bypass(name, *bypass)?;
            }
            AudioFxCommand::Pan { target, pan } => {
                let (chain, _) = self.resolve(target, env)?;
                chain.set_pan(*pan);
            }
            AudioFxCommand::CreateBus { name } => {
                let buses = env
                    .buses
                    .ok_or_else(|| FxError::UnknownTarget(name.clone()))?;
                buses.create(name)?;
            }
            AudioFxCommand::BusVolume { name, volume } => {
                let bus = env
                    .buses
                    .and_then(|b| b.find(name))
                    .ok_or_else(|| FxError::UnknownTarget(name.clone()))?;
                bus.1.set_volume(*volume);
            }
            AudioFxCommand::SoundBus { tag, bus } => {
                let (id, _) = env.bus(bus)?;
                self.resolve(&AudioTarget::Sound(tag.clone()), env)?;
                if let Some(entry) = self.sounds.get_mut(tag) {
                    entry.1 = id;
                }
                env.each_sound_sink(tag, |sink| sink.set_bus(id));
            }
        }
        Ok(())
    }
}

/// Runs every audio-effect tween at the current song position.
pub(super) fn advance_audio_fx_tweens(
    state: Res<crate::play::scene::PlayState>,
    mut fx: ResMut<ScriptAudioFx>,
) {
    if fx.tween_count() == 0 {
        return;
    }
    fx.advance(state.conductor.song_position_ms);
}

/// Reports effect-script failures and late blocks to the script error overlay.
pub(super) fn report_effect_script_issues(
    mut fx: ResMut<ScriptAudioFx>,
    mut host: ResMut<ScriptHost>,
) {
    if fx.effect_script_count() == 0 {
        return;
    }
    for (file, message) in fx.effect_script_issues() {
        warn!("[audio_fx] {file}: {message}");
        host.report_runtime_message(&file, Some("process"), message);
    }
}

/// The buses of the output, if there is one.
pub(super) fn output_buses(output: Option<&AudioOutput>) -> Option<&MixBuses> {
    output.map(AudioOutput::buses)
}
