pub mod difficulty;
mod metadata;
pub mod rating;
mod scripts;

use std::collections::BTreeMap;
#[cfg(test)]
use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bevy::prelude::Resource;
use heaven_app::resolve_assets_dir;
use serde::de::{DeserializeSeed, Deserializer, IgnoredAny, MapAccess, Visitor};

use crate::core::missing_assets::report_missing;
use crate::mods::ModRegistry;
use crate::play::hud::subtitles::{
    SubtitleConfig, SubtitleConfigPatch, SubtitleCue, parse_subtitles_auto,
};
use crate::scripting::ScriptValue;
use crate::utils::constants::{DEFAULT_DIFFICULTY, DEFAULT_VARIATION, KEY_COUNT};

use super::notes::{NoteParams, SongNoteData};
use super::types::SongChart;
pub(crate) use metadata::resolve_preview_range;
use metadata::{RawChartNote, RawNoteP, SongMetaFile, merge_metadata};

pub use scripts::append_song_sidecar_scripts;

#[derive(Resource, Debug, Clone)]
pub struct SongSelection {
    pub song_id: String,
    pub difficulty: String,
    pub variation: String,
    /// Alternate instrumental id (`audio.altInstrumentals`); empty for the chart's own.
    pub instrumental: String,
}

impl Default for SongSelection {
    fn default() -> Self {
        Self {
            song_id: "blammed".to_string(),
            difficulty: DEFAULT_DIFFICULTY.to_string(),
            variation: DEFAULT_VARIATION.to_string(),
            instrumental: String::new(),
        }
    }
}

pub fn song_root_dir(song_id: &str) -> PathBuf {
    resolve_assets_dir()
        .join("gameplay")
        .join("songs")
        .join(song_id)
}

pub fn song_asset_path(song_id: &str, file: &str) -> String {
    format!("gameplay/songs/{song_id}/song/{file}")
}

pub fn song_asset_path_in(mods: &ModRegistry, song_id: &str, file: &str) -> String {
    for rel in [
        format!("gameplay/songs/{song_id}/song/{file}"),
        format!("songs/{song_id}/song/{file}"),
        format!("songs/{song_id}/{file}"),
    ] {
        if let Some(asset_path) = mods.resolve_asset_server_path(&rel) {
            return asset_path;
        }
    }
    song_asset_path(song_id, file)
}

/// Difficulties of a song for switching from the pause menu: the meta's keys that are engine
/// difficulties (see [`difficulty::DIFFICULTIES`]), of the current one's variation, easiest
/// first. Falls back to `current_difficulty` when the meta cannot be read.
pub fn list_song_difficulties_in(
    mods: &ModRegistry,
    song_id: &str,
    current_difficulty: &str,
) -> Vec<String> {
    let meta_path = mods
        .resolve_file(&format!("gameplay/songs/{song_id}/chart/meta.json"))
        .or_else(|| mods.resolve_file(&format!("songs/{song_id}/chart/meta.json")))
        .or_else(|| mods.resolve_file(&format!("songs/{song_id}/meta.json")))
        .unwrap_or_else(|| song_root_dir(song_id).join("chart").join("meta.json"));

    let Ok(meta_raw) = fs::read_to_string(&meta_path) else {
        return vec![current_difficulty.to_string()];
    };
    let Ok(meta) = serde_json::from_str::<SongMetaFile>(&meta_raw) else {
        return vec![current_difficulty.to_string()];
    };
    song_difficulties_for_switch(meta.difficulties.keys(), current_difficulty)
}

