use crate::play::types::PlayStateParams;
use crate::utils::easing::EaseKind;

use crate::play::scene::PlayState;

#[test]
fn hud_visible_fades_out_during_play_but_snaps_on_initial_cutscene() {
    let mut state = PlayState::new(PlayStateParams::default());
    assert!((state.hud_alpha - 1.0).abs() < 1e-5);

    // Simulated `onCountdownStart` cutscene setup hides immediately via explicit cutscene state.
    state.is_in_cutscene = true;
    state.countdown_paused = true;
    state.set_hud_visible(false, false);
    assert!(!state.hud_visible);
    assert!((state.hud_alpha - 0.0).abs() < 1e-5);
    assert!(state.hud_alpha_tween.is_none());

    // Revealing after cutscene fades in smoothly, then hiding during gameplay fades out smoothly.
    state.is_in_cutscene = false;
    state.countdown_paused = false;
    state.set_hud_visible(true, false);
    assert!(state.hud_visible);
    assert!(state.hud_alpha_tween.is_some());
    state.advance_tweens(1.0);
    assert!((state.hud_alpha - 1.0).abs() < 1e-5);

    state.start_song();
    state.set_hud_visible(false, false);
    assert!(!state.hud_visible);
    assert!(state.hud_alpha_tween.is_some());
    state.advance_tweens(0.25);
    assert!(state.hud_alpha > 0.01 && state.hud_alpha < 0.99);
    state.advance_tweens(0.3);
    assert!((state.hud_alpha - 0.0).abs() < 1e-5);
    assert!(state.hud_alpha_tween.is_none());
}

#[test]
fn hud_visible_does_not_snap_during_normal_countdown_without_cutscene() {
    let mut state = PlayState::new(PlayStateParams::default());
    assert!(state.starting_song && state.is_in_countdown && state.countdown_ticks_remaining == 4);
    state.set_hud_visible(false, false);
    assert!(!state.hud_visible);
    assert!(state.hud_alpha_tween.is_some());
    assert!((state.hud_alpha - 1.0).abs() < 1e-5);
}

#[test]
fn fade_hud_supports_partial_alpha_and_instant_snap() {
    let mut state = PlayState::new(PlayStateParams::default());
    state.fade_hud(0.4, 1.0, Some(EaseKind::Linear));
    assert!(state.hud_visible);
    assert!(state.hud_alpha_tween.is_some());
    state.advance_tweens(0.5);
    assert!((state.hud_alpha - 0.7).abs() < 1e-4);
    state.advance_tweens(0.5);
    assert!((state.hud_alpha - 0.4).abs() < 1e-5);
    assert!(state.hud_alpha_tween.is_none());

    state.fade_hud(0.0, 0.5, None);
    assert!(!state.hud_visible);
    assert!((state.hud_alpha - 0.0).abs() < 1e-5);
    assert!(state.hud_alpha_tween.is_none());

    state.fade_hud(1.0, 0.0, Some(EaseKind::QuadOut));
    assert!(state.hud_visible);
    assert!((state.hud_alpha - 1.0).abs() < 1e-5);
    assert!(state.hud_alpha_tween.is_none());
}

#[test]
fn camera_shake_scales_flixel_intensity_by_viewport_dimensions() {
    use crate::utils::constants::{SCREEN_HEIGHT, SCREEN_WIDTH};

    let mut state = PlayState::new(PlayStateParams::default());
    state.camera.shake_intensity = 0.01;
    state.camera.shake_timer_s = 1.0;
    state.camera.hud_shake_intensity = 0.01;
    state.camera.hud_shake_timer_s = 1.0;

    let mut max_game_x = 0.0_f32;
    let mut max_game_y = 0.0_f32;
    let mut max_hud_x = 0.0_f32;
    let mut max_hud_y = 0.0_f32;
    for _ in 0..20 {
        state.advance_tweens(1.0 / 60.0);
        max_game_x = max_game_x.max(state.camera.shake_offset[0].abs());
        max_game_y = max_game_y.max(state.camera.shake_offset[1].abs());
        max_hud_x = max_hud_x.max(state.camera.hud_shake_offset[0].abs());
        max_hud_y = max_hud_y.max(state.camera.hud_shake_offset[1].abs());
    }

    assert!(max_game_x > 1.0 && max_game_x <= 0.01 * SCREEN_WIDTH + 1e-3);
    assert!(max_game_y > 1.0 && max_game_y <= 0.01 * SCREEN_HEIGHT + 1e-3);
    assert!(max_hud_x > 1.0 && max_hud_x <= 0.01 * SCREEN_WIDTH + 1e-3);
    assert!(max_hud_y > 1.0 && max_hud_y <= 0.01 * SCREEN_HEIGHT + 1e-3);

    // Expiring the timer zeroes both offsets cleanly.
    state.advance_tweens(1.0);
    assert_eq!(state.camera.shake_offset, [0.0, 0.0]);
    assert_eq!(state.camera.hud_shake_offset, [0.0, 0.0]);
}

#[test]
fn enter_loading_phase_clears_stale_countdown_hooks_so_start_fires_once() {
    let mut state = PlayState::new(PlayStateParams::default());
    assert_eq!(
        state
            .pending_hooks
            .iter()
            .filter(|(k, _)| *k == crate::scripting::HookKind::CountdownStart)
            .count(),
        1
    );

    state.enter_loading_phase();
    assert_eq!(
        state
            .pending_hooks
            .iter()
            .filter(|(k, _)| matches!(
                k,
                crate::scripting::HookKind::CountdownStart
                    | crate::scripting::HookKind::CountdownStep
            ))
            .count(),
        0
    );

    state.start_countdown();
    assert_eq!(
        state
            .pending_hooks
            .iter()
            .filter(|(k, _)| *k == crate::scripting::HookKind::CountdownStart)
            .count(),
        1
    );
}

#[test]
fn start_countdown_retriggers_strumline_fade_in_after_cutscene() {
    let mut state = PlayState::new(PlayStateParams::default());
    // Simulate a 4s cutscene elapsing while HUD was hidden, finishing initial fade-in tweens.
    state.countdown_paused = true;
    for _ in 0..8 {
        state.player_strumline.update_notes(0.5, 0.0, 0.0);
        state.opponent_strumline.update_notes(0.5, 0.0, 0.0);
    }
    assert!((state.player_strumline.receptors[0].alpha - 1.0).abs() < 1e-5);

    state.start_countdown();
    for lane in 0..state.player_strumline.receptors.len() {
        assert!((state.player_strumline.receptors[lane].alpha - 0.0).abs() < 1e-5);
        assert!((state.player_strumline.receptors[lane].y_offset - (-10.0)).abs() < 1e-5);
        assert!((state.opponent_strumline.receptors[lane].alpha - 0.0).abs() < 1e-5);
    }
}

