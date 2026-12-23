//! Draws the Freeplay instrumental selector (V-Slice `CapsuleOptionsMenu`): a label, the
//! instrumental shown and its arrows, next to the selected capsule. The main menu handles its
//! input (see [`crate::ui::main_menu::InstrumentalSelect`]).

use bevy::prelude::*;
use bevy::sprite::Anchor;
use bevy::text::Justify;

use crate::mods::ModRegistry;
use crate::ui::genesis_style::{flx, rect_tl, vcr_text};
use crate::ui::main_menu::{InstrumentalSelect, MainMenuState, MainMenuSubScreen};
use crate::ui::menu_scripts::{DEFAULT_INSTRUMENTAL_LABEL, MenuScriptLook};
use crate::utils::constants::FONT_VCR_OSD_MONO;

use super::vslice::{VSliceFreeplayView, capsule_target_pos};

/// `CapsuleOptionsMenu` sits at the selected capsule's position plus this.
const OFFSET_FROM_CAPSULE: [f32; 2] = [175.0, 115.0];
/// Size of the box behind it (V-Slice's `instBox` art).
const BOX_SIZE: [f32; 2] = [340.0, 90.0];
const Z_INST_SELECT: f32 = 60.0;

#[derive(Component)]
pub(crate) struct InstSelectPart;

/// The text that shows the current choice.
#[derive(Component)]
pub(crate) struct InstSelectChoiceText;

/// Spawns the selector when it opens, updates its choice and removes it when it closes.
#[allow(clippy::too_many_arguments)] // Bevy system: one parameter per resource it reads.
pub(crate) fn draw_instrumental_select(
    mut commands: Commands,
    mods: Res<ModRegistry>,
    asset_server: Res<AssetServer>,
    menu: Res<MainMenuState>,
    look: Option<Res<MenuScriptLook>>,
    view: Res<VSliceFreeplayView>,
    parts: Query<Entity, With<InstSelectPart>>,
    mut choice_texts: Query<&mut Text2d, With<InstSelectChoiceText>>,
    mut shown: Local<Option<InstrumentalSelect>>,
) {
    let wanted = menu
        .freeplay_inst_select
        .as_ref()
        .filter(|_| menu.sub_screen == MainMenuSubScreen::FreeplaySelect);
    let same_menu = match (wanted, shown.as_ref()) {
        (Some(a), Some(b)) => a.song_idx == b.song_idx && a.choices == b.choices,
        (None, None) => true,
        _ => false,
    };
    if !same_menu {
        for ent in &parts {
            commands.entity(ent).despawn();
        }
        if let Some(select) = wanted {
            let label = look
                .as_deref()
                .and_then(|l| l.freeplay_text("instrumental"))
                .unwrap_or(DEFAULT_INSTRUMENTAL_LABEL);
            spawn_select(&mut commands, &mods, &asset_server, &view, select, label);
        }
    }
    *shown = wanted.cloned();
    let Some(name) = wanted
        .and_then(InstrumentalSelect::current)
        .map(|c| &c.name)
    else {
        return;
    };
    for mut text in &mut choice_texts {
        if **text != *name {
            **text = name.clone();
        }
    }
}

fn spawn_select(
    commands: &mut Commands,
    mods: &ModRegistry,
    asset_server: &AssetServer,
    view: &VSliceFreeplayView,
    select: &InstrumentalSelect,
    label: &str,
) {
    let selected = view.selected_slot();
    let (cap_x, cap_y) = capsule_target_pos(selected, selected);
    let x = cap_x + OFFSET_FROM_CAPSULE[0];
    let y = cap_y + OFFSET_FROM_CAPSULE[1];
    let font: Handle<Font> = asset_server.load(
        mods.resolve_asset_server_path(FONT_VCR_OSD_MONO)
            .unwrap_or_else(|| FONT_VCR_OSD_MONO.to_string()),
    );
    let center_x = x + BOX_SIZE[0] * 0.5;
    commands.spawn((
        rect_tl(
            x,
            y,
            BOX_SIZE[0],
            BOX_SIZE[1],
            Z_INST_SELECT,
            Color::srgba(0.0, 0.0, 0.0, 0.8),
        ),
        InstSelectPart,
    ));
    commands.spawn((
        vcr_text(
            &font,
            label,
            24.0,
            Color::WHITE,
            Anchor::TOP_CENTER,
            Justify::Center,
            flx(center_x, y + 5.0, Z_INST_SELECT + 0.1),
        ),
        InstSelectPart,
    ));
    let name = select.current().map_or("", |c| c.name.as_str());
    commands.spawn((
        vcr_text(
            &font,
            name,
            40.0,
            Color::WHITE,
            Anchor::TOP_CENTER,
            Justify::Center,
            flx(center_x, y + 36.0, Z_INST_SELECT + 0.1),
        ),
        InstSelectPart,
        InstSelectChoiceText,
    ));
    for (arrow, arrow_x) in [("<", x + 12.0), (">", x + BOX_SIZE[0] - 12.0)] {
        commands.spawn((
            vcr_text(
                &font,
                arrow,
                40.0,
                Color::WHITE,
                Anchor::TOP_CENTER,
                Justify::Center,
                flx(arrow_x, y + 36.0, Z_INST_SELECT + 0.1),
            ),
            InstSelectPart,
        ));
    }
}
