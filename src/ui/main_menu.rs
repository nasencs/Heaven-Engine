use bevy::prelude::*;
use bevy::sprite::Anchor;
use bevy::text::Justify;
use serde::Deserialize;

use crate::animations::{AnimationController, BaseAnimationData};
use crate::core::missing_assets::report_missing;
use crate::core::preferences::UserPreferences;
use crate::core::preferences::registry::{
    DeviceCapabilities, SettingApply, SettingCategory, SettingKind,
};
use crate::input::{Action, Controls};
use crate::mods::ModRegistry;
use crate::play::song::difficulty::{
    canonical_difficulty, compare_difficulties, unsupported_difficulty_message,
};
use crate::play::song::{resolve_chart_file, song_difficulty_charts};
use crate::ui::freeplay_data::FreeplayChart;
use crate::utils::constants::{FONT_VCR_OSD_MONO, SCREEN_HEIGHT, SCREEN_WIDTH};
use crate::utils::ecs::set_atlas_index;

use super::menu_shared::{
    ActiveScene, AppScene, MenuReturnScreen, MenuSharedState, PendingSongLaunch,
    load_sparrow_sprite, play_menu_sfx,
};

const MENU_BG_PATH: &str = "ui/main-menu/menu-bg.png";
const MENU_MAGENTA_PATH: &str = "ui/main-menu/menu-bg-magenta.png";
const MENU_DESAT_PATH: &str = "ui/main-menu/menu-desat.png";
const FREAKY_MENU_PATH: &str = "ui/main-menu/freaky-menu/freaky-menu.ogg";
pub(crate) const SCROLL_SFX_PATH: &str = "ui/main-menu/scroll-menu.ogg";
pub(crate) const CONFIRM_SFX_PATH: &str = "ui/main-menu/confirm-menu.ogg";
pub(crate) const CANCEL_SFX_PATH: &str = "ui/main-menu/cancel-menu.ogg";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MainMenuSubScreen {
    #[default]
    Root,
    StorySelect,
    FreeplaySelect,
    Options,
    /// Options > Controls > Controller Setup (drawn by `ui::controller_setup`).
    ControllerSetup,
    Credits,
    /// Drawn and driven by `ui::char_select`; opened from the V-Slice Freeplay.
    CharacterSelect,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct LevelData {
    name: String,
    songs: Vec<String>,
    #[serde(rename = "titleAsset")]
    title_asset: String,
    background: String,
    props: Vec<LevelPropData>,
    capsule: Option<LevelCapsuleData>,
}

/// `capsule` of a story level: the label its songs' Freeplay capsules show.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct LevelCapsuleData {
    name: Option<String>,
    offsets: Option<[f32; 2]>,
}

/// The week label of a Freeplay capsule (V-Slice `SongMenuItem.weekText`).
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct CapsuleLabel {
    /// Empty for songs outside every level.
    pub(crate) text: String,
    /// Subtracted from the label's position.
    pub(crate) offsets: [f32; 2],
}

impl CapsuleLabel {
    fn of_level(id: &str, capsule: Option<LevelCapsuleData>) -> Self {
        let capsule = capsule.unwrap_or_default();
        Self {
            text: capsule.name.unwrap_or_else(|| spaced_level_id(id)),
            offsets: capsule.offsets.unwrap_or_default(),
        }
    }
}

/// V-Slice `SongMenuItem.checkWeek`: a level id with a space before each capital and between
/// letters and digits (`bonusWeek2` is `bonus Week 2`).
pub(crate) fn spaced_level_id(id: &str) -> String {
    let mut out = String::new();
    let mut previous: Option<char> = None;
    for c in id.chars() {
        if let Some(p) = previous
            && ((!p.is_uppercase() && c.is_uppercase()) || p.is_ascii_digit() != c.is_ascii_digit())
            && !p.is_whitespace()
            && !c.is_whitespace()
        {
            out.push(' ');
        }
        out.push(c);
        previous = Some(c);
    }
    out
}

/// One character prop of a story level (`props` in `ui/story-mode/levels/<id>.json`).
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub(crate) struct LevelPropData {
    #[serde(rename = "assetPath")]
    pub(crate) asset_path: String,
    pub(crate) scale: Option<f32>,
    pub(crate) offsets: [f32; 2],
    #[serde(rename = "danceEvery")]
    pub(crate) dance_every: Option<f32>,
    pub(crate) animations: Vec<BaseAnimationData>,
}

#[derive(Debug, Clone)]
pub(crate) struct StoryWeekEntry {
    /// Level id (file stem of `ui/story-mode/levels/<id>.json`).
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) songs: Vec<String>,
    /// Display names of `songs` (`songName` from each chart's `meta.json`).
    pub(crate) track_names: Vec<String>,
    /// Title image path without extension (`titleAsset`).
    pub(crate) title_asset: String,
    /// Week colour (`background`, `#RRGGBB`).
    pub(crate) background: String,
    pub(crate) props: Vec<LevelPropData>,
    /// Label of this level's songs in Freeplay.
    pub(crate) capsule: CapsuleLabel,
    /// Difficulties Story Mode offers for this level (see [`level_difficulties`]).
    pub(crate) difficulties: Vec<String>,
}

#[derive(Debug, Clone)]
pub(crate) struct FreeplaySongEntry {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) difficulties: Vec<String>,
    pub(crate) variation: String,
    /// Colour of the week the song belongs to (tints the Freeplay background).
    pub(crate) color: String,
    /// Label of the week the song belongs to.
    pub(crate) week_label: CapsuleLabel,
    /// Every chart of the song, easiest first; `difficulties` lists their ids.
    pub(crate) charts: Vec<FreeplayChart>,
}

/// Difficulties offered by Story Mode, in selector order.
pub(crate) const STORY_DIFFICULTIES: [&str; 3] = ["easy", "normal", "hard"];
/// Seconds the selected Story Mode week flashes before the song starts.
pub(crate) const STORY_CONFIRM_S: f32 = 1.5;
/// Seconds the selected Freeplay song flickers before the song starts.
pub(crate) const FREEPLAY_CONFIRM_S: f32 = 1.1;
/// Fade to black after the confirm flash.
const CONFIRM_FADE_S: f32 = 0.35;
/// The same fade in the V-Slice Freeplay (`funnyCam.fade`).
const VSLICE_CONFIRM_FADE_S: f32 = 0.2;

#[derive(Component)]
pub struct MainMenuEntity;

#[derive(Component)]
pub struct MainMenuBg(pub f32);

#[derive(Component)]
pub struct MainMenuMagentaBg;

/// Bottom-corner watermark text (V-Slice `leftWatermarkText`/`rightWatermarkText`).
#[derive(Component)]
pub struct MainMenuWatermark {
    pub right: bool,
}

#[derive(Component)]
pub struct MainMenuItemVisual {
    pub index: usize,
    pub base_y_world: f32,
}

#[derive(Component)]
pub struct MainMenuSubOverlay;

#[derive(Component)]
pub struct MainMenuOverlayText;

#[derive(Resource)]
pub struct MainMenuState {
    pub active: bool,
    pub remembered_index: usize,
    pub selected_index: usize,
    pub interacting: bool,
    pub flicker_timer_s: f32,
    pub flicker_accum_s: f32,
    pub magenta_visible: bool,
    pub fade_out_timer_s: f32,
    pub cam_follow_y: f32,
    pub cam_current_y: f32,
    pub sub_screen: MainMenuSubScreen,
    pub weeks: Vec<StoryWeekEntry>,
    pub week_idx: usize,
    /// Selected Story Mode difficulty id; kept across weeks that have it.
    pub story_difficulty: String,
    /// Selected Story Mode variation id (defaults to `"default"`).
    pub selected_story_variation: String,
    pub songs: Vec<FreeplaySongEntry>,
    pub song_idx: usize,
    /// Every difficulty found in Freeplay songs (lowercase); one is selected for all songs.
    pub freeplay_diffs: Vec<String>,
    pub freeplay_diff_idx: usize,
    pub options_idx: usize,
    pub rebinding_key: Option<(usize, usize)>,
    pub overlay_dirty: bool,
    /// Seconds left of the confirm flash before `pending_confirm` launches.
    pub confirm_timer_s: f32,
    /// How long the running confirm flash lasts in all.
    pub confirm_total_s: f32,
    /// Fade to black that follows it.
    pub confirm_fade_s: f32,
    pub pending_confirm: Option<(PendingSongLaunch, MenuReturnScreen)>,
    /// The V-Slice Freeplay intro or exit runs: Freeplay takes no input and the main menu
    /// stays drawn behind it (V-Slice opens Freeplay as a sub-state over the main menu).
    pub freeplay_busy: bool,
    /// The V-Slice Freeplay is sliding out and uncovers this menu.
    pub freeplay_leaving: bool,
    /// The V-Slice Freeplay is fully open: nothing of this menu may show around it.
    pub freeplay_covers: bool,
    /// Back was pressed in the V-Slice Freeplay; the view plays its exit and then returns
    /// to the root menu.
    pub freeplay_back_requested: bool,
    /// Screen to open once the black wipe covers this one; input is ignored until then.
    pub pending_sub_screen: Option<MainMenuSubScreen>,
}

