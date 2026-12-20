use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy::time::Real;

use crate::process_memory::{ProcessMemory, process_memory};

const FPS_REFRESH_INTERVAL_S: f64 = 0.25;
const FPS_OVERLAY_CAMERA_ORDER: isize = 1000;
const FPS_OVERLAY_Z_INDEX: i32 = i32::MAX - 32;
const BYTES_PER_KIB: f64 = 1024.0;
const BYTES_PER_MIB: f64 = 1024.0 * 1024.0;
const BYTES_PER_GIB: f64 = 1024.0 * 1024.0 * 1024.0;

/// Display mode for the built-in performance overlay (matches V-Slice `DebugDisplayMode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DebugDisplayMode {
    Off,
    Simple,
    #[default]
    Advanced,
}

/// Runtime configuration for the built-in FPS / MS / RAM overlay.
#[derive(Resource, Debug, Clone, Copy, PartialEq)]
pub struct DebugDisplayConfig {
    pub mode: DebugDisplayMode,
    pub bg_opacity: f32,
}

impl Default for DebugDisplayConfig {
    fn default() -> Self {
        Self {
            mode: DebugDisplayMode::Advanced,
            bg_opacity: 0.55,
        }
    }
}

/// Bottom edge of the performance overlay as laid out, in logical pixels from the top of the
/// window; zero while it is hidden. Other overlays in the top-left corner sit below it.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Default)]
pub struct DebugDisplayBottom(pub f32);

/// Optional runtime metrics surfaced inside the built-in performance overlay.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DebugDisplayMetrics {
    /// Live Lua GC heap usage in bytes when Lua scripting / Lua GC is active, or `None` when inactive.
    pub lua_gc_bytes: Option<u64>,
}

pub(crate) struct FpsCounterPlugin;

impl Plugin for FpsCounterPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<DebugDisplayConfig>()
            .init_resource::<DebugDisplayMetrics>()
            .init_resource::<DebugDisplayBottom>()
            .add_systems(Startup, spawn_fps_counter)
            .add_systems(Update, (sync_debug_display_config, update_fps_counter))
            .add_systems(
                PostUpdate,
                track_overlay_bottom.after(bevy::ui::UiSystems::Layout),
            );
    }
}

/// Gap between the top of the window and the overlay, in logical pixels.
const OVERLAY_TOP_PX: f32 = 12.0;

#[derive(Component)]
struct FpsOverlayCamera;

#[derive(Component)]
struct FpsOverlayRoot;

#[derive(Component, Clone, Copy)]
enum PerfOverlayLine {
    Fps,
    FrameMs,
    Ram,
    LuaGc,
}

#[derive(Default)]
struct FpsCounterState {
    frames: u32,
    elapsed_s: f64,
}

/// Spawns a dedicated topmost camera and top-left screen-space performance overlay
/// (FPS, frame time in ms, and app RAM) above all gameplay, HUD, pause, loading, and overlay layers.
fn spawn_fps_counter(mut commands: Commands) {
    let camera = commands
        .spawn((
            Camera2d,
            Camera {
                order: FPS_OVERLAY_CAMERA_ORDER,
                clear_color: ClearColorConfig::None,
                ..default()
            },
            Msaa::Off,
            RenderLayers::none(),
            FpsOverlayCamera,
        ))
        .id();

    let shadow = TextShadow {
        offset: Vec2::splat(1.5),
        color: Color::srgba(0.0, 0.0, 0.0, 0.9),
    };
    let sub_color = Color::srgb(0.88, 0.88, 0.88);

    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(16.0),
                top: Val::Px(OVERLAY_TOP_PX),
                padding: UiRect::axes(Val::Px(8.0), Val::Px(4.0)),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(2.0),
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.55)),
            UiTargetCamera(camera),
            GlobalZIndex(FPS_OVERLAY_Z_INDEX),
            FpsOverlayRoot,
            Pickable::IGNORE,
        ))
        .with_children(|parent| {
            parent.spawn((
                Text::new("FPS: --"),
                TextFont {
                    font_size: FontSize::Px(18.0),
                    ..default()
                },
                TextColor(Color::WHITE),
                shadow,
                PerfOverlayLine::Fps,
                Pickable::IGNORE,
            ));
            parent.spawn((
                Text::new("MS: --"),
                TextFont {
                    font_size: FontSize::Px(14.0),
                    ..default()
                },
                TextColor(sub_color),
                shadow,
                PerfOverlayLine::FrameMs,
                Pickable::IGNORE,
            ));
            parent.spawn((
                Text::new("RAM: --"),
                TextFont {
                    font_size: FontSize::Px(14.0),
                    ..default()
                },
                TextColor(sub_color),
                shadow,
                PerfOverlayLine::Ram,
                Pickable::IGNORE,
            ));
            parent.spawn((
                Node {
                    display: Display::None,
                    ..default()
                },
                Text::new("LUA GC: --"),
                TextFont {
                    font_size: FontSize::Px(14.0),
                    ..default()
                },
                TextColor(Color::srgb(0.68, 0.88, 1.0)),
                shadow,
                PerfOverlayLine::LuaGc,
                Pickable::IGNORE,
            ));
        });
}

