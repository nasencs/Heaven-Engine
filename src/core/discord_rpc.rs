//! Pure-Rust Discord Rich Presence IPC client and Bevy plugin (zero external dependencies).
//!
//! Connects to the local Discord desktop client over its IPC socket (`discord-ipc-0..9` via Unix
//! domain sockets on Linux/macOS, or `\\.\pipe\discord-ipc-0..9` named pipes on Windows) on a
//! dedicated background worker thread so Bevy's frame loop is never blocked.
//!
//! On mobile targets (Android/iOS) Discord desktop IPC does not exist, so the plugin installs
//! [`DiscordRpcState`] as a no-op resource without spawning a worker thread.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bevy::prelude::*;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::core::preferences::UserPreferences;
use crate::mods::ModRegistry;
use crate::play::scene::PlayState;
use crate::play::types::PlayPhase;
use crate::scripting::api::ScriptCommand;
use crate::ui::main_menu::{MainMenuState, MainMenuSubScreen};
use crate::ui::menu_shared::{ActiveScene, AppScene};
use crate::ui::results::ResultsScreen;

/// Default Heaven Engine Discord Application ID.
pub const DEFAULT_DISCORD_APP_ID: &str = "1583292366025138339";
/// Environment variable that overrides the Discord Application ID (takes precedence over mods).
pub const DISCORD_APP_ID_ENV: &str = "HEAVEN_DISCORD_APP_ID";
/// Default Rich Presence large image asset key uploaded in the Discord Developer Portal.
pub const DEFAULT_LARGE_IMAGE_KEY: &str = "heaven_icon";

pub const IPC_OP_HANDSHAKE: u32 = 0;
pub const IPC_OP_FRAME: u32 = 1;
pub const IPC_OP_CLOSE: u32 = 2;
#[allow(dead_code)] // Part of the Discord IPC opcode table; used if handling incoming pings.
pub const IPC_OP_PING: u32 = 3;
#[allow(dead_code)] // Part of the Discord IPC opcode table; used if replying to incoming pings.
pub const IPC_OP_PONG: u32 = 4;

/// Maximum IPC frame payload we will allocate when reading responses (256 KiB).
const MAX_IPC_FRAME_BYTES: usize = 256 * 1024;
/// Delay between reconnect attempts when Discord is not running.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
const RECONNECT_INTERVAL: Duration = Duration::from_secs(15);
/// Minimum interval between timestamp-only refreshes (Discord rate-limits frequent updates).
const TIMESTAMP_REFRESH_INTERVAL: Duration = Duration::from_secs(5);
/// Minimum timestamp delta (seconds) that counts as a seek/rate change worth pushing immediately.
const TIMESTAMP_DRIFT_TOLERANCE_S: u64 = 3;

/// Discord Rich Presence activity type (`SET_ACTIVITY` `activity.type`).
///
/// Using `Listening` (`2`) together with both `start_timestamp_s` and `end_timestamp_s` makes
/// Discord render a live Spotify-style progress bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DiscordActivityType {
    /// `0`: "Playing ..." (default for menus, paused state, results).
    #[default]
    Playing = 0,
    /// `2`: "Listening to ..." (renders a progress bar when start + end timestamps are present).
    Listening = 2,
}

/// Rich Presence activity payload sent to Discord.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DiscordActivity {
    pub activity_type: DiscordActivityType,
    pub details: Option<String>,
    pub state: Option<String>,
    pub large_image: Option<String>,
    pub large_text: Option<String>,
    pub small_image: Option<String>,
    pub small_text: Option<String>,
    pub start_timestamp_s: Option<u64>,
    pub end_timestamp_s: Option<u64>,
}

impl DiscordActivity {
    /// Returns `true` if `self` and `other` are identical except for minor timestamp jitter.
    fn effectively_equal(&self, other: &Self) -> bool {
        self.activity_type == other.activity_type
            && self.details == other.details
            && self.state == other.state
            && self.large_image == other.large_image
            && self.large_text == other.large_text
            && self.small_image == other.small_image
            && self.small_text == other.small_text
            && timestamps_close(self.start_timestamp_s, other.start_timestamp_s)
            && timestamps_close(self.end_timestamp_s, other.end_timestamp_s)
    }