impl Default for MainMenuState {
    fn default() -> Self {
        Self {
            active: false,
            remembered_index: 0,
            selected_index: 0,
            interacting: false,
            flicker_timer_s: 0.0,
            flicker_accum_s: 0.0,
            magenta_visible: false,
            fade_out_timer_s: 0.0,
            cam_follow_y: 0.0,
            cam_current_y: 0.0,
            sub_screen: MainMenuSubScreen::Root,
            weeks: Vec::new(),
            week_idx: 0,
            story_difficulty: "normal".to_string(),
            selected_story_variation: "default".to_string(),
            songs: Vec::new(),
            song_idx: 0,
            freeplay_diffs: Vec::new(),
            freeplay_diff_idx: 0,
            options_idx: 0,
            rebinding_key: None,
            overlay_dirty: false,
            confirm_timer_s: 0.0,
            confirm_total_s: 0.0,
            confirm_fade_s: CONFIRM_FADE_S,
            pending_confirm: None,
            freeplay_busy: false,
            freeplay_leaving: false,
            freeplay_covers: false,
            freeplay_back_requested: false,
            pending_sub_screen: None,
        }
    }
}

impl MainMenuState {
    /// Level id and difficulty selected in Story Mode.
    pub(crate) fn story_selection(&self) -> (&str, &str) {
        let level = self.weeks.get(self.week_idx).map_or("", |w| w.id.as_str());
        (level, self.story_diff())
    }

    /// Selected Story Mode variation id (never empty; defaults to `"default"`).
    pub(crate) fn story_variation(&self) -> &str {
        if self.selected_story_variation.is_empty() {
            "default"
        } else {
            &self.selected_story_variation
        }
    }

    /// Resets `selected_story_variation` to the selected week's first registered variation, or
    /// `"default"` if none are registered.
    pub(crate) fn reset_story_variation(
        &mut self,
        look: Option<&super::menu_scripts::MenuScriptLook>,
    ) {
        let first = self
            .weeks
            .get(self.week_idx)
            .and_then(|w| look.and_then(|l| l.story_level_variations(&w.id)))
            .and_then(|vars| vars.first())
            .map(String::as_str)
            .unwrap_or("default");
        self.selected_story_variation = first.to_string();
    }

    /// Cycles `selected_story_variation` within the selected week's registered variations when
    /// it has more than one. Returns `true` if the variation changed.
    pub(crate) fn cycle_story_variation(
        &mut self,
        look: Option<&super::menu_scripts::MenuScriptLook>,
    ) -> bool {
        let Some(week) = self.weeks.get(self.week_idx) else {
            return false;
        };
        let Some(vars) = look.and_then(|l| l.story_level_variations(&week.id)) else {
            return false;
        };
        if vars.len() <= 1 {
            return false;
        }
        let cur_idx = vars
            .iter()
            .position(|v| v.eq_ignore_ascii_case(self.story_variation()))
            .unwrap_or(0);
        let next = &vars[(cur_idx + 1) % vars.len()];
        self.selected_story_variation = next.clone();
        true
    }

    /// Difficulty selected in Freeplay (lowercase).
    pub(crate) fn freeplay_diff(&self) -> &str {
        self.freeplay_diffs
            .get(self.freeplay_diff_idx)
            .map_or("normal", String::as_str)
    }

    /// Indexes of the Freeplay songs that have the selected difficulty (all songs if none has it).
    pub(crate) fn freeplay_visible(&self) -> Vec<usize> {
        let diff = self.freeplay_diff();
        let visible: Vec<usize> = self
            .songs
            .iter()
            .enumerate()
            .filter(|(_, s)| s.difficulties.iter().any(|d| d == diff))
            .map(|(i, _)| i)
            .collect();
        if visible.is_empty() {
            (0..self.songs.len()).collect()
        } else {
            visible
        }
    }

    /// Indexes of the visible Freeplay songs (excluding script-hidden ones), stably sorted by
    /// `(look.freeplay_priority(&song.id), original_index)`.
    pub(crate) fn freeplay_visible_sorted(
        &self,
        look: &super::menu_scripts::MenuScriptLook,
    ) -> Vec<usize> {
        let mut visible: Vec<usize> = self
            .freeplay_visible()
            .into_iter()
            .filter(|&i| !look.is_freeplay_hidden(&self.songs[i].id))
            .collect();
        visible.sort_by_key(|&i| (look.freeplay_priority(&self.songs[i].id), i));
        visible
    }

    /// Keeps `song_idx` on a visible song after the difficulty filter changed.
    fn clamp_freeplay_selection(&mut self) {
        let visible = self.freeplay_visible();
        if !visible.contains(&self.song_idx) {
            self.song_idx = visible.first().copied().unwrap_or(0);
        }
    }

    /// Difficulties the selected Story Mode week offers.
    pub(crate) fn story_difficulties(&self) -> &[String] {
        self.weeks
            .get(self.week_idx)
            .map_or(&[][..], |w| w.difficulties.as_slice())
    }

    /// Story Mode difficulty (lowercase): the selected one when the week has it, else the
    /// week's last one.
    pub(crate) fn story_diff(&self) -> &str {
        let diffs = self.story_difficulties();
        if diffs.is_empty() || diffs.contains(&self.story_difficulty) {
            return &self.story_difficulty;
        }
        diffs.last().map_or("normal", String::as_str)
    }

    /// Difficulty a Story Mode launch plays: [`Self::story_diff`] with the selected variation's
    /// prefix (`pico-hard`), which is also the key the level score is saved under.
    pub(crate) fn story_launch_difficulty(&self) -> String {
        let variation = self.story_variation();
        let base_diff = self.story_diff();
        if variation != "default" && !base_diff.starts_with(&format!("{variation}-")) {
            format!("{variation}-{base_diff}")
        } else {
            base_diff.to_string()
        }
    }

    /// Moves the Story Mode difficulty by `step` within the week's own list, wrapping; a week
    /// with one difficulty cannot change it. Returns whether the selection changed.
    pub(crate) fn step_story_difficulty(&mut self, step: isize) -> bool {
        let diffs = self.story_difficulties();
        let current = self.story_diff();
        let Some(idx) = diffs.iter().position(|d| d == current) else {
            return false;
        };
        let n = diffs.len() as isize;
        let next = (idx as isize + step).rem_euclid(n) as usize;
        let Some(next) = diffs.get(next).cloned() else {
            return false;
        };
        let changed = next != current;
        self.story_difficulty = next;
        changed
    }

    /// Adopts the difficulty the newly selected week shows, so it is kept from then on.
    pub(crate) fn settle_story_difficulty(&mut self) {
        self.story_difficulty = self.story_diff().to_string();
    }

    /// True while a selection flashes before the song starts.
    fn start_confirm(
        &mut self,
        launch: PendingSongLaunch,
        back_to: MenuReturnScreen,
        flash_s: f32,
        fade_s: f32,
    ) {
        self.pending_confirm = Some((launch, back_to));
        self.confirm_timer_s = flash_s;
        self.confirm_total_s = flash_s;
        self.confirm_fade_s = fade_s;
    }

    pub(crate) fn confirming(&self) -> bool {
        self.confirm_timer_s > 0.0
    }
}

/// Union of the songs' difficulties: easy, normal and hard first, then the rest sorted.
pub(crate) fn collect_freeplay_difficulties(songs: &[FreeplaySongEntry]) -> Vec<String> {
    let mut out: Vec<String> = STORY_DIFFICULTIES
        .iter()
        .map(|d| (*d).to_string())
        .collect();
    let mut extra: Vec<String> = songs
        .iter()
        .flat_map(|s| s.difficulties.iter().cloned())
        .filter(|d| !out.contains(d))
        .collect();
    extra.sort_by(|a, b| compare_difficulties(a, b));
    extra.dedup();
    out.extend(extra);
    out
}

