pub mod protocol;

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use bevy::prelude::*;
use serde_json::{Value, json};

use crate::mods::scripting::{ScriptHost, collect_api_entries};
use crate::play::camera::events::parse_raw_song_event;
use crate::play::characters::{CharacterActor, CharacterRole};
use crate::play::notes::data::{NoteSprite, SongNoteData};
use crate::play::plugin::{PendingSongReload, PendingSongSeek};
use crate::play::scene::PlayState;
use crate::play::stage::StagePropVisual;
use crate::play::stage::paths::parse_hex_color;
use crate::play::types::{PauseMode, PlayPhase};
use crate::ui::main_menu::{MainMenuState, MainMenuSubScreen};
use crate::ui::menu_shared::{MenuReturnScreen, MenuSharedState, PendingSongLaunch};
use crate::ui::{ActiveScene, AppScene};
use crate::utils::constants::{DEFAULT_DIFFICULTY, DEFAULT_VARIATION};
use crate::utils::mem_report::MemCounters;

use protocol::{
    EDITOR_BRIDGE_PROTOCOL_VERSION, EditorEnvelope, EditorEventPatch, EditorNotePatch,
    EditorRequest, EditorResponse, EditorTelemetryEvent,
};

struct IncomingBridgeMsg {
    envelope: EditorEnvelope,
    reply_tx: Sender<String>,
}

/// Localhost TCP JSON-Lines IPC bridge for external standalone editors (e.g. Heaven Composer).
///
/// Only initialized when `--editor-bridge <port>` is passed on the CLI; zero overhead otherwise.
#[derive(Resource)]
pub struct EditorBridgeResource {
    pub port: u16,
    rx: Mutex<Receiver<IncomingBridgeMsg>>,
    telemetry_clients: Arc<Mutex<Vec<Sender<String>>>>,
    stop_flag: Arc<AtomicBool>,
    accept_thread: Option<JoinHandle<()>>,
    telemetry_accum_s: f32,
    last_error_counts: (usize, usize),
    start_paused_applied: bool,
    start_paused: bool,
    key_queue: Mutex<BridgeKeyQueue>,
}

impl Drop for EditorBridgeResource {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Release);
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        if let Some(handle) = self.accept_thread.take() {
            let _ = handle.join();
        }
    }
}

impl EditorBridgeResource {
    pub fn start(port: u16, start_paused: bool) -> Result<Self, String> {
        let listener = TcpListener::bind(("127.0.0.1", port))
            .map_err(|e| format!("failed to bind editor bridge on 127.0.0.1:{port}: {e}"))?;
        let _ = listener.set_nonblocking(true);

        let (tx, rx) = mpsc::channel::<IncomingBridgeMsg>();
        let telemetry_clients: Arc<Mutex<Vec<Sender<String>>>> = Arc::new(Mutex::new(Vec::new()));
        let stop_flag = Arc::new(AtomicBool::new(false));

        let stop_clone = Arc::clone(&stop_flag);
        let clients_clone = Arc::clone(&telemetry_clients);
        let handle = thread::Builder::new()
            .name("heaven-editor-bridge".into())
            .spawn(move || {
                run_accept_loop(listener, tx, clients_clone, stop_clone);
            })
            .map_err(|e| format!("failed to spawn editor bridge thread: {e}"))?;

        info!(
            "[EditorBridge] Listening on 127.0.0.1:{port} (protocol {EDITOR_BRIDGE_PROTOCOL_VERSION})"
        );

        Ok(Self {
            port,
            rx: Mutex::new(rx),
            telemetry_clients,
            stop_flag,
            accept_thread: Some(handle),
            telemetry_accum_s: 0.0,
            last_error_counts: (0, 0),
            start_paused_applied: false,
            start_paused,
            key_queue: Mutex::new(BridgeKeyQueue::default()),
        })
    }

    fn broadcast_telemetry(&self, event: &str, data: Value) {
        let Ok(line) = serde_json::to_string(&EditorTelemetryEvent {
            event: event.to_string(),
            data,
        }) else {
            return;
        };
        if let Ok(mut clients) = self.telemetry_clients.lock() {
            clients.retain(|tx| tx.send(line.clone()).is_ok());
        }
    }
}