    pub fn to_json(&self) -> Value {
        let mut obj = Map::new();
        obj.insert("type".to_string(), json!(self.activity_type as u8));
        if let Some(d) = non_empty(&self.details) {
            obj.insert("details".to_string(), json!(d));
        }
        if let Some(s) = non_empty(&self.state) {
            obj.insert("state".to_string(), json!(s));
        }
        let mut timestamps = Map::new();
        if let Some(start) = self.start_timestamp_s {
            timestamps.insert("start".to_string(), json!(start));
        }
        if let Some(end) = self.end_timestamp_s {
            timestamps.insert("end".to_string(), json!(end));
        }
        if !timestamps.is_empty() {
            obj.insert("timestamps".to_string(), Value::Object(timestamps));
        }
        let mut assets = Map::new();
        if let Some(img) = non_empty(&self.large_image) {
            assets.insert("large_image".to_string(), json!(img));
        }
        if let Some(txt) = non_empty(&self.large_text) {
            assets.insert("large_text".to_string(), json!(txt));
        }
        if let Some(img) = non_empty(&self.small_image) {
            assets.insert("small_image".to_string(), json!(img));
        }
        if let Some(txt) = non_empty(&self.small_text) {
            assets.insert("small_text".to_string(), json!(txt));
        }
        if !assets.is_empty() {
            obj.insert("assets".to_string(), Value::Object(assets));
        }
        Value::Object(obj)
    }
}

fn non_empty(opt: &Option<String>) -> Option<&str> {
    opt.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

fn timestamps_close(a: Option<u64>, b: Option<u64>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => x.abs_diff(y) <= TIMESTAMP_DRIFT_TOLERANCE_S,
        _ => false,
    }
}

/// Validates a Discord Application ID (non-empty ASCII digits, typically a 17–20 digit snowflake).
pub fn is_valid_discord_app_id(raw: &str) -> bool {
    let trimmed = raw.trim();
    !trimmed.is_empty() && trimmed.len() <= 32 && trimmed.bytes().all(|b| b.is_ascii_digit())
}

/// Resolves the active Discord Application ID:
/// 1. `HEAVEN_DISCORD_APP_ID` environment variable (if set and valid),
/// 2. Highest-priority enabled mod's `discord_app_id` in `mod.toml` (if valid),
/// 3. [`DEFAULT_DISCORD_APP_ID`].
pub fn resolve_discord_app_id(mods: Option<&ModRegistry>) -> String {
    resolve_discord_app_id_with(mods, std::env::var(DISCORD_APP_ID_ENV).ok().as_deref())
}

pub fn resolve_discord_app_id_with(
    mods: Option<&ModRegistry>,
    env_override: Option<&str>,
) -> String {
    if let Some(raw) = env_override
        && is_valid_discord_app_id(raw)
    {
        return raw.trim().to_string();
    }
    if let Some(reg) = mods {
        // `reg.mods` is ordered from lowest to highest precedence.
        for loaded in reg.mods.iter().rev() {
            if let Some(id) = loaded.manifest.discord_app_id.as_deref()
                && is_valid_discord_app_id(id)
            {
                return id.trim().to_string();
            }
        }
    }
    DEFAULT_DISCORD_APP_ID.to_string()
}

/// Encodes a Discord IPC frame: `[opcode: u32 LE][len: u32 LE][utf8 json]`.
pub fn encode_ipc_frame(opcode: u32, payload: &Value) -> Vec<u8> {
    let body = serde_json::to_vec(payload).unwrap_or_else(|_| b"{}".to_vec());
    let len = u32::try_from(body.len()).unwrap_or(u32::MAX);
    let mut out = Vec::with_capacity(8 + body.len());
    out.extend_from_slice(&opcode.to_le_bytes());
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&body);
    out
}

/// Decodes one Discord IPC frame from `buf`, returning `(opcode, payload, bytes_consumed)`.
#[cfg(test)]
pub fn decode_ipc_frame(buf: &[u8]) -> Option<(u32, Value, usize)> {
    if buf.len() < 8 {
        return None;
    }
    let opcode = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);
    let len = u32::from_le_bytes([buf[4], buf[5], buf[6], buf[7]]) as usize;
    if len > MAX_IPC_FRAME_BYTES || buf.len() < 8 + len {
        return None;
    }
    let payload = serde_json::from_slice::<Value>(&buf[8..8 + len]).ok()?;
    Some((opcode, payload, 8 + len))
}

pub fn build_handshake_payload(client_id: &str) -> Value {
    json!({
        "v": 1,
        "client_id": client_id,
    })
}