#[test]
fn song_subtitles_sync_to_conductor_position() {
    let mut state = PlayState::new(PlayStateParams::default());
    state.load_song_subtitles(vec![crate::play::hud::subtitles::SubtitleCue {
        start_ms: 18_000.0,
        end_ms: 19_200.0,
        text: "That's how you do it!".to_string(),
        segments: Vec::new(),
        sub_lines: Vec::new(),
    }]);
    state.conductor.update(18_500.0);
    state.update_subtitles(0.016);
    assert_eq!(state.subtitle_text, "That's how you do it!");
    assert_eq!(state.subtitle_active_index, Some(0));

    state.conductor.update(19_500.0);
    state.update_subtitles(0.016);
    assert!(state.subtitle_text.is_empty());
    assert_eq!(state.subtitle_active_index, None);
}

#[test]
fn idle_text_shows_between_bars_after_gap_threshold() {
    let mut state = PlayState::new(PlayStateParams::default());
    state.subtitle_config.idle_text = "...".to_string();
    state.subtitle_config.gap_threshold_ms = 500.0;
    state.load_song_subtitles(vec![
        crate::play::hud::subtitles::SubtitleCue {
            start_ms: 1_000.0,
            end_ms: 2_000.0,
            text: "Bar one".to_string(),
            segments: Vec::new(),
            sub_lines: Vec::new(),
        },
        crate::play::hud::subtitles::SubtitleCue {
            start_ms: 5_000.0,
            end_ms: 6_000.0,
            text: "Bar two".to_string(),
            segments: Vec::new(),
            sub_lines: Vec::new(),
        },
    ]);

    state.conductor.update(1_500.0);
    state.update_subtitles(0.016);
    assert_eq!(state.subtitle_text, "Bar one");

    // 200ms after bar one ended (< 500ms threshold): nothing shown
    state.conductor.update(2_200.0);
    state.update_subtitles(0.016);
    assert!(state.subtitle_text.is_empty());

    // 600ms after bar one ended (>= 500ms threshold): idle placeholder shown
    state.conductor.update(2_600.0);
    state.update_subtitles(0.016);
    assert_eq!(state.subtitle_text, "...");
    assert_eq!(state.subtitle_prev_index, Some(0));
    assert_eq!(state.subtitle_next_index, Some(1));
}

#[test]
fn gap_recovery_micro_gap_bridge_and_jitter_guard_prevent_flicker() {
    let mut state = PlayState::new(PlayStateParams::default());
    state.subtitle_config.idle_text = "...".to_string();
    state.subtitle_config.gap_threshold_ms = 650.0;
    state.load_song_subtitles(vec![
        crate::play::hud::subtitles::SubtitleCue {
            start_ms: 1_000.0,
            end_ms: 2_000.0,
            text: "Bar zero".to_string(),
            segments: Vec::new(),
            sub_lines: Vec::new(),
        },
        // 300ms breath gap (< 650ms threshold) -> stays unified so prev & next scroll together
        crate::play::hud::subtitles::SubtitleCue {
            start_ms: 2_300.0,
            end_ms: 3_000.0,
            text: "Bar one".to_string(),
            segments: Vec::new(),
            sub_lines: Vec::new(),
        },
        // 2000ms real gap (>= 650ms) -> clears cleanly into None, then enters smoothly
        crate::play::hud::subtitles::SubtitleCue {
            start_ms: 5_000.0,
            end_ms: 6_000.0,
            text: "Bar two".to_string(),
            segments: Vec::new(),
            sub_lines: Vec::new(),
        },
    ]);

    state.conductor.update(1_500.0);
    state.update_subtitles(0.016);
    assert_eq!(state.subtitle_active_index, Some(0));

    // 300ms breath gap at 2150ms: holds Bar zero smoothly so both lines scroll together at 2300ms
    state.conductor.update(2_150.0);
    state.update_subtitles(0.016);
    assert_eq!(state.subtitle_active_index, Some(0));
    assert_eq!(state.subtitle_text, "Bar zero");

    // Advance directly to Bar one -> single synchronized scroll
    state.conductor.update(2_310.0);
    state.update_subtitles(0.016);
    assert_eq!(state.subtitle_active_index, Some(1));
    assert!(state.subtitle_prev_was_active);
    assert!(state.subtitle_active_was_next);

    // Small backward jitter (15ms) across 2300ms boundary must NOT flip back to Bar zero
    state.conductor.update(2_295.0);
    state.update_subtitles(0.016);
    assert_eq!(state.subtitle_active_index, Some(1));

    // Real silence gap at 3700ms: enters None, prev becomes Bar one sliding up
    state.conductor.update(3_700.0);
    state.update_subtitles(0.016);
    assert_eq!(state.subtitle_active_index, None);
    assert_eq!(state.subtitle_prev_index, Some(1));
    assert!(state.subtitle_prev_was_active);
    assert_eq!(state.subtitle_text, "...");

    // Leaving gap into Bar two: prev (Bar one) is already resting above, must NOT flash active or duplicate into exiting
    state.conductor.update(5_010.0);
    state.update_subtitles(0.016);
    assert_eq!(state.subtitle_active_index, Some(2));
    assert_eq!(state.subtitle_prev_index, Some(1));
    assert_eq!(state.subtitle_exiting_index, None);
    assert!(!state.subtitle_prev_was_active);
    assert!(state.subtitle_active_was_next);
}

#[test]
fn lazer_scoring_perfect_fc_with_ln_body_and_tail_reaches_one_million() {
    use crate::play::notes::SongNoteData;
    use crate::play::notes::data::NoteDirection;
    use crate::play::types::{PlayStateParams, SongChart};

    let chart = SongChart {
        player_notes: vec![
            SongNoteData {
                id: 1,
                time_ms: 1000.0,
                direction: 0,
                sustain_length_ms: 0.0,
                kind: None,
                low_priority: false,
                scoreable: true,
                params: None,
            },
            SongNoteData {
                id: 2,
                time_ms: 2000.0,
                direction: 1,
                sustain_length_ms: 500.0,
                kind: None,
                low_priority: false,
                scoreable: true,
                params: None,
            },
        ],
        ..Default::default()
    };

    let mut state = PlayState::new(PlayStateParams {
        chart,
        lazer_scoring: true,
        ..Default::default()
    });
    state.is_in_countdown = false;
    state.generate_song();
    // 1 tap note + 1 LN (head + tail) = 3 accuracy judgements.
    assert_eq!(state.lazer_score.total_judgements, 3);

    // Hit tap note cleanly at 1000ms.
    state.conductor.update(1000.0);
    state.player_strumline.update_notes(0.016, 1000.0, 0.0);
    state.process_notes(0.016);
    state.on_key_press_precise(NoteDirection::Left, None, 1000.0, 0.0);
    state.process_input_queue();
    state.on_key_release_precise(NoteDirection::Left, None, 1050.0, 0.0);
    state.process_input_queue();
    assert_eq!(state.tallies.combo, 1);

    // Hit LN head cleanly at 2000ms and hold through the body.
    state.conductor.update(2000.0);
    state.player_strumline.update_notes(0.016, 2000.0, 0.0);
    state.process_notes(0.016);
    state.on_key_press_precise(NoteDirection::Down, None, 2000.0, 0.0);
    state.process_input_queue();
    state.process_notes(0.016);
    assert_eq!(state.tallies.combo, 2);

    state.conductor.update(2250.0);
    state.player_strumline.update_notes(0.016, 2250.0, 0.0);
    state.process_notes(0.016);
    assert_eq!(state.lazer_score.body_breaks, 0);
    assert_eq!(state.tallies.combo, 2);

    // Release cleanly at 2500ms -> Tail Perfect => exact 1,000,000!
    state.conductor.update(2500.0);
    state.on_key_release_precise(NoteDirection::Down, None, 2500.0, 0.0);
    state.process_input_queue();
    state.process_notes(0.016);

    assert_eq!(state.tallies.combo, 3);
    assert_eq!(state.lazer_score.perfect, 3);
    assert_eq!(state.lazer_score.body_breaks, 0);
    assert!((state.lazer_score.accuracy_percent() - 100.0).abs() < 1e-9);
    assert_eq!(state.song_score, 1_000_000.0);
}