/// Engine difficulties among `keys` with the same variation prefix as `current` (any when none
/// has it), lowercase and easiest first; `current` alone when none is left.
pub(crate) fn song_difficulties_for_switch<'a>(
    keys: impl IntoIterator<Item = &'a String>,
    current: &str,
) -> Vec<String> {
    let all: Vec<String> = keys
        .into_iter()
        .filter_map(|k| difficulty::canonical_difficulty(k))
        .collect();
    let want_pico = current.to_ascii_lowercase().starts_with("pico-");
    let mut out: Vec<String> = all
        .iter()
        .filter(|k| k.starts_with("pico-") == want_pico)
        .cloned()
        .collect();
    if out.is_empty() {
        out = all;
    }
    if out.is_empty() {
        out.push(current.to_string());
    }
    out.sort_by(|a, b| difficulty::compare_difficulties(a, b));
    out.dedup();
    out
}

pub fn load_song_chart_in(
    mods: &ModRegistry,
    song_id: &str,
    difficulty: &str,
    variation: &str,
) -> Result<SongChart, String> {
    // Where the base game would have the song: the registry's own assets folder.
    let base_song_dir = mods.assets_dir.join("gameplay").join("songs").join(song_id);
    let meta_path = resolve_chart_file(mods, song_id, "meta.json")
        .unwrap_or_else(|| base_song_dir.join("chart").join("meta.json"));
    let notes_path = resolve_chart_file(mods, song_id, "notes.json")
        .unwrap_or_else(|| base_song_dir.join("chart").join("notes.json"));
    let events_path = resolve_chart_file(mods, song_id, "events.json")
        .unwrap_or_else(|| base_song_dir.join("chart").join("events.json"));

    // A chart file that cannot be used is reported as a missing asset: the play scene cannot
    // start without it, and the error panel / crash report list it with its owner.
    let report = |path: &Path, reason: String, message: String| -> String {
        report_missing(mods.to_asset_server_path(path), reason);
        message
    };
    let read_reason = |e: &std::io::Error| match e.kind() {
        std::io::ErrorKind::NotFound => "not found".to_string(),
        _ => e.to_string(),
    };

    let meta_raw = fs::read_to_string(&meta_path).map_err(|e| {
        report(
            &meta_path,
            read_reason(&e),
            format!("failed to read {}: {e}", meta_path.display()),
        )
    })?;
    let meta: SongMetaFile = serde_json::from_str(&meta_raw).map_err(|e| {
        report(
            &meta_path,
            format!("invalid JSON: {e}"),
            format!("failed to parse {}: {e}", meta_path.display()),
        )
    })?;

    let notes_raw = fs::read_to_string(&notes_path).map_err(|e| {
        report(
            &notes_path,
            read_reason(&e),
            format!("failed to read {}: {e}", notes_path.display()),
        )
    })?;

    let diff_key = difficulty::canonical_difficulty(difficulty)
        .ok_or_else(|| difficulty::unsupported_difficulty_message(difficulty))?;
    let notes = chart_notes_from_json(&notes_raw, &diff_key)
        .map_err(|e| {
            report(
                &notes_path,
                format!("invalid chart: {e}"),
                format!("failed to parse {}: {e}", notes_path.display()),
            )
        })?
        .ok_or_else(|| {
            report(
                &notes_path,
                format!("no '{diff_key}' chart"),
                format!(
                    "difficulty '{diff_key}' not found in {}",
                    notes_path.display()
                ),
            )
        })?;

    let overlay = meta
        .difficulties
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(&diff_key))
        .map(|(_, v)| v);

    let effective_variation = difficulty::resolve_variation(&diff_key, variation);
    let mut chart = merge_metadata(song_id, &diff_key, &effective_variation, &meta, overlay);
    chart.events = crate::play::camera::events::load_song_events(&events_path, &diff_key);
    chart.player_notes = notes.player_notes;
    chart.opponent_notes = notes.opponent_notes;
    chart.length_ms = notes.length_ms;
    chart.source_hash = chart_source_hash(&meta_raw, &notes_raw, &fs::read(&events_path).ok());

    Ok(chart)
}

/// One difficulty of [`song_difficulty_charts`].
#[derive(Debug, Clone)]
pub(crate) struct DifficultyChart {
    /// Metadata merged as loading the chart would merge it, without notes or events.
    pub(crate) chart: SongChart,
    /// `difficulties.<id>.ratingBonus`; 0 when absent or invalid.
    pub(crate) rating_bonus: f64,
}

