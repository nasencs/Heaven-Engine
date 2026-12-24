//! The game. The executable (`main.rs`) starts it with [`run_desktop`].

// Bevy systems take their dependencies as parameters and filter with nested `Query`
// generics, so these two lints fire on idiomatic ECS code (Bevy's own guidance is to
// allow them). Every other Clippy lint stays at `-D warnings`.
#![allow(clippy::type_complexity, clippy::too_many_arguments)]

mod build_info;
mod cli;
mod core;
mod crash_handler;
mod mods;
mod play;
mod ui;
mod utils;

#[cfg(test)]
#[path = "../tests/unit/mod.rs"]
mod unit_tests;

// Tests of specific local mods, run with `cargo test-local`. The folder is not versioned, so it
// is included by macro: rustfmt fails on a `mod` declaration whose file is missing.
#[cfg(all(test, feature = "local-tests"))]
mod local_tests {
    include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/local/mod.rs"));
}

pub use crate::core::audio;
pub use crate::core::input;
pub use crate::core::render;
pub use crate::core::render::animations;
pub use crate::mods::scripting;

use cli::LaunchFlags;
use core::frame_limiter::FrameLimiterPlugin;
use core::preferences::{UserPreferences, VSyncMode};
use core::render::animations::AnimationsPlugin;
use heaven_app::{WindowConfig, run_window};
use play::PlayPlugin;
use ui::{
    ActiveScene, AppScene, LoadingScreenPlugin, MainMenuPlugin, MenuGameplayOptions,
    MenuSharedPlugin, QuickPanelPlugin, SoundTrayPlugin, TitlePlugin,
};
use utils::alphabet::AlphabetPlugin;
use utils::mem_report::MemReportPlugin;
use utils::pipeline_report::{PipelineReportPlugin, PipelineWarmupPlugin};

/// Desktop start: process setup, the command line and its one-shot commands, then the game.
/// Call it first in `main`, before anything that could start a thread.
pub fn run_desktop() {
    // Must run first, while the process is still single-threaded (see the SAFETY note).
    #[cfg(target_os = "linux")]
    configure_vulkan_driver_filter();
    ui::menu_shared::configure_process_allocator();
    crash_handler::install();

    let flags = LaunchFlags::from_env_args();
    if flags.show_help {
        LaunchFlags::print_help();
        return;
    }
    if let Some(target_path) = flags.dump_lua_defs {
        let defs = crate::mods::scripting::backend::api::docs::generate_lua_definitions();
        match target_path {
            Some(path) => {
                if let Some(parent) = path.parent()
                    && !parent.as_os_str().is_empty()
                    && let Err(err) = std::fs::create_dir_all(parent)
                {
                    eprintln!("failed to create directory {}: {err}", parent.display());
                    std::process::exit(1);
                }
                if let Err(err) = std::fs::write(&path, defs) {
                    eprintln!("failed to write {}: {err}", path.display());
                    std::process::exit(1);
                }
            }
            None => print!("{defs}"),
        }
        return;
    }
    if flags.test_crash {
        crash_handler::trigger_test_crash();
    }
    start_game(flags);
}

