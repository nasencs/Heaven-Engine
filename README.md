# Heaven Engine

A Rust + Bevy reimplementation of the Friday Night Funkin' V-Slice engine, with its own mod
format and two scripting languages:

- **Rhai** (pure Rust): sandboxed and needs no C toolchain. It is the slower of the two at
  heavy computation.
- **Lua** (LuaJIT interpreter via `mlua`): familiar to Psych Engine modders, and the faster
  choice for scripts that compute a lot (modchart maths, big loops).

See [Scripting performance](docs/ARCHITECTURE.md#scripting-performance) for measurements.

Status: playable PlayState with V-Slice charts, stages, characters, cutscenes, shaders and lyrics/subtitles.
Still working on menus and modding improvement.
See [docs/GOAL.md](docs/GOAL.md) for scope and open decisions.

## Build and run

Requirements: the Rust toolchain pinned in `rust-toolchain.toml` (installed automatically by
rustup) and a C compiler (miniaudio and LuaJIT are built from source). On Linux, Bevy needs
the udev/Wayland/X11 development packages (see `.github/workflows/build.yml` for the exact
list); audio needs no development package, as miniaudio loads PulseAudio/PipeWire/ALSA at
run time. Cutscene video playback needs a working
`ffmpeg` next to the executable or in `PATH`.

The game assets live in their own repository,
[Heaven-Engine-Assets](https://github.com/nasencs/Heaven-Engine-Assets), linked here as the
`assets/` git submodule. Clone both together:

```sh
git clone --recurse-submodules https://github.com/nasencs/Heaven-Engine.git
git submodule update --init             # in a clone made without --recurse-submodules
```

```sh
cargo run                               # title screen
cargo run -- --song:bopeebo --diff:hard # straight into a song (see docs/CLI-FLAGS.md)
```

## Tests and checks

```sh
cargo fmt --all -- --check   # formatting
cargo lint                   # Clippy on every target, warnings are errors
cargo test --locked          # unit tests (what CI runs)
cargo test-all               # + tests that need local-only data (mods/, ffmpeg)
```

Details in [docs/TESTING.md](docs/TESTING.md).

## Documentation

| Document | Contents |
| :--- | :--- |
| [CHANGELOG.md](CHANGELOG.md) | Every change, newest first. |
| [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) | Map of `src/` as it exists today. |
| [docs/TESTING.md](docs/TESTING.md) | How tests are organized, run and added. |
| [docs/CLI-FLAGS.md](docs/CLI-FLAGS.md) | Command-line flags and environment variables. |
| [docs/DISCORD-RPC.md](docs/DISCORD-RPC.md) | Discord Rich Presence setup, automatic states and modding API. |
| [docs/heaven_api.lua](docs/heaven_api.lua) | Auto-generated LuaLS (`---@meta`) scripting API definitions for VS Code autocomplete. |
| [docs/SCRIPTING-API.md](docs/SCRIPTING-API.md) | Scripting API guide for Rhai and Lua (English, with examples). |
| [docs/SCRIPTING-API-ES.md](docs/SCRIPTING-API-ES.md) | Guía de la API de scripting para Rhai y Lua (Español, con ejemplos). |
| [docs/GOAL.md](docs/GOAL.md) | Product scope, exclusions and open decisions. |
| [docs/PERFORMANCE-PLAN.md](docs/PERFORMANCE-PLAN.md) | Measured memory/CPU baseline and the optimization plan. |

## Contributing

Every change that is not documentation-only must add an entry to `CHANGELOG.md` under
`## [Unreleased]` **in the same commit**, and update any document it makes inaccurate.
CI enforces the changelog rule; enable the same check locally once per clone:

```sh
git config core.hooksPath scripts/hooks
```

Run the three checks above before committing.

### Changing assets

`assets/` is a separate repository, and this one only records which of its commits to use.
Commit and push inside `assets/` first, then commit the new `assets` pointer here:

```sh
git -C assets switch main               # a fresh clone starts on a detached HEAD
git -C assets add -A && git -C assets commit && git -C assets push
git add assets                          # then commit here, with its CHANGELOG.md entry
```

## Licence and assets

Engine code: GNU General Public License v3.0 or later (GPL-3.0-or-later); see `LICENSE`.
Game assets under `assets/` (the Heaven-Engine-Assets submodule) belong to their original
authors and keep their own licences; neither repository relicenses them.
