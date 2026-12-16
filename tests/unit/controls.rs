use bevy::prelude::{ButtonInput, KeyCode, Resource};
use std::collections::HashMap;

use crate::core::input::controls::*;

#[test]
fn set_note_keys_overrides_lanes_and_avoids_reset_pause_conflicts() {
    let mut controls = Controls::default();
    controls.set_note_keys([KeyCode::KeyA, KeyCode::KeyR, KeyCode::KeyP, KeyCode::KeyL]);

    assert_eq!(controls.scheme, KeyboardScheme::Custom);
    assert_eq!(controls.keys_for(Action::NoteLeft), &[KeyCode::KeyA]);
    assert_eq!(controls.keys_for(Action::NoteDown), &[KeyCode::KeyR]);
    assert_eq!(controls.keys_for(Action::NoteUp), &[KeyCode::KeyP]);
    assert_eq!(controls.keys_for(Action::NoteRight), &[KeyCode::KeyL]);
    assert!(!controls.keys_for(Action::Reset).contains(&KeyCode::KeyR));
    assert!(!controls.keys_for(Action::Pause).contains(&KeyCode::KeyP));
    assert!(controls.keys_for(Action::Pause).contains(&KeyCode::Escape));
}
