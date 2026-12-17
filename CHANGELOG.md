# Changelog

Every change that is not documentation-only gets an entry here, in the same commit
(enforced by CI and `scripts/hooks/pre-commit`). Newest first. Group entries under
Added / Changed / Fixed / Removed and say *why* when it is not obvious.
History before this file exists only in `git log`.

## [Unreleased]

### Added
- Results screen after a story level, a Freeplay song and a song launched from flags
  (`--song:`): the song fades out, then the rank, score, tallies, clear percent, song title and
  difficulty count in with the playable character's animation and music for the rank, using the
  assets in `assets/ui/results/` and `gameplay/playable-characters/`. Story mode shows the
  level name and the tallies of all its songs. Pico mixes and Weekend 1 songs show Pico's
  animations (the stage character is matched against each playable character's `ownedChars`).
  The editor bridge, `--capture-ms` and `--loop` sessions skip it. Accept or Pause leaves it.
- Sticker transition out of the results screen into Story Mode or Freeplay, with sticker packs
  from `ui/loading/stickers/stickerpacks/<id>.json`. The pack is, in order: a script's
  `set_sticker_pack`, the song's `stickerPack` metadata, the playable character's
  `stickerPack`, then `default`.
- Modding for both: song metadata `stickerPack` (in `base` or per difficulty; `""` uses the
  character's pack); playable character `results` entries may use `startFrameLabel` as a list
  of `{label, chance}` (rolled in order), `symbolScales` (`{symbol, scale, offset}`, for flash
  symbols drawn small in the atlas), `filter` (`naughty`/`safe`), `renderType: "sparrow"` and
  library prefixes (`shared:`) in paths; a rank without animations or music uses the nearest
  worse rank, then the nearest better one. Sticker packs may list folders (every PNG inside)
  and their own `sounds`. Scripts (Rhai and Lua): `set_sticker_pack(id)` (gameplay: this
  song/level; menus: every results exit), `set_results_character(id)` and
  `skip_results([skip])`; menu scripts get `state_change_end` with state `results` and the
  rank, score, clear percent, song, difficulty, character and tallies as fields.
- Sprite filters for menu and UI sprites in the sprite shader (`funkin_sprite.wesl`):
  grayscale, HSV, mosaic, gaussian blur and inverse dots, ported from the GLSL sources that used
  to be vendored in `assets/ui/shaders/` (now removed). Rust code builds them with `SpriteShaderConfig::filter(SpriteFilter)`;
  scripts use `set_grayscale(target[, amount])`, `set_hsv(target, hue, sat, val)`,
  `set_mosaic(target, w[, h])`, `set_gaussian_blur(target[, amount])` and
  `set_inverse_dots(target[, amount])` (Rhai and Lua; short aliases without `set_`). Blur and
  inverse dots work on premultiplied colour so transparent edges do not darken.
- Build version in the main menu watermark: after the engine name, `(Prototype <build id>,
  everything is subject to change!)` in yellow, and below it a blue notice that the build is a
  working prototype. `build.rs` records the build id at compile time: the UTC date without
  separators and the seconds since midnight in hexadecimal (`20261216.0A8C0`), so builds of the
  same day are told apart (override with `HEAVEN_BUILD_ID` or `SOURCE_DATE_EPOCH`); `src/build_info.rs` holds the release channel,
  and setting it to `Stable` removes the prototype texts. The texts are spans of the watermark,
  so they stay when a script replaces the engine name; the watermark has a black outline so the
  yellow and blue stay readable on the (yellow) menu background.
- Ogg Opus playback (`.opus`, or Opus inside `.ogg`/`.oga`): the codec is detected from the
  file's content, so songs, stems, sound effects, looping music and script sounds can be Opus.
  Decoded with `opus-pure` 0.2.6 (BSD-3-Clause, pure Rust, no dependencies; about 4 s to
  compile in a dev build with 4 jobs). Opus song stems seek without decoding from the start.
  Script `play_sound`-style paths and dialogue sounds given without an extension also try
  `.opus` and `.flac`.
- Subtitle lines get a black box behind them, as in V-Slice (subtitle config
  `background_alpha`, default 0.6; it fades with the line). It is drawn by a child entity
  under the text, because Bevy draws a text's own background at the text's depth.
- `TextOutline` (`src/ui/text_outline.rs`): Flixel-style `OUTLINE` border for `Text2d`, drawn
  as eight copies of the text around it. The HUD score text, the botplay text and subtitles
  (VCR OSD Mono) use it instead of a drop shadow, as V-Slice outlines them in black.
- Script-defined judgements: `set_judgements([#{name, window, base, health, score,
  combo_break, splash}, ...])`, `reset_judgements()` and `judgement_count(name)` (Rhai and
  Lua). Any number of hit windows in milliseconds (the tightest that contains the hit wins),
  each counted as a V-Slice base tier (`sick`/`good`/`bad`/`shit`) for tallies, accuracy and
  clear rank, with optional health, score, combo-break and splash overrides. The `NoteHit`
  hook reports the tier name in `judgement` and the base in `base_judgement`. A noteskin's
  `ui.judgments.<name>` image is the tier's popup (falls back to the base tier's). Windows
  survive retries; counts reset. The widest window is the player's hit window, so windows
  can be wider (or narrower) than the engine's 160 ms. With osu!lazer scoring the windows
  still decide the judgement, popup, health, combo and splash; osu!lazer only keeps score and
  accuracy (a hit the windows accept scores at least Meh).
- Script-defined grades and clear types: `set_grades([#{name, accuracy, clear}, ...][, label])`
  and `set_clear_types([#{name, only: [judgements], max_breaks}, ...][, label])`, read with
  `grade()` / `clear_type()`. The first matching rule wins; the label is shown before the
  first judged note. Grades replace the clear rank in the Detailed score line. Vs Camellia uses
  them for osu!-style grades (SS on MFC, S from 95 %, then A–D) and MFC / FC / SDCB / Clear.
- Noteskin `ui.bars.healthFill` (Heaven extension): a white image that gives the health fill
  its shape, for slanted or rounded bars; `ui.bars.health` is then drawn over it as the border.
- `set_hud_bop(amount)` / `reset_hud_bop()`: HUD zoom added on each camera bop (V-Slice 0.03;
  0 stops the HUD, and with it the strums, from zooming on the beat). It survives retries and
  wins over chart `SetCameraBop` events. Vs Camellia turns it off, as in the original.
- `botplay_text_pos(x, y[, align])`: moves the "Bot Play Enabled" text (screen pixels, bottom
  point; align `left`/`center`/`right`). Vs Camellia puts it bottom-right, since its grade line
  takes the bottom-left corner.
- `set_rank_name(rank[, label])`: replaces the score-line label of a clear rank (Marvelous,
  Perfect, Excellent, Great, Good, Loss); no label restores it.
- `popup_style("classic" | "pulse" | #{mode, x, y, scale, duration, hide, combo_y,
  combo_spacing, ease})`: judgement popups either fall as in V-Slice or show as one popup at a
  fixed screen point that each hit replaces, pulses to `scale` and hides after `hide` seconds.
  `ease` is the pulse curve (any easing name, default `quadOut`).
- `strum_bop(side, amount[, every_beats, duration_beats, ease])`: receptors scale up on the
  beat and come back along `ease` (any easing name, default `quadOut`); `holds_behind(side, behind)` draws hold bodies and ends under the receptors.
- `noteSplashes` preference (Options > Gameplay > Note Splashes, default on): turns note
  splashes off for every skin and mod. A mod script that calls `splashes_vis(true)` still
  shows them; script overrides do not outlive a hot reload.
- The screenshot key (F3) now works in every scene, not only during gameplay, and saves to
  `userdata/screenshots/` (new `ui::screenshot`). The script API `screenshot()` is unchanged.
  The `shouldHideMouse` / `fancyPreview` / `previewOnSave` preferences are still not
  implemented.
- `prop_idle_suffix(id, suffix)` script API (Rhai and Lua): sets a stage prop's V-Slice
  `idleSuffix`, so its beat dances play `idle<suffix>` / `danceLeft<suffix>` /
  `danceRight<suffix>`, and switches a dance already playing. Week 6 uses it for the scared
  background girls in Roses.
- Optional eighth argument `pixel` for `spawn_sparrow` / `spawn_atlas`: forces nearest
  sampling for pixel-art props whose path does not contain "pixel".
- Story Mode song-to-song transitions keep the finished song's last frame on screen while the
  next song loads (new `play::plugin::transition_freeze`). The window used to show the bare
  clear colour (grey) during the silent load. The frame is captured with Bevy's `Screenshot`;
  if it does not arrive within 0.5 s the switch happens over black. Headless runs (no window
  or renderer) switch directly, as before.
- Camera follow target and Flixel-style target offset scripting APIs: `set_cam_follow(x, y)` /
  `cam_follow()` set or read the camera follow target using the normal follow lerp without
  queuing synthetic `FocusCamera` song events, and `set_cam_target_offset(x, y)` /
  `cam_target_offset()` add a separate offset (`FlxCamera.targetOffset`) applied in the follow
  step for both point and character targets. Both clear on `reset_cam()` and song retry.
- `preload_noteskin(id)` / `preload_noteskin([ids])` (alias `cache_noteskin`) loads noteskin
  assets, popup graphics and miss sounds into `NoteskinPreloadCache` and registers them with
  `PlayPreloadTracker` so the loading screen waits for them and `set_noteskin` / `set_popup_skin`
  reuse the cached bundle mid-song without hitching. Cleared on song load/exit and skin hot
  reload.
- Runtime noteskin swaps per strumline: `set_noteskin(side, id)` / `noteskin(side)` rebuild the
  receptors, notes, sustains, splashes and hold covers of `player`, `opponent` or `both` with
  another noteskin (like V-Slice changing `Strumline.noteStyle`), and `set_popup_skin(id)` /
  `popup_skin()` switch the judgement/combo popup graphics. Noteskin assets are now kept per
  strumline (`StrumlineSkins` replaces the single `NoteskinAssets` resource). Swapping the
  player side also switches the miss sounds, which come from the player's noteskin. The
  countdown stays on the chart's noteskin, as in V-Slice. A skin hot reload resets both sides
  and the popups to the chart's noteskin.
- `hud_element_visible(name[, visible])` (alias `hud_elem_vis`) shows or hides one HUD element
  without fading the rest: `healthBar`, `healthBarBG`, `scoreText`, `iconP1`, `iconP2` and
  `comboPopUps` (V-Slice field names or snake_case). The flags survive retries, as the sprite
  flags do in V-Slice, and reset with a new song.
- `preload_char(id)` / `preload_char([ids])` (alias `cache_char`) loads characters ahead of
  time; `swap_char`, `char_spawn` and `char_underlay` then reuse them instead of reading and
  parsing files mid-song. The cache is cleared when a song loads or ends and on character hot
  reload.
- Global mod scripts also run on the title and main menu screens (V-Slice modules run in every
  state), through new hooks only, so gameplay scripts are unaffected: `state_change_end`
  (`onStateChangeEnd`; `ev.state` is `title`, `main_menu`, `story_menu`, `freeplay`, `options`
  or `credits`), `menu_update` and `story_change` (`ev.level`, `ev.difficulty`). New menu API:
  `menu_state()` (`play` in a song), `story_level()`, `story_diff()`,
  `set_story_diff_image([level, diff,] path)` (per-level Story Mode difficulty images, `*`
  wildcard, `{diff}` placeholder), `watermark_text([side])` / `set_watermark_text([side,] text)`
  for the bottom-left/right main menu watermarks (V-Slice `leftWatermarkText` /
  `rightWatermarkText`), and `set_menu_bg(path[, scale])` / `set_menu_flash_bg(path[, scale])`
  for the main menu background and its confirm flash. Image paths must stay inside the asset
  tree.
- Chart-scale benchmark (`tests/unit/chart_scale.rs`): builds synthetic `notes.json` charts
  from 5k notes (heavy osu!mania 4K) to 1M notes (meme charts), parses them with the real
  loader, builds a `PlayState` and plays the song in botplay through `PlayState::update`,
  printing parse/setup/per-frame times, memory, render-pool size, peak active-note window,
  queued script hooks and `add_dynamic_note` cost. The 5k scenario runs in CI and asserts that
  every note is judged and that retired notes leave the active window; the 50k, 200k and 1M
  scenarios are `#[ignore]`d.

### Fixed
- osu!lazer scoring: releasing a long note no longer replays the player's sing animation as
  if a new note was hit; the character holds its pose and returns to idle, like with the
  default scoring. The tail still counts for the spectator's combo and drop animations.
- Adobe Animate atlases: blur and adjust-colour filters on static symbols (`"F"`: `BLF`,
  `ACF`) are baked into soft sprites at load time (`core/render/animations/atlas_filter`).
  Pico's loss results animation showed its cigarette glow as a hard red oval.
- osu!lazer scoring: long-note tails now follow script judgement windows (`set_judgements`)
  like heads do. A release is judged with the script windows times osu!lazer's 1.5x release
  leniency, so it can be any script tier (e.g. `marvelous`) with that tier's popup, health,
  combo break, splash and count; outside every window it is a miss, and the tail window is the
  widest script window times 1.5. Before, tails always used osu!lazer's fixed windows and
  showed `sick` for any good release. Without script windows nothing changes; osu!lazer still
  scores the tail by its own windows.
- Story Mode offers each week only the difficulties all its songs have (easy, normal and hard,
  in that order) instead of always easy/normal/hard. A week with one difficulty hides the
  arrows and left/right do nothing; with two, they cycle between those two. The chosen
  difficulty is kept across weeks that have it; a week without it shows its last one.
  Before, a week charted only in hard (feat. Bad Bunny) offered easy and normal, which
  launched nothing.
- Story Mode: changing week no longer restarts the dance of props that stay the same (bf and gf
  in most weeks) nor makes them blink. Prop slots are reused: an equal entry in the next week
  keeps its sprite and animation, a different one is swapped in once its texture has loaded
  (the old sprite stays meanwhile), and unused slots are hidden. Prop textures of every week are
  loaded when the screen opens and held until it closes, so they are not unloaded and reloaded
  on each change.
- Tests: the `play_plugin` leak tests no longer count resource entities. Bevy 0.20 stores each
  resource as an entity (`IsResource`), and a resource inserted or removed while loads settle
  changed the count by 1–2 on CI without any scene entity leaking.
- Tests: the `play_plugin` leak tests also wait for one-shot sounds (`PlaybackMode::Despawn` /
  `Remove`) to end before reading counts. A menu sound was still playing when counts were read
  (2 or 4 extra entities and 1 audio source on CI, where the timing differs from a local run).
- Tests: when a `play_plugin` leak test fails, its message lists which kinds of entity
  appeared or disappeared (by `Name`, a few known components and component count), so a CI
  failure says what leaked.
- Tests: the `play_plugin` leak tests read entity/asset counts only once they stop changing
  (300 ms without a change, at most 15 s). On slow CI runners textures were still loading
  when a fixed number of frames had passed, so the baseline and later cycles saw different
  image counts (e.g. 2 vs 13) without any leak.
- Tests: a failure inside `play_plugin`'s shared audio test thread now shows its assertion
  message in the failing test's output (`resume_unwind` printed nothing, so CI showed only
  `FAILED`).
