//! Cutscene timelines: data files (`gameplay/cutscenes/<id>.json`) and the scripting API
//! (`start_cutscene`) describe one timeline of parallel tracks; each track runs its steps in
//! order. Dialogue and video are step kinds of the timeline, not separate systems.
//!
//! ```json
//! {
//!   "skippable": true,
//!   "hide_hud": true,
//!   "triggers": [{ "song": "ugh", "at": "start", "story_only": true }],
//!   "tracks": [
//!     [ { "type": "camera", "zoom": 1.3, "duration_s": 1.0, "wait": true },
//!       { "type": "dialogue", "id": "ugh-intro" } ],
//!     [ { "type": "wait_beats", "beats": 2 },
//!       { "type": "anim", "target": "dad", "anim": "singUP" } ]
//!   ]
//! }
//! ```
//!
//! `steps` may replace `tracks` for a single track. Step kinds: `dialogue` (`id`), `video`
//! (`path`), `camera` (`zoom`, `x`/`y`, `focus`, `duration_s`, `ease`, `wait`), `anim`
//! (`target`, `anim`), `sound` (`path`, `tag`, `volume`), `audio_fx` (`op`: add, remove,
//! clear, set, tween, bypass or pan, and `args` as for `fx_<op>` / `audio_pan`), `call` (`fn`,
//! `args`: any scripting API function), `wait` (`seconds`), `wait_beats` (`beats`, at the BPM
//! when the step starts) and `wait_input` (the accept key). Every step but the waits becomes
//! calls of the scripting API, so a step does exactly what the same call does from a script;
//! calls are checked against the API (name and argument count) when the file is read.
//!
//! Triggers: `at` is `start` (before the countdown, once per song load), `end` (when the song
//! finishes, before the results), or `beat` (with `beat`, once the song reaches it). A
//! `PlayCutscene` chart event plays a cutscene by id at its time. While a `start` or `end`
//! cutscene plays, note input is locked and the countdown or song end waits for it.

use std::collections::VecDeque;
use std::sync::Arc;

use serde_json::Value;

use crate::scripting::api::find_api_entry;
use crate::scripting::value::ScriptValue;

/// Folder of cutscene files, relative to a mod root.
pub const CUTSCENE_DIR: &str = "gameplay/cutscenes";

/// Frames a dialogue or video step waits for its media to start before it counts as done
/// (missing files never start).
pub const MEDIA_START_FRAMES: u32 = 15;

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum CutsceneError {
    #[error("cutscene '{id}' not found ({dir}/{id}.json)", dir = CUTSCENE_DIR)]
    NotFound { id: String },
    #[error("cutscene '{id}': {message}")]
    Invalid { id: String, message: String },
}

/// One scripting API call made by a step.
#[derive(Debug, Clone, PartialEq)]
pub struct ApiCall {
    pub func: String,
    pub args: Vec<ScriptValue>,
}

/// What a step waits for after its calls, before its track moves on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StepWait {
    None,
    Seconds(f64),
    Beats(f64),
    Input,
    Dialogue,
    Video,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    /// The step's `type`, as given to the `cutscene_step` hook.
    pub kind: String,
    pub calls: Vec<ApiCall>,
    pub wait: StepWait,
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum TriggerAt {
    Start,
    End,
    Beat(f64),
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Trigger {
    /// Song id, compared without case.
    pub song: String,
    pub at: TriggerAt,
    #[serde(default)]
    pub story_only: bool,
    /// Optional difficulty ids (case-insensitive exact match against current difficulty id).
    #[serde(default)]
    pub difficulties: Vec<String>,
    /// Optional variation ids (case-insensitive match against current variation;
    /// `"default"` or `""` matches non-prefixed diffs / default variation).
    #[serde(default)]
    pub variations: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Cutscene {
    pub id: String,
    pub tracks: Vec<Vec<Step>>,
    pub skippable: bool,
    /// `None`: hide for `start` / `end` cutscenes, keep the HUD for the others.
    pub hide_hud: Option<bool>,
    pub triggers: Vec<Trigger>,
}

fn obj_str<'a>(obj: &'a serde_json::Map<String, Value>, key: &str) -> Option<&'a str> {
    obj.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn obj_f64(obj: &serde_json::Map<String, Value>, key: &str) -> Result<Option<f64>, String> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_f64()
            .filter(|n| n.is_finite())
            .map(Some)
            .ok_or_else(|| format!("'{key}' must be a number")),
    }
}