#[test]
fn lazer_ln_early_drop_breaks_combo_on_body_and_allows_tail_or_late_miss() {
    use crate::play::notes::SongNoteData;
    use crate::play::notes::data::NoteDirection;
    use crate::play::types::{PlayStateParams, SongChart};

    let chart = SongChart {
        player_notes: vec![
            SongNoteData {
                id: 1,
                time_ms: 1000.0,
                direction: 2,
                sustain_length_ms: 600.0,
                kind: None,
                low_priority: false,
                scoreable: true,
                params: None,
            },
            SongNoteData {
                id: 2,
                time_ms: 3000.0,
                direction: 3,
                sustain_length_ms: 600.0,
                kind: None,
                low_priority: false,
                scoreable: true,
                params: None,
            },
        ],
        ..Default::default()
    };

    let mut state = PlayState::new(PlayStateParams {
        chart,
        lazer_scoring: true,
        ..Default::default()
    });
    state.is_in_countdown = false;
    state.generate_song();
    assert_eq!(state.lazer_score.total_judgements, 4);

    // LN 1: Hit head cleanly, release early during body -> ComboBreak, then re-hold and catch tail.
    state.conductor.update(1000.0);
    state.player_strumline.update_notes(0.016, 1000.0, 0.0);
    state.process_notes(0.016);
    state.on_key_press_precise(NoteDirection::Up, None, 1000.0, 0.0);
    state.process_input_queue();
    assert_eq!(state.tallies.combo, 1);

    // Drop at 1200ms (before tail window 1600 - 190.5 = 1409.5).
    state.conductor.update(1200.0);
    state.on_key_release_precise(NoteDirection::Up, None, 1200.0, 0.0);
    state.process_input_queue();
    state.process_notes(0.016);
    assert_eq!(state.lazer_score.body_breaks, 1);
    assert_eq!(state.tallies.combo, 0);
    assert_eq!(state.lazer_score.miss, 0);
    assert!((state.lazer_score.accuracy_percent() - 100.0).abs() < 1e-9);

    // Re-hold at 1500ms and release at 1600ms -> Tail catches Perfect!
    state.on_key_press_precise(NoteDirection::Up, None, 1500.0, 0.0);
    state.process_input_queue();
    state.conductor.update(1600.0);
    state.on_key_release_precise(NoteDirection::Up, None, 1600.0, 0.0);
    state.process_input_queue();
    assert_eq!(state.lazer_score.perfect, 2);
    assert_eq!(state.tallies.combo, 1);

    // LN 2: Hit head cleanly at 3000ms and hold past 3600 + 190.5ms without releasing -> Tail Miss!
    state.conductor.update(3000.0);
    state.player_strumline.update_notes(0.016, 3000.0, 0.0);
    state.process_notes(0.016);
    state.on_key_press_precise(NoteDirection::Right, None, 3000.0, 0.0);
    state.process_input_queue();
    state.process_notes(0.016);
    assert_eq!(state.tallies.combo, 2);

    state.conductor.update(3800.0);
    state.player_strumline.update_notes(0.016, 3800.0, 0.0);
    state.process_notes(0.016);
    assert_eq!(state.lazer_score.perfect, 3);
    assert_eq!(state.lazer_score.miss, 1);
    assert_eq!(state.tallies.combo, 0);
    assert!(state.song_score < 1_000_000.0);
}

#[test]
fn botplay_input_pipe_is_infallible_across_lag_spikes_and_ignores_human_inputs() {
    use crate::play::notes::data::{NoteDirection, SongNoteData};
    use crate::play::playlist::PlayStatePlaylist;
    use crate::scripting::HookKind;

    for lazer in [false, true] {
        let mut params = PlayStateParams {
            bot_play_mode: true,
            lazer_scoring: lazer,
            ..Default::default()
        };
        params.chart.player_notes = vec![
            SongNoteData {
                id: 1,
                time_ms: 1000.0,
                direction: 0,
                sustain_length_ms: 0.0,
                kind: None,
                low_priority: false,
                scoreable: true,
                params: None,
            },
            SongNoteData {
                id: 2,
                time_ms: 1000.0,
                direction: 3,
                sustain_length_ms: 0.0,
                kind: None,
                low_priority: false,
                scoreable: true,
                params: None,
            },
            SongNoteData {
                id: 3,
                time_ms: 1200.0,
                direction: 1,
                sustain_length_ms: 600.0,
                kind: None,
                low_priority: false,
                scoreable: true,
                params: None,
            },
            SongNoteData {
                id: 4,
                time_ms: 2000.0,
                direction: 1,
                sustain_length_ms: 0.0,
                kind: None,
                low_priority: false,
                scoreable: true,
                params: None,
            },
        ];
        params.chart.length_ms = 5000.0;

        let mut state = PlayState::new(params);
        let mut playlist = PlayStatePlaylist::default();
        state.start_song();

        // Inject stray human inputs before a massive 2.5s freeze — botplay must ignore them.
        state.on_key_press_precise(NoteDirection::Left, None, 500.0, 0.0);
        state.on_key_press_precise(NoteDirection::Up, None, 500.0, 0.0);

        // Single huge lag spike jumping from 0ms straight to 2500ms past chord + hold + jack!
        state.update(0.1, Some(2500.0), &mut playlist);

        assert_eq!(state.tallies.missed, 0, "lazer={lazer}");
        assert_eq!(state.tallies.combo_breaks, 0, "lazer={lazer}");
        let expected_judgements = if lazer { 5 } else { 4 }; // osu!lazer counts the LN tail as a judgement
        assert_eq!(
            state.tallies.total_notes_hit, expected_judgements,
            "lazer={lazer}"
        );
        assert_eq!(state.tallies.sick, expected_judgements, "lazer={lazer}");
        assert!(
            state
                .pending_hooks
                .iter()
                .any(|(k, _)| *k == HookKind::KeyPress),
            "botplay must feed presses through the real input pipe (lazer={lazer})"
        );
        assert!(
            state
                .pending_hooks
                .iter()
                .any(|(k, _)| *k == HookKind::KeyRelease),
            "botplay must feed releases through the real input pipe (lazer={lazer})"
        );
        if lazer {
            assert_eq!(state.lazer_score.miss, 0);
            assert_eq!(state.lazer_score.perfect, 5); // 4 heads + 1 LN tail
            assert!((state.song_score - 1_000_000.0).abs() < 1.0);
            assert!((state.lazer_score.accuracy_percent() - 100.0).abs() < 1e-4);
        } else {
            assert!((state.tallies.accuracy_percent() - 100.0).abs() < 1e-4);
            assert!(state.song_score > 0.0);
        }
    }
}

