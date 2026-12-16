use std::collections::HashMap;

use bevy::prelude::{ButtonInput, KeyCode, Resource};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Action {
    NoteUp,
    NoteLeft,
    NoteRight,
    NoteDown,
    UiUp,
    UiLeft,
    UiRight,
    UiDown,
    Accept,
    Back,
    Pause,
    Reset,
    WindowFullscreen,
    WindowScreenshot,
    CutsceneAdvance,
    FreeplayFavorite,
    FreeplayLeft,
    FreeplayRight,
    FreeplayCharSelect,
    FreeplayJumpToTop,
    FreeplayJumpToBottom,
    VolumeUp,
    VolumeDown,
    VolumeMute,
    DebugMenu,
    DebugChart,
    DebugCamera,
    DebugStage,
    DebugDisplay,
    ReloadMods,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Control {
    UiUp,
    UiLeft,
    UiRight,
    UiDown,
    NoteUp,
    NoteLeft,
    NoteRight,
    NoteDown,
    Accept,
    Back,
    Pause,
    Reset,
    WindowFullscreen,
    WindowScreenshot,
    CutsceneAdvance,
    FreeplayFavorite,
    FreeplayLeft,
    FreeplayRight,
    FreeplayCharSelect,
    FreeplayJumpToTop,
    FreeplayJumpToBottom,
    VolumeUp,
    VolumeDown,
    VolumeMute,
    DebugMenu,
    DebugChart,
    DebugCamera,
    DebugStage,
    DebugDisplay,
    ReloadMods,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Device {
    Keys,
    Gamepad(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyboardScheme {
    Solo,
    Duo(bool),
    None,
    Custom,
}

#[derive(Resource, Debug, Clone)]
pub struct Controls {
    pub bindings: HashMap<Action, Vec<KeyCode>>,
    pub scheme: KeyboardScheme,
    pub last_device_used: Device,
}

impl Default for Controls {
    fn default() -> Self {
        let mut controls = Self {
            bindings: HashMap::new(),
            scheme: KeyboardScheme::Solo,
            last_device_used: Device::Keys,
        };
        controls.set_keyboard_scheme(KeyboardScheme::Solo);
        controls
    }
}

impl Controls {
    pub fn set_keyboard_scheme(&mut self, scheme: KeyboardScheme) {
        self.scheme = scheme;
        self.bindings.clear();
        self.bind_keys(Action::UiUp, vec![KeyCode::KeyW, KeyCode::ArrowUp]);
        self.bind_keys(Action::UiLeft, vec![KeyCode::KeyA, KeyCode::ArrowLeft]);
        self.bind_keys(Action::UiRight, vec![KeyCode::KeyD, KeyCode::ArrowRight]);
        self.bind_keys(Action::UiDown, vec![KeyCode::KeyS, KeyCode::ArrowDown]);
        self.bind_keys(
            Action::Accept,
            vec![KeyCode::KeyZ, KeyCode::Space, KeyCode::Enter],
        );
        self.bind_keys(
            Action::Back,
            vec![KeyCode::KeyX, KeyCode::Backspace, KeyCode::Escape],
        );
        self.bind_keys(
            Action::Pause,
            vec![KeyCode::KeyP, KeyCode::Enter, KeyCode::Escape],
        );
        self.bind_keys(Action::Reset, vec![KeyCode::KeyR]);
        self.bind_keys(
            Action::CutsceneAdvance,
            vec![KeyCode::KeyZ, KeyCode::Space, KeyCode::Enter],
        );
        self.bind_keys(Action::VolumeUp, vec![KeyCode::Equal, KeyCode::NumpadAdd]);
        self.bind_keys(
            Action::VolumeDown,
            vec![KeyCode::Minus, KeyCode::NumpadSubtract],
        );
        self.bind_keys(Action::VolumeMute, vec![KeyCode::Digit0, KeyCode::Numpad0]);
        self.bind_keys(Action::WindowFullscreen, vec![KeyCode::F11]);
        self.bind_keys(Action::WindowScreenshot, vec![KeyCode::F3]);
        self.bind_keys(Action::ReloadMods, vec![KeyCode::F5]);
        self.bind_keys(Action::DebugDisplay, vec![KeyCode::F6]);

        match scheme {
            KeyboardScheme::Solo => {
                self.bind_keys(Action::NoteLeft, vec![KeyCode::KeyA, KeyCode::ArrowLeft]);
                self.bind_keys(Action::NoteDown, vec![KeyCode::KeyS, KeyCode::ArrowDown]);
                self.bind_keys(Action::NoteUp, vec![KeyCode::KeyW, KeyCode::ArrowUp]);
                self.bind_keys(Action::NoteRight, vec![KeyCode::KeyD, KeyCode::ArrowRight]);
            }
            KeyboardScheme::Duo(true) => {
                self.bind_keys(Action::NoteLeft, vec![KeyCode::KeyA]);
                self.bind_keys(Action::NoteDown, vec![KeyCode::KeyS]);
                self.bind_keys(Action::NoteUp, vec![KeyCode::KeyW]);
                self.bind_keys(Action::NoteRight, vec![KeyCode::KeyD]);
            }
            KeyboardScheme::Duo(false) => {
                self.bind_keys(Action::NoteLeft, vec![KeyCode::ArrowLeft]);
                self.bind_keys(Action::NoteDown, vec![KeyCode::ArrowDown]);
                self.bind_keys(Action::NoteUp, vec![KeyCode::ArrowUp]);
                self.bind_keys(Action::NoteRight, vec![KeyCode::ArrowRight]);
            }
            KeyboardScheme::None | KeyboardScheme::Custom => {}
        }
    }

    pub fn bind_keys(&mut self, action: Action, keys: Vec<KeyCode>) {
        self.bindings.insert(action, keys);
    }

    pub fn set_note_keys(&mut self, keys: [KeyCode; 4]) {
        self.apply_note_keybinds(&[vec![keys[0]], vec![keys[1]], vec![keys[2]], vec![keys[3]]]);
    }

    pub fn default_note_keys() -> [Vec<KeyCode>; 4] {
        [
            vec![KeyCode::KeyA, KeyCode::ArrowLeft],
            vec![KeyCode::KeyS, KeyCode::ArrowDown],
            vec![KeyCode::KeyW, KeyCode::ArrowUp],
            vec![KeyCode::KeyD, KeyCode::ArrowRight],
        ]
    }

    pub fn apply_note_keybinds(&mut self, lanes: &[Vec<KeyCode>; 4]) {
        self.scheme = KeyboardScheme::Custom;
        let defaults = Self::default_note_keys();
        let actions = [
            Action::NoteLeft,
            Action::NoteDown,
            Action::NoteUp,
            Action::NoteRight,
        ];
        let mut all_note_keys = Vec::new();
        for (idx, action) in actions.into_iter().enumerate() {
            let mut deduped = Vec::new();
            for &k in &lanes[idx] {
                if !deduped.contains(&k) {
                    deduped.push(k);
                }
            }
            if deduped.is_empty() {
                deduped = defaults[idx].clone();
            }
            all_note_keys.extend(deduped.iter().copied());
            self.bind_keys(action, deduped);
        }

        // Keep Reset / Pause defaults intact unless they directly collide with a note key.
        let mut reset_keys = vec![KeyCode::KeyR];
        reset_keys.retain(|k| !all_note_keys.contains(k));
        self.bind_keys(Action::Reset, reset_keys);

        let mut pause_keys = vec![KeyCode::KeyP, KeyCode::Enter, KeyCode::Escape];
        pause_keys.retain(|k| !all_note_keys.contains(k));
        if pause_keys.is_empty() {
            pause_keys.push(KeyCode::Escape);
        }
        self.bind_keys(Action::Pause, pause_keys);
    }

    pub fn keys_for(&self, action: Action) -> &[KeyCode] {
        self.bindings.get(&action).map(Vec::as_slice).unwrap_or(&[])
    }

    pub fn pressed(&self, input: &ButtonInput<KeyCode>, action: Action) -> bool {
        self.keys_for(action).iter().any(|key| input.pressed(*key))
    }

    pub fn just_pressed(&self, input: &ButtonInput<KeyCode>, action: Action) -> bool {
        self.keys_for(action)
            .iter()
            .any(|key| input.just_pressed(*key))
    }

    pub fn just_released(&self, input: &ButtonInput<KeyCode>, action: Action) -> bool {
        self.keys_for(action)
            .iter()
            .any(|key| input.just_released(*key))
    }

    pub fn is_note_key(&self, key: KeyCode) -> bool {
        [
            Action::NoteLeft,
            Action::NoteDown,
            Action::NoteUp,
            Action::NoteRight,
        ]
        .iter()
        .any(|action| self.keys_for(*action).contains(&key))
    }

    pub fn collect_active_names(
        &self,
        input: &ButtonInput<KeyCode>,
    ) -> (Vec<String>, Vec<String>, Vec<String>) {
        const ACTION_NAMES: &[(Action, &[&str])] = &[
            (Action::NoteLeft, &["NOTE_LEFT"]),
            (Action::NoteDown, &["NOTE_DOWN"]),
            (Action::NoteUp, &["NOTE_UP"]),
            (Action::NoteRight, &["NOTE_RIGHT"]),
            (Action::UiLeft, &["UI_LEFT", "LEFT"]),
            (Action::UiDown, &["UI_DOWN", "DOWN"]),
            (Action::UiUp, &["UI_UP", "UP"]),
            (Action::UiRight, &["UI_RIGHT", "RIGHT"]),
            (Action::Accept, &["ACCEPT"]),
            (Action::Back, &["BACK"]),
            (Action::Pause, &["PAUSE"]),
            (Action::Reset, &["RESET"]),
            (Action::CutsceneAdvance, &["CUTSCENE_ADVANCE"]),
            (Action::VolumeUp, &["VOLUME_UP"]),
            (Action::VolumeDown, &["VOLUME_DOWN"]),
            (Action::VolumeMute, &["VOLUME_MUTE"]),
            (Action::WindowFullscreen, &["FULLSCREEN"]),
            (Action::WindowScreenshot, &["SCREENSHOT"]),
            (Action::ReloadMods, &["RELOAD_MODS"]),
            (Action::DebugDisplay, &["DEBUG_DISPLAY"]),
        ];
        let mut down = Vec::new();
        let mut hit = Vec::new();
        let mut up = Vec::new();
        for (action, names) in ACTION_NAMES {
            if self.pressed(input, *action) {
                down.extend(names.iter().map(|s| (*s).to_string()));
            }
            if self.just_pressed(input, *action) {
                hit.extend(names.iter().map(|s| (*s).to_string()));
            }
            if self.just_released(input, *action) {
                up.extend(names.iter().map(|s| (*s).to_string()));
            }
        }
        (down, hit, up)
    }
}

pub fn primary_keycode_name(key: KeyCode) -> String {
    let raw = format!("{key:?}");
    if let Some(rest) = raw.strip_prefix("Key") {
        return rest.to_string();
    }
    if let Some(rest) = raw.strip_prefix("Digit") {
        return rest.to_string();
    }
    raw
}

pub fn keycode_pref_name(key: KeyCode) -> String {
    format!("{key:?}")
}

pub fn parse_keycode(raw: &str) -> Option<KeyCode> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let upper = trimmed.to_ascii_uppercase();
    match upper.as_str() {
        "A" | "KEYA" => Some(KeyCode::KeyA),
        "B" | "KEYB" => Some(KeyCode::KeyB),
        "C" | "KEYC" => Some(KeyCode::KeyC),
        "D" | "KEYD" => Some(KeyCode::KeyD),
        "E" | "KEYE" => Some(KeyCode::KeyE),
        "F" | "KEYF" => Some(KeyCode::KeyF),
        "G" | "KEYG" => Some(KeyCode::KeyG),
        "H" | "KEYH" => Some(KeyCode::KeyH),
        "I" | "KEYI" => Some(KeyCode::KeyI),
        "J" | "KEYJ" => Some(KeyCode::KeyJ),
        "K" | "KEYK" => Some(KeyCode::KeyK),
        "L" | "KEYL" => Some(KeyCode::KeyL),
        "M" | "KEYM" => Some(KeyCode::KeyM),
        "N" | "KEYN" => Some(KeyCode::KeyN),
        "O" | "KEYO" => Some(KeyCode::KeyO),
        "P" | "KEYP" => Some(KeyCode::KeyP),
        "Q" | "KEYQ" => Some(KeyCode::KeyQ),
        "R" | "KEYR" => Some(KeyCode::KeyR),
        "S" | "KEYS" => Some(KeyCode::KeyS),
        "T" | "KEYT" => Some(KeyCode::KeyT),
        "U" | "KEYU" => Some(KeyCode::KeyU),
        "V" | "KEYV" => Some(KeyCode::KeyV),
        "W" | "KEYW" => Some(KeyCode::KeyW),
        "X" | "KEYX" => Some(KeyCode::KeyX),
        "Y" | "KEYY" => Some(KeyCode::KeyY),
        "Z" | "KEYZ" => Some(KeyCode::KeyZ),
        "0" | "DIGIT0" => Some(KeyCode::Digit0),
        "1" | "DIGIT1" => Some(KeyCode::Digit1),
        "2" | "DIGIT2" => Some(KeyCode::Digit2),
        "3" | "DIGIT3" => Some(KeyCode::Digit3),
        "4" | "DIGIT4" => Some(KeyCode::Digit4),
        "5" | "DIGIT5" => Some(KeyCode::Digit5),
        "6" | "DIGIT6" => Some(KeyCode::Digit6),
        "7" | "DIGIT7" => Some(KeyCode::Digit7),
        "8" | "DIGIT8" => Some(KeyCode::Digit8),
        "9" | "DIGIT9" => Some(KeyCode::Digit9),
        "LEFT" | "ARROWLEFT" => Some(KeyCode::ArrowLeft),
        "DOWN" | "ARROWDOWN" => Some(KeyCode::ArrowDown),
        "UP" | "ARROWUP" => Some(KeyCode::ArrowUp),
        "RIGHT" | "ARROWRIGHT" => Some(KeyCode::ArrowRight),
        "SPACE" => Some(KeyCode::Space),
        "ENTER" | "RETURN" => Some(KeyCode::Enter),
        "TAB" => Some(KeyCode::Tab),
        "BACKSPACE" => Some(KeyCode::Backspace),
        "SHIFTLEFT" | "LSHIFT" => Some(KeyCode::ShiftLeft),
        "SHIFTRIGHT" | "RSHIFT" => Some(KeyCode::ShiftRight),
        "CONTROLLEFT" | "LCTRL" => Some(KeyCode::ControlLeft),
        "CONTROLRIGHT" | "RCTRL" => Some(KeyCode::ControlRight),
        "ALTLEFT" | "LALT" => Some(KeyCode::AltLeft),
        "ALTRIGHT" | "RALT" => Some(KeyCode::AltRight),
        "SEMICOLON" => Some(KeyCode::Semicolon),
        "QUOTE" => Some(KeyCode::Quote),
        "COMMA" => Some(KeyCode::Comma),
        "PERIOD" => Some(KeyCode::Period),
        "SLASH" => Some(KeyCode::Slash),
        "BACKSLASH" => Some(KeyCode::Backslash),
        "BRACKETLEFT" => Some(KeyCode::BracketLeft),
        "BRACKETRIGHT" => Some(KeyCode::BracketRight),
        "MINUS" => Some(KeyCode::Minus),
        "EQUAL" => Some(KeyCode::Equal),
        "BACKQUOTE" => Some(KeyCode::Backquote),
        "NUMPAD0" => Some(KeyCode::Numpad0),
        "NUMPAD1" => Some(KeyCode::Numpad1),
        "NUMPAD2" => Some(KeyCode::Numpad2),
        "NUMPAD3" => Some(KeyCode::Numpad3),
        "NUMPAD4" => Some(KeyCode::Numpad4),
        "NUMPAD5" => Some(KeyCode::Numpad5),
        "NUMPAD6" => Some(KeyCode::Numpad6),
        "NUMPAD7" => Some(KeyCode::Numpad7),
        "NUMPAD8" => Some(KeyCode::Numpad8),
        "NUMPAD9" => Some(KeyCode::Numpad9),
        "NUMPADADD" => Some(KeyCode::NumpadAdd),
        "NUMPADSUBTRACT" => Some(KeyCode::NumpadSubtract),
        "NUMPADMULTIPLY" => Some(KeyCode::NumpadMultiply),
        "NUMPADDIVIDE" => Some(KeyCode::NumpadDivide),
        "NUMPADDECIMAL" => Some(KeyCode::NumpadDecimal),
        "NUMPADENTER" => Some(KeyCode::NumpadEnter),
        _ => None,
    }
}

pub fn keycode_aliases(key: KeyCode) -> Vec<String> {
    let raw = format!("{key:?}");
    let mut out = vec![raw.clone()];
    if let Some(rest) = raw.strip_prefix("Key") {
        out.push(rest.to_string());
    } else if let Some(rest) = raw.strip_prefix("Digit") {
        out.push(rest.to_string());
    } else if let Some(rest) = raw.strip_prefix("Arrow") {
        out.push(rest.to_string());
    } else if raw.starts_with("Shift") {
        out.push("Shift".to_string());
    } else if raw.starts_with("Control") {
        out.push("Ctrl".to_string());
    } else if raw.starts_with("Alt") {
        out.push("Alt".to_string());
    }
    out
}
