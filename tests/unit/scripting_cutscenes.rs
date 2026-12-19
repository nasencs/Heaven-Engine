//! Cutscene scripting API (`api::cutscenes`) in both backends.

use std::fs;

use crate::mods::{ModRegistry, ModStore};
use crate::play::cutscene::timeline::{CutsceneSource, StepWait};
use crate::scripting::api::{ScriptCommand, ScriptStateSnapshot};
use crate::scripting::events::{HookKind, ScriptEvent};
use crate::scripting::{ScriptHost, ScriptSource};

/// Runs the `create` hook of `code`; returns the cutscene commands, the `log` lines and the
/// runtime errors.
fn run(ext: &str, code: &str) -> (Vec<ScriptCommand>, Vec<String>, Vec<String>) {
    let dir =
        std::env::temp_dir().join(format!("heaven-cutscene-api-{ext}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("temp dir");
    let mods = ModRegistry::discover(dir.clone(), dir.join("mods-missing"));
    let mut host = ScriptHost::with_registry(mods.clone());
    host.load_source(
        ext,
        ScriptSource::inline(format!("cs.{ext}"), format!("cs-{ext}"), code),
    )
    .expect("load");
    let mut store = ModStore::with_root(&dir);
    let snapshot = ScriptStateSnapshot {
        cutscene_id: "intro".to_string(),
        ..ScriptStateSnapshot::default()
    };
    let mut ctx = host.make_context(snapshot, &mods, &mut store);
    let mut ev = ScriptEvent::new(HookKind::Create);
    host.dispatch(&HookKind::Create, &mut ev, &mut ctx);
    let errors = host.runtime_errors.clone();
    let ctx = host.finalize_context(ctx, &mut store);
    let _ = fs::remove_dir_all(&dir);
    let mut cutscene_cmds = Vec::new();
    let mut logs = Vec::new();
    for cmd in ctx.commands {
        match cmd {
            ScriptCommand::StartCutscene(_) | ScriptCommand::SkipCutscene => {
                cutscene_cmds.push(cmd);
            }
            ScriptCommand::Log { message, .. } => logs.push(message),
            _ => {}
        }
    }
    (cutscene_cmds, logs, errors)
}

fn check(ext: &str, code: &str) {
    let (cmds, logs, errors) = run(ext, code);
    assert!(errors.is_empty(), "{ext}: {errors:?}");
    assert_eq!(cmds.len(), 3, "{ext}: {cmds:?}");
    assert!(
        matches!(&cmds[0], ScriptCommand::StartCutscene(CutsceneSource::Id(id)) if id == "intro"),
        "{ext}: {:?}",
        cmds[0]
    );
    let ScriptCommand::StartCutscene(CutsceneSource::Ready(c)) = &cmds[1] else {
        panic!("{ext}: inline cutscene expected, got {:?}", cmds[1]);
    };
    assert_eq!(c.id, "dyn");
    assert!(!c.skippable);
    assert_eq!(c.tracks.len(), 1);
    assert_eq!(c.tracks[0][0].wait, StepWait::Seconds(0.5));
    assert_eq!(c.tracks[0][1].calls[0].func, "play_anim");
    assert!(matches!(cmds[2], ScriptCommand::SkipCutscene));
    assert!(
        logs.iter().any(|l| l.contains("playing intro")),
        "{ext}: {logs:?}"
    );
    assert!(
        logs.iter().any(|l| l.contains("unknown step type 'boom'")),
        "{ext}: a bad inline cutscene is an error the script can catch: {logs:?}"
    );
}

#[test]
fn start_skip_and_query_cutscenes_from_rhai() {
    check(
        "rhai",
        r#"
        fn on_create() {
            start_cutscene("intro");
            start_cutscene(#{ "id": "dyn", "skippable": false, "steps": [
                #{ "type": "wait", "seconds": 0.5 },
                #{ "type": "anim", "target": "bf", "anim": "hey" }
            ] });
            skip_cutscene();
            log("playing " + cutscene_id());
            try {
                start_cutscene(#{ "steps": [#{ "type": "boom" }] });
            } catch (e) {
                log("caught " + e);
            }
        }
        "#,
    );
}

#[test]
fn start_skip_and_query_cutscenes_from_lua() {
    check(
        "lua",
        r#"
        function on_create()
            start_cutscene("intro")
            start_cutscene({ id = "dyn", skippable = false, steps = {
                { type = "wait", seconds = 0.5 },
                { type = "anim", target = "bf", anim = "hey" },
            } })
            skip_cutscene()
            log("playing " .. cutscene_id())
            local ok, err = pcall(start_cutscene, { steps = { { type = "boom" } } })
            if not ok then log("caught " .. tostring(err)) end
        end
        "#,
    );
}
