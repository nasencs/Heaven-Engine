use std::path::PathBuf;

use crate::mods::ModRegistry;
use crate::play::song::song_difficulty_charts;
use crate::ui::freeplay_data::{
    FreeplayChart, PlayableCharacter, PlayableCharacters, closest_song_with, load_album,
    load_freeplay_style, song_ratings,
};
use crate::ui::results::data::PlayableCharacterData;

fn base_assets_registry() -> ModRegistry {
    let assets_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets");
    ModRegistry::discover(assets_dir.clone(), assets_dir.join("__no_mods__"))
}

fn song_charts(mods: &ModRegistry, id: &str) -> Vec<FreeplayChart> {
    let raw = mods
        .read_to_string_merged(&format!("gameplay/songs/{id}/chart/meta.json"))
        .unwrap();
    song_difficulty_charts(id, &raw)
        .unwrap()
        .charts
        .iter()
        .map(FreeplayChart::from_chart)
        .collect()
}

fn chart(difficulty: &str, variation: &str, player: &str) -> FreeplayChart {
    FreeplayChart {
        difficulty: difficulty.to_string(),
        base_difficulty: crate::play::song::difficulty::base_difficulty(difficulty).to_string(),
        variation: variation.to_string(),
        player: player.to_string(),
        album: None,
        opponent: "dad".to_string(),
        bpm: 100.0,
        rating_bonus: 0.0,
        alt_instrumentals: Vec::new(),
    }
}

fn playable(id: &str, owned: &[&str], show_unowned: bool) -> PlayableCharacter {
    PlayableCharacter {
        id: id.to_string(),
        data: PlayableCharacterData {
            owned_chars: owned.iter().map(|s| s.to_string()).collect(),
            show_unowned_chars: show_unowned,
            ..Default::default()
        },
    }
}

fn ids(charts: &[&FreeplayChart]) -> Vec<String> {
    charts.iter().map(|c| c.difficulty.clone()).collect()
}

#[test]
fn song_meta_lists_every_difficulty_with_its_variation_player_and_album() {
    let mods = base_assets_registry();
    let charts = song_charts(&mods, "bopeebo");
    let summary: Vec<(&str, &str, &str, &str, Option<&str>)> = charts
        .iter()
        .map(|c| {
            (
                c.difficulty.as_str(),
                c.base_difficulty.as_str(),
                c.variation.as_str(),
                c.player.as_str(),
                c.album.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        vec![
            ("easy", "easy", "default", "bf", Some("volume1")),
            ("normal", "normal", "default", "bf", Some("volume1")),
            ("hard", "hard", "default", "bf", Some("volume1")),
            ("erect", "erect", "erect", "bf", Some("volume3")),
            ("nightmare", "nightmare", "erect", "bf", Some("volume3")),
            (
                "pico-easy",
                "easy",
                "pico",
                "pico-playable",
                Some("volume4")
            ),
            (
                "pico-normal",
                "normal",
                "pico",
                "pico-playable",
                Some("volume4")
            ),
            (
                "pico-hard",
                "hard",
                "pico",
                "pico-playable",
                Some("volume4")
            ),
        ]
    );
}

#[test]
fn song_meta_skips_unsupported_difficulties_and_reads_rating_bonuses() {
    let raw = r#"{"songName":"Mod Song","base":{"album":"volume1"},
        "difficulties":{"Hard":{"ratingBonus":1.5},"insane":{},"easy":{"album":"volume2"}}}"#;
    let charts = song_difficulty_charts("mod-song", raw).unwrap();
    let ids: Vec<(&str, Option<&str>, f64)> = charts
        .charts
        .iter()
        .map(|c| {
            (
                c.chart.difficulty.as_str(),
                c.chart.album.as_deref(),
                c.rating_bonus,
            )
        })
        .collect();
    assert_eq!(
        ids,
        vec![
            ("easy", Some("volume2"), 0.0),
            ("hard", Some("volume1"), 1.5)
        ]
    );
    assert_eq!(charts.charts[0].chart.song_name, "Mod Song");
    assert!(charts.problems.is_empty());
}

#[test]
fn a_rating_bonus_that_would_lower_the_rating_is_reported_and_ignored() {
    let raw = r#"{"base":{"ratingBonus":2},"difficulties":{
        "easy":{"ratingBonus":-1},"normal":{"ratingBonus":"lots"},"hard":{"ratingBonus":0}}}"#;
    let charts = song_difficulty_charts("mod-song", raw).unwrap();
    let bonuses: Vec<f64> = charts.charts.iter().map(|c| c.rating_bonus).collect();
    assert_eq!(bonuses, [0.0, 0.0, 0.0]);
    assert_eq!(charts.problems.len(), 3, "{:?}", charts.problems);
    assert!(
        charts
            .problems
            .iter()
            .any(|p| p.contains("difficulties.easy") && p.contains("0 or more"))
    );
    assert!(
        charts
            .problems
            .iter()
            .any(|p| p.contains("difficulties.normal") && p.contains("must be a number"))
    );
    assert!(
        charts
            .problems
            .iter()
            .any(|p| p.starts_with("base.ratingBonus"))
    );
}