fn format_fps(fps: f64) -> String {
    if !fps.is_finite() {
        return "FPS: --".to_string();
    }
    format!("FPS: {:.0}", fps.round().max(0.0))
}

fn format_frame_ms(frame_ms: f64) -> String {
    if !frame_ms.is_finite() || frame_ms < 0.0 {
        return "MS: --".to_string();
    }
    format!("MS: {frame_ms:.2}")
}

fn format_mib_or_gib(bytes: u64) -> String {
    let bytes_f = bytes as f64;
    if bytes_f >= BYTES_PER_GIB {
        format!("{:.2} GB", bytes_f / BYTES_PER_GIB)
    } else {
        format!("{:.1} MB", bytes_f / BYTES_PER_MIB)
    }
}

/// `RAM` is the resident set (Linux `VmRSS`, Windows working set). `PRIV` is the process' own
/// memory (Linux `RssAnon`, Windows `PrivateUsage`), which excludes the mapped executable and
/// driver libraries and is closer to what other engines' overlays and Task Manager report.
fn format_ram(memory: Option<ProcessMemory>) -> String {
    let Some(memory) = memory else {
        return "RAM: --".to_string();
    };
    let resident = format_mib_or_gib(memory.resident_bytes);
    match memory.private_bytes {
        Some(private) => format!("RAM: {resident} | PRIV: {}", format_mib_or_gib(private)),
        None => format!("RAM: {resident}"),
    }
}

fn format_lua_gc_bytes(bytes: Option<u64>) -> String {
    let Some(bytes) = bytes else {
        return "LUA GC: --".to_string();
    };
    let bytes_f = bytes as f64;
    if bytes_f >= BYTES_PER_GIB {
        format!("LUA GC: {:.2} GB", bytes_f / BYTES_PER_GIB)
    } else if bytes_f >= BYTES_PER_MIB {
        format!("LUA GC: {:.2} MB", bytes_f / BYTES_PER_MIB)
    } else {
        format!("LUA GC: {:.1} KB", bytes_f / BYTES_PER_KIB)
    }
}

/// Applies `DebugDisplayConfig` and optional Lua GC line visibility.
fn sync_debug_display_config(
    config: Res<DebugDisplayConfig>,
    metrics: Res<DebugDisplayMetrics>,
    mut root_q: Query<(&mut Visibility, &mut BackgroundColor), With<FpsOverlayRoot>>,
    mut lines_q: Query<(&PerfOverlayLine, &mut Node), Without<FpsOverlayRoot>>,
    mut applied: Local<Option<(DebugDisplayConfig, bool)>>,
) {
    let lua_gc_active = metrics.lua_gc_bytes.is_some();
    let key = (*config, lua_gc_active);
    if *applied == Some(key) {
        return;
    }
    *applied = Some(key);
    let bg_alpha = config.bg_opacity.clamp(0.0, 1.0);
    let root_vis = match config.mode {
        DebugDisplayMode::Off => Visibility::Hidden,
        DebugDisplayMode::Simple | DebugDisplayMode::Advanced => Visibility::Inherited,
    };
    for (mut vis, mut bg) in &mut root_q {
        *vis = root_vis;
        bg.0 = Color::srgba(0.0, 0.0, 0.0, bg_alpha);
    }
    for (line, mut node) in &mut lines_q {
        node.display = match (config.mode, line) {
            (DebugDisplayMode::Off, _) => Display::None,
            (_, PerfOverlayLine::LuaGc) => {
                if lua_gc_active {
                    Display::Flex
                } else {
                    Display::None
                }
            }
            (DebugDisplayMode::Simple, PerfOverlayLine::Fps) => Display::Flex,
            (DebugDisplayMode::Simple, PerfOverlayLine::FrameMs | PerfOverlayLine::Ram) => {
                Display::None
            }
            (DebugDisplayMode::Advanced, _) => Display::Flex,
        };
    }
}

