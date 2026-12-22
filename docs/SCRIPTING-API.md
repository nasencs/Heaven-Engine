# Heaven Engine Scripting API Guide (English)

> ¿Prefieres leer esto en español? Ve a [docs/SCRIPTING-API-ES.md](SCRIPTING-API-ES.md).

Welcome! Heaven Engine lets you script mods in **Rhai** (pure Rust, fast, great for big projects) or **Lua** (LuaJIT, familiar if you've modded Psych Engine before). Both languages share the **exact same API**—every function and hook works identically in both.

## Quick setup

1. Pick one scripting language per mod in your `mod.toml`:
   ```toml
   id = "my-mod"
   title = "My Mod"
   scripting = "lua" # or "rhai"
   ```
2. Drop scripts in the right folder inside your mod:
   - `scripts/` — global scripts (run in every song; if they define menu hooks, they also run in menus).
   - `scripts/songs/<song-id>/` or `songs/<song-id>/` — song-specific scripts.
   - `scripts/stages/<stage-id>/`, `scripts/characters/<char-id>/`, `scripts/events/<name>/`, `scripts/notekinds/<kind>/` — scoped scripts.
3. **VS Code autocomplete for Lua:** drop [docs/heaven_api.lua](heaven_api.lua) into your workspace (or point Lua Language Server's `workspace.library` at `docs/`) to get instant hints for every function and hook.

### Good habits (saves you headaches)
- **One canonical API (no legacy aliases):** functions use `snake_case` with explicit verbs (`play_anim`, `set_shader`, `spawn_text`, `set_discord_presence`) and hooks use `snake_case` with the `on_` prefix (`on_create`, `on_update`, `on_beat`, `on_opp_hit`, `on_event`).
- **In Rhai, initialize persistent variables first** (e.g. `let t = 0.0;` at the top of the file). Adding a number to an uninitialized `()` value throws a type error in Rhai.
- **Numbers in Rhai:** API functions accept both integers (`640`) and floats (`640.0`) automatically.
- **Units:** song times and offsets are in **milliseconds (`ms`)**, tween/timer durations are in **seconds (`s`)** (except `fx_tween`, which uses **beats**).
- **Errors on screen:** script errors (in songs) and game files that failed to load (in every screen, with the mod that owns them, or "not in the game or any mod" for a path nobody provides) appear in the orange panel in the top-left corner. Backspace hides it, Shift+S opens the full log. A song whose chart cannot be loaded stops the game with a "Missing game files" report instead.
- **Replays:** a finished song records the keys pressed (every key except pause, restart, volume, fullscreen, screenshot, debug keys and Tab), so `key_down`/`key_hit`/`key_up` and `on_key_press` mechanics play back. They replay faithfully when your scripts depend on the song time (`song_pos`, beats, steps) and the `random*` APIs (the generator restarts from the recorded seed); logic driven by the frame time (`dt`) or state kept across restarts can play out differently. If your mod's mechanics cannot be replayed, add `replayable = false` to `mod.toml`: songs that run its scripts record no replay and only keep the best score.
- **Freeplay rating:** the engine computes each difficulty's rating from its player notes (density, jacks, chords, notes pressed during holds; not BPM or scroll speed) on V-Slice's scale, rounded half up for display. Your chart cannot lower it. When mechanics, modcharts or visual obstacles make a difficulty harder than its notes, add to it in `chart/meta.json` with `"difficulties": { "hard": { "ratingBonus": 1.5 } }` (a number, 0 or more; anything else is shown in the error panel and ignored).

---

## 1. Hooks & Custom Events

Define any of these functions in your script—the engine only calls the ones you actually declare.

| Hook | Event fields (`e`) | When it runs |
| :--- | :--- | :--- |
| `on_create()` | — | Script initialized for the song/scene. |
| `on_destroy()` | — | Song/scene tearing down. |
| `on_update(e)` | `e.elapsed` (or `e.dt`) | Every frame in PlayState (seconds). |
| `on_song_loaded()` | — | Chart, stage and characters finished loading. |
| `on_song_start()` | — | Countdown ended and music started. |
| `on_song_end()` | — | Song reached the end. |
| `on_beat(e)` / `on_step(e)` / `on_measure(e)` | `e.beat` / `e.step` / `e.measure` | Every beat, step, or measure. |
| `on_hit(e)` | `e.lane`, `e.kind`, `e.rating` | Player hit a note. |
| `on_opp_hit(e)` | `e.lane`, `e.kind` | Opponent hit a note. |
| `on_miss(e)` / `on_ghost_miss(e)` / `on_hold_drop(e)` | `e.lane`, `e.kind` | Player missed, ghost-tapped, or dropped a hold. |
| `on_event(e)` | `e.name`, `e.value` | Song chart event fired. |
| `on_pause()` / `on_resume()` / `on_game_over()` | — | Pause menu or Game Over triggered. |
| `on_state_change_end(e)` | `e.state` (+ results fields on `"results"`) | Global menu script: a menu screen opened (`"character_select"` is the V-Slice Freeplay's character select). |
| `on_menu_update(e)` | `e.dt`, `e.state` | Global menu script: every frame on a menu. |
| `on_story_change(e)` | `e.level`, `e.difficulty` | Global menu script: Story Mode selection changed. |

- `emit(name)` / `emit(name, val)` — dispatches a custom hook (`fn <name>(val)` / `function <name>(val)`) across all active scripts.

---

## 2. Song, Conductor & Transport

- **Metadata & clock:** `song()`, `song_len()` (ms), `diff()`, `stage()`, `bpm()`, `time()` (ms), `step()`, `beat()`, `beat_f()` (fractional beat).
- **Transport:** `end_song()`, `restart_song()`, `pause_song()`, `resume_song()`, `seek(ms)`, `countdown(act)`, `load_song(id)`. `countdown("skip")` from `on_create` starts the song right after loading, with the receptors already shown (Psych's `skipCountdown`).
- **Story playlist:** `story_mode()`, `set_story_mode(b)`, `playlist()`, `set_playlist(arr)`, `campaign_score()`.
- **Cutscenes:** `cutscenes_enabled()` is `false` when the game runs with `--skip-cutscenes`; check it before cancelling `on_countdown_start` / `on_song_end` to play a cutscene. `play_video` and `start_dialogue` already finish at once under that flag.

---

## 3. Gameplay, Health, Score & Custom Judgements

- **Health:** `hp()`, `set_hp(v)`, `add_hp(d)` (health is `0.0..2.0`; `1.0` is middle).
- **Score & counters:** `score()`, `set_score(v)`, `add_score(d)`, `combo()`, `sicks()`, `goods()`, `bads()`, `shits()`, `misses()`, `acc()`, `rank()`.
- **Rules & flags:** `set_practice(b)`, `set_ghost_tap(b)`, `set_cutscene(b)`, `set_can_pause(b)`, `lock_keys(b)`.
- **Custom judgements:** `set_judgements(list)`, `reset_judgements()`, `judgement_count(name)`.
  Each tier is a map/table with `{ name, window, base, health, score, combo_break, splash }` (tightest `window` in ms wins).

**Example (Lua — health drain on opponent hit):**
```lua
function on_opp_hit()
    if hp() > 0.2 then
        add_hp(-0.025)
    end
end
```

**Example (Rhai — custom 6-tier judgement system):**
```rhai
fn on_create() {
    set_judgements([
        #{ name: "marvelous", window: 22.0, base: "sick", health: 0.04, score: 500, combo_break: false, splash: true },
        #{ name: "sick",      window: 45.0, base: "sick", health: 0.03, score: 350, combo_break: false, splash: true },
        #{ name: "good",      window: 90.0, base: "good", health: 0.01, score: 200, combo_break: false, splash: false },
        #{ name: "bad",       window: 135.0, base: "bad", health: -0.02, score: 100, combo_break: true, splash: false },
        #{ name: "shit",      window: 160.0, base: "shit", health: -0.05, score: 50, combo_break: true, splash: false }
    ]);
}
```

---

## 4. Characters & Animations

- `play_anim(target, name[, force])` — plays an animation on `"bf"`, `"dad"`, `"gf"` (or a character/prop id). `force` defaults to `true`; pass `false` if you don't want to restart an animation that's already playing.
- `play_anim_frame(target, name, frame[, force])` — jumps directly to a specific frame.
- `dance(target[, force])` — plays idle/bop dance (`force` defaults to `false`).
- **Characters & stage swap:** `char_pos(target)`, `char_flip(target, x, y)`, `set_atlas_symbol_frame(target, symbol, frame)` (`frame < 0` clears), `swap_stage(stage_id)`.
- **Game Over customization:** `set_gameover_suffix(music[, sfx[, anim]])` picks `game-over<music>/` music, `loss-sfx<sfx>.ogg` (defaults to the music suffix) and `firstDeath<anim>`-style animations; `set_gameover_music(music[, confirm])` and `set_gameover_sound(sfx)` give explicit audio paths; `set_gameover_quote(path)` plays a line over the lowered music on the next death only (call it from `on_game_over`); `set_gameover_char(char_id)` shows another character on the screen; `set_gameover_bg(hex)` colors the backdrop (default black); `set_gameover_flash(hex[, dur])`; `set_gameover_can_exit(bool)`. Settings persist across retries. Music and loss sounds are looked up under `gameplay/playable-characters/<owner>/game-over/`, then `bf`, dropping trailing `-segments` of the suffix until one exists.
- `preload_char(id)` / `preload_char([ids])` — preload in `on_create()` so mid-song swaps don't hitch!
- `swap_char(role, id)` — swaps `"player"` / `"opponent"` / `"spectator"` at runtime.

**Example (Lua — smooth mid-song character swap):**
```lua
function on_create()
    preload_char("pico")
end

function on_event(e)
    if e.name == "SwapToPico" then
        swap_char("opponent", "pico")
        play_anim("dad", "hey", true)
    end
end
```

---

## 5. Props, Sprites, Text & Subtitles

- **Props:** `spawn_sprite(id, path, x, y, z[, hud])`, `spawn_sparrow(id, path, x, y, z, anims[, hud, pixel])`, `prop_pos(id, x, y)`, `prop_scroll(id, sx, sy)`, `prop_flip(id, x, y)`, `prop_z(id, z)`, `prop_vel(id, vx, vy[, ax, ay])`, `prop_idle_suffix(id, suffix)`, `set_prop_clip(id, x, y, w, h)`, `clear_prop_clip(id)`.
- **Text:** `spawn_text(id, s, x, y, size, hex)`, `spawn_hud_text(id, s, x, y, size, hex)`, `set_text(id, s)`, `text_style(id, size, hex)`.
- **Subtitles & Lyrics:** `subtitle_srt(path[, sync])`, `subtitle_lrc(path[, sync])`, `subtitle_load(path)`, `subtitle_config(map)`, `subtitle_style(tpl[, hl])`, `subtitle_colors(active_hex, inactive_hex)`, `subtitle_reset_config()`, `subtitle_clear()`.

**Example (Rhai — HUD warning banner that fades on beat):**
```rhai
fn on_create() {
    spawn_hud_text("warn", "WATCH OUT!", 640, 120, 40, "#FF3355");
    tween("warn", "alpha", 0.0, 0.0, "linear");
}

fn on_beat(e) {
    if e.beat % 4 == 0 {
        tween("warn", "alpha", 1.0, 0.0, "linear");
        tween("warn", "alpha", 0.0, 0.45, "quadOut");
    }
}
```

---

## 6. Camera & HUD

- **World camera:** `cam_zoom()`, `set_zoom(z)`, `zoom(z, s, ease)`, `pan_cam(x, y, s, ease)`, `cam_follow()`, `set_cam_follow(x, y)`, `cam_target_offset()`, `set_cam_target_offset(x, y)`, `reset_cam()`.
- **Camera & HUD flashes:** `hud_zoom()`, `hud_angle()`, `set_hud_angle(deg)`, `fade(hex, s, fade_in, hud)`, `flash(hex, s)`.
- **HUD position and rest zoom:** `set_hud_pos(x, y)` / `hud_pos()` move the whole HUD by screen pixels (x right, y down, like Flixel's `camHUD.x/y`); `set_default_hud_zoom(z)` / `default_hud_zoom()` set the zoom the HUD settles back to after bops (V-Slice's `defaultHUDCameraZoom`). Tween them with `tween("cam", "hud_x" | "hud_y" | "default_hud_zoom", to, s, ease)`.
- **Secondary / Picture-in-Picture cameras:** `create_cam(id, x, y, w, h[, zoom, layer, order])`, `set_cam_viewport(id, x, y, w, h)`, `set_cam_pos_id(id, x, y)`, `set_cam_zoom_id(id, zoom)`, `set_cam_angle_id(id, deg)`, `destroy_cam(id)`. (Coordinates are logical `1280x720`, scaled automatically to the window.)
- **HUD elements & icons:** `hud_element_visible(name[, b])` (`healthBar`, `healthBarBG`, `scoreText`, `iconP1`, `iconP2`, `comboPopUps`), `bar_colors(opp_hex, ply_hex)`, `set_icon(side, id)`, `icon_scale(side, s)`, `icon_bop(side, on)`.
- **Popups, grades & HUD bop:** `popup(judge, combo)`, `popups_vis(b)`, `popups_off(x, y)`, `popup_style("classic" | "pulse" | map)`, `set_rank_name(rank[, label])`, `set_grades(rules[, none])`, `set_clear_types(rules[, none])`, `grade()`, `clear_type()`, `set_hud_bop(amount)`, `reset_hud_bop()`, `botplay_text_pos(x, y[, align])`.

---

## 7. Notes, Strumlines, Modcharts & Scroll Velocity

- **Active notes:** `notes()`, `add_note(ms, dir, len_ms, kind)`, `kill_note(id)`, `set_note(id, map)` (fields `time`, `dir`, `len`, `kind`, `scoreable`, `alpha`; `notes()` reports each note's `alpha`).
- **Strumlines & modcharts:** `lane_pos(lane, x, y)`, `lane_home(lane)` (`[x, y]` receptor centre before `lane_pos` offsets), `strum_anim(lane, state)`, `splash(lane)`, `strum_style(side, scale, spacing)`, `set_strum_alpha(side, alpha)`, `vwoosh(side, in)`, `strum_bop(side, amount[, every_beats, duration_beats, ease])`, `holds_behind(side, behind)`.
- **Noteskins:** `noteskin(side)`, `set_noteskin(side, id)`, `popup_skin()`, `set_popup_skin(id)`, `preload_noteskin(id | [ids])`.
- **Scroll Velocity (SV):** `scroll_vel([side])`, `set_scroll_vel(v[, side])`, `add_scroll_vel(ms, v[, opts])`, `tween_scroll_vel(v, s[, ease, side])`, `set_scroll_velocities(list[, side])`, `scroll_teleport(d[, ms, side])`, `scroll_pos([ms, side])`, `clear_scroll_vel([side])`.

**Example (Rhai — gentle sine-wave modchart):**
```rhai
let t = 0.0;

fn on_update(e) {
    t += e.elapsed;
    for lane in 0..4 {
        let dy = sin_beat(1.0, 14.0) * (if lane % 2 == 0 { 1.0 } else { -1.0 });
        lane_pos(lane, 0.0, dy);
    }
}
```

### Modcharts (native modifiers)

StepMania / NotITG-style modifiers, evaluated by the engine every frame from a **beat timeline**: schedule the whole modchart in `on_create` and seeking, `--start-ms` and retries show exactly the same thing.

- `set_mod(name, value[, target])` / `ease_mod(name, value, beats, ease[, target])` — from the current beat.
- `set_mod_at(beat, name, value[, target])` / `ease_mod_at(beat, name, value, beats, ease[, target])` — at a song beat (fractional beats are fine).
- `get_mod(name[, target])` — this frame's value. `clear_mods([target])` removes every scheduled change.
- `target`: `"both"` (default), `"player"`, `"opponent"` or a lane number `0-7` (0-3 player, 4-7 opponent, like `lane_pos`). A lane target is a layer on top of the side value, like StepMania's per-column mods: it adds (`x` on lane 0 plus `x` on `"both"`), or multiplies for modifiers whose neutral is 1 (`scale`, `alpha`, …). `ease` is any tween ease name or `"instant"`. An ease starts from the value the modifier has when it begins.
- Changes made with `set_mod` / `ease_mod` while the song plays are dropped on retry (the script makes them again); the `_at` schedule is kept.

| Modifiers | Neutral | What they do |
| :--- | :--- | :--- |
| `x`, `y`, `z` | 0 | Offset in pixels (`z` points at the viewer: closer = bigger). |
| `angle` | 0 | Sprite rotation in degrees. |
| `rotate_x`, `rotate_y`, `rotate_z` | 0 | Rotate the whole strumline in 3D around its centre (degrees). |
| `fov` | 45 | Perspective field of view (degrees). |
| `reverse`, `centered` | 0 | Flip the scroll direction (0.5 = notes arrive flat) / move the receptors to the vertical centre. |
| `flip`, `invert` | 0 | Mirror the lanes / swap neighbouring lanes. |
| `scale`, `scale_x`, `scale_y`, `alpha` | 1 | Size and opacity multipliers. |
| `stealth`, `dark` | 0 | Hide the notes / the receptors. Like StepMania, fading notes (`stealth`, `hidden`, `sudden`) flash white on the way out: fully white at half, transparent only in the last half. |
| `hidden`, `sudden` (+ `hidden_offset`, `sudden_offset`) | 0 | Fade notes near / far from the receptors. |
| `confusion`, `dizzy`, `orient` | 0 | Spin (turns per beat), spin by distance, point notes along their path. |
| `drunk`, `tipsy` (+ `drunk_speed`, `tipsy_speed` = 1) | 0 | Sideways sway along the path / bobbing up and down. |
| `tornado`, `bumpy`, `wave`, `beat`, `zigzag`, `square`, `vibrate` | 0 | Path shapes: swing across lanes, in/out of the screen, speed waves, beat jolts, zigzag, square wave, jitter. |
| `path_angle` | 0 | Direction the notes come from (degrees). |
| `speed`, `boost`, `brake` | 1, 0, 0 | Scroll speed multiplier, speed up / slow down as notes approach. |

Notes, receptors, splashes, hold covers and holds (drawn as a bending strip) all follow the path. Sprites stay flat cards facing the screen: 3D rotations (around the strumline's current middle, `lane_pos` offsets included) move them and perspective sizes them; they are never squashed, mirrored or skewed. Hit timing never changes. A song without modifier events renders exactly as before.

**Example (Rhai):**
```rhai
fn on_create() {
    ease_mod_at(16, "drunk", 1.0, 4, "quadOut");
    ease_mod_at(32, "reverse", 1.0, 2, "quartInOut", "player");
    ease_mod_at(48, "rotate_x", 40, 4, "sineInOut");
    for b in 64..96 {
        set_mod_at(b, "tipsy", if b % 2 == 0 { 1.5 } else { -1.5 });
        ease_mod_at(b, "tipsy", 0.0, 1, "quartOut");
    }
    ease_mod_at(96, "stealth", 0.8, 2, "linear", "opponent");
}
```

---

## 8. Tweens & Timers

- `tween(target, prop, to, seconds, ease[, done_fn])` — smoothly animates `x`, `y`, `alpha`, `angle`, `scale`, etc. Common easings: `"linear"`, `"quadOut"`, `"quadInOut"`, `"cubicOut"`, `"expoOut"`, `"elasticOut"`, `"backOut"`.
- `after(seconds, fn_name[, arg])` — runs a callback once after `seconds`.
- `every(seconds, fn_name, count[, arg])` — repeats a callback `count` times.

---

## 9. Shaders & Built-in Sprite Filters

You don't need to write boilerplate shader setup—just point `set_shader` at a `.wgsl`, `.wesl`, or OpenFL/Flixel `.frag` / `.glsl` file and the engine compiles and caches it for you.

- **Custom shaders:** `set_shader(target, path)`, `shader_val(target, uniform_name, value)`, `shader_vec(target, uniform_name, ...)`, `set_blend(target, mode)`, `clear_shader(target)`.
- **Camera post-process shaders:** `set_cam_shader(cam, path)`, `cam_shader_val(cam, uniform_name, value)`, `cam_shader_vec(cam, uniform_name, x, y[, z, w])`, `clear_cam_shader([cam])` — `cam` can be `"game"`, `"hud"`, `"overlay"`, `"all"`, or a named sub-camera id. Supports WGSL/WESL and OpenFL GLSL (`.frag`).
- **Built-in sprite filters (no shader file needed!):**
  - `set_grayscale(target[, amount])`
  - `set_hsv(target, hue, sat, val)`
  - `set_mosaic(target, w[, h])`
  - `set_gaussian_blur(target[, amount])`
  - `set_inverse_dots(target[, amount])`

**Example (Lua — dramatic grayscale + blur on event):**
```lua
function on_event(e)
    if e.name == "Flashback" then
        set_grayscale("stage", 1.0)
        set_gaussian_blur("stage", 1.5)
    elseif e.name == "FlashbackEnd" then
        clear_shader("stage")
    end
end
```

---

## 10. Audio, Native DSP Effects & Visualizer

Heaven Engine has a built-in native DSP rack you can attach to **mix buses** (`master`, `music`, `sfx`, `ui`, or custom buses), **song stems** (`stem:inst`, `stem:player`, `stem:opponent`, `stem:spectator`, `stem:shared`), and **script sounds** (`snd:<tag>`).

- **Playback:** `play_snd(tag, path[, vol, loop, pitch])`, `stop_snd(tag)`, `pause_snd(tag)`, `snd_vol(tag, v)`.
- **Effects & buses:** `fx_add(target, name, kind)`, `fx_set(name, param, v)`, `fx_tween(name, param, v, beats[, ease])`, `fx_bypass(name, on)`, `fx_remove(name)`, `fx_clear(target)`, `audio_pan(target, pan)`, `bus_create(name)`, `bus_volume(name, v)`, `snd_bus(tag, bus)`.
  - Built-in kinds: `lowpass`, `highpass`, `bandpass`, `notch`, `peak`, `lowshelf`, `highshelf`, `delay`, `reverb`, `drive`, `bitcrush`, `gain`, `limiter`, `script:<id>` (custom DSP in `effects/<id>.rhai|.lua`), or `wasm:<id>` (a WebAssembly module in `effects/<id>.wasm`, see below).
  - WebAssembly effects run inside the mixer with no added delay. The module imports nothing and exports `memory`, `buffer() -> i32` (address of a buffer of 2048 interleaved `f32` samples), `process(frames: i32, channels: i32)` (in place; called once with 0 frames at load), and optionally `init(rate: f32)` and `set_param(index: i32, value: f32)`. Parameters are declared in `effects/<id>.json` as `{ "params": [["name", min, max, default], ...] }`; the index is the declaration order. Memory is capped at 4 MiB and each block has an instruction budget (400 per frame); a module that exceeds it or traps is disabled, plays dry and is reported.
- **Live audio analysis (gameplay):** `audio_bands(src, count[, min_hz, max_hz])`, `audio_level(src)`, `audio_bars(src, count[, db_range, max_step_per_s])`.

**Example (Lua — underwater lowpass sweep over 4 beats):**
```lua
function on_event(e)
    if e.name == "Underwater" then
        fx_add("stem:inst", "underwater", "lowpass")
        fx_tween("underwater", "cutoff", 600, 4, "quadOut")
    elseif e.name == "Surface" then
        fx_tween("underwater", "cutoff", 18000, 2, "quadIn")
    end
end
```

---

## 11. Cutscenes

- `start_cutscene(id | map)` — starts a cutscene timeline from `gameplay/cutscenes/<id>.json` or an inline map.
- `skip_cutscene()`, `cutscene_id()`.
- Related hooks: `on_cutscene_start`, `on_cutscene_step`, `on_cutscene_end`, `on_cutscene_skip`.

---

## 12. Menus, Results & Discord Rich Presence

- **Menus (global scripts with menu hooks):** `menu_state()`, `story_level()`, `story_diff()`, `story_variation()`, `set_story_diff_image([level, diff,] path)`, `set_story_level_name(level_id, name)`, `set_story_level_songs(level_id, songs)`, `set_story_level_title(level_id, path)`, `set_story_level_bg(level_id, hex)`, `set_story_level_prop(level_id, index, asset_path)`, `set_story_level_variations(level_id, variations)`, `set_story_selector_arrows(level_id, atlas_path, idle_prefix, toggle_prefix)`, `set_story_variation_nametag(level_id, variation, asset_path, sx, sy, ox, oy)`, `set_freeplay_locked(song_id, locked)`, `set_freeplay_order(song_id, priority)`, `set_freeplay_view(view)`, `set_freeplay_style(style_id)`, `set_freeplay_bg(path)`, `set_freeplay_backing_color(hex)`, `set_freeplay_hidden(song_id, hidden)`, `set_freeplay_text(slot, text)`, `spawn_freeplay_sprite(tag, path[, x, y[, scale[, z]]])`, `set_title_bg(path[, scale])`, `add_intro_texts(pairs)`, `watermark_text([side])`, `set_watermark_text([side,] text)`, `set_menu_bg(path[, scale])`, `set_menu_flash_bg(path[, scale])`.
- **Freeplay hooks (global menu scripts):** `on_freeplay_open(e)` (`e.character`), `on_freeplay_select(e)` (`e.song`, `e.difficulty`, `e.variation`, `e.character`, `e.random`: the Random capsule, with an empty `e.song`), `on_freeplay_confirm(e)` (cancelable via `e.cancel()`), `on_freeplay_close(e)`. `set_freeplay_text` accepts slots `"title"`, `"ost"`, `"hint"` (empty by default, drawn bottom-left), or `"capsule:<song_id>"`; pass `""` as path to `spawn_freeplay_sprite` or `set_freeplay_bg` to clear.
- **Results screen:** `set_sticker_pack(id)` (also used when the song is left without results), `set_results_character(id)`, `skip_results([skip])`.
- **Discord RPC (menus & gameplay):**
  - `set_discord_presence(details[, state, large_image, large_text, small_image, small_text])`
  - `clear_discord_presence()`
  - See [docs/DISCORD-RPC.md](DISCORD-RPC.md) for `mod.toml` `discord_app_id` and album covers.

**Example (Lua — custom menu watermark + Discord status):**
```lua
function on_state_change_end(e)
    if e.state == "main_menu" then
        set_watermark_text("left", "My Cool Mod v1.0")
        set_discord_presence("Browsing My Cool Mod", "Main Menu")
    end
end
```

---

## 13. Input, VFS, Storage, Preferences & Utilities

- **Input & screen:** `key_down(k)`, `key_hit(k)`, `ctrl_down(c)`, `ctrl_hit(c)`, `screen_size()`, `screenshot([name])`.
- **Sandboxed VFS & JSON:** `file_exists(p)`, `dir_exists(p)`, `ls(p)`, `read_file(p)`, `read_merged(p)`, `from_json(s)`, `to_json(v)`.
- **Persistent mod save store:** `save_get(k)`, `save_set(k, v)`, `save_del(k)`, `save_keys()`, `save_flush()`, `global_set(k, v)`.
- **User & mod preferences:** `pref(k)`, `pref_saved(k)`, `pref_override(k, v)`, `pref_set(k, v[, save])`, `pref_clear_override(k)`, `mod_pref_register(k, def)`, `mod_pref(k)`, `mod_pref_set(k, v[, save])`.
- **Math & debug:** `lerp(a, b, t)`, `clamp(v, lo, hi)`, `remap(v, a1, a2, b1, b2)`, `sin_beat(mult, amp)`, `cos_beat(mult, amp)`, `rand()`, `log(msg)`, `warn(msg)`, `err(msg)`.
