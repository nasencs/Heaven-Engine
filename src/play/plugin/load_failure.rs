//! A song that cannot be loaded stops the game through the crash handler.
//!
//! Without its chart the play scene has nothing to run and no way back to the menus, so it
//! would sit on the loading message forever. The capture runner (`--capture-*`) keeps its own
//! report and exit code, and the editor bridge keeps the scene open while the chart is edited.

use bevy::prelude::*;

use crate::core::missing_assets::MissingAssets;
use crate::crash_handler::{MissingFileLine, fatal_missing_files};

use super::super::editor_bridge::EditorBridgeResource;
use super::super::scene::PlayState;
use super::capture::ParityCaptureState;

/// Files listed in the report: everything that failed this session, newest first.
pub(crate) fn missing_file_lines(missing: &MissingAssets) -> Vec<MissingFileLine> {
    let mut entries: Vec<_> = missing.entries().iter().collect();
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.seq));
    entries
        .into_iter()
        .map(|entry| MissingFileLine {
            path: entry.path.clone(),
            owner: entry.owner.clone(),
            reason: entry.reason.clone(),
        })
        .collect()
}

pub(super) fn escalate_song_load_failure(
    state: Res<PlayState>,
    missing: Option<Res<MissingAssets>>,
    capture: Option<Res<ParityCaptureState>>,
    bridge: Option<Res<EditorBridgeResource>>,
) {
    if !state.critical_failure || capture.is_some() || bridge.is_some() {
        return;
    }
    let what = format!("The song could not be loaded.\n{}", state.status_message);
    let files = missing
        .as_deref()
        .map(missing_file_lines)
        .unwrap_or_default();
    fatal_missing_files(&what, &files);
}