/// Publishes where the overlay ends, from its laid-out size (it changes with the mode, the Lua
/// GC line and the window's scale factor).
fn track_overlay_bottom(
    config: Res<DebugDisplayConfig>,
    root_q: Query<&ComputedNode, With<FpsOverlayRoot>>,
    mut bottom: ResMut<DebugDisplayBottom>,
) {
    let next = match (config.mode, root_q.iter().next()) {
        (DebugDisplayMode::Off, _) | (_, None) => 0.0,
        (_, Some(node)) => OVERLAY_TOP_PX + node.size().y * node.inverse_scale_factor(),
    };
    // Only on a change, so readers can rely on change detection.
    if (bottom.0 - next).abs() > 0.01 {
        bottom.0 = next;
    }
}

/// Updates the on-screen FPS, frame time (ms), RAM, and active Lua GC indicators over fixed
/// wall-clock windows to avoid jitter and excess UI relayout.
fn update_fps_counter(
    time: Res<Time<Real>>,
    config: Res<DebugDisplayConfig>,
    metrics: Res<DebugDisplayMetrics>,
    mut state: Local<FpsCounterState>,
    mut query: Query<(&PerfOverlayLine, &mut Text)>,
) {
    if config.mode == DebugDisplayMode::Off {
        return;
    }
    if metrics.is_changed() {
        let lua_gc_label = format_lua_gc_bytes(metrics.lua_gc_bytes);
        for (line, mut text) in &mut query {
            if matches!(line, PerfOverlayLine::LuaGc) {
                **text = lua_gc_label.clone();
            }
        }
    }
    let delta_s = time.delta_secs_f64();
    if delta_s <= 0.0 {
        return;
    }

    state.frames = state.frames.saturating_add(1);
    state.elapsed_s += delta_s;
    if state.elapsed_s < FPS_REFRESH_INTERVAL_S {
        return;
    }

    let frames_f = f64::from(state.frames);
    let fps = frames_f / state.elapsed_s;
    let frame_ms = (state.elapsed_s / frames_f) * 1000.0;
    let fps_label = format_fps(fps);
    let ms_label = format_frame_ms(frame_ms);
    let ram_label = format_ram(process_memory());
    let lua_gc_label = format_lua_gc_bytes(metrics.lua_gc_bytes);

    for (line, mut text) in &mut query {
        **text = match line {
            PerfOverlayLine::Fps => fps_label.clone(),
            PerfOverlayLine::FrameMs => ms_label.clone(),
            PerfOverlayLine::Ram => ram_label.clone(),
            PerfOverlayLine::LuaGc => lua_gc_label.clone(),
        };
    }
    state.frames = 0;
    state.elapsed_s = 0.0;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_perf_labels() {
        assert_eq!(format_fps(59.6), "FPS: 60");
        assert_eq!(format_fps(f64::NAN), "FPS: --");
        assert_eq!(format_frame_ms(16.666), "MS: 16.67");
        assert_eq!(format_frame_ms(f64::INFINITY), "MS: --");
        assert_eq!(format_ram(None), "RAM: --");
        let resident_only = ProcessMemory {
            resident_bytes: 128 * 1024 * 1024,
            ..ProcessMemory::default()
        };
        assert_eq!(format_ram(Some(resident_only)), "RAM: 128.0 MB");
        let split = ProcessMemory {
            resident_bytes: 2 * 1024 * 1024 * 1024,
            private_bytes: Some(84 * 1024 * 1024),
            ..ProcessMemory::default()
        };
        assert_eq!(format_ram(Some(split)), "RAM: 2.00 GB | PRIV: 84.0 MB");
        assert_eq!(format_lua_gc_bytes(None), "LUA GC: --");
        assert_eq!(format_lua_gc_bytes(Some(512 * 1024)), "LUA GC: 512.0 KB");
        assert_eq!(
            format_lua_gc_bytes(Some(3 * 1024 * 1024 / 2)),
            "LUA GC: 1.50 MB"
        );
        assert_eq!(
            format_lua_gc_bytes(Some(2 * 1024 * 1024 * 1024)),
            "LUA GC: 2.00 GB"
        );
    }
}
