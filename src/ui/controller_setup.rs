//! Options > Controls > Controller Setup: a temporary screen with a live Xbox controller map,
//! the controller bindings (remappable), the connection status and the device selector.
//!
//! The controller itself is handled by `core::input::gamepad`; this screen only edits
//! `GamepadControls` (saved to preferences) and draws the active controller's state.

use bevy::input::gamepad::{Gamepad, GamepadButton};
use bevy::prelude::*;
use bevy::sprite::Anchor;
use bevy::text::Justify;

use crate::core::input::gamepad::{
    BINDABLE_ACTIONS, GamepadControls, GamepadDevicePref, GamepadState, PadInput, Stick,
    held_pad_inputs, stick_value,
};
use crate::core::preferences::UserPreferences;
use crate::input::{Action, Controls};
use crate::mods::ModRegistry;
use crate::ui::main_menu::{
    CANCEL_SFX_PATH, CONFIRM_SFX_PATH, MainMenuState, MainMenuSubScreen, SCROLL_SFX_PATH,
    tick_main_menu_system,
};
use crate::ui::menu_shared::{ActiveScene, AppScene, play_menu_sfx};
use crate::utils::constants::FONT_VCR_OSD_MONO;

/// Seconds a "press a button" capture waits before cancelling.
pub const CAPTURE_TIMEOUT_S: f32 = 6.0;
/// Rows of the binding list visible at once.
const LIST_WINDOW: usize = 9;
/// Centre of the controller drawing.
const MAP_CENTER: Vec2 = Vec2::new(0.0, 128.0);
const Z_PANEL: f32 = 30.0;

/// One selectable row of the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupRow {
    Device,
    Binding(Action),
    ResetDefaults,
    Back,
}

/// The rows in display order.
pub fn setup_rows() -> Vec<SetupRow> {
    let mut rows = vec![SetupRow::Device];
    rows.extend(
        BINDABLE_ACTIONS
            .iter()
            .map(|(a, _, _)| SetupRow::Binding(*a)),
    );
    rows.push(SetupRow::ResetDefaults);
    rows.push(SetupRow::Back);
    rows
}

/// Device choices offered by the selector: Auto, keyboard only, every connected controller,
/// and the saved controller when it is not connected.
pub fn device_options(current: &GamepadDevicePref, connected: &[String]) -> Vec<GamepadDevicePref> {
    let mut out = vec![GamepadDevicePref::Auto, GamepadDevicePref::Disabled];
    for name in connected {
        let pref = GamepadDevicePref::Named(name.clone());
        if !out.contains(&pref) {
            out.push(pref);
        }
    }
    if !out.contains(current) {
        out.push(current.clone());
    }
    out
}

/// Steps the device choice by `dir` (wrapping).
pub fn step_device(
    current: &GamepadDevicePref,
    connected: &[String],
    dir: i32,
) -> GamepadDevicePref {
    let options = device_options(current, connected);
    let len = options.len() as i32;
    let idx = options.iter().position(|o| o == current).unwrap_or(0) as i32;
    let next = (idx + dir).rem_euclid(len) as usize;
    options.get(next).cloned().unwrap_or_default()
}

#[derive(Resource, Debug, Default)]
pub struct ControllerSetupState {
    open: bool,
    /// Ignore input on the frame the screen opens (the Accept that opened it).
    skip_input: bool,
    selected: usize,
    /// Action waiting for a button, and seconds left.
    capturing: Option<(Action, f32)>,
    /// Inputs held when the capture started or on the previous frame (stick edges).
    capture_held: Vec<PadInput>,
    /// Text shown under the list after the last change.
    message: String,
}

#[derive(Component)]
struct ControllerSetupEntity;

#[derive(Clone, Copy)]
enum PartKind {
    Button(GamepadButton),
    StickBase(Stick),
    /// Knob with its rest position.
    StickKnob(Stick, Vec2),
    /// Trigger fill bar: button, left edge x, full width.
    TriggerFill(GamepadButton, f32, f32),
}

#[derive(Component)]
struct PadPart {
    kind: PartKind,
    base: Color,
    material: Handle<ColorMaterial>,
}

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum SetupText {
    Status,
    LiveActions,
    List,
    Help,
}

#[derive(bevy::ecs::system::SystemParam)]
struct SetupAssets<'w> {
    mods: Res<'w, ModRegistry>,
    asset_server: Res<'w, AssetServer>,
    meshes: ResMut<'w, Assets<Mesh>>,
    materials: ResMut<'w, Assets<ColorMaterial>>,
}