- CI: the Linux "Install Linux system dependencies" step no longer fails when a third-party
  apt repository preinstalled on the runner errors (`packages.microsoft.com` answered 403);
  a failed `apt-get update` is a warning, and `apt-get install` still fails if a package is
  missing.
- Processed textures (BC3 / `screen_to_alpha`, loaded through `add_async`) no longer mix up
  state between Bevy apps: the shared-handle cache only reuses a handle owned by the calling
  `AssetServer`, and `PlayPreloadTracker` asks that server whether a path-less handle is still
  loading instead of a process-wide map keyed by asset id (ids are per app, so they collided).
  This made `in_memory_handles_do_not_stall_preload_barrier` and the play/menu leak tests fail
  intermittently in CI, where parallel tests encode textures without a warm cache.
- Pico Mix and Erect cutscenes (`stress-pico`, `eggnog-erect`) now play from Freeplay: those
  variations are only reachable there, and the original scripts do not check Story Mode. The
  Story Mode rule still applies to the default variations.
- `eggnog-erect`'s ending cutscene stopped with a script error (`'this' not bound`): the
  helper it called set script state, which plain Rhai function calls cannot reach.
- Week 6 dialogue portraits sat half a frame too low and right (bf's face was covered by the
  box): V-Slice centres the unscaled first frame before adding the speaker `offsets`.
