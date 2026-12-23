//! Global mod scripts on menu screens.
//!
//! V-Slice runs its modules in every state. Here the global scripts of each mod (`scripts/`,
//! `scripts/modules/`, `modules/`) also run on the title and main menu screens, but only
//! through the menu hooks (`on_state_change_end`, `on_menu_update`, `on_story_change`): a script
//! without them is never executed outside PlayState, so gameplay-only scripts are unaffected.
//! What the scripts change is kept in [`MenuScriptLook`], which the menu screens draw from.

use std::collections::HashMap;
use std::sync::Arc;

use bevy::prelude::*;

use crate::core::preferences::UserPreferences;
use crate::core::save::{GameSave, SavedScores};
use crate::mods::{ModRegistry, ModStore, ScriptScope};
use crate::scripting::ScriptHost;
use crate::scripting::api::{LogLevel, ScriptCommand, ScriptStateSnapshot};
use crate::scripting::events::{HookKind, ScriptEvent};
use crate::scripting::value::ScriptValue;

use super::main_menu::{MainMenuState, MainMenuSubScreen};
use super::menu_shared::{ActiveScene, AppScene};

/// Left watermark of the main menu unless a script replaces it.
pub(crate) const DEFAULT_WATERMARK: &str = "Heaven Engine (Friday Night Funkin')";

/// Menu hooks; a script needs one of them to run on menu screens.
const MENU_HOOKS: [HookKind; 8] = [
    HookKind::StateChangeEnd,
    HookKind::MenuUpdate,
    HookKind::StorySelectionChange,
    HookKind::FreeplayOpen,
    HookKind::FreeplaySelect,
    HookKind::FreeplayInstrumentals,
    HookKind::FreeplayConfirm,
    HookKind::FreeplayClose,
];

/// Label of the Freeplay instrumental selector unless a script replaces it
/// (`set_freeplay_text("instrumental", …)`).
pub(crate) const DEFAULT_INSTRUMENTAL_LABEL: &str = "INSTRUMENTAL";

/// A song a menu script asked to play with `load_song`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptSongLaunch {
    pub song_id: String,
    pub difficulty: Option<String>,
    pub variation: Option<String>,
    /// Alternate instrumental id; empty for the chart's own.
    pub instrumental: String,
}

/// One choice of the Freeplay instrumental selector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstrumentalChoice {
    /// Alternate instrumental id; empty for the chart's own.
    pub id: String,
    /// What the selector shows.
    pub name: String,
}

impl InstrumentalChoice {
    /// A choice named like V-Slice's `CapsuleOptionsMenu`: the id in title case, `Default`
    /// for the chart's own.
    pub fn of_id(id: &str) -> Self {
        let name = if id.is_empty() {
            "Default".to_string()
        } else {
            id.split(' ')
                .map(|word| {
                    let mut chars = word.chars();
                    chars.next().map_or_else(String::new, |first| {
                        first
                            .to_uppercase()
                            .chain(chars.flat_map(char::to_lowercase))
                            .collect()
                    })
                })
                .collect::<Vec<_>>()
                .join(" ")
        };
        Self {
            id: id.to_string(),
            name,
        }
    }

    /// The choices of `on_freeplay_instrumentals`' `e.instrumentals`: ids, or maps with `id`
    /// and an optional `name`. Entries of other kinds are skipped with a warning.
    pub fn list_from_script(value: &ScriptValue) -> Vec<Self> {
        let items: &[ScriptValue] = match value {
            ScriptValue::List(items) => items,
            ScriptValue::Map(map) if map.is_empty() => &[],
            other => {
                warn!(
                    "[menu scripts] e.instrumentals must be an array, got {}",
                    other.type_name()
                );
                return Vec::new();
            }
        };
        let mut out: Vec<Self> = Vec::new();
        for item in items {
            let choice = match item {
                ScriptValue::String(id) => Some(Self::of_id(id.trim())),
                ScriptValue::Map(map) => map.get("id").and_then(ScriptValue::as_str).map(|id| {
                    let mut choice = Self::of_id(id.trim());
                    if let Some(name) = map.get("name").and_then(ScriptValue::as_str) {
                        choice.name = name.to_string();
                    }
                    choice
                }),
                _ => None,
            };
            match choice {
                Some(choice) if !out.iter().any(|c| c.id == choice.id) => out.push(choice),
                Some(_) => {}
                None => warn!(
                    "[menu scripts] skipped an instrumental that is not an id or {{id, name}}: {}",
                    item.type_name()
                ),
            }
        }
        out
    }
}

/// The Freeplay chart being picked, as the Freeplay hooks describe it.
#[derive(Debug, Clone, Copy)]
pub(crate) struct FreeplayPick<'a> {
    pub(crate) song_id: &'a str,
    pub(crate) difficulty: &'a str,
    pub(crate) variation: &'a str,
    pub(crate) character: &'a str,
    /// Story level the song is listed under; empty when none.
    pub(crate) level: &'a str,
    pub(crate) random: bool,
}

impl FreeplayPick<'_> {
    fn event(&self, kind: HookKind) -> ScriptEvent {
        ScriptEvent::new(kind)
            .with_field("state", "freeplay".to_string())
            .with_field("song", self.song_id.to_string())
            .with_field("difficulty", self.difficulty.to_string())
            .with_field("variation", self.variation.to_string())
            .with_field("character", self.character.to_string())
            .with_field("level", self.level.to_string())
            .with_field("random", self.random)
    }
}

