# CLI flags and environment variables

Source of truth: `src/cli.rs` (`LaunchFlags::parse`, `LaunchFlags::print_help`). Update this
file in the same change whenever a flag is added, renamed or removed.

Without play flags the game opens the title screen. `--song`, `--capture-ms` or
`--editor-bridge` launch PlayState directly. When a song started with `--song` ends, the
results screen opens and leaving it goes to Freeplay (not with `--loop`, `--capture-ms` or
`--editor-bridge`).

## Syntax

Flags with a value accept `--flag:value` (preferred), `--flag=value` and `--flag value`.
Boolean flags are `true` when present; `:true`/`:false` (or `=true`/`=false`) set them
explicitly. Unknown flags are ignored.

## Flags

| Flag | Aliases | Type | Default | Description |
| :--- | :--- | :--- | :--- | :--- |
| `--song:<id>` | | string | `blammed` | Song id under `assets/gameplay/songs/<id>/`. |
| `--difficulty:<diff>` | `--diff` | string | `hard` | Difficulty: `easy`, `normal`, `hard`, `erect` or `nightmare`, optionally after a character variation (`pico-hard`). Any other id fails to load. |
| `--variation:<var>` | | string | `default` | Chart variation. |
| `--botplay` | `--bot-play`, `--wb` | bool | `false` | Botplay on the player strumline. |
| `--practice` | | bool | `false` | Practice mode (no game over at zero health). |
| `--minimal` | | bool | `false` | Minimal mode: no stage or characters. |
| `--replay` | | path | — | Plays a replay file (`.hrp`): its song, difficulty, variation and recorded settings, with the recorded keys instead of the player's (pause and restart stay live; `[` / `]` change the speed). The score is not saved. An unreadable file exits with code 1. |
| `--skip-cutscenes` | `--no-cutscenes` | bool | `false` | Skip cutscenes (for tests): `play_video` and `start_dialogue` finish at once, and `cutscenes_enabled()` returns `false` so song and stage scripts skip their own (Eggnog, Stress, Pico Mix doppelgangers, …). |
| `--upscroll` / `--downscroll` | | bool | upscroll | Note scroll direction. |
| `--rate:<f64>` | `--playback-rate` | f64 | `1.0` | Playback rate multiplier. |
| `--start-ms:<f64>` | | f64 | `0.0` | Start position in milliseconds. |
| `--loop` | `--loop-song`; `--no-loop` | bool | `false` | Restart the song when it ends. |
| `--vsync` / `--no-vsync` | | bool | user preference | Override the VSync preference for this run. |
| `--no-shaders` | `--no-shader`, `--noshader(s)`, `--disable-shader(s)`; `--shaders:false` | bool | `false` | Disable stage, character and post-processing shaders. |
| `--renderer:<api>` | `--render`, `--backend` | string | `auto` | GPU backend: `auto`, `vulkan`, `dx12`, `dx11`/`gl`, `metal`. |
| `--vulkan`, `--dx12`, `--dx11`, `--gl`, `--metal` | `--d3d12`, `--directx12`, `--d3d11`, `--directx11`, `--opengl` | | | Backend shorthands. |
| `--kb:<keys>` | `--keybinds` | string | | Temporary note keys in left, down, up, right order: four characters (`askl`) or four comma-separated names (`a,s,up,right`). Invalid values are ignored with a warning. |
| `--capture-ms:<ms,…>` | | list of f64 | | Take screenshots at these song times (sorted, deduplicated) and exit. If the song cannot be loaded, prints `[PARITY] ERROR <message>` and exits with code 2 (no crash dialog). |
| `--capture-out:<dir>` | | path | `captures` | Output directory for `--capture-ms`. |
| `--editor-bridge:<port>` | | u16 | | Start the TCP bridge for an external chart editor on this port. |
| `--editor-paused` | | bool | `false` | With `--editor-bridge`, start paused. |
| `--hot-reload` | | bool | on in debug, off in release | Enable the file watcher and live asset hot reload. |
| `--no-hot-reload` | | | | Disable hot reload (including in debug builds). |
| `--test-crash` | | | | Trigger a simulated crash to show the crash dialog (also in debug builds). |
| `--dump-lua-defs[:<path>]` | | optional path | stdout | Emit Lua Language Server (`---@meta`) scripting API definitions (`docs/heaven_api.lua`) and exit. |
| `--help` | `-h` | | | Print the flag list and exit. |

