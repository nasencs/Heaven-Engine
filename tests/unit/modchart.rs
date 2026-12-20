//! Native modcharts: modifier table, beat timeline, note path and hold strips.

use bevy::math::Vec2;

use crate::mods::ModRegistry;
use crate::play::notes::modchart::modifiers::{LaneMods, Modifier, neutral_lane_mods};
use crate::play::notes::modchart::path::{LaneLayout, ModClock, PlaceKind, place};
use crate::play::notes::modchart::timeline::{ModEvent, ModTarget, ModTimeline};
use crate::play::notes::modchart::{LANE_SLOTS, ModValues};
use crate::play::notes::render::modchart_holds::{HoldShape, HoldStrip, build_hold_strip};
use crate::play::notes::skin::NoteStyle;
use crate::play::notes::strum::Strumline;
use crate::play::playlist::PlayStatePlaylist;
use crate::play::scene::PlayState;
use crate::play::types::PlayStateParams;
use crate::scripting::api::{ScriptCommand, ScriptStateSnapshot};
use crate::utils::easing::EaseKind;

fn set(beat: f64, value: f32) -> ModEvent {
    ModEvent {
        start_beat: beat,
        len_beats: 0.0,
        value,
        ease: None,
        live: false,
    }
}

fn ease(beat: f64, len: f64, value: f32) -> ModEvent {
    ModEvent {
        start_beat: beat,
        len_beats: len,
        value,
        ease: Some(EaseKind::Linear),
        live: false,
    }
}

fn values_at(tl: &mut ModTimeline, beat: f64) -> Box<ModValues> {
    let mut out = Box::new([neutral_lane_mods(); LANE_SLOTS]);
    tl.evaluate(beat, &mut out);
    out
}

#[test]
fn modifier_names_are_canonical_and_indexed_in_order() {
    for (i, m) in Modifier::ALL.into_iter().enumerate() {
        assert_eq!(m.index(), i, "{m:?}");
        assert_eq!(Modifier::from_name(m.name()), Some(m));
        assert!(
            m.name().chars().all(|c| c.is_ascii_lowercase() || c == '_'),
            "{}",
            m.name()
        );
    }
    assert_eq!(Modifier::from_name("Drunk"), None, "no case aliases");
    assert_eq!(Modifier::Scale.neutral(), 1.0);
    assert_eq!(Modifier::Drunk.neutral(), 0.0);
}

#[test]
fn mod_targets_cover_the_lane_pos_numbering() {
    assert_eq!(ModTarget::parse("both").map(|t| t.slots()), Some(0..8));
    assert_eq!(ModTarget::parse("player").map(|t| t.slots()), Some(0..4));
    assert_eq!(ModTarget::parse("opponent").map(|t| t.slots()), Some(4..8));
    assert_eq!(ModTarget::parse("5").map(|t| t.slots()), Some(5..6));
    assert_eq!(ModTarget::parse("8"), None);
    assert_eq!(ModTarget::parse("Player"), None);
}

#[test]
fn timeline_sets_and_eases_from_the_value_at_the_start() {
    let mut tl = ModTimeline::default();
    let d = Modifier::Drunk.index();
    tl.add(Modifier::Drunk, ModTarget::Player, set(4.0, 2.0));
    tl.add(Modifier::Drunk, ModTarget::Player, ease(8.0, 4.0, 0.0));

    assert_eq!(values_at(&mut tl, 0.0)[0][d], 0.0);
    assert_eq!(values_at(&mut tl, 5.0)[0][d], 2.0);
    assert!((values_at(&mut tl, 10.0)[0][d] - 1.0).abs() < 1e-5);
    assert_eq!(values_at(&mut tl, 20.0)[0][d], 0.0);
    // Opponent lanes are untouched.
    assert_eq!(values_at(&mut tl, 5.0)[4][d], 0.0);
}

