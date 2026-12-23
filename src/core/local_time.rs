//! The local date and time, for scripts (`date()`): the C library the platform already links
//! converts it (`localtime_r`, `_localtime64_s` on Windows); where that fails or does not exist,
//! UTC is used instead.

use std::time::{SystemTime, UNIX_EPOCH};

/// A calendar date and wall-clock time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateTime {
    pub year: i64,
    /// 1–12.
    pub month: u32,
    /// 1–31.
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
    /// 0 = Sunday … 6 = Saturday.
    pub weekday: u32,
}

/// Now, in the local time zone (UTC when it cannot be read).
pub fn now_local() -> DateTime {
    let unix_s = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_secs()).ok())
        .unwrap_or(0);
    local_from_unix_s(unix_s).unwrap_or_else(|| utc_from_unix_s(unix_s))
}

/// `unix_s` (seconds since 1970-01-01 UTC) as a UTC date and time.
pub fn utc_from_unix_s(unix_s: i64) -> DateTime {
    let days = unix_s.div_euclid(86_400);
    let secs_of_day = unix_s.rem_euclid(86_400);
    // Howard Hinnant's `civil_from_days`.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    // 1970-01-01 was a Thursday.
    let weekday = (days + 4).rem_euclid(7);
    let small = |v: i64| u32::try_from(v).unwrap_or(0);
    DateTime {
        year,
        month: small(month),
        day: small(day),
        hour: small(secs_of_day / 3_600),
        minute: small(secs_of_day % 3_600 / 60),
        second: small(secs_of_day % 60),
        weekday: small(weekday),
    }
}

/// C `struct tm`: the nine `int` fields every platform shares, then room for the ones some add
/// (glibc and Apple's `tm_gmtoff` and `tm_zone`).
#[cfg(any(unix, windows))]
#[repr(C, align(8))]
struct Tm {
    tm_sec: std::ffi::c_int,
    tm_min: std::ffi::c_int,
    tm_hour: std::ffi::c_int,
    tm_mday: std::ffi::c_int,
    tm_mon: std::ffi::c_int,
    tm_year: std::ffi::c_int,
    tm_wday: std::ffi::c_int,
    tm_yday: std::ffi::c_int,
    tm_isdst: std::ffi::c_int,
    _platform_fields: [u8; 64],
}

#[cfg(any(unix, windows))]
impl Tm {
    fn zeroed() -> Self {
        Self {
            tm_sec: 0,
            tm_min: 0,
            tm_hour: 0,
            tm_mday: 0,
            tm_mon: 0,
            tm_year: 0,
            tm_wday: 0,
            tm_yday: 0,
            tm_isdst: 0,
            _platform_fields: [0; 64],
        }
    }

    fn to_date_time(&self) -> Option<DateTime> {
        let field = |v: std::ffi::c_int| u32::try_from(v).ok();
        Some(DateTime {
            year: i64::from(self.tm_year) + 1_900,
            month: field(self.tm_mon)? + 1,
            day: field(self.tm_mday)?,
            hour: field(self.tm_hour)?,
            minute: field(self.tm_min)?,
            // 60 is a leap second.
            second: field(self.tm_sec)?.min(59),
            weekday: field(self.tm_wday)?,
        })
    }
}

#[cfg(unix)]
fn local_from_unix_s(unix_s: i64) -> Option<DateTime> {
    // `time_t` is a C `long` on the Unix targets the engine builds for.
    let time = std::ffi::c_long::try_from(unix_s).ok()?;
    unsafe extern "C" {
        fn localtime_r(time: *const std::ffi::c_long, result: *mut Tm) -> *mut Tm;
    }
    let mut tm = Tm::zeroed();
    // SAFETY: both pointers are valid for the call; `tm` is 8-aligned and larger than every
    // platform's `struct tm`, and `localtime_r` writes only into it (it is the thread-safe
    // variant, with no shared result buffer). It returns null on failure.
    let result = unsafe { localtime_r(&time, &mut tm) };
    if result.is_null() {
        return None;
    }
    tm.to_date_time()
}

#[cfg(windows)]
fn local_from_unix_s(unix_s: i64) -> Option<DateTime> {
    unsafe extern "C" {
        fn _localtime64_s(result: *mut Tm, time: *const i64) -> std::ffi::c_int;
    }
    let mut tm = Tm::zeroed();
    // SAFETY: both pointers are valid for the call; `tm` is larger than the CRT's `struct tm`
    // (nine `int`s), which `_localtime64_s` fills; it returns non-zero on failure.
    let status = unsafe { _localtime64_s(&mut tm, &unix_s) };
    if status != 0 {
        return None;
    }
    tm.to_date_time()
}

#[cfg(not(any(unix, windows)))]
fn local_from_unix_s(_unix_s: i64) -> Option<DateTime> {
    None
}
