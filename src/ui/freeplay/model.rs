//! Shared Freeplay state and logic used by both the V-Slice and Genesis views:
//! view selection (from `mod.toml`), playable character filtering, difficulty selection,
//! letter sort, favorites, background rating computation, album/style loading, and
//! return-from-results parameters.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, mpsc};

use bevy::prelude::*;

use crate::core::preferences::UserPreferences;
use crate::core::save::GameSave;
use crate::mods::ModRegistry;
use crate::play::hud::judgement::ClearRank;
use crate::play::replay::{REPLAY_EXTENSION, ReplayStore, load_replay_file};
use crate::play::song::rating;
use crate::ui::freeplay_data::{
    AlbumData, FreeplayChart, FreeplayStyleData, PlayableCharacters, closest_song_with,
    is_base_album, load_album, load_freeplay_style, song_ratings,
};
use crate::ui::main_menu::FreeplaySongEntry;
use crate::ui::menu_scripts::MenuScriptLook;
use crate::ui::menu_shared::pseudo_random_index;
use crate::ui::results::data::DEFAULT_PLAYABLE_CHARACTER;

/// Which Freeplay visual presentation is active. Chosen by a script
/// (`set_freeplay_view`), a mod (`mod.toml` `freeplay_view`) or the `freeplayMenu` preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum FreeplayViewMode {
    #[default]
    VSlice,
    Genesis,
}

impl FreeplayViewMode {
    pub(crate) fn from_name(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "vslice" | "v-slice" => Some(Self::VSlice),
            "genesis" => Some(Self::Genesis),
            _ => None,
        }
    }
}

/// Resolves the active Freeplay view: optional script override first, then highest-priority
/// enabled mod's `freeplay_view`, then the player's `freeplayMenu` preference.
pub(crate) fn resolve_freeplay_view(
    mods: &ModRegistry,
    script_override: Option<&str>,
    preference: FreeplayViewMode,
) -> FreeplayViewMode {
    if let Some(mode) = script_override.and_then(FreeplayViewMode::from_name) {
        return mode;
    }
    mods.freeplay_view_override()
        .and_then(FreeplayViewMode::from_name)
        .unwrap_or(preference)
}

/// Keeps [`FreeplayModel::view_mode`] on the view to show. Runs before the menu input, so
/// Freeplay opens in the right one.
pub(crate) fn resolve_freeplay_view_system(
    mods: Res<ModRegistry>,
    look: Option<Res<MenuScriptLook>>,
    prefs: Option<Res<UserPreferences>>,
    mut seen_revision: Local<Option<u64>>,
    mut preference: Local<FreeplayViewMode>,
    mut model: ResMut<FreeplayModel>,
) {
    // A snapshot copies every preference: only take one after a change.
    if let Some(prefs) = prefs.as_deref()
        && *seen_revision != Some(prefs.revision())
    {
        *seen_revision = Some(prefs.revision());
        *preference =
            FreeplayViewMode::from_name(&prefs.snapshot().freeplay_menu).unwrap_or_default();
    }
    let script_view = look.as_deref().and_then(|l| l.freeplay_view.as_deref());
    let mode = resolve_freeplay_view(&mods, script_view, *preference);
    if model.view_mode != mode {
        model.view_mode = mode;
    }
}

/// V-Slice Freeplay letter-filter categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum LetterSort {
    Hash,
    Fav,
    #[default]
    All,
    AB,
    CD,
    EH,
    IL,
    MN,
    OR,
    S,
    T,
    UZ,
}

