//! `utils::pipeline_report`: env switch and first-use pipeline wait tracking.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use crate::utils::pipeline_report::{PipelineReportState, report_env_enabled};

#[test]
fn env_switch_accepts_only_on_values() {
    for on in ["1", "true", "ON", " yes "] {
        assert!(report_env_enabled(Some(on)), "{on:?} should enable");
    }
    for off in ["0", "false", "", "maybe"] {
        assert!(!report_env_enabled(Some(off)), "{off:?} should not enable");
    }
    assert!(!report_env_enabled(None));
}

#[test]
fn pipeline_is_reported_once_it_leaves_the_waiting_set() {
    let mut state = PipelineReportState::default();
    let t0 = Instant::now();
    let waiting: HashSet<usize> = [3].into_iter().collect();

    assert!(state.advance(t0, &waiting).is_empty());
    assert!(
        state
            .advance(t0 + Duration::from_millis(16), &waiting)
            .is_empty()
    );
    assert!(
        state
            .advance(t0 + Duration::from_millis(66), &waiting)
            .is_empty()
    );
    assert_eq!(state.pending_count(), 1);

    let done = state.advance(t0 + Duration::from_millis(82), &HashSet::new());
    assert_eq!(done.len(), 1);
    let (id, pending) = done[0];
    assert_eq!(id, 3);
    assert_eq!(pending.frames, 3);
    assert_eq!(pending.since, t0);
    assert_eq!(pending.longest_frame, Duration::from_millis(50));
    assert_eq!(state.pending_count(), 0);
}

#[test]
fn pipelines_finishing_together_are_reported_in_id_order() {
    let mut state = PipelineReportState::default();
    let t0 = Instant::now();
    let waiting: HashSet<usize> = [9, 2, 5].into_iter().collect();
    state.advance(t0, &waiting);
    let still: HashSet<usize> = [5].into_iter().collect();
    let done = state.advance(t0 + Duration::from_millis(16), &still);
    let ids: Vec<usize> = done.iter().map(|(id, _)| *id).collect();
    assert_eq!(ids, vec![2, 9]);
    assert_eq!(state.pending_count(), 1);
}