#[allow(clippy::too_many_arguments)] // Bevy system: dependencies are parameters.
fn tick_controller_setup_system(
    time: Res<Time>,
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    controls: Res<Controls>,
    app_scene: Res<AppScene>,
    mut menu: ResMut<MainMenuState>,
    mut state: ResMut<ControllerSetupState>,
    mut pad_state: ResMut<GamepadState>,
    mut pad_controls: ResMut<GamepadControls>,
    prefs: Option<Res<UserPreferences>>,
    gamepads: Query<&Gamepad>,
    entities: Query<Entity, With<ControllerSetupEntity>>,
    mut assets: SetupAssets,
) {
    let open = app_scene.current == ActiveScene::MainMenu
        && menu.active
        && menu.sub_screen == MainMenuSubScreen::ControllerSetup;
    if !open {
        if state.open {
            for e in &entities {
                commands.entity(e).despawn();
            }
            *state = ControllerSetupState::default();
            pad_state.capture = false;
        }
        return;
    }
    if !state.open {
        spawn_screen(&mut commands, &mut assets);
        state.open = true;
        state.skip_input = true;
        state.selected = 0;
        return;
    }
    if state.skip_input {
        state.skip_input = false;
        return;
    }
    let gamepad = pad_state.active.and_then(|e| gamepads.get(e).ok());

    // Capture: the next controller input is added to (or removed from) the action.
    if let Some((action, left_s)) = state.capturing {
        pad_state.capture = true;
        let held = gamepad.map(held_pad_inputs).unwrap_or_default();
        let fresh = held
            .iter()
            .find(|i| !state.capture_held.contains(i))
            .copied();
        state.capture_held = held;
        let left_s = left_s - time.delta_secs();
        if let Some(input) = fresh {
            let bound = pad_controls.toggle_binding(action, input);
            save_bindings(prefs.as_deref(), &pad_controls);
            state.message = format!(
                "{} {} {}",
                input.label(),
                if bound { "added to" } else { "removed from" },
                action_label(action)
            );
            end_capture(&mut state, &mut pad_state);
            play_menu_sfx(
                &mut commands,
                &assets.mods,
                &assets.asset_server,
                CONFIRM_SFX_PATH,
                0.7,
            );
        } else if keys.just_pressed(KeyCode::Escape) || left_s <= 0.0 {
            state.message = "Capture cancelled.".into();
            end_capture(&mut state, &mut pad_state);
            play_menu_sfx(
                &mut commands,
                &assets.mods,
                &assets.asset_server,
                CANCEL_SFX_PATH,
                0.7,
            );
        } else {
            state.capturing = Some((action, left_s));
        }
        return;
    }

    let hit = |action: Action, raw: &[KeyCode]| {
        controls.just_pressed(&keys, action) || raw.iter().any(|k| keys.just_pressed(*k))
    };
    let up = hit(Action::UiUp, &[KeyCode::ArrowUp, KeyCode::KeyW]);
    let down = hit(Action::UiDown, &[KeyCode::ArrowDown, KeyCode::KeyS]);
    let left = hit(Action::UiLeft, &[KeyCode::ArrowLeft, KeyCode::KeyA]);
    let right = hit(Action::UiRight, &[KeyCode::ArrowRight, KeyCode::KeyD]);
    let accept = hit(Action::Accept, &[KeyCode::Enter, KeyCode::Space]);
    let back = hit(Action::Back, &[KeyCode::Escape]);
    let clear = keys.just_pressed(KeyCode::Backspace) || keys.just_pressed(KeyCode::Delete);

    let rows = setup_rows();
    let count = rows.len();
    state.selected = state.selected.min(count - 1);
    let row = rows.get(state.selected).copied().unwrap_or(SetupRow::Back);
    let sfx = |commands: &mut Commands, path: &str| {
        play_menu_sfx(commands, &assets.mods, &assets.asset_server, path, 0.7);
    };

    if up || down {
        state.selected = if up {
            (state.selected + count - 1) % count
        } else {
            (state.selected + 1) % count
        };
        sfx(&mut commands, SCROLL_SFX_PATH);
    } else if back || (accept && row == SetupRow::Back) {
        menu.sub_screen = MainMenuSubScreen::Options;
        menu.overlay_dirty = true;
        sfx(&mut commands, CANCEL_SFX_PATH);
    } else {
        match row {
            SetupRow::Device if left || right || accept => {
                let names: Vec<String> =
                    pad_state.connected.iter().map(|(_, n)| n.clone()).collect();
                let next = step_device(&pad_controls.device, &names, if left { -1 } else { 1 });
                state.message = format!("Input device: {}", next.label());
                pad_controls.device = next;
                if let Some(p) = prefs.as_deref() {
                    let value = pad_controls.device.pref_value();
                    p.update_saved(|d| d.gamepad_device = value);
                }
                sfx(&mut commands, CONFIRM_SFX_PATH);
            }
            SetupRow::Binding(action) if accept => {
                state.capturing = Some((action, CAPTURE_TIMEOUT_S));
                state.capture_held = gamepad.map(held_pad_inputs).unwrap_or_default();
                pad_state.capture = true;
                state.message.clear();
                sfx(&mut commands, SCROLL_SFX_PATH);
            }
            SetupRow::Binding(action) if clear => {
                pad_controls.bindings.insert(action, Vec::new());
                save_bindings(prefs.as_deref(), &pad_controls);
                state.message = format!("{} cleared.", action_label(action));
                sfx(&mut commands, CANCEL_SFX_PATH);
            }
            SetupRow::ResetDefaults if accept => {
                let device = pad_controls.device.clone();
                *pad_controls = GamepadControls {
                    device,
                    ..GamepadControls::default()
                };
                if let Some(p) = prefs.as_deref() {
                    p.update_saved(|d| d.gamepad_bindings.clear());
                }
                state.message = "Controller bindings reset to the Xbox defaults.".into();
                sfx(&mut commands, CONFIRM_SFX_PATH);
            }
            _ => {}
        }
    }
}