fn run_accept_loop(
    listener: TcpListener,
    cmd_tx: Sender<IncomingBridgeMsg>,
    telemetry_clients: Arc<Mutex<Vec<Sender<String>>>>,
    stop: Arc<AtomicBool>,
) {
    while !stop.load(Ordering::Acquire) {
        match listener.accept() {
            Ok((stream, _addr)) => {
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_nodelay(true);
                let Ok(write_stream) = stream.try_clone() else {
                    continue;
                };
                let (out_tx, out_rx) = mpsc::channel::<String>();
                if let Ok(mut clients) = telemetry_clients.lock() {
                    clients.push(out_tx.clone());
                }

                // Writer thread for responses & telemetry lines
                let _ = thread::Builder::new()
                    .name("heaven-editor-writer".into())
                    .spawn(move || {
                        let mut writer = write_stream;
                        while let Ok(line) = out_rx.recv() {
                            if writeln!(writer, "{line}").is_err() || writer.flush().is_err() {
                                break;
                            }
                        }
                    });

                // Reader thread for incoming JSON-Lines requests
                let req_tx = cmd_tx.clone();
                let reply_tx = out_tx;
                let _ = thread::Builder::new()
                    .name("heaven-editor-reader".into())
                    .spawn(move || {
                        let reader = BufReader::new(stream);
                        for line in reader.lines() {
                            let Ok(raw) = line else {
                                break;
                            };
                            let trimmed = raw.trim();
                            if trimmed.is_empty() {
                                continue;
                            }
                            match serde_json::from_str::<EditorEnvelope>(trimmed) {
                                Ok(envelope) => {
                                    if req_tx
                                        .send(IncomingBridgeMsg {
                                            envelope,
                                            reply_tx: reply_tx.clone(),
                                        })
                                        .is_err()
                                    {
                                        break;
                                    }
                                }
                                Err(err) => {
                                    let resp =
                                        EditorResponse::err(None, format!("invalid json: {err}"));
                                    if let Ok(s) = serde_json::to_string(&resp) {
                                        let _ = reply_tx.send(s);
                                    }
                                }
                            }
                        }
                    });
            }
            Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(12));
            }
            Err(_) => {
                thread::sleep(Duration::from_millis(25));
            }
        }
    }
}

/// Builds a JSON description of all registered Heaven scripting API bindings for external editor autocomplete.
pub fn build_api_schema_json() -> Value {
    let entries: Vec<Value> = collect_api_entries()
        .into_iter()
        .map(|entry| {
            json!({
                "names": entry.names,
                "arities": entry.arities,
            })
        })
        .collect();
    json!({
        "protocolVersion": EDITOR_BRIDGE_PROTOCOL_VERSION,
        "count": entries.len(),
        "entries": entries,
    })
}

/// Deterministically seeks `PlayState` to `target_ms`, resetting camera and replaying song events
/// chronologically when scrubbing backwards so camera zoom/focus match the target timestamp.
pub fn apply_editor_deterministic_seek(state: &mut PlayState, target_ms: f64) {
    let clamped = target_ms.max(0.0);
    let prev_pos = state.conductor.song_position_ms;
    state.starting_song = false;
    state.is_in_countdown = false;
    state.countdown_paused = false;
    if state.phase == PlayPhase::Countdown {
        state.phase = PlayPhase::Playing;
    }

    if clamped < prev_pos {
        state.reset_camera(true, true, true);
        for ev in &mut state.song_events {
            ev.triggered = false;
        }
    }

    state.conductor.update(clamped);
    state.last_raw_audio_ms = None;
    state.process_song_events();

    // Snap active camera tweens when scrubbing backwards so static frames match target values cleanly.
    if clamped < prev_pos {
        if let Some(tw) = state.camera.zoom_tween.take() {
            state.camera.current_zoom = tw.target;
        }
        if let Some(tw) = state.camera.follow_x_tween.take() {
            state.camera.follow_point[0] = tw.target;
        }
        if let Some(tw) = state.camera.follow_y_tween.take() {
            state.camera.follow_point[1] = tw.target;
        }
    }

    state.player_strumline.seek_to(clamped);
    state.opponent_strumline.seek_to(clamped);
}

/// Replaces `PlayState` song events in memory and immediately rebuilds `ScrollVelocityTimeline`.
pub fn patch_events_in_memory(state: &mut PlayState, patches: &[EditorEventPatch]) -> usize {
    let mut next_events: Vec<_> = patches
        .iter()
        .map(|p| parse_raw_song_event(p.time_ms, p.kind.clone(), p.value.clone()))
        .collect();
    next_events.sort_by(|a, b| a.time_ms.total_cmp(&b.time_ms));
    let count = next_events.len();
    state.song_events = next_events;
    state.rebuild_scroll_velocities();
    let cur_ms = state.conductor.song_position_ms;
    apply_editor_deterministic_seek(state, cur_ms);
    count
}