- A song that failed to load reported "Loading assets..." instead of its error (the loading
  phase overwrote the message), e.g. in `--capture-ms` runs.
- Story Mode menu props (e.g. BF and the opponent) flickering on every bop: the atlas frame and
  its Sparrow trim offset were set in different systems, so for one frame the new frame was
  drawn with the old offset. The menu now sets both after `step_animations`.
- Scaled Story Mode props (e.g. Cocoro in the FT Bad Bunny week, `scale: 0.5`) placed too far
  left and up: the centre was computed from the scaled size, but V-Slice `LevelProp` scales
  without `updateHitbox`, around the unscaled frame centre.
- Main menu items (including "options") trembling while their selected animation plays: the
  per-frame Sparrow trim offset was not applied.
- Dialogue portraits and boxes ignored Sparrow frame trims, so the bf portrait (`frameY="13"`)
  sat about 70 px too low and was covered by the dialogue box.
- Thorns cutscene: the script set a non-existent prop field (`scale`), which aborted
  `onCountdownStart`, leaving the Senpai explosion badly scaled, its sound unplayed and the game
  stuck. It now uses `prop_scale`, the V-Slice position and pixel sampling, and holds the first
  frame until the fade-in ends.
- `snd_playing(tag)` was false while a sound started with `play_snd` was still loading, so
  scripts waiting for the sound to end (the Thorns cutscene) moved on at once. A script sound
  now counts as playing from the `play_snd` call until it finishes, is stopped or fails to load.
