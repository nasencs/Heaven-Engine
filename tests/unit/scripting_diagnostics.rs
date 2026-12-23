use crate::mods::scripting::diagnostics::*;

fn sample(seq: u64, line: u32) -> ScriptDiagnostic {
    ScriptDiagnostic {
        kind: ScriptDiagKind::Runtime,
        file: "demo/bad.rhai".to_string(),
        line: Some(line),
        column: Some(4),
        hook: Some("onUpdate".to_string()),
        message: "Variable not found: foo".to_string(),
        repeats: 1,
        seq,
    }
}

#[test]
fn banner_names_file_line_and_hint_keys_live_with_the_panel() {
    let text = format_script_error_banner(&[sample(1, 18)]);
    assert!(text.contains("demo/bad.rhai:18:4"), "{text}");
    assert!(text.contains("runtime"), "{text}");
    assert!(text.contains("hook onUpdate"), "{text}");
    assert!(text.contains("Variable not found: foo"), "{text}");
    assert!(SCRIPT_ERROR_HINT.contains("Backspace"));
    assert!(SCRIPT_ERROR_HINT.contains("Shift+S"));
}

#[test]
fn log_lists_newest_first_and_empty_log_is_explicit() {
    let text = format_script_error_log(&[sample(1, 2), sample(2, 9)]);
    let first = text.find("bad.rhai:9:4").expect("newest");
    let second = text.find("bad.rhai:2:4").expect("older");
    assert!(first < second, "{text}");
    let empty = format_script_error_log(&[]);
    assert!(empty.contains("No script errors."), "{empty}");
}

#[test]
fn dismiss_hides_until_a_new_error_and_shift_s_toggles_the_log() {
    let mut view = ScriptErrorView::default();
    step_script_error_view(&mut view, 1, 1, ScriptErrorAction::None);
    assert!(view.banner);
    assert!(!view.log_open);

    step_script_error_view(&mut view, 1, 1, ScriptErrorAction::Dismiss);
    assert!(!view.panel_open());

    step_script_error_view(&mut view, 1, 1, ScriptErrorAction::None);
    assert!(!view.panel_open());

    step_script_error_view(&mut view, 1, 2, ScriptErrorAction::None);
    assert!(view.banner);

    step_script_error_view(&mut view, 1, 2, ScriptErrorAction::ToggleLog);
    assert!(view.log_open);
    step_script_error_view(&mut view, 1, 2, ScriptErrorAction::ToggleLog);
    assert!(!view.log_open);
    assert!(view.banner);

    step_script_error_view(&mut view, 1, 2, ScriptErrorAction::Dismiss);
    step_script_error_view(&mut view, 1, 0, ScriptErrorAction::ToggleLog);
    assert!(view.log_open);
    step_script_error_view(&mut view, 1, 0, ScriptErrorAction::ToggleLog);
    assert!(!view.panel_open());
}

#[test]
fn reload_epoch_shows_the_new_failure() {
    let mut view = ScriptErrorView::default();
    step_script_error_view(&mut view, 1, 3, ScriptErrorAction::Dismiss);
    assert!(!view.panel_open());
    step_script_error_view(&mut view, 2, 1, ScriptErrorAction::None);
    assert!(view.banner);
    assert_eq!(view.acked_seq, 0);
}

#[test]
fn repeating_banner_does_not_change_as_the_count_grows() {
    let mut first = sample(1, 4);
    first.repeats = 2;
    let mut later = first.clone();
    later.repeats = 4510;
    assert_eq!(
        format_script_error_banner(std::slice::from_ref(&first)),
        format_script_error_banner(std::slice::from_ref(&later))
    );
    assert!(format_script_error_banner(std::slice::from_ref(&later)).contains("(repeating)"));
}

#[test]
fn rhai_suffix_keeps_the_inner_line_and_reports_the_outer_one() {
    let raw = "Variable not found: foo (line 4, position 2)\nin call to function 'onUpdate' (line 9, position 0)";
    let (message, line, column) = split_rhai_position_suffix(raw);
    assert_eq!(line, Some(9));
    assert_eq!(column, None);
    assert!(message.contains("(line 4, position 2)"), "{message}");
    assert!(message.contains("onUpdate"), "{message}");
    assert!(!message.contains("(line 9"), "{message}");
}

#[test]
fn a_prop_z_no_camera_draws_is_reported() {
    use crate::mods::ModRegistry;
    use crate::mods::scripting::api::{ScriptCommand, ScriptStateSnapshot};
    use crate::mods::scripting::events::{HookKind, ScriptEvent};
    use crate::mods::scripting::{ScriptHost, ScriptSource};
    use crate::mods::store::ModStore;

    let dir = std::env::temp_dir().join(format!("heaven-prop-z-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mods = ModRegistry::discover(dir.clone(), dir.join("mods-missing"));
    let mut host = ScriptHost::with_registry(mods.clone());
    let code = r##"fn on_create() {
        spawn_rect("seen", 10, 10, "#000000", 0, 0, 999);
        spawn_hud_rect("cover", 10, 10, "#000000", 0, 0, 99999);
        prop_z("seen", -1500);
    }"##;
    host.load_source(
        "rhai",
        ScriptSource::inline("z.rhai".to_string(), "demo".to_string(), code.to_string()),
    )
    .unwrap();
    let mut store = ModStore::with_root(&dir);
    let mut ctx = host.make_context(ScriptStateSnapshot::default(), &mods, &mut store);
    let mut ev = ScriptEvent::new(HookKind::Create);
    host.dispatch(&HookKind::Create, &mut ev, &mut ctx);
    let ctx = host.finalize_context(ctx, &mut store);
    let warned: Vec<&str> = ctx
        .commands
        .iter()
        .filter_map(|c| match c {
            ScriptCommand::Log { message, .. } if message.contains("will not be drawn") => {
                Some(message.as_str())
            }
            _ => None,
        })
        .collect();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(warned.len(), 2, "{warned:?}");
    assert!(warned[0].contains("'cover'") && warned[0].contains("99999"));
    assert!(warned[1].contains("'seen'") && warned[1].contains("-1500"));
}
