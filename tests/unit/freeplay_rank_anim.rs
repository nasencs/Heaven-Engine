use bevy::prelude::*;

use crate::play::hud::judgement::ClearRank;
use crate::ui::freeplay::rank_anim::{
    END_S, IMPACT_S, ORIGINAL_POS, RANK_IN_S, RankEvent, SLAM_S, covering_zoom, events_between,
    interval_shake, linear_add_alpha, neighbour_wobble, rank_frame, rank_freeplay_color,
    rank_in_sound,
};
use crate::ui::results::data::FistPumpFrames;

fn assert_close(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 0.01,
        "expected {expected}, got {actual}"
    );
}

#[test]
fn rank_events_fire_once_in_order() {
    assert_eq!(events_between(None, 0.0), vec![RankEvent::Start]);
    assert!(events_between(Some(0.0), 0.3).is_empty());
    assert_eq!(
        events_between(Some(0.3), 3.0),
        vec![
            RankEvent::RankIn,
            RankEvent::Slam,
            RankEvent::Impact,
            RankEvent::End
        ]
    );
    // A long frame does not repeat an event already passed.
    assert_eq!(
        events_between(Some(RANK_IN_S), SLAM_S),
        vec![RankEvent::Slam]
    );
}

#[test]
fn rank_frame_follows_rank_anim_start_display_and_slam() {
    // Before the DJ intro ends the screen is black.
    let before = rank_frame(-1.0);
    assert_close(before.black_alpha, 1.0);
    assert_close(before.menu_zoom, 1.0);
    // `rankAnimStart`: cameras at 1.85 / 1.15, black fading over 0.5 s, capsule centred.
    let start = rank_frame(0.0);
    assert_close(start.rank_zoom, 1.85);
    assert_close(start.menu_zoom, 1.15);
    assert_close(start.black_alpha, 1.0);
    assert_close(start.dim_alpha, 1.0);
    assert!(start.capsule_on_rank_camera);
    assert!(start.rank_scale.is_none());
    assert!(start.old_rank_visible);
    assert_close(rank_frame(0.5).black_alpha, 0.0);
    // `rankDisplayNew`: the badge shrinks from 20 to 0.9 in 0.1 s.
    assert_close(rank_frame(0.5).rank_scale.unwrap_or(0.0), 20.0);
    assert_close(rank_frame(0.6).rank_scale.unwrap_or(0.0), 0.9);
    // The rank lands: rank camera jumps to 1.3 and the capsule is nudged.
    let landed = rank_frame(RANK_IN_S);
    assert_close(landed.rank_zoom, 1.3);
    assert!(!landed.old_rank_visible);
    assert_close(landed.capsule_angle_deg, -3.0);
    // Impact: back in the list, cameras bounce from 0.8, the vignette flashes.
    let impact = rank_frame(IMPACT_S);
    assert_eq!(impact.capsule_pos, ORIGINAL_POS);
    assert_close(impact.menu_zoom, 0.8);
    assert_close(impact.vignette_alpha, 1.0);
    assert_close(rank_frame(SLAM_S + 0.5).dim_alpha, 0.0);
    let end = rank_frame(END_S);
    assert!(!end.capsule_on_rank_camera);
    assert!(end.vignette_alpha < 0.01);
}

#[test]
fn interval_shake_fades_and_stops() {
    assert_eq!(interval_shake(-0.1, 0.6, 1.0 / 24.0, 0.12, 100.0, 1), None);
    assert_eq!(interval_shake(0.6, 0.6, 1.0 / 24.0, 0.12, 100.0, 1), None);
    // Nothing moves before the first interval.
    assert_eq!(
        interval_shake(0.0, 0.6, 1.0 / 24.0, 0.12, 100.0, 1),
        Some(Vec2::ZERO)
    );
    for step in 1..14 {
        let t = step as f32 / 24.0 + 0.001;
        let offset = interval_shake(t, 0.6, 1.0 / 24.0, 0.12, 100.0, 7).unwrap_or(Vec2::MAX);
        assert!(offset.x.abs() <= 12.0 && offset.y.abs() <= 12.0, "{offset}");
    }
}

