use crate::build_info::*;

/// `YYYYMMDD.SSSSS`: date without separators, then seconds since midnight (UTC) in
/// upper-case hex, so two builds on the same day differ.
#[test]
fn build_id_is_date_and_hex_seconds_of_day() {
    let (date, time) = BUILD_ID.split_once('.').expect("date.time");
    assert_eq!(date.len(), 8, "{BUILD_ID}");
    assert!(date.bytes().all(|b| b.is_ascii_digit()), "{BUILD_ID}");
    assert_eq!(time.len(), 5, "{BUILD_ID}");
    assert!(
        time.bytes()
            .all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(&b)),
        "{BUILD_ID}"
    );
    let seconds = u32::from_str_radix(time, 16).expect("hex");
    assert!(seconds < 86_400, "{BUILD_ID}");
}

#[test]
fn prototype_watermark_names_the_build_and_carries_the_notice() {
    let channel = ReleaseChannel::Prototype;
    assert_eq!(
        version_label(channel, "20261216.0A8C0"),
        "Prototype 20261216.0A8C0"
    );
    assert_eq!(
        watermark_version(channel, "20261216.0A8C0"),
        "(Prototype 20261216.0A8C0, everything is subject to change!)"
    );
    assert_eq!(watermark_notice(channel), Some(PROTOTYPE_NOTICE));
    assert!(PROTOTYPE_NOTICE.starts_with("Remember, this build is just a working prototype"));
}

#[test]
fn stable_watermark_drops_the_prototype_texts() {
    let channel = ReleaseChannel::Stable;
    let version = watermark_version(channel, "20261216.0A8C0");
    assert_eq!(version, format!("(v{ENGINE_VERSION})"));
    assert!(!version.contains("Prototype") && !version.contains("subject to change"));
    assert_eq!(watermark_notice(channel), None);
}
