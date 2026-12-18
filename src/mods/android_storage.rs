//! Android mod storage and import foundation.
//!
//! Android 11+ Scoped Storage blocks regular file managers from writing into
//! `Android/data/<package>/`. To keep modding straightforward on Android, the engine uses a
//! two-pronged strategy:
//!
//! 1. **App-internal staged mods** (`<files_dir>/mods/`): always readable and writable by the app
//!    with no extra storage permissions. A future Android host (Kotlin/JNI) can let the user pick
//!    a mod folder or archive via the Storage Access Framework (`ACTION_OPEN_DOCUMENT_TREE` /
//!    `ACTION_OPEN_DOCUMENT`) and stream `(relative_path, bytes)` entries straight into
//!    [`stage_mod_from_entries`].
//! 2. **User-accessible external roots**: `ModRegistry` also scans `$HEAVEN_ANDROID_MODS_DIR` and
//!    `<external_storage>/Documents/HeavenEngine/mods` when readable, skipping roots that return
//!    `PermissionDenied` without failing startup.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use heaven_app::resolve_android_mod_roots_with;
use serde::{Deserialize, Serialize};

use super::manifest::{ModError, ModManifest, load_manifest_for_dir, sanitize_mod_id};
use super::vfs::ModRegistry;

/// Hidden sidecar written inside a staged mod folder to record where it was imported from.
pub const SAF_SOURCE_METADATA_FILE: &str = ".heaven-source.json";

static STAGE_SEQ: AtomicU64 = AtomicU64::new(0);

/// Where an Android mod was loaded or imported from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum AndroidModOrigin {
    /// Stored directly in the app's internal `<files_dir>/mods/` directory.
    Internal,
    /// Imported from a user-accessible shared folder (e.g. `Documents/HeavenEngine/mods`).
    SharedDocuments { path: String },
    /// Imported via Android Storage Access Framework (`content://...` document tree or archive).
    SafTree { uri: String },
}

/// Provenance metadata persisted in [`SAF_SOURCE_METADATA_FILE`] inside a staged mod.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StagedModMetadata {
    pub mod_id: String,
    pub origin: AndroidModOrigin,
    pub imported_unix_ms: u64,
    pub file_count: usize,
}

/// Result of staging/importing a mod into app-internal storage.
#[derive(Debug, Clone)]
pub struct StagedMod {
    pub manifest: ModManifest,
    pub install_dir: PathBuf,
    pub metadata: StagedModMetadata,
}

/// Accessibility state of a candidate Android mod root directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModRootAccess {
    Readable,
    Missing,
    PermissionDenied,
    Unavailable,
}

/// Diagnostic entry for a candidate Android mod directory (useful for an in-app Mods screen).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AndroidModRootStatus {
    pub path: PathBuf,
    pub is_internal: bool,
    pub access: ModRootAccess,
}

/// Inspects the app-internal and external Android mod roots for a given `files_dir`.
pub fn inspect_android_mod_roots(files_dir: &Path) -> Vec<AndroidModRootStatus> {
    let (primary, extras) = resolve_android_mod_roots_with(files_dir, |k| std::env::var_os(k));
    let mut out = Vec::with_capacity(1 + extras.len());
    out.push(AndroidModRootStatus {
        access: probe_dir_access(&primary),
        path: primary,
        is_internal: true,
    });
    for extra in extras {
        out.push(AndroidModRootStatus {
            access: probe_dir_access(&extra),
            path: extra,
            is_internal: false,
        });
    }
    out
}

pub fn probe_dir_access(dir: &Path) -> ModRootAccess {
    match fs::read_dir(dir) {
        Ok(_) => ModRootAccess::Readable,
        Err(err) => match err.kind() {
            ErrorKind::NotFound => ModRootAccess::Missing,
            ErrorKind::PermissionDenied => ModRootAccess::PermissionDenied,
            _ => ModRootAccess::Unavailable,
        },
    }
}