/// Script-spawned custom sprite in the Freeplay scene.
#[derive(Debug, Clone)]
pub struct FreeplayScriptSprite {
    pub path: String,
    pub x: f32,
    pub y: f32,
    pub scale: f32,
    pub z: f32,
}

/// Script-driven variation nametag image for a Story Mode level.
#[derive(Debug, Clone)]
pub struct StoryVariationNametag {
    pub asset_path: String,
    pub scale: [f32; 2],
    pub offsets: [f32; 2],
}

/// Script-driven overrides for a single Story Mode level (`levels/<id>.json`).
#[derive(Debug, Clone, Default)]
pub struct StoryLevelOverride {
    pub songs: Option<Vec<String>>,
    /// Names listed under "TRACKS" in place of the songs' names (V-Slice
    /// `Level.getSongDisplayNames`); the playlist is unchanged.
    pub tracks: Option<Vec<String>>,
    pub title: Option<String>,
    pub bg: Option<String>,
    pub name: Option<String>,
    pub prop_assets: HashMap<usize, String>,
    /// Custom variation selector arrows: `(atlas_path, idle_prefix, toggle_prefix)`.
    pub selector_arrows: Option<(String, String, String)>,
    /// Custom variation nametags keyed by lowercase variation id.
    pub variation_nametags: HashMap<String, StoryVariationNametag>,
}

/// Script-driven look of the menu screens. Survives leaving and re-entering the menus.
#[derive(Resource, Debug, Default)]
pub struct MenuScriptLook {
    /// `(level, difficulty)` (lowercase, `*` = any) to image path; `{diff}` is substituted.
    story_diff_images: HashMap<(String, String), String>,
    watermark: [Option<String>; 2],
    /// Main menu background and confirm flash background: image path and scale.
    menu_bg: [Option<(String, f32)>; 2],
    /// Sticker pack a menu script chose for the next sticker transition.
    sticker_pack: Option<String>,
    /// Freeplay lock state keyed by lowercase song id.
    pub freeplay_locked: HashMap<String, bool>,
    /// Freeplay sort priority keyed by lowercase song id (lower sorts first; default `0`).
    pub freeplay_order: HashMap<String, i32>,
    /// Story Mode sort priority keyed by lowercase level id (lower sorts first; default `0`).
    pub story_level_order: HashMap<String, i32>,
    /// Script-chosen Freeplay view (`"vslice"` or `"genesis"`).
    pub freeplay_view: Option<String>,
    /// Script-chosen Freeplay style id.
    pub freeplay_style: Option<String>,
    /// Script-chosen Freeplay stage background image path.
    pub freeplay_bg: Option<String>,
    /// Script-chosen Freeplay backing card hex color (`#RRGGBB`).
    pub freeplay_backing_color: Option<String>,
    /// Songs hidden from Freeplay by a menu script (lowercase song id -> hidden).
    pub freeplay_hidden: HashMap<String, bool>,
    /// Script text overrides for Freeplay (`"title"`, `"ost"`, `"hint"`, or `"capsule:<id>"`).
    pub freeplay_texts: HashMap<String, String>,
    /// Script-spawned custom Freeplay sprites keyed by tag.
    pub freeplay_sprites: HashMap<String, FreeplayScriptSprite>,
    /// Custom title screen background image path and uniform scale.
    pub title_bg: Option<(String, f32)>,
    /// Extra title intro text pairs appended before random selection.
    pub extra_intro_texts: Vec<[String; 2]>,
    /// Per-level Story Mode overrides keyed by lowercase level id.
    pub story_level_overrides: HashMap<String, StoryLevelOverride>,
    /// Per-level selectable Story Mode variations keyed by lowercase level id.
    pub story_level_variations: HashMap<String, Vec<String>>,
    /// A song a menu script asked to play (`load_song`), for the main menu to start.
    requested_launch: Option<ScriptSongLaunch>,
    /// Bumped on every change so screens know to refresh.
    pub generation: u64,
}

impl MenuScriptLook {
    /// Sticker pack a menu script chose (`set_sticker_pack`), if any.
    pub fn sticker_pack(&self) -> Option<&str> {
        self.sticker_pack.as_deref()
    }

    /// Locks or unlocks a Freeplay song by id.
    pub fn set_freeplay_locked(&mut self, song_id: &str, locked: bool) {
        self.freeplay_locked
            .insert(song_id.to_ascii_lowercase(), locked);
        self.generation = self.generation.wrapping_add(1);
    }

    /// Returns whether a Freeplay song is currently locked by a menu script.
    pub fn is_freeplay_locked(&self, song_id: &str) -> bool {
        self.freeplay_locked
            .get(&song_id.to_ascii_lowercase())
            .copied()
            .unwrap_or(false)
    }

    /// Sets the Freeplay sort priority of a song (lower values appear earlier; default `0`).
    pub fn set_freeplay_order(&mut self, song_id: &str, priority: i32) {
        self.freeplay_order
            .insert(song_id.to_ascii_lowercase(), priority);
        self.generation = self.generation.wrapping_add(1);
    }

    /// Returns the Freeplay sort priority of a song (`0` if unset).
    pub fn freeplay_priority(&self, song_id: &str) -> i32 {
        self.freeplay_order
            .get(&song_id.to_ascii_lowercase())
            .copied()
            .unwrap_or(0)
    }

    /// Sets the Story Mode sort priority of a level (lower values appear earlier; default `0`).
    pub fn set_story_level_order(&mut self, level_id: &str, priority: i32) {
        self.story_level_order
            .insert(level_id.to_ascii_lowercase(), priority);
        self.generation = self.generation.wrapping_add(1);
    }