fn obj_bool(obj: &serde_json::Map<String, Value>, key: &str) -> Result<Option<bool>, String> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v
            .as_bool()
            .map(Some)
            .ok_or_else(|| format!("'{key}' must be true or false")),
    }
}

fn required_str<'a>(
    obj: &'a serde_json::Map<String, Value>,
    key: &str,
    kind: &str,
) -> Result<&'a str, String> {
    obj_str(obj, key).ok_or_else(|| format!("'{kind}' step needs a '{key}' string"))
}

fn call(func: &str, args: Vec<ScriptValue>) -> Result<ApiCall, String> {
    let entry =
        find_api_entry(func).ok_or_else(|| format!("unknown scripting function '{func}'"))?;
    if !entry.arities.contains(&args.len()) {
        return Err(format!(
            "'{func}' takes {:?} arguments, got {}",
            entry.arities,
            args.len()
        ));
    }
    Ok(ApiCall {
        func: func.to_string(),
        args,
    })
}

fn json_args(obj: &serde_json::Map<String, Value>) -> Result<Vec<ScriptValue>, String> {
    match obj.get("args") {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => Ok(items.iter().map(ScriptValue::from_json).collect()),
        Some(_) => Err("'args' must be a list".to_string()),
    }
}

fn camera_step(obj: &serde_json::Map<String, Value>) -> Result<(Vec<ApiCall>, StepWait), String> {
    let duration_s = obj_f64(obj, "duration_s")?.unwrap_or(0.0).max(0.0);
    let ease = obj_str(obj, "ease").unwrap_or("quadOut").to_string();
    let mut calls = Vec::new();
    if let Some(target) = obj_str(obj, "focus") {
        calls.push(call(
            "focus",
            vec![ScriptValue::String(target.to_string())],
        )?);
    }
    match (obj_f64(obj, "x")?, obj_f64(obj, "y")?) {
        (Some(x), Some(y)) => calls.push(call(
            "pan_cam",
            vec![
                ScriptValue::Float(x),
                ScriptValue::Float(y),
                ScriptValue::Float(duration_s),
                ScriptValue::String(ease.clone()),
            ],
        )?),
        (None, None) => {}
        _ => return Err("'camera' step needs both 'x' and 'y'".to_string()),
    }
    if let Some(zoom) = obj_f64(obj, "zoom")? {
        calls.push(call(
            "zoom",
            vec![
                ScriptValue::Float(zoom),
                ScriptValue::Float(duration_s),
                ScriptValue::String(ease),
            ],
        )?);
    }
    if calls.is_empty() {
        return Err("'camera' step needs 'zoom', 'x'/'y' or 'focus'".to_string());
    }
    let wait = if obj_bool(obj, "wait")?.unwrap_or(false) && duration_s > 0.0 {
        StepWait::Seconds(duration_s)
    } else {
        StepWait::None
    };
    Ok((calls, wait))
}

