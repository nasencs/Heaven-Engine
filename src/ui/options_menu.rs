//! Options screen in the Genesis Engine style: a translucent black panel with a row of
//! category tabs (cyan underline on the active one), the selected category's options as
//! cards on the left, and a sidebar with the value preview and the description box.
//!
//! Input stays in `ui::main_menu` (Up/Down select, Left/Right/Enter change, Q/E or
//! Page Up/Down switch category); this module only draws `MainMenuState`.

use bevy::prelude::*;
use bevy::sprite::Anchor;
use bevy::text::{Justify, TextBounds};

use crate::core::preferences::UserPreferences;
use crate::core::preferences::registry::DeviceCapabilities;
use crate::mods::ModRegistry;
use crate::utils::constants::{SCREEN_HEIGHT, SCREEN_WIDTH};

use super::genesis_style::{ACCENT_CYAN, flx, rect_tl, vcr_font, vcr_text};
use super::main_menu::{
    MainMenuState, MainMenuSubScreen, OptionsItem, OptionsTab, display_options_items_for_caps,
};
use super::menu_shared::{ActiveScene, AppScene};

const Z_DIM: f32 = 30.0;
const Z_PANEL: f32 = 31.0;
const Z_PART: f32 = 32.0;
const Z_CARD: f32 = 33.0;
const Z_TEXT: f32 = 34.0;

const PANEL_X: f32 = 40.0;
const PANEL_Y: f32 = 30.0;
const PANEL_W: f32 = SCREEN_WIDTH - PANEL_X * 2.0;
const PANEL_H: f32 = SCREEN_HEIGHT - PANEL_Y * 2.0;
const NAV_H: f32 = 80.0;
const SIDEBAR_W: f32 = PANEL_W * 0.35;
const LIST_PAD: f32 = 20.0;

const TAB_H: f32 = 45.0;
const TAB_GAP: f32 = 15.0;
const TAB_PAD: f32 = 20.0;
const TAB_FONT: f32 = 20.0;
/// Advance of one VCR OSD Mono glyph per pixel of font size.
const VCR_ADVANCE: f32 = 0.6;
const NAV_BUTTON: f32 = 40.0;

const CARD_H: f32 = 62.0;
const CARD_GAP: f32 = 8.0;
const DESC_H: f32 = 200.0;

/// Draw state of the Options screen.
#[derive(Resource, Default)]
struct OptionsView {
    open: bool,
    /// What the dynamic part was last built from; rebuilt when it changes.
    signature: String,
    /// Horizontal scroll of the tab row.
    tab_scroll: f32,
}

#[derive(Component)]
struct OptionsEntity;

/// Rebuilt whenever the selection or a value changes.
#[derive(Component)]
struct OptionsDynamic;

#[derive(bevy::ecs::system::SystemParam)]
struct OptionsAssets<'w> {
    mods: Res<'w, ModRegistry>,
    asset_server: Res<'w, AssetServer>,
    prefs: Option<Res<'w, UserPreferences>>,
    device_caps: Option<Res<'w, DeviceCapabilities>>,
}

fn tab_width(label: &str) -> f32 {
    label.chars().count() as f32 * TAB_FONT * VCR_ADVANCE + TAB_PAD * 2.0
}

/// Tabs that have at least one row, in `SettingCategory::ALL` order (one per mod under Mods).
fn tabs(items: &[OptionsItem]) -> Vec<OptionsTab<'_>> {
    let mut out: Vec<OptionsTab<'_>> = Vec::new();
    for item in items {
        if !out.contains(&item.tab()) {
            out.push(item.tab());
        }
    }
    out
}

/// A tab's title: the category, or for a mod's tab the mod's title from its manifest.
fn tab_label(tab: OptionsTab<'_>, mods: &ModRegistry) -> String {
    match tab.mod_id {
        Some(id) => mods
            .mods
            .iter()
            .find(|m| m.manifest.id == id)
            .map(|m| m.manifest.title.trim())
            .filter(|title| !title.is_empty())
            .unwrap_or(id)
            .to_string(),
        None => tab.category.label().to_string(),
    }
}

