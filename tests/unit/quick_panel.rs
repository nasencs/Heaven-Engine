use crate::ui::quick_panel::{
    HEAVEN_COMPOSER_URL, MOVE_DURATION_S, OPEN_HOLD_S, QUICK_PANEL_ITEMS, QuickPanelAction,
    QuickPanelState, TAB_FADE_DELAY_S, TAB_FADE_DURATION_S, TAB_MIN_ALPHA, desc_bar_pose,
};

#[test]
fn quick_panel_contains_heaven_composer_entry_and_github_url() {
    assert_eq!(
        HEAVEN_COMPOSER_URL,
        "https://github.com/andereii/heaven-composer"
    );
    assert!(
        QUICK_PANEL_ITEMS
            .iter()
            .any(|item| item.action == QuickPanelAction::HeavenComposer)
    );
}

#[test]
fn quick_panel_slide_navigation_and_pull_tab_fade_work() {
    let mut qp = QuickPanelState::default();
    assert!(!qp.is_open());
    assert_eq!(qp.eased_slide(), 0.0);

    // Pull-tab fades smoothly after inactivity delay while closed
    qp.advance_timers(TAB_FADE_DELAY_S + TAB_FADE_DURATION_S);
    assert!((qp.tab_alpha - TAB_MIN_ALPHA).abs() < 1e-4);

    // Opening resets pull-tab alpha and slides to 1.0 over MOVE_DURATION_S
    qp.toggle();
    assert!(qp.is_open());
    assert!((qp.tab_alpha - 1.0).abs() < 1e-4);
    qp.advance_timers(MOVE_DURATION_S);
    assert!((qp.eased_slide() - 1.0).abs() < 1e-4);

    // Selection wraps cleanly in both directions
    qp.step_selection(-1);
    assert_eq!(qp.selected_idx, QUICK_PANEL_ITEMS.len() - 1);
    qp.step_selection(1);
    assert_eq!(qp.selected_idx, 0);
}

#[test]
fn quick_panel_opens_on_a_hold_and_closes_on_a_tap() {
    let mut qp = QuickPanelState::default();
    // A tap does nothing.
    assert!(!qp.update_open_key(true, true, true, 0.1));
    assert!(!qp.update_open_key(false, false, true, 0.1));
    assert!(!qp.update_open_key(true, true, true, 0.1));
    assert!(!qp.update_open_key(false, true, true, OPEN_HOLD_S * 0.9));
    assert!(!qp.is_open());
    assert!(qp.update_open_key(false, true, true, OPEN_HOLD_S * 0.2));
    assert!(qp.is_open());
    // Still held: it stays open; the next press closes it and does not count as a new hold.
    assert!(!qp.update_open_key(false, true, true, 5.0));
    assert!(qp.is_open());
    assert!(qp.update_open_key(true, true, true, 0.1));
    assert!(!qp.is_open());
    assert!(!qp.update_open_key(false, true, true, 5.0));
    // A busy menu cancels the hold.
    assert!(!qp.update_open_key(true, true, true, 0.1));
    assert!(!qp.update_open_key(false, true, false, 0.1));
    assert!(!qp.update_open_key(false, true, true, 5.0));
    assert!(!qp.is_open());
}

#[test]
fn holding_the_open_key_fills_the_pull_tab_and_releasing_it_plays_the_curve_back() {
    let mut qp = QuickPanelState::default();
    qp.advance_timers(TAB_FADE_DELAY_S + TAB_FADE_DURATION_S);
    let frame = |qp: &mut QuickPanelState, just_pressed, held, dt| {
        qp.update_open_key(just_pressed, held, true, dt);
        qp.advance_timers(dt);
        qp.tab_alpha
    };
    // Exponential in: each quarter of the hold adds more than the one before.
    frame(&mut qp, true, true, 0.0);
    let quarter = OPEN_HOLD_S / 4.0;
    let mut rising = vec![qp.tab_alpha];
    for _ in 0..3 {
        rising.push(frame(&mut qp, false, true, quarter));
    }
    assert!(!qp.is_open());
    assert!((rising[0] - TAB_MIN_ALPHA).abs() < 1e-4);
    assert!(rising[1] - rising[0] < rising[2] - rising[1]);
    assert!(rising[2] - rising[1] < rising[3] - rising[2]);
    // Released, it goes back at once over the same values.
    for expected in [rising[2], rising[1], rising[0]] {
        let alpha = frame(&mut qp, false, false, TAB_FADE_DURATION_S / 4.0);
        assert!((alpha - expected).abs() < 1e-3, "{alpha} != {expected}");
    }
}

#[test]
fn description_bar_leaves_the_screen_when_the_panel_closes() {
    // A wrapped description: taller than the bar's usual 96 px.
    let (bottom, shown) = desc_bar_pose(0.0, 140.0);
    assert!(!shown);
    assert!(bottom <= -140.0);
    assert_eq!(desc_bar_pose(1.0, 140.0), (0.0, true));
    // Before the first layout the height is unknown.
    assert_eq!(desc_bar_pose(0.0, 0.0), (-96.0, false));
}

#[test]
fn releasing_the_open_key_early_is_a_tap() {
    let mut qp = QuickPanelState::default();
    qp.update_open_key(true, true, true, 0.1);
    assert!(!qp.tapped);
    qp.update_open_key(false, false, true, 0.1);
    assert!(qp.tapped);
    qp.update_open_key(false, false, true, 0.1);
    assert!(!qp.tapped, "a tap lasts one frame");
    // On a slow frame both arrive at once.
    qp.update_open_key(true, false, true, 0.1);
    assert!(qp.tapped);
    qp.update_open_key(true, false, false, 0.1);
    assert!(!qp.tapped, "not while the menu is busy");
    // Holding opens the panel; releasing the key afterwards is not a tap, nor is closing it.
    qp.update_open_key(true, true, true, 0.1);
    qp.update_open_key(false, true, true, OPEN_HOLD_S);
    assert!(qp.is_open());
    qp.update_open_key(false, false, true, 0.1);
    assert!(!qp.tapped);
    qp.update_open_key(true, true, true, 0.1);
    qp.update_open_key(false, false, true, 0.1);
    assert!(!qp.tapped && !qp.is_open());
}