fn parse_step(value: &Value) -> Result<Step, String> {
    let obj = value
        .as_object()
        .ok_or_else(|| "a step must be an object".to_string())?;
    let kind = obj_str(obj, "type")
        .ok_or_else(|| "a step needs a 'type'".to_string())?
        .to_ascii_lowercase();
    let s = |v: &str| ScriptValue::String(v.to_string());
    let (calls, wait) = match kind.as_str() {
        "dialogue" => (
            vec![call(
                "start_dialogue",
                vec![s(required_str(obj, "id", &kind)?)],
            )?],
            StepWait::Dialogue,
        ),
        "video" => (
            vec![call(
                "play_video",
                vec![s(required_str(obj, "path", &kind)?)],
            )?],
            StepWait::Video,
        ),
        "camera" => camera_step(obj)?,
        "anim" => (
            vec![call(
                "play_anim",
                vec![
                    s(required_str(obj, "target", &kind)?),
                    s(required_str(obj, "anim", &kind)?),
                ],
            )?],
            StepWait::None,
        ),
        "sound" => {
            let volume = obj_f64(obj, "volume")?.unwrap_or(1.0);
            (
                vec![call(
                    "play_snd",
                    vec![
                        s(obj_str(obj, "tag").unwrap_or("cutscene")),
                        s(required_str(obj, "path", &kind)?),
                        ScriptValue::Float(volume),
                    ],
                )?],
                StepWait::None,
            )
        }
        "audio_fx" => {
            let op = required_str(obj, "op", &kind)?.to_ascii_lowercase();
            let func = match op.as_str() {
                "pan" => "audio_pan".to_string(),
                "add" | "remove" | "clear" | "set" | "tween" | "bypass" => format!("fx_{op}"),
                other => return Err(format!("unknown audio_fx op '{other}'")),
            };
            (vec![call(&func, json_args(obj)?)?], StepWait::None)
        }
        "call" => (
            vec![call(required_str(obj, "fn", &kind)?, json_args(obj)?)?],
            StepWait::None,
        ),
        "wait" => {
            let seconds = obj_f64(obj, "seconds")?
                .ok_or_else(|| "'wait' step needs 'seconds'".to_string())?;
            (Vec::new(), StepWait::Seconds(seconds.max(0.0)))
        }
        "wait_beats" => {
            let beats = obj_f64(obj, "beats")?
                .ok_or_else(|| "'wait_beats' step needs 'beats'".to_string())?;
            (Vec::new(), StepWait::Beats(beats.max(0.0)))
        }
        "wait_input" => (Vec::new(), StepWait::Input),
        other => return Err(format!("unknown step type '{other}'")),
    };
    Ok(Step { kind, calls, wait })
}

fn parse_track(value: &Value) -> Result<Vec<Step>, String> {
    let items = value
        .as_array()
        .ok_or_else(|| "a track must be a list of steps".to_string())?;
    items
        .iter()
        .enumerate()
        .map(|(i, step)| parse_step(step).map_err(|e| format!("step {}: {e}", i + 1)))
        .collect()
}

fn obj_str_list(obj: &serde_json::Map<String, Value>, key: &str) -> Result<Vec<String>, String> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(items)) => items
            .iter()
            .map(|item| {
                item.as_str()
                    .map(|s| s.trim().to_ascii_lowercase())
                    .ok_or_else(|| format!("'{key}' must contain strings"))
            })
            .collect(),
        Some(_) => Err(format!("'{key}' must be a list of strings")),
    }
}

/// Checks whether a cutscene trigger matches the current difficulty id and variation.
///
/// - Non-empty `difficulties` requires a case-insensitive exact match against `difficulty`.
/// - Non-empty `variations` requires a case-insensitive match against `variation`
///   (or, when `variation` is empty, a `<variation>-` prefix on `difficulty`).
///   `"default"` or `""` matches non-prefixed difficulties / default variation.
pub fn trigger_matches_difficulty_variation(
    trigger: &Trigger,
    difficulty: &str,
    variation: &str,
) -> bool {
    let diff = difficulty.trim().to_ascii_lowercase();
    let var = variation.trim().to_ascii_lowercase();

    if !trigger.difficulties.is_empty()
        && !trigger
            .difficulties
            .iter()
            .any(|d| d.trim().eq_ignore_ascii_case(&diff))
    {
        return false;
    }

    if !trigger.variations.is_empty() {
        let matched = trigger.variations.iter().any(|v| {
            let vl = v.trim().to_ascii_lowercase();
            if vl.is_empty() || vl == "default" {
                if !var.is_empty() {
                    var == "default"
                } else {
                    !diff.contains('-')
                }
            } else if !var.is_empty() {
                var == vl
            } else {
                diff.strip_prefix(vl.as_str())
                    .is_some_and(|rest| rest.starts_with('-'))
            }
        });
        if !matched {
            return false;
        }
    }

    true
}

