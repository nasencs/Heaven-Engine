//! The replay list overlay (`[R]`).

use super::*;

const Z_RANK_SLAM: f32 = 65.0;

#[derive(Component)]
pub(super) struct VSliceReplayOverlay;

#[allow(clippy::too_many_arguments)]
pub(super) fn rebuild_replay_overlay(
    commands: &mut Commands,
    assets: &VSliceAssets,
    existing: &Query<Entity, With<VSliceReplayOverlay>>,
    song_name: &str,
    entries: &[FreeplayReplayEntry],
    selected: usize,
) {
    for ent in existing {
        commands.entity(ent).despawn();
    }
    let panel_w = 640.0;
    let panel_h = 380.0;
    let px = (SCREEN_WIDTH - panel_w) * 0.5;
    let py = (SCREEN_HEIGHT - panel_h) * 0.5;
    commands.spawn((
        rect_tl(
            px,
            py,
            panel_w,
            panel_h,
            Z_RANK_SLAM + 5.0,
            Color::srgba(0.05, 0.05, 0.1, 0.92),
        ),
        VSliceEntity,
        VSliceReplayOverlay,
    ));
    let vcr = vcr_font(&assets.mods, &assets.asset_server);
    commands.spawn((
        vcr_text(
            &vcr,
            format!("REPLAYS: {song_name}"),
            26.0,
            Color::srgb(1.0, 0.88, 0.25),
            Anchor::TOP_CENTER,
            Justify::Center,
            flx(SCREEN_WIDTH * 0.5, py + 20.0, Z_RANK_SLAM + 6.0),
        ),
        VSliceEntity,
        VSliceReplayOverlay,
    ));
    if entries.is_empty() {
        commands.spawn((
            vcr_text(
                &vcr,
                "No saved replays for this song yet.",
                20.0,
                Color::srgba(1.0, 1.0, 1.0, 0.7),
                Anchor::CENTER,
                Justify::Center,
                flx(SCREEN_WIDTH * 0.5, SCREEN_HEIGHT * 0.5, Z_RANK_SLAM + 6.0),
            ),
            VSliceEntity,
            VSliceReplayOverlay,
        ));
    } else {
        for (i, entry) in entries.iter().take(8).enumerate() {
            let color = if i == selected {
                Color::srgb(0.25, 0.95, 1.0)
            } else {
                Color::WHITE
            };
            let prefix = if i == selected { "> " } else { "  " };
            commands.spawn((
                vcr_text(
                    &vcr,
                    format!("{prefix}{}", entry.label),
                    19.0,
                    color,
                    Anchor::TOP_LEFT,
                    Justify::Left,
                    flx(px + 28.0, py + 72.0 + i as f32 * 32.0, Z_RANK_SLAM + 6.0),
                ),
                VSliceEntity,
                VSliceReplayOverlay,
            ));
        }
    }
    commands.spawn((
        vcr_text(
            &vcr,
            "[Up/Down] Select   [Enter] Watch   [R/Esc] Close",
            16.0,
            Color::srgba(1.0, 1.0, 1.0, 0.65),
            Anchor::BOTTOM_CENTER,
            Justify::Center,
            flx(SCREEN_WIDTH * 0.5, py + panel_h - 14.0, Z_RANK_SLAM + 6.0),
        ),
        VSliceEntity,
        VSliceReplayOverlay,
    ));
}
