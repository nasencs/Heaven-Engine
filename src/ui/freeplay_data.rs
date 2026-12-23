//! Freeplay data shared by both Freeplay views: the charts of each song, the playable
//! characters that choose between them, albums and Freeplay styles. Follows V-Slice's
//! `preview/public-playtest` data (`AlbumData`, `FreeplayStyleData`, `PlayerData`) and its song
//! list rules (`getVariationsByCharacter`, `listAllDifficulties`, `findClosestDiff`).

use std::cmp::Ordering;

use serde::Deserialize;

use crate::core::missing_assets::{report_missing, report_unresolved};
use crate::mods::ModRegistry;
use crate::play::song::difficulty::{DIFFICULTIES, base_difficulty};
use crate::play::song::{DifficultyChart, chart_notes_from_json, rating, resolve_chart_file};
use crate::ui::results::data::{
    DEFAULT_PLAYABLE_CHARACTER, PLAYABLE_CHARACTERS_DIR, PlayableCharacterData,
    load_playable_character,
};

/// Variations listed first, in this order, before the others alphabetically (V-Slice
/// `Constants.DEFAULT_VARIATION_LIST`).
const DEFAULT_VARIATION_ORDER: [&str; 4] = ["default", "erect", "pico", "bf"];

/// One playable chart of a song, as Freeplay lists it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FreeplayChart {
    /// Engine difficulty id (`hard`, `pico-hard`).
    pub(crate) difficulty: String,
    /// The difficulty the selector shows (`hard` for `pico-hard`).
    pub(crate) base_difficulty: String,
    /// Chart variation (`default`, `erect`, `pico`).
    pub(crate) variation: String,
    /// Stage character the player controls (`players[0]`); it decides which playable
    /// characters list the chart.
    pub(crate) player: String,
    /// Album id (`volume1`), from the difficulty or the song's base data.
    pub(crate) album: Option<String>,
    /// Stage opponent character (`opponents[0]`), used for the capsule pixel icon.
    pub(crate) opponent: String,
    /// Starting BPM of this chart, shown inside the Freeplay capsule.
    pub(crate) bpm: f64,
    /// The modder's `ratingBonus`, added to the computed rating (see [`song_ratings`]).
    pub(crate) rating_bonus: f64,
    /// Ids of the chart's alternate instrumentals (`audio.altInstrumentals`), sorted.
    pub(crate) alt_instrumentals: Vec<String>,
}

impl FreeplayChart {
    pub(crate) fn from_chart(entry: &DifficultyChart) -> Self {
        let chart = &entry.chart;
        Self {
            difficulty: chart.difficulty.clone(),
            base_difficulty: base_difficulty(&chart.difficulty).to_string(),
            variation: chart.variation.clone(),
            player: chart
                .characters
                .players
                .first()
                .cloned()
                .unwrap_or_else(|| DEFAULT_PLAYABLE_CHARACTER.to_string()),
            album: chart.album.clone(),
            opponent: chart
                .characters
                .opponents
                .first()
                .cloned()
                .unwrap_or_else(|| DEFAULT_PLAYABLE_CHARACTER.to_string()),
            bpm: chart.bpm,
            rating_bonus: entry.rating_bonus,
            alt_instrumentals: chart.audio.alt_instrumentals.keys().cloned().collect(),
        }
    }
}

/// Ratings of a song's charts (see [`rating::final_rating`]), in `charts` order: `None` for a
/// chart whose notes cannot be read (the panel lists why).
pub(crate) fn song_ratings(
    mods: &ModRegistry,
    song_id: &str,
    charts: &[FreeplayChart],
) -> Vec<Option<f64>> {
    let rel = format!("gameplay/songs/{song_id}/chart/notes.json");
    let Some(path) = resolve_chart_file(mods, song_id, "notes.json") else {
        report_unresolved(rel, "not found");
        return vec![None; charts.len()];
    };
    let raw = match std::fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(err) => {
            report_missing(mods.to_asset_server_path(&path), err.to_string());
            return vec![None; charts.len()];
        }
    };
    charts
        .iter()
        .map(
            |chart| match chart_notes_from_json(&raw, &chart.difficulty) {
                Ok(Some(notes)) => Some(rating::final_rating(
                    &notes.player_notes,
                    chart.rating_bonus,
                )),
                Ok(None) => {
                    report_missing(
                        mods.to_asset_server_path(&path),
                        format!("no '{}' chart", chart.difficulty),
                    );
                    None
                }
                Err(err) => {
                    report_missing(
                        mods.to_asset_server_path(&path),
                        format!("invalid chart: {err}"),
                    );
                    None
                }
            },
        )
        .collect()
}