#[test]
fn timeline_gives_the_same_values_after_seeking_back() {
    let mut tl = ModTimeline::default();
    tl.add(Modifier::Tipsy, ModTarget::Both, ease(0.0, 2.0, 1.0));
    tl.add(Modifier::Tipsy, ModTarget::Both, ease(1.0, 2.0, -1.0));
    let t = Modifier::Tipsy.index();
    let forward: Vec<f32> = (0..40)
        .map(|i| values_at(&mut tl, f64::from(i) * 0.1)[3][t])
        .collect();
    let replay: Vec<f32> = (0..40)
        .rev()
        .map(|i| values_at(&mut tl, f64::from(i) * 0.1)[3][t])
        .collect();
    let mut replay = replay;
    replay.reverse();
    assert_eq!(forward, replay);
}

#[test]
fn retry_drops_live_events_and_keeps_scheduled_ones() {
    let mut tl = ModTimeline::default();
    tl.add(Modifier::Stealth, ModTarget::Both, set(2.0, 1.0));
    tl.add(
        Modifier::Dark,
        ModTarget::Both,
        ModEvent {
            live: true,
            ..set(3.0, 1.0)
        },
    );
    tl.clear_live();
    let v = values_at(&mut tl, 10.0);
    assert_eq!(v[0][Modifier::Stealth.index()], 1.0);
    assert_eq!(v[0][Modifier::Dark.index()], 0.0);
    tl.clear(ModTarget::Both);
    assert!(tl.is_empty());
}

#[test]
fn lane_targets_combine_with_side_targets() {
    let mut tl = ModTimeline::default();
    tl.add(Modifier::X, ModTarget::Both, set(0.0, 100.0));
    tl.add(Modifier::X, ModTarget::Lane(4), set(0.0, -30.0));
    tl.add(Modifier::Scale, ModTarget::Player, set(0.0, 2.0));
    tl.add(Modifier::Scale, ModTarget::Lane(1), set(0.0, 0.5));
    tl.add(Modifier::Fov, ModTarget::Lane(2), set(0.0, 90.0));
    let v = values_at(&mut tl, 1.0);
    // Additive mods sum: a later side change does not erase a lane offset (StepMania movex0).
    assert_eq!(v[4][Modifier::X.index()], 70.0);
    assert_eq!(v[5][Modifier::X.index()], 100.0);
    // Mods whose neutral is 1 multiply.
    assert_eq!(v[1][Modifier::Scale.index()], 1.0);
    assert_eq!(v[0][Modifier::Scale.index()], 2.0);
    // Others add their difference from neutral.
    assert_eq!(v[2][Modifier::Fov.index()], 90.0);

    tl.add(Modifier::X, ModTarget::Both, ease(2.0, 1.0, 0.0));
    let v = values_at(&mut tl, 4.0);
    assert_eq!(v[4][Modifier::X.index()], -30.0);
    tl.clear(ModTarget::Opponent);
    let v = values_at(&mut tl, 4.0);
    assert_eq!(v[4][Modifier::X.index()], 0.0);
}

fn layout(downscroll: bool) -> LaneLayout {
    LaneLayout {
        lane: 1,
        base_x: 100.0,
        offset_y: 0.0,
        edge_y: 260.0,
        downscroll,
        spacing: 112.0,
        center_x: 150.0,
    }
}

fn mods_with(pairs: &[(Modifier, f32)]) -> LaneMods {
    let mut m = neutral_lane_mods();
    for &(k, v) in pairs {
        m[k.index()] = v;
    }
    m
}

#[test]
fn neutral_mods_match_the_plain_strumline_layout() {
    let strum = Strumline::new(true, 1.3, NoteStyle::default());
    let mods = neutral_lane_mods();
    for lane in 0..4 {
        let l = strum.mod_layout(lane);
        let rec = place(
            &l,
            &mods,
            ModClock::default(),
            0.0,
            0.0,
            PlaceKind::Receptor,
        );
        assert!((rec.pos.x - strum.lane_x(lane)).abs() < 1e-3);
        assert!((rec.pos.y - strum.lane_y(lane)).abs() < 1e-3);
        let y_off = strum.scroll_distance_px(1500.0, 1000.0);
        let note = place(&l, &mods, ModClock::default(), y_off, 0.0, PlaceKind::Note);
        assert!((note.pos.y - strum.note_y_at(lane, 1500.0, 1000.0)).abs() < 1e-2);
        assert_eq!(note.scale, Vec2::ONE);
        assert_eq!(note.alpha, 1.0);
        assert_eq!(note.angle_deg, 0.0);
    }
}

