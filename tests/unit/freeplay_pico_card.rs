use super::*;

#[test]
fn strips_always_cover_the_screen() {
    for period in [1540.0, 2068.0, 2129.0] {
        for moved in [-5000.0, -1.0, 0.0, 700.0, 1539.0, 90_000.0] {
            let first = strip_x(moved, period, 0);
            let last = strip_x(moved, period, COPIES - 1);
            assert!(first <= 0.0, "{period} {moved}: starts at {first}");
            // Up to one gap (20 px at most) may show, as between any two copies.
            assert!(last + period >= 640.0, "{period} {moved}: ends too early");
        }
    }
}

#[test]
fn guns_light_up_by_scroll_progress() {
    assert_eq!(Gun::at(100.0), Some(Gun::Uzi));
    assert_eq!(Gun::at(400.0), None);
    assert_eq!(Gun::at(600.0), Some(Gun::Sniper));
    assert_eq!(Gun::at(1000.0), Some(Gun::Rifle));
    assert_eq!(Gun::at(1400.0), None);
    assert_eq!(Gun::at(1500.0), Some(Gun::RocketLauncher));
    assert_eq!(Gun::at(2100.0), None);
}

#[test]
fn glow_pulses_less_often_in_fast_songs() {
    assert_eq!(glow_beats(100.0), 1);
    assert_eq!(glow_beats(140.0), 2);
    assert_eq!(glow_beats(300.0), 4);
    assert_eq!(glow_beats(900.0), 8);
    assert_eq!(glow_alphas(0.0), [1.0, 0.0]);
    assert_eq!(glow_alphas(1.0), [0.0, 1.0]);
}

#[test]
fn confirm_darkens_the_image_shot_by_shot() {
    let red = |c: f32| (confirm_image_color(c).to_srgba().red * 255.0).round() as u32;
    assert_eq!(red(0.0), 0xFF);
    assert_eq!(red(9.99 / 24.0), 0x8A);
    assert_eq!(red(10.01 / 24.0), 0x35);
    assert_eq!(red(13.5 / 24.0), 0x69);
    assert_eq!(red(5.0), 0x80);
}

#[test]
fn faint_light_is_weaker_in_linear_blending() {
    assert!((flixel_alpha(1.0, 0.8, 0.2) - 1.0).abs() < 1e-4);
    assert_eq!(flixel_alpha(0.0, 0.8, 0.2), 0.0);
    // 30 % of white over black is sRGB 0.3, about 7 % of the light.
    assert!((flixel_alpha(0.3, 1.0, 0.0) - 0.073).abs() < 0.002);
}
