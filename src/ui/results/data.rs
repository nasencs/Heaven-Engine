//! Data of the results screen: playable characters
//! (`gameplay/playable-characters/<id>/<id>.json`), the rank of a play and what each rank shows
//! and plays.

use std::collections::HashMap;

use serde::Deserialize;

use crate::mods::ModRegistry;
use crate::play::hud::judgement::{ClearRank, Tallies};

pub const PLAYABLE_CHARACTERS_DIR: &str = "gameplay/playable-characters";
pub const DEFAULT_PLAYABLE_CHARACTER: &str = "bf";

/// The parts of a playable character file the results screen and Freeplay read. Other fields
/// (Freeplay DJ, character select, …) are kept in the file and ignored here.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayableCharacterData {
    /// Stage characters (chart `players`) this playable character owns.
    #[serde(default)]
    pub owned_chars: Vec<String>,
    /// Also list charts played as a stage character that no playable character owns.
    #[serde(default)]
    pub show_unowned_chars: bool,
    /// Freeplay style id (`ui/freeplay/styles/<id>/<id>.json`).
    #[serde(default = "default_freeplay_style")]
    pub freeplay_style: String,
    #[serde(default, rename = "freeplayDJ")]
    pub freeplay_dj: Option<FreeplayDjData>,
    #[serde(default)]
    pub sticker_pack: Option<String>,
    #[serde(default)]
    pub results: Option<PlayerResultsData>,
    #[serde(default = "default_true")]
    pub unlocked: bool,
    /// `charSelect`: a character without it is not in the character select.
    #[serde(default)]
    pub char_select: Option<CharSelectData>,
}

fn default_true() -> bool {
    true
}

/// `charSelect` section of a playable character.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CharSelectData {
    /// Slot in the grid; the next free one when it is taken.
    pub position: Option<i64>,
    pub asset_path: Option<String>,
    pub character_data: Option<CharSelectSpriteData>,
    pub gf: Option<CharSelectGfData>,
    pub pixel_icon_offsets: Option<[f32; 2]>,
}

/// `charSelect.gf`: the partner on the left.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CharSelectGfData {
    pub asset_path: Option<String>,
    pub character_data: Option<CharSelectSpriteData>,
}

/// How a character select sprite is loaded and animated.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CharSelectSpriteData {
    pub asset_path: Option<String>,
    /// `animateatlas` (default), `sparrow`, `multisparrow` or `packer`.
    pub render_type: Option<String>,
    /// `None`: V-Slice's default frame labels.
    pub animations: Option<Vec<crate::animations::BaseAnimationData>>,
    /// Beats between idle bops (default 1).
    pub dance_every: Option<f32>,
    pub offsets: Option<[f32; 2]>,
}

impl Default for PlayableCharacterData {
    fn default() -> Self {
        Self {
            owned_chars: Vec::new(),
            show_unowned_chars: false,
            freeplay_style: default_freeplay_style(),
            freeplay_dj: None,
            sticker_pack: None,
            results: None,
            unlocked: true,
            char_select: None,
        }
    }
}

fn default_freeplay_style() -> String {
    DEFAULT_PLAYABLE_CHARACTER.to_string()
}

/// `freeplayDJ` section of a playable character (`gameplay/playable-characters/<id>/<id>.json`).
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FreeplayDjData {
    #[serde(default)]
    pub asset_path: Option<String>,
    #[serde(default)]
    pub text1: Option<String>,
    #[serde(default)]
    pub text2: Option<String>,
    #[serde(default)]
    pub text3: Option<String>,
    #[serde(default)]
    pub animations: Vec<FreeplayDjAnimation>,
    /// Frame ranges of the fist pump after a new rank.
    #[serde(default)]
    pub fist_pump: FistPumpFrames,
    #[serde(default)]
    pub char_select: Option<DjCharSelectData>,
}