#[test]
fn reverse_moves_receptors_to_the_other_edge_and_flips_the_scroll() {
    let mods = mods_with(&[(Modifier::Reverse, 1.0)]);
    let rec = place(
        &layout(false),
        &mods,
        ModClock::default(),
        0.0,
        0.0,
        PlaceKind::Receptor,
    );
    assert_eq!(rec.pos.y, -260.0);
    let note = place(
        &layout(false),
        &mods,
        ModClock::default(),
        100.0,
        0.0,
        PlaceKind::Note,
    );
    assert_eq!(note.pos.y, -160.0, "notes now come from above");
    // On a downscroll strumline reverse brings it back up.
    let rec = place(
        &layout(true),
        &mods,
        ModClock::default(),
        0.0,
        0.0,
        PlaceKind::Receptor,
    );
    assert_eq!(rec.pos.y, 260.0);
}

#[test]
fn field_rotation_and_perspective() {
    // rotate_z 90 (clockwise) around the centre (150, 0): the receptor at (100, 260) goes to
    // (150 + 260, 0 + 50).
    let mods = mods_with(&[(Modifier::RotateZ, 90.0)]);
    let rec = place(
        &layout(false),
        &mods,
        ModClock::default(),
        0.0,
        0.0,
        PlaceKind::Receptor,
    );
    assert!(
        (rec.pos - Vec2::new(410.0, 50.0)).length() < 1e-2,
        "{:?}",
        rec.pos
    );
    assert_eq!(rec.angle_deg, 90.0);

    // Closer to the viewer: bigger and pushed away from the screen centre.
    let mods = mods_with(&[(Modifier::Z, 200.0)]);
    let rec = place(
        &layout(false),
        &mods,
        ModClock::default(),
        0.0,
        0.0,
        PlaceKind::Receptor,
    );
    assert!(rec.scale.x > 1.0 && rec.pos.y > 260.0);
    // Behind the camera: not drawn.
    let mods = mods_with(&[(Modifier::Z, 5000.0)]);
    let rec = place(
        &layout(false),
        &mods,
        ModClock::default(),
        0.0,
        0.0,
        PlaceKind::Receptor,
    );
    assert!(!rec.visible);
}

#[test]
fn visibility_modifiers_split_notes_and_receptors() {
    let mods = mods_with(&[(Modifier::Stealth, 1.0), (Modifier::Dark, 0.5)]);
    let c = ModClock::default();
    assert_eq!(
        place(&layout(false), &mods, c, 50.0, 0.0, PlaceKind::Note).alpha,
        0.0
    );
    assert_eq!(
        place(&layout(false), &mods, c, 0.0, 0.0, PlaceKind::Receptor).alpha,
        0.5
    );

    let mods = mods_with(&[(Modifier::Hidden, 1.0)]);
    assert_eq!(
        place(&layout(false), &mods, c, 400.0, 0.0, PlaceKind::Note).alpha,
        1.0
    );
    assert_eq!(
        place(&layout(false), &mods, c, 60.0, 0.0, PlaceKind::Note).alpha,
        0.0
    );
    let mods = mods_with(&[(Modifier::Sudden, 1.0)]);
    assert_eq!(
        place(&layout(false), &mods, c, 600.0, 0.0, PlaceKind::Note).alpha,
        0.0
    );
    assert_eq!(
        place(&layout(false), &mods, c, 60.0, 0.0, PlaceKind::Note).alpha,
        1.0
    );
}

