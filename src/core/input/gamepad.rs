//! Gamepad support (Xbox-style controllers through Bevy's gilrs backend).
//!
//! Gamepad input is translated into the game's [`Action`]s by pressing each action's primary
//! keyboard key in `ButtonInput<KeyCode>` right after Bevy's input systems run (`PreUpdate`,
//! after `InputSystems`). Every menu, gameplay and precise-input system already reads actions
//! through [`Controls`] and that resource, so they all see a controller press in the same frame
//! as a key press, with no per-system gamepad code.
//!
//! A controller button can serve a note and a menu action at once (A = Note Down and Accept),
//! while on the keyboard the note and menu keys overlap (S = Note Down and Menu Down). So the
//! injected actions depend on the context ([`actions_for_context`]): notes while a song is
//! being played, menu navigation everywhere else (menus, pause, game over).
//!
//! Bindings (`gamepadBindings`) and the selected device (`gamepadDevice`) are persisted in
//! `userdata/preferences.json`. Button names follow Bevy's `GamepadButton` (South = Xbox A);
//! [`PadInput::label`] gives the Xbox label shown in the UI.

use std::collections::{BTreeMap, HashMap, HashSet};

use bevy::input::InputSystems;
use bevy::input::gamepad::{Gamepad, GamepadButton, GamepadRumbleIntensity, GamepadRumbleRequest};
use bevy::prelude::*;

use super::controls::{Action, Controls};

/// Stick deflection (0..1) past which a stick direction counts as pressed.
pub const STICK_PRESS_THRESHOLD: f32 = 0.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stick {
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StickDir {
    Up,
    Down,
    Left,
    Right,
}

/// One bindable gamepad input: a button or a stick pushed in one direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PadInput {
    Button(GamepadButton),
    Stick(Stick, StickDir),
}

const NAMED_BUTTONS: &[(GamepadButton, &str, &str)] = &[
    (GamepadButton::South, "South", "A"),
    (GamepadButton::East, "East", "B"),
    (GamepadButton::West, "West", "X"),
    (GamepadButton::North, "North", "Y"),
    (GamepadButton::LeftTrigger, "LeftTrigger", "LB"),
    (GamepadButton::RightTrigger, "RightTrigger", "RB"),
    (GamepadButton::LeftTrigger2, "LeftTrigger2", "LT"),
    (GamepadButton::RightTrigger2, "RightTrigger2", "RT"),
    (GamepadButton::Select, "Select", "View"),
    (GamepadButton::Start, "Start", "Menu"),
    (GamepadButton::Mode, "Mode", "Guide"),
    (GamepadButton::LeftThumb, "LeftThumb", "LS"),
    (GamepadButton::RightThumb, "RightThumb", "RS"),
    (GamepadButton::DPadUp, "DPadUp", "D-Pad Up"),
    (GamepadButton::DPadDown, "DPadDown", "D-Pad Down"),
    (GamepadButton::DPadLeft, "DPadLeft", "D-Pad Left"),
    (GamepadButton::DPadRight, "DPadRight", "D-Pad Right"),
    (GamepadButton::C, "C", "C"),
    (GamepadButton::Z, "Z", "Z"),
];

const STICKS: &[(Stick, &str, &str)] = &[
    (Stick::Left, "LeftStick", "LS"),
    (Stick::Right, "RightStick", "RS"),
];
const STICK_DIRS: &[(StickDir, &str)] = &[
    (StickDir::Up, "Up"),
    (StickDir::Down, "Down"),
    (StickDir::Left, "Left"),
    (StickDir::Right, "Right"),
];

impl PadInput {
    /// Stable name stored in preferences (`"South"`, `"LeftStickUp"`, `"Other12"`).
    pub fn pref_name(self) -> String {
        match self {
            Self::Button(GamepadButton::Other(code)) => format!("Other{code}"),
            Self::Button(button) => NAMED_BUTTONS
                .iter()
                .find(|(b, _, _)| *b == button)
                .map_or_else(|| format!("{button:?}"), |(_, name, _)| (*name).to_string()),
            Self::Stick(stick, dir) => format!("{}{}", stick_name(stick).0, dir_name(dir)),
        }
    }

