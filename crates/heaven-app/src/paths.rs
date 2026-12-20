//! Platform-aware user data, config, cache and mod directory resolution.
//!
//! - **Debug builds**: keep user data inside `<project_root>/userdata/` for local development.
//! - **Release builds**: store user data outside the project root following platform conventions:
//!   - **Linux**: XDG Base Directory Specification (`$XDG_CONFIG_HOME`, `$XDG_DATA_HOME`,
//!     `$XDG_CACHE_HOME`, falling back to `$HOME/.config`, `$HOME/.local/share`, `$HOME/.cache`).
//!   - **Windows**: Microsoft Known Folders / AppData guidelines (`%APPDATA%\Heaven Engine` for
//!     roaming preferences and user data; `%LOCALAPPDATA%\Heaven Engine\cache` for machine-local
//!     caches).
//!   - **macOS**: `$HOME/Library/Application Support/Heaven Engine` and
//!     `$HOME/Library/Caches/Heaven Engine`.
//!   - **Android**: app-internal files/cache directories (`HEAVEN_ANDROID_FILES_DIR` /
//!     `ANDROID_FILES_DIR`, `HEAVEN_ANDROID_CACHE_DIR` / `ANDROID_CACHE_DIR`), plus external
//!     user-accessible mod directories outside `Android/data`.
//! - Setting `HEAVEN_USERDATA_DIR` overrides all user directories in both debug and release builds.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Environment variable that overrides all user directories (config, data, cache).
pub const USERDATA_DIR_ENV: &str = "HEAVEN_USERDATA_DIR";
/// Environment variable set by an Android host for `Context.getFilesDir()`.
pub const ANDROID_FILES_DIR_ENV: &str = "HEAVEN_ANDROID_FILES_DIR";
/// Environment variable set by an Android host for `Context.getCacheDir()`.
pub const ANDROID_CACHE_DIR_ENV: &str = "HEAVEN_ANDROID_CACHE_DIR";
/// Environment variable for a user-selected Android external mods directory (e.g. via SAF).
pub const ANDROID_MODS_DIR_ENV: &str = "HEAVEN_ANDROID_MODS_DIR";

const LINUX_APP_DIR: &str = "heaven-engine";
const WINDOWS_APP_DIR: &str = "Heaven Engine";
const MACOS_APP_DIR: &str = "Heaven Engine";
const ANDROID_PUBLIC_DOCS_SUBDIR: &str = "Documents/HeavenEngine/mods";
const ANDROID_DEFAULT_EXTERNAL_STORAGE: &str = "/storage/emulated/0";

/// Operating system family used for directory layout selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TargetOs {
    Linux,
    Windows,
    MacOs,
    Android,
    Other,
}

impl TargetOs {
    pub const fn current() -> Self {
        #[cfg(target_os = "android")]
        {
            Self::Android
        }
        #[cfg(target_os = "linux")]
        {
            Self::Linux
        }
        #[cfg(target_os = "windows")]
        {
            Self::Windows
        }
        #[cfg(target_os = "macos")]
        {
            Self::MacOs
        }
        #[cfg(not(any(
            target_os = "android",
            target_os = "linux",
            target_os = "windows",
            target_os = "macos"
        )))]
        {
            Self::Other
        }
    }
}

/// Build profile used to decide between project-local (`Debug`) and OS-standard (`Release`) paths.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuildProfile {
    Debug,
    Release,
}

impl BuildProfile {
    pub const fn current() -> Self {
        #[cfg(debug_assertions)]
        {
            Self::Debug
        }
        #[cfg(not(debug_assertions))]
        {
            Self::Release
        }
    }
}

/// Resolved directories for user-writable configuration, persistent data and caches.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UserPaths {
    /// Configuration files (`preferences.json`, `sound.json`).
    pub config_dir: PathBuf,
    /// Persistent user data (`save.json`, `screenshots/`, user mods in release builds).
    pub data_dir: PathBuf,
    /// Regenerable machine-local caches (`texture-cache/`, `shader-cache/`).
    pub cache_dir: PathBuf,
}

impl UserPaths {
    pub fn preferences_file(&self) -> PathBuf {
        self.config_dir.join("preferences.json")
    }

    pub fn sound_preferences_file(&self) -> PathBuf {
        self.config_dir.join("sound.json")
    }