#[test]
fn note_keybinds_persist_and_sync_into_controls_and_precise_input() {
    use crate::core::preferences::PreferencesData;
    use crate::input::{Action, Controls, PreciseInputManager};
    use bevy::prelude::KeyCode;
    use serde_json::json;

    let mut data = PreferencesData::default();
    assert_eq!(data.format_note_keybind_lane(0), "A / ArrowLeft");

    let res = data.set_field(
        "noteKeybinds",
        &json!([["KeyD"], ["KeyF"], ["KeyJ"], ["KeyK"]]),
    );
    assert!(res.is_ok(), "{res:?}");
    let parsed = data.parsed_note_keybinds();
    assert_eq!(parsed[0], vec![KeyCode::KeyD]);
    assert_eq!(parsed[1], vec![KeyCode::KeyF]);
    assert_eq!(parsed[2], vec![KeyCode::KeyJ]);
    assert_eq!(parsed[3], vec![KeyCode::KeyK]);

    let mut controls = Controls::default();
    controls.apply_note_keybinds(&parsed);
    assert_eq!(controls.keys_for(Action::NoteLeft), &[KeyCode::KeyD]);
    assert_eq!(controls.keys_for(Action::NoteDown), &[KeyCode::KeyF]);
    assert_eq!(controls.keys_for(Action::NoteUp), &[KeyCode::KeyJ]);
    assert_eq!(controls.keys_for(Action::NoteRight), &[KeyCode::KeyK]);

    let mut precise = PreciseInputManager::default();
    precise.initialize_keys(&controls);
    assert!(controls.is_note_key(KeyCode::KeyF));
    assert!(!controls.is_note_key(KeyCode::KeyA));
}

#[test]
fn ghost_tapping_allows_simultaneous_empty_lane_and_rapid_retap_without_miss() {
    use crate::play::notes::data::{NoteDirection, SongNoteData};
    use crate::scripting::HookKind;

    let mut params = PlayStateParams::default();
    params.chart.player_notes = vec![
        SongNoteData {
            id: 1,
            time_ms: 1000.0,
            direction: 0, // Left
            sustain_length_ms: 0.0,
            kind: None,
            low_priority: false,
            scoreable: true,
            params: None,
        },
        SongNoteData {
            id: 2,
            time_ms: 1020.0,
            direction: 1, // Down (nearby note in hit window)
            sustain_length_ms: 400.0,
            kind: None,
            low_priority: false,
            scoreable: true,
            params: None,
        },
    ];
    let mut state = PlayState::new(params);
    state.player_strumline.ghost_tap_enabled = true;
    state.start_song();
    state.conductor.update(1000.0);
    state.player_strumline.update_notes(0.016, 1000.0, 0.0);
    state.process_notes(0.016);

    // 1. Hit Left while simultaneously pressing empty lane Right (and Down is in hit window).
    state.on_key_press_precise(NoteDirection::Left, None, 1000.0, 0.0);
    state.on_key_press_precise(NoteDirection::Right, None, 1000.0, 0.0);
    state.process_input_queue();

    // 2. Rapidly re-tap Left right after hitting it (within GHOST_TAP_DELAY_S).
    state.on_key_release_precise(NoteDirection::Left, None, 1010.0, 0.0);
    state.on_key_press_precise(NoteDirection::Left, None, 1020.0, 0.0);
    state.process_input_queue();

    assert!(
        !state
            .pending_hooks
            .iter()
            .any(|(k, _)| *k == HookKind::GhostMiss),
        "ghost tapping enabled must not trigger GhostMiss on simultaneous empty lane or rapid re-tap"
    );
    assert_eq!(state.tallies.combo_breaks, 0);

    // 3. With ghost tapping disabled, pressing an empty lane DOES trigger GhostMiss.
    state.player_strumline.ghost_tap_enabled = false;
    state.on_key_press_precise(NoteDirection::Up, None, 1020.0, 0.0);
    state.process_input_queue();
    assert!(
        state
            .pending_hooks
            .iter()
            .any(|(k, _)| *k == HookKind::GhostMiss),
        "ghost tapping disabled must trigger GhostMiss on empty lane press"
    );
}

#[test]
fn botplay_holds_normal_notes_for_95ms_and_cancels_on_overlapping_note() {
    use crate::play::notes::data::{NoteDirection, SongNoteData};
    use crate::play::playlist::PlayStatePlaylist;

    let mut params = PlayStateParams {
        bot_play_mode: true,
        ..Default::default()
    };
    params.chart.player_notes = vec![1000.0, 2000.0, 2010.0]
        .into_iter()
        .enumerate()
        .map(|(i, time_ms)| SongNoteData {
            id: i + 1,
            time_ms,
            direction: 0,
            sustain_length_ms: 0.0,
            kind: None,
            low_priority: false,
            scoreable: true,
            params: None,
        })
        .collect();
    params.chart.length_ms = 5000.0;

    let mut state = PlayState::new(params);
    let mut playlist = PlayStatePlaylist::default();
    state.start_song();

    state.update(0.016, Some(1000.0), &mut playlist);
    assert!(state.player_strumline.is_key_held(NoteDirection::Left));
    assert_eq!(state.botplay_release_at_ms[0], Some(1095.0));

    state.update(0.016, Some(1094.0), &mut playlist);
    assert!(state.player_strumline.is_key_held(NoteDirection::Left));

    state.update(0.016, Some(1095.0), &mut playlist);
    assert!(!state.player_strumline.is_key_held(NoteDirection::Left));
    assert_eq!(state.botplay_release_at_ms[0], None);

    state.update(0.016, Some(2000.0), &mut playlist);
    assert!(state.player_strumline.is_key_held(NoteDirection::Left));
    assert_eq!(state.botplay_release_at_ms[0], Some(2095.0));

    state.update(0.016, Some(2010.0), &mut playlist);
    assert_eq!(state.tallies.total_notes_hit, 3);
    assert_eq!(state.tallies.missed, 0);
    assert!(state.player_strumline.is_key_held(NoteDirection::Left));
    assert_eq!(state.botplay_release_at_ms[0], Some(2105.0));

    state.update(0.016, Some(2105.0), &mut playlist);
    assert!(!state.player_strumline.is_key_held(NoteDirection::Left));
    assert_eq!(state.botplay_release_at_ms[0], None);
}