## Environment variables

| Variable | Default | Description |
| :--- | :--- | :--- |
| `HEAVEN_VSYNC` | user preference | Overrides the VSync preference for this run: `0` off, any other value on. `--vsync`/`--no-vsync` take precedence. |
| `HEAVEN_CRASH_DIALOG` | on in release, off in debug | `1`/`true` or `0`/`false` force the crash dialog on or off. It also shows the "Missing game files" dialog (base `assets/` folder missing, or a song whose chart cannot be loaded); without the dialog that report is printed to stderr. Either way the game exits with code 3. |
| `HEAVEN_MEM_REPORT` | off | `1`/`true`/`on`/`yes` enables periodic `[MemReport]` memory, asset-counter and per-step load-timing logs. |
| `HEAVEN_MEM_REPORT_INTERVAL` | `5` | Interval in seconds between periodic `[MemReport]` logs when `HEAVEN_MEM_REPORT` is enabled. |
| `HEAVEN_PIPELINE_REPORT` | off | `1`/`true`/`on`/`yes` logs a `[PipelineReport]` line for every render pipeline once it is ready or failed: frames and ms it waited, longest frame meanwhile, label and shader path. |
| `HEAVEN_WGPU_MEMORY_HINTS` | `performance` | Overrides wgpu allocator hints (`performance` or `memory` / `memory-usage`). |
| `VK_LOADER_DRIVERS_DISABLE` | auto on Linux | Standard Vulkan loader variable. On Linux, when no `VK_*` driver variable is set and a GPU driver is detected, the engine sets `lvp_icd*,radeon_icd*` (keeping `radeon_icd*` on AMD GPUs) to avoid mapping unused `libLLVM`. Set e.g. `VK_LOADER_DRIVERS_DISABLE=` to opt out. |
| `HEAVEN_COMPOSER_BIN` | | Path to the external chart editor executable, used by the QuickPanel launcher. |
| `HEAVEN_USERDATA_DIR` | debug: `<project>/userdata`; release: OS user dir | Overrides the directory used for `preferences.json`, `sound.json`, `save.json`, `replays/`, `screenshots/`, `texture-cache/` and `shader-cache/` in both debug and release builds. |
| `HEAVEN_ANDROID_FILES_DIR` | `ANDROID_FILES_DIR` / `HOME` | Android app-internal files directory (`Context.getFilesDir()`), used for config, data and staged mods (`<dir>/mods`). |
| `HEAVEN_ANDROID_CACHE_DIR` | `ANDROID_CACHE_DIR` / `<files>/cache` | Android app-internal cache directory (`Context.getCacheDir()`), used for `texture-cache/`. |
| `HEAVEN_ANDROID_MODS_DIR` | | Optional user-selected external mods directory on Android (e.g. from SAF), scanned alongside `<files>/mods` and `Documents/HeavenEngine/mods`. |
| `HEAVEN_DISCORD_APP_ID` | `1583292366025138339` (or mod `discord_app_id`) | Overrides the Discord Application ID (numeric snowflake) used for Discord Rich Presence. |

## Build-time environment variables

Read by `build.rs` when the engine is compiled, not when it runs.

| Variable | Default | Description |
| :--- | :--- | :--- |
| `HEAVEN_BUILD_ID` | UTC date and time of the build | Build id shown in the main menu watermark (`Prototype <id>`), used as is. Generated as `YYYYMMDD.SSSSS`: the date, then the seconds since midnight (`hh*3600 + mm*60 + ss`) in upper-case hexadecimal, e.g. `20261216.0A8C0` for 12:00:00. |
| `SOURCE_DATE_EPOCH` | | Standard reproducible-build timestamp (seconds since the Unix epoch); the build id is made from it when `HEAVEN_BUILD_ID` is not set. |

## Examples

```sh
heaven --song:blammed --difficulty:hard --botplay
heaven --song:bopeebo --diff:nightmare --rate:1.25 --no-vsync
heaven --song:ugh --capture-ms:1000,5000 --capture-out:shots
heaven --help
```