#[test]
fn freeplay_ratings_are_computed_from_the_notes_plus_the_bonus() {
    let mods = base_assets_registry();
    let mut charts = song_charts(&mods, "bopeebo");
    let ratings = song_ratings(&mods, "bopeebo", &charts);
    assert_eq!(ratings.len(), charts.len());
    let easy = ratings[0].unwrap();
    let hard = ratings[2].unwrap();
    assert!(easy > 0.0 && hard > easy, "easy {easy}, hard {hard}");
    charts[2].rating_bonus = 2.0;
    let raised = song_ratings(&mods, "bopeebo", &charts)[2].unwrap();
    assert!((raised - hard - 2.0).abs() < 1e-9);
}

#[test]
fn each_playable_character_lists_the_variations_it_owns() {
    let mods = base_assets_registry();
    let players = PlayableCharacters::load(&mods);
    let bf = players.get("bf").expect("bf playable character");
    let pico = players.get("pico").expect("pico playable character");

    let bopeebo = song_charts(&mods, "bopeebo");
    assert_eq!(
        ids(&players.charts_for(bf, &bopeebo)),
        ["easy", "normal", "hard", "erect", "nightmare"]
    );
    assert_eq!(
        ids(&players.charts_for(pico, &bopeebo)),
        ["pico-easy", "pico-normal", "pico-hard"]
    );

    // Weekend 1 is Pico's by default and Boyfriend's through the `bf` variation.
    let darnell = song_charts(&mods, "darnell");
    assert_eq!(
        ids(&players.charts_for(pico, &darnell)),
        ["easy", "normal", "hard", "erect", "nightmare"]
    );
    assert_eq!(
        ids(&players.charts_for(bf, &darnell)),
        ["bf-easy", "bf-normal", "bf-hard"]
    );
    let blazin = song_charts(&mods, "blazin");
    assert!(players.charts_for(bf, &blazin).is_empty());

    let all: Vec<Vec<FreeplayChart>> = ["bopeebo", "darnell", "blazin", "milf"]
        .iter()
        .map(|id| song_charts(&mods, id))
        .collect();
    let slices = || all.iter().map(Vec::as_slice);
    assert_eq!(
        players.difficulties_for(bf, slices()),
        ["easy", "normal", "hard", "erect", "nightmare"]
    );
    assert_eq!(
        players.difficulties_for(pico, slices()),
        ["easy", "normal", "hard", "erect", "nightmare"]
    );
}

#[test]
fn unowned_charts_go_to_characters_that_show_them() {
    let players = PlayableCharacters::from_list(vec![
        playable("bf", &["bf"], true),
        playable("pico", &["pico-playable"], false),
    ]);
    let bf = players.get("bf").unwrap();
    let pico = players.get("pico").unwrap();
    let charts = vec![
        chart("hard", "default", "tankman"),
        chart("pico-hard", "pico", "pico-playable"),
    ];
    assert_eq!(ids(&players.charts_for(bf, &charts)), ["hard"]);
    assert_eq!(ids(&players.charts_for(pico, &charts)), ["pico-hard"]);
    assert!(!players.shows(bf, "pico-playable"));
}

#[test]
fn a_difficulty_two_variations_share_comes_from_the_first_in_vslice_order() {
    let players = PlayableCharacters::from_list(vec![playable("bf", &["bf", "bf-alt"], false)]);
    let bf = players.get("bf").unwrap();
    let charts = vec![
        chart("zz-hard", "zz", "bf-alt"),
        chart("bf-hard", "bf", "bf"),
        chart("aa-normal", "aa", "bf-alt"),
    ];
    // `bf` is a default variation, so it beats `aa` and `zz`.
    assert_eq!(
        ids(&players.charts_for(bf, &charts)),
        ["aa-normal", "bf-hard"]
    );
}

#[test]
fn closest_song_with_a_difficulty_prefers_the_nearest_then_the_earlier() {
    let has_hard = [false, true, false, false, true, false];
    let find = |current| closest_song_with(&has_hard, current, |h| *h);
    assert_eq!(find(0), Some(1));
    assert_eq!(find(2), Some(1));
    assert_eq!(find(3), Some(4));
    assert_eq!(find(5), Some(4));
    assert_eq!(closest_song_with(&[false, false], 1, |h| *h), None);
}

#[test]
fn every_album_and_freeplay_style_the_base_game_uses_loads() {
    let mods = base_assets_registry();
    let songs = mods.list_dir_entries("gameplay/songs");
    assert!(songs.len() > 20, "base songs not found");
    let mut albums: Vec<String> = Vec::new();
    for id in songs {
        for chart in song_charts(&mods, &id) {
            let album = chart
                .album
                .unwrap_or_else(|| panic!("{id} {} has no album", chart.difficulty));
            if !albums.contains(&album) {
                albums.push(album);
            }
        }
    }
    for id in &albums {
        let album = load_album(&mods, id).unwrap_or_else(|| panic!("album {id}"));
        assert!(!album.name.is_empty());
    }
    let volume1 = load_album(&mods, "volume1").unwrap();
    assert_eq!(volume1.name, "Volume 1");
    assert_eq!(volume1.album_art_asset, "ui/freeplay/albums/volume1");
    assert_eq!(volume1.album_title_offsets, [8.0, 0.0]);
    assert!(load_album(&mods, "../volume1").is_none());

    let players = PlayableCharacters::load(&mods);
    for id in ["bf", "pico"] {
        let player = players.get(id).unwrap();
        assert_eq!(player.data.freeplay_style, id);
        let style = load_freeplay_style(&mods, &player.data.freeplay_style)
            .unwrap_or_else(|| panic!("style {id}"));
        assert_eq!(style.capsule_text_colors.len(), 2);
    }
    assert_eq!(
        load_freeplay_style(&mods, "pico").unwrap().start_delay_s,
        1.45
    );
    assert_eq!(PlayableCharacterData::default().freeplay_style, "bf");
}