#[test]
fn script_judgement_tiers_drive_hits_popups_and_counts() {
    use crate::play::notes::SongNoteData;
    use crate::play::notes::data::NoteDirection;
    use crate::play::playlist::PlayStatePlaylist;
    use crate::play::types::SongChart;
    use crate::scripting::api::{ScriptCommand, ScriptJudgementTier};

    let note = |id: usize, time_ms: f64| SongNoteData {
        id,
        time_ms,
        direction: 0,
        sustain_length_ms: 0.0,
        kind: None,
        low_priority: false,
        scoreable: true,
        params: None,
    };
    let chart = SongChart {
        player_notes: vec![note(1, 1000.0), note(2, 2000.0), note(3, 3000.0)],
        ..Default::default()
    };
    let mut state = PlayState::new(PlayStateParams {
        chart,
        ..Default::default()
    });
    let tier = |name: &str, window_ms: f64, base: &str, score: Option<i64>| ScriptJudgementTier {
        name: name.to_string(),
        window_ms,
        base: base.to_string(),
        health: None,
        score,
        combo_break: None,
        splash: Some(name == "marvelous"),
    };
    let mut playlist = PlayStatePlaylist::default();
    assert!(state.apply_state_script_command(
        &ScriptCommand::SetJudgements(vec![
            tier("sick", 45.0, "sick", None),
            tier("marvelous", 20.0, "sick", Some(400)),
            tier("shit", 135.0, "shit", None),
        ]),
        &mut playlist,
    ));
    state.is_in_countdown = false;
    state.generate_song();

    let hit_at = |state: &mut PlayState, song_ms: f64| {
        state.conductor.update(song_ms);
        state.player_strumline.update_notes(0.016, song_ms, 0.0);
        state.process_notes(0.016);
        state.on_key_press_precise(NoteDirection::Left, None, song_ms, 0.0);
        state.process_input_queue();
        state.on_key_release_precise(NoteDirection::Left, None, song_ms + 10.0, 0.0);
        state.process_input_queue();
    };
    hit_at(&mut state, 1010.0);
    hit_at(&mut state, 2030.0);
    hit_at(&mut state, 3100.0);

    let counts = state.judgement_count_map();
    assert_eq!(counts.get("marvelous"), Some(&1));
    assert_eq!(counts.get("sick"), Some(&1));
    assert_eq!(counts.get("shit"), Some(&1));
    // Tiers count as their base for tallies, accuracy and the clear rank.
    assert_eq!(state.tallies.sick, 2);
    assert_eq!(state.tallies.shit, 1);
    let tiers: Vec<_> = state
        .pending_popups
        .iter()
        .filter_map(|p| p.tier.as_deref())
        .collect();
    assert_eq!(tiers, ["marvelous", "sick", "shit"]);
    // With V-Slice scoring the results screen keeps V-Slice's clear percent.
    assert_eq!(state.lazer_accuracy(), None);
    // Marvelous overrides the score; only it splashes.
    assert!(state.song_score >= 400.0);
    assert_eq!(state.player_strumline.pending_splashes.len(), 1);

    // Retry keeps the windows but clears the counts.
    state.reset_song();
    assert_eq!(state.judgement_tiers.len(), 3);
    assert_eq!(state.judgement_count_map().get("marvelous"), Some(&0));
}

#[test]
fn script_judgement_windows_can_pass_160_ms_and_apply_with_lazer_scoring() {
    use crate::play::hud::judgement::{Judgement, LazerJudgement};
    use crate::play::notes::SongNoteData;
    use crate::play::notes::data::NoteDirection;
    use crate::play::notes::gameplay::gameplay::lazer_judgement_with_tiers;
    use crate::play::playlist::PlayStatePlaylist;
    use crate::play::types::SongChart;
    use crate::scripting::api::{ScriptCommand, ScriptJudgementTier};
    use crate::utils::constants::{HIT_WINDOW_MS, LAZER_MEH_WINDOW_MS};

    let note = |id: usize, time_ms: f64| SongNoteData {
        id,
        time_ms,
        direction: 0,
        sustain_length_ms: 0.0,
        kind: None,
        low_priority: false,
        scoreable: true,
        params: None,
    };
    let tier = |name: &str, window_ms: f64, base: &str| ScriptJudgementTier {
        name: name.to_string(),
        window_ms,
        base: base.to_string(),
        health: None,
        score: None,
        combo_break: Some(false),
        splash: None,
    };
    let hit_at = |state: &mut PlayState, song_ms: f64| {
        state.conductor.update(song_ms);
        state.player_strumline.update_notes(0.016, song_ms, 0.0);
        state.process_notes(0.016);
        state.on_key_press_precise(NoteDirection::Left, None, song_ms, 0.0);
        state.process_input_queue();
        state.on_key_release_precise(NoteDirection::Left, None, song_ms + 10.0, 0.0);
        state.process_input_queue();
    };

    for lazer in [false, true] {
        let mut state = PlayState::new(PlayStateParams {
            chart: SongChart {
                player_notes: vec![note(1, 1000.0), note(2, 2000.0)],
                ..Default::default()
            },
            lazer_scoring: lazer,
            ..Default::default()
        });
        let default_window = if lazer {
            LAZER_MEH_WINDOW_MS
        } else {
            HIT_WINDOW_MS
        };
        assert_eq!(state.player_hit_window_ms(), default_window);
        assert!(state.apply_state_script_command(
            &ScriptCommand::SetJudgements(vec![
                tier("sick", 45.0, "sick"),
                tier("late", 250.0, "shit"),
            ]),
            &mut PlayStatePlaylist::default(),
        ));
        assert_eq!(state.player_hit_window_ms(), 250.0, "lazer={lazer}");
        state.is_in_countdown = false;
        state.generate_song();

        hit_at(&mut state, 1010.0);
        // 220 ms late: past the engine's 160 ms and osu!lazer's Meh window.
        hit_at(&mut state, 2220.0);

        let counts = state.judgement_count_map();
        assert_eq!(counts.get("sick"), Some(&1), "lazer={lazer}");
        assert_eq!(counts.get("late"), Some(&1), "lazer={lazer}");
        assert_eq!(state.tallies.missed, 0, "lazer={lazer}");
        // The tier keeps the combo even though osu!lazer would have broken it.
        assert_eq!(state.tallies.combo, 2, "lazer={lazer}");
        let tiers: Vec<_> = state
            .pending_popups
            .iter()
            .filter_map(|p| p.tier.as_deref())
            .collect();
        assert_eq!(tiers, ["sick", "late"], "lazer={lazer}");
        if lazer {
            assert_eq!(state.lazer_score.meh, 1);
        }
    }

    // A hit the windows accept is never an osu!lazer miss, and a hit they reject always is.
    let accepted = Some(Some(crate::play::hud::judgement::JudgementTier {
        name: "late".into(),
        window_ms: 250.0,
        base: Judgement::Shit,
        health: None,
        score: None,
        combo_break: None,
        splash: None,
    }));
    assert_eq!(
        lazer_judgement_with_tiers(LazerJudgement::Miss, accepted.as_ref()),
        LazerJudgement::Meh
    );
    assert_eq!(
        lazer_judgement_with_tiers(LazerJudgement::Great, Some(&None)),
        LazerJudgement::Miss
    );
    assert_eq!(
        lazer_judgement_with_tiers(LazerJudgement::Great, None),
        LazerJudgement::Great
    );
}

