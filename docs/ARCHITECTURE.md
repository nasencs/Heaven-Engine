# Architecture

The game is one binary crate (`heaven`, `src/`) plus one small library crate
(`crates/heaven-app`). Earlier documents described a split into `heaven-data`, `heaven-atlas`,
`heaven-audio`, … crates; that split no longer exists. Splitting the
monolith again is planned work, not current state.

Line counts are approximate and only meant to show where the weight is.

## Crates

| Crate | Path | Purpose |
| :--- | :--- | :--- |
| `heaven` | `src/` | The game: Bevy app, gameplay, UI, modding, scripting (~59k lines). |
| `heaven-app` | `crates/heaven-app/` | Window bootstrap (`run_window`, `WindowConfig`, `HEAVEN_WGPU_MEMORY_HINTS`), platform user/mod path resolution (`paths`: XDG on Linux, AppData on Windows, Application Support on macOS, Android internal + external mod roots), FPS + resident/private memory overlay (`process_memory`, `fps_counter`; `DebugDisplayBottom` publishes where it ends so the script error panel sits below it), Text2d shadow fix. |

Main dependencies (exact versions in `Cargo.toml`/`Cargo.lock`): Bevy `=0.20.1` (2d, ui;
Bevy's own audio is off), Rhai, mlua (LuaJIT, vendored, so a C compiler is needed to build),
miniaudio through `maudio-sys` (built from C; audio output plus Ogg Vorbis/WAV/MP3/FLAC
decoding), `opus-pure` (pure-Rust Ogg Opus decoder), `texpresso` (pure-Rust BC1–BC5 encoder for optional GPU texture
compression), `rustfft` (pure-Rust FFT for the visualizer analysis), serde/serde_json, toml,
thiserror.

## `src/` modules

| Module | ~Lines | Responsibility |
| :--- | ---: | :--- |
| `main.rs` | | Process start: allocator, crash handler, CLI flags, plugin registration. |
| `build_info.rs` | | Release channel (`RELEASE_CHANNEL`: `Prototype` or `Stable`), build id and version label. `build.rs` (crate root) writes the build id into `HEAVEN_BUILD_ID` at compile time: UTC date `YYYYMMDD`, a dot, and the seconds since midnight in hexadecimal (`20261216.0A8C0`). On prototype builds the main menu's left watermark adds `(Prototype <id>, everything is subject to change!)` in yellow and the prototype notice in blue; setting the channel to `Stable` removes both and shows `(v<Cargo version>)`. |
| `cli.rs` | | Launch flags (`LaunchFlags`), documented in [CLI-FLAGS.md](CLI-FLAGS.md). |
| `core/audio` | 4.2k | `backend`: audio output through miniaudio (falls back to its null device without hardware), the engine's mixer and `Player` (`output`), the `Source` stream trait (`source`), the `AudioSource` asset with content-sniffed decoders (opus-pure for Ogg Opus, miniaudio for Ogg Vorbis/WAV/MP3/FLAC; `vorbis_offset` keeps Vorbis seeks sample-exact) and the ECS playback API (`AudioPlayer`, `PlaybackSettings`, `AudioSink`, `Volume`, `add_audio_source`) that replaces `bevy_audio`. Streaming song-stem decoding (`decode`, `stream`; every codec seeks natively), sample-locked mixer, player, one-shot SFX (`PcmSfxCache`), looping music without PCM buffering (`looping::LoopingAudio`; use it with `PlaybackMode::Once` instead of `PlaybackMode::Loop`). `fx`: audio effects. Every voice goes to a mix bus (`fx::bus`: built-in `master`, `music`, `sfx`, `ui`, plus named buses made by scripts, which feed master); the `AudioRoute` component picks the bus (none = `sfx`). A voice, a bus and each song stem (`SongAudioPlayer::stem_fx`, run inside the song mix) can carry an `FxChain` (`fx::chain`): equal-power pan plus up to 16 named native effects (`fx::dsp`: RBJ biquads, delay, reverb, drive, bitcrush, gain, limiter; catalogue and parameters in `fx::kind`). Parameters are atomics smoothed per frame on the audio thread; chain edits take a short lock the audio thread only `try_lock`s. The device is opened with the `audioBufferMs` period and reopened in place when it changes (`AudioOutput::apply_preferences`, mixer kept); its measured output latency is subtracted from the song clock when `compensateOutputLatency` is on (`AudioOutput::clock_latency_ms`). The master bus ends in the user's volume (`MixBuses::set_output_volume`, set every frame by the sound tray from volume, mute and window focus; sounds are never scaled one by one) and a 0 dBFS safety limiter. `fx::analysis`: each bus writes its output, and each song stem (`StemTaps`, owned by `SongAudioPlayer`, written by the song mix) its decoded audio, into a lock-free `AnalysisTap`; `AudioAnalyzer` (held by `AudioOutput`, handed to gameplay scripts through the state snapshot) reads back by the device latency and computes band levels, overall levels and FNF-style speaker bars (`bar_levels`) with `rustfft` on the game thread. `fx::script`: effects written as scripts; `ScriptEffect` (an `Effect` with a latency) cuts its input into 256-frame blocks for a worker thread running a `DspProgram` and plays them back after `script_latency_frames` (dry when late); a chain sums its effects' latencies, stem chains are fed that far ahead (`SyncedMixSource`) and `MixBuses::song_latency_ms` shifts the song clock. `fx::wasm`: `WasmEffect`, a WebAssembly module run by `wasmi` on the audio thread (no latency): no imports, memory capped at `MAX_WASM_MEMORY_BYTES`, a fuel budget per call; a trap or exhausted budget disables it (dry) and is reported through `ScriptFxStatus` like effect scripts. |
| `core/discord_rpc.rs` | 0.5k | Pure-Rust Discord Rich Presence IPC client (`DiscordRpcPlugin`, Unix sockets + Windows named pipes, background worker thread, automatic scene/song presence, `mod.toml` `discord_app_id` and Rhai/Lua `set_discord_presence` / `clear_discord_presence`; no-op on mobile). See [DISCORD-RPC.md](DISCORD-RPC.md). |
| `core/frame_limiter.rs` | 0.2k | `FrameLimiterPlugin`: live frame-rate cap driven by `framerate` / `unlockedFramerate`. |
| `core/input` | 1.3k | Key bindings (`Controls`), precise timestamped input, turbo/cursor helpers. `gamepad`: controller support (Bevy gilrs backend) that turns the active controller's buttons into actions by pressing each action's primary key in `ButtonInput<KeyCode>` after `InputSystems`, so every system that reads `Controls` works with a controller in the same frame. Note actions are injected only while a song is being played (countdown/playing), menu actions everywhere else, because note and menu keys overlap. Bindings/device persist as `gamepadBindings` / `gamepadDevice` in preferences. |
| `core/render/animations` | 3.3k | Sparrow/Packer atlases, Adobe Animate atlases (incl. masking/compositing; `atlas_filter` bakes blurred and colour-adjusted symbols; `atlas_composite::flixel_whole_bounds` measures bounds the way flixel-animate does, used by the results screen), animation controller. |
| `core/render/texture_quality.rs` | 0.8k | Central GPU-only texture loader (`load_texture`), load-time pixel-art samplers, alpha bleeding of filtered textures, optional BC3 compression and `userdata/texture-cache/`. |
| `core/preferences/` | 2.1k | User preferences (load/save, overrides, mod prefs); `registry.rs` is the categorized settings registry with runtime platform and peripheral visibility (`DeviceCapabilities`, `SettingVisibility`, `DeviceCapabilitiesPlugin`). |
| `mods` | 2.0k | Mod discovery (`ModRegistry` with multi-root support), `mod.toml` manifest, layered virtual file system, store, and Android mod staging/SAF import foundation (`android_storage`). |
| `mods/scripting` | 10.7k | Language-agnostic script host and API (`backend/api`), with Rhai and Lua backends, events and diagnostics. `backend/api/menus.rs` holds the menu-screen API (menu state, Story Mode selection, watermarks, menu backgrounds, difficulty images). `backend/api/audio_fx.rs` holds the audio effect API (`fx_add`, `fx_set`, `fx_tween`, `fx_bypass`, `fx_remove`, `fx_clear`, `audio_pan`, `bus_create`, `bus_volume`, `snd_bus`; targets are buses, `stem:<role>` or `snd:<tag>`) and the visualizer reads `audio_bands` / `audio_level` / `audio_bars`. `effects`: effect scripts (`effects/<id>.rhai|.lua`) with their own small Rhai/Lua VMs and DSP-only API (no game access), loaded by `play::plugin::audio_fx` for `fx_add(..., "script:<id>")`; it also loads WebAssembly effects (`effects/<id>.wasm` + optional `effects/<id>.json` parameters) for `fx_add(..., "wasm:<id>")`, which run in `core::audio::fx::wasm`. |
| `play` | 34k | Everything in a song (see below). |
| `ui` | 7.5k | Title, main menu (`main_menu`: state and input of story/freeplay/options; Genesis Engine-style screens drawn by `freeplay_menu`, `story_menu`, `options_menu` with helpers in `genesis_style`), loading screen, sound tray, QuickPanel, script error overlay. `screenshot`: the `SCREENSHOT` key (F3) saves a PNG of the window to `userdata/screenshots/` in every scene. `text_outline`: `TextOutline`, a Flixel-style black text border drawn as eight copies of a `Text2d`, including its `TextSpan` parts (HUD score/botplay text, main menu watermark). `menu_scripts`: a second `ScriptHost` with each mod's global scripts for the title and main menu screens; only the menu hooks (`on_state_change_end`, `on_menu_update`, `on_story_change`) run there, and what scripts change is kept in `MenuScriptLook`, which `main_menu`, `freeplay_menu`, `story_menu` (incl. `StoryLevelOverride`, animated variation selector arrows, and drop-in nametags), and `title` draw from. `controller_setup`: temporary Options > Controls > Controller Setup screen (live controller map, bindings with remapping, connection status, device selector). `results`: the results screen (`ActiveScene::Results`) opened after a story level, a Freeplay song or a song launched from flags; the play scene fills `ResultsRequest` when the song ends and fades out. `results::data` reads playable characters (`gameplay/playable-characters/<id>/<id>.json`: `ownedChars`, `stickerPack`, per-rank `results` animations and music) and computes rank, clear percent (the osu!lazer accuracy with osu!lazer scoring, `LazerAccuracy`) and story tallies; `results::character` plays rank animations (Animate atlases parsed on a background thread, or Sparrow sheets); `results::sprites` places Sparrow sheets and images with Flixel coordinates. The menu scripts see the screen as state `results`. `stickers`: the sticker transition (`StickerTransition`, own camera on layer 27) that covers the screen when the results screen closes, using sticker packs from `ui/loading/stickers/stickerpacks/<id>.json`. |
| `utils` | 1.7k | Conductor (song time/beat math), easing, Alphabet text, constants, ECS helpers, `mem_report` (`MemReportPlugin`, `MemCounters`, `LoadTimeline`), `pipeline_report` (`PipelineReportPlugin`: first-use render pipeline compile times, `HEAVEN_PIPELINE_REPORT`; `PipelineWarmupPlugin`: the render world's waiting pipeline count, `pipeline_warmup_status`, which the play loading screen waits on). |
| `crash_handler` | 1.1k | Panic hook, crash report, native crash dialog (Windows: Windows Forms; Linux: a `python3` Qt helper using PySide6/PyQt6/PyQt5, falling back to `kdialog`, then `zenity`). |

### `play/`

| Submodule | Responsibility |
| :--- | :--- |
| `plugin/` | `PlayPlugin`: setup, load pipeline, per-frame tick, input, reload, screenshot capture, script command application. `audio_fx`: game side of the script effect API (`ScriptAudioFx`: effect name → target, script-sound routes, beat tweens on the song clock), reset when the song is unloaded. |
| `scene.rs`, `types.rs`, `playlist.rs`, `preload.rs` | PlayState resource, phases, story/freeplay playlist, asset preloading. |
| `song/` | Song metadata, chart loading, per-song scripts and lyrics. `difficulty.rs` holds the fixed difficulty set (`DIFFICULTIES`) that chart loading, menus and the script API accept. |
| `notes/` | Note data, scroll velocity, hit/hold gameplay, strumlines, note rendering, noteskins, effects (splashes, etc.). Each strumline has its own noteskin assets (`render::StrumlineSkins`); `skin_swap` caches preloaded noteskins (`NoteskinPreloadCache`) and rebuilds one side when a script changes its noteskin. `modchart/` holds native modcharts: `modifiers` (the built-in modifier table), `timeline` (per-lane beat timeline replayed every frame, so seeking and retries are deterministic) and `path` (note path, 3D field rotation and perspective projection); `PlayState::modchart` keeps the timeline, and while any modifier is not neutral the renderer places receptors, notes, splashes and hold covers through `path::place` and draws holds as path-following meshes (`render::modchart_holds`) instead of stretched sprites. |
| `hud/` | Health bar and icons, judgements/popups, countdown, subtitles and lyrics (SRT, LRC, Enhanced LRC). `elements.rs`: per-element HUD visibility (health bar, its background, score text, icons, popups). |
| `characters/` | Character schema, loading, asset cache, behaviour (dance/sing), spawning and sync. `CharacterPreloadCache` keeps characters preloaded by scripts for later swaps/spawns. |
| `stage/` | Stage schema, loading, props and their sync. `swap` swaps stages at runtime (`swap_stage`), shared with hot-reload. |
| `camera/` | Stage and HUD cameras, camera song events. `sub_camera` adds dynamic secondary / picture-in-picture cameras with logical `1280x720` viewports mapped to window coordinates. |
| `events/` | Song events and scriptable note kinds. |
| `shaders/` | WGSL/WESL materials ported from the game's shaders (sprite effects, stage blend, rain). `custom_post` runs dynamic fullscreen post-process shaders (`set_cam_shader`) on game, HUD, overlay, or sub-cameras using `glsl::convert_post`. `funkin_sprite.wesl` is one shader for every sprite effect, each switched on by a mode flag; it also holds the UI filters (`SpriteFilter`: grayscale, HSV, mosaic, gaussian blur, inverse dots). `glsl`: converts OpenFL/Flixel GLSL mod shaders (`.frag`/`.glsl`) to that sprite shader: a line-preserving dialect rewrite to GLSL 450, naga (`glsl-in` to `wgsl-out`), engine stand-in functions swapped for a WESL wrapper over Bevy's sprite bindings; uniforms live in the material's 16 custom floats (`FunkinSpriteMaterial::glsl` keeps the layout); results are cached in `userdata/shader-cache/`. |
| `cutscene/` | Week 6 dialogue, video cutscenes (decoded by an external `ffmpeg` process), and cutscene timelines: `timeline` reads `gameplay/cutscenes/<id>.json` (parallel tracks of steps; dialogue, video, camera, anim, sound, audio-fx and `call` steps become scripting API calls, plus time, beat and key waits) and keeps the song's queue and `start` / `end` / `beat` triggers in `PlayState::cutscenes`; `runner` advances it before the play tick, which runs the calls with the scripts (`ScriptHost::run_api_call`). Scripts use `start_cutscene`, the chart a `PlayCutscene` event, the editor bridge `play_cutscene`. |
| `game_over/` | Game Over screen. `mod.rs` is the pure sequence (`GameOverRun`: pre-transition delay, `firstDeath` / rare `fakeoutDeath`, loss sound, intro and loop music, death quote over lowered music, confirm with the end jingle and fade, exit) and the audio lookup under `gameplay/playable-characters/<owner>/game-over/`; `system.rs` drives it from the ECS after the play tick: backdrop, dying-character depth, death camera, optional replacement character (`set_gameover_char`), audio, retry and exit. Scripts set `PlayState::game_over_config` through the `set_gameover_*` API. |
| `pausesunscene/` | Pause menu. |
| `hot_reload/` | File watching and live reload of charts, stages, characters and scripts. |
| `helpers/` | Bridge between scripts and the ECS (snapshots, commands), clock HUD. |
| `editor_bridge/` | Optional TCP bridge (`--editor-bridge:<port>`, protocol `1.3.0`) for an external chart editor (Heaven Composer) and profiling automation: live note/event patches, seek, telemetry, menu navigation (`open_menu` incl. `controller`, `exit_to_menu`, `menu_launch`), `mem_report`, `trim_heap`, `screenshot` (PNG of the window, any scene), `play_cutscene` (preview a cutscene by id or from JSON). |

## Settings

All core settings are declared once in `src/core/preferences/registry.rs` (`SettingDef`: key,
aliases, category, label, description, kind, apply timing, get/set accessors). `PreferencesData`
keeps the on-disk schema (`userdata/preferences.json`: same keys, unknown fields preserved in
`extra`, mod values in `modOptions`). `get_field`/`set_field`/`canonical_core_key`/
`CORE_PREFERENCE_KEYS` derive from the registry, and defaults come from
`PreferencesData::default()`. Menus iterate `SettingCategory::ALL` → `category.settings()` and
use `format_value`/`step_value`; mod preferences (`ModPrefDef`) form the `Mods` category. To add a
setting: add the field to `PreferencesData` (+ its `Default`), add one `SettingDef` entry, and
read it via `snapshot()`.

## Data flow in a song

1. `ui` (or CLI flags) creates a pending launch with song id, difficulty and variation.
2. `play/plugin/load_pipeline` resolves files through `mods` (base `assets/` plus mod layers),
   loads the chart (`song/`), stage, characters and noteskin, and starts the scripts.
3. Each frame `play/plugin/tick` advances the conductor from the audio clock, processes input
   against notes, runs script hooks, then applies the queued `ScriptCommand`s to the ECS.
4. In Story Mode, when a song ends, `play/plugin/transition_freeze` captures its last frame
   (Bevy `Screenshot`) and draws it full-window on its own camera while the next song of the
   week loads silently; it is removed once the next song has started.

## Assets and mods

- `assets/`: base game content, laid out like V-Slice (`gameplay/songs`, `gameplay/stages`, …).
  Some songs and stages have `.rhai` scripts next to their data.
- `mods/`: local mods (not versioned). Each mod has a `mod.toml` that declares its scripting
  language.
- `userdata/` (debug builds) / OS-standard user directories (release builds): saves, settings
  (`preferences.json`, `sound.json`), screenshots and optional BC3 texture cache
  (`texture-cache/`, not versioned). Release builds follow XDG Base Directory Specification on
  Linux, `%APPDATA%\Heaven Engine` / `%LOCALAPPDATA%\Heaven Engine\cache` on Windows, Application
  Support / Caches on macOS, and app-internal storage on Android (override with
  `HEAVEN_USERDATA_DIR`).