- Character reflections (`char_underlay` with `flip_y`) jumped on every animation change: they
  used the parent's animation offset and frame height unmirrored. A reflection is now mirrored
  about its anchor, so it follows the parent's pose (e.g. Camellia's reflection in VS Camellia).
- Week 6 stage background turning grey after dialogue ends: `tick_dialogue_system`'s sprite query
  lacked a filter for dialogue markers (`DialogueBackdropVisual`, `DialogueBoxVisual`,
  `DialogueSpeakerVisual`), so the dialogue outro fade zeroed the alpha of every `Sprite` in the
  world (leaving only characters whose tints are re-synced each frame) and also double-ticked
  non-dialogue `AnimationController`s during dialogue.
- Light or dark fringes around the edges of scaled or sub-pixel sprites (for example the
  Story Mode difficulty images): bilinear filtering mixed the colour stored in fully
  transparent texels (often white) into the edge. Every filtered texture now gets an alpha
  bleed pass at load time (transparent texels next to visible ones take their colour; nothing
  visible changes), the same result Flixel gets from premultiplied textures. Pixel-art
  (nearest) textures are untouched. Filtered textures are now always decoded by the engine's
  loader, also at `High` quality; `TEXTURE_ENCODER_VERSION` is 2, so the BC3 disk cache is
  rebuilt once.
- Story Mode difficulty images are placed with their edges on whole pixels. An odd-sized
  image (e.g. 265 px wide) centred on a whole pixel was drawn half a pixel off and blurred.
- A `PlayAnimation` song event (or script `play_anim` / actor command) firing on the same tick
  as `swap_char` / `ChangeCharacter` now applies to the newly swapped character instead of the
  despawned previous one: native song-event ECS commands run after script hook commands on the
  same frame, `SwapChar` registers the spawned entity in `pending_chars` under its role aliases
  and id, and already-despawned actors are skipped during that batch.
- A song whose metadata names an audio stem that does not exist (for example a missing
  `Voices.ogg`) no longer hangs on the loading screen: the song audio mix waited forever for
  the failed stem. Stems that fail to load are now dropped with a warning and the song plays
  without them.