#[test]
fn drunk_bends_the_path_and_orient_turns_the_arrow() {
    let mods = mods_with(&[(Modifier::Drunk, 1.0), (Modifier::Orient, 1.0)]);
    let c = ModClock {
        beat: 0.0,
        time_s: 1.0,
        beat_ms: 500.0,
    };
    let xs: Vec<f32> = [0.0, 100.0, 200.0, 300.0]
        .iter()
        .map(|&y| {
            place(&layout(false), &mods, c, y, 0.0, PlaceKind::Note)
                .pos
                .x
        })
        .collect();
    assert!(xs.windows(2).any(|w| (w[0] - w[1]).abs() > 1.0), "{xs:?}");
    let note = place(&layout(false), &mods, c, 150.0, 0.0, PlaceKind::Note);
    assert!(note.angle_deg.abs() > 0.1, "orient should tilt the arrow");
}

#[test]
fn hold_strip_follows_the_path_with_its_width() {
    let mods = neutral_lane_mods();
    let mut strip = HoldStrip::default();
    let shape = HoldShape {
        layout: layout(false),
        mods: &mods,
        clock: ModClock::default(),
        head_px: 0.0,
        tail_px: 200.0,
        cap_px: 40.0,
        width_px: 50.0,
        body_uv: [0.0, 0.0, 0.5, 1.0],
        cap_uv: [0.5, 0.0, 1.0, 1.0],
        alpha: 0.8,
    };
    build_hold_strip(&shape, &mut strip);
    assert!(!strip.is_empty());
    assert_eq!(strip.positions.len(), strip.uvs.len());
    assert_eq!(strip.indices.len() % 3, 0);
    // A straight upscroll hold: every left/right pair is 50 px apart at x = 100 ± 25.
    for pair in strip.positions.chunks(2) {
        assert!((pair[0][0] - 75.0).abs() < 1e-3 && (pair[1][0] - 125.0).abs() < 1e-3);
    }
    // From the receptor (y 260) down to the tail (y 60).
    let ys: Vec<f32> = strip.positions.iter().map(|p| p[1]).collect();
    assert_eq!(ys.first().copied(), Some(260.0));
    assert_eq!(ys.last().copied(), Some(60.0));
    assert!(strip.colors.iter().all(|c| (c[3] - 0.8).abs() < 1e-6));

    let mut empty = HoldStrip::default();
    build_hold_strip(
        &HoldShape {
            tail_px: 0.5,
            ..shape
        },
        &mut empty,
    );
    assert!(empty.is_empty());
}

#[test]
fn schedule_mod_commands_reach_the_timeline_and_retry_keeps_the_schedule() {
    let mut state = PlayState::new(PlayStateParams::default());
    let mut playlist = PlayStatePlaylist::default();
    state.conductor.current_beat_time = 6.0;
    for cmd in [
        ScriptCommand::ScheduleMod {
            modifier: Modifier::Drunk,
            target: ModTarget::Both,
            start_beat: Some(2.0),
            len_beats: 0.0,
            value: 1.0,
            ease: None,
        },
        ScriptCommand::ScheduleMod {
            modifier: Modifier::Tipsy,
            target: ModTarget::Lane(5),
            start_beat: None,
            len_beats: 0.0,
            value: 2.0,
            ease: None,
        },
    ] {
        assert!(state.apply_state_script_command(&cmd, &mut playlist));
    }
    state.modchart.update(8.0, 0.0, 500.0);
    assert!(state.modchart.is_active());
    assert_eq!(state.modchart.lane(true, 0)[Modifier::Drunk.index()], 1.0);
    // Lane 5 = opponent lane 1; live events start at the current beat.
    assert_eq!(state.modchart.lane(false, 1)[Modifier::Tipsy.index()], 2.0);
    state.modchart.update(5.0, 0.0, 500.0);
    assert_eq!(state.modchart.lane(false, 1)[Modifier::Tipsy.index()], 0.0);

    state.reset_song();
    state.modchart.update(8.0, 0.0, 500.0);
    assert_eq!(state.modchart.lane(true, 0)[Modifier::Drunk.index()], 1.0);
    assert_eq!(state.modchart.lane(false, 1)[Modifier::Tipsy.index()], 0.0);

    assert!(state.apply_state_script_command(
        &ScriptCommand::ClearMods {
            target: ModTarget::Both
        },
        &mut playlist
    ));
    state.modchart.update(8.0, 0.0, 500.0);
    assert!(!state.modchart.is_active());
}

