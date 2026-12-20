//! Game files that could not be loaded.
//!
//! Every failed load lands in [`MissingAssets`]: Bevy's own loads through
//! [`UntypedAssetLoadFailedEvent`], and the files the engine reads by itself (charts, JSON,
//! XML) through [`report_missing`]. The error panel lists them in every scene, so a broken mod
//! does not stop the game. A failure that leaves the game unable to go on (no base `assets/`
//! folder, a song whose chart cannot be loaded) goes to the crash handler instead
//! ([`crate::crash_handler::fatal_missing_assets`]).

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use bevy::asset::io::AssetReaderError;
use bevy::asset::{AssetLoadError, UntypedAssetLoadFailedEvent};
use bevy::prelude::*;

use crate::utils::constants::MOD_ASSET_SOURCE_ID;

/// How many distinct files the panel keeps; older ones are dropped first.
const ENTRY_LIMIT: usize = 64;

/// Folders the base `assets/` directory must contain for the game to start.
pub const REQUIRED_BASE_DIRS: &[&str] = &["ui", "gameplay"];

/// Owner of a path that neither the base game nor any enabled mod has.
pub const UNRESOLVED_OWNER: &str = "*";
/// Owner of a file the player's own data holds (`save.json`), not the game or a mod.
pub const USER_DATA_OWNER: &str = "userdata";

/// One file that failed to load.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MissingAsset {
    /// Path as the game asked for it (`ui/freeplay/bg.png`, `mods://my-mod/images/x.png`).
    pub path: String,
    /// `base` for the game's own files, the id of the mod that holds it, or [`UNRESOLVED_OWNER`]
    /// for a path that no layer (base game or mod) has.
    pub owner: String,
    /// `not found`, or the loader's error for files that exist but are broken.
    pub reason: String,
    /// How many times it failed.
    pub count: u32,
    /// Order of the latest failure; increases with every report.
    pub seq: u64,
}

/// Every missing or broken file seen in this session.
#[derive(Resource, Debug, Default)]
pub struct MissingAssets {
    entries: Vec<MissingAsset>,
    seq: u64,
}

impl MissingAssets {
    pub fn entries(&self) -> &[MissingAsset] {
        &self.entries
    }

    /// Order of the latest report, 0 when nothing failed.
    pub fn latest_seq(&self) -> u64 {
        self.seq
    }

    /// Adds a failure, or counts it again when the same path already failed.
    pub fn record(&mut self, path: &str, reason: &str) {
        self.record_owned(path, &failure_owner(path, reason), reason);
    }

    /// [`Self::record`] with an explicit owner.
    pub fn record_owned(&mut self, path: &str, owner: &str, reason: &str) {
        self.seq += 1;
        let seq = self.seq;
        if let Some(entry) = self.entries.iter_mut().find(|e| e.path == path) {
            entry.count = entry.count.saturating_add(1);
            entry.reason = reason.to_string();
            entry.seq = seq;
            return;
        }
        if self.entries.len() >= ENTRY_LIMIT {
            self.entries.remove(0);
        }
        self.entries.push(MissingAsset {
            path: path.to_string(),
            owner: owner.to_string(),
            reason: reason.to_string(),
            count: 1,
            seq,
        });
    }
}

/// Failures reported from code without access to the ECS world; drained every frame.
static PENDING: Mutex<Vec<PendingReport>> = Mutex::new(Vec::new());

struct PendingReport {
    path: String,
    owner: String,
    reason: String,
}

fn push_pending(path: String, owner: String, reason: String) {
    if let Ok(mut pending) = PENDING.lock() {
        pending.push(PendingReport {
            path,
            owner,
            reason,
        });
    }
}

/// Reports a file the engine needed and could not read (`reason`: `not found`, a parse error).
/// Use it for required files only: optional lookups that fall back silently are not errors.
pub fn report_missing(path: impl Into<String>, reason: impl Into<String>) {
    let (path, reason) = (path.into(), reason.into());
    warn!("missing asset '{path}': {reason}");
    let owner = failure_owner(&path, &reason);
    push_pending(path, owner, reason);
}

/// Reports a game path (`images/foo.png`) that neither the base game nor any mod provides.
pub fn report_unresolved(rel_path: impl Into<String>, reason: impl Into<String>) {
    let (path, reason) = (rel_path.into(), reason.into());
    warn!("missing asset '{path}': {reason}");
    push_pending(path, UNRESOLVED_OWNER.to_string(), reason);
}

/// Reports a broken file of the player's own data (the save file).
pub fn report_user_file(disk_path: &Path, reason: impl Into<String>) {
    let (path, reason) = (disk_path.display().to_string(), reason.into());
    warn!("broken user file '{path}': {reason}");
    push_pending(path, USER_DATA_OWNER.to_string(), reason);
}

/// Path of a file on disk as the panel shows it: relative to the base `assets/` folder, or
/// `mods://<id>/...` for a file inside a mods folder.
pub fn display_path(disk_path: &Path) -> String {
    use std::sync::OnceLock;
    static ROOTS: OnceLock<(PathBuf, PathBuf)> = OnceLock::new();
    let (assets, mods) = ROOTS.get_or_init(|| {
        let canon = |p: PathBuf| p.canonicalize().unwrap_or(p);
        (
            canon(heaven_app::resolve_assets_dir()),
            canon(heaven_app::resolve_mods_dir()),
        )
    });
    display_path_in(disk_path, assets, mods)
}

