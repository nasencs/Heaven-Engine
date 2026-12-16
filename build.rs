//! Build script: records the build date (UTC, `YYYY-MM-DD`) as `HEAVEN_BUILD_DATE`, shown by the
//! main menu watermark (`src/build_info.rs`).
//!
//! The date comes from, in order: the `HEAVEN_BUILD_DATE` environment variable (used as is),
//! `SOURCE_DATE_EPOCH` (seconds since the Unix epoch, for reproducible builds), or the clock.
//! The script runs again when `src/`, this file or those variables change, so a build made from
//! changed sources carries the day it was compiled; CI and release builds always start clean.

use std::time::{SystemTime, UNIX_EPOCH};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-env-changed=HEAVEN_BUILD_DATE");
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");

    let date = match std::env::var("HEAVEN_BUILD_DATE") {
        Ok(date) if !date.trim().is_empty() => date.trim().to_string(),
        _ => {
            let epoch_s = std::env::var("SOURCE_DATE_EPOCH")
                .ok()
                .and_then(|v| v.trim().parse::<u64>().ok())
                .unwrap_or_else(|| {
                    SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .map(|d| d.as_secs())
                        .unwrap_or(0)
                });
            utc_date(epoch_s)
        }
    };
    println!("cargo:rustc-env=HEAVEN_BUILD_DATE={date}");
}

/// `YYYY-MM-DD` (UTC) for `epoch_s` seconds since 1970-01-01, using Howard Hinnant's
/// days-to-civil algorithm (proleptic Gregorian calendar).
fn utc_date(epoch_s: u64) -> String {
    let days = (epoch_s / 86_400) as i64;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}
