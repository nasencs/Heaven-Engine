//! The replay file (`.hrp`): `HRPL`, a little-endian `u16` format version, then a zlib stream
//! with a JSON header and two event lists.
//!
//! ```text
//! u32 header length, header JSON (ReplayHeader)
//! u32 key event count,  each: f64 song ms, u16 key index, u8 flags (bit 0: pressed)
//! u32 note input count, each: f64 song ms, f64 latency ms, u16 key index (0xFFFF: none),
//!                             u8 flags (bit 0: pressed, bits 1-2: lane)
//! ```
//!
//! Key indexes point into the header's `keys` table (Bevy `KeyCode` names), so the file does
//! not depend on how the engine numbers keys. Key events are every key the player pressed or
//! released (they drive what scripts and cutscenes read); note inputs are the presses and
//! releases the note judgement received, with their exact song time and latency.

use std::io::{Read, Write};

use bevy::prelude::KeyCode;
use flate2::Compression;
use flate2::read::ZlibDecoder;
use flate2::write::ZlibEncoder;
use serde::{Deserialize, Serialize};

use crate::core::input::controls::{keycode_pref_name, parse_keycode};
use crate::core::save::ScoreRecord;
use crate::play::notes::NoteDirection;

pub const REPLAY_MAGIC: &[u8; 4] = b"HRPL";
pub const REPLAY_FORMAT_VERSION: u16 = 1;
/// File extension of replays.
pub const REPLAY_EXTENSION: &str = "hrp";
/// Largest decompressed replay accepted (a long song has a few thousand events).
const MAX_PAYLOAD_BYTES: u64 = 64 * 1024 * 1024;
const NO_KEY: u16 = u16::MAX;

type Extra = std::collections::BTreeMap<String, serde_json::Value>;

/// Settings that change how a play goes, applied again when the replay plays.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ReplaySettings {
    pub downscroll: bool,
    pub middlescroll: bool,
    pub ghost_tap: bool,
    pub lazer_scoring: bool,
    pub global_offset_ms: f64,
    #[serde(flatten)]
    pub extra: Extra,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ReplayHeader {
    pub engine_version: String,
    pub recorded_at_unix_s: u64,
    pub song_id: String,
    pub difficulty: String,
    pub variation: String,
    /// `core::save::score_key` of the difficulty.
    pub score_key: String,
    pub character: String,
    /// `SongChart::source_hash` of the chart played.
    pub chart_hash: String,
    /// `ScriptHost::script_fingerprint` of the scripts that ran.
    pub scripts_hash: String,
    pub script_mods: Vec<String>,
    pub rng_seed: u64,
    pub settings: ReplaySettings,
    /// What the play ended with, to check the replay against.
    pub result: ScoreRecord,
    /// The events are of this play only. Engines before this field also kept the events of the
    /// songs played earlier in the session; [`decode_replay`] drops those.
    pub single_attempt: bool,
    /// Key names the events point into.
    pub keys: Vec<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// A key pressed or released, at a song time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct KeyEvent {
    pub song_ms: f64,
    pub key: KeyCode,
    pub pressed: bool,
}

/// A press or release the note judgement received.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NoteInput {
    pub song_ms: f64,
    pub latency_ms: f64,
    pub key: Option<KeyCode>,
    pub lane: NoteDirection,
    pub pressed: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Replay {
    pub header: ReplayHeader,
    pub keys: Vec<KeyEvent>,
    pub notes: Vec<NoteInput>,
}

#[derive(Debug, thiserror::Error)]
pub enum ReplayError {
    #[error("not a replay file")]
    BadMagic,
    #[error("replay format {0} is newer than this engine reads ({REPLAY_FORMAT_VERSION})")]
    UnsupportedVersion(u16),
    #[error("damaged replay: {0}")]
    Corrupt(String),
    #[error("replay header: {0}")]
    Header(#[from] serde_json::Error),
    #[error("{0}")]
    Io(#[from] std::io::Error),
}

struct Cursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], ReplayError> {
        let end = self
            .pos
            .checked_add(n)
            .filter(|end| *end <= self.bytes.len())
            .ok_or_else(|| ReplayError::Corrupt("unexpected end of data".to_string()))?;
        let out = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(out)
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N], ReplayError> {
        let mut out = [0u8; N];
        out.copy_from_slice(self.take(N)?);
        Ok(out)
    }

    fn u8(&mut self) -> Result<u8, ReplayError> {
        Ok(self.array::<1>()?[0])
    }

    fn u16(&mut self) -> Result<u16, ReplayError> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    fn u32(&mut self) -> Result<u32, ReplayError> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    fn f64(&mut self) -> Result<f64, ReplayError> {
        let value = f64::from_le_bytes(self.array()?);
        if value.is_finite() {
            Ok(value)
        } else {
            Err(ReplayError::Corrupt("time is not a number".to_string()))
        }
    }

    /// A count of records of `record_len` bytes, checked against the bytes left.
    fn count(&mut self, record_len: usize) -> Result<usize, ReplayError> {
        let count = self.u32()? as usize;
        if count.saturating_mul(record_len) > self.bytes.len() - self.pos {
            return Err(ReplayError::Corrupt("event count past the end".to_string()));
        }
        Ok(count)
    }
}