- Script `char_id("bf" | "dad" | "gf")` now returns the character currently in that slot, as
  V-Slice's `getDad().characterId` does. It returned the chart's character even after
  `swap_char` or a ChangeCharacter event, so scripts that mirror the current character (for
  example echo/ghost copies) used the wrong one.
- Note sprite pools grow at runtime when a frame has more visible notes or holds than
  sprites. They were capped at 128 note heads / 64 holds per strumline and the extra notes were
  silently not drawn, which dense charts (more than ~80 notes per second per side) hit. The
  warm pool is now sized up to 512 / 256 from the chart; growth covers script-added notes and
  scroll-speed changes. The pool sync also looks up assigned notes by binary search instead of
  a linear scan per note.
- Two overlapping holds on one lane (stacked or malformed charts) left the replaced hold alive
  forever, in V-Slice scoring and on the opponent strumline. That pinned the active note window
  for the rest of the song, so every later frame walked more notes. The replaced hold is now
  retired when the new one takes the lane.
- `add_dynamic_note` inserts the note at its sorted position and shifts the stored note indices
  (active holds, vwoosh tweens, pending spawns, spawn window) instead of re-sorting the whole
  strumline and resetting the active window to 0. Re-sorting cost ~6.6 ms per note on a 1M-note
  chart and could re-emit already spawned notes because `next_note_index` was not adjusted.

### Changed
- `pico.json`: Pico's Good results animation starts on `intro`, `intro cass` (20%) or
  `intro fat gf` (5%) and loops on `loop`; its Good, Great and Excellent animations scale the
  flash symbols up. `bf.json`: the safe-mode Perfect animation names its atlas (`bed`).
  `2hot`, `blazin`, `darnell` and `lit-up` use the `bonus-weekend1` sticker pack (the `bf-*`
  difficulties keep Boyfriend's), `tutorial` the `bonus-tutorial` pack.
- Difficulties are a fixed set: `easy`, `normal`, `hard`, `erect` and `nightmare`, optionally
  under a character variation (`pico-hard`); see `play/song/difficulty.rs`. Loading a chart in
  any other difficulty fails (command line, `load_song`, editor bridge, hot reload); Freeplay,
  Story Mode and the pause menu offer only these and log the chart keys they ignore; scripts
  get an error from `load_song` and `set_story_diff_image` with another id. A mod that wants a
  difficulty of its own changes the image of one of these, as before. Difficulty keys are
  matched case-insensitively. Freeplay and the pause menu sort difficulties easiest first,
  then by variation.
- `TextOutline` also outlines the coloured parts of a text (`TextSpan` children, mirrored as
  spans of every outline copy and kept in sync) and follows its `TextBounds` wrap width.
- Engine code is now licensed under GPL-3.0-or-later instead of MIT OR Apache-2.0
  (`Cargo.toml`, new `LICENSE`, README and GOAL). Game assets keep their original licences.
- Audio plays through miniaudio instead of Bevy's audio (rodio + cpal): `core::audio::backend`
  opens the output device with miniaudio, mixes sounds with the engine's own mixer (channel
  mapping, linear resampling, volume, speed, pause, seek) and provides the `AudioPlayer` /
  `PlaybackSettings` / `AudioSink` / `Volume` API the engine used from `bevy_audio`, with the
  same behaviour. miniaudio decodes Ogg Vorbis (its bundled stb_vorbis), WAV, MP3 and FLAC,
  and every codec now seeks natively: song stems no longer need the Ogg page-cut seeking, and
  `PlaybackMode::Loop` restarts by seeking instead of buffering the decoded track. Vorbis
  files whose granule positions do not start at 0 are handled, so seeks stay sample-exact
  (stb_vorbis seeks by granule). Without a usable device, playback falls back to miniaudio's
  null device so songs still advance (and one-shot sounds still finish) in silence. New
  dependency `maudio-sys` =0.1.10 (MIT; bundles miniaudio 0.11.26 and stb_vorbis, public
  domain / MIT-0, compiled with the `cc` crate, so building needs a C compiler; about 1 s in
  a dev build; its high-level engine is not compiled).
- Freeplay, Story Mode, Options and the pause menu now follow the Genesis Engine UI instead of
  the plain text overlays (Freeplay/Story/Options) and the V-Slice pause layout. Each menu
  screen has its own drawing module; input stays in `src/ui/main_menu.rs`.
  - Freeplay (`src/ui/freeplay_menu.rs`): Alphabet song list sliding around the selection,
    `menu-desat` background tinted with the song's week colour, black top-right box with
    `< DIFFICULTY >`, score and accuracy. The difficulty is global (as in Genesis): Left/Right
    filter the list to the songs that have it. Songs are ordered by week, then the remaining
    song folders. A confirmed song flickers for 1.1 s before the song loads.
  - Story Mode (`src/ui/story_menu.rs`): black top bar (level score, week name), week-coloured
    band with the level's props dancing to the menu BPM (`confirm` animation on accept), week
    title images stacked around the selection, pink `TRACKS` list and the difficulty image
    between the story arrows. A confirmed week flashes cyan for 1.5 s before the song loads.
    Default story difficulty is now Normal.
  - Options (`src/ui/options_menu.rs`): translucent panel with category tabs (cyan underline on
    the active one, Q/E or Page Up/Down switch category), option cards with a scrollbar, and a
    sidebar with the value preview and a description box.
  - Pause menu: 0.75 black backdrop, upper-case Alphabet entries stepping left away from the
    centred selection with a small pop on select, song / credit / difficulty in VCR 36 px at the
    top right and `[elapsed / length]` at the bottom right; the offset hint moved to the bottom
    left. Artist and charter alternate every 2.5 s only when the chart names a charter.
  - Tests: `tests/unit/genesis_menus.rs`.