/// `songName` from a song's `meta.json`, or the id when it has none.
pub(crate) fn song_display_name(mods: &ModRegistry, id: &str) -> String {
    mods.read_to_string_merged(&format!("gameplay/songs/{id}/chart/meta.json"))
        .ok()
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
        .and_then(|v| {
            v.get("songName")
                .and_then(|n| n.as_str())
                .map(str::to_string)
        })
        .unwrap_or_else(|| id.to_string())
}

const MENU_ITEM_DEFS: [(&str, &str, &str); 5] = [
    ("storymode", "ui/main-menu/items/story-mode", "storymode"),
    ("freeplay", "ui/main-menu/items/freeplay", "freeplay"),
    ("merch", "ui/main-menu/items/merch", "merch"),
    ("options", "ui/main-menu/items/options", "options"),
    ("credits", "ui/main-menu/items/credits", "credits"),
];

/// Engine difficulties among a song's meta keys (lowercase). Other keys cannot be played and
/// are reported in the log.
fn engine_difficulties<'a>(
    song_id: &str,
    keys: impl IntoIterator<Item = &'a String>,
) -> Vec<String> {
    let mut out = Vec::new();
    for key in keys {
        match canonical_difficulty(key) {
            Some(id) if !out.contains(&id) => out.push(id),
            Some(_) => {}
            None => warn!(
                "song '{song_id}': ignoring difficulty '{key}': {}",
                unsupported_difficulty_message(key)
            ),
        }
    }
    out
}

/// Engine difficulties in a song's `chart/meta.json`; `None` when it cannot be read.
fn song_meta_difficulties(mods: &ModRegistry, id: &str) -> Option<Vec<String>> {
    let raw = mods
        .read_to_string_merged(&format!("gameplay/songs/{id}/chart/meta.json"))
        .ok()?;
    let val = serde_json::from_str::<serde_json::Value>(&raw).ok()?;
    let obj = val.get("difficulties")?.as_object()?;
    Some(engine_difficulties(id, obj.keys()))
}

/// Story Mode difficulties of a level from its songs' difficulties: those of the first readable
/// song that every other readable song also has, limited to easy, normal and hard in that order
/// (variation-prefixed keys like `pico-hard`, `erect` and `nightmare` are not offered).
/// `normal` when none is left.
pub(crate) fn level_difficulties(songs: &[Option<Vec<String>>]) -> Vec<String> {
    let mut readable = songs.iter().flatten();
    let Some(first) = readable.next() else {
        return vec!["normal".to_string()];
    };
    let rest: Vec<&Vec<String>> = readable.collect();
    let out: Vec<String> = STORY_DIFFICULTIES
        .iter()
        .filter(|d| first.iter().any(|f| f == *d))
        .filter(|d| rest.iter().all(|song| song.iter().any(|s| s == *d)))
        .map(|d| (*d).to_string())
        .collect();
    if out.is_empty() {
        vec!["normal".to_string()]
    } else {
        out
    }
}

fn load_story_weeks(mods: &ModRegistry) -> Vec<StoryWeekEntry> {
    let ordered_ids = [
        "tutorial", "week1", "week2", "week3", "week4", "week5", "week6", "week7", "weekend1",
        "sserafim",
    ];
    let mut candidate_ids: Vec<String> = ordered_ids.iter().map(|s| (*s).to_string()).collect();
    for file in mods.list_dir("ui/story-mode/levels") {
        if let Some(stem) = file.strip_suffix(".json")
            && !candidate_ids.iter().any(|existing| existing == stem)
        {
            candidate_ids.push(stem.to_string());
        }
    }
    let mut out = Vec::new();
    for id in candidate_ids {
        let rel = format!("ui/story-mode/levels/{id}.json");
        if let Ok(raw) = mods.read_to_string_merged(&rel)
            && let Ok(parsed) = serde_json::from_str::<LevelData>(&raw)
            && !parsed.songs.is_empty()
        {
            let track_names = parsed
                .songs
                .iter()
                .map(|s| song_display_name(mods, s))
                .collect();
            let song_diffs: Vec<Option<Vec<String>>> = parsed
                .songs
                .iter()
                .map(|s| song_meta_difficulties(mods, s))
                .collect();
            out.push(StoryWeekEntry {
                id: id.clone(),
                name: if parsed.name.is_empty() {
                    id.to_uppercase()
                } else {
                    parsed.name
                },
                songs: parsed.songs,
                track_names,
                title_asset: if parsed.title_asset.is_empty() {
                    format!("ui/story-mode/levels/{id}")
                } else {
                    parsed.title_asset
                },
                background: parsed.background,
                props: parsed.props,
                capsule: CapsuleLabel::of_level(&id, parsed.capsule),
                difficulties: level_difficulties(&song_diffs),
            });
        }
    }
    if out.is_empty() {
        let songs: Vec<String> = ["bopeebo", "fresh", "dadbattle"]
            .iter()
            .map(|s| (*s).to_string())
            .collect();
        out.push(StoryWeekEntry {
            id: "week1".to_string(),
            name: "DADDY DEAREST".to_string(),
            track_names: songs.iter().map(|s| song_display_name(mods, s)).collect(),
            songs,
            title_asset: "ui/story-mode/levels/week1".to_string(),
            background: String::new(),
            props: Vec::new(),
            capsule: CapsuleLabel::of_level("week1", None),
            difficulties: STORY_DIFFICULTIES
                .iter()
                .map(|d| (*d).to_string())
                .collect(),
        });
    }
    out
}

/// Freeplay songs: week songs first in week order (taking the week colour), then every other
/// song folder.
fn load_freeplay_songs(mods: &ModRegistry, weeks: &[StoryWeekEntry]) -> Vec<FreeplaySongEntry> {
    let mut entries = Vec::new();
    let all_dirs: Vec<String> = mods
        .list_dir("gameplay/songs")
        .into_iter()
        .filter(|id| mods.resolve_dir(&format!("gameplay/songs/{id}")).is_some())
        .collect();
    let mut dirs: Vec<(String, String, CapsuleLabel)> = Vec::new();
    for week in weeks {
        for song in &week.songs {
            if all_dirs.contains(song) && !dirs.iter().any(|(id, ..)| id == song) {
                dirs.push((song.clone(), week.background.clone(), week.capsule.clone()));
            }
        }
    }
    for id in all_dirs {
        if !dirs.iter().any(|(existing, ..)| *existing == id) {
            dirs.push((id, String::new(), CapsuleLabel::default()));
        }
    }
    for (id, color, week_label) in dirs {
        let meta_rel = format!("gameplay/songs/{id}/chart/meta.json");
        let mut display = id.clone();
        let mut charts = Vec::new();
        if let Ok(raw) = mods.read_to_string_merged(&meta_rel)
            && let Ok(song_charts) = song_difficulty_charts(&id, &raw)
        {
            if let Some(first) = song_charts.charts.first() {
                display = first.chart.song_name.clone();
            }
            if !song_charts.problems.is_empty() {
                let path = resolve_chart_file(mods, &id, "meta.json")
                    .map_or(meta_rel.clone(), |p| mods.to_asset_server_path(&p));
                report_missing(path, song_charts.problems.join("; "));
            }
            charts = song_charts
                .charts
                .iter()
                .map(FreeplayChart::from_chart)
                .collect();
        }
        let mut diffs: Vec<String> = charts.iter().map(|c| c.difficulty.clone()).collect();
        if diffs.is_empty() {
            diffs = vec!["easy".to_string(), "normal".to_string(), "hard".to_string()];
        }
        entries.push(FreeplaySongEntry {
            id,
            name: display,
            difficulties: diffs,
            variation: "default".to_string(),
            color,
            week_label,
            charts,
        });
    }
    entries
}

fn cleanup_main_menu(
    commands: &mut Commands,
    menu: &mut MainMenuState,
    entities: &Query<Entity, With<MainMenuEntity>>,
) {
    for ent in entities {
        commands.entity(ent).despawn();
    }
    menu.active = false;
    menu.interacting = false;
    menu.flicker_timer_s = 0.0;
    menu.fade_out_timer_s = 0.0;
    menu.magenta_visible = false;
    menu.sub_screen = MainMenuSubScreen::Root;
    menu.confirm_timer_s = 0.0;
    menu.pending_confirm = None;
    menu.pending_sub_screen = None;
}

