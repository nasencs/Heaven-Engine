use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

use bevy::input::ButtonState;
use bevy::input::gamepad::Gamepad;
use bevy::input::keyboard::KeyboardInput;
use bevy::input::mouse::{MouseButtonInput, MouseMotion, MouseWheel};
use bevy::prelude::{
    App, KeyCode, MessageReader, Plugin, PreUpdate, Query, ResMut, Resource, warn,
};
use bevy::window::PresentMode;
use heaven_app::{DebugDisplayConfig, DebugDisplayMode, resolve_user_paths};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub mod registry;

pub use registry::{CORE_PREFERENCE_KEYS, DeviceCapabilities, setting_def};

const PREFERENCES_SCHEMA_VERSION: &str = "2.1.1";

/// GPU texture memory/quality trade-off for large projects on weaker hardware.
///
/// `High` uploads textures as decoded RGBA8. `Compressed` encodes them to BC3 (~4x less VRAM and
/// upload memory). `Low` is reserved for future half-resolution support and currently behaves like
/// `Compressed`. Pixel-art (nearest-sampled) textures are never compressed or downscaled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TextureQuality {
    #[default]
    High,
    Compressed,
    Low,
}

impl TextureQuality {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::High => "High",
            Self::Compressed => "Compressed",
            Self::Low => "Low",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "high" | "full" | "uncompressed" | "off" => Some(Self::High),
            "compressed" | "medium" | "bc" | "on" => Some(Self::Compressed),
            "low" | "half" => Some(Self::Low),
            _ => None,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::High => Self::Compressed,
            Self::Compressed => Self::Low,
            Self::Low => Self::High,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::High => Self::Low,
            Self::Compressed => Self::High,
            Self::Low => Self::Compressed,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum VSyncMode {
    Off,
    #[default]
    On,
    Adaptive,
}

impl VSyncMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::On => "On",
            Self::Adaptive => "Adaptive",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "off" | "false" | "0" | "none" => Some(Self::Off),
            "on" | "true" | "1" | "vsync" => Some(Self::On),
            "adaptive" | "relaxed" => Some(Self::Adaptive),
            _ => None,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::On,
            Self::On => Self::Adaptive,
            Self::Adaptive => Self::Off,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::Off => Self::Adaptive,
            Self::On => Self::Off,
            Self::Adaptive => Self::On,
        }
    }

    pub fn to_present_mode(self) -> PresentMode {
        match self {
            Self::Off => PresentMode::AutoNoVsync,
            Self::On => PresentMode::AutoVsync,
            Self::Adaptive => PresentMode::FifoRelaxed,
        }
    }
}

/// Stored form of a `freeplayMenu` value; anything unknown is the V-Slice screen.
pub(crate) fn canonical_freeplay_menu(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "genesis" | "classic" => "genesis",
        _ => "vslice",
    }
}

/// What the line under the health bar shows during a song.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ScoreHudMode {
    /// V-Slice: score only, sitting on the right of the health bar.
    #[default]
    VSlice,
    /// Score and accuracy, centered under the bar.
    Important,
    /// Score, accuracy, combo breaks and the V-Slice clear rank, centered.
    Detailed,
}

