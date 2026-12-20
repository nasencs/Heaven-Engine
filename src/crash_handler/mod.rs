pub(crate) mod dialog;
pub(crate) mod report;

use std::backtrace::Backtrace;
use std::fs;
use std::panic::PanicHookInfo;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use dialog::{
    CRASH_TEXT, DialogText, MISSING_FILES_TEXT, resolve_or_extract_gif, resolve_or_extract_icon,
    show_native_crash_dialog,
};
pub use report::MissingFileLine;
use report::{CrashContext, format_missing_files_report, generate_session_id};

struct RuntimeCrashMeta {
    started_at: Instant,
    session_id: String,
    exe_path: PathBuf,
    restart_args: Vec<String>,
}

static META: OnceLock<RuntimeCrashMeta> = OnceLock::new();
static HANDLING_PANIC: AtomicBool = AtomicBool::new(false);
static FORCE_DIALOG_IN_DEBUG: AtomicBool = AtomicBool::new(false);

/// Decides whether to show the native GUI crash dialog.
///
/// Never pops up in debug builds by default so errors are not duplicated between the terminal
/// and a modal window; can still be explicitly enabled via `--test-crash` or
/// `HEAVEN_CRASH_DIALOG=1`.
pub fn should_show_crash_dialog(
    is_debug_build: bool,
    env_override: Option<&str>,
    forced_flag: bool,
) -> bool {
    if forced_flag {
        return true;
    }
    if let Some(val) = env_override {
        let v = val.trim();
        if v == "1" || v.eq_ignore_ascii_case("true") {
            return true;
        }
        if v == "0" || v.eq_ignore_ascii_case("false") {
            return false;
        }
    }
    !is_debug_build
}

/// Installs the global Heaven Engine panic/crash handler.
pub fn install() {
    let exe_path = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("heaven"));
    let restart_args: Vec<String> = std::env::args()
        .skip(1)
        .filter(|a| a != "--test-crash")
        .collect();
    let _ = META.set(RuntimeCrashMeta {
        started_at: Instant::now(),
        session_id: generate_session_id(),
        exe_path,
        restart_args,
    });

    let previous_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let env_val = std::env::var("HEAVEN_CRASH_DIALOG").ok();
        let show_gui = should_show_crash_dialog(
            cfg!(debug_assertions),
            env_val.as_deref(),
            FORCE_DIALOG_IN_DEBUG.load(Ordering::SeqCst),
        );

        // In debug builds without explicit override, keep the clean default terminal output only.
        if !show_gui {
            previous_hook(info);
            return;
        }

        // Guard against recursive panics opening multiple crash dialogs.
        if HANDLING_PANIC.swap(true, Ordering::SeqCst) {
            previous_hook(info);
            return;
        }

        handle_fatal_panic(info);
    }));
}

/// Triggers a deliberate test panic with the crash dialog explicitly enabled (works in debug
/// builds too via `--test-crash`).
pub fn trigger_test_crash() -> ! {
    FORCE_DIALOG_IN_DEBUG.store(true, Ordering::SeqCst);
    panic!("Simulated fatal error triggered via --test-crash");
}

fn extract_panic_message(info: &PanicHookInfo<'_>) -> String {
    if let Some(s) = info.payload().downcast_ref::<&str>() {
        (*s).to_string()
    } else if let Some(s) = info.payload().downcast_ref::<String>() {
        s.clone()
    } else {
        "Box<dyn Any> (non-string panic payload)".to_string()
    }
}

fn handle_fatal_panic(info: &PanicHookInfo<'_>) {
    let meta = META.get();
    let session_id = meta.map_or("00000000-0000-4000-8000-000000000000", |m| {
        m.session_id.as_str()
    });
    let uptime = meta.map_or_else(Default::default, |m| m.started_at.elapsed());
    let exe_path = meta
        .map(|m| m.exe_path.clone())
        .unwrap_or_else(|| PathBuf::from("heaven"));
    let restart_args: Vec<String> = meta.map(|m| m.restart_args.clone()).unwrap_or_default();

    let message = extract_panic_message(info);
    let location = info
        .location()
        .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()))
        .unwrap_or_else(|| "<unknown location>".to_string());
    let thread_name = std::thread::current()
        .name()
        .unwrap_or("<unnamed>")
        .to_string();
    let backtrace = Backtrace::force_capture();

    let ctx = CrashContext::build(
        session_id,
        uptime,
        message,
        location,
        thread_name,
        &backtrace,
    );
    let report_text = ctx.format_report();
    show_report(CRASH_TEXT, &report_text, &exe_path, &restart_args);
}

/// Writes `crash.log` (or a temp file when the working directory is read-only) and shows it in
/// the native dialog, or prints it when no dialog can be shown.
fn show_report(text: DialogText<'_>, report_text: &str, exe_path: &Path, restart_args: &[String]) {
    let report_path = PathBuf::from("crash.log");
    let effective_report_path = if fs::write(&report_path, report_text).is_ok() {
        report_path
    } else {
        let tmp = std::env::temp_dir().join("heaven_crash.log");
        let _ = fs::write(&tmp, report_text);
        tmp
    };

    let gif_path = resolve_or_extract_gif();
    let icon_path = resolve_or_extract_icon();
    let shown = show_native_crash_dialog(
        text,
        &effective_report_path,
        gif_path.as_deref(),
        icon_path.as_deref(),
        exe_path,
        restart_args,
    );
    if !shown {
        eprintln!("{report_text}");
    }
}

/// Exit code of [`fatal_missing_files`].
pub const MISSING_FILES_EXIT_CODE: i32 = 3;

/// Stops the game because files it cannot go on without are missing or broken.
///
/// Writes the report, shows it in the crash dialog (same rule as panics: release builds, or
/// `HEAVEN_CRASH_DIALOG=1`; otherwise printed to stderr) and exits with
/// [`MISSING_FILES_EXIT_CODE`]. It exits with `std::process::exit` instead of returning
/// `AppExit`: tearing down the renderer while pipelines still compile on worker threads crashes
/// some Vulkan drivers, and there is nothing left to save.
pub fn fatal_missing_files(what_stopped: &str, files: &[MissingFileLine]) -> ! {
    let meta = META.get();
    let session_id = meta.map_or("00000000-0000-4000-8000-000000000000", |m| {
        m.session_id.as_str()
    });
    let uptime = meta.map_or_else(Default::default, |m| m.started_at.elapsed());
    let exe_path = meta
        .map(|m| m.exe_path.clone())
        .unwrap_or_else(|| PathBuf::from("heaven"));
    let restart_args: Vec<String> = meta.map(|m| m.restart_args.clone()).unwrap_or_default();
    let report_text = format_missing_files_report(session_id, uptime, what_stopped, files);

    let env_val = std::env::var("HEAVEN_CRASH_DIALOG").ok();
    if should_show_crash_dialog(cfg!(debug_assertions), env_val.as_deref(), false) {
        show_report(MISSING_FILES_TEXT, &report_text, &exe_path, &restart_args);
    } else {
        eprintln!("{report_text}");
    }
    std::process::exit(MISSING_FILES_EXIT_CODE);
}
