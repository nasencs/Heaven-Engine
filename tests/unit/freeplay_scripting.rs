use std::path::Path;

use crate::mods::scripting::backend::traits::ScriptSource;
use crate::mods::scripting::events::{HookKind, ScriptEvent};
use crate::mods::scripting::host::ScriptHost;
use crate::mods::{ModRegistry, ModStore};
use crate::play::replay::{
    REPLAY_EXTENSION, Replay, ReplayHeader, ReplaySettings, ReplayStore, encode_replay,
};
use crate::ui::freeplay::model::list_song_replays;
use crate::ui::menu_scripts::MenuScriptLook;

fn empty_registry() -> ModRegistry {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    ModRegistry::discover(dir.join("assets"), dir.join("no-mods"))
}

#[test]
fn freeplay_hooks_have_canonical_names() {
    assert_eq!(HookKind::FreeplayOpen.canonical_name(), "on_freeplay_open");
    assert_eq!(
        HookKind::FreeplaySelect.canonical_name(),
        "on_freeplay_select"
    );
    assert_eq!(
        HookKind::FreeplayConfirm.canonical_name(),
        "on_freeplay_confirm"
    );
    assert_eq!(
        HookKind::FreeplayClose.canonical_name(),
        "on_freeplay_close"
    );
}

#[test]
fn rhai_and_lua_can_customize_freeplay_and_cancel_confirm() {
    let mods = empty_registry();
    let rhai_src = r##"
        fn on_freeplay_open(e) {
            set_freeplay_view("genesis");
            set_freeplay_style("pico");
            set_freeplay_bg("ui/freeplay/backgrounds/pico/week1");
            set_freeplay_backing_color("#112233");
            set_freeplay_hidden("tutorial", true);
            set_freeplay_text("title", "CUSTOM");
            set_freeplay_text("capsule:bopeebo", "Bop!");
            spawn_freeplay_sprite("badge", "ui/freeplay/interface/clear-box", 10, 20, 0.5, 45);
        }
        fn on_freeplay_confirm(e) {
            if e.song == "tutorial" {
                e.cancel();
            }
        }
    "##;
    let lua_src = r#"
        function on_freeplay_open(e)
            set_freeplay_view("vslice")
            set_freeplay_style("bf")
            set_freeplay_bg("")
            set_freeplay_backing_color("")
            set_freeplay_hidden("tutorial", false)
            set_freeplay_text("title", "")
            spawn_freeplay_sprite("badge", "")
        end
        function on_freeplay_confirm(e)
            if e.song == "bopeebo" then
                e:cancel()
            end
        end
    "#;

    for (ext, src, cancel_song) in [("rhai", rhai_src, "tutorial"), ("lua", lua_src, "bopeebo")] {
        let mut host = ScriptHost::with_default_backends();
        host.load_source(
            ext,
            ScriptSource::inline(format!("freeplay_test.{ext}"), "test", src),
        )
        .expect("script should compile");
        let mut store = ModStore::default();
        let mut look = MenuScriptLook::default();

        let mut ctx = host.make_context(Default::default(), &mods, &mut store);
        let mut ev = ScriptEvent::new(HookKind::FreeplayOpen).with_field("character", "bf");
        host.dispatch(&HookKind::FreeplayOpen, &mut ev, &mut ctx);
        let ctx = host.finalize_context(ctx, &mut store);
        for cmd in ctx.commands {
            assert!(
                look.apply(&cmd),
                "expected MenuScriptLook to handle {cmd:?}"
            );
        }

        if ext == "rhai" {
            assert_eq!(look.freeplay_view.as_deref(), Some("genesis"));
            assert_eq!(look.freeplay_style.as_deref(), Some("pico"));
            assert_eq!(
                look.freeplay_bg.as_deref(),
                Some("ui/freeplay/backgrounds/pico/week1.png")
            );
            assert_eq!(look.freeplay_backing_color.as_deref(), Some("#112233"));
            assert!(look.is_freeplay_hidden("tutorial"));
            assert_eq!(look.freeplay_text("title"), Some("CUSTOM"));
            assert_eq!(look.freeplay_text("capsule:bopeebo"), Some("Bop!"));
            assert!(look.freeplay_sprites.contains_key("badge"));
        } else {
            assert_eq!(look.freeplay_view.as_deref(), Some("vslice"));
            assert_eq!(look.freeplay_style.as_deref(), Some("bf"));
            assert!(look.freeplay_bg.is_none());
            assert!(look.freeplay_backing_color.is_none());
            assert!(!look.is_freeplay_hidden("tutorial"));
            assert!(look.freeplay_text("title").is_none());
            assert!(look.freeplay_sprites.is_empty());
        }

        // Cancelable confirm check.
        let mut ctx = host.make_context(Default::default(), &mods, &mut store);
        let mut ev = ScriptEvent::new(HookKind::FreeplayConfirm).with_field("song", cancel_song);
        host.dispatch(&HookKind::FreeplayConfirm, &mut ev, &mut ctx);
        let _ = host.finalize_context(ctx, &mut store);
        assert!(ev.canceled, "{ext} should cancel {cancel_song}");
    }
}

#[test]
fn list_song_replays_reads_hrp_files_newest_first() {
    let tmp = std::env::temp_dir().join(format!(
        "heaven_freeplay_replays_test_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp);
    let song_dir = tmp.join("bopeebo");
    std::fs::create_dir_all(&song_dir).expect("create temp replay dir");

    for (name, score, diff) in [
        ("2026-01-01_10-00-00", 1200, "easy"),
        ("2026-01-02_12-00-00", 9800, "hard"),
    ] {
        let replay = Replay {
            header: ReplayHeader {
                engine_version: "0.1.0".to_string(),
                song_id: "bopeebo".to_string(),
                difficulty: diff.to_string(),
                variation: "default".to_string(),
                character: "bf".to_string(),
                rng_seed: 1,
                settings: ReplaySettings::default(),
                result: crate::core::save::ScoreRecord {
                    score,
                    ..Default::default()
                },
                ..Default::default()
            },
            keys: Vec::new(),
            notes: Vec::new(),
        };
        let bytes = encode_replay(&replay).expect("encode replay");
        std::fs::write(song_dir.join(format!("{name}.{REPLAY_EXTENSION}")), bytes)
            .expect("write replay");
    }

    let store = ReplayStore {
        dir: Some(tmp.clone()),
    };
    let entries = list_song_replays(Some(&store), "bopeebo");
    assert_eq!(entries.len(), 2);
    assert!(entries[0].label.contains("2026-01-02_12-00-00"));
    assert!(entries[0].label.contains("hard"));
    assert!(entries[0].label.contains("9800"));
    assert!(entries[1].label.contains("2026-01-01_10-00-00"));

    assert!(list_song_replays(Some(&store), "missing-song").is_empty());
    let _ = std::fs::remove_dir_all(&tmp);
}
