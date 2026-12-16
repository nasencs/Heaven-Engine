//! Controller support (`core::input::gamepad`) and the controller setup screen model
//! (`ui::controller_setup`).

use std::collections::BTreeMap;

use bevy::input::gamepad::{Gamepad, GamepadButton};
use bevy::prelude::*;

use crate::core::input::gamepad::*;
use crate::input::{Action, Controls};
use crate::ui::controller_setup::{
    SetupRow, device_options, format_setup_list, setup_rows, step_device,
};

#[test]
fn pad_input_names_round_trip_and_labels_use_xbox_names() {
    let mut inputs = all_pad_inputs();
    inputs.push(PadInput::Button(GamepadButton::Other(12)));
    for input in inputs {
        let name = input.pref_name();
        assert_eq!(PadInput::parse(&name), Some(input), "{name}");
        assert_eq!(
            PadInput::parse(&name.to_ascii_lowercase()),
            Some(input),
            "{name}"
        );
    }
    assert_eq!(PadInput::Button(GamepadButton::South).label(), "A");
    assert_eq!(PadInput::Button(GamepadButton::LeftTrigger2).label(), "LT");
    assert_eq!(PadInput::Stick(Stick::Left, StickDir::Up).label(), "LS Up");
    assert_eq!(PadInput::parse("NotAButton"), None);
    assert_eq!(PadInput::parse(""), None);
}

#[test]
fn stick_directions_need_half_deflection() {
    assert!(stick_dir_pressed(Vec2::new(0.0, 0.5), StickDir::Up));
    assert!(!stick_dir_pressed(Vec2::new(0.0, 0.49), StickDir::Up));
    assert!(stick_dir_pressed(Vec2::new(-0.8, 0.0), StickDir::Left));
    assert!(!stick_dir_pressed(Vec2::new(-0.8, 0.0), StickDir::Right));
    assert!(stick_dir_pressed(Vec2::new(0.0, -1.0), StickDir::Down));
}

#[test]
fn preferences_fill_missing_actions_with_defaults_and_skip_unknown_names() {
    let defaults = GamepadControls::default();
    let empty = GamepadControls::from_prefs(&BTreeMap::new(), "auto");
    assert_eq!(empty, defaults);

    let mut saved = BTreeMap::new();
    saved.insert(
        "note_left".to_string(),
        vec![
            "North".into(),
            "bogus".into(),
            "North".into(),
            "LeftStickLeft".into(),
        ],
    );
    let controls = GamepadControls::from_prefs(&saved, "Xbox Wireless Controller");
    assert_eq!(
        controls.inputs_for(Action::NoteLeft),
        &[
            PadInput::Button(GamepadButton::North),
            PadInput::Stick(Stick::Left, StickDir::Left)
        ]
    );
    assert_eq!(
        controls.inputs_for(Action::NoteDown),
        defaults.inputs_for(Action::NoteDown)
    );
    assert_eq!(
        controls.device,
        GamepadDevicePref::Named("Xbox Wireless Controller".into())
    );

    let round = GamepadControls::from_prefs(&controls.bindings_to_prefs(), "auto");
    assert_eq!(round.bindings, controls.bindings);
    assert_eq!(controls.bindings_to_prefs().len(), BINDABLE_ACTIONS.len());
}

#[test]
fn device_preference_values() {
    assert_eq!(GamepadDevicePref::parse(""), GamepadDevicePref::Auto);
    assert_eq!(GamepadDevicePref::parse("AUTO"), GamepadDevicePref::Auto);
    assert_eq!(
        GamepadDevicePref::parse("none"),
        GamepadDevicePref::Disabled
    );
    assert_eq!(
        GamepadDevicePref::parse("keyboard"),
        GamepadDevicePref::Disabled
    );
    for pref in [
        GamepadDevicePref::Auto,
        GamepadDevicePref::Disabled,
        GamepadDevicePref::Named("Pad 2".into()),
    ] {
        assert_eq!(GamepadDevicePref::parse(&pref.pref_value()), pref);
    }
}

#[test]
fn toggling_a_binding_adds_then_removes_it() {
    let mut controls = GamepadControls::default();
    let y = PadInput::Button(GamepadButton::North);
    assert!(!controls.inputs_for(Action::Back).contains(&y));
    assert!(controls.toggle_binding(Action::Back, y));
    assert!(controls.inputs_for(Action::Back).contains(&y));
    assert!(!controls.toggle_binding(Action::Back, y));
    assert!(!controls.inputs_for(Action::Back).contains(&y));
}

