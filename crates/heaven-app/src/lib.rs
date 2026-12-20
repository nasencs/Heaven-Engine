use std::path::PathBuf;

use bevy::asset::io::AssetSourceBuilder;
use bevy::asset::{AssetApp, AssetPlugin};
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::settings::{Backends, MemoryHints, WgpuSettings};
use bevy::window::{MonitorSelection, PresentMode, WindowPosition};
use bevy::winit::WinitSettings;

mod fps_counter;
mod paths;
mod process_memory;
mod text2d_shadow_fix;
use fps_counter::FpsCounterPlugin;
pub use fps_counter::{
    DebugDisplayBottom, DebugDisplayConfig, DebugDisplayMetrics, DebugDisplayMode,
};
pub use paths::{
    ANDROID_CACHE_DIR_ENV, ANDROID_FILES_DIR_ENV, ANDROID_MODS_DIR_ENV, BuildProfile, TargetOs,
    USERDATA_DIR_ENV, UserPaths, resolve_android_mod_roots_with, resolve_extra_mods_dirs,
    resolve_project_root, resolve_user_paths, resolve_user_paths_for,
};
pub use process_memory::{ProcessMemory, device_mapped_bytes, process_memory};
use text2d_shadow_fix::Text2dShadowOrderPlugin;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RenderBackend {
    #[default]
    Auto,
    Vulkan,
    Dx12,
    Gl,
    Metal,
}

#[derive(Debug, Clone)]
pub struct WindowConfig {
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub vsync: bool,
    pub present_mode: Option<PresentMode>,
    pub fullscreen: bool,
    pub render_backend: RenderBackend,
    pub assets_dir: Option<PathBuf>,
    pub mods_dir: Option<PathBuf>,
    pub extra_mods_dirs: Option<Vec<PathBuf>>,
}

impl Default for WindowConfig {
    fn default() -> Self {
        Self {
            title: "Heaven Engine".to_string(),
            width: 1280,
            height: 720,
            vsync: false,
            present_mode: None,
            fullscreen: false,
            render_backend: RenderBackend::Auto,
            assets_dir: None,
            mods_dir: None,
            extra_mods_dirs: None,
        }
    }
}

fn resolve_project_subdir(env_var: &str, subdir: &str, require_existing_dir: bool) -> PathBuf {
    if let Some(env_dir) = std::env::var_os(env_var) {
        let path = PathBuf::from(env_dir);
        if path.is_dir() || !require_existing_dir {
            return path.canonicalize().unwrap_or(path);
        }
    }

    let mut candidates = Vec::new();
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join(subdir));
        if let Some(p) = cwd.parent() {
            candidates.push(p.join(subdir));
            if let Some(gp) = p.parent() {
                candidates.push(gp.join(subdir));
            }
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        let mut dir = exe.parent();
        for _ in 0..4 {
            if let Some(d) = dir {
                candidates.push(d.join(subdir));
                dir = d.parent();
            }
        }
    }

    for candidate in candidates {
        if candidate.is_dir() {
            return candidate.canonicalize().unwrap_or(candidate);
        }
    }

    PathBuf::from(subdir)
}

pub fn resolve_assets_dir() -> PathBuf {
    resolve_project_subdir("HEAVEN_ASSETS_DIR", "assets", true)
}

pub fn resolve_mods_dir() -> PathBuf {
    if let Some(env_dir) = std::env::var_os("HEAVEN_MODS_DIR") {
        return PathBuf::from(env_dir);
    }
    if TargetOs::current() == TargetOs::Android {
        let project_root = resolve_project_root();
        let files_dir = std::env::var_os(ANDROID_FILES_DIR_ENV)
            .or_else(|| std::env::var_os("ANDROID_FILES_DIR"))
            .or_else(|| std::env::var_os("HOME"))
            .map(PathBuf::from)
            .unwrap_or_else(|| project_root.join("userdata"));
        return files_dir.join("mods");
    }
    if std::env::var_os("HEAVEN_ASSETS_DIR").is_some() {
        let assets = resolve_assets_dir();
        if let Some(parent) = assets.parent() {
            let sibling = parent.join("mods");
            if sibling.is_dir() {
                return sibling;
            }
        }
    }
    resolve_project_subdir("HEAVEN_MODS_DIR", "mods", false)
}

/// Environment override for the wgpu allocator strategy: `performance` or `memory`.
pub const WGPU_MEMORY_HINTS_ENV: &str = "HEAVEN_WGPU_MEMORY_HINTS";

/// Default wgpu allocator strategy. See [`parse_memory_hints`].
const DEFAULT_MEMORY_HINTS: MemoryHints = MemoryHints::Performance;

/// Parses an [`WGPU_MEMORY_HINTS_ENV`] value.
///
/// `MemoryHints` sizes wgpu's Vulkan/DX12 memory blocks: `Performance` allocates device blocks of
/// 128–256 MiB and host-visible (CPU-mapped) blocks of 64–128 MiB, `MemoryUsage` 8–64 MiB and
/// 4–32 MiB. Host-visible blocks are mapped into the process and count towards its resident set
/// (on NVIDIA/Linux as `/dev/nvidiactl` mappings).
pub fn parse_memory_hints(value: &str) -> Option<MemoryHints> {
    match value.trim().to_ascii_lowercase().as_str() {
        "performance" => Some(MemoryHints::Performance),
        "memory" | "memory-usage" | "memoryusage" => Some(MemoryHints::MemoryUsage),
        _ => None,
    }
}