fn spawn_main_menu_root(
    commands: &mut Commands,
    mods: &ModRegistry,
    asset_server: &AssetServer,
    layouts: &mut Assets<TextureAtlasLayout>,
    menu: &mut MainMenuState,
    shared: &mut MenuSharedState,
) {
    // Back from a song, Freeplay opens in silence until its own preview starts.
    if menu.sub_screen != MainMenuSubScreen::FreeplaySelect {
        shared.ensure_menu_music(commands, mods, asset_server, FREAKY_MENU_PATH, 0.0, false);
    }

    for sprite in super::sprite_fx::pipeline_warm_up_sprites() {
        commands.spawn((sprite, MainMenuEntity));
    }

    // Menu BG & Magenta BG (1.2x screen width)
    let bg_srv = mods
        .resolve_asset_server_path(MENU_BG_PATH)
        .unwrap_or_else(|| MENU_BG_PATH.to_string());
    let bg_tex: Handle<Image> =
        crate::play::characters::asset_cache::load_gpu_only_texture(asset_server, bg_srv, false);
    commands.spawn((
        Sprite::from_image(bg_tex),
        Anchor::CENTER,
        Transform::from_xyz(0.0, 0.0, 0.0).with_scale(Vec3::splat(1.2)),
        Visibility::Visible,
        MainMenuEntity,
        MainMenuBg(0.17),
    ));

    let mag_srv = mods
        .resolve_asset_server_path(MENU_MAGENTA_PATH)
        .unwrap_or_else(|| MENU_MAGENTA_PATH.to_string());
    let mag_tex: Handle<Image> =
        crate::play::characters::asset_cache::load_gpu_only_texture(asset_server, mag_srv, false);
    commands.spawn((
        Sprite::from_image(mag_tex),
        Anchor::CENTER,
        Transform::from_xyz(0.0, 0.0, 0.5).with_scale(Vec3::splat(1.2)),
        Visibility::Hidden,
        MainMenuEntity,
        MainMenuMagentaBg,
        MainMenuBg(0.17),
    ));

    let spacing: f32 = 160.0;
    let count = MENU_ITEM_DEFS.len();
    let top_flx = (SCREEN_HEIGHT - spacing * ((count - 1) as f32)) * 0.5;
    menu.selected_index = menu.remembered_index.min(count - 1);

    for (index, (_name, atlas_path, prefix_base)) in MENU_ITEM_DEFS.iter().enumerate() {
        let anims = vec![
            BaseAnimationData {
                name: "idle".to_string(),
                prefix: format!("{prefix_base} idle"),
                frame_rate: 24.0,
                looped: true,
                ..Default::default()
            },
            BaseAnimationData {
                name: "selected".to_string(),
                prefix: format!("{prefix_base} selected"),
                frame_rate: 24.0,
                looped: true,
                ..Default::default()
            },
        ];
        if let Some((spr, mut ctrl)) =
            load_sparrow_sprite(mods, asset_server, layouts, atlas_path, &anims)
        {
            let target_anim = if index == menu.selected_index {
                "selected"
            } else {
                "idle"
            };
            ctrl.play(target_anim, true, false, 0);
            let flx_y = top_flx + spacing * (index as f32);
            let bevy_y = SCREEN_HEIGHT * 0.5 - flx_y;
            commands.spawn((
                spr,
                Anchor::CENTER,
                Transform::from_xyz(0.0, bevy_y, 2.0),
                Visibility::Visible,
                ctrl,
                MainMenuEntity,
                MainMenuItemVisual {
                    index,
                    base_y_world: bevy_y,
                },
            ));
            if index == menu.selected_index {
                menu.cam_follow_y = bevy_y;
                menu.cam_current_y = bevy_y;
            }
        }
    }

    let font_srv = mods
        .resolve_asset_server_path(FONT_VCR_OSD_MONO)
        .unwrap_or_else(|| FONT_VCR_OSD_MONO.to_string());
    let font_h: Handle<Font> = asset_server.load(font_srv);
    // Text is set by `apply_menu_script_look` (scripts can replace it).
    for right in [false, true] {
        let (anchor, justify, x) = if right {
            (
                Anchor::BOTTOM_RIGHT,
                Justify::Right,
                SCREEN_WIDTH * 0.5 - 12.0,
            )
        } else {
            (
                Anchor::BOTTOM_LEFT,
                Justify::Left,
                -SCREEN_WIDTH * 0.5 + 12.0,
            )
        };
        let mut watermark = commands.spawn((
            Text2d::new(""),
            TextFont {
                font: font_h.clone().into(),
                font_size: FontSize::Px(16.0),
                ..default()
            },
            TextColor(Color::WHITE),
            TextLayout::justify(justify),
            bevy::sprite::Text2dShadow {
                offset: Vec2::new(1.0, -1.0),
                color: Color::BLACK,
            },
            anchor,
            Transform::from_xyz(x, -SCREEN_HEIGHT * 0.5 + 10.0, 10.0),
            Visibility::Visible,
            MainMenuEntity,
            MainMenuWatermark { right },
        ));
        if !right {
            spawn_build_watermark(&mut watermark, &font_h);
        }
    }

    // Subscreen overlay (hidden on Root)
    let desat_srv = mods
        .resolve_asset_server_path(MENU_DESAT_PATH)
        .unwrap_or_else(|| MENU_DESAT_PATH.to_string());
    let desat_tex: Handle<Image> =
        crate::play::characters::asset_cache::load_gpu_only_texture(asset_server, desat_srv, false);
    commands.spawn((
        Sprite {
            image: desat_tex,
            color: Color::srgba(0.18, 0.22, 0.42, 0.94),
            ..default()
        },
        Anchor::CENTER,
        Transform::from_xyz(0.0, 0.0, 20.0).with_scale(Vec3::splat(1.1)),
        Visibility::Hidden,
        MainMenuEntity,
        MainMenuSubOverlay,
    ));

    commands.spawn((
        Text2d::new(""),
        TextFont {
            font: font_h.into(),
            font_size: FontSize::Px(26.0),
            ..default()
        },
        TextColor(Color::WHITE),
        bevy::sprite::Text2dShadow {
            offset: Vec2::new(2.0, -2.0),
            color: Color::BLACK,
        },
        Anchor::CENTER,
        Transform::from_xyz(0.0, 0.0, 22.0),
        Visibility::Hidden,
        MainMenuEntity,
        MainMenuOverlayText,
    ));
}

/// Text of the shared overlay. Story Mode, Freeplay and Options are drawn by their own
/// screens (`ui::story_menu`, `ui::freeplay_menu`, `ui::options_menu`) and the controller
/// setup by `ui::controller_setup`; only Credits still uses it.
fn format_subscreen_text(menu: &MainMenuState) -> String {
    match menu.sub_screen {
        MainMenuSubScreen::Credits => String::from(
            "CREDITS\n\nFRIDAY NIGHT FUNKIN'\nThe Funkin' Crew Inc.\n\nHEAVEN ENGINE\nPorted in Rust + Bevy\n\n[Esc] Back",
        ),
        _ => String::new(),
    }
}

/// Screens that show the shared darkened `menu-desat` overlay behind them.
fn uses_shared_overlay(screen: MainMenuSubScreen) -> bool {
    matches!(
        screen,
        MainMenuSubScreen::Credits | MainMenuSubScreen::ControllerSetup
    )
}

const KEYBIND_LANE_NAMES: [&str; 4] = ["Left", "Down", "Up", "Right"];
const KEYBIND_ROW_HELP: &str = "[Enter] Rebind Primary  [Right] Rebind Alt  [Backspace] Clear Alt";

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
                for def in prefs
                    .map(UserPreferences::mod_pref_defs)
                    .unwrap_or_default()
                {
                    let Some(p) = prefs else { break };
                    let val = p
                        .get_mod_pref(&def.mod_id, &def.key)
                        .unwrap_or_else(|| def.default_value.clone());
                    let star = if p.is_mod_pref_overridden(&def.mod_id, &def.key) {
                        " *"
                    } else {
                        ""
                    };
                    items.push(OptionsItem {
                        category,
                        label: format!("[{}] {}", def.mod_id, def.label),
                        value: format!("{}{}", def.format_display(&val), star),
                        description: if def.description.is_empty() {
                            format!("Custom preference from mod '{}'.", def.mod_id)
                        } else {
                            def.description.clone()
                        },
                        action: OptionsAction::ModPref {
                            mod_id: def.mod_id,
                            key: def.key,
                        },
                    });
                }
            }
            _ => {}
        }
    }
    items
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
        app_scene,
        prefs,
        DeviceCapabilities::default(),
    )
}

