use std::collections::{BTreeMap, HashMap};

use bevy::prelude::KeyCode;

use crate::utils::constants::{
    DEFAULT_CAMERA_ANGLE_DEG, DEFAULT_CAMERA_ZOOM, DEFAULT_DIFFICULTY, DEFAULT_VARIATION,
};
use crate::utils::easing::EaseKind;

use super::notes::{NoteDirection, NoteStyle, SongNoteData};

#[derive(Debug, Clone)]
pub struct AudioTrackSpec {
    pub file: String,
    pub offset_ms: f64,
    pub volume: f32,
}

impl Default for AudioTrackSpec {
    fn default() -> Self {
        Self {
            file: "Inst.ogg".to_string(),
            offset_ms: 0.0,
            volume: 1.0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ResolvedAudioConfig {
    pub bpm: f64,
    pub time_changes: Vec<(f64, f64)>,
    pub needs_voices: bool,
    pub multi_vocal: bool,
    pub instrumental: HashMap<String, AudioTrackSpec>,
    /// Alternate instrumentals by id (`audio.altInstrumentals`, V-Slice's
    /// `playData.characters.altInstrumentals`), each with its own stems like `instrumental`.
    pub alt_instrumentals: BTreeMap<String, HashMap<String, AudioTrackSpec>>,
    pub player_vocal: Option<AudioTrackSpec>,
    pub opponent_vocal: Option<AudioTrackSpec>,
    pub spectator_vocal: Option<AudioTrackSpec>,
    pub shared_vocal_file: String,
}

impl Default for ResolvedAudioConfig {
    fn default() -> Self {
        let mut instrumental = HashMap::new();
        instrumental.insert("inst".to_string(), AudioTrackSpec::default());
        Self {
            bpm: 100.0,
            time_changes: Vec::new(),
            needs_voices: true,
            multi_vocal: false,
            instrumental,
            alt_instrumentals: BTreeMap::new(),
            player_vocal: None,
            opponent_vocal: None,
            spectator_vocal: None,
            shared_vocal_file: "Voices.ogg".to_string(),
        }
    }
}

impl ResolvedAudioConfig {
    /// Plays alternate instrumental `id` instead of the chart's own; `""` keeps the chart's own.
    /// Returns `false` (and keeps it) when the chart has no such instrumental.
    pub fn use_alt_instrumental(&mut self, id: &str) -> bool {
        if id.is_empty() {
            return true;
        }
        match self.alt_instrumentals.get(id) {
            Some(stems) => {
                self.instrumental = stems.clone();
                true
            }
            None => {
                bevy::log::warn!("alternate instrumental '{id}' not found; using the chart's own");
                false
            }
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct CharactersMeta {
    pub players: Vec<String>,
    pub opponents: Vec<String>,
    pub spectator: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct SkinsMeta {
    pub hud: String,
    pub ui: String,
}

impl Default for SkinsMeta {
    fn default() -> Self {
        Self {
            hud: "funkin".to_string(),
            ui: "funkin".to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct PreciseInputEvent {
    pub direction: NoteDirection,
    pub key_code: Option<KeyCode>,
    pub song_position_ms: f64,
    pub latency_ms: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PauseMode {
    Standard,
    Charting,
    Difficulty,
    Conversation,
    Cutscene,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlayPhase {
    Loading,
    Countdown,
    Playing,
    Paused(PauseMode),
    GameOver,
    Ended,
}

/// Per-song Game Over settings scripts change (`set_gameover_*`). Kept across retries; a new
/// song starts from the defaults.
#[derive(Debug, Clone)]
pub struct GameOverConfig {
    /// Suffix of the music folder: `game-over<suffix>/game-over<suffix>[-start|-end].ogg`.
    pub music_suffix: String,
    /// Suffix of the loss sound: `loss-sfx<suffix>.ogg`.
    pub sfx_suffix: String,
    /// Suffix of the death animations (`firstDeath<suffix>`), used when the character has them.
    pub anim_suffix: String,
    /// Looping music file, instead of the one the suffix names.
    pub music_path: Option<String>,
    /// Music played on retry, instead of the one the suffix names.
    pub confirm_music_path: Option<String>,
    /// Loss sound, instead of the one the suffix names.
    pub death_sfx: Option<String>,
    /// Line played once the first death animation ends, with the music lowered; used by the
    /// next Game Over only.
    pub quote: Option<String>,
    /// Subtitles (`.srt`/`.lrc`) shown while the quote plays.
    pub quote_subtitles: Option<String>,
    /// Seconds after the death loop starts before the quote plays.
    pub quote_delay_s: f64,
    /// Character shown instead of the player.
    pub character: Option<String>,
    /// Backdrop colour behind the dying character.
    pub bg_color: [f32; 4],
    pub flash_color: Option<[f32; 4]>,
    pub flash_duration: f32,
    pub can_exit: bool,
    /// Confirming retries (scripts turn it off to hold the screen).
    pub can_retry: bool,
    /// The screen moves the camera to the dying character; scripts move it when off.
    pub camera_follow: bool,
}

impl Default for GameOverConfig {
    fn default() -> Self {
        Self {
            music_suffix: String::new(),
            sfx_suffix: String::new(),
            anim_suffix: String::new(),
            music_path: None,
            confirm_music_path: None,
            death_sfx: None,
            quote: None,
            quote_subtitles: None,
            quote_delay_s: 0.0,
            character: None,
            bg_color: [0.0, 0.0, 0.0, 1.0],
            flash_color: None,
            flash_duration: 0.25,
            can_exit: true,
            can_retry: true,
            camera_follow: true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SongEventData {
    pub time_ms: f64,
    pub kind: String,
    pub triggered: bool,
    pub target_x: f64,
    pub target_y: f64,
    pub target_zoom: f64,
    pub duration_s: f64,
    pub duration_steps: Option<f64>,
    pub scroll_speed: Option<f64>,
    pub start_scroll: Option<f64>,
    pub scroll_velocity: Option<f64>,
    pub start_velocity: Option<f64>,
    pub jump_ms: Option<f64>,
    pub use_start: bool,
    pub absolute: bool,
    pub ease: String,
    pub ease_dir: String,
    pub strumline_target: String,
    pub render_distance_ms: Option<f64>,
    pub use_default_render_distance: bool,
    pub target_char: Option<i64>,
    pub bop_intensity: f64,
    pub bop_rate: f64,
    pub bop_offset: f64,
    pub raw_value: serde_json::Value,
}

impl Default for SongEventData {
    fn default() -> Self {
        Self {
            time_ms: 0.0,
            kind: String::new(),
            triggered: false,
            target_x: 0.0,
            target_y: 0.0,
            target_zoom: 1.0,
            duration_s: 0.0,
            duration_steps: None,
            scroll_speed: None,
            start_scroll: None,
            scroll_velocity: None,
            start_velocity: None,
            jump_ms: None,
            use_start: false,
            absolute: false,
            ease: "linear".to_string(),
            ease_dir: "In".to_string(),
            strumline_target: "both".to_string(),
            render_distance_ms: None,
            use_default_render_distance: false,
            target_char: None,
            bop_intensity: 1.0,
            bop_rate: 4.0,
            bop_offset: 0.0,
            raw_value: serde_json::Value::Null,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SongChart {
    pub song_id: String,
    pub song_name: String,
    pub difficulty: String,
    pub variation: String,
    pub bpm: f64,
    pub scroll_speed: f64,
    pub lanes: usize,
    pub stage_id: String,
    pub characters: CharactersMeta,
    pub credits: Vec<String>,
    /// V-Slice album id (e.g. `volume1`, `expansion1`), resolved via `ui/freeplay/albums/<id>.json`.
    pub album: Option<String>,
    /// Optional external HTTPS cover URL for Discord Rich Presence (overrides album asset key).
    pub album_cover_url: Option<String>,
    /// `stickerPack` of the song's metadata; an empty id defers to the playable character.
    pub sticker_pack: Option<String>,
    /// Optional Freeplay preview start (`previewStart` in `meta.json`): fraction `0..=1` or legacy ms `> 1`.
    pub preview_start: Option<f64>,
    /// Optional Freeplay preview end (`previewEnd` in `meta.json`): fraction `0..=1` or legacy ms `> 1`.
    pub preview_end: Option<f64>,
    pub skins: SkinsMeta,
    pub audio: ResolvedAudioConfig,
    pub player_notes: Vec<SongNoteData>,
    pub opponent_notes: Vec<SongNoteData>,
    pub events: Vec<SongEventData>,
    pub length_ms: f64,
    pub scripts: bool,
    pub script_path: Option<String>,
    /// Hex BLAKE3 of the chart files it was loaded from (`meta.json`, `notes.json`, events);
    /// empty when it was not loaded from files.
    pub source_hash: String,
}

impl Default for SongChart {
    fn default() -> Self {
        Self {
            song_id: "blammed".to_string(),
            song_name: "Blammed".to_string(),
            difficulty: DEFAULT_DIFFICULTY.to_string(),
            variation: DEFAULT_VARIATION.to_string(),
            bpm: 100.0,
            scroll_speed: 1.0,
            lanes: 4,
            stage_id: "mainStage".to_string(),
            characters: CharactersMeta::default(),
            credits: Vec::new(),
            album: None,
            album_cover_url: None,
            sticker_pack: None,
            preview_start: None,
            preview_end: None,
            skins: SkinsMeta::default(),
            audio: ResolvedAudioConfig::default(),
            player_notes: Vec::new(),
            opponent_notes: Vec::new(),
            events: Vec::new(),
            length_ms: 60_000.0,
            scripts: false,
            script_path: None,
            source_hash: String::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct PlayStateParams {
    pub chart: SongChart,
    pub instrumental: String,
    pub note_style: NoteStyle,
    pub practice_mode: bool,
    pub bot_play_mode: bool,
    pub minimal_mode: bool,
    pub skip_cutscenes: bool,
    pub downscroll: bool,
    pub middlescroll: bool,
    pub lazer_scoring: bool,
    pub loop_song: bool,
    pub start_timestamp_ms: f64,
    pub playback_rate: f64,
    pub camera_follow_point: Option<[f64; 2]>,
}

impl Default for PlayStateParams {
    fn default() -> Self {
        Self {
            chart: SongChart::default(),
            instrumental: String::new(),
            note_style: NoteStyle::default(),
            practice_mode: false,
            bot_play_mode: false,
            minimal_mode: false,
            skip_cutscenes: false,
            downscroll: false,
            middlescroll: false,
            lazer_scoring: false,
            loop_song: false,
            start_timestamp_ms: 0.0,
            playback_rate: 1.0,
            camera_follow_point: None,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct LinearTween {
    pub start: f64,
    pub target: f64,
    pub elapsed_s: f64,
    pub duration_s: f64,
    pub ease: EaseKind,
}

impl LinearTween {
    pub fn linear(start: f64, target: f64, duration_s: f64) -> Self {
        Self::eased(start, target, duration_s, EaseKind::Linear)
    }
    pub fn eased(start: f64, target: f64, duration_s: f64, ease: EaseKind) -> Self {
        Self {
            start,
            target,
            elapsed_s: 0.0,
            duration_s,
            ease,
        }
    }
    pub fn value(&self) -> f64 {
        if self.duration_s <= 0.0 {
            return self.target;
        }
        let raw_t = (self.elapsed_s / self.duration_s).clamp(0.0, 1.0);
        let t = self.ease.eval(raw_t);
        self.start + (self.target - self.start) * t
    }

    pub fn finished(&self) -> bool {
        self.duration_s <= 0.0 || self.elapsed_s >= self.duration_s
    }
}

#[derive(Debug, Clone)]
pub struct CameraState {
    pub follow_point: [f64; 2],
    pub follow_target: Option<[f64; 2]>,
    pub target_offset: [f64; 2],
    pub focus_points: [Option<[f64; 2]>; 3],
    pub follow_x_tween: Option<LinearTween>,
    pub follow_y_tween: Option<LinearTween>,
    pub current_zoom: f64,
    pub zoom_tween: Option<LinearTween>,
    pub stage_zoom: f64,
    pub bop_multiplier: f64,
    pub default_hud_zoom: f64,
    pub hud_zoom: f64,
    pub bop_intensity: f64,
    pub hud_zoom_intensity: f64,
    pub zoom_rate: f64,
    pub zoom_rate_offset: f64,
    pub zoom_camera_enabled: bool,
    pub angle_deg: f32,
    pub hud_angle_deg: f32,
    /// `set_hud_pos`: HUD layer offset in screen pixels (x right, y down, like Flixel `camHUD.x/y`).
    pub hud_offset: [f32; 2],
    pub shake_intensity: f32,
    pub shake_timer_s: f64,
    pub shake_offset: [f32; 2],
    pub hud_shake_intensity: f32,
    pub hud_shake_timer_s: f64,
    pub hud_shake_offset: [f32; 2],
    pub shake_seed: u64,
    pub flash_color: [f32; 4],
    pub flash_timer_s: f64,
    pub flash_duration_s: f64,
    pub hud_flash_color: [f32; 4],
    pub hud_flash_timer_s: f64,
    pub hud_flash_duration_s: f64,
    pub fade_color: [f32; 4],
    pub fade_timer_s: f64,
    pub fade_duration_s: f64,
    pub fade_in: bool,
    pub fade_hold: bool,
    pub hud_fade_color: [f32; 4],
    pub hud_fade_timer_s: f64,
    pub hud_fade_duration_s: f64,
    pub hud_fade_in: bool,
    pub hud_fade_hold: bool,
    pub overlay_flash_color: [f32; 4],
    pub overlay_flash_timer_s: f64,
    pub overlay_flash_duration_s: f64,
    pub overlay_fade_color: [f32; 4],
    pub overlay_fade_timer_s: f64,
    pub overlay_fade_duration_s: f64,
    pub overlay_fade_in: bool,
    pub overlay_fade_hold: bool,
}

impl Default for CameraState {
    fn default() -> Self {
        Self {
            follow_point: [0.0, 0.0],
            follow_target: None,
            target_offset: [0.0, 0.0],
            focus_points: [None; 3],
            follow_x_tween: None,
            follow_y_tween: None,
            current_zoom: DEFAULT_CAMERA_ZOOM,
            zoom_tween: None,
            stage_zoom: DEFAULT_CAMERA_ZOOM,
            bop_multiplier: 1.0,
            default_hud_zoom: DEFAULT_CAMERA_ZOOM,
            hud_zoom: DEFAULT_CAMERA_ZOOM,
            bop_intensity: 1.015,
            hud_zoom_intensity: 0.03,
            zoom_rate: 4.0,
            zoom_rate_offset: 0.0,
            zoom_camera_enabled: true,
            angle_deg: DEFAULT_CAMERA_ANGLE_DEG,
            hud_angle_deg: DEFAULT_CAMERA_ANGLE_DEG,
            hud_offset: [0.0, 0.0],
            shake_intensity: 0.0,
            shake_timer_s: 0.0,
            shake_offset: [0.0, 0.0],
            hud_shake_intensity: 0.0,
            hud_shake_timer_s: 0.0,
            hud_shake_offset: [0.0, 0.0],
            shake_seed: 0x9E37_79B9_7F4A_7C15,
            flash_color: [1.0, 1.0, 1.0, 0.0],
            flash_timer_s: 0.0,
            flash_duration_s: 0.0,
            hud_flash_color: [1.0, 1.0, 1.0, 0.0],
            hud_flash_timer_s: 0.0,
            hud_flash_duration_s: 0.0,
            fade_color: [0.0, 0.0, 0.0, 0.0],
            fade_timer_s: 0.0,
            fade_duration_s: 0.0,
            fade_in: false,
            fade_hold: false,
            hud_fade_color: [0.0, 0.0, 0.0, 0.0],
            hud_fade_timer_s: 0.0,
            hud_fade_duration_s: 0.0,
            hud_fade_in: false,
            hud_fade_hold: false,
            overlay_flash_color: [1.0, 1.0, 1.0, 0.0],
            overlay_flash_timer_s: 0.0,
            overlay_flash_duration_s: 0.0,
            overlay_fade_color: [0.0, 0.0, 0.0, 0.0],
            overlay_fade_timer_s: 0.0,
            overlay_fade_duration_s: 0.0,
            overlay_fade_in: false,
            overlay_fade_hold: false,
        }
    }
}