pub fn build_set_activity_payload(
    pid: u32,
    nonce: &str,
    activity: Option<&DiscordActivity>,
) -> Value {
    let act = match activity {
        Some(a) => a.to_json(),
        None => Value::Null,
    };
    json!({
        "cmd": "SET_ACTIVITY",
        "args": {
            "pid": pid,
            "activity": act,
        },
        "nonce": nonce,
    })
}

/// Candidate Unix socket paths for Discord IPC (native, Flatpak, Snap and `/tmp` fallbacks).
#[allow(dead_code)] // Also unit-tested on Windows.
pub fn unix_ipc_candidate_paths(
    xdg_runtime_dir: Option<&str>,
    tmpdir: Option<&str>,
) -> Vec<PathBuf> {
    let mut bases: Vec<PathBuf> = Vec::new();
    let mut push_unique = |p: PathBuf| {
        if !bases.contains(&p) {
            bases.push(p);
        }
    };
    if let Some(xdg) = xdg_runtime_dir.filter(|s| !s.is_empty()) {
        let base = PathBuf::from(xdg);
        push_unique(base.clone());
        push_unique(base.join("app/com.discordapp.Discord"));
        push_unique(base.join("app/com.discordapp.DiscordCanary"));
        push_unique(base.join("app/com.discordapp.DiscordPTB"));
        push_unique(base.join("snap.discord"));
    }
    if let Some(tmp) = tmpdir.filter(|s| !s.is_empty()) {
        push_unique(PathBuf::from(tmp));
    }
    push_unique(PathBuf::from("/tmp"));

    let mut out = Vec::with_capacity(bases.len() * 10);
    for base in bases {
        for idx in 0..10 {
            out.push(base.join(format!("discord-ipc-{idx}")));
        }
    }
    out
}

#[derive(Debug)]
enum WorkerMsg {
    Configure { enabled: bool, app_id: String },
    SetActivity(Option<DiscordActivity>),
    Shutdown,
}

/// Runtime Discord RPC state and script override handle.
#[derive(Resource)]
pub struct DiscordRpcState {
    tx: Option<Sender<WorkerMsg>>,
    enabled: bool,
    app_id: String,
    last_sent: Option<DiscordActivity>,
    last_sent_at: Instant,
    script_override: Option<DiscordActivity>,
    override_scene: Option<ActiveScene>,
}

impl Default for DiscordRpcState {
    fn default() -> Self {
        Self::inactive()
    }
}

impl DiscordRpcState {
    /// No-op state (used on mobile targets and in unit tests).
    pub fn inactive() -> Self {
        Self {
            tx: None,
            enabled: false,
            app_id: DEFAULT_DISCORD_APP_ID.to_string(),
            last_sent: None,
            last_sent_at: Instant::now()
                .checked_sub(TIMESTAMP_REFRESH_INTERVAL)
                .unwrap_or_else(Instant::now),
            script_override: None,
            override_scene: None,
        }
    }

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    fn with_worker() -> Self {
        let (tx, rx) = mpsc::channel();
        let _ = std::thread::Builder::new()
            .name("heaven-discord-rpc".to_string())
            .spawn(move || run_worker(rx));
        let mut state = Self::inactive();
        state.tx = Some(tx);
        state
    }

    /// Applies `SetDiscordPresence` / `ClearDiscordPresence` script commands.
    /// Returns `true` if `cmd` was a Discord RPC command.
    pub fn apply_script_command(&mut self, cmd: &ScriptCommand, scene: ActiveScene) -> bool {
        match cmd {
            ScriptCommand::SetDiscordPresence {
                details,
                state,
                large_image,
                large_text,
                small_image,
                small_text,
            } => {
                self.script_override = Some(DiscordActivity {
                    activity_type: DiscordActivityType::Playing,
                    details: (!details.trim().is_empty()).then(|| details.clone()),
                    state: (!state.trim().is_empty()).then(|| state.clone()),
                    large_image: large_image
                        .clone()
                        .filter(|s| !s.trim().is_empty())
                        .or_else(|| Some(DEFAULT_LARGE_IMAGE_KEY.to_string())),
                    large_text: large_text
                        .clone()
                        .filter(|s| !s.trim().is_empty())
                        .or_else(|| Some("Heaven Engine".to_string())),
                    small_image: small_image.clone().filter(|s| !s.trim().is_empty()),
                    small_text: small_text.clone().filter(|s| !s.trim().is_empty()),
                    start_timestamp_s: None,
                    end_timestamp_s: None,
                });
                self.override_scene = Some(scene);
                true
            }
            ScriptCommand::ClearDiscordPresence => {
                self.script_override = None;
                self.override_scene = None;
                true
            }
            _ => false,
        }
    }