impl LetterSort {
    /// V-Slice `FreeplayLetter.regexLetters` order: `#`, `fav`, `ALL`, then the letter groups.
    pub(crate) const ALL: [Self; 12] = [
        Self::Hash,
        Self::Fav,
        Self::All,
        Self::AB,
        Self::CD,
        Self::EH,
        Self::IL,
        Self::MN,
        Self::OR,
        Self::S,
        Self::T,
        Self::UZ,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Hash => "#",
            Self::Fav => "fav",
            Self::All => "ALL",
            Self::AB => "A-B",
            Self::CD => "C-D",
            Self::EH => "E-H",
            Self::IL => "I-L",
            Self::MN => "M-N",
            Self::OR => "O-R",
            Self::S => "S",
            Self::T => "T",
            Self::UZ => "U-Z",
        }
    }

    /// `sorted-letters` atlas symbol `FreeplayLetter` plays for this category (`<X> move`).
    pub(crate) fn atlas_symbol(self) -> &'static str {
        match self {
            Self::Hash => "# move",
            Self::Fav => "fav move",
            Self::All => "ALL move",
            Self::AB => "AB move",
            Self::CD => "CD move",
            Self::EH => "EH move",
            Self::IL => "IL move",
            Self::MN => "MN move",
            Self::OR => "OR move",
            Self::S => "S move",
            Self::T => "T move",
            Self::UZ => "UZ move",
        }
    }

    pub(crate) fn step(self, dir: isize) -> Self {
        let len = Self::ALL.len() as isize;
        let idx = Self::ALL.iter().position(|&v| v == self).unwrap_or(0) as isize;
        let next = (idx + dir).rem_euclid(len) as usize;
        Self::ALL[next]
    }

    /// V-Slice filters: `fav` keeps favourites, `#` titles starting with a digit (`^[0-9]`),
    /// the letter groups titles starting with a letter in their range, case-insensitive.
    pub(crate) fn matches(self, title: &str, is_fav: bool) -> bool {
        let first = title.chars().next().map(|c| c.to_ascii_uppercase());
        match self {
            Self::All => true,
            Self::Fav => is_fav,
            Self::Hash => first.is_some_and(|c| c.is_ascii_digit()),
            _ => first.is_some_and(|c| {
                matches!(
                    (self, c),
                    (Self::AB, 'A'..='B')
                        | (Self::CD, 'C'..='D')
                        | (Self::EH, 'E'..='H')
                        | (Self::IL, 'I'..='L')
                        | (Self::MN, 'M'..='N')
                        | (Self::OR, 'O'..='R')
                        | (Self::S, 'S')
                        | (Self::T, 'T')
                        | (Self::UZ, 'U'..='Z')
                )
            }),
        }
    }

    /// `#` and the letter groups list their songs alphabetically (`filterAlphabetically`);
    /// `ALL` and `fav` keep the week order.
    pub(crate) fn sorts_alphabetically(self) -> bool {
        !matches!(self, Self::All | Self::Fav)
    }
}

/// Parameters passed when returning from Results to Freeplay.
#[derive(Debug, Clone)]
pub(crate) struct FreeplayReturnParams {
    pub(crate) song_id: String,
    pub(crate) difficulty: String,
    pub(crate) rank: ClearRank,
    pub(crate) play_rank_anim: bool,
    /// Rank before this play (`FromResultsParams.oldRank`): shown first, then replaced.
    pub(crate) old_rank: Option<ClearRank>,
}

/// Shared runtime model for both Freeplay views.
#[derive(Resource)]
pub(crate) struct FreeplayModel {
    pub(crate) view_mode: FreeplayViewMode,
    pub(crate) character_id: String,
    pub(crate) characters: PlayableCharacters,
    pub(crate) style: Option<FreeplayStyleData>,
    pub(crate) album_id: Option<String>,
    pub(crate) album: Option<AlbumData>,
    /// Random is selected, or `album` is one of the base game's.
    pub(crate) album_official: bool,
    pub(crate) letter_sort: LetterSort,
    /// Exact rating per `(song_id, difficulty)`, on V-Slice's scale and without a maximum.
    pub(crate) ratings: HashMap<(String, String), f64>,
    rating_rx: Option<Mutex<mpsc::Receiver<HashMap<(String, String), f64>>>>,
    pub(crate) ratings_started: bool,
    /// Consumed by the V-Slice view upon opening after a song ends.
    pub(crate) pending_return: Option<FreeplayReturnParams>,
    /// The character select closed: Freeplay comes back in without its usual intro.
    pub(crate) from_char_select: bool,
    /// The saved character was already looked up.
    character_restored: bool,
    /// True while the Freeplay replay-list overlay is open (blocks song list navigation).
    pub(crate) replays_open: bool,
    /// Songs of the V-Slice capsule list in display order (indices into the menu's songs).
    /// The view rebuilds it when the filter or difficulty changes and draws it; the menu input
    /// walks this same list, so both always agree on what is next.
    pub(crate) list: Vec<usize>,
    /// The Random capsule (above the first song) is selected.
    pub(crate) random_selected: bool,
    /// Repeats Up/Down while held.
    pub(crate) hold_scroll: HoldScroll,
}

/// V-Slice `handleDirectionalInput`: a held direction repeats every 0.07 s after 0.9 s.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct HoldScroll {
    held_s: f32,
    repeating: bool,
}

impl HoldScroll {
    const DELAY_S: f32 = 0.9;
    const INTERVAL_S: f32 = 0.07;

