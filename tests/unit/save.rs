use std::fs;
use std::path::PathBuf;

use crate::core::save::{GameSave, SAVE_VERSION, ScoreRecord, merge_song_record, score_key};
use crate::play::hud::judgement::{ClearRank, Tallies};
use crate::play::playlist::{PlayResult, PlayStatePlaylist};
use crate::play::plugin::save_results::apply_play_results;
use crate::ui::freeplay_menu::freeplay_score_lines;

fn temp_save_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("heaven_save_{name}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// Tallies of a 100-note play with `sick` sicks and the rest goods.
fn tallies(sick: u32, missed: u32) -> Tallies {
    Tallies {
        sick,
        good: 100 - sick - missed,
        missed,
        total_notes: 100,
        total_notes_hit: 100 - missed,
        max_combo: 100 - missed,
        ..Default::default()
    }
}

fn result(id: &str, score: i64, t: Tallies) -> PlayResult {
    PlayResult {
        id: id.to_string(),
        score_key: "hard".to_string(),
        score,
        tallies: t,
        lazer_accuracy: None,
    }
}

#[test]
fn score_keys_carry_the_character_variation() {
    assert_eq!(score_key("hard", "default"), "hard");
    assert_eq!(score_key("Hard", ""), "hard");
    assert_eq!(score_key("hard", "pico"), "pico-hard");
    assert_eq!(score_key("pico-hard", "pico"), "pico-hard");
    assert_eq!(score_key("nightmare", "erect"), "nightmare");
}

#[test]
fn a_song_keeps_its_best_score_and_the_tallies_of_its_best_rank() {
    let perfect = ScoreRecord::new(1000, &tallies(100, 0), None);
    let lossy = ScoreRecord::new(5000, &tallies(10, 50), None);
    assert_eq!(perfect.rank(), ClearRank::Marvelous);
    assert_eq!(lossy.rank(), ClearRank::Loss);

    // A higher score with a worse rank: the score moves, the tallies stay.
    let merged = merge_song_record(Some(&perfect), lossy.clone());
    assert_eq!(merged.score, 5000);
    assert_eq!(merged.tallies, perfect.tallies);

    // A better rank with a lower score: the tallies move, the score stays.
    let merged = merge_song_record(Some(&lossy), perfect.clone());
    assert_eq!(merged.score, 5000);
    assert_eq!(merged.tallies, perfect.tallies);

    assert_eq!(merge_song_record(None, lossy.clone()), lossy);
}

#[test]
fn new_highscores_need_a_higher_score() {
    let mut save = GameSave::default();
    assert!(save.record_song(
        "bopeebo",
        "hard",
        ScoreRecord::new(100, &tallies(90, 0), None)
    ));
    assert!(!save.record_song(
        "bopeebo",
        "hard",
        ScoreRecord::new(100, &tallies(90, 0), None)
    ));
    assert!(!save.record_song(
        "bopeebo",
        "hard",
        ScoreRecord::new(50, &tallies(100, 0), None)
    ));
    assert!(save.record_song(
        "bopeebo",
        "hard",
        ScoreRecord::new(150, &tallies(10, 50), None)
    ));
    let saved = save.song_score("bopeebo", "hard").unwrap();
    assert_eq!(saved.score, 150);
    assert_eq!(saved.rank(), ClearRank::Marvelous);
    assert!(save.song_score("bopeebo", "easy").is_none());

    // Levels keep the record of their best score only.
    assert!(save.record_level(
        "week1",
        "hard",
        ScoreRecord::new(300, &tallies(90, 0), None)
    ));
    assert!(!save.record_level(
        "week1",
        "hard",
        ScoreRecord::new(300, &tallies(100, 0), None)
    ));
    assert_eq!(save.level_score("week1", "hard").unwrap().tallies.sick, 90);
    assert!(save.record_level(
        "week1",
        "hard",
        ScoreRecord::new(400, &tallies(20, 0), None)
    ));
    assert_eq!(save.level_score("week1", "hard").unwrap().score, 400);
}

#[test]
fn saves_round_trip_and_keep_fields_they_do_not_know() {
    let dir = temp_save_dir("round_trip");
    let path = dir.join("save.json");
    fs::write(
        &path,
        r#"{
            "version": 1,
            "favorites": ["bopeebo"],
            "scores": {
                "songs": {"fresh": {"hard": {"score": 7, "tallies": {"sick": 1, "totalNotes": 1}, "modData": 3}}},
                "levels": {},
                "weekly": true
            }
        }"#,
    )
    .unwrap();

    let mut save = GameSave::load(&path);
    assert_eq!(save.song_score("fresh", "hard").unwrap().score, 7);
    assert!(save.record_song("fresh", "hard", ScoreRecord::new(9, &tallies(100, 0), None)));
    assert!(!dir.join("save.json.tmp").exists());

    let written: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(written["version"], SAVE_VERSION);
    assert_eq!(written["favorites"][0], "bopeebo");
    assert_eq!(written["scores"]["weekly"], true);
    let fresh = &written["scores"]["songs"]["fresh"]["hard"];
    assert_eq!(fresh["score"], 9);
    assert_eq!(fresh["modData"], 3);
    assert_eq!(fresh["tallies"]["totalNotes"], 100);

    let reloaded = GameSave::load(&path);
    assert_eq!(reloaded.song_score("fresh", "hard").unwrap().score, 9);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_missing_save_is_created_on_the_first_score() {
    let dir = temp_save_dir("create");
    let path = dir.join("nested").join("save.json");
    let mut save = GameSave::load(&path);
    assert!(!path.exists());
    save.record_song(
        "bopeebo",
        "normal",
        ScoreRecord::new(1, &tallies(100, 0), None),
    );
    assert!(path.exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_broken_save_is_moved_aside_not_overwritten() {
    let dir = temp_save_dir("corrupt");
    let path = dir.join("save.json");
    fs::write(&path, "{ not json").unwrap();

    let mut save = GameSave::load(&path);
    let aside: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("save.corrupt-"))
        .collect();
    assert_eq!(aside.len(), 1, "{aside:?}");
    assert_eq!(
        fs::read_to_string(dir.join(&aside[0])).unwrap(),
        "{ not json"
    );

    save.record_song(
        "bopeebo",
        "hard",
        ScoreRecord::new(5, &tallies(100, 0), None),
    );
    assert_eq!(
        GameSave::load(&path)
            .song_score("bopeebo", "hard")
            .unwrap()
            .score,
        5
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_save_from_a_newer_engine_is_read_but_never_written() {
    let dir = temp_save_dir("newer");
    let path = dir.join("save.json");
    let raw = format!(
        r#"{{"version": {}, "scores": {{"songs": {{"fresh": {{"hard": {{"score": 7}}}}}}}}}}"#,
        SAVE_VERSION + 1
    );
    fs::write(&path, &raw).unwrap();

    let mut save = GameSave::load(&path);
    assert_eq!(save.song_score("fresh", "hard").unwrap().score, 7);
    save.record_song(
        "fresh",
        "hard",
        ScoreRecord::new(99, &tallies(100, 0), None),
    );
    assert_eq!(fs::read_to_string(&path).unwrap(), raw);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn freeplay_highscores_come_from_the_song_and_story_ones_from_the_level() {
    let mut save = GameSave::default();
    let mut playlist = PlayStatePlaylist {
        pending_song_result: Some(result("bopeebo", 100, tallies(100, 0))),
        ..Default::default()
    };
    apply_play_results(&mut playlist, &mut save);
    assert!(playlist.new_highscore);
    assert!(playlist.pending_song_result.is_none());

    playlist.pending_song_result = Some(result("bopeebo", 10, tallies(100, 0)));
    apply_play_results(&mut playlist, &mut save);
    assert!(!playlist.new_highscore);

    // Story mode: songs are saved, but only the level decides the highscore.
    let mut story = PlayStatePlaylist {
        is_story_mode: true,
        pending_song_result: Some(result("fresh", 100, tallies(100, 0))),
        ..Default::default()
    };
    apply_play_results(&mut story, &mut save);
    assert!(!story.new_highscore);
    assert_eq!(save.song_score("fresh", "hard").unwrap().score, 100);
    story.pending_level_result = Some(result("week1", 300, tallies(90, 0)));
    apply_play_results(&mut story, &mut save);
    assert!(story.new_highscore);
    assert_eq!(save.level_score("week1", "hard").unwrap().score, 300);
}

#[test]
fn the_freeplay_box_shows_the_saved_score_and_accuracy() {
    assert_eq!(
        freeplay_score_lines(None),
        ("SCORE: 0".to_string(), "ACCURACY: 0%".to_string())
    );
    // Completion (sick + good - missed) / notes: (80 + 15 - 5) / 100.
    let record = ScoreRecord::new(12345, &tallies(80, 5), None);
    assert_eq!(
        freeplay_score_lines(Some(&record)),
        ("SCORE: 12345".to_string(), "ACCURACY: 90%".to_string())
    );
}

#[test]
fn an_older_save_has_seen_only_bf_and_keeps_new_characters() {
    let data: crate::core::save::SaveData = serde_json::from_str(r#"{"version": 1}"#).unwrap();
    assert_eq!(data.characters_seen, ["bf"]);
    assert!(!data.old_char);
    assert_eq!(data.freeplay_character, None);
}

#[test]
fn beaten_songs_and_levels_follow_vslice_save_checks() {
    use crate::core::save::{DEFAULT_BEATEN_DIFFICULTIES, SavedScores};

    let defaults: Vec<String> = DEFAULT_BEATEN_DIFFICULTIES
        .iter()
        .map(|d| (*d).to_string())
        .collect();
    let mut save = GameSave::default();
    save.record_song(
        "blissful",
        "hard",
        ScoreRecord::new(1_000, &tallies(90, 0), None),
    );
    save.record_song(
        "blissful",
        "pico-normal",
        ScoreRecord::new(500, &tallies(90, 0), None),
    );
    save.record_song("zero", "easy", ScoreRecord::new(0, &tallies(0, 0), None));
    save.record_level(
        "QTWeek",
        "hard",
        ScoreRecord::new(42, &tallies(90, 0), None),
    );
    let scores: &SavedScores = save.scores();

    assert!(scores.has_beaten_song("blissful", &defaults, ""));
    assert!(!scores.has_beaten_song("blissful", &["erect".to_string()], ""));
    // The variation prefixes the difficulty, as in the score keys.
    assert!(scores.has_beaten_song("blissful", &["normal".to_string()], "pico"));
    assert!(!scores.has_beaten_song("blissful", &["hard".to_string()], "pico"));
    // A score of 0 is not a clear (V-Slice's `score > 0`).
    assert!(!scores.has_beaten_song("zero", &defaults, ""));
    assert!(!scores.has_beaten_song("missing", &defaults, ""));
    assert!(scores.has_beaten_level("QTWeek", &defaults, ""));
    assert!(!scores.has_beaten_level("QTWeek", &["easy".to_string()], ""));
    assert!(!scores.has_beaten_level("blissful", &defaults, ""));
}