/// Options rows as displayed, filtered for live [`DeviceCapabilities`].
pub(crate) fn display_options_items_for_caps(
    rebinding_key: Option<(usize, usize)>,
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
    items
}

/// Index of the first row of the category before (`dir < 0`) or after the selected row's
/// category, wrapping around.
pub(crate) fn options_category_jump(items: &[OptionsItem], selected: usize, dir: i32) -> usize {
    let Some(current) = items.get(selected).map(|i| i.category) else {
        return 0;
    };
    let mut starts: Vec<(usize, SettingCategory)> = Vec::new();
    for (i, item) in items.iter().enumerate() {
        if starts.last().is_none_or(|(_, c)| *c != item.category) {
            starts.push((i, item.category));
        }
    }
    let pos = starts.iter().position(|(_, c)| *c == current).unwrap_or(0) as i32;
    let next = (pos + dir).rem_euclid(starts.len().max(1) as i32) as usize;
    starts.get(next).map_or(0, |(i, _)| *i)
}

fn apply_option_action(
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

#[derive(bevy::ecs::system::SystemParam)]
pub struct MainMenuQueries<'w, 's> {
    entities: Query<'w, 's, Entity, With<MainMenuEntity>>,
    items_q: Query<
        'w,
        's,
        (
            &'static MainMenuItemVisual,
            &'static mut Sprite,
            &'static mut AnimationController,
            &'static mut Transform,
            &'static mut Visibility,
        ),
    >,
    mag_q: Query<
        'w,
        's,
        &'static mut Visibility,
        (
            With<MainMenuMagentaBg>,
            Without<MainMenuItemVisual>,
            Without<MainMenuSubOverlay>,
            Without<MainMenuOverlayText>,
        ),
    >,
    bg_q: Query<'w, 's, (&'static MainMenuBg, &'static mut Transform), Without<MainMenuItemVisual>>,
    sub_bg_q: Query<
        'w,
        's,
        &'static mut Visibility,
        (
            With<MainMenuSubOverlay>,
            Without<MainMenuItemVisual>,
            Without<MainMenuMagentaBg>,
            Without<MainMenuOverlayText>,
        ),
    >,
    sub_txt_q: Query<
        'w,
        's,
        (&'static mut Text2d, &'static mut Visibility),
        (
            With<MainMenuOverlayText>,
            Without<MainMenuSubOverlay>,
            Without<MainMenuItemVisual>,
            Without<MainMenuMagentaBg>,
        ),
    >,
}

#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct MainMenuScriptParams<'w> {
    look: Option<ResMut<'w, super::menu_scripts::MenuScriptLook>>,
    runtime: Option<ResMut<'w, super::menu_scripts::MenuScriptRuntime>>,
    mod_store: Option<ResMut<'w, crate::mods::ModStore>>,
    freeplay_model: Option<ResMut<'w, super::freeplay::FreeplayModel>>,
    fade: Option<ResMut<'w, super::screen_fade::ScreenFade>>,
}

/// Opens `target` behind the black wipe, or at once when there is none.
fn fade_to_sub_screen(
    menu: &mut MainMenuState,
    fade: Option<&mut super::screen_fade::ScreenFade>,
    target: MainMenuSubScreen,
) {
    match fade {
        Some(fade) => {
            fade.start();
            menu.pending_sub_screen = Some(target);
        }
        None => {
            menu.sub_screen = target;
            menu.overlay_dirty = true;
        }
    }
}

/// Whether a main menu item shows behind the V-Slice Freeplay: only the chosen one while it
/// slides in, all of them while it slides out.
pub(crate) fn shown_behind_freeplay(busy: bool, leaving: bool, selected: bool) -> bool {
    leaving || (busy && selected)
}