    /// Returns the Story Mode sort priority of a level (`0` if unset).
    pub fn story_level_priority(&self, level_id: &str) -> i32 {
        self.story_level_order
            .get(&level_id.to_ascii_lowercase())
            .copied()
            .unwrap_or(0)
    }

    /// Returns whether a song is hidden in Freeplay by a menu script.
    pub fn is_freeplay_hidden(&self, song_id: &str) -> bool {
        self.freeplay_hidden
            .get(&song_id.to_ascii_lowercase())
            .copied()
            .unwrap_or(false)
    }

    /// Returns a script-supplied Freeplay text override (`"title"`, `"ost"`, `"hint"`,
    /// or `"capsule:<song_id>"`).
    pub fn freeplay_text(&self, slot: &str) -> Option<&str> {
        self.freeplay_texts
            .get(&slot.to_ascii_lowercase())
            .map(String::as_str)
    }

    /// Text shown instead of the rating of `song_id`'s `difficulty` chart (engine id, such as
    /// `erect` or `pico-hard`): slot `rating:<song>:<difficulty>`, else `rating:<song>`.
    pub fn freeplay_rating_text(&self, song_id: &str, difficulty: &str) -> Option<&str> {
        self.freeplay_text(&format!("rating:{song_id}:{difficulty}"))
            .or_else(|| self.freeplay_text(&format!("rating:{song_id}")))
    }

    /// Takes the song a menu script asked to play, if any.
    pub fn take_requested_launch(&mut self) -> Option<ScriptSongLaunch> {
        self.requested_launch.take()
    }

    /// Sets (or clears when `path` is empty) the title screen background image and scale.
    pub fn set_title_bg(&mut self, path: &str, scale: f32) {
        self.title_bg = (!path.is_empty()).then(|| (path.to_string(), scale));
        self.generation = self.generation.wrapping_add(1);
    }

    /// Appends extra `[line1, line2]` pairs to the title intro text candidates.
    /// Adds intro text pairs; a pair already added is skipped, so a script that adds its
    /// texts each time a menu is entered does not repeat them.
    pub fn add_intro_texts(&mut self, pairs: Vec<[String; 2]>) {
        let before = self.extra_intro_texts.len();
        for pair in pairs {
            if !self.extra_intro_texts.contains(&pair) {
                self.extra_intro_texts.push(pair);
            }
        }
        if self.extra_intro_texts.len() != before {
            self.generation = self.generation.wrapping_add(1);
        }
    }

    /// Overrides the song playlist of a Story Mode level (empty clears the override).
    pub fn set_story_level_songs(&mut self, level_id: &str, songs: Vec<String>) {
        let entry = self
            .story_level_overrides
            .entry(level_id.to_ascii_lowercase())
            .or_default();
        entry.songs = (!songs.is_empty()).then_some(songs);
        self.generation = self.generation.wrapping_add(1);
    }

    /// Overrides the names a Story Mode level lists under "TRACKS" without changing its
    /// playlist (an empty list clears the override).
    pub fn set_story_level_tracks(&mut self, level_id: &str, tracks: Vec<String>) {
        let entry = self
            .story_level_overrides
            .entry(level_id.to_ascii_lowercase())
            .or_default();
        entry.tracks = (!tracks.is_empty()).then_some(tracks);
        self.generation = self.generation.wrapping_add(1);
    }

    /// Overrides the title image path of a Story Mode level (empty clears the override).
    pub fn set_story_level_title(&mut self, level_id: &str, title: &str) {
        let entry = self
            .story_level_overrides
            .entry(level_id.to_ascii_lowercase())
            .or_default();
        entry.title = (!title.is_empty()).then(|| title.to_string());
        self.generation = self.generation.wrapping_add(1);
    }

    /// Overrides the background hex color (`#RRGGBB`) of a Story Mode level (empty clears).
    pub fn set_story_level_bg(&mut self, level_id: &str, hex: &str) {
        let entry = self
            .story_level_overrides
            .entry(level_id.to_ascii_lowercase())
            .or_default();
        entry.bg = (!hex.is_empty()).then(|| hex.to_string());
        self.generation = self.generation.wrapping_add(1);
    }

    /// Overrides the display name shown in the Story Mode header (empty clears the override).
    pub fn set_story_level_name(&mut self, level_id: &str, name: &str) {
        let entry = self
            .story_level_overrides
            .entry(level_id.to_ascii_lowercase())
            .or_default();
        entry.name = (!name.is_empty()).then(|| name.to_string());
        self.generation = self.generation.wrapping_add(1);
    }

    /// Overrides the asset path of a Story Mode level prop slot (empty removes the override).
    pub fn set_story_level_prop(&mut self, level_id: &str, index: usize, asset_path: &str) {
        let entry = self
            .story_level_overrides
            .entry(level_id.to_ascii_lowercase())
            .or_default();
        if asset_path.is_empty() {
            entry.prop_assets.remove(&index);
        } else {
            entry.prop_assets.insert(index, asset_path.to_string());
        }
        self.generation = self.generation.wrapping_add(1);
    }

