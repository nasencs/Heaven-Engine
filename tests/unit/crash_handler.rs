use std::fs;
use std::panic::PanicHookInfo;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use crate::crash_handler::dialog::{resolve_or_extract_gif, resolve_or_extract_icon};
use crate::crash_handler::report::{
    CrashContext, format_uptime, format_utc_timestamp, generate_session_id,
};
use crate::crash_handler::should_show_crash_dialog;
use std::backtrace::Backtrace;
use std::time::Duration;

#[test]
fn debug_builds_suppress_crash_dialog_unless_forced() {
    assert!(!should_show_crash_dialog(true, None, false));
    assert!(should_show_crash_dialog(true, Some("1"), false));
    assert!(should_show_crash_dialog(true, None, true));

    assert!(should_show_crash_dialog(false, None, false));
    assert!(!should_show_crash_dialog(false, Some("0"), false));
}

#[test]
fn formats_utc_timestamp_uptime_and_crash_report_sections() {
    assert_eq!(format_utc_timestamp(0), "1970-01-01 00:00:00 UTC");
    assert_eq!(
        format_utc_timestamp(1_795_477_212),
        "2026-11-23 23:40:12 UTC"
    );
    assert_eq!(
        format_uptime(Duration::from_secs(14 * 60 + 37)),
        "00h 14m 37s"
    );

    let sid = generate_session_id();
    assert_eq!(sid.len(), 36);

    let ctx = CrashContext::build(
        &sid,
        Duration::from_secs(877),
        "test boom".to_string(),
        "src/main.rs:42:5".to_string(),
        "main".to_string(),
        &Backtrace::disabled(),
    );
    let report = ctx.format_report();
    assert!(report.contains("APPLICATION CRASH REPORT"));
    assert!(report.contains("SYSTEM INFORMATION"));
    assert!(report.contains("CRASH DETAILS"));
    assert!(report.contains("test boom"));
    assert!(report.contains("src/main.rs:42:5"));
}

#[test]
fn resolves_crash_gif_and_icon_assets() {
    let gif = resolve_or_extract_gif().expect("crash GIF must resolve or extract");
    assert!(gif.is_file());
    let icon = resolve_or_extract_icon().expect("crash icon PNG must resolve or extract");
    assert!(icon.is_file());
}
