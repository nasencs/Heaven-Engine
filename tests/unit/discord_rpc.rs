use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::core::discord_rpc::{
    DEFAULT_DISCORD_APP_ID, DEFAULT_LARGE_IMAGE_KEY, DiscordActivity, DiscordActivityType,
    DiscordRpcState, IPC_OP_FRAME, IPC_OP_HANDSHAKE, build_automatic_activity,
    build_handshake_payload, build_set_activity_payload, decode_ipc_frame, default_vslice_album_id,
    encode_ipc_frame, is_valid_discord_app_id, resolve_discord_app_id_with, resolve_song_album_rpc,
    unix_ipc_candidate_paths,
};
use crate::mods::ModRegistry;
use crate::play::scene::PlayState;
use crate::play::types::{PauseMode, PlayPhase, PlayStateParams, SongChart};
use crate::scripting::api::ScriptCommand;
use crate::ui::main_menu::{MainMenuState, MainMenuSubScreen};
use crate::ui::{ActiveScene, AppScene};

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn unique_temp_dir(label: &str) -> PathBuf {
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "heaven_discord_rpc_{label}_{}_{seq}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn ipc_frame_encode_decode_round_trips_and_rejects_incomplete_frames() {
    let handshake = build_handshake_payload(DEFAULT_DISCORD_APP_ID);
    let encoded = encode_ipc_frame(IPC_OP_HANDSHAKE, &handshake);
    let (op, decoded, consumed) = decode_ipc_frame(&encoded).unwrap();
    assert_eq!(op, IPC_OP_HANDSHAKE);
    assert_eq!(decoded, handshake);
    assert_eq!(consumed, encoded.len());

    // Truncated header or body returns None safely.
    assert!(decode_ipc_frame(&encoded[..4]).is_none());
    assert!(decode_ipc_frame(&encoded[..encoded.len() - 1]).is_none());

    // SET_ACTIVITY payload encodes expected Discord RPC fields.
    let act = DiscordActivity {
        activity_type: DiscordActivityType::Listening,
        details: Some("Blammed (Hard)".to_string()),
        state: Some("Kawai Sprite · Playing".to_string()),
        large_image: Some("volume1".to_string()),
        large_text: Some("Volume 1".to_string()),
        small_image: Some(DEFAULT_LARGE_IMAGE_KEY.to_string()),
        small_text: Some("Heaven Engine".to_string()),
        start_timestamp_s: Some(1_700_000_030),
        end_timestamp_s: Some(1_700_000_120),
    };
    let payload = build_set_activity_payload(4242, "heaven-1", Some(&act));
    let frame = encode_ipc_frame(IPC_OP_FRAME, &payload);
    let (op2, val2, _) = decode_ipc_frame(&frame).unwrap();
    assert_eq!(op2, IPC_OP_FRAME);
    assert_eq!(val2["cmd"], "SET_ACTIVITY");
    assert_eq!(val2["args"]["pid"], 4242);
    assert_eq!(val2["args"]["activity"]["type"], 2);
    assert_eq!(val2["args"]["activity"]["details"], "Blammed (Hard)");
    assert_eq!(val2["args"]["activity"]["state"], "Kawai Sprite · Playing");
    assert_eq!(
        val2["args"]["activity"]["timestamps"]["start"],
        1_700_000_030
    );
    assert_eq!(val2["args"]["activity"]["timestamps"]["end"], 1_700_000_120);
    assert_eq!(val2["args"]["activity"]["assets"]["large_image"], "volume1");
    assert_eq!(
        val2["args"]["activity"]["assets"]["small_image"],
        DEFAULT_LARGE_IMAGE_KEY
    );
}

#[test]
fn unix_ipc_candidates_cover_native_flatpak_snap_and_tmp() {
    let paths = unix_ipc_candidate_paths(Some("/run/user/1000"), Some("/var/tmp"));
    assert!(paths.contains(&PathBuf::from("/run/user/1000/discord-ipc-0")));
    assert!(paths.contains(&PathBuf::from(
        "/run/user/1000/app/com.discordapp.Discord/discord-ipc-0"
    )));
    assert!(paths.contains(&PathBuf::from("/run/user/1000/snap.discord/discord-ipc-0")));
    assert!(paths.contains(&PathBuf::from("/var/tmp/discord-ipc-9")));
    assert!(paths.contains(&PathBuf::from("/tmp/discord-ipc-0")));
}