#[test]
fn note_splashes_preference_is_the_default_that_scripts_can_override() {
    use crate::play::playlist::PlayStatePlaylist;
    use crate::scripting::api::ScriptCommand;

    let mut state = PlayState::new(PlayStateParams::default());
    state.set_note_splashes_default(false);
    assert!(!state.player_strumline.show_notesplash);
    assert!(!state.opponent_strumline.show_notesplash);
    // A mod that wants its splashes turns them back on explicitly.
    let mut playlist = PlayStatePlaylist::default();
    state.apply_state_script_command(&ScriptCommand::SetNotesplashVisible(true), &mut playlist);
    assert!(state.player_strumline.show_notesplash);
    assert!(!state.note_splashes_default);
}

#[test]
fn lazer_ln_tails_are_judged_by_script_windows() {
    use crate::play::notes::data::{NoteDirection, SongNoteData};
    use crate::play::playlist::PlayStatePlaylist;
    use crate::play::types::SongChart;
    use crate::scripting::api::{ScriptCommand, ScriptJudgementTier};

    let tier = |name: &str, window_ms: f64, base: &str| ScriptJudgementTier {
        name: name.to_string(),
        window_ms,
        base: base.to_string(),
        health: None,
        score: None,
        combo_break: None,
        splash: None,
    };
    let ln = |id: usize, time_ms: f64| SongNoteData {
        id,
        time_ms,
        direction: 1,
        sustain_length_ms: 500.0,
        kind: None,
        low_priority: false,
        scoreable: true,
        params: None,
    };
    // Head at `start`, released `release_late_ms` after the tail (end = start + 500).
    let play_ln = |state: &mut PlayState, start: f64, release_late_ms: f64| {
        state.conductor.update(start);
        state.player_strumline.update_notes(0.016, start, 0.0);
        state.process_notes(0.016);
        state.on_key_press_precise(NoteDirection::Down, None, start, 0.0);
        state.process_input_queue();
        state.process_notes(0.016);
        let release = start + 500.0 + release_late_ms;
        state.conductor.update(release);
        state.player_strumline.update_notes(0.016, release, 0.0);
        state.process_notes(0.016);
        state.on_key_release_precise(NoteDirection::Down, None, release, 0.0);
        state.process_input_queue();
        state.process_notes(0.016);
    };

    let mut state = PlayState::new(PlayStateParams {
        chart: SongChart {
            player_notes: vec![ln(1, 1000.0), ln(2, 3000.0), ln(3, 5000.0), ln(4, 7000.0)],
            ..Default::default()
        },
        lazer_scoring: true,
        ..Default::default()
    });
    // vs-camellia's windows; tails get osu!lazer's 1.5x release leniency.
    assert!(state.apply_state_script_command(
        &ScriptCommand::SetJudgements(vec![
            tier("marvelous", 22.5, "sick"),
            tier("sick", 45.0, "sick"),
            tier("good", 90.0, "good"),
            tier("shit", 160.0, "shit"),
        ]),
        &mut PlayStatePlaylist::default(),
    ));
    state.is_in_countdown = false;
    state.generate_song();

    play_ln(&mut state, 1000.0, 10.0); // 10 / 1.5 = 6.7 ms -> marvelous
    play_ln(&mut state, 3000.0, 60.0); // 40 ms -> sick
    play_ln(&mut state, 5000.0, -120.0); // 80 ms early -> good
    play_ln(&mut state, 7000.0, 200.0); // 133 ms -> shit (past osu!lazer's tail Ok window)

    let tail_tiers: Vec<String> = state
        .pending_popups
        .iter()
        .filter_map(|p| p.tier.clone())
        .collect();
    // Heads (all on time) and tails alternate.
    assert_eq!(
        tail_tiers,
        [
            "marvelous",
            "marvelous",
            "marvelous",
            "sick",
            "marvelous",
            "good",
            "marvelous",
            "shit"
        ]
    );
    let counts = state.judgement_count_map();
    assert_eq!(counts.get("marvelous"), Some(&5));
    assert_eq!(counts.get("sick"), Some(&1));
    assert_eq!(counts.get("good"), Some(&1));
    assert_eq!(counts.get("shit"), Some(&1));
    assert_eq!(state.tallies.missed, 0);
}

#[test]
fn tail_release_window_follows_script_windows() {
    use crate::play::hud::judgement::{Judgement, JudgementTier, LazerJudgement};
    use crate::play::notes::gameplay::hold_logic::{judge_tail_release, tail_release_window_ms};
    use crate::utils::constants::LAZER_TAIL_MEH_WINDOW_MS;

    let tier = |name: &str, window_ms: f64, base: Judgement| JudgementTier {
        name: name.to_string(),
        window_ms,
        base,
        health: None,
        score: None,
        combo_break: None,
        splash: None,
    };
    // Without script windows nothing changes: osu!lazer's tail window and judgement.
    assert_eq!(tail_release_window_ms(&[]), LAZER_TAIL_MEH_WINDOW_MS);
    assert_eq!(
        judge_tail_release(&[], 10.0),
        (LazerJudgement::Perfect, None)
    );

    let tiers = vec![
        tier("marvelous", 22.5, Judgement::Sick),
        tier("shit", 250.0, Judgement::Shit),
    ];
    assert_eq!(tail_release_window_ms(&tiers), 375.0);
    // 30 ms: marvelous by the script (30 / 1.5 = 20 ms), while osu!lazer, which keeps score
    // and accuracy, rates it Great (its tail Perfect is 16 * 1.5 = 24 ms).
    let (lazer, judged) = judge_tail_release(&tiers, 30.0);
    assert_eq!(
        judged.flatten().map(|t| t.name),
        Some("marvelous".to_string())
    );
    assert_eq!(lazer, LazerJudgement::Great);
    // Wider than osu!lazer's tail Meh: the script accepts it, so osu!lazer scores a Meh.
    let (lazer, judged) = judge_tail_release(&tiers, 300.0);
    assert_eq!(judged.flatten().map(|t| t.name), Some("shit".to_string()));
    assert_eq!(lazer, LazerJudgement::Meh);
    // Outside every script window: rejected.
    let (_, judged) = judge_tail_release(&tiers, 380.0);
    assert_eq!(judged, Some(None));
}

