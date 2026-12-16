use crate::build_info::*;

#[test]
fn build_date_is_an_iso_day() {
    let parts: Vec<&str> = BUILD_DATE.split('-').collect();
    assert_eq!(parts.len(), 3, "{BUILD_DATE}");
    let lens: Vec<usize> = parts.iter().map(|p| p.len()).collect();
    assert_eq!(lens, [4, 2, 2], "{BUILD_DATE}");
    assert!(parts.iter().all(|p| p.bytes().all(|b| b.is_ascii_digit())));
}

#[test]
fn prototype_watermark_names_the_build_and_carries_the_notice() {
    let channel = ReleaseChannel::Prototype;
    assert_eq!(version_label(channel, "2026-12-16"), "Prototype 2026-12-16");
    assert_eq!(
        watermark_version(channel, "2026-12-16"),
        "(Prototype 2026-12-16, everything is subject to change!)"
    );
    assert_eq!(watermark_notice(channel), Some(PROTOTYPE_NOTICE));
    assert!(PROTOTYPE_NOTICE.starts_with("Remember, this build is just a working prototype"));
}

#[test]
fn stable_watermark_drops_the_prototype_texts() {
    let channel = ReleaseChannel::Stable;
    let version = watermark_version(channel, "2026-12-16");
    assert_eq!(version, format!("(v{ENGINE_VERSION})"));
    assert!(!version.contains("Prototype") && !version.contains("subject to change"));
    assert_eq!(watermark_notice(channel), None);
}