    #[cfg(test)]
    pub fn script_override(&self) -> Option<&DiscordActivity> {
        self.script_override.as_ref()
    }

    fn clear_stale_override(&mut self, current_scene: ActiveScene) {
        if let Some(orig) = self.override_scene {
            // Leaving PlayState clears song-script presence overrides; entering PlayState clears
            // menu-script overrides so gameplay presence takes over cleanly.
            let crossed_play_boundary =
                (orig == ActiveScene::Play) != (current_scene == ActiveScene::Play);
            if crossed_play_boundary {
                self.script_override = None;
                self.override_scene = None;
            }
        }
    }

    fn push_config(&mut self, enabled: bool, app_id: String) {
        if self.enabled != enabled || self.app_id != app_id {
            self.enabled = enabled;
            self.app_id = app_id.clone();
            self.last_sent = None;
            if let Some(tx) = &self.tx {
                let _ = tx.send(WorkerMsg::Configure { enabled, app_id });
            }
        }
    }

    fn push_activity(&mut self, activity: DiscordActivity) {
        if !self.enabled {
            return;
        }
        let now = Instant::now();
        let unchanged = self
            .last_sent
            .as_ref()
            .is_some_and(|prev| prev.effectively_equal(&activity));
        if unchanged {
            return;
        }
        // If only timestamps shifted slightly, respect the refresh interval.
        let same_text = self.last_sent.as_ref().is_some_and(|prev| {
            prev.activity_type == activity.activity_type
                && prev.details == activity.details
                && prev.state == activity.state
                && prev.large_image == activity.large_image
                && prev.small_image == activity.small_image
        });
        if same_text && now.duration_since(self.last_sent_at) < TIMESTAMP_REFRESH_INTERVAL {
            return;
        }
        self.last_sent = Some(activity.clone());
        self.last_sent_at = now;
        if let Some(tx) = &self.tx {
            let _ = tx.send(WorkerMsg::SetActivity(Some(activity)));
        }
    }
}

impl Drop for DiscordRpcState {
    fn drop(&mut self) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(WorkerMsg::Shutdown);
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct AlbumMetaJson {
    name: Option<String>,
    #[serde(default)]
    artists: Vec<String>,
    #[serde(alias = "discord_cover_url", alias = "coverUrl", alias = "cover_url")]
    discord_cover_url: Option<String>,
}

/// Resolved album display metadata for a song's Discord Rich Presence card.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedAlbumRpc {
    /// Discord asset key (e.g. `volume1`) or external `https://` cover URL.
    pub large_image: String,
    /// Hover tooltip text (e.g. `Volume 1`).
    pub large_text: String,
    /// Optional fallback artist list from the album JSON.
    pub artists: Vec<String>,
}

/// Standard V-Slice album id for base-game songs when `meta.json` does not specify `album`.
pub fn default_vslice_album_id(
    song_id: &str,
    difficulty: &str,
    variation: &str,
) -> Option<&'static str> {
    let song = song_id.trim().to_ascii_lowercase();
    let diff = difficulty.trim().to_ascii_lowercase();
    let var = variation.trim().to_ascii_lowercase();

    if song == "spaghetti" {
        return Some("spaghetti");
    }
    if var == "pico" || diff.starts_with("pico-") || diff.starts_with("pico_") {
        return Some("expansion1");
    }
    if matches!(diff.as_str(), "erect" | "nightmare") || var == "erect" {
        return Some("volume4");
    }
    match song.as_str() {
        "tutorial" | "bopeebo" | "fresh" | "dadbattle" | "spookeez" | "south" | "monster"
        | "pico" | "philly-nice" | "blammed" => Some("volume1"),
        "satin-panties" | "high" | "milf" | "cocoa" | "eggnog" | "winter-horrorland" | "senpai"
        | "roses" | "thorns" => Some("volume2"),
        "ugh" | "guns" | "stress" | "darnell" | "lit-up" | "2hot" | "blazin" => Some("volume3"),
        _ => None,
    }
}