/// Replaces player and/or opponent strumline notes in memory for instant editor preview.
pub fn patch_notes_in_memory(
    state: &mut PlayState,
    player_notes: Option<&[EditorNotePatch]>,
    opponent_notes: Option<&[EditorNotePatch]>,
) -> (usize, usize) {
    let mut next_id: usize = 1;
    let convert = |list: &[EditorNotePatch], id_gen: &mut usize| -> Vec<NoteSprite> {
        let mut out: Vec<NoteSprite> = list
            .iter()
            .filter_map(|p| {
                let id = *id_gen;
                *id_gen += 1;
                NoteSprite::from_data(SongNoteData {
                    id,
                    time_ms: p.time_ms,
                    direction: usize::from(p.lane),
                    sustain_length_ms: p.sustain_length_ms.max(0.0),
                    kind: p.kind.clone(),
                    low_priority: false,
                    scoreable: true,
                    params: None,
                })
            })
            .collect();
        out.sort_by(|a, b| a.data.time_ms.total_cmp(&b.data.time_ms));
        out
    };

    let p_count = if let Some(p_list) = player_notes {
        let sprites = convert(p_list, &mut next_id);
        let len = sprites.len();
        state.player_strumline.clean();
        state.player_strumline.notes = sprites;
        state
            .player_strumline
            .seek_to(state.conductor.song_position_ms);
        len
    } else {
        state.player_strumline.notes.len()
    };

    let o_count = if let Some(o_list) = opponent_notes {
        let sprites = convert(o_list, &mut next_id);
        let len = sprites.len();
        state.opponent_strumline.clean();
        state.opponent_strumline.notes = sprites;
        state
            .opponent_strumline
            .seek_to(state.conductor.song_position_ms);
        len
    } else {
        state.opponent_strumline.notes.len()
    };

    (p_count, o_count)
}

fn state_snapshot_json(state: &PlayState) -> Value {
    json!({
        "protocolVersion": EDITOR_BRIDGE_PROTOCOL_VERSION,
        "scene": "Play",
        "songId": state.chart.song_id,
        "songName": state.chart.song_name,
        "difficulty": state.current_difficulty,
        "variation": state.current_variation,
        "bpm": state.conductor.bpm(),
        "timeMs": state.conductor.song_position_ms,
        "beat": state.conductor.current_beat,
        "step": state.conductor.current_step,
        "phase": format!("{:?}", state.phase),
        "paused": matches!(state.phase, PlayPhase::Paused(_)),
        "botplay": state.is_bot_play_mode,
        "practice": state.is_practice_mode,
        "playbackRate": state.playback_rate,
        "camera": {
            "x": state.camera.follow_point[0],
            "y": state.camera.follow_point[1],
            "zoom": state.camera.current_zoom,
            "stageZoom": state.camera.stage_zoom,
        },
        "noteCounts": {
            "player": state.player_strumline.notes.len(),
            "opponent": state.opponent_strumline.notes.len(),
        },
        "eventCount": state.song_events.len(),
    })
}

fn diagnostics_json(host: &ScriptHost) -> Value {
    json!({
        "compileErrors": host.compile_errors,
        "runtimeErrors": host.runtime_errors,
    })
}

#[allow(clippy::too_many_arguments)]
pub fn tick_editor_bridge_system(
    mut commands: Commands,
    time: Res<Time>,
    bridge_opt: Option<ResMut<EditorBridgeResource>>,
    mut state: ResMut<PlayState>,
    mut pending_reload: ResMut<PendingSongReload>,
    mut pending_seek: ResMut<PendingSongSeek>,
    mut script_host: ResMut<ScriptHost>,
    mut props_q: Query<(&mut StagePropVisual, &mut Sprite)>,
    mut actors_q: Query<&mut CharacterActor>,
    mut app_scene: ResMut<AppScene>,
    mem: MemCounters,
) {
    let Some(mut bridge) = bridge_opt else {
        return;
    };

    if bridge.start_paused
        && !bridge.start_paused_applied
        && matches!(state.phase, PlayPhase::Countdown | PlayPhase::Playing)
    {
        bridge.start_paused_applied = true;
        state.pause(PauseMode::Charting);
    }

    let mut pending = Vec::new();
    if let Ok(rx) = bridge.rx.lock() {
        while let Ok(msg) = rx.try_recv() {
            pending.push(msg);
        }
    }

    for msg in pending {
        let id = msg.envelope.id;
        let resp = match msg.envelope.request {
            EditorRequest::ExitToMenu { screen } => {
                request_exit_to_menu(id, &mut app_scene, screen)
            }
            EditorRequest::MemReport => mem_report_response(id, &mem),
            EditorRequest::TrimHeap => trim_heap_response(id),
            EditorRequest::Screenshot { path } => screenshot_response(id, &mut commands, &path),
            EditorRequest::PressKeys { keys } => press_keys_response(id, &bridge.key_queue, &keys),
            EditorRequest::OpenMenu { .. }
            | EditorRequest::MenuLaunch { .. }
            | EditorRequest::PreviewFreeplayRank { .. } => EditorResponse::err(
                id,
                "this request needs the title or main menu; send exit_to_menu first",
            ),
            request => handle_editor_request(
                id,
                request,
                &mut state,
                &mut pending_reload,
                &mut pending_seek,
                &mut script_host,
                &mut props_q,
                &mut actors_q,
            ),
        };
        if let Ok(line) = serde_json::to_string(&resp) {
            let _ = msg.reply_tx.send(line);
        }
    }

    // Push script diagnostics whenever error counts change
    let err_counts = (
        script_host.compile_errors.len(),
        script_host.runtime_errors.len(),
    );
    if err_counts != bridge.last_error_counts {
        bridge.last_error_counts = err_counts;
        bridge.broadcast_telemetry("script_diagnostics", diagnostics_json(&script_host));
    }

    // Push playback telemetry at ~30 Hz
    bridge.telemetry_accum_s += time.delta_secs();
    if bridge.telemetry_accum_s >= (1.0 / 30.0) {
        bridge.telemetry_accum_s = 0.0;
        bridge.broadcast_telemetry("playback_state", state_snapshot_json(&state));
    }
}

