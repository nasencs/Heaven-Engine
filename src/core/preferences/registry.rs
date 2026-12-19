//! Declarative registry of every core user setting.
//!
//! One [`SettingDef`] per persisted preference: canonical JSON key, accepted aliases, category,
//! display label, description, value kind, when a change takes effect, and the accessors that
//! read/validate the matching [`PreferencesData`] field. `get_field`, `set_field`,
//! `canonical_core_key` and `CORE_PREFERENCE_KEYS` are all derived from this table, and menus
//! render it by category instead of hard-coding settings. Defaults come from
//! `PreferencesData::default()` so they have a single source.

use bevy::prelude::Resource;
use serde_json::{Value, json};

use super::{
    DebugDisplayPref, HapticsMode, PreferencesData, ScoreHudMode, TextureQuality, VSyncMode,
    coerce_bool, coerce_f64, coerce_i64, coerce_str, default_note_keybind_strings,
};
use crate::play::hud::subtitles::{SubtitleHighlightMode, SubtitleTemplate};

/// Groups shown by the options menu, in display order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingCategory {
    General,
    Gameplay,
    Controls,
    DisplayGraphics,
    Performance,
    AudioTiming,
    AccessibilityEffects,
    SubtitlesLyrics,
    Screenshots,
    Debug,
    /// Mod-defined preferences (`ModPrefDef`); never contains core settings.
    Mods,
}

impl SettingCategory {
    pub const ALL: [Self; 11] = [
        Self::General,
        Self::Gameplay,
        Self::Controls,
        Self::DisplayGraphics,
        Self::Performance,
        Self::AudioTiming,
        Self::AccessibilityEffects,
        Self::SubtitlesLyrics,
        Self::Screenshots,
        Self::Debug,
        Self::Mods,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Gameplay => "Gameplay",
            Self::Controls => "Controls",
            Self::DisplayGraphics => "Display & Graphics",
            Self::Performance => "Performance",
            Self::AudioTiming => "Audio & Timing",
            Self::AccessibilityEffects => "Accessibility & Visual Effects",
            Self::SubtitlesLyrics => "Subtitles & Lyrics",
            Self::Screenshots => "Screenshots",
            Self::Debug => "Debug",
            Self::Mods => "Mods",
        }
    }

    /// Core settings of this category, in display order (all platforms).
    pub fn settings(self) -> impl Iterator<Item = &'static SettingDef> {
        SETTINGS.iter().filter(move |def| def.category == self)
    }

    /// Core settings of this category visible in the Options UI for `caps`.
    pub fn visible_settings(
        self,
        caps: DeviceCapabilities,
    ) -> impl Iterator<Item = &'static SettingDef> {
        self.settings().filter(move |def| def.is_visible(caps))
    }
}

/// Platform class used as the baseline for [`DeviceCapabilities`].
///
/// Desktop includes Linux, Windows (including Windows tablets) and macOS; Mobile covers Android
/// and iOS. Persisted JSON fields and script access (`get_field`/`set_field`) remain available on
/// every platform so `preferences.json` stays portable across devices.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)] // Mobile is constructed on Android/iOS builds and in capability tests.
pub enum PlatformClass {
    Desktop,
    Mobile,
}

impl PlatformClass {
    pub const fn current() -> Self {
        #[cfg(any(target_os = "android", target_os = "ios"))]
        {
            Self::Mobile
        }
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        {
            Self::Desktop
        }
    }
}

/// Runtime platform and connected-hardware capabilities driving Options UI visibility.
///
/// Updated live by `DeviceCapabilitiesPlugin`:
/// - On **Desktop**, `has_mouse` and `has_keyboard` start `true`; `has_gamepad` tracks live
///   connected controllers so haptics settings appear when a controller is plugged in.
/// - On **Mobile**, `has_mouse` and `has_keyboard` start `false` and flip `true` as soon as
///   physical mouse/keyboard input is detected (e.g. Bluetooth/USB peripherals, Samsung DeX,
///   ChromeOS); `has_gamepad` tracks connected controllers.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceCapabilities {
    pub platform: PlatformClass,
    pub has_gamepad: bool,
    pub has_mouse: bool,
    pub has_keyboard: bool,
}

impl DeviceCapabilities {
    pub const fn for_platform(platform: PlatformClass) -> Self {
        match platform {
            PlatformClass::Desktop => Self {
                platform,
                has_gamepad: false,
                has_mouse: true,
                has_keyboard: true,
            },
            PlatformClass::Mobile => Self {
                platform,
                has_gamepad: false,
                has_mouse: false,
                has_keyboard: false,
            },
        }
    }
}

impl Default for DeviceCapabilities {
    fn default() -> Self {
        Self::for_platform(PlatformClass::current())
    }
}