/// The line shown above the panel on a mod's tab: its title and version.
fn mod_tab_footer(tab: OptionsTab<'_>, mods: &ModRegistry) -> Option<String> {
    let id = tab.mod_id?;
    let manifest = &mods.mods.iter().find(|m| m.manifest.id == id)?.manifest;
    let title = tab_label(tab, mods);
    let version = manifest.version.trim();
    Some(if version.is_empty() {
        title
    } else {
        format!("{title} v{}", version.trim_start_matches(['v', 'V']))
    })
}

/// First visible row of a category list of `len` rows so `selected` stays on screen.
pub(crate) fn list_window_start(len: usize, selected: usize, window: usize) -> usize {
    if len <= window {
        return 0;
    }
    selected.saturating_sub(window / 2).min(len - window)
}

/// Rectangle outline (four thin edges) from a Flixel top-left corner.
#[allow(clippy::too_many_arguments)]
fn spawn_outline(commands: &mut Commands, x: f32, y: f32, w: f32, h: f32, z: f32, color: Color) {
    let t = 1.0;
    for (ex, ey, ew, eh) in [
        (x, y, w, t),
        (x, y + h - t, w, t),
        (x, y, t, h),
        (x + w - t, y, t, h),
    ] {
        commands.spawn((
            rect_tl(ex, ey, ew, eh, z, color),
            OptionsEntity,
            OptionsDynamic,
        ));
    }
}