    /// Xbox label shown in the UI (`"A"`, `"LT"`, `"LS Up"`).
    pub fn label(self) -> String {
        match self {
            Self::Button(GamepadButton::Other(code)) => format!("Button {code}"),
            Self::Button(button) => NAMED_BUTTONS
                .iter()
                .find(|(b, _, _)| *b == button)
                .map_or_else(
                    || format!("{button:?}"),
                    |(_, _, label)| (*label).to_string(),
                ),
            Self::Stick(stick, dir) => format!("{} {}", stick_name(stick).1, dir_name(dir)),
        }
    }

    /// Parses a [`Self::pref_name`]; case-insensitive. Unknown names give `None`.
    pub fn parse(raw: &str) -> Option<Self> {
        let raw = raw.trim();
        if let Some(code) = raw
            .strip_prefix("Other")
            .or_else(|| raw.strip_prefix("other"))
            .and_then(|n| n.parse::<u32>().ok())
        {
            return Some(Self::Button(GamepadButton::Other(code)));
        }
        if let Some((button, _, _)) = NAMED_BUTTONS
            .iter()
            .find(|(_, name, _)| name.eq_ignore_ascii_case(raw))
        {
            return Some(Self::Button(*button));
        }
        let lower = raw.to_ascii_lowercase();
        for (stick, name, _) in STICKS {
            let Some(rest) = lower.strip_prefix(&name.to_ascii_lowercase()) else {
                continue;
            };
            for (dir, dir_name) in STICK_DIRS {
                if rest == dir_name.to_ascii_lowercase() {
                    return Some(Self::Stick(*stick, *dir));
                }
            }
        }
        None
    }

    /// Whether this input is held on `gamepad`.
    pub fn is_pressed(self, gamepad: &Gamepad) -> bool {
        match self {
            Self::Button(button) => gamepad.pressed(button),
            Self::Stick(stick, dir) => stick_dir_pressed(stick_value(gamepad, stick), dir),
        }
    }
}

fn stick_name(stick: Stick) -> (&'static str, &'static str) {
    STICKS
        .iter()
        .find(|(s, _, _)| *s == stick)
        .map_or(("Stick", "Stick"), |(_, name, label)| (*name, *label))
}

fn dir_name(dir: StickDir) -> &'static str {
    STICK_DIRS
        .iter()
        .find(|(d, _)| *d == dir)
        .map_or("", |(_, name)| *name)
}

/// The stick position (`x` right, `y` up, each -1..1).
pub fn stick_value(gamepad: &Gamepad, stick: Stick) -> Vec2 {
    match stick {
        Stick::Left => gamepad.left_stick(),
        Stick::Right => gamepad.right_stick(),
    }
}

/// Whether a stick at `value` counts as pushed towards `dir`.
pub fn stick_dir_pressed(value: Vec2, dir: StickDir) -> bool {
    match dir {
        StickDir::Up => value.y >= STICK_PRESS_THRESHOLD,
        StickDir::Down => value.y <= -STICK_PRESS_THRESHOLD,
        StickDir::Left => value.x <= -STICK_PRESS_THRESHOLD,
        StickDir::Right => value.x >= STICK_PRESS_THRESHOLD,
    }
}

/// Every input that can be bound or captured, buttons first.
pub fn all_pad_inputs() -> Vec<PadInput> {
    let mut out: Vec<PadInput> = NAMED_BUTTONS
        .iter()
        .map(|(b, _, _)| PadInput::Button(*b))
        .collect();
    for (stick, _, _) in STICKS {
        for (dir, _) in STICK_DIRS {
            out.push(PadInput::Stick(*stick, *dir));
        }
    }
    out
}

/// Inputs held on `gamepad`, including unmapped `Other` buttons of generic controllers.
pub fn held_pad_inputs(gamepad: &Gamepad) -> Vec<PadInput> {
    let mut held: Vec<PadInput> = all_pad_inputs()
        .into_iter()
        .filter(|input| input.is_pressed(gamepad))
        .collect();
    for button in gamepad.digital().get_pressed() {
        if matches!(button, GamepadButton::Other(_)) {
            held.push(PadInput::Button(*button));
        }
    }
    held
}