    /// Sets custom variation selector arrows for a Story Mode level (empty `atlas_path` clears).
    pub fn set_story_selector_arrows(
        &mut self,
        level_id: &str,
        atlas_path: &str,
        idle_prefix: &str,
        toggle_prefix: &str,
    ) {
        let entry = self
            .story_level_overrides
            .entry(level_id.to_ascii_lowercase())
            .or_default();
        entry.selector_arrows = (!atlas_path.is_empty()).then(|| {
            (
                atlas_path.to_string(),
                idle_prefix.to_string(),
                toggle_prefix.to_string(),
            )
        });
        self.generation = self.generation.wrapping_add(1);
    }

    /// Sets a custom variation nametag image for `(level_id, variation)` (empty `asset_path` removes).
    pub fn set_story_variation_nametag(
        &mut self,
        level_id: &str,
        variation: &str,
        asset_path: &str,
        scale: [f32; 2],
        offsets: [f32; 2],
    ) {
        let entry = self
            .story_level_overrides
            .entry(level_id.to_ascii_lowercase())
            .or_default();
        let var_key = variation.to_ascii_lowercase();
        if asset_path.is_empty() {
            entry.variation_nametags.remove(&var_key);
        } else {
            entry.variation_nametags.insert(
                var_key,
                StoryVariationNametag {
                    asset_path: asset_path.to_string(),
                    scale,
                    offsets,
                },
            );
        }
        self.generation = self.generation.wrapping_add(1);
    }

    /// Returns the custom variation nametag registered for `(level_id, variation)`, if any.
    pub fn story_variation_nametag(
        &self,
        level_id: &str,
        variation: &str,
    ) -> Option<&StoryVariationNametag> {
        self.story_level_overrides
            .get(&level_id.to_ascii_lowercase())?
            .variation_nametags
            .get(&variation.to_ascii_lowercase())
    }

    /// Returns any script overrides registered for `level_id`.
    pub fn story_level_override(&self, level_id: &str) -> Option<&StoryLevelOverride> {
        self.story_level_overrides
            .get(&level_id.to_ascii_lowercase())
    }

    /// Sets the selectable variations for a Story Mode level (empty clears the list).
    pub fn set_story_level_variations(&mut self, level_id: &str, variations: Vec<String>) {
        let key = level_id.to_ascii_lowercase();
        if variations.is_empty() {
            self.story_level_variations.remove(&key);
        } else {
            self.story_level_variations.insert(key, variations);
        }
        self.generation = self.generation.wrapping_add(1);
    }

    /// Returns the selectable variations registered for `level_id`, if any.
    pub fn story_level_variations(&self, level_id: &str) -> Option<&[String]> {
        self.story_level_variations
            .get(&level_id.to_ascii_lowercase())
            .map(Vec::as_slice)
    }