/// Imports a mod from an iterator of `(relative_path, bytes)` entries into `internal_mods_dir`.
///
/// Designed for Android's Storage Access Framework (`DocumentFile` / `ContentResolver`) and future
/// archive (`.zip` / `.hemod`) importers where the source is a stream rather than a direct
/// filesystem path:
/// - Rejects path traversal (`..`, absolute paths, root prefixes).
/// - Validates the mod manifest (`mod.toml` / `mod.json` / `_polymod_meta.json`) before installing.
/// - Stages into a temporary directory and swaps into `internal_mods_dir/<mod_id>/` so a failed
///   import never leaves a half-written mod behind.
pub fn stage_mod_from_entries<I, P, B>(
    internal_mods_dir: &Path,
    fallback_folder_name: &str,
    entries: I,
    origin: AndroidModOrigin,
) -> Result<StagedMod, ModError>
where
    I: IntoIterator<Item = (P, B)>,
    P: AsRef<str>,
    B: AsRef<[u8]>,
{
    fs::create_dir_all(internal_mods_dir).map_err(|source| ModError::Io {
        path: internal_mods_dir.to_path_buf(),
        source,
    })?;

    let seq = STAGE_SEQ.fetch_add(1, Ordering::Relaxed);
    let safe_fallback = sanitize_mod_id(fallback_folder_name);
    let staging_name = format!(".staging-{safe_fallback}-{}-{seq}", std::process::id());
    let staging_dir = internal_mods_dir.join(staging_name);
    if staging_dir.exists() {
        let _ = fs::remove_dir_all(&staging_dir);
    }
    fs::create_dir_all(&staging_dir).map_err(|source| ModError::Io {
        path: staging_dir.clone(),
        source,
    })?;

    let write_result = write_entries_to_dir(&staging_dir, entries);
    let file_count = match write_result {
        Ok(count) => count,
        Err(err) => {
            let _ = fs::remove_dir_all(&staging_dir);
            return Err(err);
        }
    };

    let (manifest, _) = match load_manifest_for_dir(&staging_dir) {
        Ok(pair) => pair,
        Err(err) => {
            let _ = fs::remove_dir_all(&staging_dir);
            return Err(err);
        }
    };

    let install_folder = sanitize_mod_id(&manifest.id);
    if install_folder.is_empty() || install_folder.starts_with('.') {
        let _ = fs::remove_dir_all(&staging_dir);
        return Err(ModError::InvalidPath(manifest.id));
    }

    let imported_unix_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
    let metadata = StagedModMetadata {
        mod_id: manifest.id.clone(),
        origin,
        imported_unix_ms,
        file_count,
    };
    if let Ok(json) = serde_json::to_string_pretty(&metadata) {
        let meta_path = staging_dir.join(SAF_SOURCE_METADATA_FILE);
        if let Err(source) = fs::write(&meta_path, json) {
            let _ = fs::remove_dir_all(&staging_dir);
            return Err(ModError::Io {
                path: meta_path,
                source,
            });
        }
    }

    let install_dir = internal_mods_dir.join(&install_folder);
    if install_dir.exists()
        && let Err(source) = fs::remove_dir_all(&install_dir)
    {
        let _ = fs::remove_dir_all(&staging_dir);
        return Err(ModError::Io {
            path: install_dir,
            source,
        });
    }

    if let Err(source) = fs::rename(&staging_dir, &install_dir) {
        let _ = fs::remove_dir_all(&staging_dir);
        return Err(ModError::Io {
            path: install_dir,
            source,
        });
    }

    Ok(StagedMod {
        manifest,
        install_dir,
        metadata,
    })
}

fn write_entries_to_dir<I, P, B>(staging_dir: &Path, entries: I) -> Result<usize, ModError>
where
    I: IntoIterator<Item = (P, B)>,
    P: AsRef<str>,
    B: AsRef<[u8]>,
{
    let mut file_count = 0usize;
    for (raw_rel, bytes) in entries {
        let normalized = ModRegistry::normalize_rel_path(raw_rel.as_ref())?;
        let dest = staging_dir.join(&normalized);
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|source| ModError::Io {
                path: parent.to_path_buf(),
                source,
            })?;
        }
        fs::write(&dest, bytes.as_ref()).map_err(|source| ModError::Io { path: dest, source })?;
        file_count += 1;
    }
    Ok(file_count)
}

/// Copies an unpacked mod folder (e.g. from `Documents/HeavenEngine/mods`) into
/// `internal_mods_dir`, skipping symlinks and hidden dotfiles.
pub fn stage_mod_directory(
    src_dir: &Path,
    internal_mods_dir: &Path,
    origin: AndroidModOrigin,
) -> Result<StagedMod, ModError> {
    if !src_dir.is_dir() {
        return Err(ModError::NotFound(src_dir.display().to_string()));
    }
    let fallback_name = src_dir
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("imported-mod");

    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    collect_dir_entries(src_dir, src_dir, &mut entries)?;
    stage_mod_from_entries(internal_mods_dir, fallback_name, entries, origin)
}

fn collect_dir_entries(
    root: &Path,
    current: &Path,
    out: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), ModError> {
    let read_dir = fs::read_dir(current).map_err(|source| ModError::Io {
        path: current.to_path_buf(),
        source,
    })?;
    let mut children: Vec<PathBuf> = read_dir.filter_map(Result::ok).map(|e| e.path()).collect();
    children.sort();

    for path in children {
        let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if name.starts_with('.') {
            continue;
        }
        let meta = fs::symlink_metadata(&path).map_err(|source| ModError::Io {
            path: path.clone(),
            source,
        })?;
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            collect_dir_entries(root, &path, out)?;
        } else if meta.is_file() {
            let rel = path
                .strip_prefix(root)
                .map_err(|_| ModError::InvalidPath(path.display().to_string()))?
                .to_string_lossy()
                .replace('\\', "/");
            let data = fs::read(&path).map_err(|source| ModError::Io {
                path: path.clone(),
                source,
            })?;
            out.push((rel, data));
        }
    }
    Ok(())
}

/// Reads the provenance metadata written when a mod was staged into internal storage.
pub fn read_staged_mod_metadata(mod_dir: &Path) -> Option<StagedModMetadata> {
    let raw = fs::read_to_string(mod_dir.join(SAF_SOURCE_METADATA_FILE)).ok()?;
    serde_json::from_str(&raw).ok()
}

/// Removes a staged mod from `internal_mods_dir` by id. Returns `Ok(true)` if removed or
/// `Ok(false)` if no staged mod with that id existed.
pub fn uninstall_staged_mod(internal_mods_dir: &Path, mod_id: &str) -> Result<bool, ModError> {
    let safe_id = sanitize_mod_id(mod_id);
    if safe_id.is_empty() || safe_id.starts_with('.') {
        return Err(ModError::InvalidPath(mod_id.to_string()));
    }
    let target = internal_mods_dir.join(&safe_id);
    if !target.exists() {
        return Ok(false);
    }
    fs::remove_dir_all(&target).map_err(|source| ModError::Io {
        path: target,
        source,
    })?;
    Ok(true)
}