#[allow(clippy::too_many_arguments)]
fn handle_editor_request(
    id: Option<u64>,
    req: EditorRequest,
    state: &mut PlayState,
    pending_reload: &mut PendingSongReload,
    pending_seek: &mut PendingSongSeek,
    script_host: &mut ScriptHost,
    props_q: &mut Query<(&mut StagePropVisual, &mut Sprite)>,
    actors_q: &mut Query<&mut CharacterActor>,
) -> EditorResponse {
    match req {
        EditorRequest::Ping => EditorResponse::ok(
            id,
            json!({ "pong": true, "protocolVersion": EDITOR_BRIDGE_PROTOCOL_VERSION }),
        ),
        EditorRequest::GetState => EditorResponse::ok(id, state_snapshot_json(state)),
        EditorRequest::GetApiSchema => EditorResponse::ok(id, build_api_schema_json()),
        EditorRequest::LoadSong {
            song_id,
            difficulty,
            variation,
            paused,
        } => {
            pending_reload.request = Some((song_id, difficulty, variation));
            EditorResponse::ok(id, json!({ "queued": true, "paused": paused }))
        }
        EditorRequest::Seek { time_ms } => {
            apply_editor_deterministic_seek(state, time_ms);
            pending_seek.0 = Some(time_ms.max(0.0));
            EditorResponse::ok(id, json!({ "timeMs": time_ms.max(0.0) }))
        }
        EditorRequest::SetPaused { paused } => {
            if paused {
                state.pause(PauseMode::Charting);
            } else {
                state.resume();
            }
            EditorResponse::ok(
                id,
                json!({ "paused": matches!(state.phase, PlayPhase::Paused(_)) }),
            )
        }
        EditorRequest::SetPlaybackRate { rate } => {
            if rate.is_finite() && rate > 0.0 {
                state.playback_rate = rate.clamp(0.1, 10.0);
                state.player_rate_changed = (state.playback_rate - 1.0).abs() > 1e-6;
                EditorResponse::ok(id, json!({ "playbackRate": state.playback_rate }))
            } else {
                EditorResponse::err(id, "playback rate must be positive and finite")
            }
        }
        EditorRequest::SetBotplay { enabled } => {
            state.is_bot_play_mode = enabled;
            EditorResponse::ok(id, json!({ "botplay": state.is_bot_play_mode }))
        }
        EditorRequest::SetPractice { enabled } => {
            state.is_practice_mode = enabled;
            EditorResponse::ok(id, json!({ "practice": state.is_practice_mode }))
        }
        EditorRequest::PatchNotes {
            player_notes,
            opponent_notes,
        } => {
            let (p, o) =
                patch_notes_in_memory(state, player_notes.as_deref(), opponent_notes.as_deref());
            EditorResponse::ok(id, json!({ "player": p, "opponent": o }))
        }
        EditorRequest::PatchEvents { events } => {
            let count = patch_events_in_memory(state, &events);
            EditorResponse::ok(id, json!({ "eventCount": count }))
        }
        EditorRequest::PatchStageProp {
            name,
            position,
            scale,
            visible,
            opacity,
            color,
            layer,
        } => {
            let mut updated = 0usize;
            for (mut vis, mut sprite) in props_q.iter_mut() {
                if vis.name == name {
                    if let Some(pos) = position {
                        vis.base_position = pos;
                    }
                    if let Some(sc) = scale {
                        vis.base_scale = sc;
                    }
                    if let Some(v) = visible {
                        vis.visible = v;
                    }
                    if let Some(a) = opacity {
                        sprite.color = sprite.color.with_alpha(a.clamp(0.0, 1.0));
                    }
                    if let Some(ref hex) = color {
                        let a = sprite.color.alpha();
                        sprite.color = parse_hex_color(hex).with_alpha(a);
                    }
                    if let Some(z) = layer {
                        vis.z_layer = z;
                    }
                    updated += 1;
                }
            }
            EditorResponse::ok(id, json!({ "updated": updated }))
        }
        EditorRequest::PatchCharacterSlot {
            role,
            position,
            camera_offset,
            scale,
        } => {
            let target_role = match role.trim().to_ascii_lowercase().as_str() {
                "player" | "bf" | "boyfriend" => Some(CharacterRole::Player),
                "opponent" | "dad" => Some(CharacterRole::Opponent),
                "spectator" | "gf" | "girlfriend" => Some(CharacterRole::Spectator),
                _ => None,
            };
            let Some(target_role) = target_role else {
                return EditorResponse::err(id, format!("unknown character role '{role}'"));
            };
            let mut updated = 0usize;
            for mut actor in actors_q.iter_mut() {
                if actor.mirror_of.is_none() && actor.role == target_role {
                    if let Some(pos) = position {
                        actor.slot.position = pos;
                    }
                    if let Some(cam) = camera_offset {
                        actor.slot.camera_offset = cam;
                    }
                    if let Some(sc) = scale {
                        actor.slot.scale = sc;
                    }
                    updated += 1;
                }
            }
            EditorResponse::ok(id, json!({ "updated": updated }))
        }
        EditorRequest::ReloadScript {
            id: script_id,
            source,
        } => {
            let lang = if script_id.ends_with(".lua") {
                "lua"
            } else {
                "rhai"
            };
            let src = crate::mods::scripting::ScriptSource {
                id: script_id.clone(),
                mod_id: "editor".to_string(),
                name: script_id.clone(),
                scope: crate::mods::ScriptScope::Global,
                priority: 100,
                path: None,
                code: source,
            };
            match script_host.load_source(lang, src) {
                Ok(()) => EditorResponse::ok(
                    id,
                    json!({ "reloaded": script_id, "diagnostics": diagnostics_json(script_host) }),
                ),
                Err(err) => EditorResponse::err(id, format!("script compile error: {err}")),
            }
        }
        EditorRequest::PlayCutscene {
            id: cut_id,
            cutscene,
        } => {
            use crate::play::cutscene::timeline::{CutsceneOrigin, CutsceneSource, parse_cutscene};
            let source = match (cut_id, cutscene) {
                (_, Some(value)) => {
                    let name = value
                        .get("id")
                        .and_then(Value::as_str)
                        .unwrap_or("editor")
                        .to_string();
                    match parse_cutscene(&name, &value) {
                        Ok(c) => CutsceneSource::Ready(std::sync::Arc::new(c)),
                        Err(err) => return EditorResponse::err(id, err.to_string()),
                    }
                }
                (Some(cut_id), None) if !cut_id.trim().is_empty() => {
                    CutsceneSource::Id(cut_id.trim().to_string())
                }
                _ => return EditorResponse::err(id, "play_cutscene needs 'id' or 'cutscene'"),
            };
            if matches!(state.phase, PlayPhase::Paused(_)) {
                state.resume();
            }
            state.cutscenes.request(source, CutsceneOrigin::Other);
            EditorResponse::ok(id, json!({ "queued": true }))
        }
        EditorRequest::StartPlaytest {
            from_ms,
            botplay,
            practice,
        } => {
            state.is_bot_play_mode = botplay;
            state.is_practice_mode = practice;
            if matches!(state.phase, PlayPhase::Paused(_)) {
                state.resume();
            }
            apply_editor_deterministic_seek(state, from_ms);
            pending_seek.0 = Some(from_ms.max(0.0));
            EditorResponse::ok(
                id,
                json!({ "playing": true, "fromMs": from_ms.max(0.0), "botplay": botplay, "practice": practice }),
            )
        }
        EditorRequest::ExitToMenu { .. }
        | EditorRequest::OpenMenu { .. }
        | EditorRequest::MenuLaunch { .. }
        | EditorRequest::PreviewFreeplayRank { .. }
        | EditorRequest::MemReport
        | EditorRequest::TrimHeap
        | EditorRequest::Screenshot { .. }
        | EditorRequest::PressKeys { .. } => {
            EditorResponse::err(id, "request is handled by the scene dispatcher")
        }
    }
}