/// V-Slice `SortUtil.defaultsThenAlphabetically` over [`DEFAULT_VARIATION_ORDER`].
fn compare_variations(a: &str, b: &str) -> Ordering {
    let rank = |v: &str| {
        DEFAULT_VARIATION_ORDER
            .iter()
            .position(|d| *d == v)
            .unwrap_or(DEFAULT_VARIATION_ORDER.len())
    };
    rank(a).cmp(&rank(b)).then_with(|| a.cmp(b))
}

/// V-Slice `SortUtil.defaultsThenAlphabetically` over the full default difficulty list.
pub(crate) fn compare_difficulty_ids(a: &str, b: &str) -> std::cmp::Ordering {
    difficulty_rank(a)
        .cmp(&difficulty_rank(b))
        .then_with(|| a.cmp(b))
}

fn difficulty_rank(base: &str) -> usize {
    DIFFICULTIES
        .iter()
        .position(|d| *d == base)
        .unwrap_or(DIFFICULTIES.len())
}

/// A playable character file (`gameplay/playable-characters/<id>/<id>.json`).
#[derive(Debug, Clone)]
pub(crate) struct PlayableCharacter {
    pub(crate) id: String,
    pub(crate) data: PlayableCharacterData,
}

/// Every playable character the base game and the mods provide, by id.
#[derive(Debug, Clone, Default)]
pub(crate) struct PlayableCharacters {
    list: Vec<PlayableCharacter>,
}

impl PlayableCharacters {
    pub(crate) fn load(mods: &ModRegistry) -> Self {
        let mut ids = mods.list_dir_entries(PLAYABLE_CHARACTERS_DIR);
        ids.sort();
        ids.dedup();
        Self::from_list(
            ids.into_iter()
                .filter_map(|id| {
                    load_playable_character(mods, &id).map(|data| PlayableCharacter { id, data })
                })
                .collect(),
        )
    }

    pub(crate) fn from_list(list: Vec<PlayableCharacter>) -> Self {
        Self { list }
    }

    pub(crate) fn iter(&self) -> impl Iterator<Item = &PlayableCharacter> {
        self.list.iter()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    pub(crate) fn get(&self, id: &str) -> Option<&PlayableCharacter> {
        self.list.iter().find(|c| c.id == id)
    }

    /// Whether any playable character lists `stage_character` in `ownedChars`.
    pub(crate) fn is_owned(&self, stage_character: &str) -> bool {
        self.list
            .iter()
            .any(|c| c.data.owned_chars.iter().any(|o| o == stage_character))
    }

    /// V-Slice `PlayableCharacter.shouldShowCharacter`: `player` lists charts played as
    /// `stage_character` when it owns it, or, with `showUnownedChars`, when nobody owns it.
    pub(crate) fn shows(&self, player: &PlayableCharacter, stage_character: &str) -> bool {
        player.data.owned_chars.iter().any(|o| o == stage_character)
            || (player.data.show_unowned_chars && !self.is_owned(stage_character))
    }

    /// The charts of a song `player` can pick, one per shown difficulty: the first variation
    /// (in V-Slice order) whose player character `player` shows, easiest first.
    pub(crate) fn charts_for<'a>(
        &self,
        player: &PlayableCharacter,
        charts: &'a [FreeplayChart],
    ) -> Vec<&'a FreeplayChart> {
        let mut shown: Vec<&FreeplayChart> = charts
            .iter()
            .filter(|c| self.shows(player, &c.player))
            .collect();
        shown.sort_by(|a, b| compare_variations(&a.variation, &b.variation));
        let mut out: Vec<&FreeplayChart> = Vec::new();
        for chart in shown {
            if !out
                .iter()
                .any(|c| c.base_difficulty == chart.base_difficulty)
            {
                out.push(chart);
            }
        }
        out.sort_by_key(|c| difficulty_rank(&c.base_difficulty));
        out
    }

    /// V-Slice `SongRegistry.listAllDifficulties(characterId)`: every difficulty the selector
    /// offers `player`, over all songs, easiest first.
    pub(crate) fn difficulties_for<'a>(
        &self,
        player: &PlayableCharacter,
        songs: impl IntoIterator<Item = &'a [FreeplayChart]>,
    ) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for charts in songs {
            for chart in self.charts_for(player, charts) {
                if !out.contains(&chart.base_difficulty) {
                    out.push(chart.base_difficulty.clone());
                }
            }
        }
        out.sort_by(|a, b| compare_difficulty_ids(a, b));
        out
    }
}