    /// Applies a menu command; returns `false` for commands that are not menu commands.
    pub fn apply(&mut self, cmd: &ScriptCommand) -> bool {
        match cmd {
            ScriptCommand::LoadSong {
                song_id,
                difficulty,
                variation,
                instrumental,
            } => {
                self.requested_launch = Some(ScriptSongLaunch {
                    song_id: song_id.trim().to_string(),
                    difficulty: difficulty.clone(),
                    variation: variation.clone(),
                    instrumental: instrumental.clone().unwrap_or_default(),
                });
                return true;
            }
            ScriptCommand::SetStoryDiffImage {
                level,
                difficulty,
                path,
            } => {
                let key = (level.to_ascii_lowercase(), difficulty.to_ascii_lowercase());
                if path.is_empty() {
                    self.story_diff_images.remove(&key);
                } else {
                    self.story_diff_images.insert(key, path.clone());
                }
            }
            ScriptCommand::SetWatermarkText { right, text } => {
                self.watermark[usize::from(*right)] = Some(text.clone());
            }
            ScriptCommand::SetMenuBg { flash, path, scale } => {
                self.menu_bg[usize::from(*flash)] =
                    (!path.is_empty()).then(|| (path.clone(), *scale));
            }
            ScriptCommand::SetStickerPack(id) => {
                self.sticker_pack = (!id.is_empty()).then(|| id.clone());
            }
            ScriptCommand::SetFreeplayLocked { song_id, locked } => {
                self.set_freeplay_locked(song_id, *locked);
                return true;
            }
            ScriptCommand::SetFreeplayOrder { song_id, priority } => {
                self.set_freeplay_order(song_id, *priority);
                return true;
            }
            ScriptCommand::SetStoryLevelOrder { level_id, priority } => {
                self.set_story_level_order(level_id, *priority);
                return true;
            }
            ScriptCommand::SetFreeplayView(view) => {
                self.freeplay_view = (!view.is_empty()).then(|| view.clone());
                self.generation = self.generation.wrapping_add(1);
                return true;
            }
            ScriptCommand::SetFreeplayStyle(style) => {
                self.freeplay_style = (!style.is_empty()).then(|| style.clone());
                self.generation = self.generation.wrapping_add(1);
                return true;
            }
            ScriptCommand::SetFreeplayBg(path) => {
                self.freeplay_bg = (!path.is_empty()).then(|| path.clone());
                self.generation = self.generation.wrapping_add(1);
                return true;
            }
            ScriptCommand::SetFreeplayBackingColor(hex) => {
                self.freeplay_backing_color = (!hex.is_empty()).then(|| hex.clone());
                self.generation = self.generation.wrapping_add(1);
                return true;
            }
            ScriptCommand::SetFreeplayHidden { song_id, hidden } => {
                self.freeplay_hidden
                    .insert(song_id.to_ascii_lowercase(), *hidden);
                self.generation = self.generation.wrapping_add(1);
                return true;
            }
            ScriptCommand::SetFreeplayText { slot, text } => {
                let key = slot.to_ascii_lowercase();
                // Freeplay reads these every frame: changing them must not rebuild the screen.
                let live =
                    key.starts_with("rating:") || key.starts_with("card:") || key == "instrumental";
                let changed = if text.is_empty() {
                    self.freeplay_texts.remove(&key).is_some()
                } else {
                    self.freeplay_texts.insert(key, text.clone()).as_ref() != Some(text)
                };
                if changed && !live {
                    self.generation = self.generation.wrapping_add(1);
                }
                return true;
            }
            ScriptCommand::SpawnFreeplaySprite {
                tag,
                path,
                x,
                y,
                scale,
                z,
            } => {
                if path.is_empty() {
                    self.freeplay_sprites.remove(tag);
                } else {
                    self.freeplay_sprites.insert(
                        tag.clone(),
                        FreeplayScriptSprite {
                            path: path.clone(),
                            x: *x,
                            y: *y,
                            scale: *scale,
                            z: *z,
                        },
                    );
                }
                self.generation = self.generation.wrapping_add(1);
                return true;
            }
            ScriptCommand::SetTitleBg { path, scale } => {
                self.set_title_bg(path, *scale);
                return true;
            }
            ScriptCommand::AddIntroTexts(pairs) => {
                self.add_intro_texts(pairs.clone());
                return true;
            }
            ScriptCommand::SetStoryLevelSongs { level_id, songs } => {
                self.set_story_level_songs(level_id, songs.clone());
                return true;
            }
            ScriptCommand::SetStoryLevelTracks { level_id, tracks } => {
                self.set_story_level_tracks(level_id, tracks.clone());
                return true;
            }
            ScriptCommand::SetStoryLevelTitle { level_id, title } => {
                self.set_story_level_title(level_id, title);
                return true;
            }
            ScriptCommand::SetStoryLevelBg { level_id, hex } => {
                self.set_story_level_bg(level_id, hex);
                return true;
            }
            ScriptCommand::SetStoryLevelName { level_id, name } => {
                self.set_story_level_name(level_id, name);
                return true;
            }
            ScriptCommand::SetStoryLevelProp {
                level_id,
                index,
                asset_path,
            } => {
                self.set_story_level_prop(level_id, *index, asset_path);
                return true;
            }
            ScriptCommand::SetStoryLevelVariations {
                level_id,
                variations,
            } => {
                self.set_story_level_variations(level_id, variations.clone());
                return true;
            }
            ScriptCommand::SetStorySelectorArrows {
                level_id,
                atlas_path,
                idle_prefix,
                toggle_prefix,
            } => {
                self.set_story_selector_arrows(level_id, atlas_path, idle_prefix, toggle_prefix);
                return true;
            }
            ScriptCommand::SetStoryVariationNametag {
                level_id,
                variation,
                asset_path,
                scale,
                offsets,
            } => {
                self.set_story_variation_nametag(level_id, variation, asset_path, *scale, *offsets);
                return true;
            }
            _ => return false,
        }
        self.generation = self.generation.wrapping_add(1);
        true
    }

    /// Image for the Story Mode difficulty `difficulty` of `level`, if a script set one. The
    /// most specific entry wins: exact, then any difficulty of the level, then any level.
    pub fn story_diff_image(&self, level: &str, difficulty: &str) -> Option<String> {
        let level = level.to_ascii_lowercase();
        let diff = difficulty.to_ascii_lowercase();
        [
            (level.clone(), diff.clone()),
            (level, "*".to_string()),
            ("*".to_string(), diff.clone()),
            ("*".to_string(), "*".to_string()),
        ]
        .iter()
        .find_map(|key| self.story_diff_images.get(key))
        .map(|path| path.replace("{diff}", &diff))
    }

    /// Text of the left (`right == false`) or right watermark.
    pub fn watermark_text(&self, right: bool) -> &str {
        match &self.watermark[usize::from(right)] {
            Some(text) => text,
            None if right => "",
            None => DEFAULT_WATERMARK,
        }
    }

    /// Script background of the main menu (`flash == false`) or of its confirm flash.
    pub fn menu_bg(&self, flash: bool) -> Option<(&str, f32)> {
        self.menu_bg[usize::from(flash)]
            .as_ref()
            .map(|(path, scale)| (path.as_str(), *scale))
    }
}

/// What happened on the menu screens this frame, for [`run_menu_hooks`].
#[derive(Debug, Clone, Copy)]
pub struct MenuFrame<'a> {
    pub state: &'a str,
    /// The screen opened this frame.
    pub entered: bool,
    /// Story Mode level id and difficulty, while Story Mode is open.
    pub story: Option<(&'a str, &'a str)>,
    /// Selected Story Mode variation while Story Mode is open.
    pub story_variation: &'a str,
    pub story_changed: bool,
    pub dt_s: f64,
    /// The results screen's values, while it is open.
    pub results: Option<&'a crate::ui::results::ResultsSummary>,
}