fn parse_trigger(value: &Value) -> Result<Trigger, String> {
    let obj = value
        .as_object()
        .ok_or_else(|| "a trigger must be an object".to_string())?;
    let song = obj_str(obj, "song")
        .ok_or_else(|| "a trigger needs a 'song'".to_string())?
        .to_ascii_lowercase();
    let at = match obj_str(obj, "at").map(str::to_ascii_lowercase).as_deref() {
        Some("start") => TriggerAt::Start,
        Some("end") => TriggerAt::End,
        Some("beat") => TriggerAt::Beat(
            obj_f64(obj, "beat")?.ok_or_else(|| "a 'beat' trigger needs 'beat'".to_string())?,
        ),
        Some(other) => return Err(format!("unknown trigger '{other}' (start, end, beat)")),
        None => return Err("a trigger needs 'at'".to_string()),
    };
    Ok(Trigger {
        song,
        at,
        story_only: obj_bool(obj, "story_only")?.unwrap_or(false),
        difficulties: obj_str_list(obj, "difficulties")?,
        variations: obj_str_list(obj, "variations")?,
    })
}

/// Reads a cutscene from its JSON value. Unknown fields are ignored; unknown step types and
/// unknown scripting functions are errors.
pub fn parse_cutscene(id: &str, value: &Value) -> Result<Cutscene, CutsceneError> {
    let invalid = |message: String| CutsceneError::Invalid {
        id: id.to_string(),
        message,
    };
    let obj = value
        .as_object()
        .ok_or_else(|| invalid("must be a JSON object".to_string()))?;
    let tracks = match (obj.get("tracks"), obj.get("steps")) {
        (Some(Value::Array(tracks)), _) => tracks
            .iter()
            .enumerate()
            .map(|(i, t)| parse_track(t).map_err(|e| invalid(format!("track {}, {e}", i + 1))))
            .collect::<Result<Vec<_>, _>>()?,
        (Some(_), _) => return Err(invalid("'tracks' must be a list of tracks".to_string())),
        (None, Some(steps)) => vec![parse_track(steps).map_err(invalid)?],
        (None, None) => return Err(invalid("needs 'tracks' or 'steps'".to_string())),
    };
    let triggers = match obj.get("triggers") {
        None | Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) => items
            .iter()
            .map(|t| parse_trigger(t).map_err(invalid))
            .collect::<Result<Vec<_>, _>>()?,
        Some(_) => return Err(invalid("'triggers' must be a list".to_string())),
    };
    Ok(Cutscene {
        id: id.to_string(),
        tracks,
        skippable: obj_bool(obj, "skippable").map_err(invalid)?.unwrap_or(true),
        hide_hud: obj_bool(obj, "hide_hud").map_err(invalid)?,
        triggers,
    })
}

/// Reads `gameplay/cutscenes/<id>.json` from the mods. Read each time, so edits apply the next
/// time the cutscene plays.
pub fn load_cutscene(mods: &crate::mods::ModRegistry, id: &str) -> Result<Cutscene, CutsceneError> {
    let rel = format!("{CUTSCENE_DIR}/{id}.json");
    let text = mods.read_to_string_merged(&rel).map_err(|e| {
        if mods.resolve_file(&rel).is_none() {
            CutsceneError::NotFound { id: id.to_string() }
        } else {
            CutsceneError::Invalid {
                id: id.to_string(),
                message: e.to_string(),
            }
        }
    })?;
    let value: Value = serde_json::from_str(&text).map_err(|e| CutsceneError::Invalid {
        id: id.to_string(),
        message: format!("line {}: {e}", e.line()),
    })?;
    parse_cutscene(id, &value)
}