/// [`display_path`] with explicit roots.
pub fn display_path_in(disk_path: &Path, assets_dir: &Path, mods_dir: &Path) -> String {
    let canon = disk_path
        .canonicalize()
        .unwrap_or_else(|_| disk_path.to_path_buf());
    for path in [disk_path, canon.as_path()] {
        if let Ok(rel) = path.strip_prefix(mods_dir) {
            return format!(
                "{MOD_ASSET_SOURCE_ID}://{}",
                rel.to_string_lossy().replace('\\', "/")
            );
        }
        if let Ok(rel) = path.strip_prefix(assets_dir) {
            return rel.to_string_lossy().replace('\\', "/");
        }
    }
    disk_path.to_string_lossy().replace('\\', "/")
}

/// [`report_missing`] for a file on disk.
pub fn report_missing_file(disk_path: &Path, reason: impl Into<String>) {
    report_missing(display_path(disk_path), reason);
}

/// Reason for a failed read: `not found`, or the I/O error.
pub fn io_reason(error: &std::io::Error) -> String {
    match error.kind() {
        std::io::ErrorKind::NotFound => "not found".to_string(),
        _ => error.to_string(),
    }
}

/// Reports a file that exists but could not be read or parsed. Loaders that are also used to
/// probe for optional files call this, so a file that is simply absent is not an error there.
pub fn report_if_broken(disk_path: &Path, reason: impl Into<String>) {
    if disk_path.is_file() {
        report_missing_file(disk_path, reason);
    }
}

fn drain_pending() -> Vec<PendingReport> {
    PENDING
        .lock()
        .map(|mut pending| std::mem::take(&mut *pending))
        .unwrap_or_default()
}

/// `base`, or the mod id of a `mods://<id>/...` (or `mods-ext-N://<id>/...`) path.
pub fn asset_owner(path: &str) -> String {
    if let Some((source, rest)) = path.split_once("://")
        && source.starts_with(MOD_ASSET_SOURCE_ID)
        && let Some(id) = rest.split('/').find(|part| !part.is_empty())
    {
        return id.to_string();
    }
    "base".to_string()
}

/// Owner shown for a failure: a base-game path that is simply absent was looked up in every
/// mod first (mods override the base game), so no layer has it.
fn failure_owner(path: &str, reason: &str) -> String {
    let owner = asset_owner(path);
    if owner == "base" && reason == "not found" {
        UNRESOLVED_OWNER.to_string()
    } else {
        owner
    }
}

/// Short reason for a Bevy load error: `not found`, or the error itself.
pub fn load_error_reason(error: &AssetLoadError) -> String {
    match error {
        AssetLoadError::AssetReaderError(AssetReaderError::NotFound(_)) => "not found".to_string(),
        other => other.to_string(),
    }
}

/// Folders of `REQUIRED_BASE_DIRS` missing from `assets_dir` (all of them when it does not exist).
pub fn missing_base_dirs(assets_dir: &Path) -> Vec<PathBuf> {
    REQUIRED_BASE_DIRS
        .iter()
        .map(|dir| assets_dir.join(dir))
        .filter(|dir| !dir.is_dir())
        .collect()
}

fn collect_missing_assets(
    mut failed: MessageReader<UntypedAssetLoadFailedEvent>,
    mut missing: ResMut<MissingAssets>,
) {
    for event in failed.read() {
        let path = event.path.to_string();
        // Assets added with `add_async` (processed textures) have no path; their loaders
        // report the file themselves.
        if path.is_empty() {
            continue;
        }
        missing.record(&path, &load_error_reason(&event.error));
    }
    for report in drain_pending() {
        missing.record_owned(&report.path, &report.owner, &report.reason);
    }
}

pub struct MissingAssetsPlugin;

impl Plugin for MissingAssetsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MissingAssets>()
            .add_systems(PreUpdate, collect_missing_assets);
    }
}

/// How many files the panel's banner names before "and N more".
const BANNER_ENTRY_LIMIT: usize = 3;

fn push_entry(out: &mut String, entry: &MissingAsset) {
    let owner = if entry.owner == "base" {
        "base game".to_string()
    } else if entry.owner == UNRESOLVED_OWNER {
        "not in the game or any mod".to_string()
    } else if entry.owner == USER_DATA_OWNER {
        "your data".to_string()
    } else {
        format!("mod '{}'", entry.owner)
    };
    out.push_str(&format!("{}  ({owner})\n{}", entry.path, entry.reason));
    if entry.count > 1 {
        out.push_str(&format!("  (x{})", entry.count));
    }
}

/// Short form for the error panel: the newest failures.
pub fn format_missing_banner(entries: &[MissingAsset]) -> String {
    if entries.is_empty() {
        return String::new();
    }
    let mut newest: Vec<&MissingAsset> = entries.iter().collect();
    newest.sort_by_key(|entry| std::cmp::Reverse(entry.seq));
    let mut out = if entries.len() == 1 {
        "1 missing or broken file:\n".to_string()
    } else {
        format!("{} missing or broken files. Latest:\n", entries.len())
    };
    for entry in newest.iter().take(BANNER_ENTRY_LIMIT) {
        push_entry(&mut out, entry);
        out.push('\n');
    }
    if entries.len() > BANNER_ENTRY_LIMIT {
        out.push_str(&format!(
            "...and {} more (Shift+S)\n",
            entries.len() - BANNER_ENTRY_LIMIT
        ));
    }
    out
}

/// Full list for the error panel's log, newest first.
pub fn format_missing_log(entries: &[MissingAsset]) -> String {
    let mut out = String::from("missing files");
    if entries.is_empty() {
        out.push_str("\nNo missing files.");
        return out;
    }
    out.push('\n');
    let mut newest: Vec<&MissingAsset> = entries.iter().collect();
    newest.sort_by_key(|entry| std::cmp::Reverse(entry.seq));
    for entry in newest {
        out.push('\n');
        push_entry(&mut out, entry);
        out.push('\n');
    }
    out
}