/// The difficulties of a song's `meta.json`, with what is wrong in them.
#[derive(Debug, Clone, Default)]
pub(crate) struct SongDifficultyCharts {
    pub(crate) charts: Vec<DifficultyChart>,
    /// Invalid `ratingBonus` values, for the error panel.
    pub(crate) problems: Vec<String>,
}

/// Every engine difficulty in a song's `chart/meta.json` (`meta_raw`), easiest first (see
/// [`difficulty::compare_difficulties`]). Other difficulty keys are skipped with a warning.
pub(crate) fn song_difficulty_charts(
    song_id: &str,
    meta_raw: &str,
) -> Result<SongDifficultyCharts, serde_json::Error> {
    let meta: SongMetaFile = serde_json::from_str(meta_raw.trim_start_matches('\u{feff}'))?;
    let mut keys: Vec<(String, &String)> = Vec::new();
    for key in meta.difficulties.keys() {
        match difficulty::canonical_difficulty(key) {
            Some(id) if !keys.iter().any(|(k, _)| *k == id) => keys.push((id, key)),
            Some(_) => {}
            None => bevy::log::warn!(
                "song '{song_id}': ignoring difficulty '{key}': {}",
                difficulty::unsupported_difficulty_message(key)
            ),
        }
    }
    keys.sort_by(|(a, _), (b, _)| difficulty::compare_difficulties(a, b));
    let mut out = SongDifficultyCharts::default();
    if meta.base.rating_bonus.is_some() {
        out.problems
            .push("base.ratingBonus is ignored: put it under difficulties.<id>".to_string());
    }
    for (id, key) in keys {
        let layer = meta.difficulties.get(key);
        let variation = difficulty::resolve_variation(&id, DEFAULT_VARIATION);
        let chart = merge_metadata(song_id, &id, &variation, &meta, layer);
        let rating_bonus = match layer.and_then(|l| l.rating_bonus.as_ref()) {
            None => 0.0,
            Some(value) => rating::rating_bonus(value).unwrap_or_else(|reason| {
                out.problems.push(format!("difficulties.{key}: {reason}"));
                0.0
            }),
        };
        out.charts.push(DifficultyChart {
            chart,
            rating_bonus,
        });
    }
    Ok(out)
}

/// The file `name` (`notes.json`, `meta.json`, …) of a song's chart, where a chart load
/// looks for it: `gameplay/songs/<id>/chart/`, then the older `songs/<id>/chart/` and
/// `songs/<id>/` layouts.
pub(crate) fn resolve_chart_file(mods: &ModRegistry, song_id: &str, name: &str) -> Option<PathBuf> {
    mods.resolve_file(&format!("gameplay/songs/{song_id}/chart/{name}"))
        .or_else(|| mods.resolve_file(&format!("songs/{song_id}/chart/{name}")))
        .or_else(|| mods.resolve_file(&format!("songs/{song_id}/{name}")))
}

/// Hex BLAKE3 of a chart's files (replays use it to tell that a chart changed).
pub(crate) fn chart_source_hash(meta: &str, notes: &str, events: &Option<Vec<u8>>) -> String {
    let mut hasher = blake3::Hasher::new();
    for part in [
        meta.as_bytes(),
        notes.as_bytes(),
        events.as_deref().unwrap_or_default(),
    ] {
        hasher.update(&(part.len() as u64).to_le_bytes());
        hasher.update(part);
    }
    hasher.finalize().to_hex().to_string()
}

/// Notes of one difficulty, split per strumline and sorted by time.
#[derive(Debug)]
pub(crate) struct ChartNotes {
    pub(crate) player_notes: Vec<SongNoteData>,
    pub(crate) opponent_notes: Vec<SongNoteData>,
    /// Last note end (at least 10 s) plus 2 s, in milliseconds.
    pub(crate) length_ms: f64,
}