fn mem_report_response(id: Option<u64>, mem: &MemCounters) -> EditorResponse {
    match serde_json::to_value(mem.snapshot(true)) {
        Ok(value) => EditorResponse::ok(id, value),
        Err(err) => EditorResponse::err(id, format!("failed to serialize memory report: {err}")),
    }
}

/// Queues a PNG capture of the primary window.
/// Keys queued by `press_keys`, tapped one per frame by [`tap_bridge_keys_system`].
#[derive(Default)]
pub struct BridgeKeyQueue {
    pending: std::collections::VecDeque<KeyCode>,
    /// Pressed last frame, released this one.
    held: Option<KeyCode>,
}

pub(crate) fn press_keys_response(
    id: Option<u64>,
    queue: &Mutex<BridgeKeyQueue>,
    names: &[String],
) -> EditorResponse {
    let mut keys = Vec::with_capacity(names.len());
    for name in names {
        match crate::core::input::controls::parse_keycode(name) {
            Some(key) => keys.push(key),
            None => return EditorResponse::err(id, format!("unknown key '{name}'")),
        }
    }
    let Ok(mut queue) = queue.lock() else {
        return EditorResponse::err(id, "key queue unavailable");
    };
    queue.pending.extend(keys.iter().copied());
    EditorResponse::ok(id, json!({ "queued": keys.len() }))
}

