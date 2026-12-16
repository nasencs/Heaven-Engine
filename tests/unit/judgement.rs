use crate::play::hud::judgement::{
    ClearRank, LazerJudgement, LazerScoreState, Tallies, judge_lazer_note, judge_lazer_tail,
};

#[test]
fn lazer_hit_windows_match_od8_and_tail_leniency() {
    assert_eq!(judge_lazer_note(16.5), LazerJudgement::Perfect);
    assert_eq!(judge_lazer_note(16.6), LazerJudgement::Great);
    assert_eq!(judge_lazer_note(40.0), LazerJudgement::Great);
    assert_eq!(judge_lazer_note(73.0), LazerJudgement::Good);
    assert_eq!(judge_lazer_note(103.0), LazerJudgement::Ok);
    assert_eq!(judge_lazer_note(127.0), LazerJudgement::Meh);
    assert_eq!(judge_lazer_note(127.1), LazerJudgement::Miss);

    // Tail release uses 1.5x leniency: 16.5*1.5 = 24.75ms, 127.0*1.5 = 190.5ms.
    assert_eq!(judge_lazer_tail(24.5), LazerJudgement::Perfect);
    assert_eq!(judge_lazer_tail(-190.5), LazerJudgement::Meh);
    assert_eq!(judge_lazer_tail(190.6), LazerJudgement::Miss);
}

#[test]
fn lazer_score_caps_at_one_million_and_penalizes_greats_and_body_breaks() {
    let mut s = LazerScoreState::default();
    s.reset(10);
    for c in 1..=10 {
        s.record_judgement(LazerJudgement::Perfect, c);
    }
    assert_eq!(s.total_score(), 1_000_000.0);
    assert!((s.accuracy_percent() - 100.0).abs() < 1e-9);

    // All Great (300) FC gives < 100% accuracy and < 1,000,000 score.
    let mut g = LazerScoreState::default();
    g.reset(10);
    for c in 1..=10 {
        g.record_judgement(LazerJudgement::Great, c);
    }
    assert!(g.accuracy_percent() < 99.0);
    assert!(g.total_score() < 950_000.0);

    // Body ComboBreak preserves 100% accuracy if all hits were Perfect,
    // while reducing combo score below 1,000,000.
    let mut b = LazerScoreState::default();
    b.reset(10);
    for c in 1..=5 {
        b.record_judgement(LazerJudgement::Perfect, c);
    }
    b.record_body_break();
    for c in 1..=5 {
        b.record_judgement(LazerJudgement::Perfect, c);
    }
    assert_eq!(b.body_breaks, 1);
    assert!((b.accuracy_percent() - 100.0).abs() < 1e-9);
    assert!(b.total_score() > 850_000.0 && b.total_score() < 1_000_000.0);
}

#[test]
fn clear_rank_follows_vslice_thresholds() {
    assert_eq!(Tallies::default().clear_rank(), ClearRank::Marvelous);

    let all_sick = Tallies {
        sick: 40,
        ..Default::default()
    };
    assert_eq!(all_sick.clear_rank(), ClearRank::Marvelous);

    let with_goods = Tallies {
        sick: 10,
        good: 2,
        ..Default::default()
    };
    assert_eq!(with_goods.clear_rank(), ClearRank::Perfect);

    let excellent = Tallies {
        sick: 95,
        missed: 5,
        ..Default::default()
    };
    assert_eq!(excellent.clear_rank(), ClearRank::Excellent);

    let great = Tallies {
        sick: 90,
        missed: 10,
        ..Default::default()
    };
    assert_eq!(great.clear_rank(), ClearRank::Great);

    let good = Tallies {
        sick: 80,
        missed: 20,
        ..Default::default()
    };
    assert_eq!(good.clear_rank(), ClearRank::Good);

    let loss = Tallies {
        sick: 50,
        missed: 50,
        ..Default::default()
    };
    assert_eq!(loss.clear_rank(), ClearRank::Loss);
    assert_eq!(ClearRank::Marvelous.label(), "Marvelous!");
    assert_eq!(ClearRank::Loss.label(), "Loss");
}