fn is_https_url(raw: &str) -> bool {
    let s = raw.trim();
    s.starts_with("https://") && s.len() > "https://".len()
}

/// Sanitizes an album id into a valid Discord Rich Presence asset key (lowercase ASCII, digits,
/// `_`, `-`).
fn sanitize_discord_asset_key(raw: &str) -> Option<String> {
    let out: String = raw
        .trim()
        .chars()
        .filter_map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                Some(c.to_ascii_lowercase())
            } else {
                None
            }
        })
        .collect();
    (!out.is_empty()).then_some(out)
}

/// Resolves the album cover key/URL and tooltip text for a song, checking:
/// 1. `chart.album_cover_url` (`https://...`),
/// 2. `ui/freeplay/albums/<album_id>.json` via `ModRegistry` (`discordCoverUrl`, `name`, `artists`),
/// 3. sanitized `<album_id>` as a Discord Developer Portal asset key (e.g. `volume1`),
/// 4. fallback `heaven_icon`.
pub fn resolve_song_album_rpc(
    chart: &crate::play::types::SongChart,
    difficulty: &str,
    variation: &str,
    mods: Option<&ModRegistry>,
) -> Option<ResolvedAlbumRpc> {
    let album_id = chart
        .album
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .or_else(|| {
            default_vslice_album_id(&chart.song_id, difficulty, variation).map(ToString::to_string)
        });

    let album_meta = album_id.as_deref().and_then(|id| {
        let reg = mods?;
        let rel = format!("ui/freeplay/albums/{id}.json");
        let raw = reg.read_to_string(&rel).ok()?;
        serde_json::from_str::<AlbumMetaJson>(&raw).ok()
    });

    let large_image = chart
        .album_cover_url
        .as_deref()
        .filter(|u| is_https_url(u))
        .map(|u| u.trim().to_string())
        .or_else(|| {
            album_meta
                .as_ref()
                .and_then(|m| m.discord_cover_url.as_deref())
                .filter(|u| is_https_url(u))
                .map(|u| u.trim().to_string())
        })
        .or_else(|| album_id.as_deref().and_then(sanitize_discord_asset_key))?;

    let large_text = album_meta
        .as_ref()
        .and_then(|m| m.name.as_deref())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .or_else(|| album_id.as_deref().map(title_case_slug))
        .unwrap_or_else(|| "Heaven Engine".to_string());

    let artists = album_meta.map(|m| m.artists).unwrap_or_default();

    Some(ResolvedAlbumRpc {
        large_image,
        large_text,
        artists,
    })
}

fn extract_song_artist(credits: &[String], album_artists: &[String]) -> Option<String> {
    for line in credits {
        let trimmed = line.trim();
        for prefix in ["Artist:", "Music:", "Composer:", "By:"] {
            if let Some(rest) = trimmed
                .get(..prefix.len())
                .filter(|p| p.eq_ignore_ascii_case(prefix))
                .and_then(|_| trimmed.get(prefix.len()..))
            {
                let artist = rest.trim();
                if !artist.is_empty() {
                    return Some(artist.to_string());
                }
            }
        }
    }
    let joined: Vec<&str> = album_artists
        .iter()
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    (!joined.is_empty()).then(|| joined.join(", "))
}