/// `freeplayDJ.charSelect`.
#[derive(Debug, Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DjCharSelectData {
    /// Seconds the DJ's `charSelect` animation plays before Freeplay slides out.
    pub transition_delay: Option<f32>,
}

/// `freeplayDJ.fistPump`: the intro loops `intro*Start..=intro*End` until the rank slams,
/// then the clip plays on from `loop*Start`. An end of `-1` means no loop.
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct FistPumpFrames {
    pub intro_start_frame: i32,
    pub intro_end_frame: i32,
    pub loop_start_frame: i32,
    pub loop_end_frame: i32,
    pub intro_bad_start_frame: i32,
    pub intro_bad_end_frame: i32,
    pub loop_bad_start_frame: i32,
    pub loop_bad_end_frame: i32,
}

impl Default for FistPumpFrames {
    /// `PlayableCharacterData`'s defaults.
    fn default() -> Self {
        Self {
            intro_start_frame: 0,
            intro_end_frame: 0,
            loop_start_frame: 0,
            loop_end_frame: 0,
            intro_bad_start_frame: 0,
            intro_bad_end_frame: 0,
            loop_bad_start_frame: 0,
            loop_bad_end_frame: 0,
        }
    }
}

impl FistPumpFrames {
    /// `(start frame, loop segment)` of the intro (`loss` for a loss rank).
    pub fn intro(&self, loss: bool) -> (usize, Option<(usize, usize)>) {
        let (start, end) = if loss {
            (self.intro_bad_start_frame, self.intro_bad_end_frame)
        } else {
            (self.intro_start_frame, self.intro_end_frame)
        };
        Self::span(start, end)
    }

    /// `(start frame, loop segment)` after the slam.
    pub fn after_slam(&self, loss: bool) -> (usize, Option<(usize, usize)>) {
        let (start, end) = if loss {
            (self.loop_bad_start_frame, self.loop_bad_end_frame)
        } else {
            (self.loop_start_frame, self.loop_end_frame)
        };
        Self::span(start, end)
    }

    fn span(start: i32, end: i32) -> (usize, Option<(usize, usize)>) {
        let start = start.max(0) as usize;
        let segment = (end > -1).then(|| (start, (end.max(0) as usize).max(start)));
        (start, segment)
    }
}

impl FreeplayDjData {
    /// Finds the frame label or prefix mapped to a logical DJ animation (`intro`, `idle`,
    /// `confirm`, `fistPump`, `loss`, ...).
    pub fn animation_prefix(&self, name: &str) -> Option<&str> {
        self.animations
            .iter()
            .find(|a| a.name == name)
            .map(|a| a.prefix.as_str())
    }
}

/// One animation entry inside `freeplayDJ.animations`.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FreeplayDjAnimation {
    pub name: String,
    pub prefix: String,
}

/// `results` of a playable character: music and animations per rank.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlayerResultsData {
    /// Music folder per rank (`PERFECT_GOLD`, `PERFECT`, `EXCELLENT`, `GREAT`, `GOOD`, `SHIT`).
    #[serde(default)]
    pub music: HashMap<String, String>,
    pub perfect_gold: Option<Vec<ResultsAnimationData>>,
    pub perfect: Option<Vec<ResultsAnimationData>>,
    pub excellent: Option<Vec<ResultsAnimationData>>,
    pub great: Option<Vec<ResultsAnimationData>>,
    pub good: Option<Vec<ResultsAnimationData>>,
    pub loss: Option<Vec<ResultsAnimationData>>,
}

