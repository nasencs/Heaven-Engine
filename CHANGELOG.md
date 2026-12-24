# Changelog

Every change that is not documentation-only gets an entry here, in the same commit
(enforced by CI and `scripts/hooks/pre-commit`). Newest first. Group entries under
Added / Changed / Fixed / Removed and say *why* when it is not obvious.
History before this file exists only in `git log`.

## [Unreleased]

### Added

- Scripting: a prop spawned or moved (`prop_z`) to a z beyond -1000..1000, where no camera draws it, logs a warning naming the prop; QT: Rewired's outros and flashes used V-Slice `zIndex` values such as 99999 as z and were silently invisible.
- `char_attach_atlas(target, id, symbol, path, true)` hides what the placeholder symbol draws itself (V-Slice scripts hide it by hand; QT: Rewired's CG5 showed a second, red guide mouth).
- Scripting: `copy_shader(from, to)` gives a target the built-in sprite shader (drop shadow,
  adjust color, wiggle, ...) another target has now, or removes its shader when the source has
  none, for Flixel scripts that share a shader between sprites (`a.shader = b.shader`).
- Character dance and animation control for scripts, found missing while porting QT: Rewired:
  `set_idle_suffix(t, suffix)` changes only the dance animations (V-Slice `idleSuffix`;
  `char_suffix` also changes the sing ones), `set_dance_alternate(t, alternate | nil)` forces
  `danceLeft`/`danceRight` alternation on or off (V-Slice `shouldAlternate`; reset on retry),
  and `pause_anim(t)` / `resume_anim(t)` hold a character's or prop's animation on its frame
  (Flixel `curAnim.pause()`; playing another animation releases it).
- `set_story_level_order(level_id, priority)` sorts Story Mode levels (lower first), as
  `set_freeplay_order` does for Freeplay; Freeplay's level grouping follows it. Mod levels are
  otherwise listed by file name, which put a mod's bonus week before its main one.
- `set_story_level_tracks(level_id, names)` changes the names Story Mode lists under "TRACKS"
  without changing the level's playlist (V-Slice `Level.getSongDisplayNames`), so a level can
  hide a song's name until it is beaten or label a collab.
- Mod key bindings: `mod_pref_key(k, label, desc, default)` (or `mod_pref_register` with
  `type: "key"`) declares a key preference with a primary and an alternate key, listed under
  Options > Controls and rebound there like the note keys; `key_down` / `key_hit` / `key_up`
  now also take an array of key names, so `key_hit(mod_pref(k))` checks it. V-Slice mods kept
  such keys in `Save.modOptions` with their own Controls row (QT: Rewired's dodge key).
- Video props: `spawn_video` / `spawn_hud_video(id, path, x, y, z)` show a video as a script
  prop (paused on its first frame; position, scale, alpha, camera, z and tweens through the prop
  functions), `resume_video`, `pause_video` and `seek_video(id, ms)` control it, and
  `on_video_end` reports its end. It holds while the game is paused or in Game Over. V-Slice
  mods play videos inside songs with `FunkinVideoSprite` (QT: Rewired's Obliterated); before,
  only `play_video`'s full-screen cutscene existed, which stops the song.
- Scriptable Game Over: `on_game_over_confirm(e)` runs when the player confirms a retry and
  can pick the confirm animation (`e.anim`), the seconds before the fade out (`e.delay`) or
  cancel it; `set_gameover_can_retry(bool)` holds the screen; `set_gameover_follow(false)`
  stops the drift to the dying character and runs script camera moves (follow, zoom, bop,
  shake, camera tweens) instead; `set_gameover_quote(path[, subtitles[, delay_s]])` shows an
  `.srt`/`.lrc` with the quote and can start it after the loop. Subtitles now update during the
  Game Over, and script props keep their `prop_vel` motion there. V-Slice mods script the
  `GameOverSubState` this way (QT: Rewired's sawblade and collab deaths).
- Mod enum preferences take `{id, name}` choices: the menu shows `name` and stores `id`, as
  V-Slice's `createPrefItemEnum` maps a shown name to a value.
- Scripting APIs for porting V-Slice mods (needed by QT: Rewired), in Rhai and Lua:
  - Note parameters: V-Slice notes' `p: [{"n", "v"}]` are kept and reach scripts as `e.params`
    (`on_hit`, `on_opp_hit`, `on_miss`, `on_hold_drop`, `on_note_spawn`, `on_note_incoming`),
    in `notes()`, in `on_song_loaded`'s note list and as `add_note`'s optional fifth argument.
    A chart note whose `p` is that list (or that has no `p`) takes its side from `d` as in
    V-Slice (0-3 player, 4-7 opponent); notes with `"pl"` / `"op"` read as before. They were
    dropped, so a note kind that depends on them (GO GO GO's singers) could not work.
  - `popup(name)` with a name other than the five judgements shows the popup skin's
    `ui.judgments.<name>` image (V-Slice mods' `dodged` popup).
  - `char_attach_pose(t, id, x, y, angle[, scale | sx, sy])`: attachments scale about their
    centre, as Flixel's default origin does (CG5's lip-sync is 1.06x).
  - `play_snd(..., start_ms)` starts a sound part way through (`PlaybackSettings::start_position`
    in the audio backend, seeking before the first sample).
  - `set_hud_element_alpha(name, alpha[, s, ease])` / `hud_element_alpha(name)`: per-element
    opacity of the health bar, its background, the score text and the icons, on top of the HUD
    fade and kept across retries like `hud_element_visible`.
  - `set_pause_music_suffix(suffix)` (V-Slice `PauseSubState.musicSuffix`) and
    `add_pause_credit(text)` (extra lines under the artist on the pause screen).
  - `exit_song([menu])` leaves the song for the main menu, Story Mode or Freeplay, as the pause
    menu's Exit to Menu does.
  - `set_text_spans(id, [[text, hex], ...])`: a script text in coloured parts (`TextSpan`s).
  - `vibrate(s[, amplitude])`: rumbles the active controller through Bevy's gilrs backend,
    only with the haptics preference on "All" and scaled by its intensity.
- Alternate instrumentals (V-Slice `playData.characters.altInstrumentals` and
  `Song.listAltInstrumentalIds`): a chart's `audio.altInstrumentals` in `chart/meta.json` maps
  ids to instrumental stems shaped like `audio.instrumental`. Confirming a Freeplay chart that
  has some opens V-Slice's instrumental selector (`CapsuleOptionsMenu`: left/right, accept,
  back); the choice plays instead of the chart's own and is kept on retries and difficulty
  changes of the same song. An id the chart lacks plays the chart's own instrumental. The
  selector is drawn with plain shapes and text until the `instBox` art is in the assets.
- Freeplay script hooks and APIs for it, general so any mod can build its own rules:
  - `on_freeplay_instrumentals(e)`: before the selector opens; scripts replace
    `e.instrumentals` (ids, or `{id, name}` maps) to add, hide or rename choices, as mods
    override `listAltInstrumentalIds`.
  - `on_freeplay_confirm(e)` now runs after the choice, with `e.instrumental` (V-Slice's
    `onSongSelected` comes after it too); it and the select/close hooks also get `e.level`, the
    story level the song is listed under.
  - `load_song(song[, difficulty[, variation[, instrumental]]])` works on the menus: it starts
    the song like a Freeplay pick (from `on_freeplay_confirm` after `e.cancel()`, to play
    another chart or song instead). `nil` skips an argument. In a song it takes the new
    instrumental argument too.
  - `instrumental()`: the alternate instrumental playing (`""` for the chart's own).
  - `song_beaten(song[, difficulties[, variation]])` and `level_beaten(level[, difficulties[,
    variation]])`: V-Slice's `Save.hasBeatenSong` / `hasBeatenLevel` over the save (a positive
    score on any of the difficulties, easy/normal/hard by default), in menus and songs.
  - `date()`: the local date and time (`year`, `month`, `day`, `hour`, `minute`, `second`,
    `weekday`), for dated events. Read through the C library's `localtime_r`
    (`_localtime64_s` on Windows) that the platform already links; no new dependency.
  - `set_freeplay_text` slots `rating:<song>[:<difficulty>]` (text in place of the capsule's
    rating digits, the stars and the exact rating, e.g. `??`), `card:1`–`card:3` (the backing
    card's scrolling texts) and `instrumental` (the selector's label). They update live,
    without rebuilding the Freeplay screen.
- Freeplay shows the song's exact rating with two decimals, small and translucent, between the
  stars and the album.
- Fire tiers for the rating (the engine's own scale; V-Slice stops at 15): plain stars up to
  10, a burning star per point from 11 to 20 in V-Slice's original blue fire, and purple fire
  replacing it star by star from 21 to 30 (new sheet
  `ui/freeplay/difficulty/freeplay-fire-purple`, the blue sheet and lit star hue-shifted).
  Above 30 a `+` with the purple star's outline follows the last star, tilted like the star
  row.
- Pico's Freeplay card (`ui::freeplay::pico_card`, V-Slice `backcard-pico`): scrolling gun
  blueprints, the glow on the beat, its blue colour, its exits and the shooting animation when a
  song is confirmed. It used to show Boyfriend's scrolling texts. The difficulty arrows now also
  use the style's own `difficultySelector` sheet.
- Character select (`ui::char_select`, V-Slice `preview/public-playtest`), opened from the
  V-Slice Freeplay by tapping `TAB` (holding it still opens the side panel). Every playable
  character with a `charSelect` section gets a slot and the grid grows by pages of nine, so mods
  can add any number of them. Includes the first-time video, unlock animations, locked slots,
  confirm and undo, and the transition in both directions. The chosen character is saved and
  restored. Not ported: Nene's audio visualizer and Pico's scripted unlock condition (the file's
  `unlocked` is used); `overlay` layers are drawn as `multiply`.
- Save fields `charactersSeen`, `oldChar` and `freeplayCharacter`, `SpriteFilter::ScreenFade`
  (soft vertical clip), `MenuSharedState::music_pitch`, and the menu state name
  `character_select` for scripts and the editor bridge.
- Black wipe between the main menu and Story Mode, both ways (`ui::screen_fade`, V-Slice's
  `BlackScreen(Fade(North), Fade(South))`); it hides the loading of the next screen.
- `freeplayMenu` preference (Options > General > Freeplay Menu): V-Slice or the previous Genesis
  Freeplay screen. A mod's `freeplay_view` or a script's `set_freeplay_view` still wins.
- V-Slice Freeplay confirm sequence (`BackingCard.confirm`): the DJ plays `confirm`, the card and
  the background darken, the card's phrases and glows light up, and the song starts after the
  style's `startDelay` and a 0.2 s fade.
- Editor bridge request `preview_freeplay_rank` (protocol 1.5.0): from the main menu, opens
  Freeplay as if Results returned a personal best for a song, to iterate on the new-rank
  animation.
- Editor bridge `press_keys` request (protocol `1.4.0`): `{"keys": ["ArrowDown", "Enter"]}`
  taps each key as real keyboard input, one frame pressed and the next released, in any scene,
  so automation can drive menus (key names as in `controls.json`; an unknown name rejects the
  request).
- Freeplay replay list and scripting API (Rhai and Lua): pressing `R` on a song capsule opens
  a replay list overlay (`Up`/`Down` to pick, `Enter` to watch via `PendingSongLaunch::replay`,
  `R`/`Esc` to close) backed by `list_song_replays`. Added canonical hooks `on_freeplay_open`,
  `on_freeplay_select`, cancelable `on_freeplay_confirm`, and `on_freeplay_close`, plus
  `set_freeplay_view`, `set_freeplay_style`, `set_freeplay_bg`, `set_freeplay_backing_color`,
  `set_freeplay_hidden`, `set_freeplay_text`, and `spawn_freeplay_sprite` (alongside existing
  `set_freeplay_locked` and `set_freeplay_order`). Updated `SCRIPT_API_CATALOG`,
  `docs/SCRIPTING-API.md`, `docs/SCRIPTING-API-ES.md`, and regenerated `docs/heaven_api.lua`.
- V-Slice Freeplay visual polish from screenshot review: fixed a duplicate-`Visibility` bundle
  panic on capsule glow text, set the DJ Animate atlas to `apply_stage_matrix: true` at
  `[0, 0]`, selected settled digital-number frames scaled to `0.35` beside `clear-box`, aligned
  `5by7` capsule titles with matching-size glow text, added `difficulty-selector` arrows,
  repositioned rating stars above the album roll, shadowed the bottom controls hint, rendered
  the full pink/orange V-Slice backing card (`back.png`, scrolling `text1`/`text2`/`text3`
  banners, beat-synced `beat-glow.png`), added pixel opponent icons, small BPM and big rating
  digits on capsules, `freeplay-stars` + animated `freeplay-flame` stars/flames, 5-slot
  `LetterSort` bar with `mini-arrow` and `separator`, and offscreen `RenderTarget` text
  texture for real GPU `GaussianBlur` + `ADD` glow on the selected capsule.
- V-Slice Freeplay view (`ui::freeplay::{model, vslice, genesis}`), now the default Freeplay
  screen: angled masked background (`AngleMask`), backing card, `freeplayDJ` Animate atlas
  (`PlayableCharacterData::freeplay_dj`), album roll, difficulty selector and dots, digital
  number score display, `freeplay-clear` bitmap completion percentage (`utils::alphabet`),
  rating stars and flames (`0–15`, flames from `10`), scrolling capsules with Random at slot 0,
  favorites (`F`, persisted in `save.json`), letter sort (`Q`/`E`), glowing selected capsule
  text (`GaussianBlur` + `ADD` via `MenuSpriteFx`), background thread rating calculation, and
  return-from-results song reselection, DJ `fistPump`/`loss` and rank slam (`rank-vignette`,
  `sparks`, `sparks-add`, slam SFX). Mods can opt into the Genesis view via `freeplay_view =
  "genesis"` in `mod.toml`.
- Freeplay audio previews (`ui::freeplay_preview`): hovering a song in Freeplay loops the
  selected variation's instrumental over its `[previewStart, previewEnd]` window (fractions of
  the duration, defaulting to `0.0` and `0.2`; legacy values `> 1` are converted from
  milliseconds using the track duration; V-Slice fallback rules apply) with 2 s fade-in/out and
  a 0.25 s scroll debounce, and restores `freaky-menu.ogg` on exit. `previewStart`/`previewEnd`
  are now read from `meta.json` (`base` and `difficulties.<id>`). `LoopingAudio` supports
  normalized frame ranges without buffering decoded PCM (`from_audio_source_range`,
  `source_duration_ms`). `MenuSharedState` now supports bidirectional volume fading, playing an
  already-built `LoopingAudio` (`play_menu_music_asset`), and carries a `Conductor` synced to
  the active menu or preview track's BPM and time changes. `request_random_preview` plays
  `freeplay-random.ogg` (145 BPM) for the upcoming V-Slice view's Random capsule.
- Menu building blocks for the V-Slice Freeplay and Character Select screens, usable in every
  scene: `MenuSpriteFx` (blend mode plus filters on a menu sprite, through the gameplay sprite
  material); four V-Slice menu shaders in the sprite shader (`AngleMask`, `PureColor`,
  `BlueFade`, `VerticalFadeShader`, as `SpriteFilter` variants), and several filters on one
  sprite at once (`SpriteShaderConfig::with_filter`); Flixel-style tweens of menu sprites
  (`ui::tween`) with V-Slice's exit movers; `FlxTrail`-style ghost trails (`ui::trail`). No
  screen uses them yet. The sprite shader uniform gained three `vec4`s at its end (`filter_2`
  to `filter_4`): mod WESL shaders that declare the old, shorter struct keep working.
- Freeplay difficulty ratings computed by the engine (`play::song::rating`) from the player
  notes: a strain model of our own in the spirit of osu!mania's and Quaver's (lane strain for
  jacks, overall strain for density and chords, extra for notes pressed during a hold; BPM,
  scroll speed and where the chart starts do not matter), scaled to V-Slice's numbers by a fit
  to its hand-made ratings of the base game charts (mean error 0.95 over 166 charts). Modders
  can only raise it, per difficulty, with `difficulties.<id>.ratingBonus` in `meta.json`; a
  negative or non-numeric bonus, or one under `base`, goes to the error panel and is ignored.
  The shown number rounds half up. Nothing displays it yet: the V-Slice Freeplay view will.
- Freeplay data model (`ui::freeplay_data`) shared by both Freeplay views: every chart of a song
  with its variation, player character and album; which charts each playable character lists
  (V-Slice `ownedChars` / `showUnownedChars` rules and variation order), the difficulties it
  offers over all songs and the closest song that has a difficulty; album and Freeplay style
  files. Playable characters now read `showUnownedChars` and `freeplayStyle`. Missing or broken
  album and style files go to the error panel. Only the Genesis view's difficulty list uses it
  for now; the V-Slice view will use the rest.
- Replays (`play::replay`, `.hrp` files in `<user data>/replays/<song>/`): a song whose score is
  saved also records every key pressed or released with its song time (keyboard and controller,
  without pause, restart, volume, fullscreen, screenshot, debug, mod reload keys and Tab), the
  exact inputs the note judgement received, the chart and script hashes, the script RNG seed,
  the settings that change play (scroll, middlescroll, ghost tapping, scoring, offset) and the
  result. Playing one (restart key on the results screen, or `--replay <file>`) replaces the
  keys the song reads, restarts the script RNG from the seed at every attempt, shows `REPLAY`
  where the botplay text goes, changes speed with `[` / `]`, never saves a score, and reports in
  the error panel a changed chart or scripts and a final score that differs from the recorded
  one. `mod.toml` `replayable = false` stops songs that run that mod's scripts from recording.
  New dependencies: `blake3` 1.8.7 (CC0-1.0 OR Apache-2.0) and `flate2` 1.1.11 (MIT OR
  Apache-2.0, pure-Rust miniz_oxide backend), both already built for Bevy at these versions, so
  no extra build cost.
- Score saving (`core::save`, `save.json` in the user data folder): every finished song keeps
  its best score and, separately, the tallies of its best rank (the original game's
  `applySongRank`); story levels keep their best score. Botplay, practice mode, a playback rate the
  player chose (`--rate`, the editor bridge; a rate a script sets is part of the song) and replays
  are not saved, nor are `--capture-*` and editor bridge runs. The file is
  versioned and written atomically, keeps fields it does not know, moves an unparsable file
  aside (`save.corrupt-<time>.json`) and never overwrites a newer version's; problems show in the
  error panel as "your data". The results screen shows `NEW HIGHSCORE` (Freeplay: the song's
  score; story: the level's), the Freeplay box shows the saved score and accuracy, and Story Mode
  the saved level score.
- Missing game files are tracked in one place (`core::missing_assets`): Bevy load failures, the
  chart, character and stage JSON, Sparrow/Packer/Animate atlases, processed textures, dialogue,
  title backgrounds and script-requested props. The error panel (top-left, Backspace / Shift+S)
  now lists them in every scene, with the owner (base game, a mod, or no layer), next to the
  script errors it already showed in gameplay; its keys are cleared from `ButtonInput` so menus
  do not also go back.
- `crash_handler::fatal_missing_files`: a "Missing game files" dialog (same native dialog,
  own heading and text) and report grouped by owner, then exit code 3. Used when the base
  `assets/` folder lacks `ui/` or `gameplay/` (checked before the window opens) and when a
  song's chart cannot be loaded outside `--capture-*` and `--editor-bridge`: before, the play
  scene stayed on its loading message with no way out.
- Scripting functions `set_hud_pos(x, y)` / `hud_pos()` (move the whole HUD in screen pixels,
  like Flixel's `camHUD.x/y`), `set_default_hud_zoom(z)` / `default_hud_zoom()` (the zoom the
  HUD settles back to, V-Slice's `defaultHUDCameraZoom`; until now the HUD always returned to
  1.0, so a script could not hold another zoom) and `lane_home(lane)` (receptor centre before
  `lane_pos` offsets, to lay strumlines out whatever the scroll preferences). New tween props
  `hud_x`, `hud_y` and `default_hud_zoom` on `"cam"`. `set_note` takes an `alpha` field and
  `notes()` reports it, for per-note fades (kept apart from the engine's own miss alpha and
  reset on seek/retry). Needed to port the Psych mod Phantom Train Journey natively.
- Native modcharts (`play::notes::modchart`): 40 StepMania / NotITG-style modifiers (`drunk`,
  `tipsy`, `tornado`, `bumpy`, `beat`, `wave`, `zigzag`, `square`, `vibrate`, `reverse`,
  `centered`, `flip`, `invert`, `stealth`, `dark`, `hidden`, `sudden`, `confusion`, `dizzy`,
  `orient`, `path_angle`, `speed`, `boost`, `brake`, 3D `rotate_x/y/z` with perspective `z`/`fov`,
  `scale`, `alpha`, …) per lane, scheduled on a beat timeline with the new scripting functions
  `set_mod`, `ease_mod`, `set_mod_at`, `ease_mod_at`, `get_mod` and `clear_mods` (Rhai and Lua).
  The timeline is replayed every frame, so seeking and retries are deterministic; live
  `set_mod`/`ease_mod` changes are dropped on retry. Receptors, notes, splashes and hold covers
  follow the path; holds are drawn as path-following meshes (`render::modchart_holds`) while a
  modifier is active. Songs without modifier events keep the previous renderer path unchanged.
  A lane target is a layer over the side value (added, or multiplied for neutral-1 modifiers),
  like StepMania's per-column `movex0` on top of `x`, so per-column and whole-field changes
  can overlap.
  Fading notes glow white like StepMania (full glow at half `stealth`/`hidden`/`sudden`,
  drawn as a sprite/vertex colour above 1, which saturates the texture). 3D field rotations
  turn the strumline around its current middle (with `lane_pos` offsets), and sprites stay
  flat: they are no longer squashed by `cos` of `rotate_x`/`rotate_y`, which made centred
  strumlines orbit like a carousel compared with FunkinModchart.
- `--skip-cutscenes` (alias `--no-cutscenes`) CLI flag, so test runs do not wait through
  cutscenes: `play_video` and `start_dialogue` finish at once, and the new scripting function
  `cutscenes_enabled()` returns `false`, which every built-in song/stage script with a
  cutscene (Week 3 Pico Mix doppelgangers, Week 6, Week 7, Weekend 1, Eggnog Erect, Stress Pico
  Mix ending, sserafim intro) checks before cancelling `on_countdown_start` / `on_song_end`.
- WebAssembly audio effects: `fx_add(target, name, "wasm:<id>")` adds `effects/<id>.wasm`, run
  by an interpreter inside the mixer callback (`core::audio::fx::wasm`), so unlike effect scripts
  it adds no delay and needs no worker thread. The module imports nothing and exports `memory`,
  `buffer`, `process(frames, channels)` and optionally `init(rate)` and `set_param(index, value)`;
  parameters are declared in `effects/<id>.json` (`[["name", min, max, default], ...]`, index =
  order). Each module is sandboxed: memory capped at 4 MiB and an instruction budget per block
  (400 per frame); a module that exceeds it or traps is disabled, plays dry and is reported in
  the script error overlay. Measured on this machine (release): a gain module costs 11 µs per
  1024-frame block. New dependency: `wasmi` 2.0.6 (MIT OR Apache-2.0, pure Rust; default
  features off, adds `wasmparser`, `wasmi_core`/`_ir`/`_collections`, `spin`,
  `string-interner`); dev-dependency `wat` 1 (MIT OR Apache-2.0) to write test modules.
- Generalized sprite cropping API `set_prop_clip(id, x, y, w, h)` and `clear_prop_clip(id)`
  backed by Bevy `Sprite::rect` so progress/timer bars crop cleanly without stretching.
- Generalized camera post-process shader pipeline (`play::shaders::custom_post`,
  `glsl::convert_post` / `load_mod_post_shader`) and scripting API: `set_cam_shader`,
  `cam_shader_val`, `cam_shader_vec`, `clear_cam_shader` supporting WGSL/WESL and OpenFL GLSL
  `.frag` shaders on `game`, `hud`, `overlay`, or named sub-cameras.
- Dynamic secondary / picture-in-picture cameras (`play::camera::sub_camera`) and scripting
  API: `create_cam`, `set_cam_viewport`, `set_cam_pos_id`, `set_cam_zoom_id`, `set_cam_angle_id`,
  `destroy_cam` (logical 1280x720 viewports synced to window physical dimensions).
- Animate atlas per-symbol frame overrides (`evaluate_frame_with_overrides`,
  `CharacterActor::set_symbol_frame`) and scripting API `set_atlas_symbol_frame(target, symbol, frame)`.
- Generalized runtime stage swapping (`play::stage::swap_stage_runtime`, shared with hot-reload)
  and scripting API `swap_stage(stage_id)`.
- Generalized `GameOverConfig` on `PlayState` and scripting API: `set_gameover_suffix`,
  `set_gameover_music`, `set_gameover_sound`, `set_gameover_flash`, `set_gameover_can_exit`.
- A real Game Over screen (`play::game_over`), replacing the frozen stage with "Press R":
  backdrop over the stage, the player's `firstDeath` → `deathLoop` → `deathConfirm` animations
  (with the rare `fakeoutDeath`), the camera moving to the character's `death.cameraOffsets` and
  zooming to `death.cameraZoom`, `death.preTransitionDelay`, the loss sound and `game-over`
  intro/loop/end music of the playable character that owns the player (falling back to `bf` and
  to shorter suffixes), death quotes over lowered music, and confirm (Enter: end jingle, fade
  out, retry; stepped fade with `-pixel` music) or back (Escape: menu, death counter reset).
  Script `on_update`, timers, tweens and character animations keep running on the screen.
- V-Slice's restart animation: restarting a song stops the notes on screen and flies them back
  the way they came (0.5 s, expo-in), the song waits that long, then the first new notes slide
  in (expo-out) as the countdown starts. Retrying from the Game Over screen keeps the pause and
  slide-in only. The arrows no longer fade in again on a retry, only when the song is first
  played, as in V-Slice.
- Middlescroll option (Gameplay settings, `middlescroll` in `preferences.json`): your strumline
  in the middle of the screen, the opponent's on the left at 0.7× size and 35% opacity. It is
  the same layout `set_middlescroll(true)` gives scripts, which used to hide the opponent's
  strumline (the scripts that use it already hide it themselves). A retry returns to the
  preference instead of turning middlescroll off.
- Scripting API `set_gameover_quote(path)`, `set_gameover_char(char_id)` (another character
  shown on the screen) and `set_gameover_bg(hex)`; `set_gameover_suffix(music[, sfx[, anim]])`
  now sets the music, loss-sound and death-animation suffixes separately.
- Base character scripts (`bf`, `bf-pixel`, `bf-holding-gf`, `pico-*`) and `2hot` use these
  APIs instead of `gameover_*` / `death_quote_sfx` globals that nothing read.
- Continuous per-side strumline alpha scripting API `set_strum_alpha(side, alpha)`.
- Cutscene trigger filtering by `difficulties` and `variations` in `play::cutscene::timeline`.
- Full V-Slice cancellation parity for `on_opp_hit` (restoring opponent note, active hold,
  vocals, and character signal) and `on_ghost_miss` (restoring combo/combo_breaks under
  osu!lazer scoring and prior player vocal volume).
- Generalized menu & UI modding APIs on `MenuScriptLook`: `set_freeplay_locked`,
  `set_freeplay_order`, `set_title_bg`, `add_intro_texts`, `set_story_level_name`,
  `set_story_level_songs`, `set_story_level_title`, `set_story_level_bg`,
  `set_story_level_prop`, `set_story_level_variations`, `set_story_selector_arrows`,
  `set_story_variation_nametag`, and `story_variation()` (with `Q`/`E` cycling in Story Mode,
  optional animated arrow/nametag selector UI, and pulsing `[Q/E] <VARIATION>` label so `Tab`
  remains dedicated to QuickPanel).
- Fixed `SubCamera` viewport clipping/deactivation when offscreen (`camera.is_active = false`),
  Flixel-to-Bevy stage-space camera positioning relative to `PlayState`, and bumped `HudCamera`
  (`order: 10`) / `OverlayCamera` (`order: 20`) above default `SubCamera` (`order: 1`).

- Optional `force` parameter for scripting `play_anim(target, anim[, force])` and
  `play_anim_frame(target, anim, frame[, force])` (defaults to `true`, matching existing
  behaviour; passing `false` avoids restarting an already-playing animation in both Rhai and Lua).
- Lua Language Server (`---@meta`) definition generator (`generate_lua_definitions` in
  `src/mods/scripting/backend/api/docs.rs`), CLI flag `--dump-lua-defs[:<path>]`, generated
  `docs/heaven_api.lua` for VS Code autocomplete, sync unit test
  `scripting_bindings::lua_definitions_file_matches_generator`, and bilingual scripting API
  guides (`docs/SCRIPTING-API.md` and `docs/SCRIPTING-API-ES.md`).
- GLSL mod shaders: `shader(target, path)` also takes OpenFL/Flixel fragment shaders
  (`.frag`/`.glsl`, the `FlxRuntimeShader` dialect: `#pragma header`, `bitmap`,
  `openfl_TextureCoordv`, `flixel_texture2D`, `gl_FragColor`, ...). They are converted when
  loaded (`play::shaders::glsl`: the dialect is rewritten to GLSL 450, naga translates it to
  WGSL, and it is wrapped in the engine's sprite shader) and cached in `userdata/shader-cache/`.
  Uniforms (`float`, `int`, `bool`, `vecN`, up to 16 floats in all) are set by their own name
  with `shader_val`/`shader_vec`; a second `sampler2D` reads the `shader_tex` texture. A shader
  that does not convert is reported in the script error overlay with the failing line of the
  mod's file. New dependency: `naga` 30.0.2 (MIT OR Apache-2.0), the version Bevy already
  builds, now with its `glsl-in` and `wgsl-out` features (adds the small pure-Rust `pp-rs`
  preprocessor; no native code).
- The play loading screen now covers shader pipeline compilation: script shader commands and
  the camera effects (rain, stage blend post-process) apply during its final hold
  (`PlayState::shader_warmup`) instead of after it, and it stays until the render world has no
  pipeline waiting (`PipelineWarmupPlugin`, at most 3 s more). Stage sprites with mod shaders and
  the post-process no longer pop in after the screen hides (ftbb: all four pipelines were ready
  before the screen hid, at a cost of 7 ms).
- Cutscene timelines (`play::cutscene::timeline` / `runner`): a cutscene is one timeline of
  parallel tracks, defined in `gameplay/cutscenes/<id>.json` or built by a script. Steps:
  `dialogue`, `video`, `camera`, `anim`, `sound`, `audio_fx`, `call` (any scripting API
  function) and the waits `wait` (seconds), `wait_beats` and `wait_input`. Every step but the
  waits becomes scripting API calls, checked by name and argument count when the file is read,
  so a step does what the same call does from a script; existing dialogue and video run as step
  kinds. Triggers in the file: `start` (holds the countdown, once per song load), `end` (holds
  the song end; the results follow) and `beat`, with optional `story_only`; the chart event
  `PlayCutscene` and `start_cutscene(id | map)` queue one at any time. Cutscenes queue and play
  one after another; files are read each time they play, so edits apply on the next play.
  Script API (Rhai and Lua): `start_cutscene`, `skip_cutscene`, `cutscene_id`; hooks
  `cutscene_start`, `cutscene_step`, `cutscene_end`, `cutscene_skip` (cancel it to keep
  playing). The pause menu's Skip / Restart Cutscene act on the timeline. Editor bridge
  protocol 1.3.0 adds `play_cutscene` (by id or from unsaved JSON) for previews.
- Pure-Rust Discord Rich Presence IPC client (`src/core/discord_rpc.rs`, `DiscordRpcPlugin`,
  default App ID `1583292366025138339`, zero new dependencies): connects on a background worker
  thread over Unix domain sockets (Linux/macOS, incl. Flatpak and Snap paths) or Windows named
  pipes (`\\.\pipe\discord-ipc-0..9`), automatically reports Title/Menu/PlayState (with
  Spotify-style `Listening` progress bar, song artist and V-Slice/mod album cover key or HTTPS
  `discordCoverUrl`)/Results presence, reacts live to `enabledDiscordRPC` (changed from `Restart`
  to `Live`), supports `HEAVEN_DISCORD_APP_ID`, per-mod `discord_app_id` in `mod.toml`, and
  `album`/`albumCoverUrl` in song `meta.json`, and exposes `set_discord_presence` /
  `clear_discord_presence` (aliases `discord_rpc`, `reset_discord_presence`) to both Rhai and Lua
  menu/gameplay scripts. Documented in `docs/DISCORD-RPC.md`.
- Audio effects and mix buses (`core/audio/fx`). Every sound now plays through a bus: built-in
  `master`, `music`, `sfx` and `ui`, plus named buses scripts create (feeding master). Voices,
  buses and each song stem (inside the sample-locked song mix, so stems stay in sync) can carry
  an effect chain with equal-power pan and up to 16 native effects: lowpass, highpass, bandpass,
  notch, peak, low/high shelf (RBJ biquads), delay, reverb (Schroeder/Moorer network with the
  public-domain Freeverb tunings), drive, bitcrush, gain and limiter. Parameters change without
  locks and glide over 5 ms on the audio thread, so script changes do not click. No new
  dependency.
- Script API for effects, in Rhai and Lua (`backend/api/audio_fx.rs`): `fx_add(target, name,
  kind)`, `fx_set`, `fx_tween(name, param, value, beats[, ease])` (beats at the current BPM, on
  the song clock, so tweens pause with the song), `fx_bypass`, `fx_remove`, `fx_clear`,
  `audio_pan(target, pan)`, `bus_create`, `bus_volume` and `snd_bus(tag, bus)`. Targets are bus
  names, `stem:inst|player|opponent|spectator|shared` or `snd:<tag>`. Everything scripts set up
  is reset when the song is unloaded.
- Audio preferences (Audio & Timing): `audioBufferMs` ("Audio Buffer": Auto, 5, 10 or 20 ms
  periods; a size the backend refuses falls back to Auto) reopens the output device in place,
  keeping the mixer and every playing sound, and `compensateOutputLatency` ("Compensate Output
  Latency", on by default). Both options show the measured output latency in their
  description. On PulseAudio here: Auto = 75 ms buffer, 10 ms = 20 ms, 5 ms = 10 ms.
- Effect scripts: `fx_add(target, name, "script:<id>")` adds `effects/<id>.rhai` or
  `effects/<id>.lua` (`mods::scripting::effects`, both languages, one contract): optional
  `params` (`name: [min, max, default]`, usable with `fx_set`/`fx_tween`) and `init(rate)`, and
  `process(buf, p)` per 256-frame block, with state in `this` (Rhai) or script locals (Lua). The
  block offers `frames`, `channels`, `rate`, `get`/`set` and native helpers (`dsp_gain`,
  `dsp_gain_ramp`, `dsp_drive`, `dsp_crush`, `dsp_mix`, `dsp_pan`, `dsp_clear`, `dsp_copy`,
  `dsp_peak`). Each effect runs in its own VM on its own thread, never on the audio thread
  (`core::audio::fx::script`): it delays its target by about 48 ms, and a block not back in time
  (or after a script error) plays dry with the same delay. Song stems hide that delay (the mix
  reads them ahead), and the song clock subtracts it on the `music` and `master` buses. Errors,
  runaway scripts (operation limit in Rhai, 250 ms per block in Lua) and late blocks go to the
  script error overlay. Effect parameters may now have names chosen at run time (`ParamSpec`).
- Audio analysis for visualizers: every bus and every song stem writes its audio into a
  lock-free tap (one atomic store per frame on the audio thread), and `AudioAnalyzer` analyses it
  on the game thread, reading back by the device buffer so it follows what is heard now. Scripts
  read it with `audio_bands(source, count[, min_hz, max_hz])` and `audio_level(source)` (0..1 on
  a -60..0 dBFS scale, instant rise, 0.12 s fall) and `audio_bars(source, count[, db_range,
  max_step_per_s])`, the classic FNF speaker bars (256-point FFT, octave-like bands, 1/16 steps
  over 40 dB, each bar moving at most 6 per second). Sources are bus names or `stem:<role>`
  (a stem's decoded audio, before volume and effects). Gameplay scripts only; menus read silence.
  Uses the new dependency `rustfft` 6.4.1 (MIT OR Apache-2.0, pure Rust; adds `num-complex`,
  `primal-check`, `strength_reduce`, `transpose`; a few seconds of build time).
- Audio device log line at startup (`core/audio/backend/miniaudio.rs`): backend, device name,
  sample rate, period size and count, period and total buffer length in ms, as miniaudio opened
  them. Baseline for the planned configurable audio latency.
- `HEAVEN_PIPELINE_REPORT=1` (`utils::pipeline_report`, `PipelineReportPlugin`): logs every render
  pipeline when it leaves Bevy's waiting set, with frames and ms waited, the longest frame meanwhile,
  label and shader path, or the failure. Measures first-use shader compilation (sprites using a new
  material/shader are not drawn until their pipeline is ready).
- Platform-aware user data path resolution (`crates/heaven-app/src/paths.rs`, `UserPaths`):
  in release builds, user preferences (`preferences.json`, `sound.json`), screenshots and the
  BC3 texture cache are created and read outside the project root following OS conventions:
  Linux XDG Base Directory Specification (`$XDG_CONFIG_HOME` / `~/.config/heaven-engine`,
  `$XDG_DATA_HOME` / `~/.local/share/heaven-engine`, `$XDG_CACHE_HOME` / `~/.cache/heaven-engine`),
  Windows Microsoft AppData guidelines (`%APPDATA%\Heaven Engine` for roaming config/data and
  `%LOCALAPPDATA%\Heaven Engine\cache` for machine-local caches), macOS Application Support /
  Caches, and Android app-internal files/cache storage (`HEAVEN_ANDROID_FILES_DIR`,
  `HEAVEN_ANDROID_CACHE_DIR`). Debug builds keep using `<project_root>/userdata/`;
  `HEAVEN_USERDATA_DIR` overrides all user directories in any build.
- Runtime platform and peripheral capability filtering in the settings registry
  (`PlatformClass`, `DeviceCapabilities`, `SettingVisibility`, `DeviceCapabilitiesPlugin`):
  `hapticsMode` and `hapticsIntensityMultiplier` are hidden on desktop (Linux, Windows including
  Windows tablets, macOS) until a gamepad/controller is connected and always shown on mobile;
  `shouldHideMouse` and `noteKeybinds` (+ `Reset Keybinds`) are hidden on touch-only mobile
  devices until a mouse or physical keyboard is detected at runtime (e.g. Bluetooth/USB
  peripherals); `autoFullscreen` is shown on desktop and on mobile desktop-mode environments
  (mouse + keyboard connected, such as Samsung DeX or ChromeOS); `enabledDiscordRPC` stays
  desktop-only. `Controller Setup` stays visible in Controls even when keyboard keybinds are
  hidden, and the full JSON schema and script API remain portable across platforms.
  `options_screen_model_lists_every_setting` was updated to assert visibility for
  `DeviceCapabilities::default()`.
- Android modding foundation (`src/mods/android_storage.rs`) and multi-root `ModRegistry`
  (`discover_multi`, `extra_mods_dirs`, `mods-ext-<n>://` asset sources): prepares mod loading
  outside restricted `Android/data` folders by scanning app-internal `<files_dir>/mods` plus
  user-accessible external roots (`HEAVEN_ANDROID_MODS_DIR`, `Documents/HeavenEngine/mods`,
  gracefully skipping `PermissionDenied`), and provides atomic SAF/stream mod staging
  (`stage_mod_from_entries`, `stage_mod_directory`, `uninstall_staged_mod`,
  `inspect_android_mod_roots`) with path-traversal protection and `.heaven-source.json` metadata.
- `UserPreferences::load_from_path` now creates `preferences.json` with default values when the
  file does not exist yet (while leaving existing invalid/corrupt files untouched on disk).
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

- The Erect/Nightmare health scripts were missing from the assets revision the repository pinned, so a fresh clone had no extra drain and CI failed; the `assets` submodule now points at the one that has them.
- A retry fires the chart's song events again, as V-Slice's `resetSong` re-arms them; they stayed spent after the first attempt (QT: Rewired's saws never came back).
- Rating and combo popups no longer stay frozen over the Game Over screen: V-Slice stops drawing the PlayState under it.
- Character animations accept `asset` as well as `assetPath` for the atlas a clip comes from, as V-Slice does; QT: Rewired's Boyfriend played his whole timeline instead of dodging, getting hit or dying by the saw, and danced wrong in Blissful.
- A character `framelabel` animation whose label is not in its atlas is no longer added (V-Slice's `addByFrameLabel` adds nothing), instead of playing a same-named symbol on its own or the whole timeline: QT: Rewired's Girlfriend lost her speaker and moved on "cheer".
- A looping symbol instance that starts past its first frame wraps over the whole symbol, as flixel-animate does, instead of looping from that frame to the end: QT's final dance in Blissful Erect stayed on "dance right".
- Stage `overlay` / `hardlight` / `add` props no longer light what is drawn above them: per overlay, a mask camera (`play/shaders/stage_blend_mask.rs`) renders the stage above the overlay's z and the blend post pass skips those pixels. QT: Rewired's recording studio glows covered the characters and the couch.
- An atlas clip index past the timeline draws nothing for that frame, as flixel-animate's `Layer.getFrameAtIndex` does, instead of being dropped from the clip: a clip ended early and held its last drawn frame (QT: Rewired's saw).
- Camera flashes and fades started by scripts keep running on the Game Over screen, as
  Flixel cameras do under a substate: a `flash` fired at the moment of death no longer covers
  the screen for the whole Game Over.
- Hiding a character drawn through a render target (an Animate atlas with a shader, such as a
  drop shadow) with `char_visible` no longer tints the whole stage with the shader's colour: its
  offscreen camera now stops while the character is hidden.
- Notes no longer cut a character's animation played with `play_anim(..., true)` (or a combo /
  drop animation) before it finishes; `play_sing` waits too. V-Slice's `playSingAnimation`
  goes through `playAnimation`, which refuses while `canPlayOtherAnims` is off.
- Scripts: `e.kind` is the note (or event) kind, as documented, in Rhai and Lua; it always
  returned the hook name. Events without a kind still return the hook name.
- An infinite loop in a Lua gameplay or menu script froze the game. One hook, callback or script
  load may now run Lua for 250 ms (loops in coroutines or around `pcall` included), then fails
  with an error on screen (see the watchdog entry under Changed).
- Rhai's "Variable not found" error explains, when a helper function uses a top-level variable,
  that shared state belongs in `this`.
- Scripting docs and `heaven_api.lua`: the judgement field of `on_hit` is `e.judgement` (there
  was never an `e.rating`), the alias of `e.lane` is `e.dir`, `on_ghost_miss` / `on_hold_drop`
  have no note kind, and Rhai examples keep state in `this`.
- Without mods, Freeplay's first opening had no playable character loaded: songs the character
  cannot play were listed. Characters and style now load on every opening, and no longer on every
  frame while Freeplay is closed and a mod changed the menus.
- Going from Freeplay to the character select no longer uncovers a strip of the main menu above
  the top bar: the bar is 164 px tall as in V-Slice, and the main menu is blacked out while
  Freeplay covers it.
- Story Mode's level name (and the other corner texts) no longer wraps: the track list's width
  was applied to every text of the screen.
- Leaving the V-Slice Freeplay uncovers every main menu button; only the chosen one showed until
  the exit animation ended.
- Freeplay's DJ stays on the last frame of its confirm and character-select animations; it went
  back to its idle for a moment before the song loaded.
- The character select's glows (the `CHOOSE` title above all) were brighter than V-Slice's. The
  engine blends in linear light and Flixel on sRGB values; the new `FunkinBlendMode::AddSrgb`
  (menus only) adds the amount of light Flixel does.
- Side panel: a black bar stayed on every screen after closing the panel with a long description
  selected ("Options"). The description bar slid by a fixed height, less than its wrapped text.
- Story Mode waits, covered in black, until every image it shows has loaded, instead of its
  characters popping in one by one.
- Story Mode characters no longer bop twice in a row when they appear: a new or reappearing one
  stands on its first dance frame until its next beat, as in V-Slice.
- Long track names in Story Mode wrap to another line before they reach the week titles.
- V-Slice Freeplay's clear percentage has V-Slice's size and stays next to the `%` whatever its
  digit count (it was smaller and grew to the right); it is rounded down as in V-Slice.
- V-Slice Freeplay shows the capsule icon of characters whose icon has no `.xml` (a still image).
- V-Slice Freeplay draws album titles that their atlas stores rotated (Spaghetti) upright.
- V-Slice Freeplay scales album art to the album's place, so mod covers of any size fit.
- V-Slice Freeplay's DJ and confirm phrases are drawn with the rotation and skew of their atlas
  pieces. The system that applies them only ran in songs and results, so the DJ's body came
  apart in rotated poses, most visibly when a song is confirmed.
- Replays recorded after another song in the same session play in sync again. Leaving a song
  resets the attempt count, so the recorder took the next song for the same attempt and kept the
  previous songs' keys in front of its own. Leaving or loading a song now starts a new recording;
  new files say `singleAttempt: true`, and older ones are cut to their last play when read (the
  file is not rewritten). A replay with the same judgements and a score within 1 % is no longer
  reported as different: hold bonuses depend on the frame times.
- Freeplay music: the V-Slice view no longer starts the song preview under the new-rank
  animation (it then stayed silent until another capsule was selected); it starts when the
  animation ends. Coming back to Freeplay from a song or the results no longer plays the main
  menu song for a moment, and watching a replay from the list stops the preview.
- Leaving a song from the pause menu or the Game Over screen, or finishing one without results,
  uses the sticker transition (a script's pack, else the song's, else the character's).
- V-Slice Freeplay drawing order: capsules and letters leave under the top bar, and the
  difficulty images slide out from behind the backing image, next to the selector's arrow. The
  arrow just used flashes white and small, and both play their animation.
- The Freeplay replay list's title no longer shows a missing-glyph box.
- V-Slice Freeplay score digits flash when they change (`ScoreNum`).
- V-Slice Freeplay capsules: every title has the blue glow, dimmer on unselected ones, and the
  capsules' edge no longer shows a sharp cyan line. Straight-alpha filtering mixed their faint
  halo into the dark edge; `TextureLoad::soften_halo` recolours those texels when loading.
- V-Slice Freeplay navigation: moving through a long or filtered list no longer jumps to the start
  and back. The view moves through its own filtered list (Random included, wrapping both ways,
  with V-Slice's hold-to-scroll) instead of the menu's full song list; accepting Random starts a
  random unlocked song of the list.
- V-Slice Freeplay capsules: long titles stay inside the capsule and slide to show the rest while
  selected; the favourite heart, the pixel opponent icons (also those from mods, such as
  Spaghetti's) and the week label (`WEEK 1`, `WEEKEND 1`, missing before) sit where V-Slice puts
  them; the heart plays its animation, icons play their confirm one. Unselected capsules keep
  their blue tint: V-Slice builds a grayscale shader but never applies it.
- V-Slice Freeplay difficulty stars: ratings above 10 show the lit star version, and flames burn
  on the right stars and light up one after another.
- V-Slice Freeplay intro: capsules are opaque from the first frame (their render pipelines are
  compiled in the main menu), the selected title glows only once the intro ends, and the album
  title and stars follow the album after 4 frames of 24 fps instead of arriving late.
- V-Slice Freeplay difficulty changes: the capsules replay their entrance on every change, as in
  V-Slice; it happened only when the new difficulty changed the list or the album, which
  looked like a random reload. The difficulty images slide past each other and, like the albums,
  are loaded when the screen opens so they no longer appear late.
- New-rank animation: the impact no longer shows the main menu around Freeplay, and its colour
  flash fades as fast as V-Slice's; the capsule's glowing trail has `FlxTrail`'s 15 opaque copies
  (it was too faint to see).
- The V-Slice Freeplay header shows the album's own OST name (`albumOSTName`) when it has one, and
  the Random capsule is titled `Random`, without an exclamation mark.
- V-Slice Freeplay opens and closes like V-Slice (`FreeplayState.create`/`goBack`) instead of
  appearing at once: over the main menu, the card slides in pink, the black overhang drops, a
  black copy of the backing image slides in, the capsules jump in half-transparent and the DJ
  plays its `Intro`; when it ends the card turns yellow with its glow flash, the backing image
  fades in from black and the letter sort, difficulty, score, album and stars appear on V-Slice's
  delays. Back slides every group out with its `exitMovers` (`expoIn`), the capsules jump out,
  and the main menu returns once the 0.5 s exit ends. Input waits for both. A filter change no
  longer replays the DJ from scratch: the capsules jump in again (`force`) and the DJ keeps going.
- Returning from Results plays the Freeplay rank slam only for a new personal best, as in
  V-Slice; otherwise Freeplay opens with its normal intro.
- The Freeplay new-rank animation is V-Slice's full sequence instead of a vignette flash: Results
  fades to black (no stickers) for a personal best, Freeplay plays its intro under the black and,
  once the DJ intro ends, zooms both cameras in, raises the ranked capsule above a dark backdrop,
  shows the old rank (with `sparks` in its colour), lands the new rank from scale 20 with the
  `ranks/in` sound, then slams the capsule back into the list with the `ranks/slam` sound, a
  camera shake, the rank-coloured vignette and trail, and the nearby capsules wobble. The DJ loops
  its `fistPump` intro frames until the slam (`freeplayDJ.fistPump`), input waits for the end,
  and the song preview starts afterwards. The old rank comes from the save before the play is
  recorded (`PlayStatePlaylist::previous_rank`).
- Freeplay capsule rank badges draw V-Slice's blurred copy (`blurredRanking`) as a glow, and the
  song of a new rank shows its badge before the save is reread.
- The song preview no longer stays silent after a Freeplay rank animation: the preview request
  waits for the animation instead of being dropped.
- Freeplay's difficulty image sits at V-Slice's (90, 80) unscaled, with the arrows at (20, 70)
  and (325, 70), instead of overlapping the difficulty dots; Sparrow difficulty images such as
  `nightmare` play their `idle` animation.
- Freeplay letter icons that the `sorted-letters` spritemap stores turned 90 degrees (`#`,
  `fav`, `ALL`, `C-D`, `M-N`, …) are drawn upright, and each one uses its `<X> move` symbol; the
  selected one plays its bounce.
- The V-Slice Freeplay no longer draws the `[F] Favorite [Q/E] Sort [R] Replays` hint under the
  DJ, which V-Slice does not have; the `"hint"` text slot stays empty unless a script fills it.
- Freeplay difficulty selector lists the base difficulties of the charts the current character
  plays (V-Slice `listAllDifficulties`), so Weekend 1's `bf-easy`/`bf-normal`/`bf-hard` no longer
  show up as extra entries; ratings, scores, ranks, the preview and the launched chart resolve
  the character's own chart (`bf-easy` on the `bf` variation). Difficulty dots use the
  `separator` image, the `refreshDots` layout and the `DifficultyDot` colours (purple for
  erect/nightmare, dimmed when the song lacks that difficulty).
- Freeplay letter filter matches V-Slice: categories `#`, `fav`, `ALL`, `A-B`, `C-D`, `E-H`,
  `I-L`, `M-N`, `O-R`, `S`, `T`, `U-Z` in that order, `#` only for titles starting with a digit,
  letter groups sorted alphabetically, and each category drawn with its `sorted-letters` atlas
  icon instead of text.
- V-Slice Freeplay capsules wobbled while animating: their Sparrow frames are trimmed
  differently (`frameX` 0 to -18) and were anchored without the trim offset. Every frame now
  sits on its untrimmed canvas, scaled 0.8 around its centre like Flixel.
- V-Slice Freeplay layout checked against the original game: capsules use `SongMenuItem`'s
  curve (`intendedX`/`intendedY`), each easing to its target with `smoothLerpPrecision`
  (0.256 s in x, 0.192 s in y), and its child offsets (title, pixel icon by longest existing
  id prefix, BPM and difficulty labels and digits with their `1`/`3` nudges, favourite, rank
  badge on its resting frame). Unselected capsules are opaque with grayscale 0.8, 5 px to the
  right, title alpha 0.6 and a dimmed rank, instead of translucent. The backing card is
  `back.png` unscaled in BF's `#FFD863` with the orange band masked by its shape, the
  scrolling texts use `backcard-bf`'s rows, sizes, fonts, colours and speeds, the background
  image sits at the card's 0.74 width scaled to the screen height with AngleMask's default
  90 px, the letter sort sits at (400, 75) under the header, the score at y 120 under a
  `highscore` label, the album art and title at their idle-frame positions, and the stars
  follow each difficulty block of `freeplay-stars/Animation.json` (the made-up `RATING` text
  is gone).
- The base game songs' `chart/meta.json` had lost their V-Slice `album` when converted; it is
  back, per difficulty where a variation uses another album (Erect and Pico mixes).
- `--capture-*` runs of a song that cannot be loaded exited with a segmentation fault (NVIDIA
  driver, pipelines still compiling while the renderer was torn down) instead of code 2; they now
  exit right after printing the error.
- The chart loader built its fallback paths from the global assets folder instead of the
  registry's, so a missing chart was reported with the wrong path.
- `scripting_bindings::lua_definitions_file_matches_generator` now normalizes CRLF line
  endings before comparing `docs/heaven_api.lua`, fixing the Windows CI test failure.
- `countdown("skip")` called from `on_create` (while the song loads) left the loading screen
  covering the game: it switched the phase to playing before the load pipeline could hide the
  screen. It is now remembered and applied when loading ends, and the receptors show at once.
- `on_update(e)` had no `e.elapsed`, though the scripting docs and LuaLS definitions name it
  (only `e.dt` was set); Rhai read it as `()`. Both fields are set now, also for
  `on_menu_update`.
- Dialogue portraits and boxes now apply their animation `offsets` (V-Slice `Speaker` /
  `DialogueBox` add them to x/y in screen pixels): Senpai's angry portrait in the Roses
  (Pico Mix) dialogue rested above the text box because its `[-20, 10]` offset was ignored.
- `set_prop(id, "alpha"/"x"/"y"/"z", v)` on a text spawned earlier in the same hook (same
  command batch) is no longer dropped; the Skip prompts of the Pico doppelganger and Eggnog
  Erect cutscenes showed from the start instead of after the first key press.
- Pico Mix doppelganger cutscene (`phillyTrainErect.rhai`): the doppelgangers, blood pool and
  cigarette are placed from the characters' drawn position (`char_top_left` minus their JSON
  `offsets`), like V-Slice; `char_pos` (the feet anchor) put them below the screen.
- Eggnog Erect ending: Santa's and the parents' cutscene atlases are spawned hidden at song
  start (with Santa's stage colour adjustment) and play a non-looping 360-frame clip, so there
  is no frame without Santa/parents when the cutscene starts and Santa no longer comes back
  to life during the fade out.
- Stress Pico Mix: Tankman's bloody mask (`mask-tankman-bloody.png`, 8192x4096) is loaded with
  his shader at song start instead of on the `EnableMask` event, removing the hitch and the
  Tankman / Pico / Nene flicker at the mid-song cutscene; the engine still keeps the mask off
  until `EnableMask`.
- Otis (`otis-speaker.rhai`) now shows the muzzle flash (`otis-flashes`, additive for 2
  frames) for each shot, as in V-Slice; Otis firing on every `picospeaker` note and the
  number of tankmen (one per ~16 notes) match V-Slice and were left as is.
- Erect/Nightmare and character-variation cutscenes now play: `load_song_chart_in` derives the
  chart variation from the difficulty when none is given (`erect`/`nightmare` → `erect`,
  `pico-hard` → `pico`, `bf-easy` → `bf`), so variation sidecar scripts like `eggnog-erect.rhai`,
  `stress-pico.rhai`, `senpai-pico.rhai` and `roses-pico.rhai` are discovered and their
  scripts see the right `variation()` value. Previously choosing Erect, Nightmare or a Pico Mix
  difficulty in Freeplay left `variation` at `default`, so those cutscenes never appeared.
- `phillyTrainErect.rhai`: ported the missing Pico doppelganger countdown cutscene from
  `phillyTrainErect.hxc` (spawns the two doppelgangers, blood pool and cigarette from
  `phillyTrainErect/pico-doppelganger`, `blood-pool` and `cigarette`, plays the cutscene music
  and sound cues, random shooter/explosion branches, camera pans, Skip prompt with 0.5 s
  unlock, skip/finish countdown or tragic ending, and cancels opponent hits while mute).
  It runs on Week 3 stages when Boyfriend is `pico-playable` (Pico Mix), as in V-Slice.
- Quick Panel (`TAB` side drawer): extended `QuickPanelBgImage` 12 px past the right edge
  and 4 px past the top/bottom edges so subpixel layout rounding no longer leaves a thin gap
  showing the menu background along the right border.
- Camera shake (`shake` / `hud_shake` in `play::camera::stage`): `shake_intensity` and
  `hud_shake_intensity` are now scaled by `SCREEN_WIDTH` / `SCREEN_HEIGHT` to match Flixel's
  fractional intensity units (previously `0.01` moved the camera by `0.01` px, making screen
  shakes in `akage-reimagined`, `blazin'`, `eggnog-erect`, and `sserafim` invisible).
- `2hot.rhai`: shooting a spraycan no longer leaves the `phillyStreets` sky backdrop (`solid`)
  pure white for the rest of the song; `set_stage_tints` now scales `solid`'s `#8E9191` base
  colour instead of resetting it to `#FFFFFF` and preserves the `0.6` alpha on the lightmaps.
- `phillyBlazin` (`blazin'`): updated `cameraZoom` (`0.9` → `0.75`) and `opponent`/`player`
  stage positions in `phillyBlazin.json` so Darnell, Pico, and Nene/A-Bot align with V-Slice.
- `AnimateAtlas::find_frame_label_indices` now falls back to ASCII case-insensitive matching
  (and `darnell.rhai` uses `"Can Shot"`), fixing the spraycan arc repeating twice in Darnell's
  intro cutscene when `"can shot"` missed the `"Can Shot"` label and fell back to the full
  timeline.
- `sync_countdown` now waits while `countdown_paused` is set or a `CountdownStart` /
  `CountdownStep` script hook is still pending, preventing the "three" countdown audio/graphic
  from firing for a frame when skipping a video cutscene into a follow-up cutscene.
- Animate atlases exported by Better TA Extension with array-formatted filters
  (`"F": [{"N": "BLF", …}, {"N": "ACF", …}]`) now parse and bake their filters instead of
  failing to load; fixes missing spraycans in `darnell`/`2hot`, missing Pico and Darnell in
  `blazin`, and other BTA atlases (`nene-christmas`, `pico-speaker`, character select `nene`).
- `PlaySound` / `StopSound` script commands now use `try_despawn()` so repeated `stop_snd`
  calls on the same tag within one tick (such as `darnell_step_finish`) no longer log a Bevy
  `Entity despawned` warning.
- Two-stage `on_countdown_start` cutscenes (Weekend 1 / `darnell` video followed by the
  in-game sprite cutscene) no longer run in parallel or start the song underneath the video:
  `PlayState::enter_loading_phase` now clears stale `CountdownStart`/`CountdownStep` hooks
  left from `PlayState::new`, and `start_countdown` deduplicates them so `on_countdown_start`
  fires once when loading finishes instead of twice in the same tick.
- `nene-pixel` no longer floats above A-Bot on pixel stages: `nene-pixel.rhai` was adding
  `+7, +23` on top of `char_top_left` (which already includes the character's drawn `offsets`),
  pushing A-Bot 23 px too low and 7 px to the right.
- The script error panel no longer covers the FPS / memory overlay: it sits just below it,
  following its laid-out height (Simple, Advanced, with or without the Lua GC line), and keeps
  the corner when the overlay is off. `heaven_app::DebugDisplayBottom` publishes where the
  overlay ends.
- Retrying a song (Game Over or pause menu) puts the camera back where the song starts (stage
  focus point, then the chart's camera events at 0 ms) instead of leaving it where it was, which
  showed the stage's edges; and `reset_character` now replaces a special animation still playing
  (Pico's `deathConfirm` stayed on screen for seconds after a retry).
- R no longer marks a pending restart while the Game Over screen is showing, and the Game Over
  config (suffixes, music, character) survives a retry instead of being reset with the song;
  `set_gameover_flash` now flashes when the screen appears (it was stored but never used).
- Review of the camera, stage swap, Game Over and menu scripting APIs: added Rhai and Lua tests
  for them (`tests/unit/scripting_mod_apis.rs`); moved the sub-camera, post-shader and cutscene
  filter tests from in-source `#[cfg(test)]` modules to `tests/unit`; restored the ignored
  `scripting_host::spaghetti_lua_external_mod_executes_without_errors` (it already needed
  `cargo test-all`, so it never made `cargo test` depend on local mods).
- `add_intro_texts` no longer adds a pair it already has, so calling it on every menu entry does
  not repeat the intro texts; it and `set_story_level_songs` / `set_story_level_variations` now
  report non-text items as script errors instead of dropping them or turning them into `""`.
- `set_strum_alpha` reads its side like the other strumline functions (`strum_sides`).
- A failed `swap_stage` is reported in the script error overlay, not only in the log.
- The cutscene queue no longer copies the difficulty and variation every frame.
- Subtitles bopped and zoomed with the HUD camera. They now draw on the overlay camera, which
  never moves (so they also stay when a script hides the HUD), and without the black outline,
  which their black box made redundant.
- With osu!lazer scoring the results screen always showed 100 %: its clear percent counted
  V-Slice tallies, where a hold's head and tail are judged separately. It now shows the
  osu!lazer accuracy (`LazerAccuracy`, summed over a story level), and the rank follows it
  (gold when every judgement is the top tier).
- Pico's Great and Excellent results animation was drawn far off screen: the atlas bounds the
  pieces are centred on were measured after the `white`/`black` flash symbols were scaled up
  10-15x. They are now measured before, as flixel-animate does when the timeline loads, and the
  way it does (`flixel_whole_bounds`: nested symbols count with their transformed box, movie
  clips with their first frame; atlas elements now keep their symbol type, `movie_clip`).
- Scaled results-screen atlases (Pico's Good, Great and Excellent, at 1.25x) sat lower and further
  right than in the original game: they were placed as if `updateHitbox()` had run after
  scaling, which the original results screen does not do. They now scale around their centre
  without moving it.
- Sounds no longer play a few milliseconds at full volume before the user's volume kicks in
  (noticeable when launching a song from the terminal). The volume was applied to each sound
  after it had started; it is now applied once to the whole mix after the master bus
  (`MixBuses::set_output_volume`, set by the sound tray every frame; silent until then at
  startup), so every sound starts at the configured level. Dialogue click sounds also no longer
  get the user's volume twice. `SoundTrayState::effective_volume_with_focus` was removed.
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
- Tests are split in two: `tests/unit/` (versioned, run by CI) and `tests/local/` (tests of one specific mod from `mods/`, unversioned, run with the new `cargo test-local` alias through the `local-tests` Cargo feature). `spaghetti_lua_external_mod_executes_without_errors` moved to the second.
- Cameras composite in sRGB (`CompositingSpace::Srgb`, `core/render/compositing.rs`): alpha blending, additive and multiply/screen blends now mix gamma-encoded colour as OpenFL / Flixel (and so V-Slice) do, instead of linear light, where translucent sprites, fades and glows came out brighter and more saturated. The sprite, GLSL-wrapper, rain and stage-blend post shaders read and write sRGB values accordingly. Freeplay no longer needs its linear-light alpha compensations (`linear_add_alpha`, `flixel_alpha`, removed with their tests).
- Vanilla week songs with `erect` and `nightmare` difficulties now drain a small amount of
  player health on opponent note hits (floored at 0.05 HP so enemy notes cannot kill) and slow
  player health recovery (hits and holds) via `assets/gameplay/erect_health.rhai` and each
  song's `-erect.rhai` script (`erect`: 0.015 drain / 0.80× recovery; `nightmare`: 0.025 drain /
  0.65× recovery).
- "Pause on Unfocus" (`autoPause`) is off by default: losing the window's focus no longer
  pauses the song, and the pause menu's music also keeps playing unless the option is on
  (it used to stop with the focus regardless). The volume still lowers while unfocused.
- Rhai scripts have no array, map or string size limits any more. With any of them set, Rhai
  re-measures the whole value after every change, so growing a collection was O(n²) (200 000
  pushes took ~9 s instead of ~0.1 s). The operation limit still stops runaway loops; as with
  Lua, there is no memory cap. Reasons and measurements in `docs/ARCHITECTURE.md`.
- Runaway Lua scripts are stopped by a watchdog thread instead of an always-on instruction
  count: a call may run Lua for `LUA_MAX_CALL_MS` (250 ms; engine functions it calls do not
  count). Any count hook slows LuaJIT's interpreter by 30-50 % on script computation, at any
  interval; the hook is now armed only for a call already over its time. The limit is time,
  not instructions, so where a runaway script is cut depends on the machine. The JIT compiler
  stays off because it would make such loops impossible to stop.
- Docs no longer call Rhai the fast or performance-oriented language: measured, it is 7-25x
  slower than Lua at script computation and about the same for scripts that mostly call the
  engine (`README.md`, `docs/GOAL.md`, `docs/SCRIPTING-API*.md`, new Scripting performance
  section in `docs/ARCHITECTURE.md`).
- Options: each mod's preferences get their own tab, titled with the mod's title and showing
  its version above the panel, instead of one shared Mods tab with `[mod-id]` before every
  row; V-Slice mods add their own options page (QT: Rewired's "Rewired Options").
- **Breaking for mods:** the shader parameter functions follow the explicit-verb naming rule:
  `shader_val`, `shader_vec`, `shader_tex`, `cam_shader_val` and `cam_shader_vec` are now
  `set_shader_val`, `set_shader_vec`, `set_shader_tex`, `set_cam_shader_val` and
  `set_cam_shader_vec`. No aliases are kept; the base game's scripts are updated.
- The four largest UI files are split into one file per part, with their code moved unchanged:
  `ui/freeplay/vslice.rs` (5.4k lines) into `vslice/` (`capsules`, `titles`, `letters`, `rating`,
  `difficulty`, `score`, `album`, `rank`, `screen`, `replays`), `ui/main_menu.rs` into
  `main_menu/` (`levels`, `options`, `screen`), and `ui/results/mod.rs` and
  `ui/char_select/mod.rs` into `results/{counters,texts,music,spawn}` and
  `char_select/{performer,loading,stage,draw,tick}`. Items another part uses are `pub(super)`, the
  visibility they had when they shared a file. Nothing changes in behaviour.
- The game's code is now a library (`heaven_engine`, `src/lib.rs`) and the `heaven` executable only
  starts it. Android, planned for later, loads a shared library instead of an executable. Nothing
  changes for desktop builds.
- The Freeplay header no longer says `OFFICIAL OST` for songs without an album or with a mod album
  that sets no `albumOSTName`: it stays empty, as in V-Slice. An album may leave out
  `albumTitleAsset`, which shows its art without a title.
- The QuickPanel opens by holding `TAB` for 0.8 s instead of tapping it, so it does not clash with
  V-Slice's character selector key; it stays closed while a menu is changing screen, confirming,
  rebinding a key or showing the replay list. A tap still closes it.
- The QuickPanel's pull tab turns opaque along an exponential curve while `TAB` is held and
  plays it back when released. It is fainter when idle (0.04 instead of 0.25) and fades sooner
  and faster (0.4 s, after 0.75 s instead of 3 s when the panel closes).
- `on_freeplay_select` reports the Random capsule with `e.random` set and an empty `e.song`.
- The base game assets moved to their own repository, `Heaven-Engine-Assets`, linked as the
  `assets/` git submodule, so this repository holds only the engine (2067 asset files and
  about 2.0M lines fewer in git). Paths are unchanged. Clone with `--recurse-submodules`, or
  run `git submodule update --init`; the Verify workflow checks the submodule out.
- The script random number generator (`random*` APIs) restarts from its fixed seed at every song
  load and restart, instead of continuing across songs and retries, so a replay rolls the same
  numbers as the recorded play.
- The song clock now follows the audio as heard: it subtracts the output device's latency
  (about 66 ms with a 75 ms buffer) unless `compensateOutputLatency` is turned off. Offsets
  calibrated before this change are that much off; turn the option off to keep them.
- The A-Bot speaker visualizer (Nene, Nene variants, Otis's speaker) shows the instrumental's
  real spectrum every frame with `audio_bars("stem:inst", 7)`, which reproduces the original
  game's bars (same FFT size, windowing, bands, dB range, steps and speed limit), instead of random
  levels on beats and note hits. Like the original, the bars hide at volume 0 or when muted.
- The mixer renders through buses: song stems, menu, pause, results, dialogue and video
  music play on the `music` bus; menu, pause-scroll, sound-tray and sticker sounds on `ui`;
  everything else on `sfx`. The master bus ends in a 0 dBFS limiter (instant attack, 120 ms
  release) that only acts on samples that would otherwise clip; before, overlapping loud sounds
  could exceed full scale. `VoiceSettings` is no longer `Copy` (it carries the bus and chain).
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
- Options: the lyric styling preferences `subtitleTemplate` (Lyrics Style), `subtitleHighlight`
  (Lyrics Fill) and `subtitleIdlePreset` (Lyrics Gap). How lyrics look is each mod's decision
  (`subtitles.json`, `subtitle_style`/`subtitle_config`); the V-Slice `subtitles` on/off toggle
  stays, in a category now called "Subtitles". Old values in `preferences.json` are kept as
  unknown keys and ignored.
- Removed all backwards-compatibility scripting hook aliases (`HookKind::candidate_names`) and
  duplicate API function aliases (644 → 529 unique `(name, arity)` bindings). Scripts must now
  use canonical `on_*` hooks (`on_create`, `on_update`, `on_beat`, `on_opp_hit`, `on_event`,
  `on_state_change_end`, `on_menu_update`, `on_story_change`, ...) and explicit verb-based
  `snake_case` API names (`play_anim`, `set_shader`, `set_blend`, `spawn_text`,
  `spawn_hud_text`, `prop_visible`, `char_visible`, `char_anim_finished`, `set_scroll_speed`,
  `set_discord_presence`, `clear_discord_presence`, ...). All scripts in `assets/` and local
  `mods/`, unit tests, `docs/heaven_api.lua`, `docs/SCRIPTING-API*.md` and `docs/DISCORD-RPC.md`
  were migrated to the canonical format; added `scripting_bindings::hooks_only_resolve_canonical_names`.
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
