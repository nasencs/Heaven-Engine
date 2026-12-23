//! The player's save data (`save.json` in the user data folder): best song and level scores.
//!
//! Follows the original game's rules (`Save.applySongRank`, `Save.setLevelScore`): a song keeps
//! its best score, and separately the tallies of its best rank; a story level keeps its best
//! score. Botplay, practice mode and playback rates other than 1x are not saved (see
//! `PlayState::end_song`).
//!
//! The file is versioned and written atomically. Fields this version does not know are kept,
//! so a save opened by an older engine loses nothing. A file that cannot be parsed is moved
//! aside (`save.corrupt-<unix time>.json`) and reported in the error panel; a file from a newer
//! engine version is read but never overwritten.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use bevy::log::warn;
use bevy::prelude::Resource;
use serde::{Deserialize, Serialize};

use crate::core::missing_assets::report_user_file;
use crate::play::hud::judgement::{ClearRank, Tallies};
use crate::ui::results::data::{LazerAccuracy, completion_with, results_rank_with};
use crate::utils::constants::DEFAULT_VARIATION;

/// Version written to `save.json`; files with a higher one are read-only.
pub const SAVE_VERSION: u32 = 1;

type Extra = BTreeMap<String, serde_json::Value>;

/// Tallies as saved, with the original game's field names.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SavedTallies {
    pub sick: u32,
    pub good: u32,
    pub bad: u32,
    pub shit: u32,
    pub missed: u32,
    pub combo: u32,
    pub max_combo: u32,
    pub total_notes_hit: u32,
    pub total_notes: u32,
    pub combo_breaks: u32,
}

impl From<&Tallies> for SavedTallies {
    fn from(t: &Tallies) -> Self {
        Self {
            sick: t.sick,
            good: t.good,
            bad: t.bad,
            shit: t.shit,
            missed: t.missed,
            combo: t.combo,
            max_combo: t.max_combo,
            total_notes_hit: t.total_notes_hit,
            total_notes: t.total_notes,
            combo_breaks: t.combo_breaks,
        }
    }
}

impl From<&SavedTallies> for Tallies {
    fn from(t: &SavedTallies) -> Self {
        Self {
            sick: t.sick,
            good: t.good,
            bad: t.bad,
            shit: t.shit,
            missed: t.missed,
            combo: t.combo,
            max_combo: t.max_combo,
            total_notes_hit: t.total_notes_hit,
            total_notes: t.total_notes,
            combo_breaks: t.combo_breaks,
        }
    }
}

/// osu!lazer accuracy of a play scored with osu!lazer scoring.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SavedLazerAccuracy {
    pub earned: f64,
    pub max: f64,
    pub top_tier_only: bool,
}

impl From<LazerAccuracy> for SavedLazerAccuracy {
    fn from(l: LazerAccuracy) -> Self {
        Self {
            earned: l.earned,
            max: l.max,
            top_tier_only: l.top_tier_only,
        }
    }
}

impl From<SavedLazerAccuracy> for LazerAccuracy {
    fn from(l: SavedLazerAccuracy) -> Self {
        Self {
            earned: l.earned,
            max: l.max,
            top_tier_only: l.top_tier_only,
        }
    }
}

/// A saved score: the best score, and the tallies (and osu!lazer accuracy) of the best rank.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ScoreRecord {
    pub score: i64,
    pub tallies: SavedTallies,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lazer_accuracy: Option<SavedLazerAccuracy>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl ScoreRecord {
    pub fn new(score: i64, tallies: &Tallies, lazer: Option<LazerAccuracy>) -> Self {
        Self {
            score,
            tallies: tallies.into(),
            lazer_accuracy: lazer.map(Into::into),
            extra: Extra::new(),
        }
    }

    pub fn rank(&self) -> ClearRank {
        results_rank_with(&(&self.tallies).into(), self.lazer())
    }

    /// Fraction of the play cleared, 0–1 (what the menus show as accuracy).
    pub fn completion(&self) -> f64 {
        completion_with(&(&self.tallies).into(), self.lazer())
    }

    fn lazer(&self) -> Option<LazerAccuracy> {
        self.lazer_accuracy.map(Into::into)
    }
}

/// `true` when `a` is a better rank than `b` (`ClearRank::ALL` goes best first).
fn rank_better(a: ClearRank, b: ClearRank) -> bool {
    a.index() < b.index()
}

/// The original game's `applySongRank`: the higher score, with the tallies of the better rank
/// (the previous ones when their rank or completion is higher).
pub fn merge_song_record(previous: Option<&ScoreRecord>, new: ScoreRecord) -> ScoreRecord {
    let Some(previous) = previous else {
        return new;
    };
    let keep_old =
        rank_better(previous.rank(), new.rank()) || previous.completion() > new.completion();
    let (tallies, lazer_accuracy) = if keep_old {
        (previous.tallies.clone(), previous.lazer_accuracy)
    } else {
        (new.tallies, new.lazer_accuracy)
    };
    ScoreRecord {
        score: previous.score.max(new.score),
        tallies,
        lazer_accuracy,
        extra: previous.extra.clone(),
    }
}

