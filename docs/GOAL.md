# Product goal

Reimplement the Friday Night Funkin' V-Slice engine in Rust + Bevy: play the base game's
content with the same data formats and timing behaviour, and offer a faster, simpler modding
story than HScript or Psych Engine Lua.

## In scope

- **Content parity**: the base songs, difficulties/variations, stages and characters, with
  score, health, combo, game over and results; story mode, freeplay, options; week 6
  dialogue; video cutscenes and subtitles/lyrics; the game's gameplay shaders and visual
  effects reimplemented in WGSL/WESL.
- **Data compatibility**: read V-Slice charts, metadata, stages, characters and events as
  they are. Do not rewrite input assets or silently drop unknown events.
- **Modding**: own mod format (`mod.toml`), layered assets, hot reload.
  - **Rhai** is the primary language: pure Rust, fast, and simple enough to write reliably.
  - **Lua** (LuaJIT) is offered for people who prefer writing scripts by hand.
  - One language per mod. The script API is language-agnostic; both backends expose it.
- **Platforms**: Windows and Linux, 1280x720 base resolution with scaling.
- **Tooling around the game**: an optional bridge to an external chart editor
  (`--editor-bridge`). The chart editor itself lives outside this repository.

## Out of scope

Built-in chart or stage editor, HScript compatibility, compatibility with V-Slice or Psych
Engine mods, Newgrounds/medals, web and mobile builds. Changing scope is the maintainer's
decision.

## Open decisions

- **Video decoding.** Cutscenes are decoded at run time by an external `ffmpeg` process,
  which supports any codec but needs ffmpeg installed or shipped next to the executable.
  The earlier plan was to convert video offline to one format and decode it in-process.
- **Crash dialog dependencies on Linux**: `python3` with a Qt binding, or `kdialog`/`zenity`.
  Without them only the crash report file is written.
- **Splitting the `heaven` crate** back into smaller crates (see
  [ARCHITECTURE.md](ARCHITECTURE.md)).

## Assets and licences

Engine code is licensed under the GNU General Public License v3.0 or later
(GPL-3.0-or-later). The game's assets keep their original licences and
attribution. Do not upload original assets or derived fixtures to third-party services
without the right to do so.