/// Formats automatic Rich Presence from the active scene and gameplay/menu state.
pub fn build_automatic_activity(
    app_scene: &AppScene,
    menu: Option<&MainMenuState>,
    play: Option<&PlayState>,
    results: Option<&ResultsScreen>,
    mods: Option<&ModRegistry>,
    now_unix_s: u64,
) -> DiscordActivity {
    let base = DiscordActivity {
        activity_type: DiscordActivityType::Playing,
        large_image: Some(DEFAULT_LARGE_IMAGE_KEY.to_string()),
        large_text: Some("Heaven Engine".to_string()),
        ..Default::default()
    };

    match app_scene.current {
        ActiveScene::Title => DiscordActivity {
            details: Some("In Title Screen".to_string()),
            ..base
        },
        ActiveScene::MainMenu => {
            let details = match menu.map(|m| m.sub_screen) {
                Some(MainMenuSubScreen::StorySelect) => "Selecting a Week",
                Some(MainMenuSubScreen::FreeplaySelect) => "Browsing Freeplay",
                Some(MainMenuSubScreen::Options | MainMenuSubScreen::ControllerSetup) => {
                    "Configuring Options"
                }
                Some(MainMenuSubScreen::Credits) => "Viewing Credits",
                Some(MainMenuSubScreen::CharacterSelect) => "Choosing a Character",
                _ => "In Main Menu",
            };
            DiscordActivity {
                details: Some(details.to_string()),
                ..base
            }
        }
        ActiveScene::Results => {
            if let Some(summary) = results.and_then(ResultsScreen::summary) {
                let song = title_case_slug(&summary.params.song_id);
                let diff = title_case_slug(&summary.params.difficulty);
                let rank = crate::ui::results::data::rank_script_id(summary.rank);
                DiscordActivity {
                    details: Some(format!("Finished {song} ({diff})")),
                    state: Some(format!(
                        "Rank: {} | {}%",
                        rank.to_ascii_uppercase(),
                        summary.clear_percent
                    )),
                    ..base
                }
            } else {
                DiscordActivity {
                    details: Some("Viewing Results".to_string()),
                    ..base
                }
            }
        }
        ActiveScene::Play => {
            let Some(ps) = play else {
                return DiscordActivity {
                    details: Some("Loading Song...".to_string()),
                    ..base
                };
            };
            let song_name = if ps.chart.song_name.trim().is_empty() {
                title_case_slug(&ps.chart.song_id)
            } else {
                ps.chart.song_name.clone()
            };
            let diff = title_case_slug(&ps.current_difficulty);
            let details = if diff.is_empty() {
                song_name
            } else {
                format!("{song_name} ({diff})")
            };

            let album = resolve_song_album_rpc(
                &ps.chart,
                &ps.current_difficulty,
                &ps.current_variation,
                mods,
            );
            let artist = extract_song_artist(
                &ps.chart.credits,
                album.as_ref().map_or(&[][..], |a| a.artists.as_slice()),
            );

            let (large_image, large_text, small_image, small_text) = match album {
                Some(a) => (
                    Some(a.large_image),
                    Some(a.large_text),
                    Some(DEFAULT_LARGE_IMAGE_KEY.to_string()),
                    Some("Heaven Engine".to_string()),
                ),
                None => (base.large_image, base.large_text, None, None),
            };

            let (activity_type, mode_label, start_timestamp_s, end_timestamp_s) = match ps.phase {
                PlayPhase::Paused(_) => (DiscordActivityType::Playing, "Paused", None, None),
                PlayPhase::GameOver => (DiscordActivityType::Playing, "Game Over", None, None),
                PlayPhase::Loading => (DiscordActivityType::Playing, "Loading...", None, None),
                PlayPhase::Ended => (DiscordActivityType::Playing, "Song Finished", None, None),
                PlayPhase::Countdown | PlayPhase::Playing => {
                    let mode = if ps.is_bot_play_mode {
                        "Botplay"
                    } else if ps.is_practice_mode {
                        "Practice Mode"
                    } else {
                        "Playing"
                    };
                    let rate = ps.playback_rate.max(0.05);
                    let total_ms = ps.chart.length_ms.max(0.0);
                    let pos_ms = ps.conductor.song_position_ms.clamp(0.0, total_ms);
                    let elapsed_s = ((pos_ms / 1000.0) / rate).round() as u64;
                    let remaining_s =
                        (((total_ms - pos_ms).max(0.0) / 1000.0) / rate).round() as u64;
                    let has_bar = total_ms > 0.0 && (elapsed_s + remaining_s) > 0;
                    let (start, end) = if has_bar {
                        (
                            Some(now_unix_s.saturating_sub(elapsed_s)),
                            Some(now_unix_s.saturating_add(remaining_s)),
                        )
                    } else {
                        (None, None)
                    };
                    (DiscordActivityType::Listening, mode, start, end)
                }
            };

            let state = match artist {
                Some(who) => format!("{who} · {mode_label}"),
                None => mode_label.to_string(),
            };

            DiscordActivity {
                activity_type,
                details: Some(details),
                state: Some(state),
                large_image,
                large_text,
                small_image,
                small_text,
                start_timestamp_s,
                end_timestamp_s,
            }
        }
    }
}