/// Parses the notes of `diff_key` (lowercase) from a `notes.json` document, a map of
/// difficulty name to note list. Only the selected difficulty is deserialized; the other
/// lists are skipped after a syntax check. An exact key match wins over a case-insensitive
/// one; returns `Ok(None)` when no key matches.
pub(crate) fn chart_notes_from_json(
    raw: &str,
    diff_key: &str,
) -> Result<Option<ChartNotes>, serde_json::Error> {
    let mut de = serde_json::Deserializer::from_str(raw);
    let selected = DifficultyNotesSeed { diff_key }.deserialize(&mut de)?;
    de.end()?;
    Ok(selected.map(|notes| build_chart_notes(&notes)))
}

/// Reference implementation kept for the equivalence test: deserializes every difficulty.
#[cfg(test)]
pub(crate) fn chart_notes_from_json_all_difficulties(
    raw: &str,
    diff_key: &str,
) -> Result<Option<ChartNotes>, serde_json::Error> {
    let all_charts: HashMap<String, Vec<RawChartNote>> = serde_json::from_str(raw)?;
    Ok(all_charts
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(diff_key))
        .map(|(_, v)| build_chart_notes(v)))
}

struct DifficultyNotesSeed<'a> {
    diff_key: &'a str,
}

impl<'de> DeserializeSeed<'de> for DifficultyNotesSeed<'_> {
    type Value = Option<Vec<RawChartNote>>;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<Self::Value, D::Error> {
        deserializer.deserialize_map(self)
    }
}

impl<'de> Visitor<'de> for DifficultyNotesSeed<'_> {
    type Value = Option<Vec<RawChartNote>>;

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("a map of difficulty names to note lists")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
        let mut exact = None;
        let mut folded = None;
        while let Some(key) = map.next_key::<String>()? {
            if key == self.diff_key {
                // Duplicate keys: the last one wins, as with a `HashMap`.
                exact = Some(map.next_value::<Vec<RawChartNote>>()?);
            } else if folded.is_none() && key.eq_ignore_ascii_case(self.diff_key) {
                folded = Some(map.next_value::<Vec<RawChartNote>>()?);
            } else {
                map.next_value::<IgnoredAny>()?;
            }
        }
        Ok(exact.or(folded))
    }
}

/// The parameters of a V-Slice note by name (the first entry of a repeated name wins), or
/// `None` when it has none.
fn note_params(p: &RawNoteP) -> Option<NoteParams> {
    let RawNoteP::Params(list) = p else {
        return None;
    };
    if list.is_empty() {
        return None;
    }
    let mut params = BTreeMap::new();
    for param in list {
        params
            .entry(param.n.clone())
            .or_insert_with(|| ScriptValue::from_json(&param.v));
    }
    Some(Arc::new(params))
}

fn build_chart_notes(raw_notes: &[RawChartNote]) -> ChartNotes {
    let mut player_notes = Vec::new();
    let mut opponent_notes = Vec::new();
    let mut max_end_ms: f64 = 10_000.0;
    for (idx, note) in raw_notes.iter().enumerate() {
        let end_ms = note.t + note.l.max(0.0);
        if end_ms > max_end_ms {
            max_end_ms = end_ms;
        }
        let (is_player, is_opponent, params) = match &note.p {
            RawNoteP::Side(side) => (
                side.eq_ignore_ascii_case("pl"),
                side.eq_ignore_ascii_case("op"),
                None,
            ),
            // V-Slice: `d` 0-3 is the player's strumline, 4-7 the opponent's.
            RawNoteP::Absent | RawNoteP::Params(_) => (
                note.d / KEY_COUNT == 0,
                note.d / KEY_COUNT == 1,
                note_params(&note.p),
            ),
        };
        let parsed = SongNoteData {
            id: idx,
            time_ms: note.t,
            direction: note.d % KEY_COUNT,
            sustain_length_ms: note.l.max(0.0),
            kind: note.k.clone(),
            low_priority: false,
            scoreable: is_player,
            params,
        };
        if is_player {
            player_notes.push(parsed);
        } else if is_opponent {
            opponent_notes.push(parsed);
        }
    }
    player_notes.sort_by(|a, b| a.time_ms.total_cmp(&b.time_ms));
    opponent_notes.sort_by(|a, b| a.time_ms.total_cmp(&b.time_ms));
    ChartNotes {
        player_notes,
        opponent_notes,
        length_ms: max_end_ms + 2000.0,
    }
}