/// Opens the game with `flags`, on any platform.
fn start_game(mut flags: LaunchFlags) {
    check_base_assets();
    if let Some(path) = flags.replay_path.clone() {
        match play::replay::load_replay_file(&path) {
            Ok(replay) => {
                let header = &replay.replay.header;
                flags.song_id = Some(header.song_id.clone());
                flags.difficulty = Some(header.difficulty.clone());
                flags.variation = Some(header.variation.clone());
                flags.bot_play_mode = false;
                flags.practice_mode = false;
                flags.replay = Some(replay);
            }
            Err(err) => {
                eprintln!("--replay: {err}");
                std::process::exit(1);
            }
        }
    }

    let preferences = UserPreferences::load_default();
    // CLI flags apply as session-only overrides so they never overwrite saved user preferences.
    if let Some(ds) = flags.downscroll {
        let _ = preferences.set_override("downscroll", serde_json::json!(ds));
    }
    if flags.no_shaders {
        let _ = preferences.set_override("noShaders", serde_json::json!(true));
    }
    if let Some(vs) = flags.vsync {
        let _ = preferences.set_override(
            "vsyncMode",
            serde_json::json!(if vs { "On" } else { "Off" }),
        );
    } else if let Ok(env_vsync) = std::env::var("HEAVEN_VSYNC") {
        let _ = preferences.set_override(
            "vsyncMode",
            serde_json::json!(if env_vsync != "0" { "On" } else { "Off" }),
        );
    }

    let pref_snap = preferences.snapshot();
    let started_from_cli = flags.has_play_flags();
    let app_scene = AppScene {
        current: if started_from_cli {
            ActiveScene::Play
        } else {
            ActiveScene::Title
        },
        started_from_cli,
        pending_launch: None,
        exit_to_menu_requested: false,
        return_screen: crate::ui::menu_shared::MenuReturnScreen::Root,
        play_hud_spawned: false,
        options: MenuGameplayOptions {
            downscroll: pref_snap.downscroll,
            middlescroll: pref_snap.middlescroll,
            ghost_tap: pref_snap.ghost_tap,
            note_splashes: pref_snap.note_splashes,
            lazer_scoring: pref_snap.lazer_scoring,
            score_hud_mode: pref_snap.parsed_score_hud_mode(),
            global_offset: pref_snap.global_offset,
            zoom_camera: pref_snap.zoom_camera,
            botplay: flags.bot_play_mode,
            practice_mode: flags.practice_mode,
            no_shaders: pref_snap.no_shaders,
        },
    };

    let vsync = pref_snap.vsync_mode != VSyncMode::Off;
    let present_mode = Some(pref_snap.vsync_mode.to_present_mode());
    let fullscreen = pref_snap.auto_fullscreen;
    let debug_display_cfg = pref_snap.debug_display_config();
    let render_backend = flags.render_backend;
    let play_prefs = preferences.clone();
    let hot_reload = play::hot_reload::HotReloadConfig {
        enabled: flags.hot_reload_enabled(),
    };
    run_window(
        WindowConfig {
            title: if started_from_cli {
                "Heaven Engine - PlayState".to_string()
            } else {
                "Heaven Engine - Friday Night Funkin'".to_string()
            },
            vsync,
            present_mode,
            fullscreen,
            render_backend,
            ..Default::default()
        },
        move |app| {
            app.insert_resource(preferences)
                .insert_resource(debug_display_cfg)
                .insert_resource(app_scene)
                .insert_resource(hot_reload)
                .insert_resource(core::save::GameSave::load_default())
                .insert_resource(play::replay::ReplayStore {
                    dir: Some(heaven_app::resolve_user_paths().replays_dir()),
                })
                // Audio output (miniaudio) and the `AudioSource` asset; Bevy's own audio is off.
                .add_plugins(core::audio::backend::AudioPlugin::default())
                .add_plugins(core::missing_assets::MissingAssetsPlugin)
                .add_plugins(ui::results::ResultsPlugin)
                .add_plugins(core::preferences::DeviceCapabilitiesPlugin)
                .add_plugins(core::discord_rpc::DiscordRpcPlugin)
                .add_plugins((
                    AnimationsPlugin,
                    AlphabetPlugin,
                    FrameLimiterPlugin,
                    (MemReportPlugin, PipelineReportPlugin, PipelineWarmupPlugin),
                    LoadingScreenPlugin,
                    SoundTrayPlugin,
                    ui::screenshot::ScreenshotKeyPlugin,
                    ui::text_outline::TextOutlinePlugin,
                    MenuSharedPlugin,
                    QuickPanelPlugin,
                    TitlePlugin,
                    MainMenuPlugin,
                    core::input::gamepad::GamepadInputPlugin,
                    ui::controller_setup::ControllerSetupPlugin,
                    PlayPlugin::with_flags_and_preferences(flags, play_prefs),
                ));
        },
    );
}

/// Stops before opening the window when the base `assets/` folder is missing or incomplete:
/// without it the game would only show a black screen.
fn check_base_assets() {
    let assets_dir = heaven_app::resolve_assets_dir();
    let missing = core::missing_assets::missing_base_dirs(&assets_dir);
    if missing.is_empty() {
        return;
    }
    let files: Vec<crash_handler::MissingFileLine> = missing
        .iter()
        .map(|dir| crash_handler::MissingFileLine {
            path: dir.display().to_string(),
            owner: "base".to_string(),
            reason: "folder not found".to_string(),
        })
        .collect();
    crash_handler::fatal_missing_files(
        &format!(
            "The game's assets folder is missing or incomplete: {}\n\
             Set HEAVEN_ASSETS_DIR or put the 'assets' folder next to the executable.",
            assets_dir.display()
        ),
        &files,
    );
}

/// Environment variables through which a user (or launcher) picks Vulkan drivers. When any
/// of them is set, the engine leaves driver selection alone.
#[cfg(target_os = "linux")]
const VULKAN_DRIVER_SELECTION_VARS: &[&str] = &[
    "VK_LOADER_DRIVERS_DISABLE",
    "VK_LOADER_DRIVERS_SELECT",
    "VK_DRIVER_FILES",
    "VK_ICD_FILENAMES",
    "VK_ADD_DRIVER_FILES",
];