#[allow(clippy::too_many_arguments)] // Bevy system: dependencies are parameters.
fn draw_options_system(
    time: Res<Time>,
    mut commands: Commands,
    app_scene: Res<AppScene>,
    menu: Res<MainMenuState>,
    mut view: ResMut<OptionsView>,
    assets: OptionsAssets,
    entities: Query<Entity, With<OptionsEntity>>,
    dynamic: Query<Entity, With<OptionsDynamic>>,
) {
    let open = app_scene.current == ActiveScene::MainMenu
        && menu.active
        && menu.sub_screen == MainMenuSubScreen::Options;
    if !open {
        if view.open {
            for e in &entities {
                commands.entity(e).despawn();
            }
            *view = OptionsView::default();
        }
        return;
    }
    if !view.open {
        view.open = true;
        spawn_static(&mut commands, &assets);
    }

    let caps = assets.device_caps.as_deref().copied().unwrap_or_default();
    let items = display_options_items_for_caps(
        menu.rebinding_key,
        menu.rebinding_mod_key.as_ref(),
        &app_scene,
        assets.prefs.as_deref(),
        caps,
    );
    if items.is_empty() {
        return;
    }
    let selected = menu.options_idx.min(items.len() - 1);
    let cats = tabs(&items);
    let active_cat = items[selected].tab();
    let active_tab = cats.iter().position(|c| *c == active_cat).unwrap_or(0);
    let labels: Vec<String> = cats
        .iter()
        .map(|tab| tab_label(*tab, &assets.mods))
        .collect();

    // Tab row scrolls so the active tab stays inside the nav bar.
    let tabs_left = PANEL_X + 10.0 + NAV_BUTTON + 10.0;
    let tabs_right = PANEL_X + PANEL_W - 10.0 - NAV_BUTTON - 10.0;
    let mut tab_x = Vec::with_capacity(cats.len());
    let mut cursor = 0.0;
    for label in &labels {
        tab_x.push(cursor);
        cursor += tab_width(label) + TAB_GAP;
    }
    let active_start = tab_x[active_tab];
    let active_end = active_start + tab_width(&labels[active_tab]);
    let viewport = tabs_right - tabs_left;
    let mut target_scroll = view.tab_scroll;
    if active_start < target_scroll {
        target_scroll = active_start;
    } else if active_end > target_scroll + viewport {
        target_scroll = active_end - viewport;
    }
    let dt = time.delta_secs().min(0.1);
    let eased = view.tab_scroll + (target_scroll - view.tab_scroll) * (1.0 - (-dt * 14.0).exp());
    let scroll_settled = (eased - target_scroll).abs() < 0.5;
    let new_scroll = if scroll_settled { target_scroll } else { eased };

    let signature = format!(
        "{selected}|{}|{new_scroll:.1}|{}",
        items.len(),
        items
            .iter()
            .map(|i| i.value.as_str())
            .collect::<Vec<_>>()
            .join("\u{1}")
    ) + items[selected].description.as_str();
    if signature == view.signature {
        return;
    }
    view.signature = signature;
    view.tab_scroll = new_scroll;

    for e in &dynamic {
        commands.entity(e).despawn();
    }
    let font = vcr_font(&assets.mods, &assets.asset_server);

    // Tabs.
    let tab_y = PANEL_Y + (NAV_H - TAB_H) * 0.5;
    for (i, label) in labels.iter().enumerate() {
        let x = tabs_left + tab_x[i] - view.tab_scroll;
        let w = tab_width(label);
        if x < tabs_left - 0.5 || x + w > tabs_right + 0.5 {
            continue;
        }
        let active = i == active_tab;
        let bg = if active { 0.25 } else { 0.05 };
        commands.spawn((
            rect_tl(x, tab_y, w, TAB_H, Z_CARD, Color::srgba(1.0, 1.0, 1.0, bg)),
            OptionsEntity,
            OptionsDynamic,
        ));
        if active {
            commands.spawn((
                rect_tl(x, tab_y + TAB_H - 3.0, w, 3.0, Z_TEXT, ACCENT_CYAN),
                OptionsEntity,
                OptionsDynamic,
            ));
        }
        commands.spawn((
            vcr_text(
                &font,
                label.to_uppercase(),
                TAB_FONT,
                Color::WHITE,
                Anchor::CENTER,
                Justify::Center,
                flx(x + w * 0.5, tab_y + TAB_H * 0.5, Z_TEXT),
            ),
            OptionsEntity,
            OptionsDynamic,
        ));
    }

    if let Some(footer) = mod_tab_footer(active_cat, &assets.mods) {
        commands.spawn((
            vcr_text(
                &font,
                footer,
                16.0,
                Color::srgba(1.0, 1.0, 1.0, 0.8),
                Anchor::BOTTOM_LEFT,
                Justify::Left,
                flx(PANEL_X, PANEL_Y - 6.0, Z_TEXT),
            ),
            OptionsEntity,
            OptionsDynamic,
        ));
    }

    // Option cards of the active category.
    let rows: Vec<(usize, &OptionsItem)> = items
        .iter()
        .enumerate()
        .filter(|(_, item)| item.tab() == active_cat)
        .collect();
    let list_x = PANEL_X + LIST_PAD;
    let list_w = PANEL_W - SIDEBAR_W - LIST_PAD * 2.0;
    let list_top = PANEL_Y + NAV_H + LIST_PAD;
    let list_bottom = PANEL_Y + PANEL_H - LIST_PAD;
    let window = ((list_bottom - list_top + CARD_GAP) / (CARD_H + CARD_GAP)).floor() as usize;
    let sel_in_cat = rows.iter().position(|(i, _)| *i == selected).unwrap_or(0);
    let start = list_window_start(rows.len(), sel_in_cat, window.max(1));
    for (slot, (index, item)) in rows.iter().skip(start).take(window).enumerate() {
        let y = list_top + slot as f32 * (CARD_H + CARD_GAP);
        let is_sel = *index == selected;
        let bg = if is_sel { 0.2 } else { 0.05 };
        commands.spawn((
            rect_tl(
                list_x,
                y,
                list_w,
                CARD_H,
                Z_CARD,
                Color::srgba(1.0, 1.0, 1.0, bg),
            ),
            OptionsEntity,
            OptionsDynamic,
        ));
        if is_sel {
            spawn_outline(
                &mut commands,
                list_x,
                y,
                list_w,
                CARD_H,
                Z_TEXT,
                Color::srgba(1.0, 1.0, 1.0, 0.5),
            );
        }
        commands.spawn((
            vcr_text(
                &font,
                item.label.clone(),
                22.0,
                Color::WHITE,
                Anchor::TOP_LEFT,
                Justify::Left,
                flx(list_x + 15.0, y + 10.0, Z_TEXT),
            ),
            OptionsEntity,
            OptionsDynamic,
        ));
        commands.spawn((
            vcr_text(
                &font,
                item.value.clone(),
                18.0,
                Color::srgba(1.0, 1.0, 1.0, 0.7),
                Anchor::TOP_LEFT,
                Justify::Left,
                flx(list_x + 15.0, y + 36.0, Z_TEXT),
            ),
            OptionsEntity,
            OptionsDynamic,
        ));
    }
    if rows.len() > window {
        // Thin scrollbar on the right edge of the list.
        let track_h = list_bottom - list_top;
        let thumb_h = (track_h * window as f32 / rows.len() as f32).max(24.0);
        let max_start = (rows.len() - window) as f32;
        let thumb_y = list_top + (track_h - thumb_h) * (start as f32 / max_start);
        commands.spawn((
            rect_tl(
                list_x + list_w + 6.0,
                thumb_y,
                6.0,
                thumb_h,
                Z_CARD,
                Color::srgba(1.0, 1.0, 1.0, 0.2),
            ),
            OptionsEntity,
            OptionsDynamic,
        ));
    }

    // Sidebar: value preview and description.
    let item = &items[selected];
    let side_x = PANEL_X + PANEL_W - SIDEBAR_W;
    let body_top = PANEL_Y + NAV_H;
    let desc_top = PANEL_Y + PANEL_H - DESC_H;
    let preview_mid = (body_top + desc_top) * 0.5;
    commands.spawn((
        vcr_text(
            &font,
            labels[active_tab].to_uppercase(),
            18.0,
            Color::srgba(1.0, 1.0, 1.0, 0.5),
            Anchor::CENTER,
            Justify::Center,
            flx(side_x + SIDEBAR_W * 0.5, preview_mid - 40.0, Z_TEXT),
        ),
        OptionsEntity,
        OptionsDynamic,
    ));
    commands.spawn((
        vcr_text(
            &font,
            format!("< {} >", item.value),
            32.0,
            Color::WHITE,
            Anchor::CENTER,
            Justify::Center,
            flx(side_x + SIDEBAR_W * 0.5, preview_mid + 5.0, Z_TEXT),
        ),
        TextBounds::from(Vec2::new(SIDEBAR_W - 40.0, 120.0)),
        OptionsEntity,
        OptionsDynamic,
    ));
    commands.spawn((
        vcr_text(
            &font,
            item.label.to_uppercase(),
            24.0,
            ACCENT_CYAN,
            Anchor::TOP_CENTER,
            Justify::Center,
            flx(side_x + SIDEBAR_W * 0.5, desc_top + 25.0, Z_TEXT),
        ),
        TextBounds::from(Vec2::new(SIDEBAR_W - 50.0, 60.0)),
        OptionsEntity,
        OptionsDynamic,
    ));
    commands.spawn((
        vcr_text(
            &font,
            item.description.clone(),
            16.0,
            Color::WHITE,
            Anchor::TOP_CENTER,
            Justify::Center,
            flx(side_x + SIDEBAR_W * 0.5, desc_top + 65.0, Z_TEXT),
        ),
        TextBounds::from(Vec2::new(SIDEBAR_W - 50.0, DESC_H - 75.0)),
        OptionsEntity,
        OptionsDynamic,
    ));
}

