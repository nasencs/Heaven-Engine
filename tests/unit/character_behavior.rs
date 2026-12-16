use crate::play::characters::behavior::{
    COMPOSITE_RT_MAX_SIZE, COMPOSITE_RT_MIN_SIZE, COMPOSITE_RT_SIZE,
    compute_composite_rt_dimensions,
};

#[test]
fn composite_rt_dimensions_fall_back_on_invalid_bounds() {
    assert_eq!(
        compute_composite_rt_dimensions([0.0, -5.0], [f32::NAN, f32::INFINITY]),
        [COMPOSITE_RT_SIZE, COMPOSITE_RT_SIZE]
    );
}

#[test]
fn composite_rt_dimensions_clamp_between_min_and_max() {
    assert_eq!(
        compute_composite_rt_dimensions([120.0, 200.0], [150.0, 220.0]),
        [COMPOSITE_RT_MIN_SIZE, COMPOSITE_RT_MIN_SIZE]
    );
    assert_eq!(
        compute_composite_rt_dimensions([2200.0, 1900.0], [2400.0, 2100.0]),
        [COMPOSITE_RT_MAX_SIZE, COMPOSITE_RT_MAX_SIZE]
    );
}

#[test]
fn composite_rt_dimensions_account_for_larger_clip_bounds_and_padding() {
    // ref = 500, max_clip = 700 -> symmetric extent = 2*700 - 500 = 900 (+ 128 pad = 1028)
    assert_eq!(
        compute_composite_rt_dimensions([500.0, 600.0], [700.0, 600.0]),
        [1028, 728]
    );
}

#[test]
fn reflection_mirrors_the_parent_pose_about_its_anchor() {
    use crate::play::characters::behavior::char_frame_top_y;
    // Animate-style frames: each anim has bounds `(top, height)`, and its offset keeps the
    // feet (symbol y = FEET) where the idle frame puts them: offset = idle_top - top.
    const FEET: f32 = 300.0;
    let (slot, data_off, s, gap) = (500.0_f32, 0.0_f32, 0.8_f32, -24.0_f32);
    let idle = (0.0_f32, 320.0_f32);
    let anims = [idle, (-40.0, 380.0), (25.0, 290.0), (-129.0, 470.0)];
    // The reflection's slot sits `idle_h * s + gap` under the parent's (`char_underlay`).
    let mirror_slot = slot + idle.1 * s + gap;

    let parent_feet = |(top, h): (f32, f32)| {
        let off = idle.0 - top;
        char_frame_top_y(slot, data_off, s, off, idle.1, h, false) + (FEET - top) * s
    };
    // A vertically flipped frame draws symbol y at `top_y + (top + h - y) * s`.
    let mirror_feet = |(top, h): (f32, f32)| {
        let off = idle.0 - top;
        char_frame_top_y(mirror_slot, data_off, s, off, idle.1, h, true) + (top + h - FEET) * s
    };

    let p0 = parent_feet(idle);
    let m0 = mirror_feet(idle);
    for anim in anims {
        assert!(
            (parent_feet(anim) - p0).abs() < 1e-3,
            "parent feet moved: {anim:?}"
        );
        assert!(
            (mirror_feet(anim) - m0).abs() < 1e-3,
            "reflection feet moved: {anim:?}"
        );
    }
    // Idle placement is unchanged: the reflection's frame starts `gap` under the idle bottom.
    let idle_bottom = char_frame_top_y(slot, data_off, s, 0.0, idle.1, idle.1, false) + idle.1 * s;
    let mirror_top = char_frame_top_y(mirror_slot, data_off, s, 0.0, idle.1, idle.1, true);
    assert!((mirror_top - (idle_bottom + gap)).abs() < 1e-3);
}