/// Dispatches the menu hooks of one frame and returns the commands the scripts queued.
pub fn run_menu_hooks(
    host: &mut ScriptHost,
    registry: &ModRegistry,
    store: &mut ModStore,
    look: &MenuScriptLook,
    frame: MenuFrame<'_>,
) -> Vec<ScriptCommand> {
    let (story_level, story_difficulty) = frame.story.unwrap_or_default();
    let snapshot = ScriptStateSnapshot {
        menu_state: frame.state.to_string(),
        story_level: story_level.to_string(),
        story_difficulty: story_difficulty.to_string(),
        story_variation: frame.story_variation.to_string(),
        watermark_text: [
            look.watermark_text(false).to_string(),
            look.watermark_text(true).to_string(),
        ],
        dt_s: frame.dt_s,
        ..ScriptStateSnapshot::default()
    };
    let mut ctx = host.make_context(snapshot, registry, store);

    if frame.entered {
        let mut ev =
            ScriptEvent::new(HookKind::StateChangeEnd).with_field("state", frame.state.to_string());
        if let Some(results) = frame.results {
            ev = with_results_fields(ev, results);
        }
        host.dispatch(&HookKind::StateChangeEnd, &mut ev, &mut ctx);
    }
    if frame.story_changed
        && let Some((level, diff)) = frame.story
    {
        let mut ev = ScriptEvent::new(HookKind::StorySelectionChange)
            .with_field("level", level.to_string())
            .with_field("difficulty", diff.to_string())
            .with_field("variation", frame.story_variation.to_string());
        host.dispatch(&HookKind::StorySelectionChange, &mut ev, &mut ctx);
    }
    if host.has_hook_listeners(&HookKind::MenuUpdate) {
        let mut ev = ScriptEvent::new(HookKind::MenuUpdate)
            .with_field("dt", frame.dt_s)
            .with_field("elapsed", frame.dt_s)
            .with_field("state", frame.state.to_string());
        host.dispatch(&HookKind::MenuUpdate, &mut ev, &mut ctx);
    }
    host.tick_timers_and_tweens(frame.dt_s, &mut ctx);

    let mut ctx = host.finalize_context(ctx, store);
    std::mem::take(&mut ctx.commands)
}

/// The results screen's values as `on_state_change_end` fields.
fn with_results_fields(ev: ScriptEvent, r: &crate::ui::results::ResultsSummary) -> ScriptEvent {
    let t = &r.params.tallies;
    ev.with_field("rank", crate::ui::results::data::rank_script_id(r.rank))
        .with_field("score", r.params.score)
        .with_field("clear_percent", i64::from(r.clear_percent))
        .with_field("song", r.params.song_id.clone())
        .with_field("difficulty", r.params.difficulty.clone())
        .with_field("variation", r.params.variation.clone())
        .with_field("character", r.character.clone())
        .with_field("story_mode", r.params.story_mode)
        .with_field("sick", i64::from(t.sick))
        .with_field("good", i64::from(t.good))
        .with_field("bad", i64::from(t.bad))
        .with_field("shit", i64::from(t.shit))
        .with_field("missed", i64::from(t.missed))
        .with_field("max_combo", i64::from(t.max_combo))
        .with_field("total_notes", i64::from(t.total_notes))
}

/// Name of the open menu screen as scripts see it, or `None` outside the menus.
pub(crate) fn menu_state_name(app_scene: &AppScene, menu: &MainMenuState) -> Option<&'static str> {
    match app_scene.current {
        ActiveScene::Title => Some("title"),
        ActiveScene::Play => None,
        ActiveScene::Results => Some("results"),
        ActiveScene::MainMenu if !menu.active => None,
        ActiveScene::MainMenu => Some(match menu.sub_screen {
            MainMenuSubScreen::Root => "main_menu",
            MainMenuSubScreen::StorySelect => "story_menu",
            MainMenuSubScreen::FreeplaySelect => "freeplay",
            MainMenuSubScreen::Options | MainMenuSubScreen::ControllerSetup => "options",
            MainMenuSubScreen::Credits => "credits",
            MainMenuSubScreen::CharacterSelect => "character_select",
        }),
    }
}

/// Script host of the menu screens, created the first time a menu opens.
#[derive(Resource, Default)]
pub struct MenuScriptRuntime {
    host: Option<ScriptHost>,
    has_menu_hooks: bool,
    last_state: Option<&'static str>,
    last_story: Option<(String, String, String)>,
    /// Song, difficulty, variation, character and level of the last Freeplay selection.
    last_freeplay: Option<(String, String, String, String, String)>,
}

impl MenuScriptRuntime {
    /// Runs `on_freeplay_instrumentals` for the chart being confirmed and returns the
    /// instrumentals to choose from: the chart's own (`""`) and its alternates `alt_ids`,
    /// as scripts left them. With one choice there is nothing to ask.
    pub(crate) fn dispatch_freeplay_instrumentals(
        &mut self,
        mods: &ModRegistry,
        store: &mut ModStore,
        look: &mut MenuScriptLook,
        pick: &FreeplayPick<'_>,
        alt_ids: &[String],
    ) -> Vec<InstrumentalChoice> {
        let defaults: Vec<InstrumentalChoice> = std::iter::once("")
            .chain(alt_ids.iter().map(String::as_str))
            .map(InstrumentalChoice::of_id)
            .collect();
        let Some(host) = self.host.as_mut() else {
            return defaults;
        };
        if !host.has_hook_listeners(&HookKind::FreeplayInstrumentals) {
            return defaults;
        }
        let ids: Vec<ScriptValue> = defaults
            .iter()
            .map(|c| ScriptValue::String(c.id.clone()))
            .collect();
        let mut ev = pick
            .event(HookKind::FreeplayInstrumentals)
            .with_field("instrumentals", ScriptValue::List(ids));
        let mut ctx = host.make_context(freeplay_snapshot(look), mods, store);
        host.dispatch(&HookKind::FreeplayInstrumentals, &mut ev, &mut ctx);
        let ctx = host.finalize_context(ctx, store);
        for cmd in ctx.commands {
            let _ = look.apply(&cmd);
        }
        ev.get("instrumentals")
            .map_or(defaults, InstrumentalChoice::list_from_script)
    }