impl ScoreHudMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::VSlice => "vslice",
            Self::Important => "important",
            Self::Detailed => "detailed",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::VSlice => "V-SLICE",
            Self::Important => "IMPORTANT",
            Self::Detailed => "DETAILED",
        }
    }

    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "important" | "solo" | "sololoimportante" | "acc" => Self::Important,
            "detailed" | "detail" | "full" => Self::Detailed,
            _ => Self::VSlice,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::VSlice => Self::Important,
            Self::Important => Self::Detailed,
            Self::Detailed => Self::VSlice,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::VSlice => Self::Detailed,
            Self::Important => Self::VSlice,
            Self::Detailed => Self::Important,
        }
    }

    pub fn is_centered(self) -> bool {
        !matches!(self, Self::VSlice)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum DebugDisplayPref {
    Off,
    Simple,
    #[default]
    Advanced,
}

impl DebugDisplayPref {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Simple => "Simple",
            Self::Advanced => "Advanced",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "off" | "false" | "0" | "none" => Some(Self::Off),
            "simple" | "basic" | "fps" => Some(Self::Simple),
            "advanced" | "full" | "true" | "1" => Some(Self::Advanced),
            _ => None,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::Simple,
            Self::Simple => Self::Advanced,
            Self::Advanced => Self::Off,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::Off => Self::Advanced,
            Self::Simple => Self::Off,
            Self::Advanced => Self::Simple,
        }
    }

    pub fn to_app_mode(self) -> DebugDisplayMode {
        match self {
            Self::Off => DebugDisplayMode::Off,
            Self::Simple => DebugDisplayMode::Simple,
            Self::Advanced => DebugDisplayMode::Advanced,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum HapticsMode {
    #[default]
    All,
    #[serde(rename = "Notes Only", alias = "NotesOnly", alias = "notes_only")]
    NotesOnly,
    None,
}

impl HapticsMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::NotesOnly => "Notes Only",
            Self::None => "None",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw
            .trim()
            .to_ascii_lowercase()
            .replace(['_', '-'], " ")
            .as_str()
        {
            "all" | "on" | "true" => Some(Self::All),
            "notes only" | "notesonly" | "notes" => Some(Self::NotesOnly),
            "none" | "off" | "false" => Some(Self::None),
            _ => None,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::All => Self::NotesOnly,
            Self::NotesOnly => Self::None,
            Self::None => Self::All,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::All => Self::None,
            Self::NotesOnly => Self::All,
            Self::None => Self::NotesOnly,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ScreenshotPreferences {
    pub should_hide_mouse: bool,
    pub fancy_preview: bool,
    pub preview_on_save: bool,
}

impl Default for ScreenshotPreferences {
    fn default() -> Self {
        Self {
            should_hide_mouse: true,
            fancy_preview: true,
            preview_on_save: true,
        }
    }
}

/// Audio buffer choices in milliseconds (0: the system's default).
pub const AUDIO_BUFFER_CHOICES_MS: [u32; 4] = [0, 5, 10, 20];

/// Complete V-Slice user preferences schema plus Heaven gameplay extensions.
/// Persisted as JSON in `userdata/preferences.json` (unknown fields are preserved on round-trip).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PreferencesData {
    pub version: String,
    pub framerate: u32,
    pub unlocked_framerate: bool,
    pub vsync_mode: VSyncMode,
    pub naughtyness: bool,
    pub downscroll: bool,
    pub middlescroll: bool,
    pub flashing_lights: bool,
    pub zoom_camera: bool,
    pub subtitles: bool,
    pub debug_display: DebugDisplayPref,
    #[serde(rename = "debugDisplayBGOpacity", alias = "debug_display_bg_opacity")]
    pub debug_display_bg_opacity: u8,
    pub haptics_mode: HapticsMode,
    pub haptics_intensity_multiplier: f32,
    pub auto_pause: bool,
    pub auto_fullscreen: bool,
    pub global_offset: i32,
    pub audio_visual_offset: i32,
    /// Audio device period in milliseconds; 0 lets the system choose. One of
    /// [`AUDIO_BUFFER_CHOICES_MS`].
    pub audio_buffer_ms: u32,
    /// Subtract the output device's latency from the song clock, so gameplay follows the
    /// sound as heard (offsets then only cover what the engine cannot measure).
    pub compensate_output_latency: bool,
    pub strumline_background_opacity: u8,
    #[serde(rename = "enabledDiscordRPC", alias = "enabled_discord_rpc")]
    pub enabled_discord_rpc: bool,
    pub screenshot: ScreenshotPreferences,

    // Heaven gameplay extensions
    pub ghost_tap: bool,
    /// Note splashes and hold covers. Off disables them in every skin and mod unless a script
    /// turns them back on with `splashes_vis(true)`.
    pub note_splashes: bool,
    pub lazer_scoring: bool,
    pub no_shaders: bool,
    pub texture_quality: TextureQuality,
    pub score_hud_mode: String,
    /// Freeplay screen: `"vslice"` or `"genesis"` (a mod or script asking for one wins).
    pub freeplay_menu: String,
    pub note_keybinds: [Vec<String>; 4],
    /// Controller bindings: action name (`"NOTE_LEFT"`) -> inputs (`"South"`, `"LeftStickUp"`).
    /// Actions missing here use the default Xbox layout (`core::input::gamepad`).
    pub gamepad_bindings: BTreeMap<String, Vec<String>>,
    /// Controller to use: `"auto"`, `"none"` (keyboard only) or a controller's OS name.
    pub gamepad_device: String,

    // Mod-defined custom preferences persisted per mod id (mirrors V-Slice `Save.modOptions`).
    pub mod_options: BTreeMap<String, BTreeMap<String, Value>>,

    // Preserve any unrecognized fields on round-trip.
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl Default for PreferencesData {
    fn default() -> Self {
        Self {
            version: PREFERENCES_SCHEMA_VERSION.to_string(),
            framerate: 60,
            unlocked_framerate: false,
            vsync_mode: VSyncMode::On,
            naughtyness: true,
            downscroll: false,
            middlescroll: false,
            flashing_lights: true,
            zoom_camera: true,
            subtitles: true,
            debug_display: DebugDisplayPref::Advanced,
            debug_display_bg_opacity: 55,
            haptics_mode: HapticsMode::All,
            haptics_intensity_multiplier: 1.0,
            auto_pause: false,
            auto_fullscreen: false,
            global_offset: 0,
            audio_visual_offset: 0,
            audio_buffer_ms: 0,
            compensate_output_latency: true,
            strumline_background_opacity: 0,
            enabled_discord_rpc: true,
            screenshot: ScreenshotPreferences::default(),
            ghost_tap: true,
            note_splashes: true,
            lazer_scoring: false,
            no_shaders: false,
            texture_quality: TextureQuality::High,
            score_hud_mode: ScoreHudMode::VSlice.as_str().to_string(),
            freeplay_menu: "vslice".to_string(),
            note_keybinds: default_note_keybind_strings(),
            gamepad_bindings: BTreeMap::new(),
            gamepad_device: "auto".to_string(),
            mod_options: BTreeMap::new(),
            extra: BTreeMap::new(),
        }
    }
}

impl PreferencesData {
    pub fn debug_display_config(&self) -> DebugDisplayConfig {
        DebugDisplayConfig {
            mode: self.debug_display.to_app_mode(),
            bg_opacity: f32::from(self.debug_display_bg_opacity.min(100)) / 100.0,
        }
    }

    pub fn sanitize(&mut self) {
        self.framerate = self.framerate.clamp(30, 500);
        self.debug_display_bg_opacity = self.debug_display_bg_opacity.min(100);
        self.strumline_background_opacity = self.strumline_background_opacity.min(100);
        self.haptics_intensity_multiplier = if self.haptics_intensity_multiplier.is_finite() {
            self.haptics_intensity_multiplier.clamp(0.1, 5.0)
        } else {
            1.0
        };
        self.global_offset = self.global_offset.clamp(-500, 500);
        self.audio_visual_offset = self.audio_visual_offset.clamp(-500, 500);
        if !AUDIO_BUFFER_CHOICES_MS.contains(&self.audio_buffer_ms) {
            self.audio_buffer_ms = 0;
        }
        self.score_hud_mode = self.parsed_score_hud_mode().as_str().to_string();
        self.freeplay_menu = canonical_freeplay_menu(&self.freeplay_menu).to_string();
    }

    pub fn parsed_score_hud_mode(&self) -> ScoreHudMode {
        ScoreHudMode::parse(&self.score_hud_mode)
    }

    pub fn parsed_note_keybinds(&self) -> [Vec<bevy::prelude::KeyCode>; 4] {
        let defaults = crate::input::Controls::default_note_keys();
        std::array::from_fn(|lane| {
            let mut parsed = Vec::new();
            for raw in &self.note_keybinds[lane] {
                if let Some(kc) = crate::input::parse_keycode(raw)
                    && !parsed.contains(&kc)
                {
                    parsed.push(kc);
                }
            }
            if parsed.is_empty() {
                defaults[lane].clone()
            } else {
                parsed
            }
        })
    }

    pub fn format_note_keybind_lane(&self, lane: usize) -> String {
        let parsed = self.parsed_note_keybinds();
        let Some(keys) = parsed.get(lane) else {
            return String::new();
        };
        keys.iter()
            .map(|k| crate::input::primary_keycode_name(*k))
            .collect::<Vec<_>>()
            .join(" / ")
    }

    pub fn get_field(&self, key: &str) -> Option<Value> {
        setting_def(key).map(|def| def.get(self))
    }

    pub fn set_field(&mut self, key: &str, value: &Value) -> Result<Value, String> {
        let Some(def) = setting_def(key) else {
            return Err(format!("unknown preference key '{key}'"));
        };
        def.set(self, value)
    }
}

/// Normalizes V-Slice camelCase, snake_case, and dot-notation screenshot preference keys.
pub fn canonical_core_key(raw: &str) -> Option<&'static str> {
    setting_def(raw).map(|def| def.key)
}

fn coerce_bool(val: &Value, key: &str) -> Result<bool, String> {
    match val {
        Value::Bool(b) => Ok(*b),
        Value::Number(n) => Ok(n.as_f64().unwrap_or(0.0) != 0.0),
        Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" | "on" => Ok(true),
            "false" | "0" | "no" | "off" => Ok(false),
            _ => Err(format!("expected boolean for '{key}', got '{s}'")),
        },
        _ => Err(format!("expected boolean for '{key}'")),
    }
}

fn coerce_i64(val: &Value, key: &str) -> Result<i64, String> {
    match val {
        Value::Number(n) => n
            .as_i64()
            .or_else(|| n.as_f64().map(|f| f.round() as i64))
            .ok_or_else(|| format!("expected integer for '{key}'")),
        Value::String(s) => s
            .trim()
            .parse::<f64>()
            .map(|f| f.round() as i64)
            .map_err(|_| format!("expected integer for '{key}', got '{s}'")),
        _ => Err(format!("expected integer for '{key}'")),
    }
}

fn coerce_f64(val: &Value, key: &str) -> Result<f64, String> {
    match val {
        Value::Number(n) => n
            .as_f64()
            .ok_or_else(|| format!("expected number for '{key}'")),
        Value::String(s) => s
            .trim()
            .parse::<f64>()
            .map_err(|_| format!("expected number for '{key}', got '{s}'")),
        _ => Err(format!("expected number for '{key}'")),
    }
}

fn coerce_str(val: &Value, key: &str) -> Result<String, String> {
    match val {
        Value::String(s) => Ok(s.clone()),
        Value::Bool(b) => Ok(b.to_string()),
        Value::Number(n) => Ok(n.to_string()),
        _ => Err(format!("expected string for '{key}'")),
    }
}

/// Type & validation constraints for a mod-registered custom preference.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ModPrefKind {
    Bool,
    Int {
        min: i64,
        max: i64,
        step: i64,
    },
    Float {
        min: f64,
        max: f64,
        step: f64,
    },
    Percentage {
        min: i64,
        max: i64,
        step: i64,
    },
    /// `options` are the stored values; `labels`, when given, what the Options menu shows for
    /// each (V-Slice enum preferences map a shown name to a value).
    Enum {
        options: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        labels: Vec<String>,
    },
    String,
    /// A key binding: two slots (primary, alternate) of key names (`"Space"`, `"A"`), `""`
    /// when unbound. Rebound in the Options menu, read by scripts with `key_hit` & co.
    Key,
}