#[test]
fn active_gamepad_selection() {
    let mut world = World::new();
    let a = world.spawn_empty().id();
    let b = world.spawn_empty().id();
    let connected = vec![(a, "Pad A".to_string()), (b, "Pad B".to_string())];

    let auto = GamepadDevicePref::Auto;
    assert_eq!(
        choose_active_gamepad(&auto, &connected, None, None),
        Some(a)
    );
    assert_eq!(
        choose_active_gamepad(&auto, &connected, Some(b), None),
        Some(b)
    );
    assert_eq!(
        choose_active_gamepad(&auto, &connected, Some(a), Some(b)),
        Some(b)
    );
    assert_eq!(choose_active_gamepad(&auto, &[], Some(a), None), None);

    let named = GamepadDevicePref::Named("Pad B".into());
    assert_eq!(
        choose_active_gamepad(&named, &connected, Some(a), Some(a)),
        Some(b)
    );
    let missing = GamepadDevicePref::Named("Pad C".into());
    assert_eq!(
        choose_active_gamepad(&missing, &connected, None, None),
        None
    );
    assert_eq!(
        choose_active_gamepad(&GamepadDevicePref::Disabled, &connected, Some(a), Some(a)),
        None
    );
}

#[test]
fn contexts_keep_note_and_menu_actions_apart() {
    let gameplay = actions_for_context(true);
    let menu = actions_for_context(false);
    for note in [
        Action::NoteLeft,
        Action::NoteDown,
        Action::NoteUp,
        Action::NoteRight,
    ] {
        assert!(gameplay.contains(&note));
        assert!(!menu.contains(&note), "notes must not scroll menus");
    }
    for ui in [Action::UiUp, Action::UiDown, Action::Accept, Action::Back] {
        assert!(menu.contains(&ui));
        assert!(!gameplay.contains(&ui), "menu actions must not hit notes");
    }
    assert!(gameplay.contains(&Action::Pause) && menu.contains(&Action::Pause));
}

fn injection_world() -> (World, Entity) {
    let mut world = World::new();
    world.insert_resource(ButtonInput::<KeyCode>::default());
    world.insert_resource(Controls::default());
    world.insert_resource(GamepadControls::default());
    world.insert_resource(GamepadState::default());
    let pad = world
        .spawn((Name::new("Xbox Wireless Controller"), Gamepad::default()))
        .id();
    (world, pad)
}

fn set_button(world: &mut World, pad: Entity, button: GamepadButton, down: bool) {
    let mut entity = world.entity_mut(pad);
    let mut gamepad = entity.get_mut::<Gamepad>().expect("gamepad");
    if down {
        gamepad.digital_mut().press(button);
    } else {
        gamepad.digital_mut().release(button);
    }
}

#[test]
fn controller_buttons_press_the_action_keys_in_menus() {
    let (mut world, pad) = injection_world();
    let system = world.register_system(inject_gamepad_actions);

    // A in a menu: Accept (Z), not Note Down (S, which would also scroll the menu).
    set_button(&mut world, pad, GamepadButton::South, true);
    world.run_system(system).expect("runs");
    {
        let keys = world.resource::<ButtonInput<KeyCode>>();
        assert!(keys.pressed(KeyCode::KeyZ));
        assert!(keys.just_pressed(KeyCode::KeyZ));
        assert!(!keys.pressed(KeyCode::KeyS));
    }
    let state = world.resource::<GamepadState>();
    assert_eq!(state.active, Some(pad));
    assert_eq!(
        state.active_name.as_deref(),
        Some("Xbox Wireless Controller")
    );

    set_button(&mut world, pad, GamepadButton::South, false);
    world.run_system(system).expect("runs");
    assert!(
        !world
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyZ)
    );
}

#[test]
fn releasing_the_controller_keeps_a_key_held_on_the_keyboard() {
    let (mut world, pad) = injection_world();
    let system = world.register_system(inject_gamepad_actions);
    world
        .resource_mut::<ButtonInput<KeyCode>>()
        .press(KeyCode::KeyZ);

    set_button(&mut world, pad, GamepadButton::South, true);
    world.run_system(system).expect("runs");
    set_button(&mut world, pad, GamepadButton::South, false);
    world.run_system(system).expect("runs");
    assert!(
        world
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyZ),
        "the keyboard still holds Z"
    );
}