    /// Dispatches the cancelable `on_freeplay_confirm` hook before launching a Freeplay song
    /// with `instrumental`. Returns `true` if a script canceled the launch.
    pub(crate) fn dispatch_freeplay_confirm(
        &mut self,
        mods: &ModRegistry,
        store: &mut ModStore,
        look: &mut MenuScriptLook,
        pick: &FreeplayPick<'_>,
        instrumental: &str,
    ) -> bool {
        let Some(host) = self.host.as_mut() else {
            return false;
        };
        if !host.has_hook_listeners(&HookKind::FreeplayConfirm) {
            return false;
        }
        let mut ctx = host.make_context(freeplay_snapshot(look), mods, store);
        let mut ev = pick
            .event(HookKind::FreeplayConfirm)
            .with_field("instrumental", instrumental.to_string());
        host.dispatch(&HookKind::FreeplayConfirm, &mut ev, &mut ctx);
        let canceled = ev.canceled;
        let ctx = host.finalize_context(ctx, store);
        for cmd in ctx.commands {
            let _ = look.apply(&cmd);
        }
        canceled
    }

    /// The menu script host, once a menu screen created it.
    pub(crate) fn host_mut(&mut self) -> Option<&mut ScriptHost> {
        self.host.as_mut()
    }

    /// A runtime that runs `host`'s scripts on the menus.
    #[cfg(test)]
    pub(crate) fn with_host(host: ScriptHost) -> Self {
        Self {
            host: Some(host),
            has_menu_hooks: true,
            ..Self::default()
        }
    }
}

/// Snapshot the Freeplay hooks run with.
fn freeplay_snapshot(look: &MenuScriptLook) -> ScriptStateSnapshot {
    ScriptStateSnapshot {
        menu_state: "freeplay".to_string(),
        watermark_text: [
            look.watermark_text(false).to_string(),
            look.watermark_text(true).to_string(),
        ],
        ..ScriptStateSnapshot::default()
    }
}

/// Hands the saved scores to the menu and song script hosts (`song_beaten`, `level_beaten`)
/// when the save changes or a host has none yet.
pub(crate) fn sync_script_save_scores(
    save: Option<Res<GameSave>>,
    mut shared: Local<Option<Arc<SavedScores>>>,
    play_host: Option<ResMut<ScriptHost>>,
    mut runtime: ResMut<MenuScriptRuntime>,
) {
    let Some(save) = save else {
        return;
    };
    if save.is_changed() || shared.is_none() {
        *shared = Some(Arc::new(save.scores().clone()));
    }
    let Some(scores) = shared.as_ref() else {
        return;
    };
    let stale = |host: &ScriptHost| host.save_scores().is_none_or(|s| !Arc::ptr_eq(s, scores));
    if let Some(mut host) = play_host
        && stale(&host)
    {
        host.set_save_scores(Arc::clone(scores));
    }
    if let Some(host) = runtime.host_mut().filter(|h| stale(h)) {
        host.set_save_scores(Arc::clone(scores));
    }
}

fn load_menu_host(mods: &ModRegistry, preferences: Option<&UserPreferences>) -> ScriptHost {
    let prefs = preferences
        .cloned()
        .unwrap_or_else(UserPreferences::in_memory);
    let mut host = ScriptHost::with_registry_and_preferences(mods.clone(), prefs);
    let globals: Vec<_> = mods
        .scripts_for_context("", None, &[], &[], &[])
        .into_iter()
        .filter(|s| matches!(s.scope, ScriptScope::Global))
        .collect();
    host.load_discovered(&globals);
    for err in &host.compile_errors {
        warn!("[menu scripts] {err}");
    }
    host
}