/// Writes the `press_keys` taps as keyboard input before Bevy reads it, in every scene.
pub fn tap_bridge_keys_system(
    bridge: Option<Res<EditorBridgeResource>>,
    windows: Query<Entity, With<Window>>,
    mut input: MessageWriter<bevy::input::keyboard::KeyboardInput>,
) {
    let Some(bridge) = bridge else {
        return;
    };
    let Ok(mut queue) = bridge.key_queue.lock() else {
        return;
    };
    let Some(window) = windows.iter().next() else {
        return;
    };
    let mut send = |key_code: KeyCode, pressed: bool| {
        input.write(bevy::input::keyboard::KeyboardInput {
            key_code,
            logical_key: bevy::input::keyboard::Key::Unidentified(
                bevy::input::keyboard::NativeKey::Unidentified,
            ),
            state: if pressed {
                bevy::input::ButtonState::Pressed
            } else {
                bevy::input::ButtonState::Released
            },
            text: None,
            repeat: false,
            window,
        });
    };
    if let Some((key, pressed)) = queue.next_tap() {
        send(key, pressed);
    }
}

impl BridgeKeyQueue {
    /// This frame's key event: `(key, pressed)`. A key pressed one frame is released the next.
    pub(crate) fn next_tap(&mut self) -> Option<(KeyCode, bool)> {
        if let Some(key) = self.held.take() {
            return Some((key, false));
        }
        let key = self.pending.pop_front()?;
        self.held = Some(key);
        Some((key, true))
    }
}

fn screenshot_response(id: Option<u64>, commands: &mut Commands, path: &str) -> EditorResponse {
    let out = std::path::PathBuf::from(path.trim());
    let is_png = out
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("png"));
    if !is_png {
        return EditorResponse::err(id, "screenshot path must end in .png");
    }
    if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty())
        && let Err(err) = std::fs::create_dir_all(parent)
    {
        return EditorResponse::err(id, format!("cannot create {}: {err}", parent.display()));
    }
    commands
        .spawn(bevy::render::view::window::screenshot::Screenshot::primary_window())
        .observe(bevy::render::view::window::screenshot::save_to_disk(
            out.clone(),
        ));
    EditorResponse::ok(
        id,
        json!({ "queued": true, "path": out.display().to_string() }),
    )
}

fn trim_heap_response(id: Option<u64>) -> EditorResponse {
    let trimmed = crate::ui::menu_shared::trim_process_heap();
    EditorResponse::ok(id, json!({ "trimmed": trimmed }))
}

/// Parses a main-menu screen name used by `exit_to_menu` and `open_menu`.
pub fn parse_menu_screen(name: &str) -> Option<MainMenuSubScreen> {
    match name.trim().to_ascii_lowercase().as_str() {
        "root" | "main" => Some(MainMenuSubScreen::Root),
        "story" | "storymode" | "story_select" => Some(MainMenuSubScreen::StorySelect),
        "freeplay" | "freeplay_select" => Some(MainMenuSubScreen::FreeplaySelect),
        "options" => Some(MainMenuSubScreen::Options),
        "controller" | "controller_setup" | "gamepad" => Some(MainMenuSubScreen::ControllerSetup),
        "credits" => Some(MainMenuSubScreen::Credits),
        "character_select" | "char_select" => Some(MainMenuSubScreen::CharacterSelect),
        _ => None,
    }
}

/// The screen the main menu opens on after a scene change, for screens it can return to.
fn return_screen_for(screen: MainMenuSubScreen) -> Option<MenuReturnScreen> {
    match screen {
        MainMenuSubScreen::Root => Some(MenuReturnScreen::Root),
        MainMenuSubScreen::StorySelect => Some(MenuReturnScreen::StorySelect),
        MainMenuSubScreen::FreeplaySelect => Some(MenuReturnScreen::FreeplaySelect),
        _ => None,
    }
}

/// Queues the regular exit-to-menu path for the current song.
///
/// A bridge session starts in the play scene with `started_from_cli` set, which normally
/// disables returning to the menu; an explicit request clears it so menu cycles can be driven.
pub fn request_exit_to_menu(
    id: Option<u64>,
    app_scene: &mut AppScene,
    screen: Option<String>,
) -> EditorResponse {
    let target = match screen.as_deref() {
        None => MainMenuSubScreen::FreeplaySelect,
        Some(name) => match parse_menu_screen(name) {
            Some(target) => target,
            None => return EditorResponse::err(id, format!("unknown menu screen '{name}'")),
        },
    };
    let Some(return_screen) = return_screen_for(target) else {
        return EditorResponse::err(id, "exit_to_menu supports root, story and freeplay");
    };
    app_scene.started_from_cli = false;
    app_scene.return_screen = return_screen;
    app_scene.exit_to_menu_requested = true;
    EditorResponse::ok(
        id,
        json!({ "queued": true, "screen": format!("{target:?}") }),
    )
}