/// Actions that can be bound to the controller, in display order, with their preference names
/// and UI labels.
pub const BINDABLE_ACTIONS: &[(Action, &str, &str)] = &[
    (Action::NoteLeft, "NOTE_LEFT", "Note Left"),
    (Action::NoteDown, "NOTE_DOWN", "Note Down"),
    (Action::NoteUp, "NOTE_UP", "Note Up"),
    (Action::NoteRight, "NOTE_RIGHT", "Note Right"),
    (Action::UiUp, "UI_UP", "Menu Up"),
    (Action::UiDown, "UI_DOWN", "Menu Down"),
    (Action::UiLeft, "UI_LEFT", "Menu Left"),
    (Action::UiRight, "UI_RIGHT", "Menu Right"),
    (Action::Accept, "ACCEPT", "Accept"),
    (Action::Back, "BACK", "Back"),
    (Action::Pause, "PAUSE", "Pause"),
    (Action::Reset, "RESET", "Reset"),
    (Action::CutsceneAdvance, "CUTSCENE_ADVANCE", "Skip Dialogue"),
];

/// Actions the controller drives while a song is being played (countdown or playing).
pub const GAMEPLAY_ACTIONS: &[Action] = &[
    Action::NoteLeft,
    Action::NoteDown,
    Action::NoteUp,
    Action::NoteRight,
    Action::Pause,
    Action::Reset,
    Action::CutsceneAdvance,
];

/// Actions the controller drives in menus, the pause screen and game over.
pub const MENU_ACTIONS: &[Action] = &[
    Action::UiUp,
    Action::UiDown,
    Action::UiLeft,
    Action::UiRight,
    Action::Accept,
    Action::Back,
    Action::Pause,
    Action::CutsceneAdvance,
];

/// The actions injected in the current context.
pub fn actions_for_context(notes_active: bool) -> &'static [Action] {
    if notes_active {
        GAMEPLAY_ACTIONS
    } else {
        MENU_ACTIONS
    }
}

/// Preference name of a bindable action (`"NOTE_LEFT"`).
pub fn action_pref_name(action: Action) -> Option<&'static str> {
    BINDABLE_ACTIONS
        .iter()
        .find(|(a, _, _)| *a == action)
        .map(|(_, name, _)| *name)
}

/// Default Xbox layout: D-pad, face buttons and shoulders play notes; D-pad and left stick
/// navigate menus; A accepts, B goes back, Menu pauses.
pub fn default_pad_bindings() -> HashMap<Action, Vec<PadInput>> {
    use GamepadButton as B;
    use PadInput::{Button, Stick as S};
    let mut map = HashMap::new();
    map.insert(
        Action::NoteLeft,
        vec![
            Button(B::DPadLeft),
            Button(B::West),
            Button(B::LeftTrigger2),
        ],
    );
    map.insert(
        Action::NoteDown,
        vec![
            Button(B::DPadDown),
            Button(B::South),
            Button(B::LeftTrigger),
        ],
    );
    map.insert(
        Action::NoteUp,
        vec![Button(B::DPadUp), Button(B::North), Button(B::RightTrigger)],
    );
    map.insert(
        Action::NoteRight,
        vec![
            Button(B::DPadRight),
            Button(B::East),
            Button(B::RightTrigger2),
        ],
    );
    map.insert(
        Action::UiUp,
        vec![Button(B::DPadUp), S(Stick::Left, StickDir::Up)],
    );
    map.insert(
        Action::UiDown,
        vec![Button(B::DPadDown), S(Stick::Left, StickDir::Down)],
    );
    map.insert(
        Action::UiLeft,
        vec![Button(B::DPadLeft), S(Stick::Left, StickDir::Left)],
    );
    map.insert(
        Action::UiRight,
        vec![Button(B::DPadRight), S(Stick::Left, StickDir::Right)],
    );
    map.insert(Action::Accept, vec![Button(B::South), Button(B::Start)]);
    map.insert(Action::Back, vec![Button(B::East)]);
    map.insert(Action::Pause, vec![Button(B::Start)]);
    map.insert(Action::Reset, Vec::new());
    map.insert(Action::CutsceneAdvance, vec![Button(B::South)]);
    map
}

