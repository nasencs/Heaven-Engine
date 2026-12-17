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
| `heaven-app` | `crates/heaven-app/` | Window bootstrap (`run_window`, `WindowConfig`, `HEAVEN_WGPU_MEMORY_HINTS`), FPS + resident/private memory overlay (`process_memory`, `fps_counter`), Text2d shadow fix. |

Main dependencies (exact versions in `Cargo.toml`/`Cargo.lock`): Bevy `=0.20.1` (2d, ui;
Bevy's own audio is off), Rhai, mlua (LuaJIT, vendored, so a C compiler is needed to build),
miniaudio through `maudio-sys` (built from C; audio output plus Ogg Vorbis/WAV/MP3/FLAC
decoding), `opus-pure` (pure-Rust Ogg Opus decoder), `texpresso` (pure-Rust BC1–BC5 encoder for optional GPU texture
compression), serde/serde_json, toml, thiserror.

## `src/` modules

| Module | ~Lines | Responsibility |
| :--- | ---: | :--- |
| `main.rs` | | Process start: allocator, crash handler, CLI flags, plugin registration. |
| `build_info.rs` | | Release channel (`RELEASE_CHANNEL`: `Prototype` or `Stable`), build id and version label. `build.rs` (crate root) writes the build id into `HEAVEN_BUILD_ID` at compile time: UTC date `YYYYMMDD`, a dot, and the seconds since midnight in hexadecimal (`20261216.0A8C0`). On prototype builds the main menu's left watermark adds `(Prototype <id>, everything is subject to change!)` in yellow and the prototype notice in blue; setting the channel to `Stable` removes both and shows `(v<Cargo version>)`. |
| `cli.rs` | | Launch flags (`LaunchFlags`), documented in [CLI-FLAGS.md](CLI-FLAGS.md). |
| `core/audio` | 4.2k | `backend`: audio output through miniaudio (falls back to its null device without hardware), the engine's mixer and `Player` (`output`), the `Source` stream trait (`source`), the `AudioSource` asset with content-sniffed decoders (opus-pure for Ogg Opus, miniaudio for Ogg Vorbis/WAV/MP3/FLAC; `vorbis_offset` keeps Vorbis seeks sample-exact) and the ECS playback API (`AudioPlayer`, `PlaybackSettings`, `AudioSink`, `Volume`, `add_audio_source`) that replaces `bevy_audio`. Streaming song-stem decoding (`decode`, `stream`; every codec seeks natively), sample-locked mixer, player, one-shot SFX (`PcmSfxCache`), looping music without PCM buffering (`looping::LoopingAudio`; use it with `PlaybackMode::Once` instead of `PlaybackMode::Loop`). |
| `core/frame_limiter.rs` | 0.2k | `FrameLimiterPlugin`: live frame-rate cap driven by `framerate` / `unlockedFramerate`. |
| `core/input` | 1.3k | Key bindings (`Controls`), precise timestamped input, turbo/cursor helpers. `gamepad`: controller support (Bevy gilrs backend) that turns the active controller's buttons into actions by pressing each action's primary key in `ButtonInput<KeyCode>` after `InputSystems`, so every system that reads `Controls` works with a controller in the same frame. Note actions are injected only while a song is being played (countdown/playing), menu actions everywhere else, because note and menu keys overlap. Bindings/device persist as `gamepadBindings` / `gamepadDevice` in preferences. |
| `core/render/animations` | 3.3k | Sparrow/Packer atlases, Adobe Animate atlases (incl. masking/compositing; `atlas_filter` bakes blurred and colour-adjusted symbols), animation controller. |
| `core/render/texture_quality.rs` | 0.8k | Central GPU-only texture loader (`load_texture`), load-time pixel-art samplers, alpha bleeding of filtered textures, optional BC3 compression and `userdata/texture-cache/`. |
| `core/preferences/` | 2.0k | User preferences (load/save, overrides, mod prefs); `registry.rs` is the categorized settings registry. |
| `mods` | 1.7k | Mod discovery (`ModRegistry`), `mod.toml` manifest, layered virtual file system, store. |
| `mods/scripting` | 10.7k | Language-agnostic script host and API (`backend/api`), with Rhai and Lua backends, events and diagnostics. `backend/api/menus.rs` holds the menu-screen API (menu state, Story Mode selection, watermarks, menu backgrounds, difficulty images). |
| `play` | 34k | Everything in a song (see below). |
| `ui` | 7.5k | Title, main menu (`main_menu`: state and input of story/freeplay/options; Genesis Engine-style screens drawn by `freeplay_menu`, `story_menu`, `options_menu` with helpers in `genesis_style`), loading screen, sound tray, QuickPanel, script error overlay. `screenshot`: the `SCREENSHOT` key (F3) saves a PNG of the window to `userdata/screenshots/` in every scene. `text_outline`: `TextOutline`, a Flixel-style black text border drawn as eight copies of a `Text2d`, including its `TextSpan` parts (HUD score/botplay text, subtitles, main menu watermark). `menu_scripts`: a second `ScriptHost` with each mod's global scripts for the title and main menu screens; only the menu hooks (`state_change_end`, `menu_update`, `story_change`) run there, and what scripts change is kept in `MenuScriptLook`, which `main_menu` and `story_menu` draw from. `controller_setup`: temporary Options > Controls > Controller Setup screen (live controller map, bindings with remapping, connection status, device selector). `results`: the results screen (`ActiveScene::Results`) opened after a story level, a Freeplay song or a song launched from flags; the play scene fills `ResultsRequest` when the song ends and fades out. `results::data` reads playable characters (`gameplay/playable-characters/<id>/<id>.json`: `ownedChars`, `stickerPack`, per-rank `results` animations and music) and computes rank, clear percent and story tallies; `results::character` plays rank animations (Animate atlases parsed on a background thread, or Sparrow sheets); `results::sprites` places Sparrow sheets and images with Flixel coordinates. The menu scripts see the screen as state `results`. `stickers`: the sticker transition (`StickerTransition`, own camera on layer 27) that covers the screen when the results screen closes, using sticker packs from `ui/loading/stickers/stickerpacks/<id>.json`. |
| `utils` | 1.7k | Conductor (song time/beat math), easing, Alphabet text, constants, ECS helpers, `mem_report` (`MemReportPlugin`, `MemCounters`, `LoadTimeline`). |
| `crash_handler` | 1.1k | Panic hook, crash report, native crash dialog (Windows: Windows Forms; Linux: a `python3` Qt helper using PySide6/PyQt6/PyQt5, falling back to `kdialog`, then `zenity`). |

### `play/`

| Submodule | Responsibility |
| :--- | :--- |
| `plugin/` | `PlayPlugin`: setup, load pipeline, per-frame tick, input, reload, screenshot capture, script command application. |
| `scene.rs`, `types.rs`, `playlist.rs`, `preload.rs` | PlayState resource, phases, story/freeplay playlist, asset preloading. |
| `song/` | Song metadata, chart loading, per-song scripts and lyrics. `difficulty.rs` holds the fixed difficulty set (`DIFFICULTIES`) that chart loading, menus and the script API accept. |
| `notes/` | Note data, scroll velocity, hit/hold gameplay, strumlines, note rendering, noteskins, effects (splashes, etc.). Each strumline has its own noteskin assets (`render::StrumlineSkins`); `skin_swap` caches preloaded noteskins (`NoteskinPreloadCache`) and rebuilds one side when a script changes its noteskin. |
| `hud/` | Health bar and icons, judgements/popups, countdown, subtitles and lyrics (SRT, LRC, Enhanced LRC). `elements.rs`: per-element HUD visibility (health bar, its background, score text, icons, popups). |
| `characters/` | Character schema, loading, asset cache, behaviour (dance/sing), spawning and sync. `CharacterPreloadCache` keeps characters preloaded by scripts for later swaps/spawns. |
| `stage/` | Stage schema, loading, props and their sync. |
| `camera/` | Stage and HUD cameras, camera song events. |
| `events/` | Song events and scriptable note kinds. |
| `shaders/` | WGSL/WESL materials ported from the game's shaders (sprite effects, stage blend, rain). `funkin_sprite.wesl` is one shader for every sprite effect, each switched on by a mode flag; it also holds the UI filters (`SpriteFilter`: grayscale, HSV, mosaic, gaussian blur, inverse dots). |
| `cutscene/` | Week 6 dialogue, video cutscenes (decoded by an external `ffmpeg` process). |
| `pausesunscene/` | Pause menu. |
| `hot_reload/` | File watching and live reload of charts, stages, characters and scripts. |
| `helpers/` | Bridge between scripts and the ECS (snapshots, commands), clock HUD. |
| `editor_bridge/` | Optional TCP bridge (`--editor-bridge:<port>`, protocol `1.2.0`) for an external chart editor (Heaven Composer) and profiling automation: live note/event patches, seek, telemetry, menu navigation (`open_menu` incl. `controller`, `exit_to_menu`, `menu_launch`), `mem_report`, `trim_heap`, `screenshot` (PNG of the window, any scene). |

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
- `userdata/`: saves, settings (`preferences.json`) and optional BC3 texture cache
  (`userdata/texture-cache/`, not versioned).
