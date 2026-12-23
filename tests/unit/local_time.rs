use crate::core::local_time::{DateTime, now_local, utc_from_unix_s};

#[test]
fn unix_seconds_become_calendar_dates() {
    assert_eq!(
        utc_from_unix_s(0),
        DateTime {
            year: 1970,
            month: 1,
            day: 1,
            hour: 0,
            minute: 0,
            second: 0,
            weekday: 4,
        }
    );
    // A leap day, and the second before the epoch.
    let leap = utc_from_unix_s(951_825_784);
    assert_eq!((leap.year, leap.month, leap.day), (2000, 2, 29));
    assert_eq!((leap.hour, leap.minute, leap.second), (12, 3, 4));
    assert_eq!(leap.weekday, 2);
    let before = utc_from_unix_s(-1);
    assert_eq!((before.year, before.month, before.day), (1969, 12, 31));
    assert_eq!((before.hour, before.minute, before.second), (23, 59, 59));
    assert_eq!(before.weekday, 3);
    // April Fools' 2027 (a Thursday).
    let april = utc_from_unix_s(1_806_537_600);
    assert_eq!(
        (april.year, april.month, april.day, april.weekday),
        (2027, 4, 1, 4)
    );
}

#[test]
fn the_local_date_is_a_valid_calendar_date() {
    let now = now_local();
    assert!(now.year >= 2024, "{now:?}");
    assert!((1..=12).contains(&now.month), "{now:?}");
    assert!((1..=31).contains(&now.day), "{now:?}");
    assert!(
        now.hour < 24 && now.minute < 60 && now.second < 60,
        "{now:?}"
    );
    assert!(now.weekday < 7, "{now:?}");
}