    /// Whether the list moves this frame. `pressed`: the direction went down this frame.
    pub(crate) fn update(&mut self, held: bool, pressed: bool, dt_s: f32) -> bool {
        if pressed || !held {
            *self = Self::default();
            return pressed;
        }
        self.held_s += dt_s;
        let wait_s = if self.repeating {
            Self::INTERVAL_S
        } else {
            Self::DELAY_S
        };
        if self.held_s < wait_s {
            return false;
        }
        self.repeating = true;
        self.held_s = 0.0;
        true
    }
}

/// One replay listed for the selected Freeplay song.
#[derive(Debug, Clone)]
pub(crate) struct FreeplayReplayEntry {
    pub(crate) path: PathBuf,
    pub(crate) label: String,
}

/// Lists saved `.hrp` replays for `song_id` (newest filename first).
pub(crate) fn list_song_replays(
    store: Option<&ReplayStore>,
    song_id: &str,
) -> Vec<FreeplayReplayEntry> {
    let Some(root) = store.and_then(|s| s.dir.as_deref()) else {
        return Vec::new();
    };
    let dir = root.join(song_id);
    let Ok(rd) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|ext| ext.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case(REPLAY_EXTENSION))
        })
        .collect();
    // Timestamped filenames sort newest-last lexicographically; reverse for newest-first.
    paths.sort();
    paths.reverse();

    let mut out = Vec::new();
    for path in paths {
        let Ok(loaded) = load_replay_file(&path) else {
            continue;
        };
        let hdr = &loaded.replay.header;
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("replay");
        let label = format!("{} [{}] {}", stem, hdr.difficulty, hdr.result.score);
        out.push(FreeplayReplayEntry { path, label });
    }
    out
}

impl Default for FreeplayModel {
    fn default() -> Self {
        Self {
            view_mode: FreeplayViewMode::VSlice,
            character_id: DEFAULT_PLAYABLE_CHARACTER.to_string(),
            characters: PlayableCharacters::default(),
            style: None,
            album_id: None,
            album: None,
            album_official: true,
            letter_sort: LetterSort::All,
            ratings: HashMap::new(),
            rating_rx: None,
            ratings_started: false,
            pending_return: None,
            from_char_select: false,
            character_restored: false,
            replays_open: false,
            list: Vec::new(),
            random_selected: false,
            hold_scroll: HoldScroll::default(),
        }
    }
}

impl FreeplayModel {
    /// Goes back, once, to the character picked in an earlier session if it still exists.
    pub(crate) fn restore_character(&mut self, mods: &ModRegistry, save: &GameSave) {
        if std::mem::replace(&mut self.character_restored, true) {
            return;
        }
        let Some(id) = save.freeplay_character() else {
            return;
        };
        let characters = PlayableCharacters::load(mods);
        if characters.get(id).is_some_and(|c| c.data.unlocked) {
            self.character_id = id.to_string();
            self.characters = characters;
        }
    }

    /// Loads playable characters and the current character's Freeplay style (honouring
    /// script overrides from [`MenuScriptLook`]).
    pub(crate) fn refresh_character_and_style(
        &mut self,
        mods: &ModRegistry,
        look: Option<&MenuScriptLook>,
    ) {
        self.characters = PlayableCharacters::load(mods);
        let style_id = look
            .and_then(|l| l.freeplay_style.clone())
            .or_else(|| {
                self.characters
                    .get(&self.character_id)
                    .map(|c| c.data.freeplay_style.clone())
            })
            .unwrap_or_else(|| DEFAULT_PLAYABLE_CHARACTER.to_string());
        self.style = load_freeplay_style(mods, &style_id);
    }

    /// Loads the album for `(song, difficulty)` when it differs from the currently loaded one.
    pub(crate) fn refresh_album(
        &mut self,
        mods: &ModRegistry,
        song: Option<&FreeplaySongEntry>,
        difficulty: &str,
    ) {
        let wanted_id = song.and_then(|s| {
            self.chart_for(&s.charts, difficulty)
                .or_else(|| s.charts.first())
                .and_then(|c| c.album.clone())
        });
        self.album_official = song.is_none()
            || wanted_id
                .as_deref()
                .is_some_and(|id| is_base_album(mods, id));
        if wanted_id == self.album_id {
            return;
        }
        self.album = wanted_id.as_deref().and_then(|id| load_album(mods, id));
        self.album_id = wanted_id;
    }

