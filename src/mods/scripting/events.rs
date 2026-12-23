use std::collections::BTreeMap;

use super::value::ScriptValue;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum HookKind {
    Create,
    Destroy,
    Update,
    SongLoaded,
    SongStart,
    CountdownStart,
    CountdownStep,
    CountdownEnd,
    StepHit,
    BeatHit,
    MeasureHit,
    NoteIncoming,
    NoteSpawn,
    NoteHit,
    OpponentNoteHit,
    NoteMiss,
    GhostMiss,
    HoldDrop,
    SongEvent,
    KeyPress,
    KeyRelease,
    Pause,
    Resume,
    FocusGained,
    FocusLost,
    SubstateOpen,
    SubstateClose,
    DialogueStart,
    DialogueLine,
    DialogueEnd,
    /// A cutscene timeline started (`id`).
    CutsceneStart,
    /// A cutscene step started (`id`, `track`, `step`, `type`; tracks and steps from 0).
    CutsceneStep,
    /// A cutscene finished (`id`, `skipped`).
    CutsceneEnd,
    /// The player asked to skip a cutscene (`id`); canceling the event keeps it playing.
    CutsceneSkip,
    /// A video prop (`spawn_video`) reached its end, or was played without being decodable
    /// (`id`).
    VideoEnd,
    GameOver,
    /// The player confirmed a retry on the Game Over screen (cancelable; `anim` is the confirm
    /// animation and `delay` the seconds to the fade out, both writable).
    GameOverConfirm,
    SongEnd,
    SongRetry,
    /// A menu screen finished opening (`state` field: `main_menu`, `story_menu`, `freeplay`,
    /// `options`, `credits`). Menus only run global scripts that define menu hooks.
    StateChangeEnd,
    /// Per-frame tick on menu screens (`dt`, `state`); gameplay `update` stays PlayState-only.
    MenuUpdate,
    /// Story Mode selection changed (`level`, `difficulty`).
    StorySelectionChange,
    /// Freeplay opened (`state: "freeplay"`, `character`).
    FreeplayOpen,
    /// Freeplay selected song/difficulty changed (`song`, `difficulty`, `variation`, `character`, `random`).
    FreeplaySelect,
    /// Freeplay confirm pressed, before the instrumental choice (`song`, `difficulty`,
    /// `variation`, `character`, `level`; `instrumentals` can be replaced). V-Slice's
    /// `Song.listAltInstrumentalIds`.
    FreeplayInstrumentals,
    /// A Freeplay song is about to start (cancelable; `song`, `difficulty`, `variation`,
    /// `character`, `level`, `random`, `instrumental`).
    FreeplayConfirm,
    /// Freeplay closed (`song`, `difficulty`, `character`).
    FreeplayClose,
    Custom(String),
}

impl HookKind {
    /// Returns the single canonical hook function name (shared by Rhai and Lua).
    pub fn canonical_name(&self) -> &str {
        match self {
            Self::Create => "on_create",
            Self::Destroy => "on_destroy",
            Self::Update => "on_update",
            Self::SongLoaded => "on_song_loaded",
            Self::SongStart => "on_song_start",
            Self::CountdownStart => "on_countdown_start",
            Self::CountdownStep => "on_countdown_step",
            Self::CountdownEnd => "on_countdown_end",
            Self::StepHit => "on_step",
            Self::BeatHit => "on_beat",
            Self::MeasureHit => "on_measure",
            Self::NoteIncoming => "on_note_incoming",
            Self::NoteSpawn => "on_note_spawn",
            Self::NoteHit => "on_hit",
            Self::OpponentNoteHit => "on_opp_hit",
            Self::NoteMiss => "on_miss",
            Self::GhostMiss => "on_ghost_miss",
            Self::HoldDrop => "on_hold_drop",
            Self::SongEvent => "on_event",
            Self::KeyPress => "on_key_press",
            Self::KeyRelease => "on_key_release",
            Self::Pause => "on_pause",
            Self::Resume => "on_resume",
            Self::FocusGained => "on_focus_gained",
            Self::FocusLost => "on_focus_lost",
            Self::SubstateOpen => "on_substate_open",
            Self::SubstateClose => "on_substate_close",
            Self::DialogueStart => "on_dialogue_start",
            Self::DialogueLine => "on_dialogue_line",
            Self::DialogueEnd => "on_dialogue_end",
            Self::CutsceneStart => "on_cutscene_start",
            Self::CutsceneStep => "on_cutscene_step",
            Self::CutsceneEnd => "on_cutscene_end",
            Self::CutsceneSkip => "on_cutscene_skip",
            Self::VideoEnd => "on_video_end",
            Self::GameOver => "on_game_over",
            Self::GameOverConfirm => "on_game_over_confirm",
            Self::SongEnd => "on_song_end",
            Self::SongRetry => "on_retry",
            Self::StateChangeEnd => "on_state_change_end",
            Self::MenuUpdate => "on_menu_update",
            Self::StorySelectionChange => "on_story_change",
            Self::FreeplayOpen => "on_freeplay_open",
            Self::FreeplaySelect => "on_freeplay_select",
            Self::FreeplayInstrumentals => "on_freeplay_instrumentals",
            Self::FreeplayConfirm => "on_freeplay_confirm",
            Self::FreeplayClose => "on_freeplay_close",
            Self::Custom(name) => name.as_str(),
        }
    }
}