#[allow(clippy::too_many_arguments)] // Bevy system: one parameter per resource it reads.
pub(crate) fn tick_menu_scripts_system(
    time: Res<Time>,
    mods: Res<ModRegistry>,
    app_scene: Res<AppScene>,
    menu: Res<MainMenuState>,
    preferences: Option<Res<UserPreferences>>,
    store: Option<ResMut<ModStore>>,
    mut runtime: ResMut<MenuScriptRuntime>,
    mut look: ResMut<MenuScriptLook>,
    freeplay_model: Option<Res<crate::ui::freeplay::FreeplayModel>>,
    mut discord_rpc: Option<ResMut<crate::core::discord_rpc::DiscordRpcState>>,
    results: Option<Res<crate::ui::results::ResultsScreen>>,
) {
    let Some(state) = menu_state_name(&app_scene, &menu) else {
        runtime.last_state = None;
        runtime.last_story = None;
        runtime.last_freeplay = None;
        return;
    };
    if runtime.host.is_none() {
        let host = load_menu_host(&mods, preferences.as_deref());
        runtime.has_menu_hooks = MENU_HOOKS.iter().any(|h| host.has_hook_listeners(h));
        runtime.host = Some(host);
    }
    if !runtime.has_menu_hooks {
        return;
    }

    let prev_state = runtime.last_state;
    let entered = prev_state != Some(state);
    runtime.last_state = Some(state);
    let freeplay_char = freeplay_model
        .as_deref()
        .map_or("bf", |m| m.character_id.as_str());
    let random_selected = freeplay_model.as_deref().is_some_and(|m| {
        m.random_selected && m.view_mode == crate::ui::freeplay::FreeplayViewMode::VSlice
    });
    let freeplay_key = (state == "freeplay").then(|| {
        // The Random capsule has no song.
        let song = menu.songs.get(menu.song_idx).filter(|_| !random_selected);
        (
            song.map_or_else(String::new, |s| s.id.clone()),
            menu.freeplay_diff().to_string(),
            song.map_or_else(|| "default".to_string(), |s| s.variation.clone()),
            freeplay_char.to_string(),
            song.and_then(|s| s.level_id.clone()).unwrap_or_default(),
        )
    });
    let freeplay_entered = state == "freeplay" && entered;
    let freeplay_closed = prev_state == Some("freeplay") && state != "freeplay";
    let prev_freeplay = runtime.last_freeplay.clone();
    let freeplay_changed = freeplay_key.is_some() && prev_freeplay != freeplay_key;
    runtime.last_freeplay = freeplay_key.clone();
    let story = (state == "story_menu").then(|| menu.story_selection());
    let story_variation = if state == "story_menu" {
        menu.story_variation()
    } else {
        "default"
    };
    let story_key = story.map(|(level, diff)| {
        (
            level.to_string(),
            diff.to_string(),
            story_variation.to_string(),
        )
    });
    let story_changed = story_key.is_some() && runtime.last_story != story_key;
    runtime.last_story = story_key;

    let mut fallback_store = ModStore::default();
    let store_ref: &mut ModStore = match store {
        Some(s) => s.into_inner(),
        None => &mut fallback_store,
    };
    let Some(host) = runtime.host.as_mut() else {
        return;
    };
    let frame = MenuFrame {
        state,
        entered,
        story,
        story_variation,
        story_changed,
        dt_s: f64::from(time.delta_secs().min(0.1)),
        results: results.as_deref().and_then(|r| r.summary()),
    };
    let mut commands = run_menu_hooks(host, &mods, store_ref, &look, frame);
    if freeplay_entered || freeplay_changed || freeplay_closed {
        let snapshot = ScriptStateSnapshot {
            menu_state: state.to_string(),
            watermark_text: [
                look.watermark_text(false).to_string(),
                look.watermark_text(true).to_string(),
            ],
            dt_s: f64::from(time.delta_secs().min(0.1)),
            ..ScriptStateSnapshot::default()
        };
        let mut ctx = host.make_context(snapshot, &mods, store_ref);
        if freeplay_closed && host.has_hook_listeners(&HookKind::FreeplayClose) {
            let (song, diff, variation, ch, level) = prev_freeplay.unwrap_or_default();
            let mut ev = ScriptEvent::new(HookKind::FreeplayClose)
                .with_field("state", "freeplay".to_string())
                .with_field("song", song)
                .with_field("difficulty", diff)
                .with_field("variation", variation)
                .with_field("character", ch)
                .with_field("level", level);
            host.dispatch(&HookKind::FreeplayClose, &mut ev, &mut ctx);
        }
        if freeplay_entered && host.has_hook_listeners(&HookKind::FreeplayOpen) {
            let mut ev = ScriptEvent::new(HookKind::FreeplayOpen)
                .with_field("state", "freeplay".to_string())
                .with_field("character", freeplay_char.to_string());
            host.dispatch(&HookKind::FreeplayOpen, &mut ev, &mut ctx);
        }
        if freeplay_changed
            && host.has_hook_listeners(&HookKind::FreeplaySelect)
            && let Some((song, diff, variation, ch, level)) = freeplay_key
        {
            let mut ev = ScriptEvent::new(HookKind::FreeplaySelect)
                .with_field("state", "freeplay".to_string())
                .with_field("song", song)
                .with_field("difficulty", diff)
                .with_field("variation", variation)
                .with_field("character", ch)
                .with_field("level", level)
                .with_field("random", random_selected);
            host.dispatch(&HookKind::FreeplaySelect, &mut ev, &mut ctx);
        }
        let mut ctx = host.finalize_context(ctx, store_ref);
        commands.append(&mut ctx.commands);
    }
    for cmd in commands {
        if look.apply(&cmd) {
            continue;
        }
        if let Some(rpc) = discord_rpc.as_deref_mut()
            && rpc.apply_script_command(&cmd, app_scene.current)
        {
            continue;
        }
        if let ScriptCommand::Log {
            level,
            mod_id,
            message,
        } = cmd
        {
            match level {
                LogLevel::Info => info!("[mod:{mod_id}] {message}"),
                LogLevel::Warn => warn!("[mod:{mod_id}] {message}"),
                LogLevel::Error => error!("[mod:{mod_id}] {message}"),
            }
        }
        // Gameplay commands have no target on menu screens.
    }
    // Only the main menu starts songs; a request from another screen does not wait for it.
    if app_scene.current != ActiveScene::MainMenu
        && let Some(launch) = look.take_requested_launch()
    {
        warn!(
            "[menu scripts] load_song(\"{}\") ignored: songs start from the main menu screens",
            launch.song_id
        );
    }
}

/// Runs global mod scripts on menu screens.
pub struct MenuScriptsPlugin;

impl Plugin for MenuScriptsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MenuScriptRuntime>()
            .init_resource::<MenuScriptLook>()
            .add_systems(
                Update,
                (
                    sync_script_save_scores.before(super::main_menu::tick_main_menu_system),
                    tick_menu_scripts_system
                        .after(super::main_menu::tick_main_menu_system)
                        .after(super::results::ResultsSystems),
                ),
            );
    }
}