fn menu_state_json(
    app_scene: &AppScene,
    menu: Option<&MainMenuState>,
    shared: Option<&MenuSharedState>,
) -> Value {
    json!({
        "protocolVersion": EDITOR_BRIDGE_PROTOCOL_VERSION,
        "scene": format!("{:?}", app_scene.current),
        "menuActive": menu.is_some_and(|m| m.active),
        "menuScreen": menu.map(|m| format!("{:?}", m.sub_screen)),
        "transitioning": shared.is_some_and(|s| s.pending_scene.is_some()),
        "pendingLaunch": app_scene.pending_launch.as_ref().map(|l| l.song_id.clone()),
    })
}

/// Handles one request while the title screen or the main menu is active.
pub fn handle_menu_request(
    id: Option<u64>,
    req: EditorRequest,
    app_scene: &mut AppScene,
    menu: Option<&mut MainMenuState>,
    shared: Option<&mut MenuSharedState>,
) -> EditorResponse {
    match req {
        EditorRequest::Ping => EditorResponse::ok(
            id,
            json!({ "pong": true, "protocolVersion": EDITOR_BRIDGE_PROTOCOL_VERSION }),
        ),
        EditorRequest::GetState => EditorResponse::ok(
            id,
            menu_state_json(app_scene, menu.as_deref(), shared.as_deref()),
        ),
        EditorRequest::GetApiSchema => EditorResponse::ok(id, build_api_schema_json()),
        EditorRequest::OpenMenu { screen } => {
            if shared.as_deref().is_some_and(|s| s.pending_scene.is_some()) {
                return EditorResponse::err(id, "a scene transition is in progress; retry");
            }
            if screen.trim().eq_ignore_ascii_case("title") {
                match app_scene.current {
                    ActiveScene::Title => {
                        return EditorResponse::ok(id, json!({ "screen": "Title" }));
                    }
                    ActiveScene::MainMenu => {
                        let Some(shared) = shared else {
                            return EditorResponse::err(id, "menu state unavailable");
                        };
                        shared.transition_to(ActiveScene::Title, 0.35);
                        return EditorResponse::ok(id, json!({ "screen": "Title" }));
                    }
                    ActiveScene::Play | ActiveScene::Results => {
                        return EditorResponse::err(id, "open_menu needs the title or main menu");
                    }
                }
            }
            let Some(target) = parse_menu_screen(&screen) else {
                return EditorResponse::err(id, format!("unknown menu screen '{screen}'"));
            };
            match app_scene.current {
                ActiveScene::Title => {
                    let Some(return_screen) = return_screen_for(target) else {
                        return EditorResponse::err(
                            id,
                            "from the title screen only root, story and freeplay can be opened",
                        );
                    };
                    let Some(shared) = shared else {
                        return EditorResponse::err(id, "menu state unavailable");
                    };
                    app_scene.return_screen = return_screen;
                    shared.transition_to(ActiveScene::MainMenu, 0.35);
                }
                ActiveScene::MainMenu => match menu {
                    Some(menu) if menu.active => {
                        menu.sub_screen = target;
                        menu.overlay_dirty = true;
                    }
                    _ => {
                        let Some(return_screen) = return_screen_for(target) else {
                            return EditorResponse::err(id, "main menu is not ready yet; retry");
                        };
                        app_scene.return_screen = return_screen;
                    }
                },
                ActiveScene::Play | ActiveScene::Results => {
                    return EditorResponse::err(id, "open_menu needs the title or main menu");
                }
            }
            EditorResponse::ok(id, json!({ "screen": format!("{target:?}") }))
        }
        EditorRequest::MenuLaunch {
            song_id,
            difficulty,
            variation,
        } => {
            if app_scene.current != ActiveScene::MainMenu {
                return EditorResponse::err(id, "menu_launch needs the main menu");
            }
            let Some(shared) = shared else {
                return EditorResponse::err(id, "menu state unavailable");
            };
            if shared.pending_scene.is_some() || app_scene.pending_launch.is_some() {
                return EditorResponse::err(id, "a scene transition is in progress; retry");
            }
            let song_id = song_id.trim().to_string();
            if song_id.is_empty() {
                return EditorResponse::err(id, "song_id must not be empty");
            }
            let difficulty = difficulty.unwrap_or_else(|| DEFAULT_DIFFICULTY.to_string());
            let variation = variation.unwrap_or_else(|| DEFAULT_VARIATION.to_string());
            // Same state changes as confirming a freeplay entry in `ui::main_menu`.
            app_scene.return_screen = MenuReturnScreen::FreeplaySelect;
            app_scene.pending_launch = Some(PendingSongLaunch {
                song_id: song_id.clone(),
                difficulty: difficulty.clone(),
                variation: variation.clone(),
                instrumental: String::new(),
                story_mode: false,
                playlist_songs: Vec::new(),
                level_title: None,
                level_id: None,
                replay: None,
            });
            shared.transition_to(ActiveScene::Play, 0.35);
            EditorResponse::ok(
                id,
                json!({ "queued": true, "songId": song_id, "difficulty": difficulty, "variation": variation }),
            )
        }
        other => EditorResponse::err(
            id,
            format!(
                "request '{}' needs the play scene (current scene: {:?})",
                request_method_name(&other),
                app_scene.current
            ),
        ),
    }
}