/// Key a score is saved under for `difficulty` of `variation`: the difficulty id, prefixed with
/// the variation when the id does not carry one already and it is not `default` or `erect`
/// (`hard` of `pico` → `pico-hard`).
pub fn score_key(difficulty: &str, variation: &str) -> String {
    let difficulty = difficulty.trim().to_ascii_lowercase();
    let variation = variation.trim().to_ascii_lowercase();
    if variation.is_empty()
        || variation == DEFAULT_VARIATION
        || variation == "erect"
        || difficulty.contains('-')
    {
        difficulty
    } else {
        format!("{variation}-{difficulty}")
    }
}

/// Scores by song (or level) id, then by [`score_key`].
pub type ScoreTable = BTreeMap<String, BTreeMap<String, ScoreRecord>>;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SavedScores {
    pub songs: ScoreTable,
    pub levels: ScoreTable,
    #[serde(flatten)]
    pub extra: Extra,
}

/// Difficulties V-Slice's `hasBeatenSong` / `hasBeatenLevel` check when given none.
pub const DEFAULT_BEATEN_DIFFICULTIES: [&str; 3] = ["easy", "normal", "hard"];

impl SavedScores {
    /// V-Slice `Save.hasBeatenSong`: a positive score on any of `difficulties` (of `variation`,
    /// see [`score_key`]).
    pub fn has_beaten_song(&self, song_id: &str, difficulties: &[String], variation: &str) -> bool {
        has_positive_score(&self.songs, song_id, difficulties, variation)
    }

    /// V-Slice `Save.hasBeatenLevel`: a positive story score on any of `difficulties`.
    pub fn has_beaten_level(
        &self,
        level_id: &str,
        difficulties: &[String],
        variation: &str,
    ) -> bool {
        has_positive_score(&self.levels, level_id, difficulties, variation)
    }
}

fn has_positive_score(
    table: &ScoreTable,
    id: &str,
    difficulties: &[String],
    variation: &str,
) -> bool {
    let Some(scores) = table.get(id) else {
        return false;
    };
    difficulties.iter().any(|difficulty| {
        scores
            .get(&score_key(difficulty, variation))
            .is_some_and(|record| record.score > 0)
    })
}