#[test]
fn modchart_api_works_in_rhai_and_lua() {
    let rhai = r#"
fn on_create() {
    set_mod("drunk", 1);
    ease_mod("tipsy", 2.0, 4, "quadOut", "player");
    set_mod_at(16, "reverse", 1, 3);
    ease_mod_at(32.0, "rotate_x", 45, 2, "instant", "opponent");
    log("v=" + get_mod("drunk") + "," + get_mod("scale", 6));
    clear_mods("opponent");
}
"#;
    let lua = r#"
function on_create()
    set_mod("drunk", 1)
    ease_mod("tipsy", 2.0, 4, "quadOut", "player")
    set_mod_at(16, "reverse", 1, 3)
    ease_mod_at(32.0, "rotate_x", 45, 2, "instant", "opponent")
    log("v=" .. get_mod("drunk") .. "," .. get_mod("scale", 6))
    clear_mods("opponent")
end
"#;
    let mut values = [neutral_lane_mods(); LANE_SLOTS];
    values[0][Modifier::Drunk.index()] = 0.5;
    for (ext, code) in [("rhai", rhai), ("lua", lua)] {
        let snapshot = ScriptStateSnapshot {
            mod_values: Some(std::sync::Arc::new(values)),
            ..Default::default()
        };
        let cmds = super::scripting_runtime_apis::run_create(ext, code, snapshot);
        let scheduled: Vec<_> = cmds
            .iter()
            .filter_map(|c| match c {
                ScriptCommand::ScheduleMod {
                    modifier,
                    target,
                    start_beat,
                    len_beats,
                    value,
                    ease,
                } => Some((*modifier, *target, *start_beat, *len_beats, *value, *ease)),
                _ => None,
            })
            .collect();
        assert_eq!(
            scheduled,
            vec![
                (Modifier::Drunk, ModTarget::Both, None, 0.0, 1.0, None),
                (
                    Modifier::Tipsy,
                    ModTarget::Player,
                    None,
                    4.0,
                    2.0,
                    Some(EaseKind::QuadOut)
                ),
                (
                    Modifier::Reverse,
                    ModTarget::Lane(3),
                    Some(16.0),
                    0.0,
                    1.0,
                    None
                ),
                (
                    Modifier::RotateX,
                    ModTarget::Opponent,
                    Some(32.0),
                    2.0,
                    45.0,
                    None
                ),
            ],
            "{ext}"
        );
        assert!(
            cmds.iter().any(|c| matches!(
                c,
                ScriptCommand::ClearMods {
                    target: ModTarget::Opponent
                }
            )),
            "{ext}"
        );
        let logs: Vec<_> = cmds
            .iter()
            .filter_map(|c| match c {
                ScriptCommand::Log { message, .. } => Some(message.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(logs.len(), 1, "{ext}");
        assert!(logs[0].starts_with("v=0.5,1"), "{ext}: {}", logs[0]);
    }
}

#[test]
fn modchart_api_rejects_unknown_names_and_targets() {
    for code in [
        r#"fn on_create() { set_mod("drnk", 1); }"#,
        r#"fn on_create() { set_mod("drunk", 1, "left"); }"#,
        r#"fn on_create() { set_mod("drunk", 1, 9); }"#,
        r#"fn on_create() { ease_mod_at(1.0, "drunk", 1, 2, "quadOut", "everyone"); }"#,
    ] {
        let dir = std::env::temp_dir().join(format!("heaven-modchart-err-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mods = ModRegistry::discover(dir.clone(), dir.join("mods-missing"));
        let mut host = crate::scripting::ScriptHost::with_registry(mods.clone());
        host.load_source(
            "rhai",
            crate::scripting::ScriptSource::inline("m.rhai", "demo", code),
        )
        .unwrap();
        let mut store = crate::mods::ModStore::with_root(&dir);
        let mut ctx = host.make_context(ScriptStateSnapshot::default(), &mods, &mut store);
        let mut ev =
            crate::scripting::events::ScriptEvent::new(crate::scripting::events::HookKind::Create);
        host.dispatch(
            &crate::scripting::events::HookKind::Create,
            &mut ev,
            &mut ctx,
        );
        assert!(!host.runtime_errors.is_empty(), "{code} should fail");
        let _ = host.finalize_context(ctx, &mut store);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[test]
fn documented_rhai_modchart_example_runs() {
    let code = r#"
fn on_create() {
    ease_mod_at(16, "drunk", 1.0, 4, "quadOut");
    ease_mod_at(32, "reverse", 1.0, 2, "quartInOut", "player");
    ease_mod_at(48, "rotate_x", 40, 4, "sineInOut");
    for b in 64..96 {
        set_mod_at(b, "tipsy", if b % 2 == 0 { 1.5 } else { -1.5 });
        ease_mod_at(b, "tipsy", 0.0, 1, "quartOut");
    }
    ease_mod_at(96, "stealth", 0.8, 2, "linear", "opponent");
}
"#;
    let cmds =
        super::scripting_runtime_apis::run_create("rhai", code, ScriptStateSnapshot::default());
    let scheduled = cmds
        .iter()
        .filter(|c| matches!(c, ScriptCommand::ScheduleMod { .. }))
        .count();
    assert_eq!(scheduled, 3 + 32 * 2 + 1);
}

#[test]
fn stealth_turns_notes_white_before_they_vanish() {
    let c = ModClock::default();
    let at = |stealth: f32| {
        let mods = mods_with(&[(Modifier::Stealth, stealth)]);
        place(&layout(false), &mods, c, 50.0, 0.0, PlaceKind::Note)
    };
    // Half faded: fully opaque and fully white (StepMania's glow).
    let half = at(0.5);
    assert_eq!(half.alpha, 1.0);
    assert_eq!(half.glow, 1.0);
    // No stealth: no glow; full stealth: gone.
    assert_eq!(at(0.0).glow, 0.0);
    assert_eq!(at(1.0).alpha, 0.0);
    // Three quarters: half transparent and still glowing.
    let late = at(0.75);
    assert!(
        (late.alpha - 0.5).abs() < 1e-5 && late.glow > 0.5,
        "{late:?}"
    );
    // Receptors only fade with `dark`, without glow.
    let mods = mods_with(&[(Modifier::Dark, 0.5), (Modifier::Stealth, 0.5)]);
    let rec = place(&layout(false), &mods, c, 0.0, 0.0, PlaceKind::Receptor);
    assert_eq!((rec.alpha, rec.glow), (0.5, 0.0));
}

#[test]
fn field_rotation_turns_around_the_moved_strumline_and_keeps_sprites_flat() {
    let mut strum = Strumline::new(true, 1.0, NoteStyle::default());
    // Move the whole strumline 300 px left, as `lane_pos` does.
    for rec in &mut strum.receptors {
        rec.mod_offset = [-300.0, 0.0];
    }
    let mods = mods_with(&[(Modifier::RotateY, 180.0)]);
    let c = ModClock::default();
    let l0 = strum.mod_layout(0);
    let l3 = strum.mod_layout(3);
    let p0 = place(&l0, &mods, c, 0.0, 0.0, PlaceKind::Receptor);
    let p3 = place(&l3, &mods, c, 0.0, 0.0, PlaceKind::Receptor);
    // Half a turn swaps the outer lanes in place instead of orbiting the old position.
    assert!((p0.pos.x - l3.base_x).abs() < 1e-2, "{p0:?} {}", l3.base_x);
    assert!((p3.pos.x - l0.base_x).abs() < 1e-2, "{p3:?} {}", l0.base_x);
    // Flat cards: no squash or mirror from the rotation.
    assert!((p0.scale.x - 1.0).abs() < 1e-4 && (p0.scale.y - 1.0).abs() < 1e-4);
    let quarter = mods_with(&[(Modifier::RotateY, 90.0)]);
    let q = place(&l0, &quarter, c, 0.0, 0.0, PlaceKind::Receptor);
    assert!(q.scale.x > 0.5, "{q:?}");
}