/// One animation of a rank on the results screen.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ResultsAnimationData {
    /// `animateatlas` (Adobe Animate texture atlas folder) or `sparrow` (PNG + XML).
    #[serde(default = "default_render_type")]
    pub render_type: String,
    pub asset_path: Option<String>,
    #[serde(default)]
    pub start_frame_label: StartFrameLabel,
    /// `both` (default), `naughty` (only with the naughtyness preference on) or `safe`.
    #[serde(default)]
    pub filter: Option<String>,
    pub z_index: Option<i32>,
    pub offsets: Option<[f32; 2]>,
    /// Seconds after the character's cue.
    pub delay: Option<f32>,
    pub scale: Option<f32>,
    pub looped: Option<bool>,
    pub loop_frame: Option<usize>,
    pub loop_frame_label: Option<String>,
    /// Sound played when the animation starts.
    pub sound: Option<String>,
    pub apply_stage_matrix: Option<bool>,
    /// Engine addition: scales the first element of atlas symbols (flash symbols drawn tiny in
    /// the source file).
    #[serde(default)]
    pub symbol_scales: Vec<SymbolScale>,
}

fn default_render_type() -> String {
    "animateatlas".to_string()
}

/// `startFrameLabel`: one label, or (engine addition) a list of labels tried in order, each
/// taken with its `chance` in percent; an entry without `chance` always matches.
#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum StartFrameLabel {
    One(String),
    Choices(Vec<LabelChoice>),
}

impl Default for StartFrameLabel {
    fn default() -> Self {
        Self::One(String::new())
    }
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct LabelChoice {
    pub label: String,
    #[serde(default)]
    pub chance: Option<f64>,
}

impl StartFrameLabel {
    /// Picks the label to start with; `roll` returns a number in `[0, 100)`. An empty label
    /// plays the whole timeline.
    pub fn pick(&self, mut roll: impl FnMut() -> f64) -> String {
        match self {
            Self::One(label) => label.clone(),
            Self::Choices(choices) => choices
                .iter()
                .find(|c| c.chance.is_none_or(|chance| roll() < chance))
                .map(|c| c.label.clone())
                .unwrap_or_default(),
        }
    }
}

/// `symbolScales` entry: like the original game's `scaleElement(element, scale, offset)`.
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct SymbolScale {
    pub symbol: String,
    pub scale: f32,
    #[serde(default)]
    pub offset: f32,
}

impl ResultsAnimationData {
    /// Whether the animation is shown with the given naughtyness preference.
    pub fn passes_filter(&self, naughty: bool) -> bool {
        match self.filter.as_deref().map(str::trim) {
            Some(f) if f.eq_ignore_ascii_case("naughty") => naughty,
            Some(f) if f.eq_ignore_ascii_case("safe") => !naughty,
            _ => true,
        }
    }

    pub fn is_sparrow(&self) -> bool {
        self.render_type.trim().eq_ignore_ascii_case("sparrow")
    }

    /// `assetPath` without the original game's `library:` prefix.
    pub fn asset_path(&self) -> Option<&str> {
        self.asset_path
            .as_deref()
            .map(strip_library)
            .filter(|p| !p.is_empty())
    }
}

/// Drops an asset library prefix (`shared:path` → `path`).
pub fn strip_library(path: &str) -> &str {
    path.split_once(':').map_or(path, |(_, rest)| rest).trim()
}

/// Ranks from best to worst, the order the per-rank fallbacks walk.
const RANK_ORDER: [ClearRank; 6] = ClearRank::ALL;

fn rank_music_key(rank: ClearRank) -> &'static str {
    match rank {
        ClearRank::Marvelous => "PERFECT_GOLD",
        ClearRank::Perfect => "PERFECT",
        ClearRank::Excellent => "EXCELLENT",
        ClearRank::Great => "GREAT",
        ClearRank::Good => "GOOD",
        ClearRank::Loss => "SHIT",
    }
}

/// Rank as menu scripts see it: `perfect_gold`, `perfect`, `excellent`, `great`, `good` or
/// `shit` (the names of the playable character's `results` keys).
pub fn rank_script_id(rank: ClearRank) -> String {
    rank_music_key(rank).to_ascii_lowercase()
}

/// Ranks to try for `rank`: itself, then worse ranks, then better ones.
fn rank_fallbacks(rank: ClearRank) -> impl Iterator<Item = ClearRank> {
    let idx = rank.index();
    RANK_ORDER[idx..]
        .iter()
        .copied()
        .chain(RANK_ORDER[..idx].iter().rev().copied())
}