    pub fn texture_cache_dir(&self) -> PathBuf {
        self.cache_dir.join("texture-cache")
    }

    /// Mod GLSL shaders converted to WGSL.
    pub fn shader_cache_dir(&self) -> PathBuf {
        self.cache_dir.join("shader-cache")
    }

    /// The player's scores (`save.json`).
    pub fn save_file(&self) -> PathBuf {
        self.data_dir.join("save.json")
    }

    /// Recorded plays (`replays/<song>/<time>-<difficulty>.hrp`).
    pub fn replays_dir(&self) -> PathBuf {
        self.data_dir.join("replays")
    }

    pub fn screenshots_dir(&self) -> PathBuf {
        self.data_dir.join("screenshots")
    }

    pub fn user_mods_dir(&self) -> PathBuf {
        self.data_dir.join("mods")
    }
}

fn non_empty_env(env: &impl Fn(&str) -> Option<OsString>, key: &str) -> Option<PathBuf> {
    let val = env(key)?;
    if val.is_empty() {
        return None;
    }
    Some(PathBuf::from(val))
}

/// Per the XDG Base Directory Specification, `XDG_*_HOME` must be ignored if it is empty or
/// relative (does not start with `/`).
fn xdg_dir(env: &impl Fn(&str) -> Option<OsString>, key: &str) -> Option<PathBuf> {
    let val = env(key)?;
    let s = val.to_str()?;
    if s.starts_with('/') {
        Some(PathBuf::from(val))
    } else {
        None
    }
}

fn fallback_userdata(project_root: &Path) -> UserPaths {
    let base = project_root.join("userdata");
    UserPaths {
        config_dir: base.clone(),
        data_dir: base.clone(),
        cache_dir: base,
    }
}

fn resolve_android_files_dir(
    project_root: &Path,
    env: &impl Fn(&str) -> Option<OsString>,
) -> PathBuf {
    non_empty_env(env, ANDROID_FILES_DIR_ENV)
        .or_else(|| non_empty_env(env, "ANDROID_FILES_DIR"))
        .or_else(|| non_empty_env(env, "HOME"))
        .unwrap_or_else(|| project_root.join("userdata"))
}

/// Resolves [`UserPaths`] for an explicit OS, build profile, project root and environment lookup.
///
/// Keeping OS/profile/env as parameters makes every platform layout unit-testable on any host.
pub fn resolve_user_paths_for(
    os: TargetOs,
    profile: BuildProfile,
    project_root: &Path,
    env: impl Fn(&str) -> Option<OsString>,
) -> UserPaths {
    if let Some(override_dir) = non_empty_env(&env, USERDATA_DIR_ENV) {
        return UserPaths {
            config_dir: override_dir.clone(),
            data_dir: override_dir.clone(),
            cache_dir: override_dir,
        };
    }

    // Android always uses app-specific storage regardless of debug/release because the APK
    // install directory is read-only.
    if os == TargetOs::Android {
        let files_dir = resolve_android_files_dir(project_root, &env);
        let cache_dir = non_empty_env(&env, ANDROID_CACHE_DIR_ENV)
            .or_else(|| non_empty_env(&env, "ANDROID_CACHE_DIR"))
            .unwrap_or_else(|| files_dir.join("cache"));
        return UserPaths {
            config_dir: files_dir.join("config"),
            data_dir: files_dir.join("data"),
            cache_dir,
        };
    }

    if profile == BuildProfile::Debug {
        return fallback_userdata(project_root);
    }

    match os {
        TargetOs::Linux => {
            let home = non_empty_env(&env, "HOME");
            let config_base = xdg_dir(&env, "XDG_CONFIG_HOME")
                .or_else(|| home.as_ref().map(|h| h.join(".config")));
            let data_base = xdg_dir(&env, "XDG_DATA_HOME")
                .or_else(|| home.as_ref().map(|h| h.join(".local").join("share")));
            let cache_base =
                xdg_dir(&env, "XDG_CACHE_HOME").or_else(|| home.as_ref().map(|h| h.join(".cache")));

            match (config_base, data_base, cache_base) {
                (Some(cfg), Some(data), Some(cache)) => UserPaths {
                    config_dir: cfg.join(LINUX_APP_DIR),
                    data_dir: data.join(LINUX_APP_DIR),
                    cache_dir: cache.join(LINUX_APP_DIR),
                },
                _ => fallback_userdata(project_root),
            }
        }
        TargetOs::Windows => {
            let user_profile = non_empty_env(&env, "USERPROFILE");
            let roaming = non_empty_env(&env, "APPDATA").or_else(|| {
                user_profile
                    .as_ref()
                    .map(|p| p.join("AppData").join("Roaming"))
            });
            let local = non_empty_env(&env, "LOCALAPPDATA").or_else(|| {
                user_profile
                    .as_ref()
                    .map(|p| p.join("AppData").join("Local"))
            });

            match roaming {
                Some(roam_base) => {
                    let app_roaming = roam_base.join(WINDOWS_APP_DIR);
                    let cache_dir = local
                        .map(|l| l.join(WINDOWS_APP_DIR).join("cache"))
                        .unwrap_or_else(|| app_roaming.join("cache"));
                    UserPaths {
                        config_dir: app_roaming.clone(),
                        data_dir: app_roaming,
                        cache_dir,
                    }
                }
                None => fallback_userdata(project_root),
            }
        }
        TargetOs::MacOs => match non_empty_env(&env, "HOME") {
            Some(home) => {
                let app_support = home
                    .join("Library")
                    .join("Application Support")
                    .join(MACOS_APP_DIR);
                let cache_dir = home.join("Library").join("Caches").join(MACOS_APP_DIR);
                UserPaths {
                    config_dir: app_support.clone(),
                    data_dir: app_support,
                    cache_dir,
                }
            }
            None => fallback_userdata(project_root),
        },
        TargetOs::Android => unreachable!("handled above"),
        TargetOs::Other => fallback_userdata(project_root),
    }
}

