use crate::mods::ModRegistry;
use crate::play::song::load_song_lyrics_for_chart;
use crate::play::types::SongChart;
use std::path::PathBuf;

fn base_assets_registry() -> ModRegistry {
    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets");
    ModRegistry::discover(assets_dir.clone(), assets_dir.join("__no_mods__"))
}

#[test]
fn loads_vslice_song_lyrics_for_all_subtitled_songs_and_variations() {
    let mods = base_assets_registry();

    for (song_id, difficulty, variation, expected_first) in [
        ("tutorial", "hard", "default", "That's how you do it!"),
        ("monster", "hard", "default", "Guess it's time,"),
        (
            "winter-horrorland",
            "hard",
            "default",
            "Your skin is freezing,",
        ),
        ("stress", "hard", "default", "Heh."),
        ("stress", "pico-hard", "default", "Ugh, redheads."),
        ("stress", "pico-hard", "pico", "Ugh, redheads."),
    ] {
        let chart = SongChart {
            song_id: song_id.to_string(),
            difficulty: difficulty.to_string(),
            variation: variation.to_string(),
            ..Default::default()
        };
        let cues = load_song_lyrics_for_chart(&mods, &chart)
            .unwrap_or_else(|| panic!("expected lyrics for {song_id} ({difficulty}/{variation})"));
        assert_eq!(cues[0].text, expected_first);
    }

    let no_lyrics = SongChart {
        song_id: "bopeebo".to_string(),
        difficulty: "hard".to_string(),
        variation: "default".to_string(),
        ..Default::default()
    };
    assert!(load_song_lyrics_for_chart(&mods, &no_lyrics).is_none());
}
