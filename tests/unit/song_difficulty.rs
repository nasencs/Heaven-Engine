//! The fixed difficulty set: which ids are accepted, their order, and that charts, the pause
//! menu and scripts refuse any other id.

use std::fs;

use crate::mods::ModRegistry;
use crate::mods::ModStore;
use crate::play::song::difficulty::{DIFFICULTIES, canonical_difficulty, compare_difficulties};
use crate::play::song::{load_song_chart_in, song_difficulties_for_switch};
use crate::scripting::api::{ScriptCommand, ScriptStateSnapshot};
use crate::scripting::events::{HookKind, ScriptEvent};
use crate::scripting::{ScriptHost, ScriptSource};

#[test]
fn only_engine_difficulties_are_canonical() {
    assert_eq!(
        DIFFICULTIES,
        ["easy", "normal", "hard", "erect", "nightmare"]
    );
    for id in DIFFICULTIES {
        assert_eq!(canonical_difficulty(id).as_deref(), Some(id));
    }
    // Case and surrounding spaces do not matter; the id comes back lowercase.
    assert_eq!(canonical_difficulty(" Hard ").as_deref(), Some("hard"));
    // A character variation prefix keeps the difficulty (`pico-hard` is pico's hard).
    assert_eq!(
        canonical_difficulty("pico-easy").as_deref(),
        Some("pico-easy")
    );
    assert_eq!(
        canonical_difficulty("BF-Normal").as_deref(),
        Some("bf-normal")
    );
    // Anything else is a new difficulty and is refused.
    for id in [
        "maniac",
        "Maniac",
        "expert-nsv",
        "insane",
        "",
        "-hard",
        "hard-",
        "medium",
    ] {
        assert_eq!(canonical_difficulty(id), None, "{id}");
    }
}

#[test]
fn difficulties_sort_easiest_first_then_by_variation() {
    let mut ids = vec![
        "pico-hard",
        "nightmare",
        "erect",
        "pico-easy",
        "hard",
        "bf-normal",
        "easy",
        "normal",
    ];
    ids.sort_by(|a, b| compare_difficulties(a, b));
    assert_eq!(
        ids,
        [
            "easy",
            "normal",
            "hard",
            "erect",
            "nightmare",
            "bf-normal",
            "pico-easy",
            "pico-hard"
        ]
    );
}

#[test]
fn pause_menu_lists_only_engine_difficulties_of_the_current_variation() {
    let keys: Vec<String> = [
        "Maniac",
        "Hard",
        "normal",
        "erect",
        "pico-easy",
        "expert-nsv",
    ]
    .iter()
    .map(|k| (*k).to_string())
    .collect();
    assert_eq!(
        song_difficulties_for_switch(&keys, "hard"),
        ["normal", "hard", "erect"]
    );
    assert_eq!(
        song_difficulties_for_switch(&keys, "pico-easy"),
        ["pico-easy"]
    );
    let only_custom = vec!["maniac".to_string()];
    assert_eq!(song_difficulties_for_switch(&only_custom, "hard"), ["hard"]);
}

#[test]
fn charts_refuse_difficulties_outside_the_set() {
    let dir = std::env::temp_dir().join(format!("heaven-diff-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let chart = dir.join("gameplay/songs/demo/chart");
    fs::create_dir_all(&chart).unwrap();
    fs::write(
        chart.join("meta.json"),
        r#"{"songName":"Demo","base":{"audio":{"bpm":120}},"difficulties":{"maniac":{},"Hard":{}}}"#,
    )
    .unwrap();
    fs::write(chart.join("notes.json"), r#"{"maniac":[],"Hard":[]}"#).unwrap();
    fs::write(chart.join("events.json"), "{}").unwrap();
    let mods = ModRegistry::discover(dir.clone(), dir.join("mods-missing"));

    let err = load_song_chart_in(&mods, "demo", "maniac", "default").unwrap_err();
    assert!(err.contains("not supported"), "{err}");
    // An engine difficulty stored with other casing still loads.
    let loaded = load_song_chart_in(&mods, "demo", "hard", "default");
    let _ = fs::remove_dir_all(&dir);
    assert_eq!(loaded.unwrap().difficulty, "hard");
}

#[test]
fn scripts_cannot_use_new_difficulty_ids_in_rhai_and_lua() {
    for (ext, bad, good) in [
        (
            "rhai",
            r#"fn on_create() { load_song("demo", "maniac"); }"#,
            r#"fn on_create() { load_song("demo", "Hard"); set_story_diff_image("week1", "hard", "ui/x"); }"#,
        ),
        (
            "lua",
            r#"function on_create() set_story_diff_image("week1", "lite", "ui/x") end"#,
            r#"function on_create() load_song("demo", "Hard") set_story_diff_image("week1", "hard", "ui/x") end"#,
        ),
    ] {
        let (errors, cmds) = run_create(ext, bad);
        assert!(!errors.is_empty(), "{ext}: a new difficulty id must fail");
        // The failure is reported, and nothing with the invented id is queued.
        assert!(cmds.iter().any(|c| matches!(
            c,
            ScriptCommand::Log { message, .. } if message.contains("not supported")
        )));
        assert!(
            !cmds.iter().any(|c| matches!(
                c,
                ScriptCommand::LoadSong { .. } | ScriptCommand::SetStoryDiffImage { .. }
            )),
            "{ext}: {cmds:?}"
        );

        let (errors, cmds) = run_create(ext, good);
        assert!(errors.is_empty(), "{ext}: {errors:?}");
        assert!(cmds.iter().any(|c| matches!(
            c,
            ScriptCommand::LoadSong { difficulty: Some(d), .. } if d == "hard"
        )));
        assert!(cmds.iter().any(|c| matches!(
            c,
            ScriptCommand::SetStoryDiffImage { difficulty, .. } if difficulty == "hard"
        )));
    }
}

fn run_create(ext: &str, code: &str) -> (Vec<String>, Vec<ScriptCommand>) {
    let dir = std::env::temp_dir().join(format!("heaven-diff-api-{ext}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let mods = ModRegistry::discover(dir.clone(), dir.join("mods-missing"));
    let mut host = ScriptHost::with_registry(mods.clone());
    host.load_source(
        ext,
        ScriptSource::inline(format!("api.{ext}"), format!("demo-{ext}"), code),
    )
    .unwrap();
    let mut store = ModStore::with_root(&dir);
    let mut ctx = host.make_context(ScriptStateSnapshot::default(), &mods, &mut store);
    let mut ev = ScriptEvent::new(HookKind::Create);
    host.dispatch(&HookKind::Create, &mut ev, &mut ctx);
    let errors = host
        .runtime_errors
        .iter()
        .map(|e| format!("{e:?}"))
        .collect();
    let ctx = host.finalize_context(ctx, &mut store);
    let _ = fs::remove_dir_all(&dir);
    (errors, ctx.commands)
}