fn end_capture(state: &mut ControllerSetupState, pad_state: &mut GamepadState) {
    state.capturing = None;
    state.capture_held.clear();
    pad_state.capture = false;
    // The captured button is still down: do not let it trigger its actions on release.
    pad_state.wait_for_release = true;
}

fn save_bindings(prefs: Option<&UserPreferences>, pad_controls: &GamepadControls) {
    if let Some(p) = prefs {
        let saved = pad_controls.bindings_to_prefs();
        p.update_saved(|d| d.gamepad_bindings = saved);
    }
}

fn action_label(action: Action) -> &'static str {
    BINDABLE_ACTIONS
        .iter()
        .find(|(a, _, _)| *a == action)
        .map_or("?", |(_, _, label)| *label)
}

/// The list text (device row, bindings, reset, back), windowed around the selection.
pub fn format_setup_list(
    selected: usize,
    capturing: Option<(Action, f32)>,
    pad_controls: &GamepadControls,
) -> String {
    let rows = setup_rows();
    let lines: Vec<String> = rows
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let marker = if i == selected { "> " } else { "  " };
            let body = match row {
                SetupRow::Device => format!("Input Device:   < {} >", pad_controls.device.label()),
                SetupRow::Binding(action) => {
                    let value = match capturing {
                        Some((a, left_s)) if a == *action => format!(
                            "[PRESS A BUTTON... {}s]  (a bound button removes it)",
                            left_s.ceil().max(0.0)
                        ),
                        _ => {
                            let inputs = pad_controls.inputs_for(*action);
                            if inputs.is_empty() {
                                "(none)".to_string()
                            } else {
                                inputs
                                    .iter()
                                    .map(|i| i.label())
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            }
                        }
                    };
                    format!("{:<15} {value}", action_label(*action))
                }
                SetupRow::ResetDefaults => "Reset to Xbox defaults".into(),
                SetupRow::Back => "Back".into(),
            };
            format!("{marker}{body}")
        })
        .collect();
    let start = selected
        .saturating_sub(LIST_WINDOW / 2)
        .min(lines.len().saturating_sub(LIST_WINDOW));
    lines
        .iter()
        .skip(start)
        .take(LIST_WINDOW)
        .cloned()
        .collect::<Vec<_>>()
        .join("\n")
}