impl PlayerResultsData {
    fn rank_list(&self, rank: ClearRank) -> Option<&Vec<ResultsAnimationData>> {
        match rank {
            ClearRank::Marvelous => self.perfect_gold.as_ref(),
            ClearRank::Perfect => self.perfect.as_ref(),
            ClearRank::Excellent => self.excellent.as_ref(),
            ClearRank::Great => self.great.as_ref(),
            ClearRank::Good => self.good.as_ref(),
            ClearRank::Loss => self.loss.as_ref(),
        }
    }

    /// Animations of `rank`. A rank the file leaves out uses the nearest rank it has (worse
    /// ranks first), so a character can define only the ranks it changes.
    pub fn animations(&self, rank: ClearRank) -> &[ResultsAnimationData] {
        rank_fallbacks(rank)
            .find_map(|r| self.rank_list(r))
            .map_or(&[], Vec::as_slice)
    }

    /// Music folder of `rank`, with the same fallback as [`Self::animations`].
    pub fn music(&self, rank: ClearRank) -> Option<&str> {
        rank_fallbacks(rank)
            .find_map(|r| self.music.get(rank_music_key(r)))
            .map(|p| strip_library(p))
            .filter(|p| !p.is_empty())
    }
}

/// Music the base game plays for `rank` when a character sets none.
pub fn default_results_music(rank: ClearRank) -> &'static str {
    match rank {
        ClearRank::Marvelous | ClearRank::Perfect => {
            "gameplay/playable-characters/bf/results/music/results-perfect"
        }
        ClearRank::Excellent => "gameplay/playable-characters/bf/results/music/results-excellent",
        ClearRank::Great | ClearRank::Good => {
            "gameplay/playable-characters/bf/results/music/results-normal"
        }
        ClearRank::Loss => "gameplay/playable-characters/bf/results/music/results-shit",
    }
}

/// Intro and loop files of a results music folder: `<dir>/<name>-intro.ogg` and
/// `<dir>/<name>.ogg`, `<name>` being the folder's last component.
pub fn music_files(music_dir: &str) -> (String, String) {
    let dir = music_dir.trim().trim_end_matches('/');
    let name = dir.rsplit('/').next().unwrap_or(dir);
    (
        format!("{dir}/{name}-intro.ogg"),
        format!("{dir}/{name}.ogg"),
    )
}

/// Reads `gameplay/playable-characters/<id>/<id>.json`.
pub fn load_playable_character(mods: &ModRegistry, id: &str) -> Option<PlayableCharacterData> {
    let id = id.trim();
    if id.is_empty() || id.contains(['/', '\\']) || id.contains("..") {
        return None;
    }
    let raw = mods
        .read_to_string(&format!("{PLAYABLE_CHARACTERS_DIR}/{id}/{id}.json"))
        .ok()?;
    match serde_json::from_str(raw.trim_start_matches('\u{feff}')) {
        Ok(data) => Some(data),
        Err(err) => {
            bevy::log::warn!("[Results] playable character '{id}': {err}");
            None
        }
    }
}

/// Playable character whose results a stage character uses: the one that lists it in
/// `ownedChars`, else a playable character with that exact id, else `bf`.
pub fn results_character_id(mods: &ModRegistry, stage_character: &str) -> String {
    let wanted = stage_character.trim();
    let ids = mods.list_dir_entries(PLAYABLE_CHARACTERS_DIR);
    let owners: Vec<(String, Vec<String>)> = ids
        .iter()
        .filter_map(|id| load_playable_character(mods, id).map(|d| (id.clone(), d.owned_chars)))
        .collect();
    owner_of(&owners, wanted).unwrap_or_else(|| DEFAULT_PLAYABLE_CHARACTER.to_string())
}