/// Why a cutscene is playing; `start` / `end` ones hold the countdown or the song end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CutsceneOrigin {
    SongStart,
    SongEnd,
    Other,
}

/// Inputs of one timeline frame.
#[derive(Debug, Clone, Copy, Default)]
pub struct CutsceneFrame {
    pub dt_s: f64,
    pub beat_length_ms: f64,
    pub accept_pressed: bool,
    pub dialogue_active: bool,
    pub video_active: bool,
}

/// What a timeline frame asks of the game.
#[derive(Debug, Clone, PartialEq)]
pub enum CutsceneAction {
    StepStarted {
        track: usize,
        step: usize,
        kind: String,
    },
    Call(ApiCall),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Pending {
    Idle,
    Seconds(f64),
    Input,
    Media {
        video: bool,
        seen_active: bool,
        frames: u32,
    },
}

#[derive(Debug, Clone, Copy)]
struct Cursor {
    next: usize,
    pending: Pending,
}

/// A cutscene being played.
#[derive(Debug, Clone)]
pub struct CutscenePlayer {
    pub cutscene: Arc<Cutscene>,
    pub origin: CutsceneOrigin,
    cursors: Vec<Cursor>,
}

impl CutscenePlayer {
    pub fn new(cutscene: Arc<Cutscene>, origin: CutsceneOrigin) -> Self {
        let cursors = vec![
            Cursor {
                next: 0,
                pending: Pending::Idle,
            };
            cutscene.tracks.len()
        ];
        Self {
            cutscene,
            origin,
            cursors,
        }
    }

    pub fn finished(&self) -> bool {
        self.cursors
            .iter()
            .zip(&self.cutscene.tracks)
            .all(|(c, t)| c.pending == Pending::Idle && c.next >= t.len())
    }

    /// Starts over from the first step of every track.
    pub fn restart(&mut self) {
        self.cursors.fill(Cursor {
            next: 0,
            pending: Pending::Idle,
        });
    }