fn title_case_slug(raw: &str) -> String {
    raw.trim()
        .split(['-', '_', ' '])
        .filter(|part| !part.is_empty())
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => {
                    let mut out = first.to_uppercase().to_string();
                    out.push_str(&chars.as_str().to_ascii_lowercase());
                    out
                }
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Bevy plugin that keeps Discord Rich Presence synchronized with Heaven Engine's active state.
pub struct DiscordRpcPlugin;

impl Plugin for DiscordRpcPlugin {
    fn build(&self, app: &mut App) {
        #[cfg(not(any(target_os = "android", target_os = "ios")))]
        let state = DiscordRpcState::with_worker();
        #[cfg(any(target_os = "android", target_os = "ios"))]
        let state = DiscordRpcState::inactive();

        app.insert_resource(state)
            .add_systems(Update, sync_discord_rpc_system);
    }
}

fn sync_discord_rpc_system(
    mut rpc: ResMut<DiscordRpcState>,
    prefs: Option<Res<UserPreferences>>,
    mods: Option<Res<ModRegistry>>,
    app_scene: Option<Res<AppScene>>,
    menu: Option<Res<MainMenuState>>,
    play: Option<Res<PlayState>>,
    results: Option<Res<ResultsScreen>>,
) {
    let enabled = prefs
        .as_deref()
        .map(|p| p.snapshot().enabled_discord_rpc)
        .unwrap_or(false);
    let app_id = resolve_discord_app_id(mods.as_deref());
    rpc.push_config(enabled, app_id);
    if !enabled {
        return;
    }

    let Some(scene) = app_scene.as_deref() else {
        return;
    };
    rpc.clear_stale_override(scene.current);

    let activity = if let Some(custom) = rpc.script_override.clone() {
        custom
    } else {
        let now_unix_s = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        build_automatic_activity(
            scene,
            menu.as_deref(),
            play.as_deref(),
            results.as_deref(),
            mods.as_deref(),
            now_unix_s,
        )
    };
    rpc.push_activity(activity);
}

// ---------------------------------------------------------------------------
// Background IPC worker (desktop only)
// ---------------------------------------------------------------------------

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn run_worker(rx: Receiver<WorkerMsg>) {
    let mut enabled = false;
    let mut app_id = DEFAULT_DISCORD_APP_ID.to_string();
    let mut desired_activity: Option<DiscordActivity> = None;
    let mut conn: Option<IpcConnection> = None;
    let mut next_retry = Instant::now();
    let mut nonce_seq: u64 = 1;
    let pid = std::process::id();

    loop {
        let wait = if enabled && conn.is_none() {
            next_retry.saturating_duration_since(Instant::now())
        } else {
            Duration::from_secs(60)
        };

        match rx.recv_timeout(wait) {
            Ok(WorkerMsg::Shutdown) | Err(RecvTimeoutError::Disconnected) => {
                if let Some(mut c) = conn.take() {
                    let _ = c.close();
                }
                break;
            }
            Ok(WorkerMsg::Configure {
                enabled: new_enabled,
                app_id: new_app_id,
            }) => {
                let app_changed = app_id != new_app_id;
                enabled = new_enabled;
                app_id = new_app_id;
                if !enabled || app_changed {
                    if let Some(mut c) = conn.take() {
                        let _ = c.close();
                    }
                    next_retry = Instant::now();
                }
            }
            Ok(WorkerMsg::SetActivity(act)) => {
                desired_activity = act;
                if enabled && let Some(c) = conn.as_mut() {
                    let nonce = format!("heaven-{nonce_seq}");
                    nonce_seq = nonce_seq.wrapping_add(1);
                    if c.set_activity(pid, &nonce, desired_activity.as_ref())
                        .is_err()
                    {
                        conn = None;
                        next_retry = Instant::now() + RECONNECT_INTERVAL;
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
        }

        if enabled && conn.is_none() && Instant::now() >= next_retry {
            match IpcConnection::connect(&app_id) {
                Ok(mut c) => {
                    if desired_activity.is_some() {
                        let nonce = format!("heaven-{nonce_seq}");
                        nonce_seq = nonce_seq.wrapping_add(1);
                        if c.set_activity(pid, &nonce, desired_activity.as_ref())
                            .is_err()
                        {
                            next_retry = Instant::now() + RECONNECT_INTERVAL;
                            continue;
                        }
                    }
                    conn = Some(c);
                }
                Err(_) => {
                    next_retry = Instant::now() + RECONNECT_INTERVAL;
                }
            }
        }
    }
}

#[cfg(all(unix, not(any(target_os = "android", target_os = "ios"))))]
struct IpcConnection {
    stream: std::os::unix::net::UnixStream,
}

#[cfg(all(unix, not(any(target_os = "android", target_os = "ios"))))]
impl IpcConnection {
    fn connect(client_id: &str) -> std::io::Result<Self> {
        use std::os::unix::net::UnixStream;

        let xdg = std::env::var("XDG_RUNTIME_DIR").ok();
        let tmp = std::env::var("TMPDIR")
            .or_else(|_| std::env::var("TMP"))
            .or_else(|_| std::env::var("TEMP"))
            .ok();
        let candidates = unix_ipc_candidate_paths(xdg.as_deref(), tmp.as_deref());

        for path in candidates {
            if let Ok(stream) = UnixStream::connect(&path) {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
                let mut conn = Self { stream };
                if conn.handshake(client_id).is_ok() {
                    return Ok(conn);
                }
            }
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "Discord IPC socket not found",
        ))
    }

    fn write_frame(&mut self, opcode: u32, payload: &Value) -> std::io::Result<()> {
        use std::io::Write;
        let bytes = encode_ipc_frame(opcode, payload);
        self.stream.write_all(&bytes)
    }

    fn read_frame(&mut self) -> std::io::Result<(u32, Value)> {
        use std::io::Read;
        let mut header = [0u8; 8];
        self.stream.read_exact(&mut header)?;
        let opcode = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
        let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
        if len > MAX_IPC_FRAME_BYTES {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "Discord IPC frame too large",
            ));
        }
        let mut body = vec![0u8; len];
        self.stream.read_exact(&mut body)?;
        let value = serde_json::from_slice(&body)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        Ok((opcode, value))
    }

    fn handshake(&mut self, client_id: &str) -> std::io::Result<()> {
        self.write_frame(IPC_OP_HANDSHAKE, &build_handshake_payload(client_id))?;
        let _ = self.read_frame()?;
        Ok(())
    }

    fn set_activity(
        &mut self,
        pid: u32,
        nonce: &str,
        activity: Option<&DiscordActivity>,
    ) -> std::io::Result<()> {
        self.write_frame(
            IPC_OP_FRAME,
            &build_set_activity_payload(pid, nonce, activity),
        )?;
        let _ = self.read_frame()?;
        Ok(())
    }

    fn close(&mut self) -> std::io::Result<()> {
        self.write_frame(IPC_OP_CLOSE, &json!({}))
    }
}

#[cfg(windows)]
struct IpcConnection {
    pipe: std::fs::File,
}

#[cfg(windows)]
impl IpcConnection {
    fn connect(client_id: &str) -> std::io::Result<Self> {
        for idx in 0..10 {
            let path = format!(r"\\.\pipe\discord-ipc-{idx}");
            if let Ok(pipe) = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&path)
            {
                let mut conn = Self { pipe };
                if conn.handshake(client_id).is_ok() {
                    return Ok(conn);
                }
            }
        }
        Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "Discord IPC named pipe not found",
        ))
    }

    fn write_frame(&mut self, opcode: u32, payload: &Value) -> std::io::Result<()> {
        use std::io::Write;
        let bytes = encode_ipc_frame(opcode, payload);
        self.pipe.write_all(&bytes)
    }

    fn read_frame(&mut self) -> std::io::Result<(u32, Value)> {
        use std::io::Read;
        let mut header = [0u8; 8];
        self.pipe.read_exact(&mut header)?;
        let opcode = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
        let len = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
        if len > MAX_IPC_FRAME_BYTES {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "Discord IPC frame too large",
            ));
        }
        let mut body = vec![0u8; len];
        self.pipe.read_exact(&mut body)?;
        let value = serde_json::from_slice(&body)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        Ok((opcode, value))
    }

    fn handshake(&mut self, client_id: &str) -> std::io::Result<()> {
        self.write_frame(IPC_OP_HANDSHAKE, &build_handshake_payload(client_id))?;
        let _ = self.read_frame()?;
        Ok(())
    }

    fn set_activity(
        &mut self,
        pid: u32,
        nonce: &str,
        activity: Option<&DiscordActivity>,
    ) -> std::io::Result<()> {
        self.write_frame(
            IPC_OP_FRAME,
            &build_set_activity_payload(pid, nonce, activity),
        )?;
        let _ = self.read_frame()?;
        Ok(())
    }

    fn close(&mut self) -> std::io::Result<()> {
        self.write_frame(IPC_OP_CLOSE, &json!({}))
    }
}