    /// Starts computing ratings for every song chart on a background thread (no disk cache;
    /// the 166 base charts take ~0.09 s).
    pub(crate) fn start_background_ratings(
        &mut self,
        mods: &ModRegistry,
        songs: &[FreeplaySongEntry],
    ) {
        if self.ratings_started {
            return;
        }
        self.ratings_started = true;
        let mods_clone = mods.clone();
        let jobs: Vec<(String, Vec<FreeplayChart>)> = songs
            .iter()
            .map(|s| (s.id.clone(), s.charts.clone()))
            .collect();
        let (tx, rx) = mpsc::channel();
        self.rating_rx = Some(Mutex::new(rx));
        let _ = std::thread::Builder::new()
            .name("freeplay-ratings".to_string())
            .spawn(move || {
                let mut map = HashMap::new();
                for (song_id, charts) in jobs {
                    let computed = song_ratings(&mods_clone, &song_id, &charts);
                    for (chart, raw_rating) in charts.iter().zip(computed) {
                        if let Some(value) = raw_rating {
                            map.insert((song_id.clone(), chart.difficulty.clone()), value);
                            map.entry((song_id.clone(), chart.base_difficulty.clone()))
                                .or_insert(value);
                        }
                    }
                }
                let _ = tx.send(map);
            });
    }

    /// Drains finished background ratings into `self.ratings`.
    pub(crate) fn poll_ratings(&mut self) {
        let done = if let Some(rx_lock) = &self.rating_rx {
            rx_lock
                .lock()
                .ok()
                .and_then(|rx| rx.try_recv().ok())
                .map(|map| {
                    self.ratings = map;
                })
                .is_some()
        } else {
            false
        };
        if done {
            self.rating_rx = None;
        }
    }

    /// Returns the exact rating for `(song_id, diff)` if computed.
    pub(crate) fn rating_for(&self, song_id: &str, diff: &str) -> Option<f64> {
        self.ratings
            .get(&(song_id.to_string(), diff.to_string()))
            .copied()
    }

    /// [`Self::exact_song_rating`] rounded half up, as the capsules and stars show it.
    pub(crate) fn song_rating(&self, song: &FreeplaySongEntry, diff: &str) -> Option<i32> {
        let exact = self.exact_song_rating(song, diff)?;
        Some(i32::try_from(rating::display_rating(exact)).unwrap_or(i32::MAX))
    }

    /// Rating of the chart `diff` plays for the current character (see [`Self::chart_for`]).
    pub(crate) fn exact_song_rating(&self, song: &FreeplaySongEntry, diff: &str) -> Option<f64> {
        let chart = self.chart_for(&song.charts, diff)?;
        self.rating_for(&song.id, &chart.difficulty)
    }