#[test]
fn custom_judgement_tiers_pick_the_tightest_window() {
    use crate::play::hud::judgement::{Judgement, JudgementTier, judge_custom, normalize_tiers};
    let tier = |name: &str, window_ms: f64, base: Judgement| JudgementTier {
        name: name.to_string(),
        window_ms,
        base,
        health: None,
        score: None,
        combo_break: None,
        splash: None,
    };
    let tiers = normalize_tiers(vec![
        tier("good", 90.0, Judgement::Good),
        tier("marvelous", 22.5, Judgement::Sick),
        tier("sick", 45.0, Judgement::Sick),
        tier("sick", 10.0, Judgement::Bad),
    ]);
    let names: Vec<_> = tiers.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["marvelous", "sick", "good"]);
    let pick = |ms| judge_custom(&tiers, ms).map(|t| t.name.as_str());
    assert_eq!(pick(-20.0), Some("marvelous"));
    assert_eq!(pick(22.5), Some("marvelous"));
    assert_eq!(pick(30.0), Some("sick"));
    assert_eq!(pick(-89.0), Some("good"));
    assert_eq!(pick(91.0), None);
    // Unset fields fall back to the base tier.
    assert!(tiers[0].spawns_splash());
    assert!(!tiers[2].spawns_splash());
    assert_eq!(tiers[2].health_change(), Judgement::Good.health_change());
}

#[test]
fn clear_ranks_parse_by_label() {
    for rank in ClearRank::ALL {
        assert_eq!(ClearRank::parse(rank.label()), Some(rank));
        assert_eq!(ClearRank::ALL[rank.index()], rank);
    }
    assert_eq!(ClearRank::parse(" Perfect "), Some(ClearRank::Perfect));
    assert_eq!(ClearRank::parse("sdcb"), None);
}

#[test]
fn pulse_popups_ease_back_and_use_screen_coordinates() {
    use crate::play::hud::popups::{centered_digit_offsets, pulse_scale_at, screen_to_hud};
    use crate::utils::easing::EaseKind;
    assert!((pulse_scale_at(0.0, 0.2, 1.3, EaseKind::QuadOut) - 1.3).abs() < 1e-6);
    let mid = pulse_scale_at(0.1, 0.2, 1.3, EaseKind::QuadOut);
    assert!(mid > 1.0 && mid < 1.3);
    assert_eq!(pulse_scale_at(0.2, 0.2, 1.3, EaseKind::QuadOut), 1.0);
    assert_eq!(pulse_scale_at(0.0, 0.0, 1.3, EaseKind::QuadOut), 1.0);
    assert_eq!(screen_to_hud([640.0, 360.0]), [0.0, 0.0]);
    assert_eq!(screen_to_hud([0.0, 0.0]), [-640.0, 360.0]);
    assert_eq!(centered_digit_offsets(3, 40.0), [40.0, 0.0, -40.0]);
    assert_eq!(centered_digit_offsets(0, 40.0), Vec::<f32>::new());
}

#[test]
fn strum_bop_peaks_on_the_beat_and_settles() {
    use crate::play::notes::strum::strumline::StrumBop;
    use crate::utils::easing::EaseKind;
    let off = StrumBop::default();
    assert_eq!(off.factor(4.0), 1.0);
    let bop = StrumBop {
        amount: 0.1,
        every_beats: 2.0,
        duration_beats: 0.5,
        ease: EaseKind::QuadOut,
    };
    assert!((bop.factor(4.0) - 1.1).abs() < 1e-6);
    assert!((bop.factor(6.0) - 1.1).abs() < 1e-6);
    let easing = bop.factor(4.25);
    assert!(easing > 1.0 && easing < 1.1);
    assert_eq!(bop.factor(4.5), 1.0);
    assert_eq!(bop.factor(5.0), 1.0);
    assert_eq!(bop.factor(-1.0), 1.0);
}