/// [`results_character_id`] over already read `(id, ownedChars)` pairs.
pub fn owner_of(owners: &[(String, Vec<String>)], stage_character: &str) -> Option<String> {
    if stage_character.is_empty() {
        return None;
    }
    owners
        .iter()
        .find(|(_, owned)| owned.iter().any(|c| c == stage_character))
        .or_else(|| owners.iter().find(|(id, _)| id == stage_character))
        .map(|(id, _)| id.clone())
}

/// The original game's `Scoring.calculateRank`: gold perfect when every note was a sick,
/// otherwise by completion `(sick + good - missed) / totalNotes`. A play without notes is a
/// loss.
pub fn results_rank(tallies: &Tallies) -> ClearRank {
    if tallies.total_notes == 0 {
        return ClearRank::Loss;
    }
    if tallies.sick == tallies.total_notes {
        return ClearRank::Marvelous;
    }
    let completion = completion(tallies);
    if completion >= 1.0 {
        ClearRank::Perfect
    } else if completion >= 0.90 {
        ClearRank::Excellent
    } else if completion >= 0.80 {
        ClearRank::Great
    } else if completion >= 0.60 {
        ClearRank::Good
    } else {
        ClearRank::Loss
    }
}

fn completion(tallies: &Tallies) -> f64 {
    if tallies.total_notes == 0 {
        return 0.0;
    }
    ((f64::from(tallies.sick) + f64::from(tallies.good) - f64::from(tallies.missed))
        / f64::from(tallies.total_notes))
    .clamp(0.0, 1.0)
}

/// Clear percent the screen counts up to (floored).
pub fn clear_percent(tallies: &Tallies) -> u32 {
    (completion(tallies) * 100.0).floor() as u32
}

/// osu!lazer accuracy of a play, for the results screen (osu!lazer judges a hold's head and
/// tail separately, so V-Slice's completion would pass 100 %).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LazerAccuracy {
    /// Sum of judgement weights earned.
    pub earned: f64,
    /// Sum of the top weight over every judgement.
    pub max: f64,
    /// Every judgement was the top tier (osu!lazer's PERFECT).
    pub top_tier_only: bool,
}

impl LazerAccuracy {
    /// Sums a story level's songs.
    pub fn combine(level: Option<Self>, song: Option<Self>) -> Option<Self> {
        match (level, song) {
            (Some(a), Some(b)) => Some(Self {
                earned: a.earned + b.earned,
                max: a.max + b.max,
                top_tier_only: a.top_tier_only && b.top_tier_only,
            }),
            (a, b) => a.or(b),
        }
    }

    fn ratio(self) -> f64 {
        if self.max > 0.0 {
            (self.earned / self.max).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }
}

/// Rank of a play: from the osu!lazer accuracy when there is one (gold when every judgement
/// is the top tier, then the same 90/80/60 % steps as V-Slice), otherwise [`results_rank`].
pub fn results_rank_with(tallies: &Tallies, lazer: Option<LazerAccuracy>) -> ClearRank {
    let Some(lazer) = lazer else {
        return results_rank(tallies);
    };
    if lazer.max <= 0.0 {
        return ClearRank::Loss;
    }
    if lazer.top_tier_only {
        return ClearRank::Marvelous;
    }
    let ratio = lazer.ratio();
    if ratio >= 1.0 {
        ClearRank::Perfect
    } else if ratio >= 0.90 {
        ClearRank::Excellent
    } else if ratio >= 0.80 {
        ClearRank::Great
    } else if ratio >= 0.60 {
        ClearRank::Good
    } else {
        ClearRank::Loss
    }
}

/// Clear percent: the osu!lazer accuracy when there is one, else [`clear_percent`].
pub fn clear_percent_with(tallies: &Tallies, lazer: Option<LazerAccuracy>) -> u32 {
    match lazer {
        Some(lazer) => (lazer.ratio() * 100.0).floor() as u32,
        None => clear_percent(tallies),
    }
}

/// Fraction of the play cleared, 0–1: osu!lazer accuracy when given, else V-Slice completion.
pub fn completion_with(tallies: &Tallies, lazer: Option<LazerAccuracy>) -> f64 {
    match lazer {
        Some(lazer) => lazer.ratio(),
        None => completion(tallies),
    }
}

/// Sums the tallies of a story level's songs (the original game's `combineTallies`).
pub fn combine_tallies(level: &Tallies, song: &Tallies) -> Tallies {
    Tallies {
        sick: level.sick + song.sick,
        good: level.good + song.good,
        bad: level.bad + song.bad,
        shit: level.shit + song.shit,
        missed: level.missed + song.missed,
        combo: song.combo,
        max_combo: level.max_combo.max(song.max_combo),
        total_notes_hit: level.total_notes_hit + song.total_notes_hit,
        total_notes: level.total_notes + song.total_notes,
        combo_breaks: level.combo_breaks + song.combo_breaks,
    }
}

/// When each part of the screen starts for a rank, in seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RankTiming {
    pub music_s: f32,
    pub character_s: f32,
    pub flash_s: f32,
    pub highscore_s: f32,
}

