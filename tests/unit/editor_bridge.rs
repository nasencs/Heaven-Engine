use serde_json::json;

use crate::cli::LaunchFlags;
use crate::play::editor_bridge::protocol::{
    EDITOR_BRIDGE_PROTOCOL_VERSION, EditorEnvelope, EditorEventPatch, EditorNotePatch,
    EditorRequest, EditorResponse,
};
use crate::play::editor_bridge::{
    apply_editor_deterministic_seek, build_api_schema_json, patch_events_in_memory,
    patch_notes_in_memory,
};
use crate::play::scene::PlayState;
use crate::play::types::PlayStateParams;

#[test]
fn cli_parses_editor_bridge_port_and_paused_flag() {
    let flags = LaunchFlags::parse(["--editor-bridge", "19742", "--editor-paused"]);
    assert_eq!(flags.editor_bridge_port, Some(19742));
    assert!(flags.editor_paused);
    assert!(flags.has_play_flags());
}

#[test]
fn editor_bridge_protocol_round_trips_json_lines() {
    let raw = r#"{"id":7,"method":"seek","params":{"time_ms":12500.5}}"#;
    let env: EditorEnvelope = serde_json::from_str(raw).expect("valid envelope");
    assert_eq!(env.id, Some(7));
    assert!(
        matches!(env.request, EditorRequest::Seek { time_ms } if (time_ms - 12500.5).abs() < 1e-6)
    );

    let resp = EditorResponse::ok(env.id, json!({ "timeMs": 12500.5 }));
    let ser = serde_json::to_string(&resp).unwrap();
    assert!(ser.contains("\"ok\":true"));
    assert!(ser.contains("\"id\":7"));
}

#[test]
fn patch_events_and_deterministic_backwards_seek_update_sv_and_camera() {
    let mut state = PlayState::new(PlayStateParams::default());
    state.camera.stage_zoom = 0.8;
    state.reset_camera(true, true, true);

    let events = vec![
        EditorEventPatch {
            time_ms: 1000.0,
            kind: "ZoomCamera".to_string(),
            value: json!({ "zoom": 1.2, "duration": 1.0, "mode": "direct", "ease": "INSTANT" }),
        },
        EditorEventPatch {
            time_ms: 2000.0,
            kind: "ScrollVelocity".to_string(),
            value: json!({ "velocity": 2.0 }),
        },
    ];
    let count = patch_events_in_memory(&mut state, &events);
    assert_eq!(count, 2);
    assert!(state.player_strumline.scroll_velocity.is_some());

    // Seek forward past ZoomCamera -> zoom should become 1.2
    apply_editor_deterministic_seek(&mut state, 1500.0);
    assert!((state.camera.current_zoom - 1.2).abs() < 1e-4);

    // Seek backwards before ZoomCamera -> deterministic reset restores stage_zoom (0.8)
    apply_editor_deterministic_seek(&mut state, 500.0);
    assert!((state.camera.current_zoom - 0.8).abs() < 1e-4);
}

#[test]
fn patch_notes_and_api_schema_export_work() {
    let mut state = PlayState::new(PlayStateParams::default());
    let player = vec![
        EditorNotePatch {
            time_ms: 1000.0,
            lane: 0,
            sustain_length_ms: 250.0,
            kind: None,
        },
        EditorNotePatch {
            time_ms: 1500.0,
            lane: 3,
            sustain_length_ms: 0.0,
            kind: Some("alt".to_string()),
        },
    ];
    let (p_cnt, o_cnt) = patch_notes_in_memory(&mut state, Some(&player), Some(&[]));
    assert_eq!(p_cnt, 2);
    assert_eq!(o_cnt, 0);
    assert_eq!(state.player_strumline.notes.len(), 2);

    let schema = build_api_schema_json();
    assert_eq!(schema["protocolVersion"], EDITOR_BRIDGE_PROTOCOL_VERSION);
    assert!(schema["count"].as_u64().unwrap_or(0) > 50);
}

