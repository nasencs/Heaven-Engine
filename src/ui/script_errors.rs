//! On-screen error panel for modders: script failures (file and line, in gameplay) and game
//! files that failed to load (every scene). Orange monospace text in the top-left corner.

use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy::text::{LineBreak, TextLayout};

use crate::core::missing_assets::{MissingAssets, format_missing_banner, format_missing_log};
use crate::mods::ModRegistry;
use crate::scripting::ScriptHost;
use crate::scripting::diagnostics::{
    SCRIPT_ERROR_HINT, ScriptErrorAction, ScriptErrorView, format_script_error_banner,
    format_script_error_log, step_script_error_view,
};

pub(crate) const SCRIPT_ERROR_FONT_PATH: &str = "ui/fonts/Inconsolata Regular.ttf";
pub(crate) const SCRIPT_ERROR_FONT_SIZE: f32 = 11.0;
pub(crate) const SCRIPT_ERROR_RGB: [f32; 3] = [1.0, 0.533, 0.0];

const SCRIPT_ERROR_LAYER: usize = 31;
const SCRIPT_ERROR_CAMERA_ORDER: isize = 110;

#[derive(Component)]
pub(crate) struct ScriptErrorCamera;

#[derive(Component)]
pub(crate) struct ScriptErrorPanel;

#[derive(Component)]
pub(crate) struct ScriptErrorBody;

#[derive(Resource, Default)]
pub(crate) struct ScriptErrorOverlay {
    pub(crate) view: ScriptErrorView,
    pub(crate) swallow_note_s: bool,
    pub(crate) swallow_backspace: bool,
    /// Newest missing-file report the player dismissed.
    pub(crate) assets_acked_seq: u64,
    /// New missing files since the last dismiss.
    pub(crate) assets_banner: bool,
}

/// Advances the missing-files part of the panel. Returns whether it asks the panel to be open.
pub(crate) fn step_missing_assets_view(
    overlay: &mut ScriptErrorOverlay,
    latest_seq: u64,
    dismiss: bool,
) -> bool {
    if latest_seq > overlay.assets_acked_seq {
        overlay.assets_banner = true;
    }
    if dismiss {
        overlay.assets_banner = false;
        overlay.assets_acked_seq = latest_seq;
    }
    overlay.assets_banner
}

/// Panel text: the hint, then script errors (gameplay only) and missing files. In log mode both
/// lists are shown in full; otherwise only the parts with something new.
pub(crate) fn error_panel_text(
    log_open: bool,
    script_banner: bool,
    script_diags: &[crate::scripting::diagnostics::ScriptDiagnostic],
    assets_banner: bool,
    missing: &[crate::core::missing_assets::MissingAsset],
) -> String {
    let mut parts: Vec<String> = Vec::new();
    if log_open {
        parts.push(format_script_error_log(script_diags));
        parts.push(format_missing_log(missing));
    } else {
        if script_banner && !script_diags.is_empty() {
            parts.push(format_script_error_banner(script_diags));
        }
        if assets_banner && !missing.is_empty() {
            parts.push(format_missing_banner(missing));
        }
    }
    format!("{SCRIPT_ERROR_HINT}\n\n{}", parts.join("\n\n"))
}

pub(crate) fn spawn_script_error_overlay(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    mods: Res<ModRegistry>,
) {
    let layer = RenderLayers::layer(SCRIPT_ERROR_LAYER);
    let camera = commands
        .spawn((
            Camera2d,
            Camera {
                order: SCRIPT_ERROR_CAMERA_ORDER,
                clear_color: ClearColorConfig::None,
                ..default()
            },
            Msaa::Off,
            layer.clone(),
            ScriptErrorCamera,
        ))
        .id();

    let font_path = mods
        .resolve_asset_server_path(SCRIPT_ERROR_FONT_PATH)
        .unwrap_or_else(|| SCRIPT_ERROR_FONT_PATH.to_string());
    let font = asset_server.load(font_path);
    let color = Color::srgb(
        SCRIPT_ERROR_RGB[0],
        SCRIPT_ERROR_RGB[1],
        SCRIPT_ERROR_RGB[2],
    );

    commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(SCRIPT_ERROR_CORNER_PX),
                top: Val::Px(SCRIPT_ERROR_CORNER_PX),
                width: Val::Px(640.0),
                max_width: Val::Percent(92.0),
                max_height: Val::Percent(70.0),
                padding: UiRect::all(Val::Px(8.0)),
                border: UiRect::all(Val::Px(1.0)),
                overflow: Overflow::scroll_y(),
                display: Display::None,
                ..default()
            },
            BackgroundColor(Color::srgba(0.05, 0.03, 0.0, 0.88)),
            BorderColor::all(color),
            UiTargetCamera(camera),
            layer,
            ScriptErrorPanel,
        ))
        .with_children(|parent| {
            parent.spawn((
                Node {
                    width: Val::Percent(100.0),
                    ..default()
                },
                Text::new(""),
                TextFont {
                    font: font.into(),
                    font_size: FontSize::Px(SCRIPT_ERROR_FONT_SIZE),
                    ..default()
                },
                TextColor(color),
                TextLayout {
                    linebreak: LineBreak::AnyCharacter,
                    ..default()
                },
                ScriptErrorBody,
            ));
        });
}