/// Resolves the wgpu memory hints and a log line describing the choice. The message is logged
/// from a startup system because `build_app` runs before Bevy's log plugin is installed.
fn wgpu_memory_hints_from_env() -> (MemoryHints, Option<String>) {
    let Ok(raw) = std::env::var(WGPU_MEMORY_HINTS_ENV) else {
        return (DEFAULT_MEMORY_HINTS, None);
    };
    match parse_memory_hints(&raw) {
        Some(hints) => {
            let msg =
                format!("[heaven-app] wgpu memory hints from {WGPU_MEMORY_HINTS_ENV}: {hints:?}");
            (hints, Some(msg))
        }
        None => {
            let msg = format!(
                "[heaven-app] ignoring {WGPU_MEMORY_HINTS_ENV}={raw:?}; expected `performance` or `memory`"
            );
            (DEFAULT_MEMORY_HINTS, Some(msg))
        }
    }
}

pub fn build_app(config: WindowConfig) -> App {
    let mut app = App::new();
    let present_mode = config.present_mode.unwrap_or(if config.vsync {
        PresentMode::AutoVsync
    } else {
        PresentMode::AutoNoVsync
    });
    let window_mode = if config.fullscreen {
        bevy::window::WindowMode::BorderlessFullscreen(MonitorSelection::Primary)
    } else {
        bevy::window::WindowMode::Windowed
    };
    let assets_path = config
        .assets_dir
        .unwrap_or_else(resolve_assets_dir)
        .to_string_lossy()
        .into_owned();
    let mods_dir = config.mods_dir.unwrap_or_else(resolve_mods_dir);
    let _ = std::fs::create_dir_all(&mods_dir);
    let mods_path = mods_dir.to_string_lossy().into_owned();
    let extra_mods_dirs = config
        .extra_mods_dirs
        .unwrap_or_else(resolve_extra_mods_dirs);

    let (memory_hints, memory_hints_msg) = wgpu_memory_hints_from_env();
    let mut wgpu_settings = WgpuSettings {
        memory_hints,
        ..WgpuSettings::default()
    };
    match config.render_backend {
        RenderBackend::Auto => {}
        RenderBackend::Vulkan => wgpu_settings.backends = Some(Backends::VULKAN),
        RenderBackend::Dx12 => wgpu_settings.backends = Some(Backends::DX12),
        RenderBackend::Gl => wgpu_settings.backends = Some(Backends::GL),
        RenderBackend::Metal => wgpu_settings.backends = Some(Backends::METAL),
    }

    app.register_asset_source(
        "mods",
        AssetSourceBuilder::platform_default(&mods_path, None),
    );
    for (idx, extra_dir) in extra_mods_dirs.iter().enumerate() {
        let source_id = format!("mods-ext-{idx}");
        let extra_path = extra_dir.to_string_lossy().into_owned();
        app.register_asset_source(
            source_id,
            AssetSourceBuilder::platform_default(&extra_path, None),
        );
    }
    app.add_plugins(
        DefaultPlugins
            .set(AssetPlugin {
                file_path: assets_path,
                ..default()
            })
            .set(RenderPlugin {
                render_creation: wgpu_settings.into(),
                ..default()
            })
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: config.title,
                    resolution: (config.width, config.height).into(),
                    position: WindowPosition::Centered(MonitorSelection::Primary),
                    mode: window_mode,
                    present_mode,
                    ..default()
                }),
                ..default()
            }),
        // GilrsPlugin (gamepads) stays enabled: controller support (`core::input::gamepad`)
        // depends on it, and it only drains pending device events each frame.
    )
    .add_plugins((FpsCounterPlugin, Text2dShadowOrderPlugin))
    .add_systems(Startup, spawn_main_camera);

    if let Some(msg) = memory_hints_msg {
        app.add_systems(Startup, move || info!("{msg}"));
    }

    if !config.vsync {
        // Keep the event loop running continuously even when unfocused so FPS stays uncapped.
        app.insert_resource(WinitSettings::continuous());
    }

    app
}

pub fn run_window(config: WindowConfig, configure: impl FnOnce(&mut App)) {
    let mut app = build_app(config);
    configure(&mut app);
    app.run();
}

fn spawn_main_camera(mut commands: Commands) {
    commands.spawn((Camera2d, Msaa::Off, IsDefaultUiCamera));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_memory_hint_values() {
        assert!(matches!(
            parse_memory_hints("performance"),
            Some(MemoryHints::Performance)
        ));
        assert!(matches!(
            parse_memory_hints(" Memory "),
            Some(MemoryHints::MemoryUsage)
        ));
        assert!(matches!(
            parse_memory_hints("memory-usage"),
            Some(MemoryHints::MemoryUsage)
        ));
        assert!(parse_memory_hints("fast").is_none());
    }
}