mod menu_automation {
    use serde_json::json;

    use crate::play::editor_bridge::protocol::{EditorEnvelope, EditorRequest};
    use crate::play::editor_bridge::{
        handle_menu_request, parse_menu_screen, request_exit_to_menu,
    };
    use crate::ui::main_menu::{MainMenuState, MainMenuSubScreen};
    use crate::ui::menu_shared::{MenuReturnScreen, MenuSharedState};
    use crate::ui::{ActiveScene, AppScene};

    fn parse(raw: &str) -> EditorRequest {
        serde_json::from_str::<EditorEnvelope>(raw)
            .expect("valid envelope")
            .request
    }

    #[test]
    fn new_requests_parse_from_json_lines() {
        assert!(matches!(
            parse(r#"{"id":1,"method":"exit_to_menu","params":{}}"#),
            EditorRequest::ExitToMenu { screen: None }
        ));
        assert!(matches!(
            parse(r#"{"id":1,"method":"exit_to_menu","params":{"screen":"story"}}"#),
            EditorRequest::ExitToMenu { screen: Some(s) } if s == "story"
        ));
        assert!(matches!(
            parse(r#"{"id":2,"method":"open_menu","params":{"screen":"freeplay"}}"#),
            EditorRequest::OpenMenu { screen } if screen == "freeplay"
        ));
        assert!(matches!(
            parse(r#"{"id":3,"method":"menu_launch","params":{"song_id":"bopeebo"}}"#),
            EditorRequest::MenuLaunch { song_id, difficulty: None, variation: None }
                if song_id == "bopeebo"
        ));
        assert!(matches!(
            parse(
                r#"{"id":5,"method":"preview_freeplay_rank","params":{"song_id":"bopeebo","rank":"great","old_rank":"good"}}"#
            ),
            EditorRequest::PreviewFreeplayRank { song_id, difficulty: None, rank, old_rank: Some(old) }
                if song_id == "bopeebo" && rank == "great" && old == "good"
        ));
        assert!(matches!(
            parse(r#"{"id":4,"method":"mem_report"}"#),
            EditorRequest::MemReport
        ));
        assert!(matches!(
            parse(r#"{"id":5,"method":"trim_heap"}"#),
            EditorRequest::TrimHeap
        ));
        assert!(matches!(
            parse(r#"{"id":6,"method":"play_cutscene","params":{"id":"intro"}}"#),
            EditorRequest::PlayCutscene { id: Some(id), cutscene: None } if id == "intro"
        ));
        assert!(matches!(
            parse(r#"{"id":7,"method":"play_cutscene","params":{"cutscene":{"steps":[]}}}"#),
            EditorRequest::PlayCutscene {
                id: None,
                cutscene: Some(_)
            }
        ));
        assert!(matches!(
            parse(r#"{"id":8,"method":"press_keys","params":{"keys":["ArrowDown","Enter"]}}"#),
            EditorRequest::PressKeys { keys } if keys == ["ArrowDown", "Enter"]
        ));
    }

    #[test]
    fn press_keys_taps_each_key_for_one_frame_in_order() {
        use bevy::input::keyboard::KeyCode;
        use std::sync::Mutex;

        use crate::play::editor_bridge::{BridgeKeyQueue, press_keys_response};

        let queue = Mutex::new(BridgeKeyQueue::default());
        let bad = press_keys_response(Some(1), &queue, &["ArrowDown".into(), "NotAKey".into()]);
        assert!(!bad.ok, "an unknown key name rejects the whole request");
        let ok = press_keys_response(Some(2), &queue, &["ArrowDown".into(), "R".into()]);
        assert!(ok.ok);
        assert_eq!(ok.result, Some(json!({ "queued": 2 })));

        let mut queue = queue.into_inner().expect("queue lock");
        let taps: Vec<_> = std::iter::from_fn(|| queue.next_tap()).collect();
        assert_eq!(
            taps,
            [
                (KeyCode::ArrowDown, true),
                (KeyCode::ArrowDown, false),
                (KeyCode::KeyR, true),
                (KeyCode::KeyR, false),
            ]
        );
    }

    #[test]
    fn menu_screen_names_are_parsed() {
        assert_eq!(
            parse_menu_screen("Freeplay"),
            Some(MainMenuSubScreen::FreeplaySelect)
        );
        assert_eq!(
            parse_menu_screen("story"),
            Some(MainMenuSubScreen::StorySelect)
        );
        assert_eq!(parse_menu_screen("root"), Some(MainMenuSubScreen::Root));
        assert_eq!(
            parse_menu_screen("options"),
            Some(MainMenuSubScreen::Options)
        );
        assert_eq!(
            parse_menu_screen("credits"),
            Some(MainMenuSubScreen::Credits)
        );
        assert_eq!(
            parse_menu_screen("character_select"),
            Some(MainMenuSubScreen::CharacterSelect)
        );
        assert_eq!(parse_menu_screen("merch"), None);
    }

    #[test]
    fn exit_to_menu_overrides_cli_start_and_sets_return_screen() {
        let mut scene = AppScene {
            current: ActiveScene::Play,
            started_from_cli: true,
            ..AppScene::default()
        };
        let resp = request_exit_to_menu(Some(1), &mut scene, None);
        assert!(resp.ok);
        assert!(!scene.started_from_cli);
        assert!(scene.exit_to_menu_requested);
        assert_eq!(scene.return_screen, MenuReturnScreen::FreeplaySelect);

        let mut scene = AppScene::default();
        assert!(request_exit_to_menu(None, &mut scene, Some("story".into())).ok);
        assert_eq!(scene.return_screen, MenuReturnScreen::StorySelect);

        for bad in ["options", "nowhere"] {
            let mut scene = AppScene {
                started_from_cli: true,
                ..AppScene::default()
            };
            let resp = request_exit_to_menu(None, &mut scene, Some(bad.into()));
            assert!(!resp.ok, "{bad}");
            assert!(scene.started_from_cli && !scene.exit_to_menu_requested);
        }
    }

    #[test]
    fn open_menu_from_title_transitions_to_requested_screen() {
        let mut scene = AppScene::default();
        let mut shared = MenuSharedState::default();
        let resp = handle_menu_request(
            Some(1),
            EditorRequest::OpenMenu {
                screen: "freeplay".into(),
            },
            &mut scene,
            None,
            Some(&mut shared),
        );
        assert!(resp.ok, "{:?}", resp.error);
        assert_eq!(shared.pending_scene, Some(ActiveScene::MainMenu));
        assert_eq!(scene.return_screen, MenuReturnScreen::FreeplaySelect);

        // A second request during the fade is rejected instead of stacking transitions.
        let resp = handle_menu_request(
            Some(2),
            EditorRequest::OpenMenu {
                screen: "root".into(),
            },
            &mut scene,
            None,
            Some(&mut shared),
        );
        assert!(!resp.ok);
    }

    #[test]
    fn open_menu_in_active_main_menu_switches_sub_screen() {
        let mut scene = AppScene {
            current: ActiveScene::MainMenu,
            ..AppScene::default()
        };
        let mut menu = MainMenuState {
            active: true,
            ..MainMenuState::default()
        };
        let resp = handle_menu_request(
            None,
            EditorRequest::OpenMenu {
                screen: "options".into(),
            },
            &mut scene,
            Some(&mut menu),
            Some(&mut MenuSharedState::default()),
        );
        assert!(resp.ok);
        assert_eq!(menu.sub_screen, MainMenuSubScreen::Options);
        assert!(menu.overlay_dirty);
    }

    #[test]
    fn open_menu_title_transitions_back_to_title_screen() {
        let mut scene = AppScene {
            current: ActiveScene::MainMenu,
            ..AppScene::default()
        };
        let mut shared = MenuSharedState::default();
        let resp = handle_menu_request(
            Some(10),
            EditorRequest::OpenMenu {
                screen: "title".into(),
            },
            &mut scene,
            None,
            Some(&mut shared),
        );
        assert!(resp.ok, "{:?}", resp.error);
        assert_eq!(shared.pending_scene, Some(ActiveScene::Title));

        // Already transitioning -> rejected.
        let again = handle_menu_request(
            Some(11),
            EditorRequest::OpenMenu {
                screen: "title".into(),
            },
            &mut scene,
            None,
            Some(&mut shared),
        );
        assert!(!again.ok);

        // Already on Title -> succeeds without queueing a transition.
        let mut title = AppScene::default();
        let mut idle_shared = MenuSharedState::default();
        let noop = handle_menu_request(
            Some(12),
            EditorRequest::OpenMenu {
                screen: "title".into(),
            },
            &mut title,
            None,
            Some(&mut idle_shared),
        );
        assert!(noop.ok);
        assert_eq!(idle_shared.pending_scene, None);
    }

    #[test]
    fn menu_launch_uses_the_freeplay_launch_path() {
        let mut scene = AppScene {
            current: ActiveScene::MainMenu,
            ..AppScene::default()
        };
        let mut shared = MenuSharedState::default();
        let resp = handle_menu_request(
            Some(9),
            EditorRequest::MenuLaunch {
                song_id: "bopeebo".into(),
                difficulty: Some("easy".into()),
                variation: None,
            },
            &mut scene,
            None,
            Some(&mut shared),
        );
        assert!(resp.ok, "{:?}", resp.error);
        assert_eq!(
            resp.result.as_ref().map(|r| r["songId"].clone()),
            Some(json!("bopeebo"))
        );
        let launch = scene.pending_launch.as_ref().expect("launch queued");
        assert_eq!(launch.song_id, "bopeebo");
        assert_eq!(launch.difficulty, "easy");
        assert_eq!(launch.variation, crate::utils::constants::DEFAULT_VARIATION);
        assert!(!launch.story_mode);
        assert_eq!(scene.return_screen, MenuReturnScreen::FreeplaySelect);
        assert_eq!(shared.pending_scene, Some(ActiveScene::Play));

        // Not from the title screen, not twice, and not with an empty id.
        let mut title = AppScene::default();
        let req = || EditorRequest::MenuLaunch {
            song_id: "bopeebo".into(),
            difficulty: None,
            variation: None,
        };
        assert!(
            !handle_menu_request(
                None,
                req(),
                &mut title,
                None,
                Some(&mut MenuSharedState::default())
            )
            .ok
        );
        assert!(!handle_menu_request(None, req(), &mut scene, None, Some(&mut shared)).ok);
        let mut menu_scene = AppScene {
            current: ActiveScene::MainMenu,
            ..AppScene::default()
        };
        let empty = EditorRequest::MenuLaunch {
            song_id: "  ".into(),
            difficulty: None,
            variation: None,
        };
        assert!(
            !handle_menu_request(
                None,
                empty,
                &mut menu_scene,
                None,
                Some(&mut MenuSharedState::default())
            )
            .ok
        );
    }

    #[test]
    fn play_only_requests_are_rejected_in_menus() {
        let mut scene = AppScene {
            current: ActiveScene::MainMenu,
            ..AppScene::default()
        };
        let resp = handle_menu_request(
            Some(3),
            EditorRequest::Seek { time_ms: 10.0 },
            &mut scene,
            None,
            None,
        );
        assert!(!resp.ok);
        assert!(resp.error.as_deref().is_some_and(|e| e.contains("'seek'")));

        let state = handle_menu_request(Some(4), EditorRequest::GetState, &mut scene, None, None);
        assert!(state.ok);
        let result = state.result.expect("state");
        assert_eq!(result["scene"], "MainMenu");
        assert_eq!(result["menuActive"], false);
    }
}