/// Hardware/platform condition under which a setting is displayed in the Options UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingVisibility {
    /// Shown on all platforms regardless of connected peripherals.
    Always,
    /// Shown only on desktop OSes (e.g. Discord IPC Rich Presence, unavailable on mobile).
    DesktopOnly,
    /// Shown on desktop or on mobile desktop-mode environments (mouse + keyboard connected,
    /// e.g. Samsung DeX / ChromeOS).
    WindowedCapable,
    /// Shown when the device itself supports vibration (mobile) or a gamepad is connected.
    RequiresHaptics,
    /// Shown when a mouse/pointer is present (desktop, or mobile once mouse input is detected).
    RequiresMouse,
    /// Shown when a physical keyboard is present (desktop, or mobile once key input is detected).
    RequiresKeyboard,
}

impl SettingVisibility {
    pub const fn matches(self, caps: DeviceCapabilities) -> bool {
        match self {
            Self::Always => true,
            Self::DesktopOnly => matches!(caps.platform, PlatformClass::Desktop),
            Self::WindowedCapable => {
                matches!(caps.platform, PlatformClass::Desktop)
                    || (caps.has_mouse && caps.has_keyboard)
            }
            Self::RequiresHaptics => {
                matches!(caps.platform, PlatformClass::Mobile) || caps.has_gamepad
            }
            Self::RequiresMouse => caps.has_mouse,
            Self::RequiresKeyboard => caps.has_keyboard,
        }
    }
}

/// When a changed value takes effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingApply {
    /// Runtime state follows the new value immediately.
    Live,
    /// Used the next time the affected content loads (song, stage, texture).
    NextLoad,
    /// Read only at startup.
    Restart,
}

/// Stored value of one [`SettingKind::Choice`] option.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChoiceValue {
    Str(&'static str),
    Int(i64),
}

impl ChoiceValue {
    pub fn to_json(self) -> Value {
        match self {
            Self::Str(s) => json!(s),
            Self::Int(i) => json!(i),
        }
    }

