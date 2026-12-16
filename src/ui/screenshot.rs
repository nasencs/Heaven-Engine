//! Window screenshot key (`SCREENSHOT`, F3 by default), active in every scene: menus, pause,
//! loading and gameplay, like V-Slice's screenshot plugin. Files go to `userdata/screenshots/`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use bevy::prelude::*;
use bevy::render::view::window::screenshot::{Screenshot, save_to_disk};
use heaven_app::resolve_assets_dir;

use crate::input::{Action, Controls};

const SCREENSHOTS_REL_DIR: &str = "userdata/screenshots";

static SEQ: AtomicU32 = AtomicU32::new(0);

pub struct ScreenshotKeyPlugin;

impl Plugin for ScreenshotKeyPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, take_screenshot_on_key);
    }
}

/// `screenshot-<unix ms>-<seq>.png`: sortable by time and unique within a run.
pub(crate) fn screenshot_file_name(unix_ms: u128, seq: u32) -> String {
    format!("screenshot-{unix_ms}-{seq:03}.png")
}

fn screenshots_dir() -> PathBuf {
    let assets_dir = resolve_assets_dir();
    let root = assets_dir
        .parent()
        .map(Path::to_path_buf)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."));
    root.join(SCREENSHOTS_REL_DIR)
}

fn take_screenshot_on_key(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    controls: Option<Res<Controls>>,
) {
    let Some(controls) = controls else { return };
    if !controls.just_pressed(&keys, Action::WindowScreenshot) {
        return;
    }
    let dir = screenshots_dir();
    if let Err(err) = std::fs::create_dir_all(&dir) {
        warn!("[Screenshot] cannot create {}: {err}", dir.display());
        return;
    }
    let unix_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let path = dir.join(screenshot_file_name(
        unix_ms,
        SEQ.fetch_add(1, Ordering::Relaxed),
    ));
    info!("[Screenshot] saving {}", path.display());
    commands
        .spawn(Screenshot::primary_window())
        .observe(save_to_disk(path));
}