/// Resolves the primary (app-internal) and extra (user-accessible) mod directories for Android.
///
/// Modern Android (11+ Scoped Storage) blocks regular file managers from accessing
/// `Android/data/<package>`, so the engine keeps:
/// 1. **Primary** (`<files_dir>/mods`): app-internal storage, always readable and writable without
///    special permissions; SAF-imported / staged mods are unpacked here.
/// 2. **Extras**: user-accessible locations outside `Android/data`:
///    - `$HEAVEN_ANDROID_MODS_DIR` if provided by the host / SAF bridge,
///    - `<external_storage>/Documents/HeavenEngine/mods` (defaults to
///      `/storage/emulated/0/Documents/HeavenEngine/mods`).
pub fn resolve_android_mod_roots_with(
    files_dir: &Path,
    env: impl Fn(&str) -> Option<OsString>,
) -> (PathBuf, Vec<PathBuf>) {
    let primary = files_dir.join("mods");
    let mut extras = Vec::new();

    if let Some(custom) = non_empty_env(&env, ANDROID_MODS_DIR_ENV)
        && custom != primary
    {
        extras.push(custom);
    }

    let external_storage = non_empty_env(&env, "EXTERNAL_STORAGE")
        .unwrap_or_else(|| PathBuf::from(ANDROID_DEFAULT_EXTERNAL_STORAGE));
    let public_docs = external_storage.join(ANDROID_PUBLIC_DOCS_SUBDIR);
    if public_docs != primary && !extras.contains(&public_docs) {
        extras.push(public_docs);
    }

    (primary, extras)
}

