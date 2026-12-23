use std::collections::HashMap;

use serde::Deserialize;

use super::super::types::{
    AudioTrackSpec, CharactersMeta, ResolvedAudioConfig, SkinsMeta, SongChart,
};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SongMetaFile {
    pub(super) song_name: Option<String>,
    #[serde(default)]
    pub(super) script: Option<bool>,
    #[serde(default)]
    pub(super) scripts: Option<bool>,
    #[serde(default, alias = "script_path")]
    pub(super) script_path: Option<String>,
    #[serde(default)]
    pub(super) base: SongMetaLayer,
    #[serde(default)]
    pub(super) difficulties: HashMap<String, SongMetaLayer>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct SongMetaLayer {
    pub(super) stage: Option<String>,
    pub(super) scroll_speed: Option<f64>,
    pub(super) lanes: Option<usize>,
    pub(super) characters: Option<CharactersMetaRaw>,
    pub(super) credits: Option<Vec<String>>,
    /// V-Slice album id (e.g. `volume1`, `expansion1`).
    pub(super) album: Option<String>,
    /// Optional external HTTPS cover URL for Discord Rich Presence.
    #[serde(
        alias = "discordCoverUrl",
        alias = "discord_cover_url",
        alias = "coverUrl"
    )]
    pub(super) album_cover_url: Option<String>,
    /// Sticker pack of the transition out of the results screen (`""` = the character's).
    pub(super) sticker_pack: Option<String>,
    /// Freeplay preview start (`0.0..=1.0` fraction of duration, or legacy ms `> 1.0`).
    pub(super) preview_start: Option<f64>,
    /// Freeplay preview end (`0.0..=1.0` fraction of duration, or legacy ms `> 1.0`).
    pub(super) preview_end: Option<f64>,
    /// Added to the computed Freeplay rating (difficulties only; see `rating::rating_bonus`).
    /// Kept as raw JSON so a wrong value is reported instead of failing the whole file.
    pub(super) rating_bonus: Option<serde_json::Value>,
    pub(super) skins: Option<SkinsMetaRaw>,
    pub(super) audio: Option<AudioMetaLayer>,
    #[serde(default)]
    pub(super) script: Option<bool>,
    #[serde(default)]
    pub(super) scripts: Option<bool>,
    #[serde(default, alias = "script_path")]
    pub(super) script_path: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct CharactersMetaRaw {
    pub(super) players: Option<Vec<String>>,
    pub(super) opponents: Option<Vec<String>>,
    pub(super) spectator: Option<Vec<String>>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct SkinsMetaRaw {
    pub(super) hud: Option<String>,
    pub(super) ui: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub(super) struct TimeChangeRaw {
    pub(super) t: f64,
    pub(super) bpm: f64,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct AudioMetaLayer {
    pub(super) bpm: Option<f64>,
    pub(super) time_changes: Option<Vec<TimeChangeRaw>>,
    pub(super) needs_voices: Option<bool>,
    pub(super) multi_vocal: Option<bool>,
    pub(super) instrumental: Option<HashMap<String, TrackSpecRaw>>,
    /// Alternate instrumentals by id, each shaped like `instrumental`.
    pub(super) alt_instrumentals: Option<HashMap<String, HashMap<String, TrackSpecRaw>>>,
    pub(super) vocals: Option<VocalsMetaRaw>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct VocalsMetaRaw {
    pub(super) player: Option<TrackSpecRaw>,
    pub(super) opponent: Option<TrackSpecRaw>,
    pub(super) spectator: Option<TrackSpecRaw>,
}

#[derive(Debug, Clone, Deserialize)]
pub(super) struct TrackSpecRaw {
    pub(super) file: String,
    #[serde(default)]
    pub(super) offset: f64,
    #[serde(default = "default_volume")]
    pub(super) vol: f32,
}

fn default_volume() -> f32 {
    1.0
}

pub(crate) const DEFAULT_PREVIEW_START: f64 = 0.0;
pub(crate) const DEFAULT_PREVIEW_END: f64 = 0.2;

/// Normalizes V-Slice `previewStart`/`previewEnd` into `(start_frac, end_frac)` within `0.0..=1.0`.
///
/// Defaults are `0.0` and `0.2`. Legacy values `> 1.0` are treated as milliseconds and divided
/// by `duration_ms` when `duration_ms > 0.0`. Then V-Slice's `get_previewStartTime` /
/// `get_previewEndTime` rules apply:
/// - if `start >= end || start > 1.0`, `start = 0.0`;
/// - if `start >= end || end > 1.0`, `end = 0.2`.
///
/// If the resulting range is still empty (`start >= end`, e.g. `start = 0.5, end = 1.5`),
/// both fall back to `(0.0, 0.2)`.
pub(crate) fn resolve_preview_range(
    raw_start: Option<f64>,
    raw_end: Option<f64>,
    duration_ms: f64,
) -> (f64, f64) {
    let normalize = |raw: Option<f64>, default: f64| -> f64 {
        let Some(v) = raw.filter(|v| v.is_finite()) else {
            return default;
        };
        if v < 0.0 {
            return 0.0;
        }
        if v > 1.0 && duration_ms.is_finite() && duration_ms > 0.0 {
            v / duration_ms
        } else {
            v
        }
    };

    let orig_start = normalize(raw_start, DEFAULT_PREVIEW_START);
    let orig_end = normalize(raw_end, DEFAULT_PREVIEW_END);

    let mut start = orig_start;
    let mut end = orig_end;
    if orig_start >= orig_end || orig_start > 1.0 {
        start = DEFAULT_PREVIEW_START;
    }
    if orig_start >= orig_end || orig_end > 1.0 {
        end = DEFAULT_PREVIEW_END;
    }
    if start >= end {
        return (DEFAULT_PREVIEW_START, DEFAULT_PREVIEW_END);
    }
    (start, end)
}

impl From<TrackSpecRaw> for AudioTrackSpec {
    fn from(raw: TrackSpecRaw) -> Self {
        Self {
            file: raw.file,
            offset_ms: raw.offset,
            volume: raw.vol,
        }
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct RawChartNote {
    pub(super) t: f64,
    pub(super) d: usize,
    #[serde(default)]
    pub(super) l: f64,
    #[serde(default)]
    pub(super) p: RawNoteP,
    #[serde(default)]
    pub(super) k: Option<String>,
}

/// A note's `p`: the side in the engine's chart format (`"pl"` / `"op"`), or V-Slice's note
/// parameters (`[{"n": name, "v": value}]`), whose side comes from `d` instead.
#[derive(Debug, Default)]
pub(super) enum RawNoteP {
    /// No `p`: a V-Slice note without parameters.
    #[default]
    Absent,
    Side(String),
    Params(Vec<RawNoteParam>),
}

#[derive(Debug, Deserialize)]
pub(super) struct RawNoteParam {
    pub(super) n: String,
    #[serde(default)]
    pub(super) v: serde_json::Value,
}

impl<'de> Deserialize<'de> for RawNoteP {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct PVisitor;

        impl<'de> serde::de::Visitor<'de> for PVisitor {
            type Value = RawNoteP;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a side (\"pl\" / \"op\") or a list of note parameters")
            }

            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Self::Value, E> {
                Ok(RawNoteP::Side(v.to_string()))
            }

            fn visit_unit<E: serde::de::Error>(self) -> Result<Self::Value, E> {
                Ok(RawNoteP::Absent)
            }

            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> Result<Self::Value, A::Error> {
                let mut params = Vec::with_capacity(seq.size_hint().unwrap_or(0));
                while let Some(param) = seq.next_element::<RawNoteParam>()? {
                    params.push(param);
                }
                Ok(RawNoteP::Params(params))
            }
        }

        deserializer.deserialize_any(PVisitor)
    }
}

pub(super) fn merge_metadata(
    song_id: &str,
    difficulty: &str,
    variation: &str,
    meta: &SongMetaFile,
    overlay: Option<&SongMetaLayer>,
) -> SongChart {
    let base = &meta.base;
    let mut chart = SongChart {
        song_id: song_id.to_string(),
        song_name: meta
            .song_name
            .clone()
            .unwrap_or_else(|| song_id.to_string()),
        difficulty: difficulty.to_string(),
        variation: variation.to_string(),
        stage_id: base
            .stage
            .clone()
            .unwrap_or_else(|| "mainStage".to_string()),
        scroll_speed: base.scroll_speed.unwrap_or(1.0),
        lanes: base.lanes.unwrap_or(4),
        credits: base.credits.clone().unwrap_or_default(),
        album: base
            .album
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string),
        album_cover_url: base
            .album_cover_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string),
        sticker_pack: base.sticker_pack.clone(),
        preview_start: base.preview_start.filter(|v| v.is_finite()),
        preview_end: base.preview_end.filter(|v| v.is_finite()),
        characters: apply_characters(CharactersMeta::default(), base.characters.as_ref()),
        skins: apply_skins(SkinsMeta::default(), base.skins.as_ref()),
        audio: apply_audio(ResolvedAudioConfig::default(), base.audio.as_ref()),
        ..Default::default()
    };

    if let Some(ov) = overlay {
        if let Some(stage) = &ov.stage {
            chart.stage_id = stage.clone();
        }
        if let Some(scroll_speed) = ov.scroll_speed {
            chart.scroll_speed = scroll_speed;
        }
        if let Some(lanes) = ov.lanes {
            chart.lanes = lanes;
        }
        if let Some(credits) = &ov.credits {
            chart.credits = credits.clone();
        }
        if let Some(album) = ov.album.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            chart.album = Some(album.to_string());
        }
        if let Some(url) = ov
            .album_cover_url
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            chart.album_cover_url = Some(url.to_string());
        }
        if let Some(pack) = &ov.sticker_pack {
            chart.sticker_pack = Some(pack.clone());
        }
        if let Some(start) = ov.preview_start.filter(|v| v.is_finite()) {
            chart.preview_start = Some(start);
        }
        if let Some(end) = ov.preview_end.filter(|v| v.is_finite()) {
            chart.preview_end = Some(end);
        }
        chart.characters = apply_characters(chart.characters, ov.characters.as_ref());
        chart.skins = apply_skins(chart.skins, ov.skins.as_ref());
        chart.audio = apply_audio(chart.audio, ov.audio.as_ref());
    }

    chart.scripts = overlay
        .and_then(|o| o.scripts.or(o.script))
        .or(meta.scripts)
        .or(meta.script)
        .or(base.scripts)
        .or(base.script)
        .unwrap_or(false);
    chart.script_path = overlay
        .and_then(|o| o.script_path.as_deref())
        .or(meta.script_path.as_deref())
        .or(base.script_path.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);

    chart.bpm = chart.audio.bpm;
    chart
}