/// A judged long-note tail must not restart the singer's sing animation: the character keeps
/// its hold pose and returns to idle on its own. Spectators still get the tail for combos.
#[test]
fn lazer_ln_tail_does_not_send_a_sing_hit() {
    use crate::play::notes::SongNoteData;
    use crate::play::notes::data::NoteDirection;
    use crate::play::notes::strum::CharNoteSignal;
    use crate::play::types::{PlayStateParams, SongChart};

    let chart = SongChart {
        player_notes: vec![SongNoteData {
            id: 1,
            time_ms: 1000.0,
            direction: 1,
            sustain_length_ms: 500.0,
            kind: None,
            low_priority: false,
            scoreable: true,
            params: None,
        }],
        ..Default::default()
    };
    let mut state = PlayState::new(PlayStateParams {
        chart,
        lazer_scoring: true,
        ..Default::default()
    });
    state.is_in_countdown = false;
    state.generate_song();

    state.conductor.update(1000.0);
    state.player_strumline.update_notes(0.016, 1000.0, 0.0);
    state.process_notes(0.016);
    state.on_key_press_precise(NoteDirection::Down, None, 1000.0, 0.0);
    state.process_input_queue();
    state.process_notes(0.016);
    state.player_strumline.pending_char_events.clear();

    state.conductor.update(1500.0);
    state.on_key_release_precise(NoteDirection::Down, None, 1500.0, 0.0);
    state.process_input_queue();
    state.process_notes(0.016);

    let events = &state.player_strumline.pending_char_events;
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, CharNoteSignal::Hit { .. })),
        "tail sent a sing hit: {events:?}"
    );
    assert!(events.iter().any(|e| matches!(
        e,
        CharNoteSignal::TailHit {
            good_judgement: true,
            combo: 2,
            ..
        }
    )));
}

#[test]
fn lazer_results_show_its_accuracy_not_a_full_clear() {
    use crate::play::hud::judgement::Judgement;
    use crate::play::notes::SongNoteData;
    use crate::play::notes::data::NoteDirection;
    use crate::play::types::SongChart;
    use crate::ui::results::data::{clear_percent, clear_percent_with, results_rank_with};

    let note = |id: usize, time_ms: f64, sustain_length_ms: f64| SongNoteData {
        id,
        time_ms,
        direction: 0,
        sustain_length_ms,
        kind: None,
        low_priority: false,
        scoreable: true,
        params: None,
    };
    let chart = SongChart {
        player_notes: vec![
            note(1, 1000.0, 500.0),
            note(2, 2000.0, 0.0),
            note(3, 3000.0, 0.0),
        ],
        ..Default::default()
    };
    let mut state = PlayState::new(PlayStateParams {
        chart,
        lazer_scoring: true,
        ..Default::default()
    });
    state.is_in_countdown = false;
    state.generate_song();
    let press = |state: &mut PlayState, song_ms: f64, release_ms: f64| {
        state.conductor.update(song_ms);
        state.player_strumline.update_notes(0.016, song_ms, 0.0);
        state.process_notes(0.016);
        state.on_key_press_precise(NoteDirection::Left, None, song_ms, 0.0);
        state.process_input_queue();
        state.process_notes(0.016);
        state.conductor.update(release_ms);
        state.player_strumline.update_notes(0.016, release_ms, 0.0);
        state.on_key_release_precise(NoteDirection::Left, None, release_ms, 0.0);
        state.process_input_queue();
        state.process_notes(0.016);
    };
    // A perfect hold (head and tail judged), a perfect tap and a late one.
    press(&mut state, 1000.0, 1500.0);
    press(&mut state, 2000.0, 2010.0);
    press(&mut state, 3100.0, 3110.0);

    let lazer = state.lazer_accuracy().expect("osu!lazer accuracy");
    assert!(!lazer.top_tier_only, "{lazer:?}");
    // V-Slice's completion counts the hold twice and reports a full clear; the results
    // screen uses the osu!lazer accuracy instead.
    assert_eq!(clear_percent(&state.tallies), 100);
    let percent = clear_percent_with(&state.tallies, Some(lazer));
    assert_eq!(
        percent,
        state.lazer_score.accuracy_percent().floor() as u32,
        "{lazer:?}"
    );
    assert!(percent < 100, "{percent}");
    assert_ne!(
        results_rank_with(&state.tallies, Some(lazer)),
        crate::play::hud::judgement::ClearRank::Marvelous
    );
}

#[test]
fn a_restart_flies_the_notes_off_then_slides_the_new_ones_in() {
    use crate::play::notes::SongNoteData;
    use crate::play::playlist::PlayStatePlaylist;
    use crate::play::types::{PlayPhase, SongChart};
    use crate::utils::constants::SCREEN_HEIGHT;

    let note = |id: usize, time_ms: f64| SongNoteData {
        id,
        time_ms,
        direction: 0,
        sustain_length_ms: 0.0,
        kind: None,
        low_priority: false,
        scoreable: true,
        params: None,
    };
    let mut chart = SongChart {
        player_notes: vec![
            note(1, 100.0),
            note(2, 300.0),
            note(3, 1500.0),
            note(4, 2000.0),
        ],
        ..Default::default()
    };
    // Slow enough that the first notes are on screen when the countdown starts.
    chart.scroll_speed = 0.3;
    let mut state = PlayState::new(PlayStateParams {
        chart,
        ..Default::default()
    });
    let mut playlist = PlayStatePlaylist::default();
    state.is_in_countdown = false;
    state.generate_song();
    state.phase = PlayPhase::Playing;
    state.conductor.update(1000.0);
    state.player_strumline.update_notes(0.016, 1000.0, 0.0);
    let strum = &state.player_strumline;
    let on_screen: Vec<usize> = (strum.active_start_index..strum.next_note_index)
        .filter(|&i| !strum.notes[i].killed)
        .collect();
    assert!(!on_screen.is_empty());

    state.needs_reset = true;
    state.update(1.0 / 60.0, None, &mut playlist);
    assert_eq!(state.phase, PlayPhase::Countdown);
    assert!(state.retry_delay_s > 0.0);

    // Halfway: the old notes stopped where they were and are flying back down.
    for _ in 0..15 {
        state.update(1.0 / 60.0, None, &mut playlist);
    }
    let strum = &state.player_strumline;
    assert_eq!(strum.visual_song_position, 1000.0);
    for &i in &on_screen {
        let off = strum.notes[i].y_offset;
        assert!(off > 0.0 && off < SCREEN_HEIGHT, "{off}");
    }
    assert_eq!(state.pending_countdown_step, None);

    // After the pause: the countdown starts and the first new notes slide in from below.
    // The arrows stay up: they only fade in when the song is first played.
    for rec in &mut state.player_strumline.receptors {
        rec.alpha = 1.0;
        rec.fade_tween = None;
    }
    for _ in 0..20 {
        state.update(1.0 / 60.0, None, &mut playlist);
    }
    assert_eq!(state.retry_delay_s, 0.0);
    assert_eq!(state.pending_countdown_step, Some(0));
    assert!(
        state
            .player_strumline
            .receptors
            .iter()
            .all(|r| r.alpha == 1.0 && r.fade_tween.is_none())
    );
    let strum = &state.player_strumline;
    assert_eq!(strum.notes.len(), 4);
    let spawned: Vec<f32> = (strum.active_start_index..strum.next_note_index)
        .map(|i| strum.notes[i].y_offset)
        .collect();
    assert!(!spawned.is_empty());
    assert!(
        spawned.iter().all(|&off| off > 0.0 && off <= 200.0),
        "{spawned:?}"
    );
}

