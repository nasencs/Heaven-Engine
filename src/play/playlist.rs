use bevy::prelude::Resource;

use crate::play::hud::judgement::Tallies;
use crate::utils::constants::DEFAULT_DIFFICULTY;

/// A finished song or level, as it is saved.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayResult {
    /// Song or level id.
    pub id: String,
    /// `core::save::score_key` of the difficulty.
    pub score_key: String,
    pub score: i64,
    pub tallies: Tallies,
    pub lazer_accuracy: Option<crate::ui::results::data::LazerAccuracy>,
}

#[derive(Resource, Debug, Clone)]
pub struct PlayStatePlaylist {
    pub is_story_mode: bool,
    pub playlist_song_ids: Vec<String>,
    pub campaign_score: i32,
    /// Tallies of the level's songs so far (story mode).
    pub campaign_tallies: Tallies,
    /// osu!lazer accuracy of the level's songs so far (story mode, osu!lazer scoring).
    pub campaign_lazer_accuracy: Option<crate::ui::results::data::LazerAccuracy>,
    /// Level name shown on the results screen.
    pub campaign_title: String,
    /// Level id the level score is saved under.
    pub campaign_id: Option<String>,
    pub campaign_difficulty: String,
    /// Some song of the level was played with botplay, practice mode or another playback rate,
    /// so the level score is not saved.
    pub campaign_assisted: bool,
    /// Results of a finished song (and level) waiting to be saved by `record_play_results`.
    pub pending_song_result: Option<PlayResult>,
    pub pending_level_result: Option<PlayResult>,
    /// The results screen shows `NEW HIGHSCORE`: the song's (Freeplay) or level's (story) score
    /// beat the saved one.
    pub new_highscore: bool,
    /// Rank of the song's score saved before this play (Freeplay's rank slam sparks show it).
    pub previous_rank: Option<crate::play::hud::judgement::ClearRank>,
    /// Replay written for the song that just ended (the results screen offers to watch it).
    pub last_replay: Option<std::path::PathBuf>,
    /// `set_sticker_pack` of a gameplay script: the pack leaving the results screen.
    pub sticker_pack: Option<String>,
    /// `set_results_character` of a gameplay script.
    pub results_character: Option<String>,
    /// `skip_results` of a gameplay script: return to the menu without the results screen.
    pub skip_results: bool,
}

impl Default for PlayStatePlaylist {
    fn default() -> Self {
        Self {
            is_story_mode: false,
            playlist_song_ids: Vec::new(),
            campaign_score: 0,
            campaign_tallies: Tallies::default(),
            campaign_lazer_accuracy: None,
            campaign_title: "UNKNOWN".to_string(),
            campaign_id: None,
            campaign_difficulty: DEFAULT_DIFFICULTY.to_string(),
            campaign_assisted: false,
            pending_song_result: None,
            pending_level_result: None,
            new_highscore: false,
            previous_rank: None,
            last_replay: None,
            sticker_pack: None,
            results_character: None,
            skip_results: false,
        }
    }
}

impl PlayStatePlaylist {
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}