fn apply_characters(
    mut current: CharactersMeta,
    layer: Option<&CharactersMetaRaw>,
) -> CharactersMeta {
    if let Some(c) = layer {
        if let Some(players) = &c.players {
            current.players = players.clone();
        }
        if let Some(opponents) = &c.opponents {
            current.opponents = opponents.clone();
        }
        if let Some(spectator) = &c.spectator {
            current.spectator = spectator.clone();
        }
    }
    current
}

fn apply_skins(mut current: SkinsMeta, layer: Option<&SkinsMetaRaw>) -> SkinsMeta {
    if let Some(s) = layer {
        if let Some(hud) = &s.hud {
            current.hud = hud.clone();
        }
        if let Some(ui) = &s.ui {
            current.ui = ui.clone();
        }
    }
    current
}

fn apply_audio(
    mut current: ResolvedAudioConfig,
    layer: Option<&AudioMetaLayer>,
) -> ResolvedAudioConfig {
    let Some(a) = layer else {
        return current;
    };
    if let Some(bpm) = a.bpm {
        current.bpm = bpm;
    }
    if let Some(tc) = &a.time_changes {
        current.time_changes = tc
            .iter()
            .filter(|c| c.bpm.is_finite() && c.bpm > 0.0 && c.t.is_finite())
            .map(|c| (c.t, c.bpm))
            .collect();
    }
    if let Some(needs_voices) = a.needs_voices {
        current.needs_voices = needs_voices;
    }
    if let Some(multi_vocal) = a.multi_vocal {
        current.multi_vocal = multi_vocal;
    }
    if let Some(inst) = &a.instrumental {
        current.instrumental = inst
            .iter()
            .map(|(k, v)| (k.clone(), AudioTrackSpec::from(v.clone())))
            .collect();
    }
    if let Some(alts) = &a.alt_instrumentals {
        current.alt_instrumentals = alts
            .iter()
            .filter(|(id, _)| !id.trim().is_empty())
            .map(|(id, stems)| {
                let stems = stems
                    .iter()
                    .map(|(k, v)| (k.clone(), AudioTrackSpec::from(v.clone())))
                    .collect();
                (id.trim().to_string(), stems)
            })
            .collect();
    }
    if let Some(vocals) = &a.vocals {
        if let Some(player) = &vocals.player {
            current.player_vocal = Some(AudioTrackSpec::from(player.clone()));
        }
        if let Some(opponent) = &vocals.opponent {
            current.opponent_vocal = Some(AudioTrackSpec::from(opponent.clone()));
        }
        if let Some(spectator) = &vocals.spectator {
            current.spectator_vocal = Some(AudioTrackSpec::from(spectator.clone()));
        }
    }
    current
}
