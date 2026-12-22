use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const EDITOR_BRIDGE_PROTOCOL_VERSION: &str = "1.5.0";

/// Incoming JSON-Lines request envelope from an external standalone editor (e.g. Heaven Composer).
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct EditorEnvelope {
    #[serde(default)]
    pub id: Option<u64>,
    #[serde(flatten)]
    pub request: EditorRequest,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum EditorRequest {
    Ping,
    GetState,
    GetApiSchema,
    LoadSong {
        song_id: String,
        #[serde(default)]
        difficulty: Option<String>,
        #[serde(default)]
        variation: Option<String>,
        #[serde(default)]
        paused: bool,
    },
    Seek {
        time_ms: f64,
    },
    SetPaused {
        paused: bool,
    },
    SetPlaybackRate {
        rate: f64,
    },
    SetBotplay {
        enabled: bool,
    },
    SetPractice {
        enabled: bool,
    },
    PatchNotes {
        #[serde(default)]
        player_notes: Option<Vec<EditorNotePatch>>,
        #[serde(default)]
        opponent_notes: Option<Vec<EditorNotePatch>>,
    },
    PatchEvents {
        events: Vec<EditorEventPatch>,
    },
    PatchStageProp {
        name: String,
        #[serde(default)]
        position: Option<[f32; 2]>,
        #[serde(default)]
        scale: Option<[f32; 2]>,
        #[serde(default)]
        visible: Option<bool>,
        #[serde(default)]
        opacity: Option<f32>,
        #[serde(default)]
        color: Option<String>,
        #[serde(default)]
        layer: Option<f32>,
    },
    PatchCharacterSlot {
        role: String,
        #[serde(default)]
        position: Option<[f32; 2]>,
        #[serde(default)]
        camera_offset: Option<[f32; 2]>,
        #[serde(default)]
        scale: Option<[f32; 2]>,
    },
    ReloadScript {
        id: String,
        source: String,
    },
    /// Previews a cutscene timeline: `id` reads `gameplay/cutscenes/<id>.json` (as saved
    /// now), `cutscene` plays the given JSON without saving it. It queues behind one playing.
    PlayCutscene {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        cutscene: Option<Value>,
    },
    StartPlaytest {
        #[serde(default)]
        from_ms: f64,
        #[serde(default)]
        botplay: bool,
        #[serde(default)]
        practice: bool,
    },
    /// Leaves the song through the normal exit-to-menu path (same cleanup as the pause menu),
    /// even when the game was started from the command line. `screen`: `root`, `story` or
    /// `freeplay` (default) selects the main-menu screen that opens.
    ExitToMenu {
        #[serde(default)]
        screen: Option<String>,
    },
    /// Title or main menu only: opens a menu screen (`title`, `root`, `story`, `freeplay`,
    /// `options`, `credits`, `character_select`). From the title screen `root`/`story`/`freeplay` transitions to the
    /// main menu; from the main menu `title` transitions back to the title screen.
    OpenMenu {
        screen: String,
    },
    /// Main menu only: starts a song through the same launch path as confirming a freeplay
    /// entry (fade out, loading screen, return to freeplay at the end).
    MenuLaunch {
        song_id: String,
        #[serde(default)]
        difficulty: Option<String>,
        #[serde(default)]
        variation: Option<String>,
    },
    /// Main menu only, with no sub-screen open: opens Freeplay as if the results screen returned
    /// a personal best, so it plays the new-rank animation. `rank` and `old_rank` are clear
    /// rank ids (`marvelous`, `perfect`, `excellent`, `great`, `good`, `loss`); without
    /// `old_rank` no sparks show.
    PreviewFreeplayRank {
        song_id: String,
        #[serde(default)]
        difficulty: Option<String>,
        rank: String,
        #[serde(default)]
        old_rank: Option<String>,
    },
    /// Process memory and asset counters (see `utils::mem_report::MemSnapshot`).
    MemReport,
    /// Returns freed heap memory to the OS (glibc `malloc_trim`; no-op on other platforms).
    /// Profiling aid: tells allocator retention apart from live allocations.
    TrimHeap,
    /// Saves a PNG of the game window to `path` (must end in `.png`; missing parent folders
    /// are created). Works in every scene; the file is written a few frames later.
    Screenshot {
        path: String,
    },
    /// Taps keys as real keyboard input, in order, in any scene: each key is pressed for one
    /// frame and released the next. Names as in `controls.json` (`ArrowDown`, `Enter`, `R`).
    /// Automation aid for driving menus.
    PressKeys {
        keys: Vec<String>,
    },
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct EditorNotePatch {
    pub time_ms: f64,
    pub lane: u8,
    #[serde(default)]
    pub sustain_length_ms: f64,
    #[serde(default)]
    pub kind: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct EditorEventPatch {
    pub time_ms: f64,
    pub kind: String,
    #[serde(default)]
    pub value: Value,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct EditorResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<u64>,
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl EditorResponse {
    pub fn ok(id: Option<u64>, result: Value) -> Self {
        Self {
            id,
            ok: true,
            result: Some(result),
            error: None,
        }
    }

    pub fn err(id: Option<u64>, error: impl Into<String>) -> Self {
        Self {
            id,
            ok: false,
            result: None,
            error: Some(error.into()),
        }
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct EditorTelemetryEvent {
    pub event: String,
    pub data: Value,
}