/// Slots of a [`ModPrefKind::Key`] preference: primary and alternate, like note keybinds.
pub const MOD_KEY_SLOTS: usize = 2;

/// The key names of a [`ModPrefKind::Key`] value: a name or an array of names, each a key
/// [`crate::input::parse_keycode`] knows (others become unbound), padded to [`MOD_KEY_SLOTS`].
pub fn mod_key_names(val: &Value) -> Option<[String; MOD_KEY_SLOTS]> {
    let names: Vec<&str> = match val {
        Value::String(name) => vec![name.as_str()],
        Value::Array(items) => items.iter().map(|v| v.as_str()).collect::<Option<_>>()?,
        _ => return None,
    };
    let mut out: [String; MOD_KEY_SLOTS] = Default::default();
    for (slot, name) in out.iter_mut().zip(names) {
        *slot = crate::input::parse_keycode(name)
            .map(crate::input::primary_keycode_name)
            .unwrap_or_default();
    }
    Some(out)
}

/// Metadata for a custom preference registered by a mod (surfaced in the Options UI & scripting API).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModPrefDef {
    pub mod_id: String,
    pub key: String,
    pub label: String,
    pub description: String,
    pub kind: ModPrefKind,
    pub default_value: Value,
}

impl ModPrefDef {
    pub fn sanitize_value(&self, val: &Value) -> Value {
        match &self.kind {
            ModPrefKind::Bool => json!(
                coerce_bool(val, &self.key)
                    .unwrap_or_else(|_| { self.default_value.as_bool().unwrap_or(false) })
            ),
            ModPrefKind::Int { min, max, .. } => {
                let (lo, hi) = if min <= max {
                    (*min, *max)
                } else {
                    (*max, *min)
                };
                let parsed = coerce_i64(val, &self.key)
                    .unwrap_or_else(|_| self.default_value.as_i64().unwrap_or(lo));
                json!(parsed.clamp(lo, hi))
            }
            ModPrefKind::Percentage { min, max, .. } => {
                let (lo, hi) = if min <= max {
                    (*min, *max)
                } else {
                    (*max, *min)
                };
                let parsed = coerce_i64(val, &self.key)
                    .unwrap_or_else(|_| self.default_value.as_i64().unwrap_or(lo));
                json!(parsed.clamp(lo, hi))
            }
            ModPrefKind::Float { min, max, .. } => {
                let (lo, hi) = if min <= max {
                    (*min, *max)
                } else {
                    (*max, *min)
                };
                let parsed = coerce_f64(val, &self.key)
                    .ok()
                    .filter(|f| f.is_finite())
                    .unwrap_or_else(|| self.default_value.as_f64().unwrap_or(lo));
                json!(parsed.clamp(lo, hi))
            }
            ModPrefKind::Enum { options, .. } => {
                if options.is_empty() {
                    return val.clone();
                }
                if let Ok(s) = coerce_str(val, &self.key)
                    && let Some(matched) = options.iter().find(|opt| opt.eq_ignore_ascii_case(&s))
                {
                    return json!(matched);
                }
                self.default_value.clone()
            }
            ModPrefKind::String => {
                json!(
                    coerce_str(val, &self.key).unwrap_or_else(|_| {
                        self.default_value.as_str().unwrap_or("").to_string()
                    })
                )
            }
            ModPrefKind::Key => mod_key_names(val)
                .or_else(|| mod_key_names(&self.default_value))
                .map_or_else(|| json!(["", ""]), |names| json!(names)),
        }
    }

