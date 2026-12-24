# Testing

## Layout

Tests are split in two folders:

| Folder | Contents | Versioned | Runs in CI |
| :--- | :--- | :--- | :--- |
| `tests/unit/` | Tests of the engine: what every change must keep working | yes | yes (except `#[ignore]`d ones) |
| `tests/local/` | Tests of one specific mod from the unversioned `mods/` folder | no (`.gitignore`) | no |

A test that only names a mod, but builds its own data, belongs in `tests/unit/`.

The unit tests live in `tests/unit/`, one file per area (`judgement.rs`, `subtitles.rs`,
`scripting_host.rs`, …), listed in `tests/unit/mod.rs`. They are **not** Cargo integration
tests: `src/lib.rs` includes the folder as a child module under `cfg(test)`:

```rust
#[cfg(test)]
#[path = "../tests/unit/mod.rs"]
mod unit_tests;
```

so tests can use `crate::…` and `pub(crate)` items of the game's library. `tests/unit/` must stay
versioned; without it the test build does not compile.

`tests/local/` is included the same way, as `local_tests`, only with the `local-tests` Cargo
feature, so a clone without the folder builds, formats and tests normally. `src/lib.rs` uses
`include!` for it because rustfmt fails on a `mod` declaration whose file is missing. For the
same reason `cargo fmt` does not reach it: format it with
`rustfmt --edition 2024 tests/local/*.rs`.

Local-only material that is **not** versioned: `tests/local/`, `tests/fixtures/` (data derived from the
original game), `mods/`, `userdata/`.

## Commands

| Command | What it runs | Where |
| :--- | :--- | :--- |
| `cargo fmt --all -- --check` | Formatting | CI + local |
| `cargo lint` | `clippy --all-targets --locked -- -D warnings` | CI + local |
| `cargo test --locked` | Unit tests; `#[ignore]`d tests are reported as ignored | CI + local |
| `cargo test-all` | Unit tests **including** `#[ignore]`d ones | local |
| `cargo test-local` | Only `tests/local/`; fails to compile without that folder | local |

`lint`, `test-all` and `test-local` are aliases in `.cargo/config.toml`. Filter by name as usual:
`cargo test subtitles`, `cargo test-all scripting_host`.

Run time is dominated by compilation: a one-file change rebuilds and links the test binary in
about 5 s on the maintainer machine; the tests themselves take well under a second (a few
seconds with `test-all`). A cold build takes a few minutes. On the maintainer machine, cap
parallel jobs at 4 (`CARGO_BUILD_JOBS=4`) if the system becomes unresponsive.

## Tests that CI does not run

A test that needs a mod from `mods/` goes in `tests/local/` (add `mod <name>;` to
`tests/local/mod.rs`). It needs no `#[ignore]`, and must fail when the mod is missing.

A test of the engine that is slow, or needs an external tool CI does not have, stays in
`tests/unit/` and must:

1. be marked ``#[ignore = "needs <what>; run with `cargo test-all`"]``, and
2. **fail** (assert/expect) when that tool is missing, not `return` early.

A test that silently returns reports `ok` without checking anything, which hides missing
coverage. Current ignored tests:

| Test | Needs |
| :--- | :--- |
| `audio_streaming::every_song_stem_seeks_sample_exactly` | slow: decodes all 204 song stems in `assets/` |
| `chart_scale::chart_scale_dnb_heavy` | slow benchmark: 50k-note synthetic chart |
| `chart_scale::chart_scale_troll_200k` | slow benchmark: 200k-note synthetic chart |
| `chart_scale::chart_scale_meme_1m` | slow benchmark: 1M-note synthetic chart (~150 MiB) |
| `cutscene_video::extracts_embedded_mkv_subtitles_for_week7_cutscenes` | working `ffmpeg` |
| `video_sprite::a_video_shows_its_first_frame_holds_while_paused_and_ends` | working `ffmpeg` (writes its own test video) |

## Adding a test

1. Add `#[test]` functions to the matching file in `tests/unit/`, or create a new file and
   add `mod <name>;` to `tests/unit/mod.rs`.
2. Prefer small synthetic inputs built in the test. Tests may read files under
   `assets/` (a git submodule: run `git submodule update --init` if it is empty) through
   `env!("CARGO_MANIFEST_DIR")`.
3. Do not weaken or delete an existing assertion to make a change pass; fix the code, or
   explain in the changelog why the expected behaviour changed.

## Profiling and leak-check scripts (Linux)

Two scripts under `scripts/` automate release memory and leak measurements (see
[PERFORMANCE-PLAN.md](PERFORMANCE-PLAN.md)):

- `scripts/mem-sample.sh`: launches `heaven` and samples `/proc/$pid/status` + `smaps` every
  250 ms (`VmRSS`, `RssAnon`, `RssFile`, `RssShmem`, `/dev/*`, `/dev/nvidiactl`, `libLLVM`).
- `scripts/mem-cycle.py`: drives repeated song→song or full `Title → MainMenu → Freeplay → Song`
  (`--via-menu --include-title`) cycles over `--editor-bridge` and logs memory/entity/asset
  slopes per cycle.

## Chart-scale benchmark

`tests/unit/chart_scale.rs` measures how chart size affects parsing, note setup and the
gameplay loop (botplay at 60 fps, without Bevy rendering or script dispatch). Timings are
printed, not asserted:

```sh
cargo test --locked chart_scale -- --include-ignored --nocapture --test-threads=1
```

The `test` profile is optimized (see `Cargo.toml`), so its numbers are close to release.

## CI

`.github/workflows/verify.yml` runs on every push and pull request:

- **changelog**: fails if non-doc files changed without a `CHANGELOG.md` update
  (`scripts/check-changelog.sh`).
- **fmt**: formatting check.
- **verify** (Linux and Windows): `cargo lint` and `cargo test --locked`.

`.github/workflows/build.yml` builds the downloadable binaries separately.