/// V-Slice `findClosestDiff`: index of the song nearest to `current` (the earlier one on a
/// tie) among those `has_difficulty` accepts; `None` when none does.
pub(crate) fn closest_song_with<T>(
    songs: &[T],
    current: usize,
    has_difficulty: impl Fn(&T) -> bool,
) -> Option<usize> {
    songs
        .iter()
        .enumerate()
        .filter(|(_, song)| has_difficulty(song))
        .min_by_key(|(index, _)| index.abs_diff(current))
        .map(|(index, _)| index)
}

/// An album (`ui/freeplay/albums/<id>.json`).
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AlbumData {
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) artists: Vec<String>,
    /// Cover image, without extension.
    pub(crate) album_art_asset: String,
    /// Sparrow atlas of the title, without extension; empty shows no title.
    #[serde(default)]
    pub(crate) album_title_asset: String,
    #[serde(default)]
    pub(crate) album_title_offsets: [f32; 2],
    /// Replaces `OFFICIAL OST` in the Freeplay header.
    #[serde(default, rename = "albumOSTName")]
    pub(crate) album_ost_name: Option<String>,
}

/// A Freeplay style (`ui/freeplay/styles/<id>/<id>.json`): the look a playable character
/// gives the menu.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FreeplayStyleData {
    pub(crate) bg_asset: String,
    pub(crate) selector_asset: String,
    pub(crate) numbers_asset: String,
    pub(crate) capsule_asset: String,
    /// Capsule text colours (`#RRGGBB`): text, then its glow.
    pub(crate) capsule_text_colors: Vec<String>,
    /// Seconds before the menu starts taking input.
    #[serde(rename = "startDelay")]
    pub(crate) start_delay_s: f32,
}

/// `id` when it can name a data file (no path separators or `..`).
fn file_id(id: &str) -> Option<&str> {
    let id = id.trim();
    (!id.is_empty() && !id.contains(['/', '\\']) && !id.contains("..")).then_some(id)
}

/// Reads and parses a Freeplay data file. Missing or broken files are reported in the error
/// panel: they are referenced from a song or a playable character, so the menu needs them.
fn load_data<T: for<'de> Deserialize<'de>>(mods: &ModRegistry, rel: &str) -> Option<T> {
    let Some(path) = mods.resolve_file(rel) else {
        report_unresolved(rel, "not found");
        return None;
    };
    let raw = match std::fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(err) => {
            report_missing(mods.to_asset_server_path(&path), err.to_string());
            return None;
        }
    };
    match serde_json::from_str(raw.trim_start_matches('\u{feff}')) {
        Ok(data) => Some(data),
        Err(err) => {
            report_missing(
                mods.to_asset_server_path(&path),
                format!("invalid JSON: {err}"),
            );
            None
        }
    }
}

pub(crate) fn load_album(mods: &ModRegistry, id: &str) -> Option<AlbumData> {
    let id = file_id(id)?;
    load_data(mods, &format!("ui/freeplay/albums/{id}.json"))
}

/// Whether the base game ships album `id` (a mod may still replace its files).
pub(crate) fn is_base_album(mods: &ModRegistry, id: &str) -> bool {
    file_id(id).is_some_and(|id| {
        mods.assets_dir
            .join(format!("ui/freeplay/albums/{id}.json"))
            .is_file()
    })
}

pub(crate) fn load_freeplay_style(mods: &ModRegistry, id: &str) -> Option<FreeplayStyleData> {
    let id = file_id(id)?;
    load_data(mods, &format!("ui/freeplay/styles/{id}/{id}.json"))
}
