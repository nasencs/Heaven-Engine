# Testing

## Layout

All unit tests live in `tests/unit/`, one file per area (`judgement.rs`, `subtitles.rs`,
`scripting_host.rs`, …), listed in `tests/unit/mod.rs`. They are **not** Cargo integration
tests: `src/main.rs` includes the folder as a child module under `cfg(test)`:

```rust
#[cfg(test)]
#[path = "../tests/unit/mod.rs"]
mod unit_tests;
```

so tests can use `crate::…` and `pub(crate)` items of the binary. `tests/unit/` must stay
versioned; without it the test build does not compile.

Local-only material that is **not** versioned: `tests/fixtures/` (data derived from the
original game), `mods/`, `userdata/`.

## Commands

| Command | What it runs | Where |
| :--- | :--- | :--- |
| `cargo fmt --all -- --check` | Formatting | CI + local |
| `cargo lint` | `clippy --all-targets --locked -- -D warnings` | CI + local |
| `cargo test --locked` | Unit tests; `#[ignore]`d tests are reported as ignored | CI + local |
| `cargo test-all` | Unit tests **including** `#[ignore]`d ones | local |

`lint` and `test-all` are aliases in `.cargo/config.toml`. Filter by name as usual:
`cargo test subtitles`, `cargo test-all scripting_host`.

Run time is dominated by compilation: a one-file change rebuilds and links the test binary in
about 5 s on the maintainer machine; the tests themselves take well under a second (a few
seconds with `test-all`). A cold build takes a few minutes. On the maintainer machine, cap
parallel jobs at 4 (`CARGO_BUILD_JOBS=4`) if the system becomes unresponsive.

## Tests that need local data

A test that needs something CI does not have (an unversioned mod, an external tool) must:

1. be marked ``#[ignore = "needs <what>; run with `cargo test-all`"]``, and
2. **fail** (assert/expect) when that data is missing, not `return` early.

A test that silently returns reports `ok` without checking anything, which hides missing
coverage. Current ignored tests:

| Test | Needs |
| :--- | :--- |
| `audio_streaming::every_song_stem_seeks_sample_exactly` | slow: decodes all 204 song stems in `assets/` |
| `chart_scale::chart_scale_dnb_heavy` | slow benchmark: 50k-note synthetic chart |
| `chart_scale::chart_scale_troll_200k` | slow benchmark: 200k-note synthetic chart |
| `chart_scale::chart_scale_meme_1m` | slow benchmark: 1M-note synthetic chart (~150 MiB) |
| `cutscene_video::extracts_embedded_mkv_subtitles_for_week7_cutscenes` | working `ffmpeg` |
| `scripting_host::spaghetti_lua_external_mod_executes_without_errors` | `mods/spaghetti-lua` |

## Adding a test

1. Add `#[test]` functions to the matching file in `tests/unit/`, or create a new file and
   add `mod <name>;` to `tests/unit/mod.rs`.
2. Prefer small synthetic inputs built in the test. Tests may read versioned files under
   `assets/` through `env!("CARGO_MANIFEST_DIR")`.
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

`.github/workflows/build.yml` builds the downloadable binaries separately. Run by hand with
the `release` profile, it checks out the full tree and also uploads a release package per
platform (`HeavenEngine-<label>-<platform>.zip`: executable, `assets/`, empty `mods/`,
`LICENSE`, `README.md`). The label follows `RELEASE_CHANNEL` in `src/build_info.rs`
(`Prototype-<UTC date>` or `v<Cargo version>`), and the same date is passed to `build.rs` as
`HEAVEN_BUILD_DATE`, so the zip name and the in-game watermark agree.