#[allow(clippy::too_many_arguments)] // Bevy system: dependencies are parameters.
fn draw_controller_setup_system(
    state: Res<ControllerSetupState>,
    pad_state: Res<GamepadState>,
    pad_controls: Res<GamepadControls>,
    gamepads: Query<&Gamepad>,
    mut parts: Query<(&PadPart, &mut Transform)>,
    mut texts: Query<(&SetupText, &mut Text2d, &mut TextColor)>,
    mut materials: ResMut<Assets<ColorMaterial>>,
) {
    if !state.open {
        return;
    }
    let gamepad = pad_state.active.and_then(|e| gamepads.get(e).ok());

    for (part, mut tf) in &mut parts {
        let (pressed, analog) = match (part.kind, gamepad) {
            (PartKind::Button(b), Some(g)) => (g.pressed(b), g.get(b).unwrap_or(0.0)),
            (PartKind::TriggerFill(b, ..), Some(g)) => {
                let v = g.get(b).unwrap_or(if g.pressed(b) { 1.0 } else { 0.0 });
                (g.pressed(b), v)
            }
            (PartKind::StickBase(s), Some(g)) => {
                let thumb = match s {
                    Stick::Left => GamepadButton::LeftThumb,
                    Stick::Right => GamepadButton::RightThumb,
                };
                (g.pressed(thumb), stick_value(g, s).length())
            }
            (PartKind::StickKnob(s, _), Some(g)) => (false, stick_value(g, s).length()),
            _ => (false, 0.0),
        };
        match part.kind {
            PartKind::StickKnob(stick, rest) => {
                let v = gamepad
                    .map_or(Vec2::ZERO, |g| stick_value(g, stick))
                    .clamp_length_max(1.0);
                tf.translation.x = rest.x + v.x * 18.0;
                tf.translation.y = rest.y + v.y * 18.0;
            }
            PartKind::TriggerFill(_, left_x, width) => {
                let v = analog.clamp(0.0, 1.0);
                tf.scale.x = v.max(0.001);
                tf.translation.x = left_x + width * v * 0.5;
            }
            _ => {}
        }
        let lit = pressed || matches!(part.kind, PartKind::StickKnob(..)) && analog > 0.2;
        let color = if gamepad.is_none() {
            dim(part.base, 0.25)
        } else if lit {
            brighten(part.base)
        } else {
            dim(part.base, 0.5)
        };
        if let Some(mut mat) = materials.get_mut(&part.material)
            && mat.color != color
        {
            mat.color = color;
        }
    }

    for (kind, mut text, mut color) in &mut texts {
        let (value, col) = match kind {
            SetupText::Status => match (&pad_state.active_name, &pad_controls.device) {
                (_, GamepadDevicePref::Disabled) => (
                    "Controller disabled (keyboard only)".to_string(),
                    Color::srgb(0.8, 0.8, 0.8),
                ),
                (Some(name), _) => (format!("CONNECTED: {name}"), Color::srgb(0.4, 1.0, 0.45)),
                (None, GamepadDevicePref::Named(name)) => (
                    format!("DISCONNECTED: {name} (choose another device)"),
                    Color::srgb(1.0, 0.4, 0.4),
                ),
                (None, _) => (
                    format!(
                        "NO CONTROLLER CONNECTED ({} device(s) seen)",
                        pad_state.connected.len()
                    ),
                    Color::srgb(1.0, 0.4, 0.4),
                ),
            },
            SetupText::LiveActions => {
                let held = gamepad.map(held_pad_inputs).unwrap_or_default();
                let inputs: Vec<String> = held.iter().map(|i| i.label()).collect();
                let actions: Vec<&str> = BINDABLE_ACTIONS
                    .iter()
                    .filter(|(a, _, _)| gamepad.is_some_and(|g| pad_controls.action_pressed(g, *a)))
                    .map(|(_, name, _)| *name)
                    .collect();
                (
                    format!(
                        "Held: {}    Actions: {}",
                        if inputs.is_empty() {
                            "-".into()
                        } else {
                            inputs.join(" ")
                        },
                        if actions.is_empty() {
                            "-".into()
                        } else {
                            actions.join(" ")
                        }
                    ),
                    Color::WHITE,
                )
            }
            SetupText::List => (
                format_setup_list(state.selected, state.capturing, &pad_controls),
                Color::WHITE,
            ),
            SetupText::Help => (
                format!(
                    "{}\n[Up/Down] Select  [Enter/A] Rebind/Change  [Left/Right] Device  [Backspace] Clear  [Esc/B] Back",
                    state.message
                ),
                Color::srgb(0.85, 0.85, 0.85),
            ),
        };
        if text.0 != value {
            text.0 = value;
        }
        if color.0 != col {
            color.0 = col;
        }
    }
}

fn dim(c: Color, k: f32) -> Color {
    let s = c.to_srgba();
    Color::srgba(s.red * k, s.green * k, s.blue * k, 1.0)
}

