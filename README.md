# Heaven Engine

A Rust + Bevy reimplementation of the Friday Night Funkin' V-Slice engine, with its own mod
format and two scripting languages:

- **Rhai** (pure Rust): the performance-oriented language, for ambicious and heavy projects.
- **Lua** (LuaJIT via `mlua`): familiar to Psych Engine modders, for small projects, avoiding hard softcoding.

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

```sh
cargo run                               # title screen
cargo run -- --song:bopeebo --diff:hard # straight into a song (see docs/CLI-FLAGS.md)
```

## Release packages

Releases are zips named after the build (`HeavenEngine-Prototype-<date>-<platform>.zip` while
the engine is a prototype): the executable, `assets/`, an empty `mods/` folder, `LICENSE` and
this README. Unzip and run `heaven` / `heaven.exe` from that folder. They are produced by
running the `Build Heaven Engine` workflow by hand with the `release` profile.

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

## Licence and assets

Engine code: GNU General Public License v3.0 or later (GPL-3.0-or-later); see `LICENSE`.
Game assets under `assets/` belong to their original authors and keep their own licences;
this repository does not relicense them.