    pub fn format_display(&self, val: &Value) -> String {
        match &self.kind {
            ModPrefKind::Bool => {
                if val.as_bool().unwrap_or(false) {
                    "ON".to_string()
                } else {
                    "OFF".to_string()
                }
            }
            ModPrefKind::Percentage { .. } => {
                format!("{}%", val.as_i64().unwrap_or(0))
            }
            ModPrefKind::Int { .. } => val.as_i64().unwrap_or(0).to_string(),
            ModPrefKind::Float { .. } => format!("{:.2}", val.as_f64().unwrap_or(0.0)),
            ModPrefKind::Enum { options, labels } => {
                let shown = val.as_str().and_then(|v| {
                    let idx = options.iter().position(|o| o.eq_ignore_ascii_case(v))?;
                    labels.get(idx).filter(|label| !label.is_empty())
                });
                shown.cloned().unwrap_or_else(|| {
                    val.as_str()
                        .map(str::to_string)
                        .unwrap_or_else(|| val.to_string())
                })
            }
            ModPrefKind::String => val
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| val.to_string()),
            ModPrefKind::Key => mod_key_names(val)
                .unwrap_or_default()
                .iter()
                .map(|name| {
                    if name.is_empty() {
                        "---".to_string()
                    } else {
                        name.to_ascii_uppercase()
                    }
                })
                .collect::<Vec<_>>()
                .join(" / "),
        }
    }
}

#[derive(Debug, Default)]
struct PreferencesInner {
    file_path: Option<PathBuf>,
    saved: PreferencesData,
    session_overrides: BTreeMap<String, Value>,
    mod_session_overrides: BTreeMap<String, BTreeMap<String, Value>>,
    mod_pref_defs: Vec<ModPrefDef>,
    revision: u64,
}