#[allow(clippy::too_many_arguments)]
pub fn tick_main_menu_system(
    time: Res<Time>,
    mut commands: Commands,
    mods: Res<ModRegistry>,
    asset_server: Res<AssetServer>,
    mut layouts: ResMut<Assets<TextureAtlasLayout>>,
    keys: Res<ButtonInput<KeyCode>>,
    controls: Res<Controls>,
    preferences: Option<Res<crate::core::preferences::UserPreferences>>,
    device_caps: Option<Res<DeviceCapabilities>>,
    quick_panel: Option<Res<crate::ui::QuickPanelState>>,
    mut scripts: MainMenuScriptParams,
    mut app_scene: ResMut<AppScene>,
    mut shared: ResMut<MenuSharedState>,
    mut menu: ResMut<MainMenuState>,
    mut queries: MainMenuQueries,
) {
    let look = scripts.look.as_deref();
    if app_scene.current != ActiveScene::MainMenu {
        if menu.active {
            cleanup_main_menu(&mut commands, &mut menu, &queries.entities);
            shared.request_heap_trim();
        }
        return;
    }

    let dt = time.delta_secs().min(0.1);

    if !menu.active {
        menu.active = true;
        menu.weeks = load_story_weeks(&mods);
        menu.songs = load_freeplay_songs(&mods, &menu.weeks);
        menu.week_idx = menu.week_idx.min(menu.weeks.len().saturating_sub(1));
        menu.settle_story_difficulty();
        menu.reset_story_variation(look);
        let previous_diff = menu.freeplay_diffs.get(menu.freeplay_diff_idx).cloned();
        menu.freeplay_diffs = collect_freeplay_difficulties(&menu.songs);
        let wanted = previous_diff.unwrap_or_else(|| "normal".to_string());
        menu.freeplay_diff_idx = menu
            .freeplay_diffs
            .iter()
            .position(|d| *d == wanted)
            .unwrap_or(0);
        menu.song_idx = menu.song_idx.min(menu.songs.len().saturating_sub(1));
        menu.clamp_freeplay_selection();
        menu.sub_screen = match app_scene.return_screen {
            MenuReturnScreen::Root => MainMenuSubScreen::Root,
            MenuReturnScreen::StorySelect => MainMenuSubScreen::StorySelect,
            MenuReturnScreen::FreeplaySelect => MainMenuSubScreen::FreeplaySelect,
        };
        app_scene.return_screen = MenuReturnScreen::Root;
        menu.overlay_dirty = true;
        spawn_main_menu_root(
            &mut commands,
            &mods,
            &asset_server,
            &mut layouts,
            &mut menu,
            &mut shared,
        );
        return;
    }

    // Smoothly track cam_follow_y
    let lerp_t = (1.0 - (1.0 - 0.06_f32).powf(dt * 60.0)).clamp(0.0, 1.0);
    menu.cam_current_y += (menu.cam_follow_y - menu.cam_current_y) * lerp_t;

    for (bg, mut tf) in &mut queries.bg_q {
        tf.translation.y = -menu.cam_current_y * bg.0;
    }

    // Step item animations + positions
    let fade_alpha = if menu.interacting && menu.fade_out_timer_s > 0.0 {
        (menu.fade_out_timer_s / 0.4).clamp(0.0, 1.0)
    } else if menu.pending_sub_screen.is_some() {
        0.0
    } else {
        1.0
    };
    for (item, mut spr, ctrl, mut tf, mut vis) in &mut queries.items_q {
        if let Some(idx) = ctrl.current_atlas_index() {
            set_atlas_index(&mut spr, idx);
        }
        // Trimmed "selected" frames differ in size: place each one by its untrimmed frame so
        // the item stays still while its animation plays (Flixel applies the frame offset).
        let off = ctrl.current_frame_offset();
        tf.translation.x = off[0];
        tf.translation.y = item.base_y_world - menu.cam_current_y * 0.4 + off[1];
        tf.rotation = if ctrl.current_frame_rotated() {
            Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)
        } else {
            Quat::IDENTITY
        };
        if menu.sub_screen != MainMenuSubScreen::Root {
            let selected = item.index == menu.selected_index;
            *vis = if shown_behind_freeplay(menu.freeplay_busy, menu.freeplay_leaving, selected) {
                spr.color = Color::WHITE;
                Visibility::Visible
            } else {
                Visibility::Hidden
            };
        } else if menu.interacting || menu.pending_sub_screen.is_some() {
            if item.index == menu.selected_index {
                *vis = Visibility::Visible;
                spr.color = Color::WHITE;
            } else {
                *vis = Visibility::Visible;
                spr.color = Color::srgba(1.0, 1.0, 1.0, fade_alpha);
            }
        } else {
            *vis = Visibility::Visible;
            spr.color = Color::WHITE;
        }
    }

    // The black wipe is covering this screen; the next one opens behind it.
    if let Some(target) = menu.pending_sub_screen {
        if scripts.fade.as_deref().is_none_or(|f| f.is_covered()) {
            menu.pending_sub_screen = None;
            menu.sub_screen = target;
            menu.overlay_dirty = true;
        }
        return;
    }

    // Magenta flicker during item confirm
    if menu.interacting {
        if menu.flicker_timer_s > 0.0 {
            menu.flicker_timer_s = (menu.flicker_timer_s - dt).max(0.0);
            menu.flicker_accum_s += dt;
            if menu.flicker_accum_s >= 0.15 {
                menu.flicker_accum_s -= 0.15;
                menu.magenta_visible = !menu.magenta_visible;
            }
        } else {
            menu.magenta_visible = false;
        }
        for mut vis in &mut queries.mag_q {
            *vis = if menu.magenta_visible {
                Visibility::Visible
            } else {
                Visibility::Hidden
            };
        }

        menu.fade_out_timer_s -= dt;
        if menu.fade_out_timer_s <= 0.0 {
            menu.interacting = false;
            menu.magenta_visible = false;
            for mut vis in &mut queries.mag_q {
                *vis = Visibility::Hidden;
            }
            match menu.selected_index {
                0 => fade_to_sub_screen(
                    &mut menu,
                    scripts.fade.as_deref_mut(),
                    MainMenuSubScreen::StorySelect,
                ),
                1 => menu.sub_screen = MainMenuSubScreen::FreeplaySelect,
                2 => {
                    // Merch stays on menu
                }
                3 => menu.sub_screen = MainMenuSubScreen::Options,
                4 => menu.sub_screen = MainMenuSubScreen::Credits,
                _ => {}
            }
            menu.overlay_dirty = true;
        }
        return;
    }

    // Sync subscreen overlay visibility & text
    let show_overlay = uses_shared_overlay(menu.sub_screen);
    for mut vis in &mut queries.sub_bg_q {
        *vis = if show_overlay {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
    if menu.overlay_dirty {
        menu.overlay_dirty = false;
        let body = format_subscreen_text(&menu);
        for (mut t2d, mut vis) in &mut queries.sub_txt_q {
            **t2d = body.clone();
            *vis = if show_overlay {
                Visibility::Visible
            } else {
                Visibility::Hidden
            };
        }
    }

    // A confirmed week/song flashes first (Genesis Engine timing), then launches.
    if menu.confirming() {
        menu.confirm_timer_s = (menu.confirm_timer_s - dt).max(0.0);
        if menu.confirm_timer_s <= 0.0
            && let Some((launch, return_screen)) = menu.pending_confirm.take()
        {
            app_scene.return_screen = return_screen;
            app_scene.pending_launch = Some(launch);
            shared.transition_to(ActiveScene::Play, menu.confirm_fade_s);
        }
        return;
    }
    // Fading out to a song, or the screen is still loading: nothing else can be chosen.
    if shared.pending_scene.is_some() || scripts.fade.as_deref().is_some_and(|f| f.blocks_input()) {
        return;
    }

    if quick_panel.is_some_and(|qp| qp.is_open()) {
        return;
    }

    let up_hit = controls.just_pressed(&keys, Action::UiUp)
        || keys.just_pressed(KeyCode::ArrowUp)
        || keys.just_pressed(KeyCode::KeyW);
    let down_hit = controls.just_pressed(&keys, Action::UiDown)
        || keys.just_pressed(KeyCode::ArrowDown)
        || keys.just_pressed(KeyCode::KeyS);
    let left_hit = controls.just_pressed(&keys, Action::UiLeft)
        || keys.just_pressed(KeyCode::ArrowLeft)
        || keys.just_pressed(KeyCode::KeyA);
    let right_hit = controls.just_pressed(&keys, Action::UiRight)
        || keys.just_pressed(KeyCode::ArrowRight)
        || keys.just_pressed(KeyCode::KeyD);
    let accept_hit = controls.just_pressed(&keys, Action::Accept)
        || keys.just_pressed(KeyCode::Enter)
        || keys.just_pressed(KeyCode::Space);
    let back_hit = controls.just_pressed(&keys, Action::Back)
        || keys.just_pressed(KeyCode::Escape)
        || keys.just_pressed(KeyCode::Backspace);

    match menu.sub_screen {
        MainMenuSubScreen::Root => {
            let count = MENU_ITEM_DEFS.len();
            let mut changed = false;
            if up_hit {
                menu.selected_index = (menu.selected_index + count - 1) % count;
                changed = true;
            } else if down_hit {
                menu.selected_index = (menu.selected_index + 1) % count;
                changed = true;
            }
            if changed {
                play_menu_sfx(&mut commands, &mods, &asset_server, SCROLL_SFX_PATH, 0.7);
                for (item, _, mut ctrl, _, _) in &mut queries.items_q {
                    if item.index == menu.selected_index {
                        ctrl.play("selected", true, false, 0);
                        menu.cam_follow_y = item.base_y_world;
                    } else {
                        ctrl.play("idle", true, false, 0);
                    }
                }
            }
            if accept_hit {
                menu.remembered_index = menu.selected_index;
                menu.interacting = true;
                menu.flicker_timer_s = 1.1;
                menu.flicker_accum_s = 0.0;
                menu.magenta_visible = true;
                menu.fade_out_timer_s = 0.4;
                play_menu_sfx(&mut commands, &mods, &asset_server, CONFIRM_SFX_PATH, 0.7);
            } else if back_hit {
                menu.remembered_index = menu.selected_index;
                play_menu_sfx(&mut commands, &mods, &asset_server, CANCEL_SFX_PATH, 0.7);
                shared.transition_to(ActiveScene::Title, 0.35);
            }
        }
        MainMenuSubScreen::StorySelect => {
            let count = menu.weeks.len().max(1);
            let cycle_var_hit =
                keys.just_pressed(KeyCode::KeyQ) || keys.just_pressed(KeyCode::KeyE);
            if up_hit {
                menu.week_idx = (menu.week_idx + count - 1) % count;
                menu.settle_story_difficulty();
                menu.reset_story_variation(look);
                menu.overlay_dirty = true;
                play_menu_sfx(&mut commands, &mods, &asset_server, SCROLL_SFX_PATH, 0.7);
            } else if down_hit {
                menu.week_idx = (menu.week_idx + 1) % count;
                menu.settle_story_difficulty();
                menu.reset_story_variation(look);
                menu.overlay_dirty = true;
                play_menu_sfx(&mut commands, &mods, &asset_server, SCROLL_SFX_PATH, 0.7);
            } else if left_hit || right_hit {
                // Only the week's own difficulties cycle; with one there is nothing to change.
                if menu.step_story_difficulty(if left_hit { -1 } else { 1 }) {
                    menu.overlay_dirty = true;
                    play_menu_sfx(&mut commands, &mods, &asset_server, SCROLL_SFX_PATH, 0.7);
                }
            } else if cycle_var_hit {
                if menu.cycle_story_variation(look) {
                    menu.overlay_dirty = true;
                    play_menu_sfx(&mut commands, &mods, &asset_server, SCROLL_SFX_PATH, 0.7);
                }
            } else if accept_hit {
                if let Some(week) = menu.weeks.get(menu.week_idx) {
                    let override_songs = look
                        .and_then(|l| l.story_level_override(&week.id))
                        .and_then(|ov| ov.songs.as_ref())
                        .filter(|s| !s.is_empty());
                    let songs = override_songs.unwrap_or(&week.songs);
                    if let Some(first_song) = songs.first() {
                        let variation = menu.story_variation().to_string();
                        let difficulty = menu.story_launch_difficulty();
                        let launch = PendingSongLaunch {
                            song_id: first_song.clone(),
                            difficulty,
                            variation,
                            story_mode: true,
                            playlist_songs: songs.clone(),
                            level_title: Some(week.name.clone()),
                            level_id: Some(week.id.clone()),
                            replay: None,
                        };
                        play_menu_sfx(&mut commands, &mods, &asset_server, CONFIRM_SFX_PATH, 0.7);
                        menu.start_confirm(
                            launch,
                            MenuReturnScreen::StorySelect,
                            STORY_CONFIRM_S,
                            CONFIRM_FADE_S,
                        );
                    }
                }
            } else if back_hit {
                fade_to_sub_screen(
                    &mut menu,
                    scripts.fade.as_deref_mut(),
                    MainMenuSubScreen::Root,
                );
                play_menu_sfx(&mut commands, &mods, &asset_server, CANCEL_SFX_PATH, 0.7);
            }
        }
        MainMenuSubScreen::FreeplaySelect => {
            if menu.freeplay_busy
                || menu.freeplay_back_requested
                || scripts
                    .freeplay_model
                    .as_deref()
                    .is_some_and(|m| m.replays_open)
            {
                return;
            }
            let dt_s = time.delta_secs().min(0.1);
            let vslice_model = scripts
                .freeplay_model
                .as_deref_mut()
                .filter(|m| m.view_mode == super::freeplay::FreeplayViewMode::VSlice);
            // The V-Slice view lists fewer songs than the Genesis one (character, letter sort)
            // and adds the Random capsule: it navigates the very list it draws.
            let vslice = vslice_model.is_some();
            let mut moved = false;
            let mut chosen = None;
            let mut random = false;
            if let Some(model) = vslice_model {
                let up_held = controls.pressed(&keys, Action::UiUp)
                    || keys.any_pressed([KeyCode::ArrowUp, KeyCode::KeyW]);
                let down_held = controls.pressed(&keys, Action::UiDown)
                    || keys.any_pressed([KeyCode::ArrowDown, KeyCode::KeyS]);
                let step = model
                    .hold_scroll
                    .update(up_held != down_held, up_hit != down_hit, dt_s);
                if step {
                    let up = if up_hit != down_hit { up_hit } else { up_held };
                    let mut song_idx = menu.song_idx;
                    model.step_selection(&mut song_idx, if up { -1 } else { 1 });
                    menu.song_idx = song_idx;
                    moved = true;
                }
                random = model.random_selected;
                if accept_hit && random {
                    let playable: Vec<usize> = model
                        .list
                        .iter()
                        .copied()
                        .filter(|&i| {
                            menu.songs
                                .get(i)
                                .is_some_and(|s| look.is_none_or(|l| !l.is_freeplay_locked(&s.id)))
                        })
                        .collect();
                    chosen = super::freeplay::FreeplayModel::pick_random(playable.len())
                        .and_then(|i| playable.get(i).copied());
                } else if accept_hit {
                    chosen = Some(menu.song_idx).filter(|i| model.list.contains(i));
                }
            } else {
                let visible = match look {
                    Some(l) => menu.freeplay_visible_sorted(l),
                    None => menu.freeplay_visible(),
                };
                if (up_hit || down_hit) && !visible.is_empty() {
                    let pos = visible
                        .iter()
                        .position(|&i| i == menu.song_idx)
                        .unwrap_or(0);
                    let count = visible.len();
                    let next = if up_hit {
                        (pos + count - 1) % count
                    } else {
                        (pos + 1) % count
                    };
                    if let Some(&song) = visible.get(next) {
                        menu.song_idx = song;
                    }
                    moved = true;
                }
                chosen = (accept_hit && !visible.is_empty()).then_some(menu.song_idx);
            }
            if moved {
                menu.overlay_dirty = true;
                play_menu_sfx(&mut commands, &mods, &asset_server, SCROLL_SFX_PATH, 0.7);
            } else if left_hit || right_hit {
                let n = menu.freeplay_diffs.len().max(1);
                menu.freeplay_diff_idx = if left_hit {
                    (menu.freeplay_diff_idx + n - 1) % n
                } else {
                    (menu.freeplay_diff_idx + 1) % n
                };
                // The V-Slice view moves the selection itself when it updates its list.
                if !vslice {
                    menu.clamp_freeplay_selection();
                }
                menu.overlay_dirty = true;
                play_menu_sfx(&mut commands, &mods, &asset_server, SCROLL_SFX_PATH, 0.7);
            } else if accept_hit {
                match chosen.and_then(|i| menu.songs.get(i)) {
                    Some(entry) if !look.is_some_and(|l| l.is_freeplay_locked(&entry.id)) => {
                        let wanted = menu.freeplay_diff();
                        // The selector shows base difficulties; the chart the current
                        // character plays decides the engine id and variation (`bf-easy`).
                        let resolved = scripts
                            .freeplay_model
                            .as_deref()
                            .and_then(|m| m.chart_for(&entry.charts, wanted))
                            .map(|c| (c.difficulty.clone(), c.variation.clone()));
                        let (diff, variation) = resolved.unwrap_or_else(|| {
                            let diff = if entry.difficulties.iter().any(|d| d == wanted) {
                                wanted.to_string()
                            } else {
                                entry
                                    .difficulties
                                    .first()
                                    .cloned()
                                    .unwrap_or_else(|| "normal".to_string())
                            };
                            (diff, entry.variation.clone())
                        });
                        let mut canceled = false;
                        if let (Some(rt), Some(l)) =
                            (scripts.runtime.as_deref_mut(), scripts.look.as_deref_mut())
                        {
                            let mut fallback = crate::mods::ModStore::default();
                            let store = scripts.mod_store.as_deref_mut().unwrap_or(&mut fallback);
                            let ch = scripts
                                .freeplay_model
                                .as_deref()
                                .map_or("bf", |m| m.character_id.as_str());
                            canceled = rt.dispatch_freeplay_confirm(
                                &mods, store, l, &entry.id, &diff, &variation, ch, random,
                            );
                        }
                        if canceled {
                            play_menu_sfx(
                                &mut commands,
                                &mods,
                                &asset_server,
                                CANCEL_SFX_PATH,
                                0.7,
                            );
                        } else {
                            let launch = PendingSongLaunch {
                                song_id: entry.id.clone(),
                                difficulty: diff,
                                variation,
                                story_mode: false,
                                playlist_songs: Vec::new(),
                                level_title: None,
                                level_id: None,
                                replay: None,
                            };
                            play_menu_sfx(
                                &mut commands,
                                &mods,
                                &asset_server,
                                CONFIRM_SFX_PATH,
                                0.7,
                            );
                            // V-Slice waits its style's `startDelay` while the DJ confirms.
                            let start_delay_s = scripts
                                .freeplay_model
                                .as_deref()
                                .filter(|_| vslice)
                                .and_then(|m| m.style.as_ref())
                                .map(|s| s.start_delay_s)
                                .filter(|s| s.is_finite() && *s > 0.0);
                            let (flash_s, fade_s) = start_delay_s
                                .map_or((FREEPLAY_CONFIRM_S, CONFIRM_FADE_S), |delay_s| {
                                    (delay_s, VSLICE_CONFIRM_FADE_S)
                                });
                            menu.start_confirm(
                                launch,
                                MenuReturnScreen::FreeplaySelect,
                                flash_s,
                                fade_s,
                            );
                        }
                    }
                    // Locked, or Random with nothing to pick from.
                    _ => play_menu_sfx(&mut commands, &mods, &asset_server, CANCEL_SFX_PATH, 0.7),
                }
            }
            if back_hit {
                if vslice {
                    // The V-Slice view slides everything out first (`goBack`).
                    menu.freeplay_back_requested = true;
                } else {
                    menu.sub_screen = MainMenuSubScreen::Root;
                    menu.overlay_dirty = true;
                }
                play_menu_sfx(&mut commands, &mods, &asset_server, CANCEL_SFX_PATH, 0.7);
            }
        }
        MainMenuSubScreen::Options => {
            if let Some((lane, slot)) = menu.rebinding_key {
                if keys.just_pressed(KeyCode::Escape) {
                    menu.rebinding_key = None;
                    menu.overlay_dirty = true;
                    play_menu_sfx(&mut commands, &mods, &asset_server, CANCEL_SFX_PATH, 0.7);
                } else if let Some(&pressed) = keys.get_just_pressed().find(|k| {
                    crate::input::parse_keycode(&crate::input::keycode_pref_name(**k)).is_some()
                }) {
                    if let Some(p) = preferences.as_deref() {
                        p.set_note_keybind(lane, slot, Some(pressed));
                    }
                    menu.rebinding_key = None;
                    menu.overlay_dirty = true;
                    play_menu_sfx(&mut commands, &mods, &asset_server, CONFIRM_SFX_PATH, 0.7);
                }
                return;
            }
            // Q/E (or Page Up/Down) jump between the category tabs.
            let prev_tab = keys.just_pressed(KeyCode::KeyQ) || keys.just_pressed(KeyCode::PageUp);
            let next_tab = keys.just_pressed(KeyCode::KeyE) || keys.just_pressed(KeyCode::PageDown);
            if !(up_hit
                || down_hit
                || left_hit
                || right_hit
                || accept_hit
                || back_hit
                || prev_tab
                || next_tab)
            {
                return;
            }
            let caps = device_caps.as_deref().copied().unwrap_or_default();
            let items = build_options_items_for_caps(&app_scene, preferences.as_deref(), caps);
            let total_options = items.len().max(1);
            if menu.options_idx >= total_options {
                menu.options_idx = total_options - 1;
            }
            if prev_tab || next_tab {
                let dir = if prev_tab { -1 } else { 1 };
                menu.options_idx = options_category_jump(&items, menu.options_idx, dir);
                menu.overlay_dirty = true;
                play_menu_sfx(&mut commands, &mods, &asset_server, SCROLL_SFX_PATH, 0.7);
                return;
            }
            let action = items.get(menu.options_idx).map(|item| item.action.clone());
            let keybind_lane = match action {
                Some(OptionsAction::KeybindLane(lane)) => Some(lane),
                _ => None,
            };
            if up_hit {
                menu.options_idx = (menu.options_idx + total_options - 1) % total_options;
                menu.overlay_dirty = true;
                play_menu_sfx(&mut commands, &mods, &asset_server, SCROLL_SFX_PATH, 0.7);
            } else if down_hit {
                menu.options_idx = (menu.options_idx + 1) % total_options;
                menu.overlay_dirty = true;
                play_menu_sfx(&mut commands, &mods, &asset_server, SCROLL_SFX_PATH, 0.7);
            } else if let Some(lane) = keybind_lane
                && keys.just_pressed(KeyCode::Backspace)
            {
                if let Some(p) = preferences.as_deref() {
                    p.set_note_keybind(lane, 1, None);
                }
                menu.overlay_dirty = true;
                play_menu_sfx(&mut commands, &mods, &asset_server, CANCEL_SFX_PATH, 0.5);
            } else if let Some(lane) = keybind_lane
                && (accept_hit || right_hit)
            {
                let slot = usize::from(right_hit && !accept_hit);
                menu.rebinding_key = Some((lane, slot));
                menu.overlay_dirty = true;
                play_menu_sfx(&mut commands, &mods, &asset_server, SCROLL_SFX_PATH, 0.7);
            } else if accept_hit && action == Some(OptionsAction::ControllerSetup) {
                menu.sub_screen = MainMenuSubScreen::ControllerSetup;
                menu.overlay_dirty = true;
                play_menu_sfx(&mut commands, &mods, &asset_server, CONFIRM_SFX_PATH, 0.7);
            } else if left_hit || right_hit || accept_hit {
                let dir = if left_hit { -1 } else { 1 };
                if let Some(action) = &action {
                    apply_option_action(action, dir, &mut app_scene, preferences.as_deref());
                }
                menu.overlay_dirty = true;
                play_menu_sfx(&mut commands, &mods, &asset_server, CONFIRM_SFX_PATH, 0.5);
            } else if back_hit {
                menu.rebinding_key = None;
                menu.sub_screen = MainMenuSubScreen::Root;
                menu.overlay_dirty = true;
                play_menu_sfx(&mut commands, &mods, &asset_server, CANCEL_SFX_PATH, 0.7);
            }
        }
        // Input is handled by `ui::controller_setup`, which runs after this system.
        MainMenuSubScreen::ControllerSetup => {}
        // Reads its own keys (`ui::char_select`).
        MainMenuSubScreen::CharacterSelect => {}
        MainMenuSubScreen::Credits => {
            if back_hit || accept_hit {
                menu.sub_screen = MainMenuSubScreen::Root;
                menu.overlay_dirty = true;
                play_menu_sfx(&mut commands, &mods, &asset_server, CANCEL_SFX_PATH, 0.7);
            }
        }
    }
}

/// Version label (yellow) after the engine name and, on prototype builds, the notice (blue) on
/// the lines below, as spans of the left watermark. Scripts replace only the engine name, so the
/// build information stays. See `crate::build_info`.
fn spawn_build_watermark(watermark: &mut EntityCommands, font: &Handle<Font>) {
    use crate::build_info::{BUILD_ID, RELEASE_CHANNEL, watermark_notice, watermark_version};

    const VERSION_COLOR: Color = Color::srgb(1.0, 0.9, 0.2);
    const NOTICE_COLOR: Color = Color::srgb(0.45, 0.75, 1.0);
    // Wraps the notice before it reaches a script's right-hand watermark.
    const MAX_WIDTH: f32 = SCREEN_WIDTH * 0.72;

    let span_font = |size: f32| TextFont {
        font: font.clone().into(),
        font_size: FontSize::Px(size),
        ..default()
    };
    // The black outline keeps the yellow and blue readable on any menu background (the default
    // one is yellow); `TextOutline` mirrors the spans onto its copies.
    watermark.insert((
        bevy::text::TextBounds::new_horizontal(MAX_WIDTH),
        crate::ui::text_outline::TextOutline::black(1.5),
    ));
    watermark.with_children(|spans| {
        spans.spawn((
            TextSpan::new(format!(" {}", watermark_version(RELEASE_CHANNEL, BUILD_ID))),
            span_font(16.0),
            TextColor(VERSION_COLOR),
        ));
        if let Some(notice) = watermark_notice(RELEASE_CHANNEL) {
            spans.spawn((
                TextSpan::new(format!("\n{notice}")),
                span_font(14.0),
                TextColor(NOTICE_COLOR),
            ));
        }
    });
}

/// Applies script changes (`set_watermark_text`, `set_menu_bg`, `set_menu_flash_bg`) to the
/// main menu, when it opens and whenever scripts change them.
#[allow(clippy::type_complexity)]
fn apply_menu_script_look(
    mods: Res<ModRegistry>,
    asset_server: Res<AssetServer>,
    look: Res<super::menu_scripts::MenuScriptLook>,
    mut applied_generation: Local<Option<u64>>,
    spawned: Query<(), Added<MainMenuWatermark>>,
    mut watermarks: Query<(&MainMenuWatermark, &mut Text2d)>,
    mut backgrounds: Query<(&mut Sprite, &mut Transform, Has<MainMenuMagentaBg>), With<MainMenuBg>>,
) {
    if spawned.is_empty() && *applied_generation == Some(look.generation) {
        return;
    }
    *applied_generation = Some(look.generation);
    for (mark, mut text) in &mut watermarks {
        let wanted = look.watermark_text(mark.right);
        if text.0 != wanted {
            text.0 = wanted.to_string();
        }
    }
    for (mut sprite, mut transform, is_flash) in &mut backgrounds {
        let default_path = if is_flash {
            MENU_MAGENTA_PATH
        } else {
            MENU_BG_PATH
        };
        let (path, scale) = look.menu_bg(is_flash).unwrap_or((default_path, 1.2));
        sprite.image = super::genesis_style::load_menu_image(&mods, &asset_server, path);
        transform.scale = Vec3::splat(scale);
    }
}

/// Blackens the main menu while Freeplay or the character select covers it, so that no gap of
/// their transitions shows it (V-Slice stops drawing it).
fn black_out_covered_menu(
    menu: Res<MainMenuState>,
    mut backgrounds: Query<&mut Sprite, With<MainMenuBg>>,
    mut watermarks: Query<&mut Visibility, With<MainMenuWatermark>>,
) {
    let covered = menu.freeplay_covers || menu.sub_screen == MainMenuSubScreen::CharacterSelect;
    let (color, visibility) = if covered {
        (Color::BLACK, Visibility::Hidden)
    } else {
        (Color::WHITE, Visibility::Inherited)
    };
    for mut sprite in &mut backgrounds {
        if sprite.color != color {
            sprite.color = color;
        }
    }
    for mut vis in &mut watermarks {
        vis.set_if_neq(visibility);
    }
}

pub struct MainMenuPlugin;

impl Plugin for MainMenuPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MainMenuState>()
            .add_systems(
                Update,
                (
                    tick_main_menu_system.after(crate::animations::sprite::step_animations),
                    apply_menu_script_look.after(super::menu_scripts::tick_menu_scripts_system),
                    black_out_covered_menu.after(super::freeplay::transition::apply_vslice_movers),
                ),
            )
            .add_plugins((
                super::menu_scripts::MenuScriptsPlugin,
                super::freeplay::FreeplayPlugin,
                super::char_select::CharSelectPlugin,
                super::story_menu::StoryMenuPlugin,
                super::options_menu::OptionsMenuPlugin,
            ));
    }
}