/// Key table index of `key`, adding it when new.
fn key_index(keys: &mut Vec<String>, key: KeyCode) -> u16 {
    let name = keycode_pref_name(key);
    let index = keys.iter().position(|k| *k == name).unwrap_or_else(|| {
        keys.push(name);
        keys.len() - 1
    });
    u16::try_from(index).unwrap_or(NO_KEY - 1)
}

pub fn encode_replay(replay: &Replay) -> Result<Vec<u8>, ReplayError> {
    let mut header = replay.header.clone();
    header.keys.clear();
    let mut body = Vec::new();
    for ev in &replay.keys {
        body.extend_from_slice(&ev.song_ms.to_le_bytes());
        body.extend_from_slice(&key_index(&mut header.keys, ev.key).to_le_bytes());
        body.push(u8::from(ev.pressed));
    }
    let key_body = body;
    let mut body = Vec::new();
    for ev in &replay.notes {
        body.extend_from_slice(&ev.song_ms.to_le_bytes());
        body.extend_from_slice(&ev.latency_ms.to_le_bytes());
        let key = ev.key.map_or(NO_KEY, |k| key_index(&mut header.keys, k));
        body.extend_from_slice(&key.to_le_bytes());
        body.push(u8::from(ev.pressed) | ((ev.lane.index() as u8) << 1));
    }
    let note_body = body;

    let header_json = serde_json::to_vec(&header)?;
    let len = |n: usize| {
        u32::try_from(n).map_err(|_| ReplayError::Corrupt("replay too large".to_string()))
    };
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&len(header_json.len())?.to_le_bytes())?;
    encoder.write_all(&header_json)?;
    encoder.write_all(&len(replay.keys.len())?.to_le_bytes())?;
    encoder.write_all(&key_body)?;
    encoder.write_all(&len(replay.notes.len())?.to_le_bytes())?;
    encoder.write_all(&note_body)?;
    let compressed = encoder.finish()?;

    let mut out = Vec::with_capacity(compressed.len() + 6);
    out.extend_from_slice(REPLAY_MAGIC);
    out.extend_from_slice(&REPLAY_FORMAT_VERSION.to_le_bytes());
    out.extend_from_slice(&compressed);
    Ok(out)
}

/// A song time this much earlier than the event before it belongs to another play.
const NEW_ATTEMPT_JUMP_MS: f64 = 500.0;

/// Drops the events before the last time the song started over.
fn keep_last_attempt<T>(events: &mut Vec<T>, song_ms: impl Fn(&T) -> f64) {
    let start = events
        .windows(2)
        .rposition(|w| matches!(w, [a, b] if song_ms(b) < song_ms(a) - NEW_ATTEMPT_JUMP_MS));
    if let Some(at) = start {
        events.drain(..=at);
    }
}

/// Reads a replay. Events whose key this engine does not know are dropped (`dropped` counts
/// them) rather than failing the whole file.
pub fn decode_replay(bytes: &[u8]) -> Result<(Replay, usize), ReplayError> {
    if bytes.len() < 6 || &bytes[..4] != REPLAY_MAGIC {
        return Err(ReplayError::BadMagic);
    }
    let version = u16::from_le_bytes([bytes[4], bytes[5]]);
    if version > REPLAY_FORMAT_VERSION || version == 0 {
        return Err(ReplayError::UnsupportedVersion(version));
    }
    let mut payload = Vec::new();
    ZlibDecoder::new(&bytes[6..])
        .take(MAX_PAYLOAD_BYTES + 1)
        .read_to_end(&mut payload)
        .map_err(|e| ReplayError::Corrupt(e.to_string()))?;
    if payload.len() as u64 > MAX_PAYLOAD_BYTES {
        return Err(ReplayError::Corrupt("replay too large".to_string()));
    }

    let mut cur = Cursor {
        bytes: &payload,
        pos: 0,
    };
    let header_len = cur.u32()? as usize;
    let header: ReplayHeader = serde_json::from_slice(cur.take(header_len)?)?;
    let table: Vec<Option<KeyCode>> = header.keys.iter().map(|k| parse_keycode(k)).collect();
    let key_at = |index: u16| table.get(usize::from(index)).copied().flatten();

    let mut dropped = 0;
    let mut keys = Vec::new();
    for _ in 0..cur.count(11)? {
        let song_ms = cur.f64()?;
        let index = cur.u16()?;
        let pressed = cur.u8()? & 1 == 1;
        match key_at(index) {
            Some(key) => keys.push(KeyEvent {
                song_ms,
                key,
                pressed,
            }),
            None => dropped += 1,
        }
    }
    let mut notes = Vec::new();
    for _ in 0..cur.count(19)? {
        let song_ms = cur.f64()?;
        let latency_ms = cur.f64()?;
        let index = cur.u16()?;
        let flags = cur.u8()?;
        let lane = NoteDirection::from_index(usize::from((flags >> 1) & 0b11))
            .ok_or_else(|| ReplayError::Corrupt("bad lane".to_string()))?;
        let key = if index == NO_KEY {
            None
        } else {
            match key_at(index) {
                Some(key) => Some(key),
                None => {
                    dropped += 1;
                    None
                }
            }
        };
        notes.push(NoteInput {
            song_ms,
            latency_ms,
            key,
            lane,
            pressed: flags & 1 == 1,
        });
    }
    if !header.single_attempt {
        keep_last_attempt(&mut keys, |ev| ev.song_ms);
        keep_last_attempt(&mut notes, |ev| ev.song_ms);
    }
    Ok((
        Replay {
            header,
            keys,
            notes,
        },
        dropped,
    ))
}