fn osu_like_rules() -> (
    Vec<crate::play::hud::grading::ClearRule>,
    Vec<crate::play::hud::grading::GradeRule>,
) {
    use crate::play::hud::grading::{ClearRule, GradeRule};
    let clear = |name: &str, only: &[&str], max_breaks: Option<u32>| ClearRule {
        name: name.to_string(),
        only: only.iter().map(|s| s.to_string()).collect(),
        max_breaks,
    };
    let grade = |name: &str, min_accuracy: Option<f64>, clear: Option<&str>| GradeRule {
        name: name.to_string(),
        min_accuracy,
        clear: clear.map(str::to_string),
    };
    (
        vec![
            clear("MFC", &["marvelous"], None),
            clear("FC", &[], Some(0)),
            clear("SDCB", &[], Some(9)),
            clear("Clear", &[], None),
        ],
        vec![
            grade("SS", None, Some("MFC")),
            grade("S", Some(95.0), None),
            grade("A", Some(90.0), None),
            grade("D", None, None),
        ],
    )
}

#[test]
fn clear_types_and_grades_follow_the_first_matching_rule() {
    use crate::play::hud::grading::{GradeInput, clear_type, grade};
    use std::collections::BTreeMap;

    let (clears, grades) = osu_like_rules();
    let names: Vec<String> = ["marvelous", "sick", "good", "miss"]
        .into_iter()
        .map(str::to_string)
        .collect();
    let eval = |counts: &[(&str, u32)], breaks: u32, accuracy: f64| {
        let counts: BTreeMap<String, u32> =
            counts.iter().map(|(k, v)| (k.to_string(), *v)).collect();
        let input = GradeInput {
            counts: &counts,
            judgements: &names,
            combo_breaks: breaks,
            accuracy,
        };
        let c = clear_type(&clears, "N/A", input).to_string();
        let g = grade(&grades, "?", &c, input).to_string();
        (g, c)
    };
    let pair = |g: &str, c: &str| (g.to_string(), c.to_string());
    assert_eq!(eval(&[], 0, 100.0), pair("?", "N/A"));
    assert_eq!(eval(&[("marvelous", 20)], 0, 100.0), pair("SS", "MFC"));
    // All sicks is 100% accuracy but not a full-marvelous combo.
    assert_eq!(
        eval(&[("marvelous", 5), ("sick", 3)], 0, 100.0),
        pair("S", "FC")
    );
    assert_eq!(
        eval(&[("marvelous", 5), ("miss", 2)], 2, 92.0),
        pair("A", "SDCB")
    );
    assert_eq!(
        eval(&[("good", 40), ("miss", 12)], 12, 60.0),
        pair("D", "Clear")
    );
}

#[test]
fn masked_health_fill_splits_the_shape_at_the_health_point() {
    use crate::play::hud::healthbar::masked_fill_span;
    assert_eq!(masked_fill_span(500.0, 0.5, false), (0.0, 250.0));
    assert_eq!(masked_fill_span(500.0, 0.5, true), (250.0, 250.0));
    assert_eq!(masked_fill_span(500.0, 1.0, true), (0.0, 500.0));
    assert_eq!(masked_fill_span(500.0, 1.0, false), (0.0, 0.0));
    assert_eq!(masked_fill_span(500.0, 2.0, false), (0.0, 0.0));
}

#[test]
fn noteskin_ui_reads_the_health_fill_shape() {
    use crate::play::notes::skin::skin_schema::UiSectionRaw;
    let ui: UiSectionRaw = serde_json::from_str(
        r#"{"bars": {"health": {"path": "bar/border.png"}, "healthFill": {"path": "bar/fill.png"}}}"#,
    )
    .unwrap();
    let bars = ui.bars.unwrap();
    assert_eq!(bars.health.unwrap().path.as_deref(), Some("bar/border.png"));
    assert_eq!(
        bars.health_fill.unwrap().path.as_deref(),
        Some("bar/fill.png")
    );
}
