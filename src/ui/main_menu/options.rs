//! The options list: its items per platform, categories and what each action changes.

use super::*;
use crate::core::preferences::ModPrefKind;

const KEYBIND_LANE_NAMES: [&str; 4] = ["Left", "Down", "Up", "Right"];
const KEYBIND_ROW_HELP: &str = "[Enter] Rebind Primary  [Right] Rebind Alt  [Backspace] Clear Alt";

/// A mod's key preference (`mod_pref_key`) waiting for a key in the Options menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModKeyRebind {
    pub mod_id: String,
    pub key: String,
    /// 0 primary, 1 alternate.
    pub slot: usize,
}

/// What changing an Options row does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum OptionsAction {
    /// Steps the core setting with this canonical registry key.
    Setting(&'static str),
    /// Starts rebinding this note lane (`noteKeybinds`).
    KeybindLane(usize),
    ResetKeybinds,
    /// Session-only playtest toggles kept in `AppScene::options`.
    SessionBotplay,
    SessionPractice,
    /// Opens the controller setup screen.
    ControllerSetup,
    /// Steps a mod-registered preference.
    ModPref {
        mod_id: String,
        key: String,
    },
}

/// One selectable row of the Options screen (rendering-independent model).
#[derive(Debug, Clone)]
pub(crate) struct OptionsItem {
    pub(crate) category: SettingCategory,
    pub(crate) label: String,
    pub(crate) value: String,
    pub(crate) description: String,
    pub(crate) action: OptionsAction,
}

/// The tab an Options row is listed under: its category, and under Mods the mod that
/// registered it (each mod gets its own tab, as V-Slice mods add their own options page).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct OptionsTab<'a> {
    pub(crate) category: SettingCategory,
    pub(crate) mod_id: Option<&'a str>,
}

impl OptionsItem {
    pub(crate) fn tab(&self) -> OptionsTab<'_> {
        let mod_id = match (&self.category, &self.action) {
            (SettingCategory::Mods, OptionsAction::ModPref { mod_id, .. }) => Some(mod_id.as_str()),
            _ => None,
        };
        OptionsTab {
            category: self.category,
            mod_id,
        }
    }
}

/// Builds the Options rows from the settings registry for the current platform defaults, grouped
/// by category in `SettingCategory::ALL` order, plus session toggles (Gameplay) and mod
/// preferences (Mods).
#[cfg(test)]
pub(crate) fn build_options_items(
    app_scene: &AppScene,
    prefs: Option<&UserPreferences>,
) -> Vec<OptionsItem> {
    build_options_items_for_caps(app_scene, prefs, DeviceCapabilities::default())
}

/// Builds the Options rows filtered for explicit [`DeviceCapabilities`].
pub(crate) fn build_options_items_for_caps(
    app_scene: &AppScene,
    prefs: Option<&UserPreferences>,
    caps: DeviceCapabilities,
) -> Vec<OptionsItem> {
    let snap = prefs.map(UserPreferences::snapshot).unwrap_or_default();
    let ov = |key: &str| {
        if prefs.is_some_and(|p| p.is_overridden(key)) {
            " *"
        } else {
            ""
        }
    };
    let on_off = |b: bool| if b { "ON" } else { "OFF" };
    let mut items = Vec::new();
    for category in SettingCategory::ALL {
        for def in category.visible_settings(caps) {
            if let SettingKind::Keybinds { lanes } = def.kind {
                for lane in 0..lanes {
                    let name = KEYBIND_LANE_NAMES.get(lane).copied().unwrap_or("Lane");
                    items.push(OptionsItem {
                        category,
                        label: format!("Keybind: {name}"),
                        value: snap.format_note_keybind_lane(lane),
                        description: KEYBIND_ROW_HELP.into(),
                        action: OptionsAction::KeybindLane(lane),
                    });
                }
                items.push(OptionsItem {
                    category,
                    label: "Reset Keybinds".into(),
                    value: "[Enter]".into(),
                    description: "Restore default note keybinds (A/S/W/D + Arrow keys).".into(),
                    action: OptionsAction::ResetKeybinds,
                });
                continue;
            }
            let mut description = match def.apply {
                SettingApply::Restart => format!("{} Applies on next launch.", def.description),
                SettingApply::Live | SettingApply::NextLoad => def.description.to_string(),
            };
            if matches!(def.key, "audioBufferMs" | "compensateOutputLatency") {
                description.push_str(
                    &match crate::core::audio::backend::measured_output_latency_ms() {
                        Some(ms) => format!(" Current output latency: {ms:.0} ms."),
                        None => " No audio device is open.".to_string(),
                    },
                );
            }
            items.push(OptionsItem {
                category,
                label: def.label.into(),
                value: format!("{}{}", def.format_value(&def.get(&snap)), ov(def.key)),
                description,
                action: OptionsAction::Setting(def.key),
            });
        }
        match category {
            SettingCategory::Controls => {
                items.push(OptionsItem {
                    category,
                    label: "Controller Setup".into(),
                    value: "[Enter]".into(),
                    description: "Xbox controller: live button map, bindings and device.".into(),
                    action: OptionsAction::ControllerSetup,
                });
                push_mod_pref_items(&mut items, category, prefs, true);
            }
            SettingCategory::Gameplay => {
                items.push(OptionsItem {
                    category,
                    label: "Botplay (Session)".into(),
                    value: on_off(app_scene.options.botplay).into(),
                    description: "Let the CPU play notes automatically this session.".into(),
                    action: OptionsAction::SessionBotplay,
                });
                items.push(OptionsItem {
                    category,
                    label: "Practice Mode (Session)".into(),
                    value: on_off(app_scene.options.practice_mode).into(),
                    description: "Prevent Game Over on 0 HP this session.".into(),
                    action: OptionsAction::SessionPractice,
                });
            }
            SettingCategory::Mods => {
                push_mod_pref_items(&mut items, category, prefs, false);
            }
            _ => {}
        }
    }
    items
}

