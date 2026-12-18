use bevy::prelude::Resource;

use crate::play::hud::judgement::Tallies;
use crate::utils::constants::DEFAULT_DIFFICULTY;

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
    #[allow(dead_code)]
    pub campaign_id: Option<String>,
    #[allow(dead_code)]
    pub campaign_difficulty: String,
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