#[test]
fn a_retry_after_a_death_skips_the_fly_off() {
    use crate::play::playlist::PlayStatePlaylist;
    use crate::play::types::PlayPhase;

    let mut state = PlayState::new(PlayStateParams::default());
    let mut playlist = PlayStatePlaylist::default();
    state.generate_song();
    state.move_to_game_over();
    state.phase = PlayPhase::Playing;
    state.needs_reset = true;
    state.update(1.0 / 60.0, None, &mut playlist);
    assert!(state.player_strumline.vwoosh_tweens.is_empty());
    assert!(state.retry_delay_s > 0.0);
}

#[test]
fn script_popup_with_another_name_shows_the_skin_image_of_that_name() {
    use crate::play::hud::judgement::Judgement;
    use crate::play::playlist::PlayStatePlaylist;
    use crate::scripting::ScriptCommand;

    let mut state = PlayState::new(PlayStateParams::default());
    let mut playlist = PlayStatePlaylist::default();
    for name in ["Sick", "dodged"] {
        state.apply_state_script_command(
            &ScriptCommand::SpawnPopup {
                judgement: name.to_string(),
                combo: None,
            },
            &mut playlist,
        );
    }
    let popups: Vec<_> = state
        .pending_popups
        .iter()
        .map(|p| (p.judgement, p.tier.as_deref()))
        .collect();
    assert_eq!(
        popups,
        [(Some(Judgement::Sick), None), (None, Some("dodged"))]
    );
}

#[test]
fn subtitles_keep_running_on_the_game_over_screen() {
    use crate::play::playlist::PlayStatePlaylist;
    use crate::play::types::PlayPhase;

    let mut state = PlayState::new(PlayStateParams::default());
    let mut playlist = PlayStatePlaylist::default();
    state.generate_song();
    state.move_to_game_over();
    assert_eq!(state.phase, PlayPhase::GameOver);
    let srt = "1\n00:00:00,200 --> 00:00:01,000\nYou lost!\n";
    state.load_subtitles_from_text(srt, Some("quote.srt"), false);
    state.update(0.1, None, &mut playlist);
    assert!(state.subtitle_text.is_empty(), "{}", state.subtitle_text);
    for _ in 0..3 {
        state.update(0.1, None, &mut playlist);
    }
    assert_eq!(state.subtitle_text, "You lost!");
    // Nothing else of the song moves on.
    assert_eq!(state.phase, PlayPhase::GameOver);
}

#[test]
fn game_over_confirm_scripts_choose_the_animation_or_cancel() {
    use std::fs;

    use crate::mods::{ModRegistry, ModStore};
    use crate::play::game_over::ConfirmReply;
    use crate::play::playlist::PlayStatePlaylist;
    use crate::scripting::events::{HookKind, ScriptEvent};
    use crate::scripting::{ScriptHost, ScriptSource};

    let cases = [
        (
            "rhai",
            r#"fn on_game_over_confirm(e) { e.anim = e.anim + "English-2"; e.delay = 2.5; }"#,
            ConfirmReply::Confirm {
                anim: "deathConfirmEnglish-2".into(),
                delay_s: Some(2.5),
            },
        ),
        (
            "lua",
            r#"function on_game_over_confirm(e) e.anim = e.anim .. "English-2"; e.delay = 2.5 end"#,
            ConfirmReply::Confirm {
                anim: "deathConfirmEnglish-2".into(),
                delay_s: Some(2.5),
            },
        ),
        (
            "rhai",
            "fn on_game_over_confirm(e) { e.cancel(); }",
            ConfirmReply::Cancel,
        ),
        (
            "lua",
            "function on_game_over_confirm(e) e:cancel() end",
            ConfirmReply::Cancel,
        ),
    ];
    for (n, (ext, code, expected)) in cases.into_iter().enumerate() {
        let dir = std::env::temp_dir().join(format!(
            "heaven-go-confirm-{ext}-{n}-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mods = ModRegistry::discover(dir.clone(), dir.join("mods-missing"));
        let mut host = ScriptHost::with_registry(mods.clone());
        host.load_source(
            ext,
            ScriptSource::inline(format!("go.{ext}"), format!("demo-{ext}"), code),
        )
        .unwrap();
        let mut store = ModStore::with_root(&dir);
        let mut state = PlayState::new(PlayStateParams::default());
        let mut playlist = PlayStatePlaylist::default();
        let hook = ScriptEvent::new(HookKind::GameOverConfirm).with_field("anim", "deathConfirm");
        let _ = state.run_script_hooks(
            vec![(HookKind::GameOverConfirm, hook)],
            false,
            0.0,
            &mut playlist,
            &mut host,
            &mods,
            &mut store,
        );
        let _ = fs::remove_dir_all(&dir);
        assert!(
            host.runtime_errors.is_empty(),
            "{ext}: {:?}",
            host.runtime_errors
        );
        assert_eq!(state.game_over_confirm_reply, Some(expected), "{ext} #{n}");
    }
}

#[test]
fn a_retry_fires_the_song_events_again() {
    use crate::play::types::{PlayPhase, SongEventData};
    use crate::scripting::HookKind;

    let mut state = PlayState::new(PlayStateParams::default());
    state.song_events = vec![SongEventData {
        time_ms: 500.0,
        kind: "sawKB".to_string(),
        ..Default::default()
    }];
    state.phase = PlayPhase::Playing;
    state.conductor.update(600.0);
    state.process_song_events();
    assert!(state.song_events[0].triggered);

    // V-Slice re-arms the events on `resetSong`.
    state.reset_song();
    assert!(!state.song_events[0].triggered);
    state.pending_hooks.clear();
    state.conductor.update(600.0);
    state.process_song_events();
    assert!(
        state
            .pending_hooks
            .iter()
            .any(|(kind, _)| *kind == HookKind::SongEvent)
    );
}