impl PreferencesInner {
    fn effective_data(&self) -> PreferencesData {
        let mut eff = self.saved.clone();
        for (k, v) in &self.session_overrides {
            let _ = eff.set_field(k, v);
        }
        for (mod_id, map) in &self.mod_session_overrides {
            let dst = eff.mod_options.entry(mod_id.clone()).or_default();
            for (k, v) in map {
                dst.insert(k.clone(), v.clone());
            }
        }
        eff.sanitize();
        eff
    }

    fn flush_to_disk(&self) {
        let Some(path) = &self.file_path else {
            return;
        };
        if let Some(parent) = path.parent()
            && let Err(err) = fs::create_dir_all(parent)
        {
            warn!(
                "Failed to create preferences dir '{}': {err}",
                parent.display()
            );
            return;
        }
        match serde_json::to_string_pretty(&self.saved) {
            Ok(serialized) => {
                if let Err(err) = fs::write(path, serialized) {
                    warn!("Failed to write preferences '{}': {err}", path.display());
                }
            }
            Err(err) => warn!("Failed to serialize preferences: {err}"),
        }
    }

    fn find_mod_def(&self, mod_id: &str, key: &str) -> Option<&ModPrefDef> {
        self.mod_pref_defs
            .iter()
            .find(|d| d.mod_id == mod_id && d.key == key)
    }
}

/// Shared runtime handle to V-Slice + Heaven user preferences, session-only overrides,
/// and mod-defined custom preferences.
#[derive(Resource, Clone, Debug)]
pub struct UserPreferences {
    inner: Arc<RwLock<PreferencesInner>>,
}

impl Default for UserPreferences {
    fn default() -> Self {
        Self::in_memory()
    }
}

fn default_preferences_path() -> PathBuf {
    resolve_user_paths().preferences_file()
}

fn normalize_mod_ns(mod_id: &str) -> String {
    let trimmed = mod_id.trim();
    if trimmed.is_empty() {
        "global".to_string()
    } else {
        trimmed.to_string()
    }
}

impl UserPreferences {
    /// Creates an isolated in-memory preferences store (does not read or write disk).
    pub fn in_memory() -> Self {
        Self {
            inner: Arc::new(RwLock::new(PreferencesInner {
                file_path: None,
                saved: PreferencesData::default(),
                session_overrides: BTreeMap::new(),
                mod_session_overrides: BTreeMap::new(),
                mod_pref_defs: Vec::new(),
                revision: 1,
            })),
        }
    }

    /// Loads preferences from the platform's default preferences path, creating the file with
    /// defaults if it does not exist yet.
    ///
    /// In debug builds this is `<project_root>/userdata/preferences.json`; in release builds it
    /// follows the OS convention (XDG on Linux, `%APPDATA%\Heaven Engine` on Windows, Application
    /// Support on macOS, app files dir on Android).
    pub fn load_default() -> Self {
        Self::load_from_path(default_preferences_path())
    }

    /// Loads preferences from a specific JSON file path, creating it with defaults if missing and
    /// falling back cleanly to defaults (without overwriting) if the existing file is invalid.
    pub fn load_from_path(path: impl AsRef<Path>) -> Self {
        let path = path.as_ref().to_path_buf();
        let (mut saved, should_create) = match fs::read_to_string(&path) {
            Ok(raw) => match serde_json::from_str::<PreferencesData>(&raw) {
                Ok(parsed) => (parsed, false),
                Err(err) => {
                    warn!(
                        "Failed to parse preferences '{}': {err}; using defaults",
                        path.display()
                    );
                    (PreferencesData::default(), false)
                }
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                (PreferencesData::default(), true)
            }
            Err(_) => (PreferencesData::default(), false),
        };
        saved.sanitize();
        let inner = PreferencesInner {
            file_path: Some(path),
            saved,
            session_overrides: BTreeMap::new(),
            mod_session_overrides: BTreeMap::new(),
            mod_pref_defs: Vec::new(),
            revision: 1,
        };
        if should_create {
            inner.flush_to_disk();
        }
        Self {
            inner: Arc::new(RwLock::new(inner)),
        }
    }

    pub fn revision(&self) -> u64 {
        self.inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .revision
    }

    /// Returns the effective preferences (saved values with session overrides applied).
    pub fn snapshot(&self) -> PreferencesData {
        self.inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .effective_data()
    }

    /// Returns the persisted user preferences ignoring session-only overrides.
    pub fn saved_snapshot(&self) -> PreferencesData {
        self.inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .saved
            .clone()
    }

    /// Reads an effective core preference value (session override takes precedence over saved).
    pub fn get(&self, key: &str) -> Option<Value> {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        let canon = canonical_core_key(key)?;
        if let Some(ov) = guard.session_overrides.get(canon) {
            return Some(ov.clone());
        }
        guard.saved.get_field(canon)
    }

    /// Reads the saved (disk-backed) core preference value ignoring session overrides.
    pub fn get_saved(&self, key: &str) -> Option<Value> {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        guard.saved.get_field(key)
    }