    /// The chart of `song` the selector's `difficulty` (a base id such as `easy`) plays for the
    /// current character: its variation the character can play (Darnell's `bf-easy` for BF),
    /// else the first chart whose engine or base id matches.
    pub(crate) fn chart_for<'a>(
        &self,
        charts: &'a [FreeplayChart],
        difficulty: &str,
    ) -> Option<&'a FreeplayChart> {
        if let Some(player) = self.characters.get(&self.character_id) {
            let shown = self.characters.charts_for(player, charts);
            if let Some(chart) = shown
                .iter()
                .find(|c| c.base_difficulty == difficulty || c.difficulty == difficulty)
            {
                return Some(chart);
            }
            if !shown.is_empty() {
                return None;
            }
        }
        charts
            .iter()
            .find(|c| c.difficulty == difficulty || c.base_difficulty == difficulty)
    }

    /// V-Slice `SongRegistry.listAllDifficulties(currentCharacterId)`: the base difficulties
    /// the selector offers the current character over all songs, defaults first. Without a
    /// playable character, every song's base difficulties.
    pub(crate) fn difficulty_list(&self, songs: &[FreeplaySongEntry]) -> Vec<String> {
        let list = match self.characters.get(&self.character_id) {
            Some(player) => self
                .characters
                .difficulties_for(player, songs.iter().map(|s| s.charts.as_slice())),
            None => {
                let mut out: Vec<String> = Vec::new();
                for chart in songs.iter().flat_map(|s| &s.charts) {
                    if !out.contains(&chart.base_difficulty) {
                        out.push(chart.base_difficulty.clone());
                    }
                }
                out.sort_by(|a, b| crate::ui::freeplay_data::compare_difficulty_ids(a, b));
                out
            }
        };
        if list.is_empty() {
            crate::ui::main_menu::STORY_DIFFICULTIES
                .iter()
                .map(|d| (*d).to_string())
                .collect()
        } else {
            list
        }
    }

    /// Song indices visible after applying script sorting/hiding, difficulty availability,
    /// playable character ownership rules, and the current letter sort.
    pub(crate) fn visible_indices(
        &self,
        songs: &[FreeplaySongEntry],
        base_visible: &[usize],
        save: Option<&GameSave>,
        look: Option<&MenuScriptLook>,
    ) -> Vec<usize> {
        let current_player = self.characters.get(&self.character_id);
        let mut out = base_visible
            .iter()
            .copied()
            .filter(|&idx| {
                let Some(song) = songs.get(idx) else {
                    return false;
                };
                if look.is_some_and(|l| l.is_freeplay_hidden(&song.id)) {
                    return false;
                }
                if let Some(player) = current_player
                    && !song.charts.is_empty()
                    && self.characters.charts_for(player, &song.charts).is_empty()
                {
                    return false;
                }
                let is_fav = save.is_some_and(|s| s.is_favorite(&song.id));
                self.letter_sort.matches(&song.name, is_fav)
            })
            .collect::<Vec<_>>();
        if self.letter_sort.sorts_alphabetically() {
            out.sort_by_cached_key(|&idx| songs.get(idx).map(|s| s.name.to_lowercase()));
        }
        out
    }

    /// The songs the V-Slice view lists: those with a chart of `difficulty` the current
    /// character can play, in script or week order, under the current letter sort.
    pub(crate) fn song_list(
        &self,
        songs: &[FreeplaySongEntry],
        difficulty: &str,
        save: Option<&GameSave>,
        look: Option<&MenuScriptLook>,
    ) -> Vec<usize> {
        let mut base: Vec<usize> = songs
            .iter()
            .enumerate()
            .filter(|(_, song)| {
                if song.charts.is_empty() {
                    song.difficulties.iter().any(|d| d == difficulty)
                } else {
                    self.chart_for(&song.charts, difficulty).is_some()
                }
            })
            .map(|(i, _)| i)
            .collect();
        if let Some(look) = look {
            base.sort_by_key(|&i| songs.get(i).map(|s| (look.freeplay_priority(&s.id), i)));
        }
        self.visible_indices(songs, &base, save, look)
    }

    /// Capsule slot of the selection: 0 is Random, songs start at 1.
    pub(crate) fn selected_slot(&self, song_idx: usize) -> usize {
        if self.random_selected {
            return 0;
        }
        self.list
            .iter()
            .position(|&i| i == song_idx)
            .map_or(0, |pos| pos + 1)
    }

    /// Moves the selection by `delta` capsules, wrapping, Random included.
    pub(crate) fn step_selection(&mut self, song_idx: &mut usize, delta: isize) {
        let count = self.list.len() as isize + 1;
        let slot = (self.selected_slot(*song_idx) as isize + delta).rem_euclid(count) as usize;
        self.select_slot(song_idx, slot);
    }

    fn select_slot(&mut self, song_idx: &mut usize, slot: usize) {
        match slot.checked_sub(1).and_then(|i| self.list.get(i)) {
            Some(&song) => {
                *song_idx = song;
                self.random_selected = false;
            }
            None => self.random_selected = true,
        }
    }

    /// Replaces the list after a filter change: the selection stays when its song (or Random)
    /// is still listed, else moves to the first song.
    pub(crate) fn set_filtered_list(&mut self, list: Vec<usize>, song_idx: &mut usize) {
        self.list = list;
        if !self.random_selected && !self.list.contains(song_idx) {
            self.select_slot(song_idx, 1);
        }
    }

    /// Replaces the list after a difficulty change: the selection stays when its song has the
    /// new difficulty, else moves to the nearest listed song that does (`findClosestDiff`).
    pub(crate) fn set_difficulty_list(&mut self, list: Vec<usize>, song_idx: &mut usize) {
        if !self.random_selected && !list.contains(song_idx) {
            let current = self.list.iter().position(|i| i == song_idx).unwrap_or(0);
            let nearest = closest_song_with(&self.list, current, |i| list.contains(i));
            if let Some(&song) = nearest.and_then(|pos| self.list.get(pos)) {
                *song_idx = song;
            }
        }
        self.set_filtered_list(list, song_idx);
    }

    /// Picks a random index in `0..len` (returns `None` when `len == 0`).
    pub(crate) fn pick_random(len: usize) -> Option<usize> {
        if len == 0 {
            None
        } else {
            Some(pseudo_random_index(len))
        }
    }
}

pub(crate) fn poll_freeplay_ratings_system(mut model: ResMut<FreeplayModel>) {
    model.poll_ratings();
}