#[test]
fn freeplay_model_offers_base_difficulties_and_the_characters_chart() {
    use crate::ui::freeplay::FreeplayModel;
    use crate::ui::main_menu::FreeplaySongEntry;

    let entry = |id: &str, charts: Vec<FreeplayChart>| FreeplaySongEntry {
        id: id.to_string(),
        name: id.to_string(),
        difficulties: charts.iter().map(|c| c.difficulty.clone()).collect(),
        variation: "default".to_string(),
        color: String::new(),
        week_label: Default::default(),
        charts,
        level_id: None,
    };
    // Darnell: Pico's by default, Boyfriend's through the `bf` variation.
    let darnell = entry(
        "darnell",
        vec![
            chart("easy", "default", "pico"),
            chart("hard", "default", "pico"),
            chart("erect", "erect", "pico"),
            chart("bf-easy", "bf", "bf"),
            chart("bf-hard", "bf", "bf"),
        ],
    );
    let bopeebo = entry(
        "bopeebo",
        vec![
            chart("easy", "default", "bf"),
            chart("normal", "default", "bf"),
            chart("nightmare", "erect", "bf"),
        ],
    );
    let mut model = FreeplayModel::default();
    model.character_id = "bf".to_string();
    model.characters = PlayableCharacters::from_list(vec![
        playable("bf", &["bf"], false),
        playable("pico", &["pico"], false),
    ]);
    let songs = [darnell.clone(), bopeebo];
    // No `bf-easy`: the selector shows base ids, defaults first.
    assert_eq!(
        model.difficulty_list(&songs),
        ["easy", "normal", "hard", "nightmare"]
    );
    let picked = model
        .chart_for(&darnell.charts, "easy")
        .map(|c| c.difficulty.as_str());
    assert_eq!(picked, Some("bf-easy"));
    assert!(model.chart_for(&darnell.charts, "erect").is_none());

    model
        .ratings
        .insert(("darnell".to_string(), "bf-easy".to_string()), 3.5);
    model
        .ratings
        .insert(("darnell".to_string(), "easy".to_string()), 9.49);
    assert_eq!(model.song_rating(&darnell, "easy"), Some(4));
    assert_eq!(model.exact_song_rating(&darnell, "easy"), Some(3.5));

    model.character_id = "pico".to_string();
    assert_eq!(model.difficulty_list(&songs), ["easy", "hard", "erect"]);
    assert_eq!(model.song_rating(&darnell, "easy"), Some(9));
}

#[test]
fn alternate_instrumentals_come_from_the_meta_and_replace_the_chart_own() {
    let raw = r#"{"songName":"Obliterated","base":{"audio":{
            "instrumental":{"inst":{"file":"Inst.ogg"}},
            "altInstrumentals":{"legacy":{"inst":{"file":"Inst-legacy.ogg","offset":12}},
                                "revox":{"inst":{"file":"Inst-revox.ogg","vol":0.5}}}}},
        "difficulties":{"hard":{},"erect":{"audio":{"altInstrumentals":{}}}}}"#;
    let charts = song_difficulty_charts("obliterated", raw).unwrap().charts;
    let freeplay: Vec<FreeplayChart> = charts.iter().map(FreeplayChart::from_chart).collect();
    let alts = |difficulty: &str| {
        freeplay
            .iter()
            .find(|c| c.difficulty == difficulty)
            .map(|c| c.alt_instrumentals.clone())
    };
    assert_eq!(
        alts("hard"),
        Some(vec!["legacy".to_string(), "revox".to_string()])
    );
    // A difficulty's own (empty) list replaces the song's.
    assert_eq!(alts("erect"), Some(Vec::new()));

    let mut audio = charts
        .iter()
        .find(|c| c.chart.difficulty == "hard")
        .map(|c| c.chart.audio.clone())
        .unwrap();
    assert!(audio.use_alt_instrumental(""));
    assert_eq!(audio.instrumental["inst"].file, "Inst.ogg");
    assert!(!audio.use_alt_instrumental("missing"));
    assert_eq!(audio.instrumental["inst"].file, "Inst.ogg");
    assert!(audio.use_alt_instrumental("legacy"));
    assert_eq!(audio.instrumental["inst"].file, "Inst-legacy.ogg");
    assert_eq!(audio.instrumental["inst"].offset_ms, 12.0);
}