    fn matches(self, value: &Value) -> bool {
        match self {
            Self::Str(s) => value.as_str().is_some_and(|v| v.eq_ignore_ascii_case(s)),
            Self::Int(i) => value.as_i64() == Some(i),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingChoice {
    pub value: ChoiceValue,
    pub label: &'static str,
}

const fn choice(value: &'static str, label: &'static str) -> SettingChoice {
    SettingChoice {
        value: ChoiceValue::Str(value),
        label,
    }
}

/// Value shape of a setting, with the range/step a menu uses to edit it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SettingKind {
    /// `inverted`: the displayed state is the negation of the stored bool (e.g. "Shaders" stores
    /// `noShaders`).
    Bool {
        inverted: bool,
        on: &'static str,
        off: &'static str,
    },
    Int {
        min: i64,
        max: i64,
        step: i64,
        unit: &'static str,
    },
    Float {
        min: f64,
        max: f64,
        step: f64,
        decimals: usize,
        unit: &'static str,
    },
    /// Cycles through `options` in order (wrapping).
    Choice { options: &'static [SettingChoice] },
    /// Per-lane note keybinds (`[[primary, alt]; 4]`); edited by rebinding, not stepping.
    Keybinds { lanes: usize },
}

const ON_OFF: SettingKind = SettingKind::Bool {
    inverted: false,
    on: "ON",
    off: "OFF",
};

const PERCENT: SettingKind = SettingKind::Int {
    min: 0,
    max: 100,
    step: 10,
    unit: "%",
};

const OFFSET_MS: SettingKind = SettingKind::Int {
    min: -500,
    max: 500,
    step: 5,
    unit: " ms",
};

/// One core user setting.
#[derive(Debug, Clone, Copy)]
pub struct SettingDef {
    /// Canonical camelCase key in `preferences.json` (dot-free; screenshot settings are nested
    /// under `screenshot` on disk).
    pub key: &'static str,
    /// Extra accepted spellings, already normalized (see [`normalize_key`]).
    pub aliases: &'static [&'static str],
    pub category: SettingCategory,
    pub label: &'static str,
    pub description: &'static str,
    pub kind: SettingKind,
    pub apply: SettingApply,
    pub visibility: SettingVisibility,
    get: fn(&PreferencesData) -> Value,
    set: fn(&mut PreferencesData, &Value) -> Result<Value, String>,
}

impl SettingDef {
    /// Whether this setting should be shown in the Options UI for `caps`.
    pub const fn is_visible(&self, caps: DeviceCapabilities) -> bool {
        self.visibility.matches(caps)
    }

    /// Current value of this setting in `data`, in its JSON wire format.
    pub fn get(&self, data: &PreferencesData) -> Value {
        (self.get)(data)
    }

    /// Validates, clamps and stores `value`; returns the normalized stored value.
    pub fn set(&self, data: &mut PreferencesData, value: &Value) -> Result<Value, String> {
        (self.set)(data, value)
    }

    pub fn default_value(&self) -> Value {
        self.get(&PreferencesData::default())
    }

    /// Short display text for `value` (as returned by [`SettingDef::get`]).
    pub fn format_value(&self, value: &Value) -> String {
        match self.kind {
            SettingKind::Bool { inverted, on, off } => {
                if value.as_bool().unwrap_or(false) != inverted {
                    on.to_string()
                } else {
                    off.to_string()
                }
            }
            SettingKind::Int { unit, .. } => format!("{}{unit}", value.as_i64().unwrap_or(0)),
            SettingKind::Float { decimals, unit, .. } => {
                format!("{:.decimals$}{unit}", value.as_f64().unwrap_or(0.0))
            }
            SettingKind::Choice { options } => options
                .iter()
                .find(|opt| opt.value.matches(value))
                .map(|opt| opt.label.to_string())
                .unwrap_or_else(|| {
                    value
                        .as_str()
                        .map_or_else(|| value.to_string(), str::to_string)
                }),
            SettingKind::Keybinds { .. } => {
                let lanes = value.as_array().map_or(&[][..], Vec::as_slice);
                lanes
                    .iter()
                    .map(|lane| {
                        lane.as_array()
                            .map_or(&[][..], Vec::as_slice)
                            .iter()
                            .filter_map(|k| k.as_str().and_then(crate::input::parse_keycode))
                            .map(crate::input::primary_keycode_name)
                            .collect::<Vec<_>>()
                            .join(" / ")
                    })
                    .collect::<Vec<_>>()
                    .join(" | ")
            }
        }
    }

    /// Next value one step forward (`dir >= 0`) or backward from `current`; booleans toggle,
    /// numbers step and clamp, choices wrap. `None` for kinds that are not stepped (keybinds).
    pub fn step_value(&self, current: &Value, dir: i32) -> Option<Value> {
        let forward = dir >= 0;
        match self.kind {
            SettingKind::Bool { .. } => Some(json!(!current.as_bool().unwrap_or(false))),
            SettingKind::Int { min, max, step, .. } => {
                let delta = if forward { step } else { -step };
                let cur = current.as_i64().unwrap_or(min);
                Some(json!(cur.saturating_add(delta).clamp(min, max)))
            }
            SettingKind::Float {
                min,
                max,
                step,
                decimals,
                ..
            } => {
                let delta = if forward { step } else { -step };
                let cur = current.as_f64().filter(|f| f.is_finite()).unwrap_or(min);
                let scale = 10f64.powi(i32::try_from(decimals).unwrap_or(0));
                let next = ((cur + delta) * scale).round() / scale;
                Some(json!(next.clamp(min, max)))
            }
            SettingKind::Choice { options } => {
                if options.is_empty() {
                    return None;
                }
                let idx = options
                    .iter()
                    .position(|opt| opt.value.matches(current))
                    .unwrap_or(0);
                let len = options.len();
                let next = if forward {
                    (idx + 1) % len
                } else {
                    (idx + len - 1) % len
                };
                options.get(next).map(|opt| opt.value.to_json())
            }
            SettingKind::Keybinds { .. } => None,
        }
    }
}

/// Lowercases and drops `_`, `-` and spaces so camelCase, snake_case and spaced spellings match.
pub fn normalize_key(raw: &str) -> String {
    raw.trim()
        .chars()
        .filter(|c| *c != '_' && *c != '-' && *c != ' ')
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Looks up a core setting by canonical key or any accepted alias.
pub fn setting_def(raw: &str) -> Option<&'static SettingDef> {
    let norm = normalize_key(raw);
    if norm.is_empty() {
        return None;
    }
    SETTINGS
        .iter()
        .find(|def| def.aliases.contains(&norm.as_str()) || norm.eq_ignore_ascii_case(def.key))
}

/// Canonical keys of every core setting, in registry order.
pub const CORE_PREFERENCE_KEYS: &[&str] = &CORE_KEYS;

const CORE_KEYS: [&str; SETTINGS.len()] = {
    let mut out = [""; SETTINGS.len()];
    let mut i = 0;
    while i < SETTINGS.len() {
        out[i] = SETTINGS[i].key;
        i += 1;
    }
    out
};

fn set_bool(value: &Value, key: &str, slot: &mut bool) -> Result<Value, String> {
    let v = coerce_bool(value, key)?;
    *slot = v;
    Ok(json!(v))
}

fn set_clamped(value: &Value, key: &str, min: i64, max: i64) -> Result<i64, String> {
    Ok(coerce_i64(value, key)?.clamp(min, max))
}

fn subtitle_template_key(t: SubtitleTemplate) -> &'static str {
    match t {
        SubtitleTemplate::Simple => "simple",
        SubtitleTemplate::ScrollThreeLine => "scroll",
        SubtitleTemplate::BounceLetters => "bounce",
    }
}

fn subtitle_highlight_key(h: SubtitleHighlightMode) -> &'static str {
    match h {
        SubtitleHighlightMode::Line => "line",
        SubtitleHighlightMode::Word => "word",
        SubtitleHighlightMode::Letter => "letter",
    }
}