### Fixed
- Windows `Verify` unit test crash (`STATUS_ACCESS_VIOLATION`): run all `tests/unit/play_plugin.rs`
  tests that instantiate `bevy::audio::AudioPlugin` on a single persistent OS thread so `cpal`
  0.17's global WASAPI `IMMDeviceEnumerator` is never invalidated by a short-lived test thread
  calling `CoUninitialize()` on exit.
- Windows `cargo lint` (`clippy::unnecessary_lazy_evaluations`): replaced `bool::then` with
  `bool::then_some` in `crates/heaven-app/src/process_memory.rs`.
- Controllers were never detected: `GilrsPlugin` (Bevy's gamepad backend) was disabled in
  `crates/heaven-app` by an old performance pass. It is enabled again; measured release CPU in
  `bopeebo` is unchanged (73% vs 72% of one core).
- Controller `Auto` device choice prefers real controllers over keyboard/mouse/RGB-controller
  interfaces the OS also reports as gamepads (e.g. "NuPhy Kick75 IO System Control"); those
  remain selectable by name.
- Menu, pause and looped dialogue music no longer grow RAM while they play. Bevy's
  `PlaybackMode::Loop` wraps the decoder in rodio's `Buffered`, which keeps every decoded
  sample: idling in Freeplay grew RSS by ~0.4 MB/s for the 113 s of `freaky-menu.ogg`
  (+43 MB, measured), on every return to the menu. Looping music now uses the new
  `core::audio::LoopingAudio` asset (`src/core/audio/looping.rs`), played with
  `PlaybackMode::Once` through rodio's `LoopedDecoder`, which restarts the decoder instead of
  buffering, so only the compressed file stays in memory. Tests: `tests/unit/looping_audio.rs`.
- Bevy's glyph atlases (`FontAtlasSet`, 1 MiB each with a kept CPU copy, one per font, size
  and style) are dropped when leaving PlayState (`clear_glyph_atlases_on_play_exit` in
  `src/ui/menu_shared.rs`); every `TextLayout` is marked changed so on-screen text is
  re-rasterized the same frame. Song and mod text no longer stays resident in the menus: after
  `spaghetti-lua` the menu returns to 38 images / 9 CPU-side copies instead of 40 / 11.
- The pause music's random start offset now works. lewton (Bevy's Vorbis decoder) and the
  old `Buffered` loop both rejected `try_seek`, and the error was ignored; `LoopingAudio`
  decodes forward from the start when the format cannot seek.
- `framerate` preference now caps the frame rate (`src/core/frame_limiter.rs`,
  `FrameLimiterPlugin`), applied live unless `unlockedFramerate` is enabled and without fighting
  VSync or pause power mode. Process CPU in `bopeebo` at 145 FPS dropped from 227–261% to 63.8%
  (66.0% in `stress`).
- Weekend 1 rain shader (`RainCameraEffect`) no longer freezes after loading or clearing shaders;
  `iTime` now advances continuously across song reloads.
- Weekend 1 fog layers (`mist0`–`mist5`) in `phillyStreets` and `phillyStreetsErect` now render
  with additive blending.
- Story Mode cutscenes and Week 6 dialogues no longer trigger when launching songs from Freeplay
  (keeping `spaghetti` and Week 6 Pico Mix dialogues).
- Story Mode playlist progression now advances cleanly from one song to the next instead of
  stalling after the first song.
- `OverlayCamera` is now deactivated and `CameraFlashOverlay` entities are hidden when exiting
  `Play` to menus, preventing `overlay_fade` / `fade` overlays from persisting over menu screens.
- `camera.bop_multiplier` now decays back to `1.0` in `PlayState::advance_tweens` even when
  `zoom_rate == 0.0`, preventing custom step-based camera bop scripts from accumulating zoom.
- `compose_flx_piece_bevy_affine` now treats an absent `AN.STI` stage matrix as identity when
  `applyStageMatrix` is enabled, preserving Animate-space piece bounds.
- Cutscene video: `find_ffmpeg` always returned `Some("ffmpeg")` without checking that it
  runs, so a broken ffmpeg in `PATH` (e.g. a wrapper missing shared libraries) made cutscenes
  silently lose audio/subtitles. It now probes `ffmpeg -version` for the binary next to the
  executable and then every `PATH` entry, picks the first that works, and caches the result.
- Test build no longer depends on a gitignored folder: `tests/unit/` (included by
  `src/main.rs` under `cfg(test)`) is now versioned, so `cargo test` compiles on a clean clone.