    /// Applies a session-only override for a core preference (never persisted to disk).
    pub fn set_override(&self, key: &str, value: Value) -> Result<Value, String> {
        let Some(canon) = canonical_core_key(key) else {
            return Err(format!("unknown preference key '{key}'"));
        };
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        let mut probe = guard.effective_data();
        let validated = probe.set_field(canon, &value)?;
        guard
            .session_overrides
            .insert(canon.to_string(), validated.clone());
        guard.revision = guard.revision.wrapping_add(1);
        Ok(validated)
    }

    /// Updates a core preference persistently, clears any conflicting session override, and flushes to disk.
    pub fn set_saved(&self, key: &str, value: Value) -> Result<Value, String> {
        let Some(canon) = canonical_core_key(key) else {
            return Err(format!("unknown preference key '{key}'"));
        };
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        let validated = guard.saved.set_field(canon, &value)?;
        guard.session_overrides.remove(canon);
        guard.revision = guard.revision.wrapping_add(1);
        guard.flush_to_disk();
        Ok(validated)
    }

    /// Steps a core setting one notch forward (`dir >= 0`) or backward from its effective
    /// value and saves the result (see [`registry::SettingDef::step_value`]). Errors for unknown
    /// keys and for kinds that are not stepped (keybinds).
    pub fn step_saved(&self, key: &str, dir: i32) -> Result<Value, String> {
        let Some(def) = setting_def(key) else {
            return Err(format!("unknown preference key '{key}'"));
        };
        let current = self.get(def.key).unwrap_or_else(|| def.default_value());
        let next = def
            .step_value(&current, dir)
            .ok_or_else(|| format!("preference '{}' cannot be stepped", def.key))?;
        self.set_saved(def.key, next)
    }

    /// Mutates saved preferences directly via a closure, clears session overrides for touched keys, and flushes.
    pub fn update_saved(&self, mutate: impl FnOnce(&mut PreferencesData)) {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        mutate(&mut guard.saved);
        guard.saved.sanitize();
        guard.revision = guard.revision.wrapping_add(1);
        guard.flush_to_disk();
    }

    pub fn clear_override(&self, key: &str) -> bool {
        let Some(canon) = canonical_core_key(key) else {
            return false;
        };
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        let removed = guard.session_overrides.remove(canon).is_some();
        if removed {
            guard.revision = guard.revision.wrapping_add(1);
        }
        removed
    }

    pub fn clear_all_overrides(&self) {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        if !guard.session_overrides.is_empty() || !guard.mod_session_overrides.is_empty() {
            guard.session_overrides.clear();
            guard.mod_session_overrides.clear();
            guard.revision = guard.revision.wrapping_add(1);
        }
    }

    pub fn is_overridden(&self, key: &str) -> bool {
        let Some(canon) = canonical_core_key(key) else {
            return false;
        };
        self.inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .session_overrides
            .contains_key(canon)
    }

    pub fn override_keys(&self) -> Vec<String> {
        self.inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .session_overrides
            .keys()
            .cloned()
            .collect()
    }

    pub fn all_effective_map(&self) -> BTreeMap<String, Value> {
        let eff = self.snapshot();
        let mut out = BTreeMap::new();
        for &key in CORE_PREFERENCE_KEYS {
            if let Some(val) = eff.get_field(key) {
                out.insert(key.to_string(), val);
            }
        }
        out
    }

    /// Registers (or updates) a custom mod preference definition so it is validated, has a default,
    /// and appears in the Options menu.
    pub fn register_mod_pref(&self, mut def: ModPrefDef) {
        def.mod_id = normalize_mod_ns(&def.mod_id);
        def.default_value = def.sanitize_value(&def.default_value);
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        if let Some(existing) = guard
            .mod_pref_defs
            .iter_mut()
            .find(|d| d.mod_id == def.mod_id && d.key == def.key)
        {
            *existing = def;
        } else {
            guard.mod_pref_defs.push(def);
        }
        guard.revision = guard.revision.wrapping_add(1);
    }

    pub fn mod_pref_defs(&self) -> Vec<ModPrefDef> {
        self.inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .mod_pref_defs
            .clone()
    }

    /// Reads an effective custom mod preference (session override -> saved -> registered default).
    pub fn get_mod_pref(&self, mod_id: &str, key: &str) -> Option<Value> {
        let ns = normalize_mod_ns(mod_id);
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        if let Some(ov) = guard
            .mod_session_overrides
            .get(&ns)
            .and_then(|m| m.get(key))
        {
            return Some(ov.clone());
        }
        if let Some(saved) = guard.saved.mod_options.get(&ns).and_then(|m| m.get(key)) {
            return Some(saved.clone());
        }
        guard
            .find_mod_def(&ns, key)
            .map(|d| d.default_value.clone())
    }

    /// Reads the saved custom mod preference ignoring session overrides.
    pub fn get_mod_pref_saved(&self, mod_id: &str, key: &str) -> Option<Value> {
        let ns = normalize_mod_ns(mod_id);
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        if let Some(saved) = guard.saved.mod_options.get(&ns).and_then(|m| m.get(key)) {
            return Some(saved.clone());
        }
        guard
            .find_mod_def(&ns, key)
            .map(|d| d.default_value.clone())
    }

