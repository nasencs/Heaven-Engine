# Performance and memory plan

Status: **Phases 0, 1, 2, 3 (desktop BC3 + `nvidiactl` resolution), and 4 implemented and verified
(2026-12-12)**. Baseline and post-implementation measurements below are both from release builds
on the same machine.

## 1. Baseline vs. post-implementation (measured)

Machine: Linux (Fedora, Wayland), GTX 1050 Ti, NVIDIA 580 driver, user preferences (`framerate:
145`, `unlockedFramerate: false`, `vsyncMode: "Off"`, `TextureQuality: High` unless noted).
`VmRSS` is resident memory; `Heap (anon)` is `RssAnon` (private anonymous memory, matching the
in-game overlay's `PRIV` counter).

### Release build summary (`target/release/heaven`: 168 MB → 71 MB)

| Scene | VmRSS (before → after) | Heap / PRIV (before → after) | `/dev/nvidiactl` (before → after) | `lavapipe` + LLVM |
| :--- | ---: | ---: | ---: | ---: |
| Title screen, idle | 330 MB → **202.1 MiB** | 84 MB → **85.4 MiB** | 86 MB → **18.5 MiB** | 27 MB → **0.0 MiB** |
| `bopeebo` (mainStage) | 359 MB → **227.5 MiB** | 173 MB → **103.6 MiB** | 26 MB → **23.6 MiB** | 27 MB → **0.0 MiB** |
| `stress` (tankmanBattlefield) | 522 MB → **231.0 MiB** | 271 MB → **108.3 MiB** | 90 MB → **22.5 MiB** | 27 MB → **0.0 MiB** |
| `stress` (`TextureQuality::Compressed`, warm cache) | **225.9 MiB** | **104.9 MiB** | **20.5 MiB** | **0.0 MiB** |
| `stress` (`HEAVEN_WGPU_MEMORY_HINTS=memory`) | **230.3 MiB** | **107.3 MiB** | **21.9 MiB** | **0.0 MiB** |

### What the heap holds (release `[MemReport]`)

| Item | `bopeebo` (before → after) | `stress` (before → after) | Source |
| :--- | ---: | ---: | :--- |
| Decoded song PCM | ~40 MB → **1.01 MiB** (+2.3 MiB cmp) | ~66 MB → **1.10 MiB** (+3.5 MiB cmp) | `core/audio/stream.rs` (2 s lockstep rings) |
| CPU copies of textures | 38.7 MB (47 imgs) → **5.0 MiB** (7 imgs) | 102.7 MB (48 imgs) → **5.0 MiB** (7 imgs) | Remaining 5 MiB are Bevy's generated 512² font atlases |
| Compressed audio in `Assets<AudioSource>` | 0.1 MiB | 0.1 MiB | Released after stream worker starts |

### CPU and frame pacing (release, 10 s steady window at 145 FPS cap)

| Song | Process CPU (before → after) | FPS (before → after) | `heaven-hmr-watch` | `heaven-song-stream` |
| :--- | ---: | ---: | ---: | ---: |
| `bopeebo` | 227–261 % → **63.8 %** | 644 → **145.0** (6.89 ms) | 2.8 % → **absent** | **0.9 %** |
| `stress` | 166 % → **66.0 %** | uncapped → **145.0** (6.90 ms) | present → **absent** | **0.7 %** |

### Load times (release `[MemReport]`)

| Song | Total load time | Breakdown |
| :--- | ---: | :--- |
| `bopeebo` (RGBA8) | **0.672 s** | WaitLoadingUi 0.081 s, HudAndNoteskin 0.033 s, Stage 0.085 s, Characters 0.072 s, Audio 0.011 s, Scripts 0.003 s, WaitAll 0.036 s, HoldComplete 0.352 s |
| `stress` (RGBA8) | **1.036 s** | WaitLoadingUi 0.081 s, HudAndNoteskin 0.033 s, Stage 0.369 s, Characters 0.125 s, Audio 0.011 s, Scripts 0.043 s, WaitAll 0.021 s, HoldComplete 0.351 s |
| `stress` (BC3 warm cache) | **0.841 s** | Stage 0.283 s, Characters 0.073 s, Audio 0.005 s, WaitAll 0.013 s, HoldComplete 0.325 s |

### Transitions and leaks (release, `scripts/mem-cycle.py --trim`)

- **20-cycle song → song (`stress ↔ bopeebo`, 40 loads):**
  - After initial allocator/driver warm-up (cycles 1–5), memory plateaus flat: from cycle 6 to
    cycle 20, `bopeebo` RSS moves `236.1 → 236.2 MiB` (+0.1 MiB over 15 cycles), `stress` RSS
    moves `237.6 → 238.2 MiB`, and `nvidiactl` stays permanently flat at **24.2 MiB**.
  - Entities (`884`), images (`63`), layouts (`16`), `songMix` (`1.01 MiB`) and `sfx` (`0.63 MiB`)
    return to identical counts on every single cycle (**0 leaks**).
  - The ~1 MB/cycle "creep" observed in the earlier 4-cycle baseline was glibc arena warm-up, not
    an unbounded leak.
- **10-cycle full `Title → MainMenu → Freeplay → Song` (`bopeebo`, `stress`, 60 transitions):**
  - Plateaus after cycle 3 (`nvidiactl` stays flat at **24.2 MiB**). Cycles 6 → 10: `title`
    `236.3 → 236.7 MiB` (entities `610`, images `34`, `songMix` `0`), `menu` `236.7 → 237.1 MiB`
    (entities `615`, images `39`), `bopeebo` `240.6 → 240.6 MiB` (entities `884`, images `66`),
    `stress` `242.6 → 243.2 MiB`. **0 entity/asset leaks.**

### About comparing with other engines

Windows Task Manager's default "Memory" column is the *private* working set, which excludes the
mapped executable and shared driver libraries. The in-game `DebugDisplayMode::Advanced` overlay
now shows both `RAM` (resident) and `PRIV` (private/anonymous: Linux `RssAnon`, Windows
`PrivateUsage`) so comparisons are like-for-like.

## 2. Phases and completion status

### Phase 0: measurement harness — **Done**

1. **Memory breakdown in overlay & log**: `crates/heaven-app/src/process_memory.rs` +
   `fps_counter.rs` (`RAM` + `PRIV`); `src/utils/mem_report.rs` (`MemReportPlugin`,
   `HEAVEN_MEM_REPORT=1`, `HEAVEN_MEM_REPORT_INTERVAL`) reporting resident/private/file/shmem/dev,
   entities, images + CPU-copy bytes, audio sources, streaming song ring PCM + compressed bytes,
   SFX PCM bytes, layouts, and FPS.
2. **Scripts in `scripts/`**: `scripts/mem-sample.sh` (250 ms `/proc` + `smaps` sampler) and
   `scripts/mem-cycle.py` (song→song and `--via-menu` / `--include-title` cycler).
3. **Menu cycle automation**: Editor Bridge protocol `1.1.0` (`exit_to_menu`, `open_menu` incl.
   `title`, `menu_launch`, `mem_report`, `trim_heap`).
4. **Per-step load timing logs**: `[LoadPipeline]` debug logs in `src/play/plugin/load_pipeline.rs`
   plus `[MemReport] load` summary on completion.
5. **Leak unit tests**: `tests/unit/mem_report.rs`, `tests/unit/editor_bridge.rs`, and extended
   `tests/unit/play_plugin.rs` (`menu_navigation_does_not_leak_entities_or_assets` +
   `play_menu_play_cycles_do_not_leak_entities_or_assets`).

### Phase 1: quick wins — **Done**

| # | Task | Status & measured result |
| :--- | :--- | :--- |
| 1.1 | **Framerate cap** (`src/core/frame_limiter.rs`) | Done. Fixed-cadence sleep + spin in `Last`, live via `UserPreferences::revision()`, works alongside VSync. CPU 227–261 % → 63.8 % (`bopeebo`), 644 → 145.0 FPS. |
| 1.2 | **GPU-only textures** (`src/core/render/texture_quality.rs`) | Done. All gameplay, UI and shader aux textures load with `RENDER_WORLD` and load-time nearest samplers; note splashes run `convert_screen_image_to_alpha` before upload. CPU copies 38.7 / 102.7 MB → 5.0 MiB (Bevy font atlases only). Pixel art (`senpai`) and splashes verified visually. |
| 1.3 | **Move baked mask sheets** (`AnimateAtlas::take_baked_bevy_images`) | Done. All callers (characters, stages, script props, `AttachCharAtlas`) move pixels via `std::mem::take`; cloning helpers removed. |
| 1.4 | **Release profile** (`Cargo.toml`) | Done (`opt-level = 3`, `lto = "fat"`, `codegen-units = 1`, `strip = true`). Binary 168 MB → 71 MB (−58 %). |
| 1.5 | **Hot-reload watcher gated** (`--hot-reload` / `--no-hot-reload`) | Done. Off by default in release builds (`heaven-hmr-watch` 2.8 % → absent). |
| 1.6 | **Linux Vulkan driver filter** (`src/main.rs`) | Done. Disabling `lvp_icd*` alone left 24.7 MB of `libLLVM` mapped via RADV; filtering `lvp_icd*,radeon_icd*` (keeping `radeon_icd*` on AMD GPUs and respecting any user `VK_*` env var) brought LLVM mappings from 27.8 MB → 0.0 MiB. |

### Phase 2: stream song audio — **Done**

Implemented in `src/core/audio/{decode,stream,mixer,player}.rs` with 17 unit tests in
`tests/unit/audio_streaming.rs` (including an ignored exhaustive seek check across all 204
versioned stems):

- Compressed stems stay in memory (2.3 MiB in `bopeebo`, 3.5 MiB in `stress`).
- One `"heaven-song-stream"` worker per song decodes all stems in lockstep into 2-second ring
  buffers (~0.38 MiB per 48 kHz stereo stem; 1.01–1.10 MiB total in `bopeebo`/`stress`).
- Stateful streaming resampling handles mixed sample rates (44.1 / 48 kHz); `OggIndex` performs
  sample-exact Ogg Vorbis page-cut seeks with decode-from-start fallback.
- `cursor_frames` clock is unchanged; short SFX remain on `PcmSfxCache`.

### Phase 3: GPU memory and large textures — **Done**

1. **`/dev/nvidiactl` & high-water mark resolved**: After Phase 1/2, `nvidiactl` dropped from
   86 MB (Title) / 90 MB (`stress`) to **18.5–22.5 MiB**, and plateaus at **24.2 MiB** across
   20 song cycles and 10 full menu cycles (no +68 MB high-water retention). `HEAVEN_WGPU_MEMORY_HINTS=memory`
   shaves another ~0.6 MiB (`22.5 → 21.9 MiB`), confirming the remaining ~18–24 MiB is fixed
   driver/wgpu baseline overhead.
2. **Optional desktop GPU texture compression (`Options → Performance → Texture Quality`)**:
   - `High` (default): GPU-only RGBA8. Filtered (non-pixel-art) textures are decoded by the
     engine and get an alpha bleed pass before upload; pixel art uses Bevy's loader directly.
   - `Compressed`: encodes non-pixel-art textures to BC3 (DXT5) sRGB using pure-Rust `texpresso`
     2.0.2 (MIT), cached atomically under `userdata/texture-cache/`, awaited by `PlayPreloadTracker`.
     ~4× less VRAM; `stress` warm-cache load time drops from 1.036 s to 0.841 s with no visual
     degradation.
   - `Low`: reserved for future half-resolution support (currently logs once and maps to
     `Compressed`, because halving textures requires scaling atlas layouts and CPU-read sizes).
   - Pixel-art textures (`nearest`) are never compressed.

### Phase 4: loading, parsing and transitions — **Done**

1. Load timings measured via `[LoadPipeline]` / `[MemReport] load`: `bopeebo` 0.672 s, `stress`
   1.036 s (0.841 s warm BC3); `HoldComplete` UI hold accounts for ~0.35 s of that.
2. Selective single-difficulty `notes.json` parsing (`src/play/song/mod.rs`): ~2× faster (0.95 →
   0.50 ms on `stress`), ~8× less peak heap (589 → 73 KiB), byte-for-byte identical across all
   versioned charts.
3. 20-cycle song→song check: confirmed flat plateau after cycle 5 (no leak).
4. 10-cycle `Title → MainMenu → Freeplay → Song` check: confirmed 0 entity/asset leaks.
5. `request_heap_trim` verified on Title exit, MainMenu exit, Play enter/exit, and in-play song
   reload (`src/play/plugin/tick.rs`).

### Phase 5: optional, future work

- Alternative allocator (`mimalloc`): not needed for current targets; measure before adopting.
- Splitting the `heaven` monolith into crates: build-time and ownership improvement, not RAM.
- True half-resolution for `TextureQuality::Low` (requires scaled atlas layouts) and cache size
  cap / LRU eviction for `userdata/texture-cache/`.

## 3. Targets — **All met**

| Target (release build) | Goal | Measured |
| :--- | :--- | :--- |
| Week 1 (`bopeebo`) private heap | ≤ 120 MB | **103.6 MiB** |
| Heaviest week (`stress`) private heap | ≤ 180 MB | **108.3 MiB** (**104.9 MiB** BC3) |
| 10 menu → song → menu cycles | No growth / leaks | **0 entity/asset leaks**, flat after warm-up |
| CPU at configured framerate cap (145 FPS) | ≤ 100 % (1 core) | **63.8 %** (`bopeebo`), **66.0 %** (`stress`) |