/// Which controller drives the game.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum GamepadDevicePref {
    /// The last controller that was used, or the first connected one.
    #[default]
    Auto,
    /// Ignore controllers (keyboard only).
    Disabled,
    /// The connected controller with this OS name.
    Named(String),
}

impl GamepadDevicePref {
    pub fn parse(raw: &str) -> Self {
        let trimmed = raw.trim();
        match trimmed.to_ascii_lowercase().as_str() {
            "" | "auto" => Self::Auto,
            "none" | "off" | "disabled" | "keyboard" => Self::Disabled,
            _ => Self::Named(trimmed.to_string()),
        }
    }

    pub fn pref_value(&self) -> String {
        match self {
            Self::Auto => "auto".into(),
            Self::Disabled => "none".into(),
            Self::Named(name) => name.clone(),
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::Auto => "Auto".into(),
            Self::Disabled => "Keyboard only".into(),
            Self::Named(name) => name.clone(),
        }
    }
}

/// Controller bindings and device choice (mirrors the `gamepadBindings` / `gamepadDevice`
/// preferences).
#[derive(Resource, Debug, Clone, PartialEq)]
pub struct GamepadControls {
    pub bindings: HashMap<Action, Vec<PadInput>>,
    pub device: GamepadDevicePref,
}

impl Default for GamepadControls {
    fn default() -> Self {
        Self {
            bindings: default_pad_bindings(),
            device: GamepadDevicePref::Auto,
        }
    }
}

impl GamepadControls {
    /// Builds from preferences: actions missing from `bindings` keep their defaults; names that
    /// do not parse are skipped.
    pub fn from_prefs(bindings: &BTreeMap<String, Vec<String>>, device: &str) -> Self {
        let mut out = Self {
            device: GamepadDevicePref::parse(device),
            ..Self::default()
        };
        for (action, name, _) in BINDABLE_ACTIONS {
            let Some(raw) = bindings
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(name))
                .map(|(_, v)| v)
            else {
                continue;
            };
            let mut parsed = Vec::new();
            for input in raw.iter().filter_map(|r| PadInput::parse(r)) {
                if !parsed.contains(&input) {
                    parsed.push(input);
                }
            }
            out.bindings.insert(*action, parsed);
        }
        out
    }

    /// The full binding table in preference form.
    pub fn bindings_to_prefs(&self) -> BTreeMap<String, Vec<String>> {
        BINDABLE_ACTIONS
            .iter()
            .map(|(action, name, _)| {
                (
                    (*name).to_string(),
                    self.inputs_for(*action)
                        .iter()
                        .map(|i| i.pref_name())
                        .collect(),
                )
            })
            .collect()
    }

    pub fn inputs_for(&self, action: Action) -> &[PadInput] {
        self.bindings.get(&action).map(Vec::as_slice).unwrap_or(&[])
    }

    /// Adds `input` to `action`, or removes it if it was already bound there. Returns whether
    /// it is bound afterwards.
    pub fn toggle_binding(&mut self, action: Action, input: PadInput) -> bool {
        let list = self.bindings.entry(action).or_default();
        if let Some(pos) = list.iter().position(|i| *i == input) {
            list.remove(pos);
            false
        } else {
            list.push(input);
            true
        }
    }

    /// Whether any input bound to `action` is held on `gamepad`.
    pub fn action_pressed(&self, gamepad: &Gamepad, action: Action) -> bool {
        self.inputs_for(action)
            .iter()
            .any(|i| i.is_pressed(gamepad))
    }
}

/// Runtime controller state: connected devices, the active one, and the keys pressed on its
/// behalf.
#[derive(Resource, Debug, Default)]
pub struct GamepadState {
    /// Connected controllers (entity, OS name), oldest first.
    pub connected: Vec<(Entity, String)>,
    /// The controller currently driving the game.
    pub active: Option<Entity>,
    pub active_name: Option<String>,
    /// While true, no actions are injected (the setup screen is capturing a button).
    pub capture: bool,
    /// After a capture, injection stays off until every input on the controller is released,
    /// so the captured button does not also trigger its old action.
    pub wait_for_release: bool,
    /// Actions held through the controller this frame.
    pub held_actions: HashSet<Action>,
    pref_revision: Option<u64>,
    injected: HashMap<Action, KeyCode>,
    owned_keys: HashMap<KeyCode, u32>,
}