/// Standard event property names exposed across scripting backends.
pub const SCRIPT_EVENT_FIELD_NAMES: &[&str] = &[
    "id",
    "dir",
    "note_kind",
    "length",
    "len",
    "hold_len",
    "combo",
    "is_hold",
    "remaining_ms",
    "rem_ms",
    "health_change",
    "score_change",
    "score",
    "hp",
    "step",
    "beat",
    "measure",
    "dt",
    "elapsed",
    "name",
    "value",
    "data",
    "source",
    "judgement",
    "lane",
    "char_id",
    "time",
    "count",
    "is_player",
    "diff_ms",
    "splash",
    "does_notesplash",
    "play_sfx",
    "play_sound",
    "play_anim",
    "scoreable",
    "break_combo",
    "side",
    "key",
    "ctrl",
    "gitaroo",
    "notes",
    "events",
    "instant",
    "state",
    "level",
    "difficulty",
    "params",
    "anim",
    "delay",
];

/// Returns the canonical bidirectional alias for an event field name, if one exists.
pub fn event_key_alias(key: &str) -> Option<&'static str> {
    match key {
        "note_kind" => Some("kind"),
        "kind" => Some("note_kind"),
        "hold_len" | "len" => Some("length"),
        "length" => Some("len"),
        "lane" => Some("dir"),
        "dir" => Some("lane"),
        "rem_ms" => Some("remaining_ms"),
        "remaining_ms" => Some("rem_ms"),
        "splash" => Some("does_notesplash"),
        "does_notesplash" => Some("splash"),
        "play_sfx" => Some("play_sound"),
        "play_sound" => Some("play_sfx"),
        _ => None,
    }
}

#[derive(Debug, Clone)]
pub struct ScriptEvent {
    pub kind: HookKind,
    pub canceled: bool,
    pub propagation_stopped: bool,
    pub data: BTreeMap<String, ScriptValue>,
}

impl ScriptEvent {
    pub fn new(kind: HookKind) -> Self {
        Self {
            kind,
            canceled: false,
            propagation_stopped: false,
            data: BTreeMap::new(),
        }
    }

    pub fn with_field(mut self, key: impl Into<String>, value: impl Into<ScriptValue>) -> Self {
        self.data.insert(key.into(), value.into());
        self
    }

    pub fn cancel(&mut self) {
        self.canceled = true;
    }

    pub fn stop_propagation(&mut self) {
        self.propagation_stopped = true;
    }

    pub fn get(&self, key: &str) -> Option<&ScriptValue> {
        self.data.get(key)
    }

    pub fn set(&mut self, key: impl Into<String>, value: impl Into<ScriptValue>) {
        self.data.insert(key.into(), value.into());
    }

    pub fn has_aliased(&self, key: &str) -> bool {
        self.data.contains_key(key)
            || event_key_alias(key).is_some_and(|alias| self.data.contains_key(alias))
    }

    pub fn get_aliased(&self, key: &str) -> Option<&ScriptValue> {
        self.data
            .get(key)
            .or_else(|| event_key_alias(key).and_then(|alias| self.data.get(alias)))
    }

    /// What scripts read as `e.kind`: the note or event kind when the event carries one,
    /// otherwise the canonical hook name.
    pub fn kind_value(&self) -> ScriptValue {
        self.get_aliased("kind")
            .cloned()
            .unwrap_or_else(|| ScriptValue::from(self.kind.canonical_name()))
    }

    pub fn set_aliased(&mut self, key: impl Into<String>, value: ScriptValue) {
        let key = key.into();
        if let Some(alias) = event_key_alias(&key) {
            self.data.insert(alias.to_string(), value.clone());
        }
        self.data.insert(key, value);
    }

    pub fn get_i64(&self, key: &str) -> Option<i64> {
        self.data.get(key).and_then(ScriptValue::as_i64)
    }

    pub fn get_f64(&self, key: &str) -> Option<f64> {
        self.data.get(key).and_then(ScriptValue::as_f64)
    }

    pub fn get_bool(&self, key: &str) -> Option<bool> {
        self.data.get(key).and_then(ScriptValue::as_bool)
    }

    pub fn get_str(&self, key: &str) -> Option<&str> {
        self.data.get(key).and_then(ScriptValue::as_str)
    }
}
