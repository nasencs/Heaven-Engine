use crate::ui::quick_panel::{
    HEAVEN_COMPOSER_URL, MOVE_DURATION_S, QUICK_PANEL_ITEMS, QuickPanelAction, QuickPanelState,
    TAB_FADE_DELAY_S, TAB_FADE_DURATION_S, TAB_MIN_ALPHA,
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