impl GamepadState {
    pub fn is_connected(&self) -> bool {
        self.active.is_some()
    }
}

/// Picks the controller to use. `Auto` keeps the current one while it stays connected, switches
/// to a controller that just had a button pressed, and otherwise uses the first connected one.
pub fn choose_active_gamepad(
    pref: &GamepadDevicePref,
    connected: &[(Entity, String)],
    current: Option<Entity>,
    just_used: Option<Entity>,
) -> Option<Entity> {
    match pref {
        GamepadDevicePref::Disabled => None,
        GamepadDevicePref::Named(name) => {
            connected.iter().find(|(_, n)| n == name).map(|(e, _)| *e)
        }
        GamepadDevicePref::Auto => {
            let is_connected = |e: Entity| connected.iter().any(|(c, _)| *c == e);
            just_used
                .filter(|e| is_connected(*e))
                .or_else(|| current.filter(|e| is_connected(*e)))
                .or_else(|| {
                    connected
                        .iter()
                        .find(|(_, name)| !looks_like_non_gamepad(name))
                        .or_else(|| connected.first())
                        .map(|(e, _)| *e)
                })
        }
    }
}

/// Keyboards, mice and RGB controllers often expose a joystick interface that the OS reports as
/// a gamepad (e.g. "NuPhy Kick75 IO System Control", "ASRock LED Controller"). `Auto` picks a
/// real controller first; these stay selectable by name.
pub fn looks_like_non_gamepad(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [
        "keyboard",
        "keybord",
        "mouse",
        "system control",
        "consumer control",
        "led controller",
    ]
    .iter()
    .any(|word| lower.contains(word))
}

/// Reloads [`GamepadControls`] when preferences change.
fn sync_gamepad_controls_from_prefs(
    prefs: Option<Res<crate::core::preferences::UserPreferences>>,
    mut state: ResMut<GamepadState>,
    mut controls: ResMut<GamepadControls>,
) {
    let Some(prefs) = prefs else {
        return;
    };
    let revision = prefs.revision();
    if state.pref_revision == Some(revision) {
        return;
    }
    state.pref_revision = Some(revision);
    let snap = prefs.snapshot();
    let next = GamepadControls::from_prefs(&snap.gamepad_bindings, &snap.gamepad_device);
    if *controls != next {
        *controls = next;
    }
}

/// Tracks connected controllers and presses/releases action keys for the active one.
#[allow(clippy::too_many_arguments)] // Bevy system: dependencies are parameters.
pub(crate) fn inject_gamepad_actions(
    gamepads: Query<(Entity, &Name, &Gamepad)>,
    app_scene: Option<Res<crate::ui::AppScene>>,
    play_state: Option<Res<crate::play::scene::PlayState>>,
    pad_controls: Res<GamepadControls>,
    controls: Option<Res<Controls>>,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut state: ResMut<GamepadState>,
) {
    let mut connected: Vec<(Entity, String)> = gamepads
        .iter()
        .map(|(e, name, _)| (e, name.as_str().to_string()))
        .collect();
    connected.sort_by_key(|(e, _)| *e);
    let just_used = gamepads
        .iter()
        .find(|(_, _, g)| g.digital().get_just_pressed().next().is_some())
        .map(|(e, _, _)| e);
    let active = choose_active_gamepad(&pad_controls.device, &connected, state.active, just_used);
    state.active_name = active.and_then(|a| {
        connected
            .iter()
            .find(|(e, _)| *e == a)
            .map(|(_, n)| n.clone())
    });
    state.active = active;
    state.connected = connected;

    let gamepad = active.and_then(|a| gamepads.get(a).ok()).map(|(_, _, g)| g);
    if state.wait_for_release && gamepad.is_none_or(|g| held_pad_inputs(g).is_empty()) {
        state.wait_for_release = false;
    }
    let notes_active = app_scene
        .as_deref()
        .is_some_and(|s| s.current == crate::ui::ActiveScene::Play)
        && play_state.as_deref().is_some_and(|p| {
            matches!(
                p.phase,
                crate::play::types::PlayPhase::Countdown | crate::play::types::PlayPhase::Playing
            )
        });
    let mut now_held = HashSet::new();
    if let Some(gamepad) = gamepad
        && !state.capture
        && !state.wait_for_release
    {
        for action in actions_for_context(notes_active) {
            if pad_controls.action_pressed(gamepad, *action) {
                now_held.insert(*action);
            }
        }
    }

    let released: Vec<Action> = state
        .held_actions
        .iter()
        .filter(|a| !now_held.contains(*a))
        .copied()
        .collect();
    for action in released {
        if let Some(key) = state.injected.remove(&action) {
            release_owned_key(&mut state, &mut keys, key);
        }
    }
    let pressed: Vec<Action> = now_held
        .iter()
        .filter(|a| !state.held_actions.contains(*a))
        .copied()
        .collect();
    for action in pressed {
        let Some(key) = controls
            .as_deref()
            .and_then(|c| c.keys_for(action).first().copied())
        else {
            continue;
        };
        let owned = state.owned_keys.get(&key).copied().unwrap_or(0);
        if owned == 0 {
            if keys.pressed(key) {
                // Held on the keyboard: leave it to the keyboard, do not take ownership.
                continue;
            }
            keys.press(key);
        }
        state.owned_keys.insert(key, owned + 1);
        state.injected.insert(action, key);
    }
    state.held_actions = now_held;
}

