//! Story weeks and Freeplay songs as the menus list them: loading them from the mods, their
//! difficulties and display names.

use super::*;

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
    /// Story level the song is listed under (V-Slice's `levelId`), if any.
    pub(crate) level_id: Option<String>,
}

/// Difficulties offered by Story Mode, in selector order.
pub(crate) const STORY_DIFFICULTIES: [&str; 3] = ["easy", "normal", "hard"];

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

pub(super) fn load_story_weeks(mods: &ModRegistry) -> Vec<StoryWeekEntry> {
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
pub(super) fn load_freeplay_songs(
    mods: &ModRegistry,
    weeks: &[StoryWeekEntry],
) -> Vec<FreeplaySongEntry> {
    let mut entries = Vec::new();
    let all_dirs: Vec<String> = mods
        .list_dir("gameplay/songs")
        .into_iter()
        .filter(|id| mods.resolve_dir(&format!("gameplay/songs/{id}")).is_some())
        .collect();
    let mut dirs: Vec<(String, String, CapsuleLabel, Option<String>)> = Vec::new();
    for week in weeks {
        for song in &week.songs {
            if all_dirs.contains(song) && !dirs.iter().any(|(id, ..)| id == song) {
                dirs.push((
                    song.clone(),
                    week.background.clone(),
                    week.capsule.clone(),
                    Some(week.id.clone()),
                ));
            }
        }
    }
    for id in all_dirs {
        if !dirs.iter().any(|(existing, ..)| *existing == id) {
            dirs.push((id, String::new(), CapsuleLabel::default(), None));
        }
    }
    for (id, color, week_label, level_id) in dirs {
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
            level_id,
        });
    }
    entries
}