fn brighten(c: Color) -> Color {
    let s = c.to_srgba();
    Color::srgb(
        s.red + (1.0 - s.red) * 0.35,
        s.green + (1.0 - s.green) * 0.35,
        s.blue + (1.0 - s.blue) * 0.35,
    )
}

fn spawn_screen(commands: &mut Commands, assets: &mut SetupAssets) {
    let font_srv = assets
        .mods
        .resolve_asset_server_path(FONT_VCR_OSD_MONO)
        .unwrap_or_else(|| FONT_VCR_OSD_MONO.to_string());
    let font: Handle<Font> = assets.asset_server.load(font_srv);

    // Backdrop panel.
    commands.spawn((
        Sprite {
            color: Color::srgba(0.04, 0.05, 0.1, 0.9),
            custom_size: Some(Vec2::new(1200.0, 700.0)),
            ..default()
        },
        Transform::from_xyz(0.0, 0.0, Z_PANEL),
        ControllerSetupEntity,
    ));

    let text = |commands: &mut Commands,
                value: &str,
                size: f32,
                anchor: Anchor,
                pos: Vec2,
                kind: Option<SetupText>| {
        let mut e = commands.spawn((
            Text2d::new(value),
            TextFont {
                font: font.clone().into(),
                font_size: FontSize::Px(size),
                ..default()
            },
            TextColor(Color::WHITE),
            TextLayout::justify(Justify::Left),
            anchor,
            Transform::from_xyz(pos.x, pos.y, Z_PANEL + 5.0),
            ControllerSetupEntity,
        ));
        if let Some(kind) = kind {
            e.insert(kind);
        }
    };
    text(
        commands,
        "OPTIONS > CONTROLLER SETUP",
        24.0,
        Anchor::CENTER,
        Vec2::new(0.0, 330.0),
        None,
    );
    text(
        commands,
        "",
        18.0,
        Anchor::CENTER,
        Vec2::new(0.0, 302.0),
        Some(SetupText::Status),
    );
    text(
        commands,
        "",
        18.0,
        Anchor::CENTER,
        Vec2::new(0.0, -8.0),
        Some(SetupText::LiveActions),
    );
    text(
        commands,
        "",
        20.0,
        Anchor::TOP_LEFT,
        Vec2::new(-470.0, -30.0),
        Some(SetupText::List),
    );
    text(
        commands,
        "",
        16.0,
        Anchor::CENTER,
        Vec2::new(0.0, -305.0),
        Some(SetupText::Help),
    );

    // Controller drawing (body, grips, then inputs).
    let body = Color::srgb(0.32, 0.33, 0.36);
    let mut shape = |commands: &mut Commands,
                     mesh: Mesh,
                     pos: Vec2,
                     z: f32,
                     base: Color,
                     kind: Option<PartKind>| {
        let material = assets
            .materials
            .add(ColorMaterial::from_color(dim(base, 0.5)));
        let mut e = commands.spawn((
            Mesh2d(assets.meshes.add(mesh)),
            MeshMaterial2d(material.clone()),
            Transform::from_xyz(MAP_CENTER.x + pos.x, MAP_CENTER.y + pos.y, Z_PANEL + z),
            ControllerSetupEntity,
        ));
        if let Some(kind) = kind {
            e.insert(PadPart {
                kind,
                base,
                material,
            });
        }
    };
    shape(
        commands,
        Ellipse::new(235.0, 95.0).into(),
        Vec2::ZERO,
        1.0,
        brighten(body),
        None,
    );
    shape(
        commands,
        Circle::new(72.0).into(),
        Vec2::new(-158.0, -62.0),
        0.9,
        brighten(body),
        None,
    );
    shape(
        commands,
        Circle::new(72.0).into(),
        Vec2::new(158.0, -62.0),
        0.9,
        brighten(body),
        None,
    );

    let grey = Color::srgb(0.75, 0.76, 0.8);
    let buttons: [(GamepadButton, Mesh, Vec2, Color, &str); 15] = [
        (
            GamepadButton::South,
            Circle::new(15.0).into(),
            Vec2::new(125.0, 0.0),
            Color::srgb(0.35, 0.8, 0.25),
            "A",
        ),
        (
            GamepadButton::East,
            Circle::new(15.0).into(),
            Vec2::new(155.0, 30.0),
            Color::srgb(0.9, 0.2, 0.2),
            "B",
        ),
        (
            GamepadButton::West,
            Circle::new(15.0).into(),
            Vec2::new(95.0, 30.0),
            Color::srgb(0.2, 0.45, 0.95),
            "X",
        ),
        (
            GamepadButton::North,
            Circle::new(15.0).into(),
            Vec2::new(125.0, 60.0),
            Color::srgb(0.95, 0.8, 0.15),
            "Y",
        ),
        (
            GamepadButton::LeftTrigger,
            Rectangle::new(110.0, 20.0).into(),
            Vec2::new(-150.0, 108.0),
            grey,
            "LB",
        ),
        (
            GamepadButton::RightTrigger,
            Rectangle::new(110.0, 20.0).into(),
            Vec2::new(150.0, 108.0),
            grey,
            "RB",
        ),
        (
            GamepadButton::Select,
            Circle::new(10.0).into(),
            Vec2::new(-38.0, 35.0),
            grey,
            "View",
        ),
        (
            GamepadButton::Start,
            Circle::new(10.0).into(),
            Vec2::new(38.0, 35.0),
            grey,
            "Menu",
        ),
        (
            GamepadButton::Mode,
            Circle::new(16.0).into(),
            Vec2::new(0.0, 68.0),
            Color::srgb(0.6, 0.95, 0.6),
            "Guide",
        ),
        (
            GamepadButton::DPadUp,
            Rectangle::new(22.0, 28.0).into(),
            Vec2::new(-60.0, -14.0),
            grey,
            "",
        ),
        (
            GamepadButton::DPadDown,
            Rectangle::new(22.0, 28.0).into(),
            Vec2::new(-60.0, -66.0),
            grey,
            "",
        ),
        (
            GamepadButton::DPadLeft,
            Rectangle::new(28.0, 22.0).into(),
            Vec2::new(-86.0, -40.0),
            grey,
            "",
        ),
        (
            GamepadButton::DPadRight,
            Rectangle::new(28.0, 22.0).into(),
            Vec2::new(-34.0, -40.0),
            grey,
            "",
        ),
        (
            GamepadButton::LeftTrigger2,
            Rectangle::new(80.0, 24.0).into(),
            Vec2::new(-150.0, 145.0),
            Color::srgb(0.6, 0.6, 0.65),
            "LT",
        ),
        (
            GamepadButton::RightTrigger2,
            Rectangle::new(80.0, 24.0).into(),
            Vec2::new(150.0, 145.0),
            Color::srgb(0.6, 0.6, 0.65),
            "RT",
        ),
    ];
    for (button, mesh, pos, color, label) in buttons {
        let is_trigger = matches!(
            button,
            GamepadButton::LeftTrigger2 | GamepadButton::RightTrigger2
        );
        shape(
            commands,
            mesh,
            pos,
            2.0,
            color,
            (!is_trigger).then_some(PartKind::Button(button)),
        );
        if is_trigger {
            // Analog fill drawn over the trigger outline.
            let width = 80.0;
            let left_x = MAP_CENTER.x + pos.x - width * 0.5;
            shape(
                commands,
                Rectangle::new(width, 24.0).into(),
                pos,
                2.5,
                Color::srgb(0.95, 0.6, 0.2),
                Some(PartKind::TriggerFill(button, left_x, width)),
            );
        }
        if !label.is_empty() {
            text(
                commands,
                label,
                12.0,
                Anchor::CENTER,
                MAP_CENTER + pos,
                None,
            );
        }
    }
    for (stick, pos, label) in [
        (Stick::Left, Vec2::new(-125.0, 25.0), "LS"),
        (Stick::Right, Vec2::new(60.0, -45.0), "RS"),
    ] {
        shape(
            commands,
            Circle::new(34.0).into(),
            pos,
            2.0,
            grey,
            Some(PartKind::StickBase(stick)),
        );
        shape(
            commands,
            Circle::new(17.0).into(),
            pos,
            3.0,
            Color::srgb(0.9, 0.9, 0.95),
            Some(PartKind::StickKnob(stick, MAP_CENTER + pos)),
        );
        text(
            commands,
            label,
            12.0,
            Anchor::CENTER,
            MAP_CENTER + pos + Vec2::new(0.0, -46.0),
            None,
        );
    }
}

pub struct ControllerSetupPlugin;

impl Plugin for ControllerSetupPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ControllerSetupState>().add_systems(
            Update,
            (tick_controller_setup_system, draw_controller_setup_system)
                .chain()
                .after(tick_main_menu_system),
        );
    }
}