    /// Sets a session-only override for a custom mod preference (not persisted to disk).
    pub fn set_mod_pref_override(&self, mod_id: &str, key: &str, value: Value) -> Value {
        let ns = normalize_mod_ns(mod_id);
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        let sanitized = guard
            .find_mod_def(&ns, key)
            .map_or_else(|| value.clone(), |def| def.sanitize_value(&value));
        guard
            .mod_session_overrides
            .entry(ns)
            .or_default()
            .insert(key.to_string(), sanitized.clone());
        guard.revision = guard.revision.wrapping_add(1);
        sanitized
    }

    /// Sets and persists a custom mod preference under `modOptions[mod_id][key]`.
    pub fn set_mod_pref_saved(&self, mod_id: &str, key: &str, value: Value) -> Value {
        let ns = normalize_mod_ns(mod_id);
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        let sanitized = guard
            .find_mod_def(&ns, key)
            .map_or_else(|| value.clone(), |def| def.sanitize_value(&value));
        guard
            .saved
            .mod_options
            .entry(ns.clone())
            .or_default()
            .insert(key.to_string(), sanitized.clone());
        if let Some(ov_map) = guard.mod_session_overrides.get_mut(&ns) {
            ov_map.remove(key);
        }
        guard.revision = guard.revision.wrapping_add(1);
        guard.flush_to_disk();
        sanitized
    }

    pub fn clear_mod_pref_override(&self, mod_id: &str, key: &str) -> bool {
        let ns = normalize_mod_ns(mod_id);
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        let removed = guard
            .mod_session_overrides
            .get_mut(&ns)
            .is_some_and(|m| m.remove(key).is_some());
        if removed {
            guard.revision = guard.revision.wrapping_add(1);
        }
        removed
    }

    pub fn is_mod_pref_overridden(&self, mod_id: &str, key: &str) -> bool {
        let ns = normalize_mod_ns(mod_id);
        self.inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .mod_session_overrides
            .get(&ns)
            .is_some_and(|m| m.contains_key(key))
    }

    pub fn mod_pref_keys(&self, mod_id: &str) -> Vec<String> {
        let ns = normalize_mod_ns(mod_id);
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        let mut keys = BTreeMap::<String, ()>::new();
        for def in &guard.mod_pref_defs {
            if def.mod_id == ns {
                keys.insert(def.key.clone(), ());
            }
        }
        if let Some(map) = guard.saved.mod_options.get(&ns) {
            for k in map.keys() {
                keys.insert(k.clone(), ());
            }
        }
        if let Some(map) = guard.mod_session_overrides.get(&ns) {
            for k in map.keys() {
                keys.insert(k.clone(), ());
            }
        }
        keys.into_keys().collect()
    }

    pub fn all_mod_prefs(&self, mod_id: &str) -> BTreeMap<String, Value> {
        let keys = self.mod_pref_keys(mod_id);
        let mut out = BTreeMap::new();
        for key in keys {
            if let Some(val) = self.get_mod_pref(mod_id, &key) {
                out.insert(key, val);
            }
        }
        out
    }

    /// Steps a registered custom mod preference forward/backward (used by the Options menu UI).
    pub fn step_mod_pref(&self, mod_id: &str, key: &str, dir: i32) {
        let def_opt = {
            let ns = normalize_mod_ns(mod_id);
            self.inner
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .find_mod_def(&ns, key)
                .cloned()
        };
        let Some(def) = def_opt else {
            return;
        };
        let cur = self
            .get_mod_pref(&def.mod_id, &def.key)
            .unwrap_or_else(|| def.default_value.clone());
        let next = match &def.kind {
            ModPrefKind::Bool => json!(!cur.as_bool().unwrap_or(false)),
            ModPrefKind::Int { min, max, step } | ModPrefKind::Percentage { min, max, step } => {
                let s = (*step).max(1);
                let delta = if dir < 0 { -s } else { s };
                let cur_i = cur.as_i64().unwrap_or(*min);
                json!((cur_i + delta).clamp(*min, *max))
            }
            ModPrefKind::Float { min, max, step } => {
                let s = step.abs().max(0.01);
                let delta = if dir < 0 { -s } else { s };
                let cur_f = cur.as_f64().unwrap_or(*min);
                let rounded = ((cur_f + delta) * 100.0).round() / 100.0;
                json!(rounded.clamp(*min, *max))
            }
            ModPrefKind::Enum { options, .. } => {
                if options.is_empty() {
                    cur
                } else {
                    let cur_s = cur.as_str().unwrap_or("");
                    let idx = options
                        .iter()
                        .position(|o| o.eq_ignore_ascii_case(cur_s))
                        .unwrap_or(0);
                    let next_idx = if dir < 0 {
                        (idx + options.len() - 1) % options.len()
                    } else {
                        (idx + 1) % options.len()
                    };
                    json!(options[next_idx])
                }
            }
            // Rebound in the Options menu (`set_mod_pref_key`), not stepped.
            ModPrefKind::String | ModPrefKind::Key => cur,
        };
        self.set_mod_pref_saved(&def.mod_id, &def.key, next);
    }