/// Rows for the mods' registered preferences: the key bindings (`keys`, shown under
/// Controls next to the note keybinds, labelled with their mod) or every other kind (shown
/// under Mods, grouped by mod for its tab).
fn push_mod_pref_items(
    items: &mut Vec<OptionsItem>,
    category: SettingCategory,
    prefs: Option<&UserPreferences>,
    keys: bool,
) {
    let Some(p) = prefs else { return };
    let mut defs = p.mod_pref_defs();
    // Stable: each mod's rows stay in registration order.
    defs.sort_by(|a, b| a.mod_id.cmp(&b.mod_id));
    for def in defs {
        if (def.kind == ModPrefKind::Key) != keys {
            continue;
        }
        let val = p
            .get_mod_pref(&def.mod_id, &def.key)
            .unwrap_or_else(|| def.default_value.clone());
        let star = if p.is_mod_pref_overridden(&def.mod_id, &def.key) {
            " *"
        } else {
            ""
        };
        let mut description = if def.description.is_empty() {
            format!("Custom preference from mod '{}'.", def.mod_id)
        } else {
            def.description.clone()
        };
        if keys {
            description = format!("{description}  {KEYBIND_ROW_HELP}");
        }
        items.push(OptionsItem {
            category,
            label: if keys {
                format!("[{}] {}", def.mod_id, def.label)
            } else {
                def.label.clone()
            },
            value: format!("{}{}", def.format_display(&val), star),
            description,
            action: OptionsAction::ModPref {
                mod_id: def.mod_id,
                key: def.key,
            },
        });
    }
}

/// Options rows as displayed: [`build_options_items`] with the keybind row being captured
/// replaced by its "press a key" prompt.
#[cfg(test)]
pub(crate) fn display_options_items(
    rebinding_key: Option<(usize, usize)>,
    app_scene: &AppScene,
    prefs: Option<&UserPreferences>,
) -> Vec<OptionsItem> {
    display_options_items_for_caps(
        rebinding_key,
        None,
        app_scene,
        prefs,
        DeviceCapabilities::default(),
    )
}

/// Options rows as displayed, filtered for live [`DeviceCapabilities`].
pub(crate) fn display_options_items_for_caps(
    rebinding_key: Option<(usize, usize)>,
    rebinding_mod_key: Option<&ModKeyRebind>,
    app_scene: &AppScene,
    prefs: Option<&UserPreferences>,
    caps: DeviceCapabilities,
) -> Vec<OptionsItem> {
    let mut items = build_options_items_for_caps(app_scene, prefs, caps);
    if let Some((lane, slot)) = rebinding_key
        && let Some(item) = items
            .iter_mut()
            .find(|item| item.action == OptionsAction::KeybindLane(lane))
    {
        let slot_label = if slot == 0 { "PRIMARY" } else { "ALT" };
        item.value = format!("[PRESS KEY FOR {slot_label}...]");
        item.description = "Press any key to bind, or [Esc] to cancel.".into();
    }
    if let Some(rebind) = rebinding_mod_key
        && let Some(item) = items.iter_mut().find(|item| {
            matches!(&item.action, OptionsAction::ModPref { mod_id, key }
                if *mod_id == rebind.mod_id && *key == rebind.key)
        })
    {
        let slot_label = if rebind.slot == 0 { "PRIMARY" } else { "ALT" };
        item.value = format!("[PRESS KEY FOR {slot_label}...]");
        item.description = "Press any key to bind, or [Esc] to cancel.".into();
    }
    items
}

/// Index of the first row of the category before (`dir < 0`) or after the selected row's
/// category, wrapping around.
pub(crate) fn options_category_jump(items: &[OptionsItem], selected: usize, dir: i32) -> usize {
    let Some(current) = items.get(selected).map(OptionsItem::tab) else {
        return 0;
    };
    let mut starts: Vec<(usize, OptionsTab<'_>)> = Vec::new();
    for (i, item) in items.iter().enumerate() {
        if starts.last().is_none_or(|(_, c)| *c != item.tab()) {
            starts.push((i, item.tab()));
        }
    }
    let pos = starts.iter().position(|(_, c)| *c == current).unwrap_or(0) as i32;
    let next = (pos + dir).rem_euclid(starts.len().max(1) as i32) as usize;
    starts.get(next).map_or(0, |(i, _)| *i)
}

pub(super) fn apply_option_action(
    action: &OptionsAction,
    dir: i32,
    app_scene: &mut AppScene,
    prefs: Option<&UserPreferences>,
) {
    match action {
        OptionsAction::Setting(key) => {
            if let Some(p) = prefs {
                let _ = p.step_saved(key, dir);
            }
        }
        // Handled in the Options input code (they change sub-screen / start a capture).
        OptionsAction::KeybindLane(_) | OptionsAction::ControllerSetup => {}
        OptionsAction::ResetKeybinds => {
            if let Some(p) = prefs {
                p.reset_note_keybinds();
            }
        }
        OptionsAction::SessionBotplay => app_scene.options.botplay = !app_scene.options.botplay,
        OptionsAction::SessionPractice => {
            app_scene.options.practice_mode = !app_scene.options.practice_mode;
        }
        OptionsAction::ModPref { mod_id, key } => {
            if let Some(p) = prefs {
                p.step_mod_pref(mod_id, key, dir);
            }
        }
    }
}