### Changed
- Song audio now streams incrementally from compressed stems kept in memory instead of decoding
  every stem to full `i16` PCM up front (`src/core/audio/decode.rs`, `stream.rs`, `mixer.rs`,
  `player.rs`). One lockstep decode worker per song fills 2-second ring buffers (~0.38 MiB per
  48 kHz stereo stem) with stateful streaming resampling and sample-exact Ogg Vorbis page-cut
  seeking, keeping the `cursor_frames` clock and mixed output sample-identical while cutting
  song PCM memory from ~40–66 MB to ~1.0–1.1 MiB. Short SFX stay on `PcmSfxCache`.
- Gameplay, UI and shader auxiliary textures now load GPU-only (`RenderAssetUsages::RENDER_WORLD`,
  dropping CPU pixel copies after upload), with load-time nearest samplers for pixel art and
  pre-upload `convert_screen_image_to_alpha` for screen/additive splashes. CPU-retained image
  bytes in `stress` dropped from 102.7 MB to 5.0 MiB (Bevy font atlases only).
- `AnimateAtlas::take_baked_bevy_images` and `drop_baked_pixels` move/free baked clipped-layer
  mask sheets instead of cloning RGBA buffers onto the CPU heap; removed the cloning
  `baked_bevy_images` / `load_animate_textures` helpers.
- Release profile (`Cargo.toml` `[profile.release]`) now enables `lto = "fat"`,
  `codegen-units = 1`, and `strip = true`, reducing the Linux release binary from 168 MB to
  71 MB (and mapped file memory along with it).
- Hot-reload file watcher (`heaven-hmr-watch`) now runs only in debug builds by default; pass
  `--hot-reload` / `--no-hot-reload` to override.
- On Linux, when a GPU with an installed Vulkan driver is detected and the user has not set any
  `VK_*` driver selection/disable variable, the engine sets
  `VK_LOADER_DRIVERS_DISABLE=lvp_icd*,radeon_icd*` (keeping `radeon_icd*` when an AMD GPU is
  present), avoiding ~27.8 MiB of unused `libLLVM` / Mesa software-driver mappings.
- Chart loading (`src/play/song/mod.rs`) now parses only the selected difficulty from
  `notes.json` (~2× faster, ~8× less peak allocation on large charts) while still syntax-checking
  the rest of the file.
- Settings are now defined in a single categorized registry (`src/core/preferences/registry.rs`);
  preference get/set, aliases, defaults and scripting keys derive from it, and the Options menu
  is generated from the registry grouped under 11 category headers (General, Gameplay, Controls,
  Display & Graphics, Performance, Audio & Timing, Accessibility & Visual Effects, Subtitles &
  Lyrics, Screenshots, Debug, Mods).
- Deferred heap trimming (`request_heap_trim`) now also triggers on in-play song reloads
  (`src/play/plugin/tick.rs`).
- Story Mode transitions between songs in a week now skip `LoadingScreen` (matching V-Slice),
  and finishing a week or Freeplay song automatically returns to `StorySelect` or
  `FreeplaySelect` respectively.
- Botplay normal-note tap hold duration (`BOT_TAP_RELEASE_MS`) set to `95.0` ms, cancelling
  early when another note in the same lane arrives within that window.
- Whole tree formatted with `cargo fmt`; Clippy now passes with `-D warnings` on all targets.
  `clippy::type_complexity` and `clippy::too_many_arguments` are allowed crate-wide because
  idiomatic Bevy systems trigger them (comment in `src/main.rs`).
- `ScriptCommand::ConfigureSubtitles.patch`, `ClipVisual::Composite.clip` and
  `ClipVisual::Composite.anim_data` are boxed, so those enums no longer reserve ~450/~280
  bytes for every value.
- Small Clippy-driven rewrites with identical behaviour: iterator loops instead of index
  loops over fixed 4-lane arrays, `matches!`, `position`, struct-update syntax.
- Tests that need local-only data (`mods/spaghetti-lua`, `mods/vs-camellia`, a working
  ffmpeg) are `#[ignore]`d with a reason and now fail instead of silently passing when that
  data is missing. Run them with `cargo test-all`.
- CI (`.github/workflows/verify.yml`) rewritten: changelog check, `cargo fmt --check`, and
  `cargo lint` + `cargo test --locked` on Linux and Windows with dependency caching. It no
  longer calls the removed `cargo xtask` / `tools/workflow*.py`.
- `.cargo/config.toml`: replaced the dead `xtask` alias with `lint` and `test-all`.
- Documentation rewritten to match the code: `README.md`, `docs/ARCHITECTURE.md` (new),
  `docs/TESTING.md` (new), `docs/GOAL.md` (Rhai + Lua scripting, open decisions),
  `docs/CLI-FLAGS.md` (English, adds `--loop`, `--kb`, `--capture-*`, `--editor-*`,
  `--test-crash`, `HEAVEN_CRASH_DIALOG`, `HEAVEN_COMPOSER_BIN`; removes the non-existent
  `HEAVEN_ASSETS_DIR`).