/// Panel, nav bar, sidebar backgrounds, scroll buttons and the key hint.
fn spawn_static(commands: &mut Commands, assets: &OptionsAssets) {
    let font = vcr_font(&assets.mods, &assets.asset_server);
    let edge = Color::srgba(1.0, 1.0, 1.0, 0.1);
    let parts = [
        // Dims the main menu behind the panel.
        (
            0.0,
            0.0,
            SCREEN_WIDTH,
            SCREEN_HEIGHT,
            Z_DIM,
            Color::srgba(0.0, 0.0, 0.0, 0.35),
        ),
        (
            PANEL_X,
            PANEL_Y,
            PANEL_W,
            PANEL_H,
            Z_PANEL,
            Color::srgba(0.0, 0.0, 0.0, 0.6),
        ),
        // Panel border.
        (PANEL_X, PANEL_Y, PANEL_W, 2.0, Z_PART, edge),
        (PANEL_X, PANEL_Y + PANEL_H - 2.0, PANEL_W, 2.0, Z_PART, edge),
        (PANEL_X, PANEL_Y, 2.0, PANEL_H, Z_PART, edge),
        (PANEL_X + PANEL_W - 2.0, PANEL_Y, 2.0, PANEL_H, Z_PART, edge),
        // Nav bar and its bottom border.
        (
            PANEL_X,
            PANEL_Y,
            PANEL_W,
            NAV_H,
            Z_PART,
            Color::srgba(0.0, 0.0, 0.0, 0.3),
        ),
        (PANEL_X, PANEL_Y + NAV_H - 2.0, PANEL_W, 2.0, Z_PART, edge),
        // Sidebar, its left border, and the description box.
        (
            PANEL_X + PANEL_W - SIDEBAR_W,
            PANEL_Y + NAV_H,
            SIDEBAR_W,
            PANEL_H - NAV_H,
            Z_PART,
            Color::srgba(0.0, 0.0, 0.0, 0.3),
        ),
        (
            PANEL_X + PANEL_W - SIDEBAR_W,
            PANEL_Y + NAV_H,
            2.0,
            PANEL_H - NAV_H,
            Z_PART,
            edge,
        ),
        (
            PANEL_X + PANEL_W - SIDEBAR_W,
            PANEL_Y + PANEL_H - DESC_H,
            SIDEBAR_W,
            DESC_H,
            Z_PART,
            Color::srgba(0.0, 0.0, 0.0, 0.6),
        ),
        (
            PANEL_X + PANEL_W - SIDEBAR_W,
            PANEL_Y + PANEL_H - DESC_H,
            SIDEBAR_W,
            2.0,
            Z_PART,
            edge,
        ),
    ];
    for (x, y, w, h, z, color) in parts {
        commands.spawn((rect_tl(x, y, w, h, z, color), OptionsEntity));
    }

    // "<" / ">" buttons at both ends of the tab row (Q / E).
    let button_y = PANEL_Y + (NAV_H - NAV_BUTTON) * 0.5;
    for (x, label) in [
        (PANEL_X + 10.0, "<"),
        (PANEL_X + PANEL_W - 10.0 - NAV_BUTTON, ">"),
    ] {
        commands.spawn((
            rect_tl(
                x,
                button_y,
                NAV_BUTTON,
                NAV_BUTTON,
                Z_CARD,
                Color::srgba(1.0, 1.0, 1.0, 0.1),
            ),
            OptionsEntity,
        ));
        commands.spawn((
            vcr_text(
                &font,
                label,
                20.0,
                Color::WHITE,
                Anchor::CENTER,
                Justify::Center,
                flx(x + NAV_BUTTON * 0.5, button_y + NAV_BUTTON * 0.5, Z_TEXT),
            ),
            OptionsEntity,
        ));
    }

    commands.spawn((
        vcr_text(
            &font,
            "[UP/DOWN] SELECT   [LEFT/RIGHT/ENTER] CHANGE   [Q/E] SECTION   [ESC] BACK",
            14.0,
            Color::srgba(1.0, 1.0, 1.0, 0.6),
            Anchor::BOTTOM_CENTER,
            Justify::Center,
            flx(SCREEN_WIDTH * 0.5, SCREEN_HEIGHT - 8.0, Z_TEXT),
        ),
        OptionsEntity,
    ));
}

/// Draws the Options sub-screen after the main menu has handled input.
pub struct OptionsMenuPlugin;

impl Plugin for OptionsMenuPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<OptionsView>().add_systems(
            Update,
            draw_options_system.after(super::main_menu::tick_main_menu_system),
        );
    }
}