fn release_owned_key(state: &mut GamepadState, keys: &mut ButtonInput<KeyCode>, key: KeyCode) {
    let Some(count) = state.owned_keys.get_mut(&key) else {
        return;
    };
    *count = count.saturating_sub(1);
    if *count == 0 {
        state.owned_keys.remove(&key);
        keys.release(key);
    }
}

/// A script vibration (`vibrate`) waiting to reach the active controller.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RumbleRequest {
    pub duration_s: f32,
    /// 0..1, before the `hapticsIntensityMultiplier` preference.
    pub amplitude: f32,
}

/// Vibrations queued this frame, sent by [`send_script_rumble`].
#[derive(Resource, Debug, Default)]
pub struct PendingRumble(pub Vec<RumbleRequest>);

/// Motor strength (0..1) for a script vibration, or `None` when the preferences turn it off:
/// scripts only vibrate with `hapticsMode` "All" ("Notes Only" keeps it to the notes).
pub fn script_rumble_strength(
    mode: crate::core::preferences::HapticsMode,
    multiplier: f32,
    request: RumbleRequest,
) -> Option<f32> {
    if mode != crate::core::preferences::HapticsMode::All
        || !request.duration_s.is_finite()
        || request.duration_s <= 0.0
    {
        return None;
    }
    let strength = (request.amplitude * multiplier).clamp(0.0, 1.0);
    (strength > 0.0).then_some(strength)
}

/// Sends queued script vibrations to the active controller.
fn send_script_rumble(
    prefs: Option<Res<crate::core::preferences::UserPreferences>>,
    state: Res<GamepadState>,
    mut pending: ResMut<PendingRumble>,
    mut rumble: MessageWriter<GamepadRumbleRequest>,
) {
    if pending.0.is_empty() {
        return;
    }
    let requests = std::mem::take(&mut pending.0);
    let (Some(prefs), Some(gamepad)) = (prefs, state.active) else {
        return;
    };
    let snap = prefs.snapshot();
    for request in requests {
        if let Some(strength) = script_rumble_strength(
            snap.haptics_mode,
            snap.haptics_intensity_multiplier,
            request,
        ) {
            rumble.write(GamepadRumbleRequest::Add {
                duration: std::time::Duration::from_secs_f32(request.duration_s.min(10.0)),
                intensity: GamepadRumbleIntensity {
                    strong_motor: strength,
                    weak_motor: strength,
                },
                gamepad,
            });
        }
    }
}

/// Registers controller support.
pub struct GamepadInputPlugin;

impl Plugin for GamepadInputPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<GamepadControls>()
            .init_resource::<GamepadState>()
            .init_resource::<PendingRumble>()
            .add_systems(
                PreUpdate,
                (sync_gamepad_controls_from_prefs, inject_gamepad_actions)
                    .chain()
                    .after(InputSystems),
            )
            .add_systems(Update, send_script_rumble);
    }
}