    /// Binds slot `slot` (0 primary, 1 alternate) of a [`ModPrefKind::Key`] preference to
    /// `key`, or unbinds it with `None`, and saves it. Other preferences are left alone.
    pub fn set_mod_pref_key(
        &self,
        mod_id: &str,
        key: &str,
        slot: usize,
        new_key: Option<bevy::prelude::KeyCode>,
    ) {
        let ns = normalize_mod_ns(mod_id);
        let is_key = self
            .inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .find_mod_def(&ns, key)
            .is_some_and(|d| d.kind == ModPrefKind::Key);
        if !is_key || slot >= MOD_KEY_SLOTS {
            return;
        }
        let mut names = self
            .get_mod_pref(&ns, key)
            .as_ref()
            .and_then(mod_key_names)
            .unwrap_or_default();
        let name = new_key
            .map(crate::input::primary_keycode_name)
            .unwrap_or_default();
        // One key in one slot: binding it here takes it out of the other.
        if !name.is_empty() {
            for other in names.iter_mut() {
                if *other == name {
                    other.clear();
                }
            }
        }
        if let Some(target) = names.get_mut(slot) {
            *target = name;
        }
        self.set_mod_pref_saved(&ns, key, json!(names));
    }

    /// Whether `mod_id`'s preference `key` is a [`ModPrefKind::Key`] binding.
    pub fn is_mod_key_pref(&self, mod_id: &str, key: &str) -> bool {
        let ns = normalize_mod_ns(mod_id);
        self.inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .find_mod_def(&ns, key)
            .is_some_and(|d| d.kind == ModPrefKind::Key)
    }

    pub fn set_note_keybind(&self, lane: usize, slot: usize, key: Option<bevy::prelude::KeyCode>) {
        if lane >= 4 || slot >= 2 {
            return;
        }
        let snap = self.snapshot();
        let mut parsed = snap.parsed_note_keybinds();
        match key {
            Some(new_key) => {
                // Remove duplicate binding from any other lane so a key isn't double-bound.
                for (other_lane, keys) in parsed.iter_mut().enumerate() {
                    if other_lane != lane && keys.len() > 1 {
                        keys.retain(|&k| k != new_key);
                    }
                }
                let lane_keys = &mut parsed[lane];
                lane_keys.retain(|&k| k != new_key);
                if slot < lane_keys.len() {
                    lane_keys[slot] = new_key;
                } else {
                    lane_keys.push(new_key);
                }
                lane_keys.truncate(2);
            }
            None => {
                // Clearing secondary slot is allowed as long as primary remains.
                if slot == 1 && parsed[lane].len() > 1 {
                    parsed[lane].truncate(1);
                }
            }
        }
        let serialized: [Vec<String>; 4] = std::array::from_fn(|i| {
            parsed[i]
                .iter()
                .map(|k| crate::input::keycode_pref_name(*k))
                .collect()
        });
        let _ = self.set_saved("noteKeybinds", json!(serialized));
    }

    pub fn reset_note_keybinds(&self) {
        let _ = self.set_saved("noteKeybinds", json!(default_note_keybind_strings()));
    }

    pub fn flush(&self) {
        self.inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .flush_to_disk();
    }
}

pub fn default_note_keybind_strings() -> [Vec<String>; 4] {
    [
        vec!["KeyA".to_string(), "ArrowLeft".to_string()],
        vec!["KeyS".to_string(), "ArrowDown".to_string()],
        vec!["KeyW".to_string(), "ArrowUp".to_string()],
        vec!["KeyD".to_string(), "ArrowRight".to_string()],
    ]
}

/// Tracks connected hardware peripherals (`Gamepad`, physical `KeyboardInput`, mouse events) at
/// runtime so the Options UI shows or hides capability-dependent settings live (e.g. haptics when
/// a controller is plugged in on desktop, or mouse/keyboard settings when peripherals are used on
/// mobile).
pub struct DeviceCapabilitiesPlugin;

impl Plugin for DeviceCapabilitiesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DeviceCapabilities>()
            .add_systems(PreUpdate, detect_device_capabilities_system);
    }
}

fn is_hardware_keyboard_key(key_code: KeyCode) -> bool {
    !matches!(
        key_code,
        KeyCode::AudioVolumeUp
            | KeyCode::AudioVolumeDown
            | KeyCode::AudioVolumeMute
            | KeyCode::BrowserBack
            | KeyCode::Unidentified(_)
    )
}

fn detect_device_capabilities_system(
    mut caps: ResMut<DeviceCapabilities>,
    gamepads: Query<&Gamepad>,
    mut mouse_motion: MessageReader<MouseMotion>,
    mut mouse_buttons: MessageReader<MouseButtonInput>,
    mut mouse_wheel: MessageReader<MouseWheel>,
    mut key_events: MessageReader<KeyboardInput>,
) {
    let gamepad_connected = !gamepads.is_empty();
    if caps.has_gamepad != gamepad_connected {
        caps.has_gamepad = gamepad_connected;
    }

    let saw_mouse =
        !mouse_motion.is_empty() || !mouse_buttons.is_empty() || !mouse_wheel.is_empty();
    mouse_motion.clear();
    mouse_buttons.clear();
    mouse_wheel.clear();
    if saw_mouse && !caps.has_mouse {
        caps.has_mouse = true;
    }

    let mut saw_keyboard = false;
    for ev in key_events.read() {
        if ev.state == ButtonState::Pressed && is_hardware_keyboard_key(ev.key_code) {
            saw_keyboard = true;
        }
    }
    if saw_keyboard && !caps.has_keyboard {
        caps.has_keyboard = true;
    }
}