/// Top of the error panel in logical pixels: below the performance overlay when it is shown
/// (`overlay_bottom_px` > 0), else in the corner.
pub(crate) fn script_error_panel_top(overlay_bottom_px: f32) -> f32 {
    if overlay_bottom_px > 0.0 {
        overlay_bottom_px + SCRIPT_ERROR_OVERLAY_GAP_PX
    } else {
        SCRIPT_ERROR_CORNER_PX
    }
}

/// Distance from the window corner when nothing is above the panel, in logical pixels.
const SCRIPT_ERROR_CORNER_PX: f32 = 16.0;
/// Gap between the performance overlay and the panel, in logical pixels.
const SCRIPT_ERROR_OVERLAY_GAP_PX: f32 = 8.0;

/// Runs in every scene, in `PreUpdate` right after input: the keys it uses (Backspace, Shift+S)
/// are cleared from `ButtonInput` so menus do not also go back. Gameplay reads raw key events,
/// so it also gets the `swallow_*` flags.
#[allow(clippy::too_many_arguments)] // One Bevy system reading its inputs; no shared state to group.
pub(crate) fn update_script_error_overlay(
    keys: Option<ResMut<ButtonInput<KeyCode>>>,
    overlay_bottom: Option<Res<heaven_app::DebugDisplayBottom>>,
    app_scene: Option<Res<crate::ui::menu_shared::AppScene>>,
    host: Option<Res<ScriptHost>>,
    missing: Option<Res<MissingAssets>>,
    mut overlay: ResMut<ScriptErrorOverlay>,
    mut panels: Query<&mut Node, With<ScriptErrorPanel>>,
    mut bodies: Query<&mut Text, With<ScriptErrorBody>>,
    mut shown: Local<String>,
) {
    // Script errors belong to the song being played; menus show only missing files.
    let in_play = app_scene
        .as_deref()
        .is_some_and(|scene| scene.current == crate::ui::menu_shared::ActiveScene::Play);
    let script_diags: &[crate::scripting::diagnostics::ScriptDiagnostic] = match &host {
        Some(host) if in_play => &host.diagnostics,
        _ => &[],
    };
    let log_epoch = host.as_deref().map_or(0, |host| host.log_epoch);
    let missing_entries = missing.as_deref().map_or(&[][..], MissingAssets::entries);
    let missing_latest = missing.as_deref().map_or(0, MissingAssets::latest_seq);

    overlay.swallow_backspace = false;
    let Some(mut keys) = keys else {
        return;
    };
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    let toggle = shift && keys.just_pressed(KeyCode::KeyS);
    if toggle {
        overlay.swallow_note_s = true;
        keys.clear_just_pressed(KeyCode::KeyS);
    }
    let was_open = overlay.view.panel_open() || overlay.assets_banner;
    let dismiss = keys.just_pressed(KeyCode::Backspace) && was_open;
    if dismiss {
        overlay.swallow_backspace = true;
        keys.clear_just_pressed(KeyCode::Backspace);
    }
    let action = if dismiss {
        ScriptErrorAction::Dismiss
    } else if toggle {
        ScriptErrorAction::ToggleLog
    } else {
        ScriptErrorAction::None
    };
    let latest = script_diags.last().map(|diag| diag.seq).unwrap_or(0);
    step_script_error_view(&mut overlay.view, log_epoch, latest, action);
    let assets_open = step_missing_assets_view(&mut overlay, missing_latest, dismiss);

    let open = overlay.view.panel_open() || assets_open;
    let top = Val::Px(script_error_panel_top(
        overlay_bottom.map_or(0.0, |bottom| bottom.0),
    ));
    for mut node in &mut panels {
        let display = if open { Display::Flex } else { Display::None };
        if node.display != display || node.top != top {
            node.display = display;
            node.top = top;
        }
    }
    if !open {
        return;
    }
    let text = error_panel_text(
        overlay.view.log_open,
        overlay.view.banner,
        script_diags,
        assets_open,
        missing_entries,
    );
    if *shown == text {
        return;
    }
    *shown = text.clone();
    for mut label in &mut bodies {
        **label = text.clone();
    }
}