#[test]
fn app_id_resolution_prefers_env_then_highest_priority_mod_then_default() {
    assert_eq!(DEFAULT_DISCORD_APP_ID, "1583292366025138339");
    assert!(is_valid_discord_app_id(DEFAULT_DISCORD_APP_ID));
    assert!(!is_valid_discord_app_id(""));
    assert!(!is_valid_discord_app_id("not-a-snowflake"));

    let root = unique_temp_dir("app_id");
    let assets = root.join("assets");
    let mods = root.join("mods");
    fs::create_dir_all(&assets).unwrap();
    fs::create_dir_all(mods.join("low-mod")).unwrap();
    fs::create_dir_all(mods.join("high-mod")).unwrap();
    fs::create_dir_all(mods.join("invalid-mod")).unwrap();

    fs::write(
        mods.join("low-mod/mod.toml"),
        "id = \"low-mod\"\npriority = 10\ndiscord_app_id = \"111111111111111111\"\n",
    )
    .unwrap();
    fs::write(
        mods.join("high-mod/mod.toml"),
        "id = \"high-mod\"\npriority = 50\ndiscord_app_id = \"222222222222222222\"\n",
    )
    .unwrap();
    fs::write(
        mods.join("invalid-mod/mod.toml"),
        "id = \"invalid-mod\"\npriority = 99\ndiscord_app_id = \"bad-id\"\n",
    )
    .unwrap();

    let reg = ModRegistry::discover(assets, mods);
    // Highest-priority mod with a valid snowflake wins when no env override is set.
    assert_eq!(
        resolve_discord_app_id_with(Some(&reg), None),
        "222222222222222222"
    );
    // Env override takes precedence over mods.
    assert_eq!(
        resolve_discord_app_id_with(Some(&reg), Some("999999999999999999")),
        "999999999999999999"
    );
    // Invalid env override falls back to mod, then default when no mods declare one.
    assert_eq!(
        resolve_discord_app_id_with(Some(&reg), Some("abc")),
        "222222222222222222"
    );
    assert_eq!(
        resolve_discord_app_id_with(None, None),
        DEFAULT_DISCORD_APP_ID
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn automatic_activity_formats_menus_and_gameplay_listening_progress_bar() {
    let mut scene = AppScene {
        current: ActiveScene::Title,
        ..AppScene::default()
    };
    let title = build_automatic_activity(&scene, None, None, None, None, 1_000);
    assert_eq!(title.activity_type, DiscordActivityType::Playing);
    assert_eq!(title.details.as_deref(), Some("In Title Screen"));

    scene.current = ActiveScene::MainMenu;
    let menu = MainMenuState {
        sub_screen: MainMenuSubScreen::FreeplaySelect,
        ..MainMenuState::default()
    };
    let fp = build_automatic_activity(&scene, Some(&menu), None, None, None, 1_000);
    assert_eq!(fp.details.as_deref(), Some("Browsing Freeplay"));

    scene.current = ActiveScene::Play;
    let chart = SongChart {
        song_id: "blammed".to_string(),
        song_name: "Blammed".to_string(),
        difficulty: "hard".to_string(),
        credits: vec!["Artist: Kawai Sprite".to_string()],
        length_ms: 90_000.0,
        ..SongChart::default()
    };
    let mut play = PlayState::new(PlayStateParams {
        chart,
        ..PlayStateParams::default()
    });
    play.phase = PlayPhase::Playing;
    play.conductor.song_position_ms = 30_000.0;

    let playing = build_automatic_activity(&scene, None, Some(&play), None, None, 1_000);
    assert_eq!(playing.activity_type, DiscordActivityType::Listening);
    assert_eq!(playing.details.as_deref(), Some("Blammed (Hard)"));
    assert_eq!(playing.state.as_deref(), Some("Kawai Sprite · Playing"));
    assert_eq!(playing.large_image.as_deref(), Some("volume1"));
    assert_eq!(
        playing.small_image.as_deref(),
        Some(DEFAULT_LARGE_IMAGE_KEY)
    );
    // Spotify-style progress bar requires both start (now - elapsed) and end (now + remaining).
    assert_eq!(playing.start_timestamp_s, Some(970));
    assert_eq!(playing.end_timestamp_s, Some(1_060));

    // Paused clears timestamps and switches back to Playing so the progress bar stops.
    play.phase = PlayPhase::Paused(PauseMode::Standard);
    let paused = build_automatic_activity(&scene, None, Some(&play), None, None, 1_000);
    assert_eq!(paused.activity_type, DiscordActivityType::Playing);
    assert_eq!(paused.state.as_deref(), Some("Kawai Sprite · Paused"));
    assert_eq!(paused.start_timestamp_s, None);
    assert_eq!(paused.end_timestamp_s, None);
}

#[test]
fn album_resolution_supports_vslice_defaults_album_json_and_mod_https_cover() {
    assert_eq!(
        default_vslice_album_id("bopeebo", "hard", "default"),
        Some("volume1")
    );
    assert_eq!(
        default_vslice_album_id("roses", "hard", "default"),
        Some("volume2")
    );
    assert_eq!(
        default_vslice_album_id("darnell", "hard", "default"),
        Some("volume3")
    );
    assert_eq!(
        default_vslice_album_id("bopeebo", "erect", "default"),
        Some("volume4")
    );
    assert_eq!(
        default_vslice_album_id("bopeebo", "pico-hard", "pico"),
        Some("expansion1")
    );
    assert_eq!(
        default_vslice_album_id("spaghetti", "hard", "default"),
        Some("spaghetti")
    );

    // Mod album JSON with custom name, artists and external HTTPS cover URL.
    let root = unique_temp_dir("album_json");
    let assets = root.join("assets");
    let mods = root.join("mods");
    fs::create_dir_all(&assets).unwrap();
    fs::create_dir_all(mods.join("cool-mod/ui/freeplay/albums")).unwrap();
    fs::write(
        mods.join("cool-mod/mod.toml"),
        "id = \"cool-mod\"\ntitle = \"Cool Mod\"\n",
    )
    .unwrap();
    fs::write(
        mods.join("cool-mod/ui/freeplay/albums/cool-ost.json"),
        r#"{
            "name": "Cool Mod OST",
            "artists": ["Mod Composer"],
            "discordCoverUrl": "https://example.com/cool-ost.png"
        }"#,
    )
    .unwrap();

    let reg = ModRegistry::discover(assets, mods);
    let chart = SongChart {
        song_id: "cool-song".to_string(),
        song_name: "Cool Song".to_string(),
        album: Some("cool-ost".to_string()),
        ..SongChart::default()
    };
    let resolved = resolve_song_album_rpc(&chart, "hard", "default", Some(&reg)).unwrap();
    assert_eq!(resolved.large_image, "https://example.com/cool-ost.png");
    assert_eq!(resolved.large_text, "Cool Mod OST");
    assert_eq!(resolved.artists, vec!["Mod Composer".to_string()]);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn script_commands_set_and_clear_discord_presence_override() {
    let mut rpc = DiscordRpcState::inactive();
    assert!(rpc.script_override().is_none());

    let set = ScriptCommand::SetDiscordPresence {
        details: "Fighting Boss".to_string(),
        state: "Phase 2".to_string(),
        large_image: Some("boss_icon".to_string()),
        large_text: Some("My Mod".to_string()),
        small_image: Some("phase2".to_string()),
        small_text: Some("Enraged".to_string()),
    };
    assert!(rpc.apply_script_command(&set, ActiveScene::Play));
    let cur = rpc.script_override().unwrap();
    assert_eq!(cur.details.as_deref(), Some("Fighting Boss"));
    assert_eq!(cur.state.as_deref(), Some("Phase 2"));
    assert_eq!(cur.large_image.as_deref(), Some("boss_icon"));
    assert_eq!(cur.small_text.as_deref(), Some("Enraged"));

    assert!(rpc.apply_script_command(&ScriptCommand::ClearDiscordPresence, ActiveScene::Play));
    assert!(rpc.script_override().is_none());
}