#[test]
fn only_the_five_nearest_capsules_wobble_after_a_delay() {
    assert!(neighbour_wobble(IMPACT_S, 5, 1).is_none());
    assert!(neighbour_wobble(IMPACT_S - 0.01, 0, 1).is_none());
    assert!(neighbour_wobble(IMPACT_S, 0, 1).is_some());
    // `distFromSelected / 20` seconds of delay.
    assert!(neighbour_wobble(IMPACT_S + 0.1, 3, 1).is_none());
    let (_, angle) = neighbour_wobble(IMPACT_S + 0.15, 3, 1).unwrap_or_default();
    assert!(angle.abs() <= 4.0);
}

#[test]
fn rank_colors_and_sounds_match_scoring_rank() {
    assert_eq!(
        rank_freeplay_color(ClearRank::Excellent),
        Color::srgb_u8(0xFD, 0xCB, 0x42)
    );
    assert_eq!(
        rank_freeplay_color(ClearRank::Loss),
        Color::srgb_u8(0x60, 0x44, 0xFF)
    );
    assert_eq!(
        rank_in_sound(ClearRank::Loss),
        "ui/freeplay/ranks/in/bad.ogg"
    );
    assert_eq!(
        rank_in_sound(ClearRank::Marvelous),
        "ui/freeplay/ranks/in/perfect.ogg"
    );
    assert_eq!(
        rank_in_sound(ClearRank::Great),
        "ui/freeplay/ranks/in/normal.ogg"
    );
}

#[test]
fn fist_pump_frames_loop_the_intro_then_play_on() {
    let frames: FistPumpFrames = serde_json::from_str(
        r#"{"introStartFrame":0,"introEndFrame":4,"loopStartFrame":4,"loopEndFrame":-1,
            "introBadStartFrame":0,"introBadEndFrame":4,"loopBadStartFrame":4,"loopBadEndFrame":-1}"#,
    )
    .unwrap_or_default();
    assert_eq!(frames.intro(false), (0, Some((0, 4))));
    assert_eq!(frames.after_slam(false), (4, None));
    assert_eq!(frames.after_slam(true), (4, None));
}

#[test]
fn the_impact_never_uncovers_the_main_menu() {
    let zoom = rank_frame(IMPACT_S).menu_zoom;
    assert_close(covering_zoom(zoom, Vec2::ZERO), 1.0);
    assert_close(covering_zoom(1.15, Vec2::ZERO), 1.15);
    // Shifted 5.76 px, the screen's half width must still reach the edge.
    let shake = Vec2::new(-5.76, 1.0);
    let covered = covering_zoom(zoom, shake);
    assert!(640.0 / covered + 5.76 <= 640.001);
}

#[test]
fn additive_alpha_keeps_its_ends_and_fades_faster() {
    assert_close(linear_add_alpha(1.0), 1.0);
    assert_close(linear_add_alpha(0.0), 0.0);
    assert!(linear_add_alpha(0.5) < 0.25);
}

#[test]
fn freeplay_draws_atlas_pieces_with_their_whole_matrix() {
    use crate::play::characters::spawn::CompositeAffine2d;
    use crate::ui::{ActiveScene, AppScene};
    let mut app = App::new();
    app.add_plugins(crate::ui::freeplay::FreeplayPlugin)
        .insert_resource(AppScene {
            current: ActiveScene::MainMenu,
            ..Default::default()
        });
    // The DJ's body in `Confirm`: rotated and stretched, which no `Transform` can hold.
    let piece = CompositeAffine2d {
        active: true,
        cols: [0.75, 0.48, -0.52, 0.82],
        translation: Vec3::new(10.0, 20.0, 3.0),
    };
    let entity = app
        .world_mut()
        .spawn((piece, GlobalTransform::default()))
        .id();
    app.world_mut().run_schedule(PostUpdate);
    let drawn = app.world().get::<GlobalTransform>(entity).unwrap();
    let corner = drawn.transform_point(Vec3::new(100.0, 100.0, 0.0));
    assert_close(corner.x, 10.0 + 75.0 - 52.0);
    assert_close(corner.y, 20.0 + 48.0 + 82.0);
}