fn set_note_keybinds(data: &mut PreferencesData, value: &Value) -> Result<Value, String> {
    let key = "noteKeybinds";
    let Some(arr) = value.as_array() else {
        return Err(format!("expected 4-lane array for '{key}'"));
    };
    if arr.len() != 4 {
        return Err(format!("expected 4 lanes for '{key}', got {}", arr.len()));
    }
    let defaults = default_note_keybind_strings();
    let mut next: [Vec<String>; 4] = std::array::from_fn(|_| Vec::new());
    for ((entry, lane), default) in arr.iter().zip(next.iter_mut()).zip(defaults) {
        if let Some(list) = entry.as_array() {
            for item in list {
                if let Some(s) = item.as_str()
                    && let Some(kc) = crate::input::parse_keycode(s)
                {
                    let name = crate::input::keycode_pref_name(kc);
                    if !lane.contains(&name) {
                        lane.push(name);
                    }
                }
            }
        } else if let Some(s) = entry.as_str()
            && let Some(kc) = crate::input::parse_keycode(s)
        {
            lane.push(crate::input::keycode_pref_name(kc));
        }
        if lane.is_empty() {
            *lane = default;
        }
    }
    data.note_keybinds = next;
    Ok(json!(data.note_keybinds))
}

const SETTINGS: &[SettingDef] = &[
    // General
    SettingDef {
        key: "autoPause",
        aliases: &["pauseonunfocus"],
        category: SettingCategory::General,
        label: "Pause on Unfocus",
        description: "Automatically pause songs when the window loses focus.",
        kind: ON_OFF,
        apply: SettingApply::Live,
        visibility: SettingVisibility::Always,
        get: |p| json!(p.auto_pause),
        set: |p, v| set_bool(v, "autoPause", &mut p.auto_pause),
    },
    SettingDef {
        key: "enabledDiscordRPC",
        aliases: &["discordrpc"],
        category: SettingCategory::General,
        label: "Discord RPC",
        description: "Enable Discord Rich Presence integration.",
        kind: ON_OFF,
        apply: SettingApply::Live,
        visibility: SettingVisibility::DesktopOnly,
        get: |p| json!(p.enabled_discord_rpc),
        set: |p, v| set_bool(v, "enabledDiscordRPC", &mut p.enabled_discord_rpc),
    },
    // Gameplay
    SettingDef {
        key: "downscroll",
        aliases: &[],
        category: SettingCategory::Gameplay,
        label: "Downscroll",
        description: "Notes move downwards toward the strumline at the bottom.",
        kind: ON_OFF,
        apply: SettingApply::Live,
        visibility: SettingVisibility::Always,
        get: |p| json!(p.downscroll),
        set: |p, v| set_bool(v, "downscroll", &mut p.downscroll),
    },
    SettingDef {
        key: "middlescroll",
        aliases: &[],
        category: SettingCategory::Gameplay,
        label: "Middlescroll",
        description: "Your strumline in the middle; the opponent's small and faded on the left.",
        kind: ON_OFF,
        apply: SettingApply::Live,
        visibility: SettingVisibility::Always,
        get: |p| json!(p.middlescroll),
        set: |p, v| set_bool(v, "middlescroll", &mut p.middlescroll),
    },
    SettingDef {
        key: "ghostTap",
        aliases: &["ghosttapping"],
        category: SettingCategory::Gameplay,
        label: "Ghost Tapping",
        description: "Allow pressing keys with no notes nearby without missing.",
        kind: ON_OFF,
        apply: SettingApply::Live,
        visibility: SettingVisibility::Always,
        get: |p| json!(p.ghost_tap),
        set: |p, v| set_bool(v, "ghostTap", &mut p.ghost_tap),
    },
    SettingDef {
        key: "noteSplashes",
        aliases: &["notesplash", "splashes"],
        category: SettingCategory::Gameplay,
        label: "Note Splashes",
        description: "Note splashes and hold covers in every skin; a mod can still turn them on.",
        kind: ON_OFF,
        apply: SettingApply::Live,
        visibility: SettingVisibility::Always,
        get: |p| json!(p.note_splashes),
        set: |p, v| set_bool(v, "noteSplashes", &mut p.note_splashes),
    },
    SettingDef {
        key: "lazerScoring",
        aliases: &["osulazerscoring", "lazer"],
        category: SettingCategory::Gameplay,
        label: "Scoring System",
        description: "osu!lazer 1M scoring with LN body combo breaks & tail release timing.",
        kind: SettingKind::Bool {
            inverted: false,
            on: "OSU!LAZER",
            off: "V-SLICE",
        },
        apply: SettingApply::Live,
        visibility: SettingVisibility::Always,
        get: |p| json!(p.lazer_scoring),
        set: |p, v| set_bool(v, "lazerScoring", &mut p.lazer_scoring),
    },
    SettingDef {
        key: "scoreHudMode",
        aliases: &["scoreinfo", "scoredisplay"],
        category: SettingCategory::Gameplay,
        label: "Score Info",
        description: "What the line under the health bar shows (V-Slice / Important / Detailed).",
        kind: SettingKind::Choice {
            options: &[
                choice("vslice", "V-SLICE"),
                choice("important", "IMPORTANT"),
                choice("detailed", "DETAILED"),
            ],
        },
        apply: SettingApply::Live,
        visibility: SettingVisibility::Always,
        get: |p| json!(p.parsed_score_hud_mode().as_str()),
        set: |p, v| {
            let raw = coerce_str(v, "scoreHudMode")?;
            let mode = ScoreHudMode::parse(&raw);
            p.score_hud_mode = mode.as_str().to_string();
            Ok(json!(mode.as_str()))
        },
    },
    SettingDef {
        key: "strumlineBackgroundOpacity",
        aliases: &["strumlinebgopacity"],
        category: SettingCategory::Gameplay,
        label: "Strumline Background",
        description: "Semi-transparent background opacity behind the strumline.",
        kind: PERCENT,
        apply: SettingApply::Live,
        visibility: SettingVisibility::Always,
        get: |p| json!(p.strumline_background_opacity),
        set: |p, v| {
            let n = set_clamped(v, "strumlineBackgroundOpacity", 0, 100)? as u8;
            p.strumline_background_opacity = n;
            Ok(json!(n))
        },
    },
    // Controls
    SettingDef {
        key: "noteKeybinds",
        aliases: &["keybinds", "controls"],
        category: SettingCategory::Controls,
        label: "Note Keybinds",
        description: "Primary and alternate key for each note lane.",
        kind: SettingKind::Keybinds { lanes: 4 },
        apply: SettingApply::Live,
        visibility: SettingVisibility::RequiresKeyboard,
        get: |p| json!(p.note_keybinds),
        set: set_note_keybinds,
    },
    SettingDef {
        key: "hapticsMode",
        aliases: &["haptics"],
        category: SettingCategory::Controls,
        label: "Haptics",
        description: "Gamepad / device haptic feedback mode (All / Notes Only / None).",
        kind: SettingKind::Choice {
            options: &[
                choice("All", "All"),
                choice("Notes Only", "Notes Only"),
                choice("None", "None"),
            ],
        },
        apply: SettingApply::Live,
        visibility: SettingVisibility::RequiresHaptics,
        get: |p| json!(p.haptics_mode.as_str()),
        set: |p, v| {
            let raw = coerce_str(v, "hapticsMode")?;
            let m = HapticsMode::parse(&raw).ok_or_else(|| {
                format!("invalid hapticsMode '{raw}' (expected All, Notes Only, None)")
            })?;
            p.haptics_mode = m;
            Ok(json!(m.as_str()))
        },
    },
    SettingDef {
        key: "hapticsIntensityMultiplier",
        aliases: &["hapticsintensity"],
        category: SettingCategory::Controls,
        label: "Haptics Intensity",
        description: "Intensity multiplier for haptic feedback (0.1x - 5.0x).",
        kind: SettingKind::Float {
            min: 0.1,
            max: 5.0,
            step: 0.1,
            decimals: 1,
            unit: "x",
        },
        apply: SettingApply::Live,
        visibility: SettingVisibility::RequiresHaptics,
        get: |p| json!(p.haptics_intensity_multiplier),
        set: |p, v| {
            let raw = coerce_f64(v, "hapticsIntensityMultiplier")?;
            if !raw.is_finite() {
                return Err("hapticsIntensityMultiplier must be finite".to_string());
            }
            let n = (raw as f32).clamp(0.1, 5.0);
            p.haptics_intensity_multiplier = n;
            Ok(json!(n))
        },
    },
    // Display & Graphics
    SettingDef {
        key: "autoFullscreen",
        aliases: &["launchinfullscreen"],
        category: SettingCategory::DisplayGraphics,
        label: "Launch in Fullscreen",
        description: "Start the game in fullscreen mode on launch.",
        kind: ON_OFF,
        apply: SettingApply::Restart,
        visibility: SettingVisibility::WindowedCapable,
        get: |p| json!(p.auto_fullscreen),
        set: |p, v| set_bool(v, "autoFullscreen", &mut p.auto_fullscreen),
    },
    SettingDef {
        key: "vsyncMode",
        aliases: &["vsync"],
        category: SettingCategory::DisplayGraphics,
        label: "VSync",
        description: "Match framerate with your monitor refresh rate (Off / On / Adaptive).",
        kind: SettingKind::Choice {
            options: &[
                choice("Off", "Off"),
                choice("On", "On"),
                choice("Adaptive", "Adaptive"),
            ],
        },
        apply: SettingApply::Live,
        visibility: SettingVisibility::Always,
        get: |p| json!(p.vsync_mode.as_str()),
        set: |p, v| {
            let raw = coerce_str(v, "vsyncMode")?;
            let m = VSyncMode::parse(&raw)
                .ok_or_else(|| format!("invalid vsyncMode '{raw}' (expected Off, On, Adaptive)"))?;
            p.vsync_mode = m;
            Ok(json!(m.as_str()))
        },
    },
    SettingDef {
        key: "unlockedFramerate",
        aliases: &["unlockfps"],
        category: SettingCategory::DisplayGraphics,
        label: "Unlocked Framerate",
        description: "Unlock framerate cap (mutually exclusive with FPS cap).",
        kind: ON_OFF,
        apply: SettingApply::Live,
        visibility: SettingVisibility::Always,
        get: |p| json!(p.unlocked_framerate),
        set: |p, v| set_bool(v, "unlockedFramerate", &mut p.unlocked_framerate),
    },
    SettingDef {
        key: "framerate",
        aliases: &["fps"],
        category: SettingCategory::DisplayGraphics,
        label: "FPS",
        description: "Target maximum framerate when framerate cap is active (30-500).",
        kind: SettingKind::Int {
            min: 30,
            max: 500,
            step: 5,
            unit: "",
        },
        apply: SettingApply::Live,
        visibility: SettingVisibility::Always,
        get: |p| json!(p.framerate),
        set: |p, v| {
            let n = set_clamped(v, "framerate", 30, 500)? as u32;
            p.framerate = n;
            Ok(json!(n))
        },
    },
    // Performance
    SettingDef {
        key: "textureQuality",
        aliases: &["texturecompression"],
        category: SettingCategory::Performance,
        label: "Texture Quality",
        description: "Compressed uses ~4x less video memory (BC3). Applies on next load.",
        kind: SettingKind::Choice {
            options: &[
                choice("High", "High"),
                choice("Compressed", "Compressed"),
                choice("Low", "Low"),
            ],
        },
        apply: SettingApply::NextLoad,
        visibility: SettingVisibility::Always,
        get: |p| json!(p.texture_quality.as_str()),
        set: |p, v| {
            let raw = coerce_str(v, "textureQuality")?;
            let q = TextureQuality::parse(&raw).ok_or_else(|| {
                format!("invalid textureQuality '{raw}' (expected High, Compressed, Low)")
            })?;
            p.texture_quality = q;
            Ok(json!(q.as_str()))
        },
    },
    SettingDef {
        key: "noShaders",
        aliases: &[],
        category: SettingCategory::Performance,
        label: "Shaders",
        description: "Enable stage and character WGSL shaders.",
        kind: SettingKind::Bool {
            inverted: true,
            on: "ON",
            off: "OFF",
        },
        apply: SettingApply::NextLoad,
        visibility: SettingVisibility::Always,
        get: |p| json!(p.no_shaders),
        set: |p, v| set_bool(v, "noShaders", &mut p.no_shaders),
    },
    // Audio & Timing
    SettingDef {
        key: "globalOffset",
        aliases: &["audiooffset"],
        category: SettingCategory::AudioTiming,
        label: "Global Offset",
        description: "Global audio timing offset in milliseconds.",
        kind: OFFSET_MS,
        apply: SettingApply::Live,
        visibility: SettingVisibility::Always,
        get: |p| json!(p.global_offset),
        set: |p, v| {
            let n = set_clamped(v, "globalOffset", -500, 500)? as i32;
            p.global_offset = n;
            Ok(json!(n))
        },
    },
    SettingDef {
        key: "audioVisualOffset",
        aliases: &[],
        category: SettingCategory::AudioTiming,
        label: "Audio-Visual Offset",
        description: "Audio-visual calibration offset in milliseconds.",
        kind: OFFSET_MS,
        apply: SettingApply::Live,
        visibility: SettingVisibility::Always,
        get: |p| json!(p.audio_visual_offset),
        set: |p, v| {
            let n = set_clamped(v, "audioVisualOffset", -500, 500)? as i32;
            p.audio_visual_offset = n;
            Ok(json!(n))
        },
    },
    SettingDef {
        key: "audioBufferMs",
        aliases: &["audiobuffer", "audiolatency"],
        category: SettingCategory::AudioTiming,
        label: "Audio Buffer",
        description: "Length of each chunk the audio device asks for. Smaller means less delay \
                      but may crackle on slow systems; Auto lets the system choose. Reopens the \
                      audio device.",
        kind: SettingKind::Choice {
            options: &[
                SettingChoice {
                    value: ChoiceValue::Int(0),
                    label: "AUTO",
                },
                SettingChoice {
                    value: ChoiceValue::Int(5),
                    label: "5 ms",
                },
                SettingChoice {
                    value: ChoiceValue::Int(10),
                    label: "10 ms",
                },
                SettingChoice {
                    value: ChoiceValue::Int(20),
                    label: "20 ms",
                },
            ],
        },
        apply: SettingApply::Live,
        visibility: SettingVisibility::Always,
        get: |p| json!(p.audio_buffer_ms),
        set: |p, v| {
            let n = coerce_i64(v, "audioBufferMs")?;
            let ms = super::AUDIO_BUFFER_CHOICES_MS
                .into_iter()
                .find(|&c| i64::from(c) == n)
                .ok_or_else(|| {
                    format!("audioBufferMs must be one of 0, 5, 10, 20 (ms), got {n}")
                })?;
            p.audio_buffer_ms = ms;
            Ok(json!(ms))
        },
    },
    SettingDef {
        key: "compensateOutputLatency",
        aliases: &["latencycompensation"],
        category: SettingCategory::AudioTiming,
        label: "Compensate Output Latency",
        description: "Delay the song clock by the audio device's measured latency, so notes \
                      follow the sound as heard. Turn off to keep timing calibrated before.",
        kind: ON_OFF,
        apply: SettingApply::Live,
        visibility: SettingVisibility::Always,
        get: |p| json!(p.compensate_output_latency),
        set: |p, v| {
            set_bool(
                v,
                "compensateOutputLatency",
                &mut p.compensate_output_latency,
            )
        },
    },
    // Accessibility & Visual Effects
    SettingDef {
        key: "naughtyness",
        aliases: &["naughtiness"],
        category: SettingCategory::AccessibilityEffects,
        label: "Naughtyness",
        description: "Display raunchy content such as swearing.",
        kind: ON_OFF,
        apply: SettingApply::NextLoad,
        visibility: SettingVisibility::Always,
        get: |p| json!(p.naughtyness),
        set: |p, v| set_bool(v, "naughtyness", &mut p.naughtyness),
    },
    SettingDef {
        key: "flashingLights",
        aliases: &["flashing"],
        category: SettingCategory::AccessibilityEffects,
        label: "Flashing Lights",
        description: "Dampen intense screen flashes when disabled.",
        kind: ON_OFF,
        apply: SettingApply::Live,
        visibility: SettingVisibility::Always,
        get: |p| json!(p.flashing_lights),
        set: |p, v| set_bool(v, "flashingLights", &mut p.flashing_lights),
    },
    SettingDef {
        key: "zoomCamera",
        aliases: &["camerazooms", "camerazoom"],
        category: SettingCategory::AccessibilityEffects,
        label: "Camera Zooms",
        description: "Bounce camera zoom synchronized to the beat.",
        kind: ON_OFF,
        apply: SettingApply::Live,
        visibility: SettingVisibility::Always,
        get: |p| json!(p.zoom_camera),
        set: |p, v| set_bool(v, "zoomCamera", &mut p.zoom_camera),
    },
    // Subtitles & Lyrics
    SettingDef {
        key: "subtitles",
        aliases: &["lyrics"],
        category: SettingCategory::SubtitlesLyrics,
        label: "Subtitles",
        description: "Show lyrics and cutscene subtitles.",
        kind: ON_OFF,
        apply: SettingApply::Live,
        visibility: SettingVisibility::Always,
        get: |p| json!(p.subtitles),
        set: |p, v| set_bool(v, "subtitles", &mut p.subtitles),
    },
    SettingDef {
        key: "subtitleTemplate",
        aliases: &["lyricsstyle"],
        category: SettingCategory::SubtitlesLyrics,
        label: "Lyrics Style",
        description: "Visual style for song lyrics overlay.",
        kind: SettingKind::Choice {
            options: &[
                choice("simple", "SIMPLE"),
                choice("scroll", "SCROLL 3-LINE"),
                choice("bounce", "BOUNCE LETTERS"),
            ],
        },
        apply: SettingApply::Live,
        visibility: SettingVisibility::Always,
        get: |p| json!(p.subtitle_template),
        set: |p, v| {
            let raw = coerce_str(v, "subtitleTemplate")?;
            let parsed = SubtitleTemplate::from_name(&raw).ok_or_else(|| {
                format!("invalid subtitleTemplate '{raw}' (expected simple, scroll, bounce)")
            })?;
            let normalized = subtitle_template_key(parsed);
            p.subtitle_template = normalized.to_string();
            Ok(json!(normalized))
        },
    },
    SettingDef {
        key: "subtitleHighlight",
        aliases: &["lyricsfill"],
        category: SettingCategory::SubtitlesLyrics,
        label: "Lyrics Fill",
        description: "Highlight progression mode for song lyrics.",
        kind: SettingKind::Choice {
            options: &[
                choice("line", "LINE"),
                choice("word", "WORD"),
                choice("letter", "LETTER"),
            ],
        },
        apply: SettingApply::Live,
        visibility: SettingVisibility::Always,
        get: |p| json!(p.subtitle_highlight),
        set: |p, v| {
            let raw = coerce_str(v, "subtitleHighlight")?;
            let parsed = SubtitleHighlightMode::from_name(&raw).ok_or_else(|| {
                format!("invalid subtitleHighlight '{raw}' (expected line, word, letter)")
            })?;
            let normalized = subtitle_highlight_key(parsed);
            p.subtitle_highlight = normalized.to_string();
            Ok(json!(normalized))
        },
    },
    SettingDef {
        key: "subtitleIdlePreset",
        aliases: &["lyricsgap"],
        category: SettingCategory::SubtitlesLyrics,
        label: "Lyrics Gap",
        description: "Idle indicator displayed between lyric lines.",
        kind: SettingKind::Choice {
            options: &[
                SettingChoice {
                    value: ChoiceValue::Int(0),
                    label: "NONE",
                },
                SettingChoice {
                    value: ChoiceValue::Int(1),
                    label: "DOTS (...)",
                },
                SettingChoice {
                    value: ChoiceValue::Int(2),
                    label: "NOTE (♪)",
                },
            ],
        },
        apply: SettingApply::Live,
        visibility: SettingVisibility::Always,
        get: |p| json!(p.subtitle_idle_preset),
        set: |p, v| {
            let n = coerce_i64(v, "subtitleIdlePreset")?.rem_euclid(3) as usize;
            p.subtitle_idle_preset = n;
            Ok(json!(n))
        },
    },
    // Screenshots
    SettingDef {
        key: "shouldHideMouse",
        aliases: &["screenshot.shouldhidemouse", "hidemouse"],
        category: SettingCategory::Screenshots,
        label: "Screenshot Hide Mouse",
        description: "Hide mouse cursor when taking screenshots.",
        kind: ON_OFF,
        apply: SettingApply::Live,
        visibility: SettingVisibility::RequiresMouse,
        get: |p| json!(p.screenshot.should_hide_mouse),
        set: |p, v| set_bool(v, "shouldHideMouse", &mut p.screenshot.should_hide_mouse),
    },
    SettingDef {
        key: "fancyPreview",
        aliases: &["screenshot.fancypreview"],
        category: SettingCategory::Screenshots,
        label: "Screenshot Preview",
        description: "Show a preview thumbnail after capturing a screenshot.",
        kind: ON_OFF,
        apply: SettingApply::Live,
        visibility: SettingVisibility::Always,
        get: |p| json!(p.screenshot.fancy_preview),
        set: |p, v| set_bool(v, "fancyPreview", &mut p.screenshot.fancy_preview),
    },
    SettingDef {
        key: "previewOnSave",
        aliases: &["screenshot.previewonsave"],
        category: SettingCategory::Screenshots,
        label: "Preview on Save",
        description: "Only show screenshot preview once saved to disk.",
        kind: ON_OFF,
        apply: SettingApply::Live,
        visibility: SettingVisibility::Always,
        get: |p| json!(p.screenshot.preview_on_save),
        set: |p, v| set_bool(v, "previewOnSave", &mut p.screenshot.preview_on_save),
    },
    // Debug
    SettingDef {
        key: "debugDisplay",
        aliases: &[],
        category: SettingCategory::Debug,
        label: "Debug Display",
        description: "Show FPS, frame delay (ms), and RAM overlay (Off / Simple / Advanced).",
        kind: SettingKind::Choice {
            options: &[
                choice("Off", "Off"),
                choice("Simple", "Simple"),
                choice("Advanced", "Advanced"),
            ],
        },
        apply: SettingApply::Live,
        visibility: SettingVisibility::Always,
        get: |p| json!(p.debug_display.as_str()),
        set: |p, v| {
            let raw = coerce_str(v, "debugDisplay")?;
            let m = DebugDisplayPref::parse(&raw).ok_or_else(|| {
                format!("invalid debugDisplay '{raw}' (expected Off, Simple, Advanced)")
            })?;
            p.debug_display = m;
            Ok(json!(m.as_str()))
        },
    },
    SettingDef {
        key: "debugDisplayBGOpacity",
        aliases: &[],
        category: SettingCategory::Debug,
        label: "Debug Display BG",
        description: "Background opacity of the debug overlay.",
        kind: PERCENT,
        apply: SettingApply::Live,
        visibility: SettingVisibility::Always,
        get: |p| json!(p.debug_display_bg_opacity),
        set: |p, v| {
            let n = set_clamped(v, "debugDisplayBGOpacity", 0, 100)? as u8;
            p.debug_display_bg_opacity = n;
            Ok(json!(n))
        },
    },
];