### Added
- Xbox controller support (`src/core/input/gamepad.rs`, Bevy's gilrs backend, already in the
  build: no new dependency). The active controller's buttons are turned into the game's actions
  by pressing each action's primary key in `ButtonInput<KeyCode>` right after Bevy's input
  systems, so menus, gameplay, pause, dialogue and precise note timing all accept the controller
  in the same frame without per-system code. Note actions are injected only while a song is
  being played and menu actions elsewhere, because note and menu keys overlap (otherwise A =
  Note Down would also scroll menus). Default layout: D-pad/X/A/Y/B and LT/LB/RB/RT play notes,
  D-pad and left stick navigate, A or Menu accepts, B goes back, Menu pauses. Device choice:
  Auto (last used controller, else the first connected), keyboard only, or a named controller.
  New preferences `gamepadBindings` (action -> inputs) and `gamepadDevice` (`auto`/`none`/name).
- Options > Controls > Controller Setup (`src/ui/controller_setup.rs`), a temporary screen:
  live controller map (buttons, D-pad, analog triggers, stick positions), the held inputs and
  resulting actions, the binding list with remapping (Enter/A then press a button to add it,
  or a bound button to remove it; Backspace clears; reset to defaults), connection status and an
  input device selector for when the controller is not picked automatically.
- Editor bridge protocol 1.2.0: `screenshot { path }` saves a PNG of the window in any scene,
  and `open_menu` accepts `controller`.
- Direct dependency on `rodio` 0.22.2 (MIT/Apache-2.0), the version Bevy's audio already
  builds, with no extra features; no new build cost. Needed for `LoopedDecoder`.
- `src/core/render/texture_quality.rs` (`TextureQualityPlugin`, `load_texture`): central GPU-only
  texture loader with optional BC3 (DXT5) sRGB GPU compression (`Options → Performance → Texture
  Quality`: `High` / `Compressed` / `Low`) using pure-Rust `texpresso` 2.0.2 (MIT,
  `default-features = false`, minimal build cost, no native dependencies), atomic disk cache
  under `userdata/texture-cache/`, automatic fallback to RGBA8 when BC is unsupported, and
  `PlayPreloadTracker` synchronization for async processed textures. Pixel art is never
  compressed; `Low` currently logs once and maps to `Compressed` until scaled atlas layouts exist.
- Performance overlay (`heaven-app`) now shows both resident (`RAM`) and private/anonymous (`PRIV`:
  Linux `RssAnon`, Windows `PrivateUsage`) memory; added `HEAVEN_WGPU_MEMORY_HINTS`
  (`performance` / `memory`).
- `MemReportPlugin` (`HEAVEN_MEM_REPORT=1`, `HEAVEN_MEM_REPORT_INTERVAL`) and `PlayLoadPipeline`
  per-step load timing logs (`[LoadPipeline]`), reporting process memory split, `/dev/*` GPU
  driver mappings, entity/asset counters, CPU-side image copies, streaming song PCM & compressed
  bytes, and SFX PCM bytes.
- Editor bridge protocol `1.1.0` automation and profiling requests (`exit_to_menu`, `open_menu`
  including `title`, `menu_launch`, `mem_report`, `trim_heap`) plus Linux profiling scripts
  `scripts/mem-sample.sh` and `scripts/mem-cycle.py`.
- `--hot-reload` / `--no-hot-reload` CLI flags.
- Unit test suites in `tests/unit/audio_streaming.rs`, `tests/unit/texture_memory.rs`,
  `tests/unit/settings_registry.rs`, `tests/unit/runtime_perf.rs`, `tests/unit/mem_report.rs`,
  plus expanded leak-cycle and editor-bridge tests.
- Support for V-Slice `audio.timeChanges` BPM changes in song metadata (`ResolvedAudioConfig`,
  `AudioMetaLayer`, `PlayState::new`, and chart hot-reload), wired into
  `Conductor::map_time_changes`.
- `CHANGELOG.md`, `scripts/check-changelog.sh` and `scripts/hooks/pre-commit`
  (enable with `git config core.hooksPath scripts/hooks`).

### Removed
- Release packages from the `Build Heaven Engine` workflow: the `release` profile no longer checks
  out the full tree or uploads `HeavenEngine-<label>-<platform>.zip` with `assets/`, `mods/`,
  `LICENSE` and `README.md`; the workflow only builds and uploads the bare executable artifacts.
- `assets/ui/shaders/`: the add, darken, multiply, subtract, invert and replace colour shaders
  and their `*ColorShader.hxc` wrappers. Nothing loads them and they do not come from the base
  game's assets.
- rodio and lewton (and through them cpal, alsa-sys, `ogg`, `dasp_sample` and `bevy_audio`):
  replaced by miniaudio and the engine's own mixer (see Changed). Bevy's `audio` feature is
  off, and the CI no longer installs `libasound2-dev` (miniaudio loads PulseAudio/PipeWire/ALSA
  at run time). Some of them still appear in `Cargo.lock` as unused optional dependencies of
  Bevy; none is built.
- Unused helpers `in_title_scene`, `in_main_menu_scene` and the duplicate
  `MenuGameplayOptions::subtitle_idle_label`.