/// Contents of `save.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SaveData {
    pub version: u32,
    pub scores: SavedScores,
    #[serde(default)]
    pub favorites: Vec<String>,
    /// Playable characters whose lock was already opened in the character select.
    pub characters_seen: Vec<String>,
    /// The character select's intro video already played (V-Slice's `oldChar`).
    pub old_char: bool,
    /// Playable character Freeplay opens with; `None` until one is picked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub freeplay_character: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for SaveData {
    fn default() -> Self {
        Self {
            version: SAVE_VERSION,
            scores: SavedScores::default(),
            favorites: Vec::new(),
            characters_seen: vec!["bf".to_string()],
            old_char: false,
            freeplay_character: None,
            extra: Extra::new(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    #[error("cannot write '{path}': {source}")]
    Io { path: String, source: io::Error },
    #[error("cannot encode the save data: {0}")]
    Encode(#[from] serde_json::Error),
}

/// The loaded save, written back after every saved score.
#[derive(Resource, Debug, Default)]
pub struct GameSave {
    data: SaveData,
    /// `None`: kept in memory only (`GameSave::default()`).
    path: Option<PathBuf>,
    /// Never written (unreadable file, or a newer version's).
    read_only: bool,
}

impl GameSave {
    /// The save in the platform's user data folder.
    pub fn load_default() -> Self {
        Self::load(heaven_app::resolve_user_paths().save_file())
    }

    pub fn load(path: impl Into<PathBuf>) -> Self {
        let path = path.into();
        let raw = match fs::read_to_string(&path) {
            Ok(raw) => raw,
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                return Self::empty_at(path);
            }
            Err(err) => {
                report_user_file(
                    &path,
                    format!("cannot read the save ({err}); scores are not saved"),
                );
                return Self {
                    read_only: true,
                    ..Self::empty_at(path)
                };
            }
        };
        match serde_json::from_str::<SaveData>(&raw) {
            Ok(data) if data.version > SAVE_VERSION => {
                report_user_file(
                    &path,
                    format!(
                        "made by a newer engine (save version {}); scores are not saved",
                        data.version
                    ),
                );
                Self {
                    data,
                    path: Some(path),
                    read_only: true,
                }
            }
            Ok(data) => Self {
                data,
                path: Some(path),
                read_only: false,
            },
            Err(err) => Self::set_aside_corrupt(path, &err),
        }
    }

    fn empty_at(path: PathBuf) -> Self {
        Self {
            data: SaveData::default(),
            path: Some(path),
            read_only: false,
        }
    }

    /// Moves an unreadable save aside so a new one can start without losing it.
    fn set_aside_corrupt(path: PathBuf, err: &serde_json::Error) -> Self {
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let aside = path.with_file_name(format!("save.corrupt-{stamp}.json"));
        match fs::rename(&path, &aside) {
            Ok(()) => {
                report_user_file(
                    &path,
                    format!(
                        "invalid save data ({err}); moved to {} and started a new save",
                        aside.file_name().map_or_else(
                            || aside.display().to_string(),
                            |name| { name.to_string_lossy().into_owned() }
                        )
                    ),
                );
                Self::empty_at(path)
            }
            Err(io_err) => {
                report_user_file(
                    &path,
                    format!(
                        "invalid save data ({err}), cannot move it ({io_err}); scores are not saved"
                    ),
                );
                Self {
                    read_only: true,
                    ..Self::empty_at(path)
                }
            }
        }
    }

    /// Every saved song and level score.
    pub fn scores(&self) -> &SavedScores {
        &self.data.scores
    }

    pub fn song_score(&self, song_id: &str, key: &str) -> Option<&ScoreRecord> {
        self.data.scores.songs.get(song_id)?.get(key)
    }

    pub fn level_score(&self, level_id: &str, key: &str) -> Option<&ScoreRecord> {
        self.data.scores.levels.get(level_id)?.get(key)
    }

    pub fn is_favorite(&self, song_id: &str) -> bool {
        self.data.favorites.iter().any(|id| id == song_id)
    }

    pub fn is_character_seen(&self, id: &str) -> bool {
        self.data.characters_seen.iter().any(|c| c == id)
    }

    /// Whether the character select's intro video already played.
    pub fn char_select_intro_seen(&self) -> bool {
        self.data.old_char
    }

    pub fn freeplay_character(&self) -> Option<&str> {
        self.data.freeplay_character.as_deref()
    }

    /// Applies `change` to the character select's part of the save and writes it when it
    /// changed something.
    pub fn update_characters(&mut self, change: impl FnOnce(&mut SaveData)) {
        if self.read_only {
            return;
        }
        let before = self.data.clone();
        change(&mut self.data);
        if self.data != before {
            self.flush_or_report();
        }
    }

    /// Toggles `song_id` in the favorites list and returns its new favorite state.
    pub fn toggle_favorite(&mut self, song_id: &str) -> bool {
        if self.read_only {
            return self.is_favorite(song_id);
        }
        if let Some(pos) = self.data.favorites.iter().position(|id| id == song_id) {
            self.data.favorites.remove(pos);
            false
        } else {
            self.data.favorites.push(song_id.to_string());
            true
        }
    }

    /// Saves a song's result; `true` when its score beats the saved one (a new highscore).
    pub fn record_song(&mut self, song_id: &str, key: &str, record: ScoreRecord) -> bool {
        let previous = self.song_score(song_id, key);
        let new_highscore = previous.is_none_or(|p| record.score > p.score);
        let merged = merge_song_record(previous, record);
        if previous != Some(&merged) {
            self.data
                .scores
                .songs
                .entry(song_id.to_string())
                .or_default()
                .insert(key.to_string(), merged);
            self.flush_or_report();
        }
        new_highscore
    }

    /// Saves a story level's result when its score beats the saved one; `true` when it did.
    pub fn record_level(&mut self, level_id: &str, key: &str, record: ScoreRecord) -> bool {
        let previous = self.level_score(level_id, key);
        if previous.is_some_and(|p| record.score <= p.score) {
            return false;
        }
        let extra = previous.map(|p| p.extra.clone()).unwrap_or_default();
        self.data
            .scores
            .levels
            .entry(level_id.to_string())
            .or_default()
            .insert(key.to_string(), ScoreRecord { extra, ..record });
        self.flush_or_report();
        true
    }

    fn flush_or_report(&self) {
        if let Err(err) = self.flush() {
            warn!("{err}");
            if let Some(path) = &self.path {
                report_user_file(path, format!("scores not saved: {err}"));
            }
        }
    }

    /// Writes the save (to a temporary file first, then renamed over the old one).
    pub fn flush(&self) -> Result<(), SaveError> {
        let Some(path) = self.path.as_deref().filter(|_| !self.read_only) else {
            return Ok(());
        };
        let json = serde_json::to_string_pretty(&self.data)?;
        write_atomic(path, json.as_bytes())
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), SaveError> {
    let io_err = |source: io::Error| SaveError::Io {
        path: path.display().to_string(),
        source,
    };
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(io_err)?;
    }
    let tmp = path.with_extension("json.tmp");
    {
        use std::io::Write;
        let mut file = fs::File::create(&tmp).map_err(io_err)?;
        file.write_all(bytes).map_err(io_err)?;
        file.sync_all().map_err(io_err)?;
    }
    fs::rename(&tmp, path).map_err(io_err)
}