#[test]
fn capture_and_disabled_device_inject_nothing() {
    let (mut world, pad) = injection_world();
    let system = world.register_system(inject_gamepad_actions);
    world.resource_mut::<GamepadState>().capture = true;
    set_button(&mut world, pad, GamepadButton::South, true);
    world.run_system(system).expect("runs");
    assert!(
        !world
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyZ)
    );

    // After a capture, nothing fires until the button is released.
    {
        let mut state = world.resource_mut::<GamepadState>();
        state.capture = false;
        state.wait_for_release = true;
    }
    world.run_system(system).expect("runs");
    assert!(
        !world
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyZ)
    );
    set_button(&mut world, pad, GamepadButton::South, false);
    world.run_system(system).expect("runs");
    assert!(!world.resource::<GamepadState>().wait_for_release);

    world.resource_mut::<GamepadControls>().device = GamepadDevicePref::Disabled;
    set_button(&mut world, pad, GamepadButton::South, true);
    world.run_system(system).expect("runs");
    assert!(
        !world
            .resource::<ButtonInput<KeyCode>>()
            .pressed(KeyCode::KeyZ)
    );
    assert_eq!(world.resource::<GamepadState>().active, None);
}

#[test]
fn setup_screen_rows_devices_and_list() {
    let rows = setup_rows();
    assert_eq!(rows.first(), Some(&SetupRow::Device));
    assert_eq!(rows.last(), Some(&SetupRow::Back));
    assert_eq!(rows.len(), BINDABLE_ACTIONS.len() + 3);

    let connected = vec!["Pad A".to_string()];
    let options = device_options(&GamepadDevicePref::Auto, &connected);
    assert_eq!(
        options,
        vec![
            GamepadDevicePref::Auto,
            GamepadDevicePref::Disabled,
            GamepadDevicePref::Named("Pad A".into())
        ]
    );
    // A saved controller that is not connected stays selectable.
    let gone = GamepadDevicePref::Named("Old Pad".into());
    assert!(device_options(&gone, &connected).contains(&gone));
    assert_eq!(
        step_device(&GamepadDevicePref::Auto, &connected, 1),
        GamepadDevicePref::Disabled
    );
    assert_eq!(
        step_device(&GamepadDevicePref::Auto, &connected, -1),
        GamepadDevicePref::Named("Pad A".into())
    );

    let controls = GamepadControls::default();
    let list = format_setup_list(0, None, &controls);
    assert!(list.starts_with("> Input Device:   < Auto >"), "{list}");
    assert!(list.contains("Note Left       D-Pad Left, X, LT"), "{list}");
    let capturing = format_setup_list(1, Some((Action::NoteLeft, 3.2)), &controls);
    assert!(capturing.contains("[PRESS A BUTTON... 4s]"), "{capturing}");
}

#[test]
fn options_menu_lists_controller_setup_under_controls() {
    use crate::core::preferences::registry::SettingCategory;
    use crate::ui::main_menu::{OptionsAction, build_options_items};
    let items = build_options_items(&crate::ui::AppScene::default(), None);
    let row = items
        .iter()
        .find(|i| i.action == OptionsAction::ControllerSetup)
        .expect("Controller Setup row");
    assert_eq!(row.category, SettingCategory::Controls);
    assert_eq!(
        crate::play::editor_bridge::parse_menu_screen("controller"),
        Some(crate::ui::main_menu::MainMenuSubScreen::ControllerSetup)
    );
}

#[test]
fn auto_prefers_real_controllers_over_keyboard_joystick_interfaces() {
    let mut world = World::new();
    let keyboard = world.spawn_empty().id();
    let pad = world.spawn_empty().id();
    let connected = vec![
        (keyboard, "NuPhy Kick75 IO System Control".to_string()),
        (pad, "Microsoft X-Box 360 pad".to_string()),
    ];
    assert!(looks_like_non_gamepad("NuPhy Kick75 IO System Control"));
    assert!(looks_like_non_gamepad("ASRock LED Controller"));
    assert!(!looks_like_non_gamepad("Microsoft X-Box 360 pad"));
    assert_eq!(
        choose_active_gamepad(&GamepadDevicePref::Auto, &connected, None, None),
        Some(pad)
    );
    // Only a keyboard interface connected: still usable.
    assert_eq!(
        choose_active_gamepad(&GamepadDevicePref::Auto, &connected[..1], None, None),
        Some(keyboard)
    );
    // Pressing a button on any device still switches to it.
    assert_eq!(
        choose_active_gamepad(
            &GamepadDevicePref::Auto,
            &connected,
            Some(pad),
            Some(keyboard)
        ),
        Some(keyboard)
    );
}