#[cfg(any(target_os = "linux", test))]
/// PCI vendor id of AMD GPUs (the only devices Mesa's RADV `radeon_icd` drives).
const PCI_VENDOR_AMD: u16 = 0x1002;

#[cfg(any(target_os = "linux", test))]
/// Vulkan driver manifests (file-name prefixes) that serve each PCI GPU vendor.
const VENDOR_ICD_PREFIXES: &[(u16, &[&str])] = &[
    (0x10de, &["nvidia_icd", "nouveau_icd"]),
    (PCI_VENDOR_AMD, &["radeon_icd", "amd_icd"]),
    (0x8086, &["intel_icd", "intel_hasvk_icd"]),
    (0x1af4, &["virtio_icd"]),
];

#[cfg(any(target_os = "linux", test))]
/// Value for `VK_LOADER_DRIVERS_DISABLE` that keeps the Vulkan loader from loading Mesa
/// drivers that cannot drive any GPU in this machine but still map ~25 MB of `libLLVM`:
/// lavapipe (`lvp_icd`, a CPU renderer) and, without an AMD GPU, RADV (`radeon_icd`).
///
/// Returns `None` (change nothing) when the user already selects drivers, when no GPU is
/// detected, or when no installed manifest serves a detected GPU, so lavapipe is never
/// disabled while it may be the only usable driver.
pub(crate) fn vulkan_drivers_to_disable(
    user_selects_drivers: bool,
    gpu_vendors: &[u16],
    icd_manifest_names: &[String],
) -> Option<String> {
    if user_selects_drivers {
        return None;
    }
    let has_hardware_driver = gpu_vendors.iter().any(|vendor| {
        VENDOR_ICD_PREFIXES
            .iter()
            .filter(|(v, _)| v == vendor)
            .flat_map(|(_, prefixes)| prefixes.iter())
            .any(|prefix| {
                icd_manifest_names
                    .iter()
                    .any(|name| name.starts_with(prefix))
            })
    });
    if !has_hardware_driver {
        return None;
    }
    let mut globs = vec!["lvp_icd*"];
    if !gpu_vendors.contains(&PCI_VENDOR_AMD) {
        globs.push("radeon_icd*");
    }
    Some(globs.join(","))
}

/// PCI vendor ids of the GPUs the kernel exposes under `/sys/class/drm`.
#[cfg(target_os = "linux")]
fn detected_gpu_vendors() -> Vec<u16> {
    let mut vendors = Vec::new();
    let Ok(entries) = std::fs::read_dir("/sys/class/drm") else {
        return vendors;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        // `card0`, `card1`, ... but not connectors such as `card1-HDMI-A-1`.
        if !name
            .strip_prefix("card")
            .is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit()))
        {
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(entry.path().join("device/vendor")) else {
            continue;
        };
        if let Ok(vendor) = u16::from_str_radix(raw.trim().trim_start_matches("0x"), 16)
            && !vendors.contains(&vendor)
        {
            vendors.push(vendor);
        }
    }
    vendors
}

/// File names of the Vulkan driver manifests in the loader's standard search directories.
#[cfg(target_os = "linux")]
fn installed_icd_manifest_names() -> Vec<String> {
    let mut dirs = vec![
        std::path::PathBuf::from("/etc/vulkan/icd.d"),
        std::path::PathBuf::from("/usr/local/share/vulkan/icd.d"),
        std::path::PathBuf::from("/usr/share/vulkan/icd.d"),
    ];
    if let Some(data_dirs) = std::env::var_os("XDG_DATA_DIRS") {
        dirs.extend(std::env::split_paths(&data_dirs).map(|d| d.join("vulkan/icd.d")));
    }
    let mut names = Vec::new();
    for dir in dirs {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str() {
                names.push(name.to_string());
            }
        }
    }
    names
}

#[cfg(target_os = "linux")]
fn configure_vulkan_driver_filter() {
    let user_selects = VULKAN_DRIVER_SELECTION_VARS
        .iter()
        .any(|var| std::env::var_os(var).is_some());
    let Some(disable) = vulkan_drivers_to_disable(
        user_selects,
        &detected_gpu_vendors(),
        &installed_icd_manifest_names(),
    ) else {
        return;
    };
    // SAFETY: called as the first statement of `run_desktop`, itself the first of `main`, before the crash handler, the
    // allocator setup, Bevy or any other code that could spawn a thread, so no other thread
    // can be reading or writing the environment concurrently.
    unsafe { std::env::set_var("VK_LOADER_DRIVERS_DISABLE", disable) };
}