/// Fields of a `preview_freeplay_rank` request.
pub(crate) struct FreeplayRankPreview {
    pub(crate) song_id: String,
    pub(crate) difficulty: Option<String>,
    pub(crate) rank: String,
    pub(crate) old_rank: Option<String>,
}

/// Opens Freeplay with a pending personal-best return (see `EditorRequest::PreviewFreeplayRank`).
pub(crate) fn preview_freeplay_rank_response(
    id: Option<u64>,
    app_scene: &AppScene,
    menu: Option<&mut MainMenuState>,
    freeplay: Option<&mut crate::ui::freeplay::FreeplayModel>,
    req: FreeplayRankPreview,
) -> EditorResponse {
    use crate::play::hud::judgement::ClearRank;
    if app_scene.current != ActiveScene::MainMenu {
        return EditorResponse::err(id, "preview_freeplay_rank needs the main menu");
    }
    let (Some(menu), Some(freeplay)) = (menu, freeplay) else {
        return EditorResponse::err(id, "main menu is not ready yet; retry");
    };
    if !menu.active || menu.sub_screen != MainMenuSubScreen::Root {
        return EditorResponse::err(id, "preview_freeplay_rank needs the main menu root screen");
    }
    let Some(rank) = ClearRank::parse(&req.rank) else {
        return EditorResponse::err(id, format!("unknown rank '{}'", req.rank));
    };
    let old_rank = match req.old_rank.as_deref().map(ClearRank::parse) {
        None => None,
        Some(Some(old)) => Some(old),
        Some(None) => {
            return EditorResponse::err(id, "unknown old_rank");
        }
    };
    let song_id = req.song_id.trim().to_string();
    if song_id.is_empty() {
        return EditorResponse::err(id, "song_id must not be empty");
    }
    let difficulty = req
        .difficulty
        .unwrap_or_else(|| DEFAULT_DIFFICULTY.to_string());
    freeplay.pending_return = Some(crate::ui::freeplay::FreeplayReturnParams {
        song_id: song_id.clone(),
        difficulty,
        rank,
        play_rank_anim: true,
        old_rank,
    });
    menu.sub_screen = MainMenuSubScreen::FreeplaySelect;
    menu.overlay_dirty = true;
    EditorResponse::ok(id, json!({ "queued": true, "songId": song_id }))
}

fn request_method_name(req: &EditorRequest) -> String {
    serde_json::to_value(req)
        .ok()
        .and_then(|v| v.get("method").and_then(Value::as_str).map(str::to_string))
        .unwrap_or_else(|| "?".to_string())
}

/// Drains bridge requests while the title screen or main menu is active (the play-scene system
/// [`tick_editor_bridge_system`] does not run there).
pub fn tick_editor_bridge_menu_system(
    mut commands: Commands,
    bridge_opt: Option<Res<EditorBridgeResource>>,
    mut app_scene: ResMut<AppScene>,
    mut menu: Option<ResMut<MainMenuState>>,
    mut shared: Option<ResMut<MenuSharedState>>,
    mut freeplay: Option<ResMut<crate::ui::freeplay::FreeplayModel>>,
    mem: MemCounters,
) {
    let Some(bridge) = bridge_opt else {
        return;
    };
    let mut pending = Vec::new();
    if let Ok(rx) = bridge.rx.lock() {
        while let Ok(msg) = rx.try_recv() {
            pending.push(msg);
        }
    }
    for msg in pending {
        let id = msg.envelope.id;
        let resp = match msg.envelope.request {
            EditorRequest::MemReport => mem_report_response(id, &mem),
            EditorRequest::TrimHeap => trim_heap_response(id),
            EditorRequest::Screenshot { path } => screenshot_response(id, &mut commands, &path),
            EditorRequest::PressKeys { keys } => press_keys_response(id, &bridge.key_queue, &keys),
            EditorRequest::PreviewFreeplayRank {
                song_id,
                difficulty,
                rank,
                old_rank,
            } => preview_freeplay_rank_response(
                id,
                &app_scene,
                menu.as_deref_mut(),
                freeplay.as_deref_mut(),
                FreeplayRankPreview {
                    song_id,
                    difficulty,
                    rank,
                    old_rank,
                },
            ),
            request => handle_menu_request(
                id,
                request,
                &mut app_scene,
                menu.as_deref_mut(),
                shared.as_deref_mut(),
            ),
        };
        if let Ok(line) = serde_json::to_string(&resp) {
            let _ = msg.reply_tx.send(line);
        }
    }
}