/// Resolves the project root folder (the parent of `assets/`, or the current directory).
pub fn resolve_project_root() -> PathBuf {
    let assets_dir = crate::resolve_assets_dir();
    assets_dir
        .parent()
        .map(PathBuf::from)
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Resolves [`UserPaths`] for the running OS and build profile.
pub fn resolve_user_paths() -> UserPaths {
    let project_root = resolve_project_root();
    resolve_user_paths_for(
        TargetOs::current(),
        BuildProfile::current(),
        &project_root,
        |k| std::env::var_os(k),
    )
}

/// Resolves any additional mod root directories beyond the primary [`crate::resolve_mods_dir`].
///
/// - If `HEAVEN_MODS_DIR` is explicitly set, returns empty so callers keep full control.
/// - On Android, returns user-accessible directories outside `Android/data` (see
///   [`resolve_android_mod_roots_with`]).
/// - On Desktop Release builds, includes the OS-standard user data `mods/` folder if it differs
///   from the primary `mods/` directory.
pub fn resolve_extra_mods_dirs() -> Vec<PathBuf> {
    if std::env::var_os("HEAVEN_MODS_DIR").is_some() {
        return Vec::new();
    }

    let primary = crate::resolve_mods_dir();
    match (TargetOs::current(), BuildProfile::current()) {
        (TargetOs::Android, _) => {
            let project_root = resolve_project_root();
            let files_dir = resolve_android_files_dir(&project_root, &|k| std::env::var_os(k));
            let (_, extras) = resolve_android_mod_roots_with(&files_dir, |k| std::env::var_os(k));
            extras.into_iter().filter(|p| p != &primary).collect()
        }
        (_, BuildProfile::Release) => {
            let user_mods = resolve_user_paths().user_mods_dir();
            if user_mods != primary {
                vec![user_mods]
            } else {
                Vec::new()
            }
        }
        (_, BuildProfile::Debug) => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn map_env<'a>(pairs: &[(&'a str, &'a str)]) -> impl Fn(&str) -> Option<OsString> + 'a {
        let map: HashMap<&str, OsString> = pairs
            .iter()
            .map(|(k, v)| (*k, OsString::from(*v)))
            .collect();
        move |key| map.get(key).cloned()
    }

    #[test]
    fn debug_builds_use_project_local_userdata() {
        let root = Path::new("/repo/oxengine");
        let paths = resolve_user_paths_for(
            TargetOs::Linux,
            BuildProfile::Debug,
            root,
            map_env(&[("HOME", "/home/alex")]),
        );
        assert_eq!(
            paths.preferences_file(),
            root.join("userdata/preferences.json")
        );
        assert_eq!(
            paths.sound_preferences_file(),
            root.join("userdata/sound.json")
        );
        assert_eq!(
            paths.texture_cache_dir(),
            root.join("userdata/texture-cache")
        );
        assert_eq!(paths.shader_cache_dir(), root.join("userdata/shader-cache"));
        assert_eq!(paths.screenshots_dir(), root.join("userdata/screenshots"));
    }

    #[test]
    fn release_linux_follows_xdg_defaults_and_overrides() {
        let root = Path::new("/opt/heaven");
        // Default XDG fallbacks under $HOME
        let paths = resolve_user_paths_for(
            TargetOs::Linux,
            BuildProfile::Release,
            root,
            map_env(&[("HOME", "/home/alex")]),
        );
        assert_eq!(
            paths.preferences_file(),
            PathBuf::from("/home/alex/.config/heaven-engine/preferences.json")
        );
        assert_eq!(
            paths.sound_preferences_file(),
            PathBuf::from("/home/alex/.config/heaven-engine/sound.json")
        );
        assert_eq!(
            paths.screenshots_dir(),
            PathBuf::from("/home/alex/.local/share/heaven-engine/screenshots")
        );
        assert_eq!(
            paths.texture_cache_dir(),
            PathBuf::from("/home/alex/.cache/heaven-engine/texture-cache")
        );

        // Explicit absolute XDG_*_HOME variables
        let custom = resolve_user_paths_for(
            TargetOs::Linux,
            BuildProfile::Release,
            root,
            map_env(&[
                ("HOME", "/home/alex"),
                ("XDG_CONFIG_HOME", "/etc/xdg-custom"),
                ("XDG_DATA_HOME", "/var/data-custom"),
                ("XDG_CACHE_HOME", "/tmp/cache-custom"),
            ]),
        );
        assert_eq!(
            custom.preferences_file(),
            PathBuf::from("/etc/xdg-custom/heaven-engine/preferences.json")
        );
        assert_eq!(
            custom.screenshots_dir(),
            PathBuf::from("/var/data-custom/heaven-engine/screenshots")
        );
        assert_eq!(
            custom.texture_cache_dir(),
            PathBuf::from("/tmp/cache-custom/heaven-engine/texture-cache")
        );

        // Per XDG spec, relative XDG_*_HOME values must be ignored.
        let ignored_rel = resolve_user_paths_for(
            TargetOs::Linux,
            BuildProfile::Release,
            root,
            map_env(&[
                ("HOME", "/home/alex"),
                ("XDG_CONFIG_HOME", "relative/config"),
                ("XDG_DATA_HOME", "./relative/data"),
                ("XDG_CACHE_HOME", "relative/cache"),
            ]),
        );
        assert_eq!(
            ignored_rel.config_dir,
            PathBuf::from("/home/alex/.config/heaven-engine")
        );
        assert_eq!(
            ignored_rel.data_dir,
            PathBuf::from("/home/alex/.local/share/heaven-engine")
        );
        assert_eq!(
            ignored_rel.cache_dir,
            PathBuf::from("/home/alex/.cache/heaven-engine")
        );
    }

    #[test]
    fn release_windows_follows_microsoft_appdata_guidelines() {
        let root = Path::new("C:\\Games\\Heaven");
        let paths = resolve_user_paths_for(
            TargetOs::Windows,
            BuildProfile::Release,
            root,
            map_env(&[
                ("APPDATA", "C:\\Users\\Alex\\AppData\\Roaming"),
                ("LOCALAPPDATA", "C:\\Users\\Alex\\AppData\\Local"),
            ]),
        );
        assert_eq!(
            paths.config_dir,
            PathBuf::from("C:\\Users\\Alex\\AppData\\Roaming").join("Heaven Engine")
        );
        assert_eq!(
            paths.data_dir,
            PathBuf::from("C:\\Users\\Alex\\AppData\\Roaming").join("Heaven Engine")
        );
        assert_eq!(
            paths.cache_dir,
            PathBuf::from("C:\\Users\\Alex\\AppData\\Local")
                .join("Heaven Engine")
                .join("cache")
        );

        // Fallback to USERPROFILE when APPDATA/LOCALAPPDATA are missing.
        let fallback = resolve_user_paths_for(
            TargetOs::Windows,
            BuildProfile::Release,
            root,
            map_env(&[("USERPROFILE", "C:\\Users\\Alex")]),
        );
        assert_eq!(
            fallback.config_dir,
            PathBuf::from("C:\\Users\\Alex")
                .join("AppData")
                .join("Roaming")
                .join("Heaven Engine")
        );
        assert_eq!(
            fallback.cache_dir,
            PathBuf::from("C:\\Users\\Alex")
                .join("AppData")
                .join("Local")
                .join("Heaven Engine")
                .join("cache")
        );
    }

    #[test]
    fn android_uses_internal_app_storage_and_external_documents_mods() {
        let root = Path::new("/apk");
        let paths = resolve_user_paths_for(
            TargetOs::Android,
            BuildProfile::Debug,
            root,
            map_env(&[
                (
                    ANDROID_FILES_DIR_ENV,
                    "/data/user/0/dev.heaven.engine/files",
                ),
                (
                    ANDROID_CACHE_DIR_ENV,
                    "/data/user/0/dev.heaven.engine/cache",
                ),
            ]),
        );
        assert_eq!(
            paths.preferences_file(),
            PathBuf::from("/data/user/0/dev.heaven.engine/files/config/preferences.json")
        );
        assert_eq!(
            paths.texture_cache_dir(),
            PathBuf::from("/data/user/0/dev.heaven.engine/cache/texture-cache")
        );

        let (primary, extras) = resolve_android_mod_roots_with(
            Path::new("/data/user/0/dev.heaven.engine/files"),
            map_env(&[(ANDROID_MODS_DIR_ENV, "/storage/emulated/0/MyMods")]),
        );
        assert_eq!(
            primary,
            PathBuf::from("/data/user/0/dev.heaven.engine/files/mods")
        );
        assert_eq!(
            extras,
            vec![
                PathBuf::from("/storage/emulated/0/MyMods"),
                PathBuf::from("/storage/emulated/0/Documents/HeavenEngine/mods"),
            ]
        );
    }

    #[test]
    fn userdata_env_override_takes_precedence() {
        let root = Path::new("/repo");
        let paths = resolve_user_paths_for(
            TargetOs::Linux,
            BuildProfile::Release,
            root,
            map_env(&[
                ("HOME", "/home/alex"),
                (USERDATA_DIR_ENV, "/portable/heaven-data"),
            ]),
        );
        assert_eq!(
            paths.preferences_file(),
            PathBuf::from("/portable/heaven-data/preferences.json")
        );
        assert_eq!(
            paths.texture_cache_dir(),
            PathBuf::from("/portable/heaven-data/texture-cache")
        );
    }
}