    /// Advances every track by one frame. A step that starts this frame does not see this
    /// frame's time or key press; steps without a wait chain within the frame.
    pub fn advance(&mut self, frame: &CutsceneFrame) -> Vec<CutsceneAction> {
        let mut actions = Vec::new();
        for (track, (cursor, steps)) in self
            .cursors
            .iter_mut()
            .zip(&self.cutscene.tracks)
            .enumerate()
        {
            let mut fresh = false;
            loop {
                if cursor.pending != Pending::Idle {
                    if fresh || !settle(&mut cursor.pending, frame) {
                        break;
                    }
                    cursor.pending = Pending::Idle;
                }
                let Some(step) = steps.get(cursor.next) else {
                    break;
                };
                actions.push(CutsceneAction::StepStarted {
                    track,
                    step: cursor.next,
                    kind: step.kind.clone(),
                });
                actions.extend(step.calls.iter().cloned().map(CutsceneAction::Call));
                cursor.next += 1;
                cursor.pending = match step.wait {
                    StepWait::None => Pending::Idle,
                    StepWait::Seconds(s) => Pending::Seconds(s),
                    StepWait::Beats(b) => {
                        Pending::Seconds(b * frame.beat_length_ms.max(0.0) / 1000.0)
                    }
                    StepWait::Input => Pending::Input,
                    StepWait::Dialogue => Pending::Media {
                        video: false,
                        seen_active: false,
                        frames: 0,
                    },
                    StepWait::Video => Pending::Media {
                        video: true,
                        seen_active: false,
                        frames: 0,
                    },
                };
                fresh = true;
            }
        }
        actions
    }
}

/// Feeds one frame to a wait; true once it is over.
fn settle(pending: &mut Pending, frame: &CutsceneFrame) -> bool {
    match pending {
        Pending::Idle => true,
        Pending::Seconds(left) => {
            *left -= frame.dt_s;
            *left <= 0.0
        }
        Pending::Input => frame.accept_pressed,
        Pending::Media {
            video,
            seen_active,
            frames,
        } => {
            let active = if *video {
                frame.video_active
            } else {
                frame.dialogue_active
            };
            if active {
                *seen_active = true;
                return false;
            }
            *frames += 1;
            *seen_active || *frames >= MEDIA_START_FRAMES
        }
    }
}

/// A cutscene asked for, by id until it is read.
#[derive(Debug, Clone, PartialEq)]
pub enum CutsceneSource {
    Id(String),
    Ready(Arc<Cutscene>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum SkipRequest {
    #[default]
    None,
    /// The `cutscene_skip` hook was sent; the skip happens next frame unless it is canceled.
    Asked,
}

/// Cutscene playback state of a song: the triggers of its cutscenes, the queue and the
/// cutscene playing.
#[derive(Debug, Clone, Default)]
pub struct CutsceneQueue {
    pub playing: Option<CutscenePlayer>,
    queued: VecDeque<(CutsceneSource, CutsceneOrigin)>,
    /// Song whose triggers are registered.
    registered_song: Option<String>,
    /// Current difficulty id for trigger filtering.
    registered_difficulty: String,
    /// Current variation id for trigger filtering.
    registered_variation: String,
    triggers: Vec<(Arc<Cutscene>, Trigger)>,
    fired: Vec<bool>,
    start_done: bool,
    end_done: bool,
    skip: SkipRequest,
    restart: bool,
    /// Calls made by the playing cutscene, run with the scripts on the next script pass.
    pub pending_calls: Vec<(String, ApiCall)>,
    /// The cutscene playing hid the HUD.
    pub hid_hud: bool,
}

impl CutsceneQueue {
    pub fn registered_song(&self) -> Option<&str> {
        self.registered_song.as_deref()
    }

    /// Updates the difficulty and variation context used when matching cutscene triggers.
    /// Called every frame: copies only when the context changed.
    pub fn set_context(&mut self, difficulty: &str, variation: &str) {
        if self.registered_difficulty != difficulty {
            self.registered_difficulty = difficulty.to_string();
        }
        if self.registered_variation != variation {
            self.registered_variation = variation.to_string();
        }
    }

    /// Registers the triggers of `cutscenes` that apply to `song_id` and forgets those of the
    /// previous song.
    pub fn register(&mut self, song_id: &str, story_mode: bool, cutscenes: Vec<Arc<Cutscene>>) {
        let song = song_id.to_ascii_lowercase();
        self.triggers = cutscenes
            .into_iter()
            .flat_map(|c| {
                c.triggers
                    .iter()
                    .filter(|t| t.song == song && (story_mode || !t.story_only))
                    .cloned()
                    .map(|t| (Arc::clone(&c), t))
                    .collect::<Vec<_>>()
            })
            .collect();
        self.fired = vec![false; self.triggers.len()];
        self.registered_song = Some(song_id.to_string());
        self.start_done = false;
        self.end_done = false;
    }

    fn queue_triggered(
        &mut self,
        wanted: impl Fn(TriggerAt) -> bool,
        origin: CutsceneOrigin,
        difficulty: &str,
        variation: &str,
    ) -> bool {
        let mut any = false;
        for ((cutscene, trigger), fired) in self.triggers.iter().zip(self.fired.iter_mut()) {
            if !*fired
                && wanted(trigger.at)
                && trigger_matches_difficulty_variation(trigger, difficulty, variation)
            {
                *fired = true;
                self.queued
                    .push_back((CutsceneSource::Ready(Arc::clone(cutscene)), origin));
                any = true;
            }
        }
        any
    }

    /// Queues the `start` cutscenes the first time the countdown starts; true if any.
    pub fn trigger_start(&mut self) -> bool {
        if self.start_done || self.registered_song.is_none() {
            return false;
        }
        self.start_done = true;
        let diff = self.registered_difficulty.clone();
        let var = self.registered_variation.clone();
        self.queue_triggered(
            |at| at == TriggerAt::Start,
            CutsceneOrigin::SongStart,
            &diff,
            &var,
        )
    }

    /// Queues the `end` cutscenes the first time the song finishes; true if any.
    pub fn trigger_end(&mut self) -> bool {
        if self.end_done || self.registered_song.is_none() {
            return false;
        }
        self.end_done = true;
        let diff = self.registered_difficulty.clone();
        let var = self.registered_variation.clone();
        self.queue_triggered(
            |at| at == TriggerAt::End,
            CutsceneOrigin::SongEnd,
            &diff,
            &var,
        )
    }

    /// Queues the `beat` cutscenes the song has reached.
    pub fn trigger_beats(&mut self, beat: f64) {
        let diff = self.registered_difficulty.clone();
        let var = self.registered_variation.clone();
        self.queue_triggered(
            |at| matches!(at, TriggerAt::Beat(b) if b <= beat),
            CutsceneOrigin::Other,
            &diff,
            &var,
        );
    }

    pub fn request(&mut self, source: CutsceneSource, origin: CutsceneOrigin) {
        self.queued.push_back((source, origin));
    }

    pub fn is_playing(&self) -> bool {
        self.playing.is_some()
    }

    /// A cutscene plays or waits to.
    pub fn is_busy(&self) -> bool {
        self.playing.is_some() || !self.queued.is_empty()
    }

    /// A queued cutscene has this origin.
    pub fn has_queued(&self, origin: CutsceneOrigin) -> bool {
        self.queued.iter().any(|(_, o)| *o == origin)
    }

    pub fn queued_ids_mut(&mut self) -> impl Iterator<Item = &mut CutsceneSource> {
        self.queued.iter_mut().map(|(s, _)| s)
    }

    /// Drops queued cutscenes whose id could not be read.
    pub fn drop_unresolved(&mut self, id: &str) {
        self.queued
            .retain(|(s, _)| !matches!(s, CutsceneSource::Id(i) if i == id));
    }

    /// Takes the next queued cutscene if nothing plays and it is read.
    pub fn take_next(&mut self) -> Option<(Arc<Cutscene>, CutsceneOrigin)> {
        if self.playing.is_some() {
            return None;
        }
        match self.queued.front() {
            Some((CutsceneSource::Ready(_), _)) => match self.queued.pop_front() {
                Some((CutsceneSource::Ready(c), origin)) => Some((c, origin)),
                _ => None,
            },
            _ => None,
        }
    }

    /// Asks to skip the cutscene playing; true if it can be skipped and the
    /// `cutscene_skip` hook should be sent.
    pub fn request_skip(&mut self) -> bool {
        let skippable = self.playing.as_ref().is_some_and(|p| p.cutscene.skippable);
        if skippable && self.skip == SkipRequest::None {
            self.skip = SkipRequest::Asked;
            return true;
        }
        false
    }

    /// A script canceled the `cutscene_skip` hook.
    pub fn cancel_skip(&mut self) {
        self.skip = SkipRequest::None;
    }

    /// Takes a skip asked on an earlier frame and not canceled.
    pub fn take_skip(&mut self) -> bool {
        std::mem::take(&mut self.skip) == SkipRequest::Asked
    }

    pub fn request_restart(&mut self) {
        if self.playing.is_some() {
            self.restart = true;
        }
    }

    pub fn take_restart(&mut self) -> bool {
        std::mem::take(&mut self.restart)
    }

    /// Song retry: stops what plays and lets `end` and `beat` cutscenes play again (`start`
    /// ones play once per song load).
    pub fn rearm_for_retry(&mut self) {
        self.stop_all();
        self.end_done = false;
        for ((_, trigger), fired) in self.triggers.iter().zip(self.fired.iter_mut()) {
            if trigger.at != TriggerAt::Start {
                *fired = false;
            }
        }
    }

    /// Clears the queue, the cutscene playing and pending calls (song reset or exit).
    pub fn stop_all(&mut self) {
        self.playing = None;
        self.queued.clear();
        self.pending_calls.clear();
        self.skip = SkipRequest::None;
        self.restart = false;
        self.hid_hud = false;
    }
}