pub fn rank_timing(rank: ClearRank) -> RankTiming {
    let f = |frames: f32| frames / 24.0;
    match rank {
        ClearRank::Marvelous | ClearRank::Perfect => RankTiming {
            music_s: f(95.0),
            character_s: f(95.0),
            flash_s: f(129.0),
            highscore_s: f(140.0),
        },
        ClearRank::Excellent => RankTiming {
            music_s: 0.0,
            character_s: f(97.0),
            flash_s: f(122.0),
            highscore_s: f(140.0),
        },
        ClearRank::Great => RankTiming {
            music_s: f(5.0),
            character_s: f(95.0),
            flash_s: f(109.0),
            highscore_s: f(129.0),
        },
        ClearRank::Good => RankTiming {
            music_s: f(3.0),
            character_s: f(95.0),
            flash_s: f(107.0),
            highscore_s: f(127.0),
        },
        ClearRank::Loss => RankTiming {
            music_s: f(2.0),
            character_s: f(95.0),
            flash_s: f(186.0),
            highscore_s: f(207.0),
        },
    }
}

/// Horizontal scrolling and vertical rank text images.
pub fn rank_text_images(rank: ClearRank) -> (&'static str, &'static str) {
    match rank {
        ClearRank::Marvelous | ClearRank::Perfect => (
            "ui/results/rank-text/scroll-perfect.png",
            "ui/results/rank-text/text-perfect.png",
        ),
        ClearRank::Excellent => (
            "ui/results/rank-text/scroll-excellent.png",
            "ui/results/rank-text/text-excellent.png",
        ),
        ClearRank::Great => (
            "ui/results/rank-text/scroll-great.png",
            "ui/results/rank-text/text-great.png",
        ),
        ClearRank::Good => (
            "ui/results/rank-text/scroll-good.png",
            "ui/results/rank-text/text-good.png",
        ),
        ClearRank::Loss => (
            "ui/results/rank-text/scroll-loss.png",
            "ui/results/rank-text/text-loss.png",
        ),
    }
}

/// Artist from chart credits (`Artist: <name>`), for the `<song> by <artist>` title.
pub fn credits_artist(credits: &[String]) -> Option<String> {
    credits.iter().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        (key.trim().eq_ignore_ascii_case("artist") && !value.trim().is_empty())
            .then(|| value.trim().to_string())
    })
}

/// Sticker pack for the transition out of the results screen: a script's choice, then the
/// song's `stickerPack`, then the playable character's, then `default`.
pub fn resolve_sticker_pack(
    script: Option<&str>,
    song: Option<&str>,
    character: Option<&str>,
) -> String {
    [script, song, character]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|id| !id.is_empty())
        .unwrap_or(crate::ui::stickers::DEFAULT_STICKER_PACK)
        .to_string()
}