fn effective_subtitle_variation(chart: &SongChart) -> Option<String> {
    let var = chart.variation.trim();
    if !var.is_empty() && !var.eq_ignore_ascii_case(DEFAULT_VARIATION) {
        return Some(var.to_ascii_lowercase());
    }
    let diff = chart.difficulty.trim().to_ascii_lowercase();
    if diff == "pico" || diff.starts_with("pico-") {
        return Some("pico".to_string());
    }
    if diff == "erect" || diff == "nightmare" {
        return Some("erect".to_string());
    }
    None
}

/// Loaded song lyrics track + optional per-song config sidecar (`subtitles.json`).
pub struct LoadedSongLyrics {
    pub cues: Vec<SubtitleCue>,
    pub config_patch: Option<SubtitleConfigPatch>,
}

/// Loads `song-lyrics[-{variation}].lrc` or `.srt` (plus optional `subtitles.json` sidecar)
/// for a song when present in base assets or active mods.
pub fn load_song_lyrics_for_chart_with_config(
    mods: &ModRegistry,
    chart: &SongChart,
    base_config: &SubtitleConfig,
) -> Option<LoadedSongLyrics> {
    let song_id = chart.song_id.trim();
    if song_id.is_empty() {
        return None;
    }
    let var = effective_subtitle_variation(chart);
    let stem = match &var {
        Some(v) => format!("song-lyrics-{v}"),
        None => "song-lyrics".to_string(),
    };

    // Optional per-song JSON config override (e.g. subtitles.json or song-lyrics[-var].json)
    let mut effective_cfg = base_config.clone();
    let mut config_patch: Option<SubtitleConfigPatch> = None;
    for cfg_rel in [
        format!("gameplay/songs/{song_id}/subtitles/subtitles.json"),
        format!("songs/{song_id}/subtitles/subtitles.json"),
        format!("gameplay/songs/{song_id}/subtitles/{stem}.json"),
        format!("songs/{song_id}/subtitles/{stem}.json"),
    ] {
        if let Ok(raw_cfg) = mods.read_to_string_merged(&cfg_rel)
            && let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw_cfg)
        {
            let patch = SubtitleConfigPatch::from_json_value(&val);
            effective_cfg.apply_patch(&patch);
            config_patch = Some(patch);
        }
    }

    for ext in ["lrc", "srt"] {
        let file_name = format!("{stem}.{ext}");
        for rel in [
            format!("gameplay/songs/{song_id}/subtitles/{file_name}"),
            format!("songs/{song_id}/subtitles/{file_name}"),
        ] {
            if let Ok(raw) = mods.read_to_string_merged(&rel) {
                let cues = parse_subtitles_auto(&raw, Some(&rel), &effective_cfg);
                if !cues.is_empty() {
                    return Some(LoadedSongLyrics { cues, config_patch });
                }
            }
        }
    }
    None
}

/// Loads `song-lyrics[-{variation}].lrc` or `.srt` using default subtitle configuration.
#[cfg(test)]
pub fn load_song_lyrics_for_chart(
    mods: &ModRegistry,
    chart: &SongChart,
) -> Option<Vec<SubtitleCue>> {
    load_song_lyrics_for_chart_with_config(mods, chart, &SubtitleConfig::default())
        .map(|loaded| loaded.cues)
}
