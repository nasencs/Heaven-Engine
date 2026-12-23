---@meta
-- Heaven Engine Scripting API definitions for Lua Language Server (VS Code / LuaLS).
-- Auto-generated from `SCRIPT_API_CATALOG` and `collect_api_entries()`.
-- Regenerate with: `cargo run -- --dump-lua-defs:docs/heaven_api.lua`
--
-- Canonical naming convention (both Lua and Rhai):
--   - Functions: snake_case with explicit verbs (`play_anim`, `set_shader`, `set_discord_presence`).
--   - Hooks:     snake_case with `on_` prefix (`on_create`, `on_update`, `on_beat`, `on_opp_hit`, `on_event`).

---@class HeavenEvent
---@field elapsed? number Frame delta time in seconds (`on_update`, `on_menu_update`).
---@field dt? number Alias of `elapsed`.
---@field beat? integer Current song beat (`on_beat`).
---@field step? integer Current song step (`on_step`).
---@field measure? integer Current song measure (`on_measure`).
---@field name? string Event name (`on_event`).
---@field value? any Event payload (`on_event`).
---@field lane? integer Note lane 0..3 (`on_hit`, `on_opp_hit`, `on_miss`).
---@field dir? integer Alias of `lane`.
---@field kind? string Note kind (`on_hit`, `on_opp_hit`, `on_miss`).
---@field judgement? string Judgement name (`on_hit`).
---@field params? table<string, any> V-Slice note parameters by name (`on_hit`, `on_opp_hit`, `on_miss`, `on_hold_drop`).
---@field state? string Active menu screen (`on_state_change_end`, `on_menu_update`, `on_freeplay_*`).
---@field level? string Story level id (`on_story_change`), or the one the Freeplay song is listed under (`on_freeplay_*`).
---@field difficulty? string Selected difficulty (`on_story_change`, `on_state_change_end`, `on_freeplay_*`).
---@field song? string Selected song id (`on_freeplay_select`, `on_freeplay_confirm`, `on_freeplay_close`).
---@field variation? string Selected chart variation (`on_freeplay_select`, `on_freeplay_confirm`, `on_freeplay_close`).
---@field character? string Active playable character id (`on_freeplay_*`).
---@field random? boolean Whether the Random capsule is selected (`on_freeplay_select`, `on_freeplay_confirm`).
---@field instrumentals? (string|table)[] Instrumentals to choose from: ids (`""` the chart's own) or `{id, name}`; assign a new array (`on_freeplay_instrumentals`).
---@field instrumental? string Alternate instrumental chosen, `""` for the chart's own (`on_freeplay_confirm`).

-- ============================================================================
-- Canonical Hooks (implement any of these in your script)
-- ============================================================================
-- function on_create() end
-- function on_destroy() end
-- function on_update(e) end          -- e.elapsed (seconds)
-- function on_song_loaded() end
-- function on_song_start() end
-- function on_song_end() end
-- function on_beat(e) end            -- e.beat
-- function on_step(e) end            -- e.step
-- function on_measure(e) end         -- e.measure
-- function on_hit(e) end             -- e.lane, e.kind, e.judgement
-- function on_opp_hit(e) end         -- e.lane, e.kind
-- function on_miss(e) end            -- e.lane, e.kind
-- function on_ghost_miss(e) end
-- function on_hold_drop(e) end
-- function on_event(e) end           -- e.name, e.value
-- function on_pause() end
-- function on_resume() end
-- function on_game_over() end
-- function on_game_over_confirm(e) end -- cancelable; e.anim, e.delay (writable)
-- function on_retry() end
-- function on_video_end(e) end       -- e.id (spawn_video)
-- function on_state_change_end(e) end -- global menu scripts
-- function on_menu_update(e) end      -- global menu scripts
-- function on_story_change(e) end     -- global menu scripts
-- function on_freeplay_open(e) end    -- global menu scripts (e.character)
-- function on_freeplay_select(e) end  -- global menu scripts (e.song, e.difficulty, e.variation, e.character, e.random)
-- function on_freeplay_instrumentals(e) end -- global menu scripts (replace e.instrumentals)
-- function on_freeplay_confirm(e) end -- cancelable (return false or e.cancel()); e.instrumental
-- function on_freeplay_close(e) end   -- global menu scripts

-- ============================================================================
-- API Reference Overview (from SCRIPT_API_CATALOG)
-- ============================================================================
-- [debug] log(msg) / warn(msg) / err(msg): Log runtime message
-- [song] song() / song_len() / diff() / stage() / instrumental(): Song metadata and length in ms; instrumental() is the alternate instrumental playing ("" for the chart's own)
-- [song] bpm() / time() / step() / beat() / beat_f(): Conductor timing queries
-- [notes] scroll_vel([side]) / set_scroll_vel(v[, side]) / add_scroll_vel(ms, v[, opts]) / tween_scroll_vel(v, s[, ease, side]) / set_scroll_velocities(list[, side]) / scroll_teleport(d[, ms, side]) / scroll_pos([ms, side]) / clear_scroll_vel([side]): osu!mania / Quaver / V-Slice variable scroll velocity timeline & teleports
-- [events] emit(name) / emit(name, val): Dispatch HookKind::Custom(name) across scripts
-- [gameplay] hp() / set_hp(v) / add_hp(d): Health control
-- [gameplay] score() / set_score(v) / add_score(d): Score control
-- [gameplay] combo() / sicks() / goods() / bads() / shits() / misses() / acc() / rank(): Rating counters and accuracy
-- [gameplay] set_practice(b) / set_ghost_tap(b) / set_cutscene(b) / set_can_pause(b) / lock_keys(b): Gameplay and pause mode flags
-- [gameplay] end_song() / restart_song() / pause_song() / resume_song() / seek(ms) / countdown(act) / load_song(id[, difficulty[, variation[, instrumental]]]) / exit_song([menu]): Song transport, countdown, playlist transitions (load_song also starts a song from the menus, with an alternate instrumental) and leaving for a menu (main, story, freeplay)
-- [gameplay] set_pause_music_suffix(suffix) / add_pause_credit(text): Pause music breakfast<suffix> (V-Slice PauseSubState.musicSuffix) and extra credit lines under the artist
-- [gameplay] story_mode() / set_story_mode(b) / playlist() / set_playlist(arr) / campaign_score() / cutscenes_enabled(): Story playlist queue inspection and mutation; cutscenes_enabled() is false with --skip-cutscenes
-- [camera] cam_zoom() / set_zoom(z) / zoom(z, s, ease) / pan_cam(x, y, s, ease) / cam_follow() / set_cam_follow(x, y) / cam_target_offset() / set_cam_target_offset(x, y) / reset_cam(): Camera zoom, pan, follow target, target offset and reset
-- [hud] hud_zoom() / default_hud_zoom() / set_default_hud_zoom(z) / hud_angle() / set_hud_angle(deg) / hud_pos() / set_hud_pos(x, y) / fade(hex, s, in, hud) / flash(hex, s): HUD camera zoom it settles to, angle, screen offset (tween props hud_x / hud_y / default_hud_zoom), flash and fades
-- [hud] bar_colors(opp, ply) / set_icon(side, id) / icon_scale(side, s) / icon_bop(side, on): Health bar colors and icon state
-- [hud] hud_element_visible(name) / hud_element_visible(name, b) / hud_element_alpha(name) / set_hud_element_alpha(name, alpha[, s, ease]): Show, hide or fade one HUD element: healthBar, healthBarBG, scoreText, iconP1, iconP2, comboPopUps (no alpha)
-- [notes] noteskin(side) / set_noteskin(side, id) / popup_skin() / set_popup_skin(id) / preload_noteskin(id | [ids]): Swap or preload a strumline's noteskin or the popup graphics at runtime
-- [menus] menu_state() / story_level() / story_diff(): Open screen (play, title, main_menu, story_menu, freeplay, options, credits) and Story Mode selection
-- [menus] set_story_diff_image([level, diff,] path) / watermark_text([side]) / set_watermark_text([side,] text) / set_menu_bg(path[, scale]) / set_menu_flash_bg(path[, scale]): Story difficulty images, menu watermarks and main menu backgrounds (menu screens only)
-- [menus] set_sticker_pack(id) / set_results_character(id) / skip_results([skip]): Results screen: sticker pack of the exit transition, playable character, or skip it
-- [hud] popup(judge, combo) / popups_vis(b) / popups_off(x, y): Judgement and combo popup control; popup() also shows any image the popup skin names in ui.judgments
-- [character] play_anim(t, name[, force]) / play_anim_frame(t, name, frame[, force]) / dance(t[, force]) / char_pos(t) / char_flip(t, x, y) / swap_char(role, id): Character animations, transform and runtime swap
-- [character] set_idle_suffix(t, suffix) / set_dance_alternate(t, alternate | nil) / pause_anim(t) / resume_anim(t): Dance animation suffix without touching sing animations (V-Slice idleSuffix), danceLeft/danceRight alternation (shouldAlternate; nil picks it from the animations), and holding a character's or prop's animation on its frame until resumed or another plays
-- [character] preload_char(id) / preload_char([ids]): Load characters ahead of time so swap_char/char_spawn do not hitch mid-song
-- [notes] notes() / add_note(t, dir, len, kind[, params]) / kill_note(id) / set_note(id, map): Active note inspection and mutation (set_note fields: time, dir, len, kind, scoreable, alpha); params are the note's V-Slice parameters by name
-- [notes] lane_pos(l, x, y) / lane_home(l) / strum_anim(l, state) / splash(l) / strum_style(side, sc, sp) / vwoosh(side, in): Strumline receptor animations, modchart and vwoosh
-- [notes] set_mod(name, v[, target]) / ease_mod(name, v, beats, ease[, target]) / set_mod_at(beat, name, v[, target]) / ease_mod_at(beat, name, v, beats, ease[, target]) / get_mod(name[, target]) / clear_mods([target]): StepMania-style modifiers (drunk, tipsy, reverse, rotate_x, stealth, ...) on a beat timeline; target = "both", "player", "opponent" or lane 0-7 (lane targets add to the side value)
-- [props] spawn_sprite / spawn_sparrow(id, path, x, y, z, anims[, hud, pixel]) / prop_pos / prop_scroll / prop_flip / prop_z / prop_vel: Dynamic world/HUD props and velocity; `pixel` forces nearest sampling for spawn_sparrow / spawn_atlas
-- [props] spawn_video / spawn_hud_video(id, path, x, y, z) / resume_video(id) / pause_video(id) / seek_video(id, ms): A video file (path, or with .mp4/.mkv) as a 1280x720 prop centred on x, y, paused on its first frame; prop functions work on it; picture only (ffmpeg), held while the game is paused; on_video_end(e.id) when it ends
-- [props] prop_idle_suffix(id, suffix): Bopper idle suffix of a prop (V-Slice idleSuffix): beat dances play idle<suffix> / danceLeft<suffix> / danceRight<suffix>
-- [text] spawn_text(id, s, x, y, sz, hex) / spawn_hud_text(...) / set_text(id, s) / set_text_spans(id, [[s, hex], ...]) / text_style(id, sz, hex): World and HUD dynamic text, optionally in coloured parts
-- [text] subtitle_srt(path[, sync]) / subtitle_lrc(path[, sync]) / subtitle_load(path) / subtitle_config(map) / subtitle_style(tpl[, hl]) / subtitle_colors(act, inact) / subtitle_reset_config() / subtitle_clear(): Timed SRT/LRC/Enhanced-LRC subtitles & customizable lyric animations on the HUD
-- [tween] tween(target, prop, to, s, ease[, done_fn]) / after(s, fn[, arg]) / every(s, fn, n[, arg]): Property tweens and scheduled callbacks
-- [audio] play_snd(tag, path[, vol, loop, pitch, start_ms]) / stop_snd(tag) / pause_snd(tag) / snd_vol(tag, v): Tagged audio channel playback and control
-- [input] vibrate(s[, amplitude]): Rumble the active controller (haptics preference "All" only)
-- [character] char_attach_atlas(t, id, symbol, path[, hide_placeholder]) / char_attach_frame(t, id, frame) / char_attach_pose(t, id, x, y, angle[, scale | sx, sy]) / char_attach_style(t, id, flip_x, alpha) / char_attach_vis(t, id, b): Animate atlases drawn inside a character's symbol (lip-sync, tails): frame, pose and scale about the centre, style, visibility; hide_placeholder hides what the symbol draws itself
-- [audio] fx_add(target, name, kind) / fx_set(name, param, v) / fx_tween(name, param, v, beats[, ease]) / fx_bypass(name, on) / fx_remove(name) / fx_clear(target) / audio_pan(target, pan) / bus_create(name) / bus_volume(name, v) / snd_bus(tag, bus): Native effects on buses (master, music, sfx, ui, named), song stems (stem:inst/player/opponent/spectator/shared) and script sounds (snd:<tag>); kinds: lowpass, highpass, bandpass, notch, peak, lowshelf, highshelf, delay, reverb, drive, bitcrush, gain, limiter, script:<id> for effects/<id>.rhai|.lua (fn process(buf, p) per block on its own thread, ~48 ms delay hidden on stems), or wasm:<id> for effects/<id>.wasm (WebAssembly on the audio thread, no delay, instruction budget, params in effects/<id>.json); pan -1..1; tweens in beats on the song clock
-- [audio] audio_bands(src, count[, min_hz, max_hz]) / audio_level(src) / audio_bars(src, count[, db_range, max_step_per_s]): Visualizer data (gameplay only) from a bus or a stem (stem:inst/player/opponent/spectator/shared), as heard now: log-spaced band levels (default 30-16000 Hz, up to 128) or the overall level, 0..1 on a -60..0 dBFS scale with instant rise and ~0.12 s fall; or FNF speaker bars (up to 32, 1/16 steps over db_range dB, default 40, moving at most max_step_per_s, default 6); unknown sources read as silence
-- [input] key_down(k) / key_hit(k) / ctrl_down(c) / ctrl_hit(c) / screen_size() / screenshot([name]): Keyboard, control, window and capture API; key_down/key_hit/key_up also take an array of key names (true if any matches), such as a mod_pref_key binding
-- [vfs] file_exists(p) / dir_exists(p) / ls(p) / read_file(p) / read_merged(p) / from_json(s) / to_json(v): Mod-sandboxed VFS and JSON utilities
-- [store] save_get(k) / save_set(k, v) / save_del(k) / save_keys() / save_flush() / global_set(k, v): Persistent mod-scoped key-value store
-- [preferences] pref(k) / pref_saved(k) / pref_override(k, v) / pref_set(k, v[, save]) / pref_clear_override(k) / mod_pref_register(k, def) / mod_pref_key(k, label, desc, default) / mod_pref(k) / mod_pref_set(k, v[, save]): V-Slice user preferences, session overrides, and mod custom settings; mod_pref_key declares a key binding (a key name or [primary, alternate]) the player rebinds under Options > Controls, read back as a two-name array for key_hit
-- [math] lerp(a, b, t) / clamp(v, lo, hi) / remap(...) / sin_beat(m, a) / cos_beat(m, a) / rand(): Interpolation, beat math and RNG
-- [cutscene] start_cutscene(id | map) / skip_cutscene() / cutscene_id(): Queue a cutscene timeline from gameplay/cutscenes/<id>.json or a map of the same shape; hooks on_cutscene_start/on_cutscene_step/on_cutscene_end/on_cutscene_skip
-- [shader] set_shader(t, path) / set_shader_val(t, k, v) / set_shader_vec(...) / set_shader_tex(t, path) / set_blend(t, m) / clear_shader(t) / copy_shader(from, to): Custom WGSL/WESL or OpenFL GLSL (.frag) shaders, blend modes and presets; GLSL uniforms are set by name with set_shader_val/set_shader_vec; copy_shader gives a target the built-in shader another has now
-- [shader] set_grayscale(t[, amount]) / set_hsv(t, hue, sat, val) / set_mosaic(t, w[, h]) / set_gaussian_blur(t[, amount]) / set_inverse_dots(t[, amount]): Grayscale, HSV, mosaic, gaussian blur and inverse-dots sprite filters
-- [gameplay] set_judgements([#{name, window, base, health, score, combo_break, splash}, ...]) / reset_judgements() / judgement_count(name): Any number of hit windows (ms, tightest wins; the widest is the hit window, any width), each counted as a V-Slice base tier, also with osu!lazer scoring; skin ui.judgments.<name> gives its popup
-- [hud] set_rank_name(rank[, label]): Score-line label of a clear rank (marvelous, perfect, excellent, great, good, loss); no label restores the default
-- [hud] set_grades([#{name, accuracy, clear}, ...][, none]) / set_clear_types([#{name, only, max_breaks}, ...][, none]) / grade() / clear_type(): Ordered grade and clear-type rules (first match wins; `none` before the first judged note); grades replace the score-line rank
-- [hud] set_hud_bop(amount) / reset_hud_bop() / botplay_text_pos(x, y[, align]): HUD zoom per camera bop (0 = off; kept over retries and chart bop events) and the botplay text position
-- [hud] popup_style("classic" | "pulse" | #{mode, x, y, scale, duration, hide, combo_y, combo_spacing, ease}): Judgement popups: V-Slice falling popups, or one popup at a fixed screen point that pulses and hides
-- [notes] strum_bop(side, amount[, every_beats, duration_beats, ease]) / holds_behind(side, behind): Receptor beat bop (amount 0.05 = +5%; 0 turns it off; ease = curve name, default quadOut) and hold notes drawn under the receptors
-- [system] set_discord_presence(details[, state, large_image, large_text, small_image, small_text]) / clear_discord_presence(): Override or restore Discord Rich Presence from menu or gameplay scripts
-- [shader] set_cam_shader(cam, path) / set_cam_shader_val(cam, key, v) / set_cam_shader_vec(cam, key, x, y[, z, w]) / clear_cam_shader([cam]): Fullscreen WGSL/WESL or OpenFL GLSL (.frag) post-process shaders on game, hud, overlay, or named sub-cameras
-- [camera] create_cam(id, x, y, w, h[, zoom, layer, order]) / set_cam_viewport(id, x, y, w, h) / set_cam_pos_id(id, x, y) / set_cam_zoom_id(id, zoom) / set_cam_angle_id(id, deg) / destroy_cam(id): Dynamic secondary / picture-in-picture cameras with logical 1280x720 viewports
-- [character] set_atlas_symbol_frame(target, symbol, frame): Override the displayed frame of a named symbol inside a character's Adobe Animate atlas (frame < 0 clears)
-- [stage] swap_stage(stage_id): Swap the active stage at runtime, keeping dynamic script props and updating character slots/zoom
-- [gameplay] set_gameover_suffix(music[, sfx[, anim]]) / set_gameover_music(music[, confirm]) / set_gameover_sound(sfx) / set_gameover_quote(path[, subtitles[, delay_s]]) / set_gameover_char(char_id) / set_gameover_bg(hex) / set_gameover_flash(hex[, dur]) / set_gameover_can_exit(bool) / set_gameover_can_retry(bool) / set_gameover_follow(bool): Customize the Game Over screen: music/loss-sound/animation suffixes, explicit audio, a one-death quote with optional subtitles and delay, a replacement character, background color, flash, whether the player can exit or retry, and whether the screen or scripts move the camera; on_game_over_confirm picks the confirm animation (e.anim) and fade delay (e.delay) or cancels the retry
-- [notes] set_strum_alpha(side, alpha): Set continuous alpha (0..1) for all lanes of player, opponent, or both strumlines
-- [menu] set_freeplay_locked(song_id, locked) / set_freeplay_order(song_id, priority) / set_story_level_order(level_id, priority) / set_freeplay_view(view) / set_freeplay_style(style_id) / set_freeplay_bg(path) / set_freeplay_backing_color(hex) / set_freeplay_hidden(song_id, hidden) / set_freeplay_text(slot, text) / spawn_freeplay_sprite(tag, path[, x, y[, scale[, z]]]): Lock/unlock, hide, or reorder songs in Freeplay; choose view ('vslice'/'genesis'), style, background image, backing color, texts ('title', 'ost', 'hint', 'capsule:<song_id>', live 'rating:<song_id>[:<difficulty>]', 'card:1'..'card:3', 'instrumental'), and custom sprites (empty path removes)
-- [menu] song_beaten(song[, difficulties[, variation]]) / level_beaten(level[, difficulties[, variation]]): V-Slice Save.hasBeatenSong / hasBeatenLevel: whether the save has a positive score on any of the difficulties (easy, normal and hard when nil or left out), in menus and songs
-- [system] date(): Local date and time: {year, month (1-12), day, hour, minute, second, weekday (0 = Sunday)}
-- [menu] set_title_bg(path[, scale]) / add_intro_texts(pairs): Override the title screen background image and append extra [line1, line2] intro text pairs
-- [menu] set_story_level_songs(level_id, songs) / set_story_level_tracks(level_id, names) / set_story_level_title(level_id, path) / set_story_level_bg(level_id, hex) / set_story_level_name(level_id, name) / set_story_level_prop(level_id, index, asset_path) / set_story_level_variations(level_id, variations) / set_story_selector_arrows(level_id, atlas_path, idle_prefix, toggle_prefix) / set_story_variation_nametag(level_id, variation, asset_path, scale_x, scale_y, off_x, off_y) / story_variation(): Dynamically override a Story Mode week's song playlist, the names listed under TRACKS, title image, background hex color, display name, prop asset paths, selectable variations (cycled with Q/E), custom variation selector arrows, or custom variation nametags; story_variation() returns the selected variation
-- [stage] set_prop_clip(id, x, y, w, h) / clear_prop_clip(id): Crop a sprite prop to a pixel sub-rectangle without stretching (Bevy Sprite::rect); clear_prop_clip restores the full image

-- ============================================================================
-- Global Functions (all registered runtime bindings)
-- ============================================================================

--- Rating counters and accuracy (`combo() / sicks() / goods() / bads() / shits() / misses() / acc() / rank()`)
---@return any
function acc() end

---@param arg1 any
---@param arg2 any
---@return any
function add_anim(arg1, arg2) end

--- Health control (`hp() / set_hp(v) / add_hp(d)`)
---@param arg1 any
---@return any
function add_hp(arg1) end

--- Override the title screen background image and append extra [line1, line2] intro text pairs (`set_title_bg(path[, scale]) / add_intro_texts(pairs)`)
---@param arg1 any
---@return any
function add_intro_texts(arg1) end

--- Active note inspection and mutation (set_note fields: time, dir, len, kind, scoreable, alpha); params are the note's V-Slice parameters by name (`notes() / add_note(t, dir, len, kind[, params]) / kill_note(id) / set_note(id, map)`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5? any
---@return any
function add_note(arg1, arg2, arg3, arg4, arg5) end

--- Pause music breakfast<suffix> (V-Slice PauseSubState.musicSuffix) and extra credit lines under the artist (`set_pause_music_suffix(suffix) / add_pause_credit(text)`)
---@param arg1 any
---@return any
function add_pause_credit(arg1) end

--- Score control (`score() / set_score(v) / add_score(d)`)
---@param arg1 any
---@return any
function add_score(arg1) end

--- osu!mania / Quaver / V-Slice variable scroll velocity timeline & teleports (`scroll_vel([side]) / set_scroll_vel(v[, side]) / add_scroll_vel(ms, v[, opts]) / tween_scroll_vel(v, s[, ease, side]) / set_scroll_velocities(list[, side]) / scroll_teleport(d[, ms, side]) / scroll_pos([ms, side]) / clear_scroll_vel([side])`)
---@param arg1 any
---@param arg2 any
---@param arg3? any
---@param arg4? any
---@param arg5? any
---@param arg6? any
---@return any
function add_scroll_vel(arg1, arg2, arg3, arg4, arg5, arg6) end

--- Property tweens and scheduled callbacks (`tween(target, prop, to, s, ease[, done_fn]) / after(s, fn[, arg]) / every(s, fn, n[, arg])`)
---@param arg1 any
---@param arg2 any
---@param arg3? any
---@return any
function after(arg1, arg2, arg3) end

--- Visualizer data (gameplay only) from a bus or a stem (stem:inst/player/opponent/spectator/shared), as heard now: log-spaced band levels (default 30-16000 Hz, up to 128) or the overall level, 0..1 on a -60..0 dBFS scale with instant rise and ~0.12 s fall; or FNF speaker bars (up to 32, 1/16 steps over db_range dB, default 40, moving at most max_step_per_s, default 6); unknown sources read as silence (`audio_bands(src, count[, min_hz, max_hz]) / audio_level(src) / audio_bars(src, count[, db_range, max_step_per_s])`)
---@param arg1 any
---@param arg2 any
---@param arg3? any
---@param arg4? any
---@return any
function audio_bands(arg1, arg2, arg3, arg4) end

--- Visualizer data (gameplay only) from a bus or a stem (stem:inst/player/opponent/spectator/shared), as heard now: log-spaced band levels (default 30-16000 Hz, up to 128) or the overall level, 0..1 on a -60..0 dBFS scale with instant rise and ~0.12 s fall; or FNF speaker bars (up to 32, 1/16 steps over db_range dB, default 40, moving at most max_step_per_s, default 6); unknown sources read as silence (`audio_bands(src, count[, min_hz, max_hz]) / audio_level(src) / audio_bars(src, count[, db_range, max_step_per_s])`)
---@param arg1 any
---@param arg2 any
---@param arg3? any
---@param arg4? any
---@return any
function audio_bars(arg1, arg2, arg3, arg4) end

--- Visualizer data (gameplay only) from a bus or a stem (stem:inst/player/opponent/spectator/shared), as heard now: log-spaced band levels (default 30-16000 Hz, up to 128) or the overall level, 0..1 on a -60..0 dBFS scale with instant rise and ~0.12 s fall; or FNF speaker bars (up to 32, 1/16 steps over db_range dB, default 40, moving at most max_step_per_s, default 6); unknown sources read as silence (`audio_bands(src, count[, min_hz, max_hz]) / audio_level(src) / audio_bars(src, count[, db_range, max_step_per_s])`)
---@param arg1 any
---@return any
function audio_level(arg1) end

--- Native effects on buses (master, music, sfx, ui, named), song stems (stem:inst/player/opponent/spectator/shared) and script sounds (snd:<tag>); kinds: lowpass, highpass, bandpass, notch, peak, lowshelf, highshelf, delay, reverb, drive, bitcrush, gain, limiter, script:<id> for effects/<id>.rhai|.lua (fn process(buf, p) per block on its own thread, ~48 ms delay hidden on stems), or wasm:<id> for effects/<id>.wasm (WebAssembly on the audio thread, no delay, instruction budget, params in effects/<id>.json); pan -1..1; tweens in beats on the song clock (`fx_add(target, name, kind) / fx_set(name, param, v) / fx_tween(name, param, v, beats[, ease]) / fx_bypass(name, on) / fx_remove(name) / fx_clear(target) / audio_pan(target, pan) / bus_create(name) / bus_volume(name, v) / snd_bus(tag, bus)`)
---@param arg1 any
---@param arg2 any
---@return any
function audio_pan(arg1, arg2) end

--- Rating counters and accuracy (`combo() / sicks() / goods() / bads() / shits() / misses() / acc() / rank()`)
---@return any
function bads() end

--- Health bar colors and icon state (`bar_colors(opp, ply) / set_icon(side, id) / icon_scale(side, s) / icon_bop(side, on)`)
---@param arg1 any
---@param arg2 any
---@return any
function bar_colors(arg1, arg2) end

--- Conductor timing queries (`bpm() / time() / step() / beat() / beat_f()`)
---@return any
function beat() end

--- Conductor timing queries (`bpm() / time() / step() / beat() / beat_f()`)
---@return any
function beat_f() end

---@return any
function beat_ms() end

---@param arg1 any
---@return any
function bf_anim(arg1) end

---@return any
function botplay() end

--- HUD zoom per camera bop (0 = off; kept over retries and chart bop events) and the botplay text position (`set_hud_bop(amount) / reset_hud_bop() / botplay_text_pos(x, y[, align])`)
---@param arg1 any
---@param arg2 any
---@param arg3? any
---@return any
function botplay_text_pos(arg1, arg2, arg3) end

--- Conductor timing queries (`bpm() / time() / step() / beat() / beat_f()`)
---@return any
function bpm() end

--- Native effects on buses (master, music, sfx, ui, named), song stems (stem:inst/player/opponent/spectator/shared) and script sounds (snd:<tag>); kinds: lowpass, highpass, bandpass, notch, peak, lowshelf, highshelf, delay, reverb, drive, bitcrush, gain, limiter, script:<id> for effects/<id>.rhai|.lua (fn process(buf, p) per block on its own thread, ~48 ms delay hidden on stems), or wasm:<id> for effects/<id>.wasm (WebAssembly on the audio thread, no delay, instruction budget, params in effects/<id>.json); pan -1..1; tweens in beats on the song clock (`fx_add(target, name, kind) / fx_set(name, param, v) / fx_tween(name, param, v, beats[, ease]) / fx_bypass(name, on) / fx_remove(name) / fx_clear(target) / audio_pan(target, pan) / bus_create(name) / bus_volume(name, v) / snd_bus(tag, bus)`)
---@param arg1 any
---@return any
function bus_create(arg1) end

--- Native effects on buses (master, music, sfx, ui, named), song stems (stem:inst/player/opponent/spectator/shared) and script sounds (snd:<tag>); kinds: lowpass, highpass, bandpass, notch, peak, lowshelf, highshelf, delay, reverb, drive, bitcrush, gain, limiter, script:<id> for effects/<id>.rhai|.lua (fn process(buf, p) per block on its own thread, ~48 ms delay hidden on stems), or wasm:<id> for effects/<id>.wasm (WebAssembly on the audio thread, no delay, instruction budget, params in effects/<id>.json); pan -1..1; tweens in beats on the song clock (`fx_add(target, name, kind) / fx_set(name, param, v) / fx_tween(name, param, v, beats[, ease]) / fx_bypass(name, on) / fx_remove(name) / fx_clear(target) / audio_pan(target, pan) / bus_create(name) / bus_volume(name, v) / snd_bus(tag, bus)`)
---@param arg1 any
---@param arg2 any
---@return any
function bus_volume(arg1, arg2) end

---@return any
function cam_angle() end

---@param arg1 any
---@param arg2 any
---@return any
function cam_bop(arg1, arg2) end

--- Camera zoom, pan, follow target, target offset and reset (`cam_zoom() / set_zoom(z) / zoom(z, s, ease) / pan_cam(x, y, s, ease) / cam_follow() / set_cam_follow(x, y) / cam_target_offset() / set_cam_target_offset(x, y) / reset_cam()`)
---@return any
function cam_follow() end

---@return any
function cam_pos() end

--- Camera zoom, pan, follow target, target offset and reset (`cam_zoom() / set_zoom(z) / zoom(z, s, ease) / pan_cam(x, y, s, ease) / cam_follow() / set_cam_follow(x, y) / cam_target_offset() / set_cam_target_offset(x, y) / reset_cam()`)
---@return any
function cam_target_offset() end

---@param arg1 any
---@param arg2 any
---@param arg3? any
---@return any
function cam_turn(arg1, arg2, arg3) end

--- Camera zoom, pan, follow target, target offset and reset (`cam_zoom() / set_zoom(z) / zoom(z, s, ease) / pan_cam(x, y, s, ease) / cam_follow() / set_cam_follow(x, y) / cam_target_offset() / set_cam_target_offset(x, y) / reset_cam()`)
---@return any
function cam_zoom() end

--- Story playlist queue inspection and mutation; cutscenes_enabled() is false with --skip-cutscenes (`story_mode() / set_story_mode(b) / playlist() / set_playlist(arr) / campaign_score() / cutscenes_enabled()`)
---@return any
function campaign_score() end

---@return any
function can_pause() end

---@param arg1 any
---@return any
function cancel_timer(arg1) end

---@param arg1 any
---@param arg2 any
---@return any
function cancel_tween(arg1, arg2) end

---@param arg1 any
---@return any
function cancel_tweens(arg1) end

---@param arg1 any
---@param arg2 any
---@return any
function cfg(arg1, arg2) end

---@param arg1 any
---@param arg2 any
---@return any
function char_alpha(arg1, arg2) end

---@param arg1 any
---@return any
function char_anim(arg1) end

---@param arg1 any
---@return any
function char_anim_finished(arg1) end

--- Animate atlases drawn inside a character's symbol (lip-sync, tails): frame, pose and scale about the centre, style, visibility; hide_placeholder hides what the symbol draws itself (`char_attach_atlas(t, id, symbol, path[, hide_placeholder]) / char_attach_frame(t, id, frame) / char_attach_pose(t, id, x, y, angle[, scale | sx, sy]) / char_attach_style(t, id, flip_x, alpha) / char_attach_vis(t, id, b)`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5? any
---@return any
function char_attach_atlas(arg1, arg2, arg3, arg4, arg5) end

--- Animate atlases drawn inside a character's symbol (lip-sync, tails): frame, pose and scale about the centre, style, visibility; hide_placeholder hides what the symbol draws itself (`char_attach_atlas(t, id, symbol, path[, hide_placeholder]) / char_attach_frame(t, id, frame) / char_attach_pose(t, id, x, y, angle[, scale | sx, sy]) / char_attach_style(t, id, flip_x, alpha) / char_attach_vis(t, id, b)`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@return any
function char_attach_frame(arg1, arg2, arg3) end

--- Animate atlases drawn inside a character's symbol (lip-sync, tails): frame, pose and scale about the centre, style, visibility; hide_placeholder hides what the symbol draws itself (`char_attach_atlas(t, id, symbol, path[, hide_placeholder]) / char_attach_frame(t, id, frame) / char_attach_pose(t, id, x, y, angle[, scale | sx, sy]) / char_attach_style(t, id, flip_x, alpha) / char_attach_vis(t, id, b)`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5 any
---@param arg6? any
---@param arg7? any
---@return any
function char_attach_pose(arg1, arg2, arg3, arg4, arg5, arg6, arg7) end

--- Animate atlases drawn inside a character's symbol (lip-sync, tails): frame, pose and scale about the centre, style, visibility; hide_placeholder hides what the symbol draws itself (`char_attach_atlas(t, id, symbol, path[, hide_placeholder]) / char_attach_frame(t, id, frame) / char_attach_pose(t, id, x, y, angle[, scale | sx, sy]) / char_attach_style(t, id, flip_x, alpha) / char_attach_vis(t, id, b)`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@return any
function char_attach_style(arg1, arg2, arg3, arg4) end

--- Animate atlases drawn inside a character's symbol (lip-sync, tails): frame, pose and scale about the centre, style, visibility; hide_placeholder hides what the symbol draws itself (`char_attach_atlas(t, id, symbol, path[, hide_placeholder]) / char_attach_frame(t, id, frame) / char_attach_pose(t, id, x, y, angle[, scale | sx, sy]) / char_attach_style(t, id, flip_x, alpha) / char_attach_vis(t, id, b)`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@return any
function char_attach_vis(arg1, arg2, arg3) end

---@param arg1 any
---@return any
function char_exists(arg1) end

--- Character animations, transform and runtime swap (`play_anim(t, name[, force]) / play_anim_frame(t, name, frame[, force]) / dance(t[, force]) / char_pos(t) / char_flip(t, x, y) / swap_char(role, id)`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@return any
function char_flip(arg1, arg2, arg3) end

---@param arg1 any
---@return any
function char_focus(arg1) end

---@param arg1 any
---@return any
function char_frame(arg1) end

---@param arg1 any
---@return any
function char_id(arg1) end

--- Character animations, transform and runtime swap (`play_anim(t, name[, force]) / play_anim_frame(t, name, frame[, force]) / dance(t[, force]) / char_pos(t) / char_flip(t, x, y) / swap_char(role, id)`)
---@param arg1 any
---@return any
function char_pos(arg1) end

---@param arg1 any
---@param arg2 any
---@param arg3 any
---@return any
function char_scale(arg1, arg2, arg3) end

---@param arg1 any
---@param arg2 any
---@return any
function char_sing_type(arg1, arg2) end

---@param arg1 any
---@return any
function char_size(arg1) end

---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5 any
---@param arg6? any
---@param arg7? any
---@return any
function char_spawn(arg1, arg2, arg3, arg4, arg5, arg6, arg7) end

---@param arg1 any
---@param arg2 any
---@return any
function char_suffix(arg1, arg2) end

---@param arg1 any
---@param arg2 any
---@return any
function char_tint(arg1, arg2) end

---@param arg1 any
---@return any
function char_top_left(arg1) end

---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5 any
---@param arg6? any
---@return any
function char_trail(arg1, arg2, arg3, arg4, arg5, arg6) end

---@param arg1 any
---@param arg2 any
---@param arg3? any
---@param arg4? any
---@param arg5? any
---@param arg6? any
---@param arg7? any
---@return any
function char_underlay(arg1, arg2, arg3, arg4, arg5, arg6, arg7) end

---@param arg1 any
---@param arg2 any
---@return any
function char_visible(arg1, arg2) end

---@param arg1 any
---@return any
function char_z(arg1) end

--- Interpolation, beat math and RNG (`lerp(a, b, t) / clamp(v, lo, hi) / remap(...) / sin_beat(m, a) / cos_beat(m, a) / rand()`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@return any
function clamp(arg1, arg2, arg3) end

--- Fullscreen WGSL/WESL or OpenFL GLSL (.frag) post-process shaders on game, hud, overlay, or named sub-cameras (`set_cam_shader(cam, path) / set_cam_shader_val(cam, key, v) / set_cam_shader_vec(cam, key, x, y[, z, w]) / clear_cam_shader([cam])`)
---@param arg1? any
---@return any
function clear_cam_shader(arg1) end

---@param arg1 any
---@return any
function clear_char_trail(arg1) end

---@param arg1 any
---@return any
function clear_char_underlay(arg1) end

--- Override or restore Discord Rich Presence from menu or gameplay scripts (`set_discord_presence(details[, state, large_image, large_text, small_image, small_text]) / clear_discord_presence()`)
---@return any
function clear_discord_presence() end

--- StepMania-style modifiers (drunk, tipsy, reverse, rotate_x, stealth, ...) on a beat timeline; target = "both", "player", "opponent" or lane 0-7 (lane targets add to the side value) (`set_mod(name, v[, target]) / ease_mod(name, v, beats, ease[, target]) / set_mod_at(beat, name, v[, target]) / ease_mod_at(beat, name, v, beats, ease[, target]) / get_mod(name[, target]) / clear_mods([target])`)
---@param arg1? any
---@return any
function clear_mods(arg1) end

--- Crop a sprite prop to a pixel sub-rectangle without stretching (Bevy Sprite::rect); clear_prop_clip restores the full image (`set_prop_clip(id, x, y, w, h) / clear_prop_clip(id)`)
---@param arg1 any
---@return any
function clear_prop_clip(arg1) end

---@return any
function clear_score_text() end

--- osu!mania / Quaver / V-Slice variable scroll velocity timeline & teleports (`scroll_vel([side]) / set_scroll_vel(v[, side]) / add_scroll_vel(ms, v[, opts]) / tween_scroll_vel(v, s[, ease, side]) / set_scroll_velocities(list[, side]) / scroll_teleport(d[, ms, side]) / scroll_pos([ms, side]) / clear_scroll_vel([side])`)
---@param arg1? any
---@return any
function clear_scroll_vel(arg1) end

--- Custom WGSL/WESL or OpenFL GLSL (.frag) shaders, blend modes and presets; GLSL uniforms are set by name with set_shader_val/set_shader_vec; copy_shader gives a target the built-in shader another has now (`set_shader(t, path) / set_shader_val(t, k, v) / set_shader_vec(...) / set_shader_tex(t, path) / set_blend(t, m) / clear_shader(t) / copy_shader(from, to)`)
---@param arg1 any
---@return any
function clear_shader(arg1) end

--- Ordered grade and clear-type rules (first match wins; `none` before the first judged note); grades replace the score-line rank (`set_grades([#{name, accuracy, clear}, ...][, none]) / set_clear_types([#{name, only, max_breaks}, ...][, none]) / grade() / clear_type()`)
---@return any
function clear_type() end

--- Rating counters and accuracy (`combo() / sicks() / goods() / bads() / shits() / misses() / acc() / rank()`)
---@return any
function combo() end

--- Custom WGSL/WESL or OpenFL GLSL (.frag) shaders, blend modes and presets; GLSL uniforms are set by name with set_shader_val/set_shader_vec; copy_shader gives a target the built-in shader another has now (`set_shader(t, path) / set_shader_val(t, k, v) / set_shader_vec(...) / set_shader_tex(t, path) / set_blend(t, m) / clear_shader(t) / copy_shader(from, to)`)
---@param arg1 any
---@param arg2 any
---@return any
function copy_shader(arg1, arg2) end

--- Interpolation, beat math and RNG (`lerp(a, b, t) / clamp(v, lo, hi) / remap(...) / sin_beat(m, a) / cos_beat(m, a) / rand()`)
---@param arg1 any
---@param arg2 any
---@return any
function cos_beat(arg1, arg2) end

--- Song transport, countdown, playlist transitions (load_song also starts a song from the menus, with an alternate instrumental) and leaving for a menu (main, story, freeplay) (`end_song() / restart_song() / pause_song() / resume_song() / seek(ms) / countdown(act) / load_song(id[, difficulty[, variation[, instrumental]]]) / exit_song([menu])`)
---@param arg1 any
---@return any
function countdown(arg1) end

--- Dynamic secondary / picture-in-picture cameras with logical 1280x720 viewports (`create_cam(id, x, y, w, h[, zoom, layer, order]) / set_cam_viewport(id, x, y, w, h) / set_cam_pos_id(id, x, y) / set_cam_zoom_id(id, zoom) / set_cam_angle_id(id, deg) / destroy_cam(id)`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5 any
---@param arg6? any
---@param arg7? any
---@param arg8? any
---@return any
function create_cam(arg1, arg2, arg3, arg4, arg5, arg6, arg7, arg8) end

--- Keyboard, control, window and capture API; key_down/key_hit/key_up also take an array of key names (true if any matches), such as a mod_pref_key binding (`key_down(k) / key_hit(k) / ctrl_down(c) / ctrl_hit(c) / screen_size() / screenshot([name])`)
---@param arg1 any
---@return any
function ctrl_down(arg1) end

--- Keyboard, control, window and capture API; key_down/key_hit/key_up also take an array of key names (true if any matches), such as a mod_pref_key binding (`key_down(k) / key_hit(k) / ctrl_down(c) / ctrl_hit(c) / screen_size() / screenshot([name])`)
---@param arg1 any
---@return any
function ctrl_hit(arg1) end

---@param arg1 any
---@return any
function ctrl_up(arg1) end

--- Queue a cutscene timeline from gameplay/cutscenes/<id>.json or a map of the same shape; hooks on_cutscene_start/on_cutscene_step/on_cutscene_end/on_cutscene_skip (`start_cutscene(id | map) / skip_cutscene() / cutscene_id()`)
---@return any
function cutscene_id() end

--- Story playlist queue inspection and mutation; cutscenes_enabled() is false with --skip-cutscenes (`story_mode() / set_story_mode(b) / playlist() / set_playlist(arr) / campaign_score() / cutscenes_enabled()`)
---@return any
function cutscenes_enabled() end

---@param arg1 any
---@return any
function dad_anim(arg1) end

--- Character animations, transform and runtime swap (`play_anim(t, name[, force]) / play_anim_frame(t, name, frame[, force]) / dance(t[, force]) / char_pos(t) / char_flip(t, x, y) / swap_char(role, id)`)
---@param arg1 any
---@param arg2? any
---@return any
function dance(arg1, arg2) end

--- Local date and time: {year, month (1-12), day, hour, minute, second, weekday (0 = Sunday)} (`date()`)
---@return any
function date() end

---@return any
function deaths() end

--- HUD camera zoom it settles to, angle, screen offset (tween props hud_x / hud_y / default_hud_zoom), flash and fades (`hud_zoom() / default_hud_zoom() / set_default_hud_zoom(z) / hud_angle() / set_hud_angle(deg) / hud_pos() / set_hud_pos(x, y) / fade(hex, s, in, hud) / flash(hex, s)`)
---@return any
function default_hud_zoom() end

---@param arg1 any
---@return any
function despawn(arg1) end

--- Dynamic secondary / picture-in-picture cameras with logical 1280x720 viewports (`create_cam(id, x, y, w, h[, zoom, layer, order]) / set_cam_viewport(id, x, y, w, h) / set_cam_pos_id(id, x, y) / set_cam_zoom_id(id, zoom) / set_cam_angle_id(id, deg) / destroy_cam(id)`)
---@param arg1 any
---@return any
function destroy_cam(arg1) end

---@return any
function dialogue_box() end

---@param arg1 any
---@return any
function dialogue_box_anim(arg1) end

---@param arg1 any
---@return any
function dialogue_music(arg1) end

---@return any
function dialogue_speaker() end

--- Song metadata and length in ms; instrumental() is the alternate instrumental playing ("" for the chart's own) (`song() / song_len() / diff() / stage() / instrumental()`)
---@return any
function diff() end

--- Mod-sandboxed VFS and JSON utilities (`file_exists(p) / dir_exists(p) / ls(p) / read_file(p) / read_merged(p) / from_json(s) / to_json(v)`)
---@param arg1 any
---@return any
function dir_exists(arg1) end

---@return any
function downscroll() end

---@return any
function dt() end

--- StepMania-style modifiers (drunk, tipsy, reverse, rotate_x, stealth, ...) on a beat timeline; target = "both", "player", "opponent" or lane 0-7 (lane targets add to the side value) (`set_mod(name, v[, target]) / ease_mod(name, v, beats, ease[, target]) / set_mod_at(beat, name, v[, target]) / ease_mod_at(beat, name, v, beats, ease[, target]) / get_mod(name[, target]) / clear_mods([target])`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5? any
---@return any
function ease_mod(arg1, arg2, arg3, arg4, arg5) end

--- StepMania-style modifiers (drunk, tipsy, reverse, rotate_x, stealth, ...) on a beat timeline; target = "both", "player", "opponent" or lane 0-7 (lane targets add to the side value) (`set_mod(name, v[, target]) / ease_mod(name, v, beats, ease[, target]) / set_mod_at(beat, name, v[, target]) / ease_mod_at(beat, name, v, beats, ease[, target]) / get_mod(name[, target]) / clear_mods([target])`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5 any
---@param arg6? any
---@return any
function ease_mod_at(arg1, arg2, arg3, arg4, arg5, arg6) end

--- Dispatch HookKind::Custom(name) across scripts (`emit(name) / emit(name, val)`)
---@param arg1 any
---@param arg2? any
---@return any
function emit(arg1, arg2) end

--- Song transport, countdown, playlist transitions (load_song also starts a song from the menus, with an alternate instrumental) and leaving for a menu (main, story, freeplay) (`end_song() / restart_song() / pause_song() / resume_song() / seek(ms) / countdown(act) / load_song(id[, difficulty[, variation[, instrumental]]]) / exit_song([menu])`)
---@return any
function end_song() end

--- Log runtime message (`log(msg) / warn(msg) / err(msg)`)
---@param arg1 any
---@return any
function err(arg1) end

--- Property tweens and scheduled callbacks (`tween(target, prop, to, s, ease[, done_fn]) / after(s, fn[, arg]) / every(s, fn, n[, arg])`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4? any
---@return any
function every(arg1, arg2, arg3, arg4) end

--- Song transport, countdown, playlist transitions (load_song also starts a song from the menus, with an alternate instrumental) and leaving for a menu (main, story, freeplay) (`end_song() / restart_song() / pause_song() / resume_song() / seek(ms) / countdown(act) / load_song(id[, difficulty[, variation[, instrumental]]]) / exit_song([menu])`)
---@param arg1? any
---@return any
function exit_song(arg1) end

--- HUD camera zoom it settles to, angle, screen offset (tween props hud_x / hud_y / default_hud_zoom), flash and fades (`hud_zoom() / default_hud_zoom() / set_default_hud_zoom(z) / hud_angle() / set_hud_angle(deg) / hud_pos() / set_hud_pos(x, y) / fade(hex, s, in, hud) / flash(hex, s)`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4? any
---@return any
function fade(arg1, arg2, arg3, arg4) end

--- Mod-sandboxed VFS and JSON utilities (`file_exists(p) / dir_exists(p) / ls(p) / read_file(p) / read_merged(p) / from_json(s) / to_json(v)`)
---@param arg1 any
---@return any
function file_exists(arg1) end

--- HUD camera zoom it settles to, angle, screen offset (tween props hud_x / hud_y / default_hud_zoom), flash and fades (`hud_zoom() / default_hud_zoom() / set_default_hud_zoom(z) / hud_angle() / set_hud_angle(deg) / hud_pos() / set_hud_pos(x, y) / fade(hex, s, in, hud) / flash(hex, s)`)
---@param arg1 any
---@param arg2 any
---@return any
function flash(arg1, arg2) end

---@param arg1 any
---@return any
function focus(arg1) end

---@param arg1 any
---@param arg2 any
---@return any
function focus_at(arg1, arg2) end

--- Mod-sandboxed VFS and JSON utilities (`file_exists(p) / dir_exists(p) / ls(p) / read_file(p) / read_merged(p) / from_json(s) / to_json(v)`)
---@param arg1 any
---@return any
function from_json(arg1) end

--- Native effects on buses (master, music, sfx, ui, named), song stems (stem:inst/player/opponent/spectator/shared) and script sounds (snd:<tag>); kinds: lowpass, highpass, bandpass, notch, peak, lowshelf, highshelf, delay, reverb, drive, bitcrush, gain, limiter, script:<id> for effects/<id>.rhai|.lua (fn process(buf, p) per block on its own thread, ~48 ms delay hidden on stems), or wasm:<id> for effects/<id>.wasm (WebAssembly on the audio thread, no delay, instruction budget, params in effects/<id>.json); pan -1..1; tweens in beats on the song clock (`fx_add(target, name, kind) / fx_set(name, param, v) / fx_tween(name, param, v, beats[, ease]) / fx_bypass(name, on) / fx_remove(name) / fx_clear(target) / audio_pan(target, pan) / bus_create(name) / bus_volume(name, v) / snd_bus(tag, bus)`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@return any
function fx_add(arg1, arg2, arg3) end

--- Native effects on buses (master, music, sfx, ui, named), song stems (stem:inst/player/opponent/spectator/shared) and script sounds (snd:<tag>); kinds: lowpass, highpass, bandpass, notch, peak, lowshelf, highshelf, delay, reverb, drive, bitcrush, gain, limiter, script:<id> for effects/<id>.rhai|.lua (fn process(buf, p) per block on its own thread, ~48 ms delay hidden on stems), or wasm:<id> for effects/<id>.wasm (WebAssembly on the audio thread, no delay, instruction budget, params in effects/<id>.json); pan -1..1; tweens in beats on the song clock (`fx_add(target, name, kind) / fx_set(name, param, v) / fx_tween(name, param, v, beats[, ease]) / fx_bypass(name, on) / fx_remove(name) / fx_clear(target) / audio_pan(target, pan) / bus_create(name) / bus_volume(name, v) / snd_bus(tag, bus)`)
---@param arg1 any
---@param arg2 any
---@return any
function fx_bypass(arg1, arg2) end

--- Native effects on buses (master, music, sfx, ui, named), song stems (stem:inst/player/opponent/spectator/shared) and script sounds (snd:<tag>); kinds: lowpass, highpass, bandpass, notch, peak, lowshelf, highshelf, delay, reverb, drive, bitcrush, gain, limiter, script:<id> for effects/<id>.rhai|.lua (fn process(buf, p) per block on its own thread, ~48 ms delay hidden on stems), or wasm:<id> for effects/<id>.wasm (WebAssembly on the audio thread, no delay, instruction budget, params in effects/<id>.json); pan -1..1; tweens in beats on the song clock (`fx_add(target, name, kind) / fx_set(name, param, v) / fx_tween(name, param, v, beats[, ease]) / fx_bypass(name, on) / fx_remove(name) / fx_clear(target) / audio_pan(target, pan) / bus_create(name) / bus_volume(name, v) / snd_bus(tag, bus)`)
---@param arg1 any
---@return any
function fx_clear(arg1) end

--- Native effects on buses (master, music, sfx, ui, named), song stems (stem:inst/player/opponent/spectator/shared) and script sounds (snd:<tag>); kinds: lowpass, highpass, bandpass, notch, peak, lowshelf, highshelf, delay, reverb, drive, bitcrush, gain, limiter, script:<id> for effects/<id>.rhai|.lua (fn process(buf, p) per block on its own thread, ~48 ms delay hidden on stems), or wasm:<id> for effects/<id>.wasm (WebAssembly on the audio thread, no delay, instruction budget, params in effects/<id>.json); pan -1..1; tweens in beats on the song clock (`fx_add(target, name, kind) / fx_set(name, param, v) / fx_tween(name, param, v, beats[, ease]) / fx_bypass(name, on) / fx_remove(name) / fx_clear(target) / audio_pan(target, pan) / bus_create(name) / bus_volume(name, v) / snd_bus(tag, bus)`)
---@param arg1 any
---@return any
function fx_remove(arg1) end

--- Native effects on buses (master, music, sfx, ui, named), song stems (stem:inst/player/opponent/spectator/shared) and script sounds (snd:<tag>); kinds: lowpass, highpass, bandpass, notch, peak, lowshelf, highshelf, delay, reverb, drive, bitcrush, gain, limiter, script:<id> for effects/<id>.rhai|.lua (fn process(buf, p) per block on its own thread, ~48 ms delay hidden on stems), or wasm:<id> for effects/<id>.wasm (WebAssembly on the audio thread, no delay, instruction budget, params in effects/<id>.json); pan -1..1; tweens in beats on the song clock (`fx_add(target, name, kind) / fx_set(name, param, v) / fx_tween(name, param, v, beats[, ease]) / fx_bypass(name, on) / fx_remove(name) / fx_clear(target) / audio_pan(target, pan) / bus_create(name) / bus_volume(name, v) / snd_bus(tag, bus)`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@return any
function fx_set(arg1, arg2, arg3) end

--- Native effects on buses (master, music, sfx, ui, named), song stems (stem:inst/player/opponent/spectator/shared) and script sounds (snd:<tag>); kinds: lowpass, highpass, bandpass, notch, peak, lowshelf, highshelf, delay, reverb, drive, bitcrush, gain, limiter, script:<id> for effects/<id>.rhai|.lua (fn process(buf, p) per block on its own thread, ~48 ms delay hidden on stems), or wasm:<id> for effects/<id>.wasm (WebAssembly on the audio thread, no delay, instruction budget, params in effects/<id>.json); pan -1..1; tweens in beats on the song clock (`fx_add(target, name, kind) / fx_set(name, param, v) / fx_tween(name, param, v, beats[, ease]) / fx_bypass(name, on) / fx_remove(name) / fx_clear(target) / audio_pan(target, pan) / bus_create(name) / bus_volume(name, v) / snd_bus(tag, bus)`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5? any
---@return any
function fx_tween(arg1, arg2, arg3, arg4, arg5) end

---@param arg1 any
---@param arg2 any
---@return any
function game_flash(arg1, arg2) end

---@param arg1 any
---@return any
function get_char_alpha(arg1) end

---@param arg1 any
---@return any
function get_char_flip(arg1) end

---@param arg1 any
---@return any
function get_char_scale(arg1) end

---@return any
function get_inst_vol() end

---@param arg1 any
---@return any
function get_lane_alpha(arg1) end

---@param arg1 any
---@return any
function get_lane_angle(arg1) end

---@param arg1 any
---@return any
function get_lane_pos(arg1) end

---@param arg1 any
---@return any
function get_lane_scale(arg1) end

--- StepMania-style modifiers (drunk, tipsy, reverse, rotate_x, stealth, ...) on a beat timeline; target = "both", "player", "opponent" or lane 0-7 (lane targets add to the side value) (`set_mod(name, v[, target]) / ease_mod(name, v, beats, ease[, target]) / set_mod_at(beat, name, v[, target]) / ease_mod_at(beat, name, v, beats, ease[, target]) / get_mod(name[, target]) / clear_mods([target])`)
---@param arg1 any
---@param arg2? any
---@return any
function get_mod(arg1, arg2) end

---@return any
function get_o_vocal_vol() end

---@return any
function get_p_vocal_vol() end

---@param arg1 any
---@param arg2 any
---@return any
function get_prop(arg1, arg2) end

---@param arg1 any
---@return any
function get_prop_alpha(arg1) end

---@param arg1 any
---@return any
function get_prop_angle(arg1) end

---@param arg1 any
---@return any
function get_prop_flip(arg1) end

---@param arg1 any
---@return any
function get_prop_pos(arg1) end

---@param arg1 any
---@return any
function get_prop_scale(arg1) end

---@param arg1 any
---@return any
function get_prop_scroll(arg1) end

---@param arg1 any
---@return any
function get_prop_z(arg1) end

---@param arg1 any
---@return any
function get_text(arg1) end

---@return any
function get_vocals_vol() end

---@param arg1 any
---@return any
function gf_anim(arg1) end

---@return any
function ghost_tap() end

---@param arg1 any
---@return any
function global_del(arg1) end

---@return any
function global_flush() end

---@param arg1 any
---@return any
function global_get(arg1) end

---@param arg1 any
---@return any
function global_has(arg1) end

--- Persistent mod-scoped key-value store (`save_get(k) / save_set(k, v) / save_del(k) / save_keys() / save_flush() / global_set(k, v)`)
---@param arg1 any
---@param arg2 any
---@return any
function global_set(arg1, arg2) end

--- Rating counters and accuracy (`combo() / sicks() / goods() / bads() / shits() / misses() / acc() / rank()`)
---@return any
function goods() end

--- Ordered grade and clear-type rules (first match wins; `none` before the first judged note); grades replace the score-line rank (`set_grades([#{name, accuracy, clear}, ...][, none]) / set_clear_types([#{name, only, max_breaks}, ...][, none]) / grade() / clear_type()`)
---@return any
function grade() end

---@return any
function hit_count() end

--- Receptor beat bop (amount 0.05 = +5%; 0 turns it off; ease = curve name, default quadOut) and hold notes drawn under the receptors (`strum_bop(side, amount[, every_beats, duration_beats, ease]) / holds_behind(side, behind)`)
---@param arg1 any
---@param arg2 any
---@return any
function holds_behind(arg1, arg2) end

--- Health control (`hp() / set_hp(v) / add_hp(d)`)
---@return any
function hp() end

--- HUD camera zoom it settles to, angle, screen offset (tween props hud_x / hud_y / default_hud_zoom), flash and fades (`hud_zoom() / default_hud_zoom() / set_default_hud_zoom(z) / hud_angle() / set_hud_angle(deg) / hud_pos() / set_hud_pos(x, y) / fade(hex, s, in, hud) / flash(hex, s)`)
---@return any
function hud_angle() end

--- Show, hide or fade one HUD element: healthBar, healthBarBG, scoreText, iconP1, iconP2, comboPopUps (no alpha) (`hud_element_visible(name) / hud_element_visible(name, b) / hud_element_alpha(name) / set_hud_element_alpha(name, alpha[, s, ease])`)
---@param arg1 any
---@return any
function hud_element_alpha(arg1) end

--- Show, hide or fade one HUD element: healthBar, healthBarBG, scoreText, iconP1, iconP2, comboPopUps (no alpha) (`hud_element_visible(name) / hud_element_visible(name, b) / hud_element_alpha(name) / set_hud_element_alpha(name, alpha[, s, ease])`)
---@param arg1 any
---@param arg2? any
---@return any
function hud_element_visible(arg1, arg2) end

---@param arg1 any
---@param arg2 any
---@param arg3? any
---@return any
function hud_fade(arg1, arg2, arg3) end

--- HUD camera zoom it settles to, angle, screen offset (tween props hud_x / hud_y / default_hud_zoom), flash and fades (`hud_zoom() / default_hud_zoom() / set_default_hud_zoom(z) / hud_angle() / set_hud_angle(deg) / hud_pos() / set_hud_pos(x, y) / fade(hex, s, in, hud) / flash(hex, s)`)
---@return any
function hud_pos() end

---@param arg1 any
---@param arg2 any
---@return any
function hud_shake(arg1, arg2) end

---@param arg1 any
---@param arg2 any
---@param arg3? any
---@return any
function hud_turn(arg1, arg2, arg3) end

---@param arg1 any
---@param arg2? any
---@return any
function hud_visible(arg1, arg2) end

--- HUD camera zoom it settles to, angle, screen offset (tween props hud_x / hud_y / default_hud_zoom), flash and fades (`hud_zoom() / default_hud_zoom() / set_default_hud_zoom(z) / hud_angle() / set_hud_angle(deg) / hud_pos() / set_hud_pos(x, y) / fade(hex, s, in, hud) / flash(hex, s)`)
---@return any
function hud_zoom() end

--- Health bar colors and icon state (`bar_colors(opp, ply) / set_icon(side, id) / icon_scale(side, s) / icon_bop(side, on)`)
---@param arg1 any
---@param arg2 any
---@param arg3? any
---@param arg4? any
---@return any
function icon_bop(arg1, arg2, arg3, arg4) end

---@param arg1 any
---@param arg2 any
---@return any
function icon_flip(arg1, arg2) end

--- Health bar colors and icon state (`bar_colors(opp, ply) / set_icon(side, id) / icon_scale(side, s) / icon_bop(side, on)`)
---@param arg1 any
---@param arg2 any
---@return any
function icon_scale(arg1, arg2) end

---@param arg1 any
---@param arg2 any
---@return any
function icon_visible(arg1, arg2) end

---@return any
function in_cutscene() end

---@return any
function in_dialogue() end

---@return any
function in_video() end

---@param arg1 any
---@return any
function inst_vol(arg1) end

--- Song metadata and length in ms; instrumental() is the alternate instrumental playing ("" for the chart's own) (`song() / song_len() / diff() / stage() / instrumental()`)
---@return any
function instrumental() end

---@param arg1 any
---@return any
function is_char_vis(arg1) end

---@param arg1 any
---@return any
function is_prop_vis(arg1) end

--- Any number of hit windows (ms, tightest wins; the widest is the hit window, any width), each counted as a V-Slice base tier, also with osu!lazer scoring; skin ui.judgments.<name> gives its popup (`set_judgements([#{name, window, base, health, score, combo_break, splash}, ...]) / reset_judgements() / judgement_count(name)`)
---@param arg1 any
---@return any
function judgement_count(arg1) end

--- Keyboard, control, window and capture API; key_down/key_hit/key_up also take an array of key names (true if any matches), such as a mod_pref_key binding (`key_down(k) / key_hit(k) / ctrl_down(c) / ctrl_hit(c) / screen_size() / screenshot([name])`)
---@param arg1 any
---@return any
function key_down(arg1) end

--- Keyboard, control, window and capture API; key_down/key_hit/key_up also take an array of key names (true if any matches), such as a mod_pref_key binding (`key_down(k) / key_hit(k) / ctrl_down(c) / ctrl_hit(c) / screen_size() / screenshot([name])`)
---@param arg1 any
---@return any
function key_hit(arg1) end

---@param arg1 any
---@return any
function key_up(arg1) end

--- Active note inspection and mutation (set_note fields: time, dir, len, kind, scoreable, alpha); params are the note's V-Slice parameters by name (`notes() / add_note(t, dir, len, kind[, params]) / kill_note(id) / set_note(id, map)`)
---@param arg1 any
---@return any
function kill_note(arg1) end

---@param arg1 any
---@param arg2 any
---@return any
function lane_alpha(arg1, arg2) end

---@param arg1 any
---@param arg2 any
---@return any
function lane_angle(arg1, arg2) end

--- Strumline receptor animations, modchart and vwoosh (`lane_pos(l, x, y) / lane_home(l) / strum_anim(l, state) / splash(l) / strum_style(side, sc, sp) / vwoosh(side, in)`)
---@param arg1 any
---@return any
function lane_home(arg1) end

--- Strumline receptor animations, modchart and vwoosh (`lane_pos(l, x, y) / lane_home(l) / strum_anim(l, state) / splash(l) / strum_style(side, sc, sp) / vwoosh(side, in)`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@return any
function lane_pos(arg1, arg2, arg3) end

---@param arg1 any
---@param arg2 any
---@param arg3 any
---@return any
function lane_scale(arg1, arg2, arg3) end

---@param arg1 any
---@param arg2 any
---@return any
function lane_x(arg1, arg2) end

---@param arg1 any
---@param arg2 any
---@return any
function lane_y(arg1, arg2) end

--- Interpolation, beat math and RNG (`lerp(a, b, t) / clamp(v, lo, hi) / remap(...) / sin_beat(m, a) / cos_beat(m, a) / rand()`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@return any
function lerp(arg1, arg2, arg3) end

--- V-Slice Save.hasBeatenSong / hasBeatenLevel: whether the save has a positive score on any of the difficulties (easy, normal and hard when nil or left out), in menus and songs (`song_beaten(song[, difficulties[, variation]]) / level_beaten(level[, difficulties[, variation]])`)
---@param arg1 any
---@param arg2? any
---@param arg3? any
---@return any
function level_beaten(arg1, arg2, arg3) end

--- Song transport, countdown, playlist transitions (load_song also starts a song from the menus, with an alternate instrumental) and leaving for a menu (main, story, freeplay) (`end_song() / restart_song() / pause_song() / resume_song() / seek(ms) / countdown(act) / load_song(id[, difficulty[, variation[, instrumental]]]) / exit_song([menu])`)
---@param arg1 any
---@param arg2? any
---@param arg3? any
---@param arg4? any
---@return any
function load_song(arg1, arg2, arg3, arg4) end

--- Gameplay and pause mode flags (`set_practice(b) / set_ghost_tap(b) / set_cutscene(b) / set_can_pause(b) / lock_keys(b)`)
---@param arg1 any
---@return any
function lock_keys(arg1) end

--- Log runtime message (`log(msg) / warn(msg) / err(msg)`)
---@param arg1 any
---@return any
function log(arg1) end

--- Mod-sandboxed VFS and JSON utilities (`file_exists(p) / dir_exists(p) / ls(p) / read_file(p) / read_merged(p) / from_json(s) / to_json(v)`)
---@param arg1 any
---@return any
function ls(arg1) end

---@return any
function max_combo() end

---@return any
function measure() end

--- Open screen (play, title, main_menu, story_menu, freeplay, options, credits) and Story Mode selection (`menu_state() / story_level() / story_diff()`)
---@return any
function menu_state() end

---@param arg1? any
---@return any
function middlescroll(arg1) end

--- Rating counters and accuracy (`combo() / sicks() / goods() / bads() / shits() / misses() / acc() / rank()`)
---@return any
function misses() end

---@param arg1 any
---@return any
function mod_cfg(arg1) end

---@param arg1 any
---@return any
function mod_exists(arg1) end

---@return any
function mod_id() end

--- V-Slice user preferences, session overrides, and mod custom settings; mod_pref_key declares a key binding (a key name or [primary, alternate]) the player rebinds under Options > Controls, read back as a two-name array for key_hit (`pref(k) / pref_saved(k) / pref_override(k, v) / pref_set(k, v[, save]) / pref_clear_override(k) / mod_pref_register(k, def) / mod_pref_key(k, label, desc, default) / mod_pref(k) / mod_pref_set(k, v[, save])`)
---@param arg1 any
---@param arg2? any
---@return any
function mod_pref(arg1, arg2) end

---@param arg1? any
---@return any
function mod_pref_all(arg1) end

---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@return any
function mod_pref_checkbox(arg1, arg2, arg3, arg4) end

---@param arg1 any
---@param arg2? any
---@return any
function mod_pref_clear_override(arg1, arg2) end

---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5 any
---@return any
function mod_pref_enum(arg1, arg2, arg3, arg4, arg5) end

---@param arg1 any
---@param arg2? any
---@return any
function mod_pref_is_overridden(arg1, arg2) end

--- V-Slice user preferences, session overrides, and mod custom settings; mod_pref_key declares a key binding (a key name or [primary, alternate]) the player rebinds under Options > Controls, read back as a two-name array for key_hit (`pref(k) / pref_saved(k) / pref_override(k, v) / pref_set(k, v[, save]) / pref_clear_override(k) / mod_pref_register(k, def) / mod_pref_key(k, label, desc, default) / mod_pref(k) / mod_pref_set(k, v[, save])`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@return any
function mod_pref_key(arg1, arg2, arg3, arg4) end

---@param arg1? any
---@return any
function mod_pref_keys(arg1) end

---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5 any
---@param arg6 any
---@param arg7 any
---@return any
function mod_pref_number(arg1, arg2, arg3, arg4, arg5, arg6, arg7) end

---@param arg1 any
---@param arg2 any
---@param arg3? any
---@return any
function mod_pref_override(arg1, arg2, arg3) end

---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@return any
function mod_pref_percentage(arg1, arg2, arg3, arg4) end

--- V-Slice user preferences, session overrides, and mod custom settings; mod_pref_key declares a key binding (a key name or [primary, alternate]) the player rebinds under Options > Controls, read back as a two-name array for key_hit (`pref(k) / pref_saved(k) / pref_override(k, v) / pref_set(k, v[, save]) / pref_clear_override(k) / mod_pref_register(k, def) / mod_pref_key(k, label, desc, default) / mod_pref(k) / mod_pref_set(k, v[, save])`)
---@param arg1 any
---@param arg2 any
---@param arg3? any
---@return any
function mod_pref_register(arg1, arg2, arg3) end

---@param arg1 any
---@param arg2? any
---@return any
function mod_pref_saved(arg1, arg2) end

--- V-Slice user preferences, session overrides, and mod custom settings; mod_pref_key declares a key binding (a key name or [primary, alternate]) the player rebinds under Options > Controls, read back as a two-name array for key_hit (`pref(k) / pref_saved(k) / pref_override(k, v) / pref_set(k, v[, save]) / pref_clear_override(k) / mod_pref_register(k, def) / mod_pref_key(k, label, desc, default) / mod_pref(k) / mod_pref_set(k, v[, save])`)
---@param arg1 any
---@param arg2 any
---@param arg3? any
---@param arg4? any
---@return any
function mod_pref_set(arg1, arg2, arg3, arg4) end

---@return any
function mods() end

---@return any
function note_count() end

--- Active note inspection and mutation (set_note fields: time, dir, len, kind, scoreable, alpha); params are the note's V-Slice parameters by name (`notes() / add_note(t, dir, len, kind[, params]) / kill_note(id) / set_note(id, map)`)
---@return any
function notes() end

--- Swap or preload a strumline's noteskin or the popup graphics at runtime (`noteskin(side) / set_noteskin(side, id) / popup_skin() / set_popup_skin(id) / preload_noteskin(id | [ids])`)
---@param arg1? any
---@return any
function noteskin(arg1) end

---@param arg1 any
---@return any
function o_vocal_vol(arg1) end

---@param arg1 any
---@param arg2 any
---@param arg3 any
---@return any
function overlay_fade(arg1, arg2, arg3) end

---@param arg1 any
---@param arg2 any
---@return any
function overlay_flash(arg1, arg2) end

---@param arg1 any
---@return any
function p_vocal_vol(arg1) end

--- Camera zoom, pan, follow target, target offset and reset (`cam_zoom() / set_zoom(z) / zoom(z, s, ease) / pan_cam(x, y, s, ease) / cam_follow() / set_cam_follow(x, y) / cam_target_offset() / set_cam_target_offset(x, y) / reset_cam()`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@return any
function pan_cam(arg1, arg2, arg3, arg4) end

--- Dance animation suffix without touching sing animations (V-Slice idleSuffix), danceLeft/danceRight alternation (shouldAlternate; nil picks it from the animations), and holding a character's or prop's animation on its frame until resumed or another plays (`set_idle_suffix(t, suffix) / set_dance_alternate(t, alternate | nil) / pause_anim(t) / resume_anim(t)`)
---@param arg1 any
---@return any
function pause_anim(arg1) end

--- Tagged audio channel playback and control (`play_snd(tag, path[, vol, loop, pitch, start_ms]) / stop_snd(tag) / pause_snd(tag) / snd_vol(tag, v)`)
---@param arg1 any
---@return any
function pause_snd(arg1) end

--- Song transport, countdown, playlist transitions (load_song also starts a song from the menus, with an alternate instrumental) and leaving for a menu (main, story, freeplay) (`end_song() / restart_song() / pause_song() / resume_song() / seek(ms) / countdown(act) / load_song(id[, difficulty[, variation[, instrumental]]]) / exit_song([menu])`)
---@return any
function pause_song() end

--- A video file (path, or with .mp4/.mkv) as a 1280x720 prop centred on x, y, paused on its first frame; prop functions work on it; picture only (ffmpeg), held while the game is paused; on_video_end(e.id) when it ends (`spawn_video / spawn_hud_video(id, path, x, y, z) / resume_video(id) / pause_video(id) / seek_video(id, ms)`)
---@param arg1 any
---@return any
function pause_video(arg1) end

---@return any
function paused() end

---@return any
function pi() end

--- Character animations, transform and runtime swap (`play_anim(t, name[, force]) / play_anim_frame(t, name, frame[, force]) / dance(t[, force]) / char_pos(t) / char_flip(t, x, y) / swap_char(role, id)`)
---@param arg1 any
---@param arg2 any
---@param arg3? any
---@return any
function play_anim(arg1, arg2, arg3) end

--- Character animations, transform and runtime swap (`play_anim(t, name[, force]) / play_anim_frame(t, name, frame[, force]) / dance(t[, force]) / char_pos(t) / char_flip(t, x, y) / swap_char(role, id)`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4? any
---@return any
function play_anim_frame(arg1, arg2, arg3, arg4) end

---@param arg1 any
---@param arg2 any
---@param arg3? any
---@param arg4? any
---@return any
function play_sing(arg1, arg2, arg3, arg4) end

--- Tagged audio channel playback and control (`play_snd(tag, path[, vol, loop, pitch, start_ms]) / stop_snd(tag) / pause_snd(tag) / snd_vol(tag, v)`)
---@param arg1 any
---@param arg2 any
---@param arg3? any
---@param arg4? any
---@param arg5? any
---@param arg6? any
---@return any
function play_snd(arg1, arg2, arg3, arg4, arg5, arg6) end

---@param arg1 any
---@param arg2? any
---@return any
function play_video(arg1, arg2) end

--- Story playlist queue inspection and mutation; cutscenes_enabled() is false with --skip-cutscenes (`story_mode() / set_story_mode(b) / playlist() / set_playlist(arr) / campaign_score() / cutscenes_enabled()`)
---@return any
function playlist() end

--- Judgement and combo popup control; popup() also shows any image the popup skin names in ui.judgments (`popup(judge, combo) / popups_vis(b) / popups_off(x, y)`)
---@param arg1 any
---@param arg2? any
---@return any
function popup(arg1, arg2) end

--- Swap or preload a strumline's noteskin or the popup graphics at runtime (`noteskin(side) / set_noteskin(side, id) / popup_skin() / set_popup_skin(id) / preload_noteskin(id | [ids])`)
---@return any
function popup_skin() end

--- Judgement popups: V-Slice falling popups, or one popup at a fixed screen point that pulses and hides (`popup_style("classic" | "pulse" | #{mode, x, y, scale, duration, hide, combo_y, combo_spacing, ease})`)
---@param arg1 any
---@return any
function popup_style(arg1) end

--- Judgement and combo popup control; popup() also shows any image the popup skin names in ui.judgments (`popup(judge, combo) / popups_vis(b) / popups_off(x, y)`)
---@param arg1 any
---@param arg2 any
---@return any
function popups_off(arg1, arg2) end

--- Judgement and combo popup control; popup() also shows any image the popup skin names in ui.judgments (`popup(judge, combo) / popups_vis(b) / popups_off(x, y)`)
---@param arg1 any
---@return any
function popups_vis(arg1) end

---@return any
function practice() end

--- V-Slice user preferences, session overrides, and mod custom settings; mod_pref_key declares a key binding (a key name or [primary, alternate]) the player rebinds under Options > Controls, read back as a two-name array for key_hit (`pref(k) / pref_saved(k) / pref_override(k, v) / pref_set(k, v[, save]) / pref_clear_override(k) / mod_pref_register(k, def) / mod_pref_key(k, label, desc, default) / mod_pref(k) / mod_pref_set(k, v[, save])`)
---@param arg1 any
---@return any
function pref(arg1) end

---@return any
function pref_all() end

--- V-Slice user preferences, session overrides, and mod custom settings; mod_pref_key declares a key binding (a key name or [primary, alternate]) the player rebinds under Options > Controls, read back as a two-name array for key_hit (`pref(k) / pref_saved(k) / pref_override(k, v) / pref_set(k, v[, save]) / pref_clear_override(k) / mod_pref_register(k, def) / mod_pref_key(k, label, desc, default) / mod_pref(k) / mod_pref_set(k, v[, save])`)
---@param arg1 any
---@return any
function pref_clear_override(arg1) end

---@return any
function pref_clear_overrides() end

---@param arg1 any
---@return any
function pref_is_overridden(arg1) end

---@return any
function pref_keys() end

--- V-Slice user preferences, session overrides, and mod custom settings; mod_pref_key declares a key binding (a key name or [primary, alternate]) the player rebinds under Options > Controls, read back as a two-name array for key_hit (`pref(k) / pref_saved(k) / pref_override(k, v) / pref_set(k, v[, save]) / pref_clear_override(k) / mod_pref_register(k, def) / mod_pref_key(k, label, desc, default) / mod_pref(k) / mod_pref_set(k, v[, save])`)
---@param arg1 any
---@param arg2 any
---@return any
function pref_override(arg1, arg2) end

--- V-Slice user preferences, session overrides, and mod custom settings; mod_pref_key declares a key binding (a key name or [primary, alternate]) the player rebinds under Options > Controls, read back as a two-name array for key_hit (`pref(k) / pref_saved(k) / pref_override(k, v) / pref_set(k, v[, save]) / pref_clear_override(k) / mod_pref_register(k, def) / mod_pref_key(k, label, desc, default) / mod_pref(k) / mod_pref_set(k, v[, save])`)
---@param arg1 any
---@return any
function pref_saved(arg1) end

--- V-Slice user preferences, session overrides, and mod custom settings; mod_pref_key declares a key binding (a key name or [primary, alternate]) the player rebinds under Options > Controls, read back as a two-name array for key_hit (`pref(k) / pref_saved(k) / pref_override(k, v) / pref_set(k, v[, save]) / pref_clear_override(k) / mod_pref_register(k, def) / mod_pref_key(k, label, desc, default) / mod_pref(k) / mod_pref_set(k, v[, save])`)
---@param arg1 any
---@param arg2 any
---@param arg3? any
---@return any
function pref_set(arg1, arg2, arg3) end

---@param arg1 any
---@param arg2 any
---@return any
function pref_set_saved(arg1, arg2) end

--- Load characters ahead of time so swap_char/char_spawn do not hitch mid-song (`preload_char(id) / preload_char([ids])`)
---@param arg1 any
---@return any
function preload_char(arg1) end

--- Swap or preload a strumline's noteskin or the popup graphics at runtime (`noteskin(side) / set_noteskin(side, id) / popup_skin() / set_popup_skin(id) / preload_noteskin(id | [ids])`)
---@param arg1 any
---@return any
function preload_noteskin(arg1) end

---@param arg1 any
---@return any
function preload_snd(arg1) end

---@param arg1 any
---@param arg2 any
---@return any
function prop_alpha(arg1, arg2) end

---@param arg1 any
---@param arg2 any
---@return any
function prop_angle(arg1, arg2) end

---@param arg1 any
---@return any
function prop_anim(arg1) end

---@param arg1 any
---@return any
function prop_anim_done(arg1) end

---@param arg1 any
---@return any
function prop_exists(arg1) end

--- Dynamic world/HUD props and velocity; `pixel` forces nearest sampling for spawn_sparrow / spawn_atlas (`spawn_sprite / spawn_sparrow(id, path, x, y, z, anims[, hud, pixel]) / prop_pos / prop_scroll / prop_flip / prop_z / prop_vel`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@return any
function prop_flip(arg1, arg2, arg3) end

--- Bopper idle suffix of a prop (V-Slice idleSuffix): beat dances play idle<suffix> / danceLeft<suffix> / danceRight<suffix> (`prop_idle_suffix(id, suffix)`)
---@param arg1 any
---@param arg2 any
---@return any
function prop_idle_suffix(arg1, arg2) end

---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5 any
---@param arg6 any
---@param arg7 any
---@return any
function prop_matrix(arg1, arg2, arg3, arg4, arg5, arg6, arg7) end

---@param arg1 any
---@return any
function prop_matrix_clear(arg1) end

---@param arg1 any
---@param arg2 any
---@return any
function prop_overlay(arg1, arg2) end

--- Dynamic world/HUD props and velocity; `pixel` forces nearest sampling for spawn_sparrow / spawn_atlas (`spawn_sprite / spawn_sparrow(id, path, x, y, z, anims[, hud, pixel]) / prop_pos / prop_scroll / prop_flip / prop_z / prop_vel`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@return any
function prop_pos(arg1, arg2, arg3) end

---@param arg1 any
---@param arg2 any
---@param arg3 any
---@return any
function prop_repeat(arg1, arg2, arg3) end

---@param arg1 any
---@param arg2 any
---@param arg3 any
---@return any
function prop_scale(arg1, arg2, arg3) end

--- Dynamic world/HUD props and velocity; `pixel` forces nearest sampling for spawn_sparrow / spawn_atlas (`spawn_sprite / spawn_sparrow(id, path, x, y, z, anims[, hud, pixel]) / prop_pos / prop_scroll / prop_flip / prop_z / prop_vel`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@return any
function prop_scroll(arg1, arg2, arg3) end

---@param arg1 any
---@return any
function prop_size(arg1) end

---@param arg1 any
---@param arg2 any
---@return any
function prop_tex(arg1, arg2) end

---@param arg1 any
---@param arg2 any
---@return any
function prop_tint(arg1, arg2) end

--- Dynamic world/HUD props and velocity; `pixel` forces nearest sampling for spawn_sparrow / spawn_atlas (`spawn_sprite / spawn_sparrow(id, path, x, y, z, anims[, hud, pixel]) / prop_pos / prop_scroll / prop_flip / prop_z / prop_vel`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4? any
---@param arg5? any
---@return any
function prop_vel(arg1, arg2, arg3, arg4, arg5) end

---@param arg1 any
---@param arg2 any
---@return any
function prop_visible(arg1, arg2) end

--- Dynamic world/HUD props and velocity; `pixel` forces nearest sampling for spawn_sparrow / spawn_atlas (`spawn_sprite / spawn_sparrow(id, path, x, y, z, anims[, hud, pixel]) / prop_pos / prop_scroll / prop_flip / prop_z / prop_vel`)
---@param arg1 any
---@param arg2 any
---@return any
function prop_z(arg1, arg2) end

--- Interpolation, beat math and RNG (`lerp(a, b, t) / clamp(v, lo, hi) / remap(...) / sin_beat(m, a) / cos_beat(m, a) / rand()`)
---@return any
function rand() end

---@param arg1 any
---@param arg2 any
---@return any
function rand_int(arg1, arg2) end

---@param arg1 any
---@param arg2 any
---@return any
function rand_range(arg1, arg2) end

--- Rating counters and accuracy (`combo() / sicks() / goods() / bads() / shits() / misses() / acc() / rank()`)
---@return any
function rank() end

---@return any
function rate() end

--- Mod-sandboxed VFS and JSON utilities (`file_exists(p) / dir_exists(p) / ls(p) / read_file(p) / read_merged(p) / from_json(s) / to_json(v)`)
---@param arg1 any
---@return any
function read_file(arg1) end

---@param arg1 any
---@param arg2? any
---@return any
function read_json(arg1, arg2) end

--- Mod-sandboxed VFS and JSON utilities (`file_exists(p) / dir_exists(p) / ls(p) / read_file(p) / read_merged(p) / from_json(s) / to_json(v)`)
---@param arg1 any
---@return any
function read_merged(arg1) end

---@param arg1 any
---@param arg2? any
---@return any
function register_notekind(arg1, arg2) end

--- Interpolation, beat math and RNG (`lerp(a, b, t) / clamp(v, lo, hi) / remap(...) / sin_beat(m, a) / cos_beat(m, a) / rand()`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5 any
---@return any
function remap(arg1, arg2, arg3, arg4, arg5) end

--- Camera zoom, pan, follow target, target offset and reset (`cam_zoom() / set_zoom(z) / zoom(z, s, ease) / pan_cam(x, y, s, ease) / cam_follow() / set_cam_follow(x, y) / cam_target_offset() / set_cam_target_offset(x, y) / reset_cam()`)
---@return any
function reset_cam() end

--- HUD zoom per camera bop (0 = off; kept over retries and chart bop events) and the botplay text position (`set_hud_bop(amount) / reset_hud_bop() / botplay_text_pos(x, y[, align])`)
---@return any
function reset_hud_bop() end

--- Any number of hit windows (ms, tightest wins; the widest is the hit window, any width), each counted as a V-Slice base tier, also with osu!lazer scoring; skin ui.judgments.<name> gives its popup (`set_judgements([#{name, window, base, health, score, combo_break, splash}, ...]) / reset_judgements() / judgement_count(name)`)
---@return any
function reset_judgements() end

---@return any
function reset_lanes() end

--- Song transport, countdown, playlist transitions (load_song also starts a song from the menus, with an alternate instrumental) and leaving for a menu (main, story, freeplay) (`end_song() / restart_song() / pause_song() / resume_song() / seek(ms) / countdown(act) / load_song(id[, difficulty[, variation[, instrumental]]]) / exit_song([menu])`)
---@return any
function restart_song() end

--- Dance animation suffix without touching sing animations (V-Slice idleSuffix), danceLeft/danceRight alternation (shouldAlternate; nil picks it from the animations), and holding a character's or prop's animation on its frame until resumed or another plays (`set_idle_suffix(t, suffix) / set_dance_alternate(t, alternate | nil) / pause_anim(t) / resume_anim(t)`)
---@param arg1 any
---@return any
function resume_anim(arg1) end

---@param arg1 any
---@return any
function resume_snd(arg1) end

--- Song transport, countdown, playlist transitions (load_song also starts a song from the menus, with an alternate instrumental) and leaving for a menu (main, story, freeplay) (`end_song() / restart_song() / pause_song() / resume_song() / seek(ms) / countdown(act) / load_song(id[, difficulty[, variation[, instrumental]]]) / exit_song([menu])`)
---@return any
function resume_song() end

--- A video file (path, or with .mp4/.mkv) as a 1280x720 prop centred on x, y, paused on its first frame; prop functions work on it; picture only (ffmpeg), held while the game is paused; on_video_end(e.id) when it ends (`spawn_video / spawn_hud_video(id, path, x, y, z) / resume_video(id) / pause_video(id) / seek_video(id, ms)`)
---@param arg1 any
---@return any
function resume_video(arg1) end

--- Persistent mod-scoped key-value store (`save_get(k) / save_set(k, v) / save_del(k) / save_keys() / save_flush() / global_set(k, v)`)
---@param arg1 any
---@return any
function save_del(arg1) end

--- Persistent mod-scoped key-value store (`save_get(k) / save_set(k, v) / save_del(k) / save_keys() / save_flush() / global_set(k, v)`)
---@return any
function save_flush() end

--- Persistent mod-scoped key-value store (`save_get(k) / save_set(k, v) / save_del(k) / save_keys() / save_flush() / global_set(k, v)`)
---@param arg1 any
---@return any
function save_get(arg1) end

---@param arg1 any
---@return any
function save_has(arg1) end

--- Persistent mod-scoped key-value store (`save_get(k) / save_set(k, v) / save_del(k) / save_keys() / save_flush() / global_set(k, v)`)
---@return any
function save_keys() end

--- Persistent mod-scoped key-value store (`save_get(k) / save_set(k, v) / save_del(k) / save_keys() / save_flush() / global_set(k, v)`)
---@param arg1 any
---@param arg2 any
---@return any
function save_set(arg1, arg2) end

--- Score control (`score() / set_score(v) / add_score(d)`)
---@return any
function score() end

---@return any
function screen_h() end

--- Keyboard, control, window and capture API; key_down/key_hit/key_up also take an array of key names (true if any matches), such as a mod_pref_key binding (`key_down(k) / key_hit(k) / ctrl_down(c) / ctrl_hit(c) / screen_size() / screenshot([name])`)
---@return any
function screen_size() end

---@return any
function screen_w() end

--- Keyboard, control, window and capture API; key_down/key_hit/key_up also take an array of key names (true if any matches), such as a mod_pref_key binding (`key_down(k) / key_hit(k) / ctrl_down(c) / ctrl_hit(c) / screen_size() / screenshot([name])`)
---@param arg1? any
---@return any
function screenshot(arg1) end

---@return any
function script_id() end

---@param arg1? any
---@return any
function scroll(arg1) end

--- osu!mania / Quaver / V-Slice variable scroll velocity timeline & teleports (`scroll_vel([side]) / set_scroll_vel(v[, side]) / add_scroll_vel(ms, v[, opts]) / tween_scroll_vel(v, s[, ease, side]) / set_scroll_velocities(list[, side]) / scroll_teleport(d[, ms, side]) / scroll_pos([ms, side]) / clear_scroll_vel([side])`)
---@param arg1? any
---@param arg2? any
---@return any
function scroll_pos(arg1, arg2) end

--- osu!mania / Quaver / V-Slice variable scroll velocity timeline & teleports (`scroll_vel([side]) / set_scroll_vel(v[, side]) / add_scroll_vel(ms, v[, opts]) / tween_scroll_vel(v, s[, ease, side]) / set_scroll_velocities(list[, side]) / scroll_teleport(d[, ms, side]) / scroll_pos([ms, side]) / clear_scroll_vel([side])`)
---@param arg1 any
---@param arg2? any
---@param arg3? any
---@return any
function scroll_teleport(arg1, arg2, arg3) end

--- osu!mania / Quaver / V-Slice variable scroll velocity timeline & teleports (`scroll_vel([side]) / set_scroll_vel(v[, side]) / add_scroll_vel(ms, v[, opts]) / tween_scroll_vel(v, s[, ease, side]) / set_scroll_velocities(list[, side]) / scroll_teleport(d[, ms, side]) / scroll_pos([ms, side]) / clear_scroll_vel([side])`)
---@param arg1? any
---@return any
function scroll_vel(arg1) end

---@param arg1 any
---@param arg2? any
---@return any
function scroll_vel_at(arg1, arg2) end

---@param arg1 any
---@return any
function sec_to_ms(arg1) end

--- Song transport, countdown, playlist transitions (load_song also starts a song from the menus, with an alternate instrumental) and leaving for a menu (main, story, freeplay) (`end_song() / restart_song() / pause_song() / resume_song() / seek(ms) / countdown(act) / load_song(id[, difficulty[, variation[, instrumental]]]) / exit_song([menu])`)
---@param arg1 any
---@return any
function seek(arg1) end

--- A video file (path, or with .mp4/.mkv) as a 1280x720 prop centred on x, y, paused on its first frame; prop functions work on it; picture only (ffmpeg), held while the game is paused; on_video_end(e.id) when it ends (`spawn_video / spawn_hud_video(id, path, x, y, z) / resume_video(id) / pause_video(id) / seek_video(id, ms)`)
---@param arg1 any
---@param arg2 any
---@return any
function seek_video(arg1, arg2) end

---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5 any
---@return any
function set_adjust_color(arg1, arg2, arg3, arg4, arg5) end

--- Override the displayed frame of a named symbol inside a character's Adobe Animate atlas (frame < 0 clears) (`set_atlas_symbol_frame(target, symbol, frame)`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@return any
function set_atlas_symbol_frame(arg1, arg2, arg3) end

--- Custom WGSL/WESL or OpenFL GLSL (.frag) shaders, blend modes and presets; GLSL uniforms are set by name with set_shader_val/set_shader_vec; copy_shader gives a target the built-in shader another has now (`set_shader(t, path) / set_shader_val(t, k, v) / set_shader_vec(...) / set_shader_tex(t, path) / set_blend(t, m) / clear_shader(t) / copy_shader(from, to)`)
---@param arg1 any
---@param arg2 any
---@return any
function set_blend(arg1, arg2) end

---@param arg1 any
---@param arg2 any
---@return any
function set_bop(arg1, arg2) end

---@param arg1 any
---@return any
function set_botplay(arg1) end

---@param arg1 any
---@param arg2? any
---@return any
function set_building(arg1, arg2) end

---@param arg1 any
---@param arg2 any
---@return any
function set_cam(arg1, arg2) end

---@param arg1 any
---@return any
function set_cam_angle(arg1) end

--- Dynamic secondary / picture-in-picture cameras with logical 1280x720 viewports (`create_cam(id, x, y, w, h[, zoom, layer, order]) / set_cam_viewport(id, x, y, w, h) / set_cam_pos_id(id, x, y) / set_cam_zoom_id(id, zoom) / set_cam_angle_id(id, deg) / destroy_cam(id)`)
---@param arg1 any
---@param arg2 any
---@return any
function set_cam_angle_id(arg1, arg2) end

--- Camera zoom, pan, follow target, target offset and reset (`cam_zoom() / set_zoom(z) / zoom(z, s, ease) / pan_cam(x, y, s, ease) / cam_follow() / set_cam_follow(x, y) / cam_target_offset() / set_cam_target_offset(x, y) / reset_cam()`)
---@param arg1 any
---@param arg2 any
---@return any
function set_cam_follow(arg1, arg2) end

--- Dynamic secondary / picture-in-picture cameras with logical 1280x720 viewports (`create_cam(id, x, y, w, h[, zoom, layer, order]) / set_cam_viewport(id, x, y, w, h) / set_cam_pos_id(id, x, y) / set_cam_zoom_id(id, zoom) / set_cam_angle_id(id, deg) / destroy_cam(id)`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@return any
function set_cam_pos_id(arg1, arg2, arg3) end

--- Fullscreen WGSL/WESL or OpenFL GLSL (.frag) post-process shaders on game, hud, overlay, or named sub-cameras (`set_cam_shader(cam, path) / set_cam_shader_val(cam, key, v) / set_cam_shader_vec(cam, key, x, y[, z, w]) / clear_cam_shader([cam])`)
---@param arg1 any
---@param arg2 any
---@return any
function set_cam_shader(arg1, arg2) end

--- Fullscreen WGSL/WESL or OpenFL GLSL (.frag) post-process shaders on game, hud, overlay, or named sub-cameras (`set_cam_shader(cam, path) / set_cam_shader_val(cam, key, v) / set_cam_shader_vec(cam, key, x, y[, z, w]) / clear_cam_shader([cam])`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@return any
function set_cam_shader_val(arg1, arg2, arg3) end

--- Fullscreen WGSL/WESL or OpenFL GLSL (.frag) post-process shaders on game, hud, overlay, or named sub-cameras (`set_cam_shader(cam, path) / set_cam_shader_val(cam, key, v) / set_cam_shader_vec(cam, key, x, y[, z, w]) / clear_cam_shader([cam])`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5? any
---@param arg6? any
---@return any
function set_cam_shader_vec(arg1, arg2, arg3, arg4, arg5, arg6) end

--- Camera zoom, pan, follow target, target offset and reset (`cam_zoom() / set_zoom(z) / zoom(z, s, ease) / pan_cam(x, y, s, ease) / cam_follow() / set_cam_follow(x, y) / cam_target_offset() / set_cam_target_offset(x, y) / reset_cam()`)
---@param arg1 any
---@param arg2 any
---@return any
function set_cam_target_offset(arg1, arg2) end

--- Dynamic secondary / picture-in-picture cameras with logical 1280x720 viewports (`create_cam(id, x, y, w, h[, zoom, layer, order]) / set_cam_viewport(id, x, y, w, h) / set_cam_pos_id(id, x, y) / set_cam_zoom_id(id, zoom) / set_cam_angle_id(id, deg) / destroy_cam(id)`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5 any
---@return any
function set_cam_viewport(arg1, arg2, arg3, arg4, arg5) end

--- Dynamic secondary / picture-in-picture cameras with logical 1280x720 viewports (`create_cam(id, x, y, w, h[, zoom, layer, order]) / set_cam_viewport(id, x, y, w, h) / set_cam_pos_id(id, x, y) / set_cam_zoom_id(id, zoom) / set_cam_angle_id(id, deg) / destroy_cam(id)`)
---@param arg1 any
---@param arg2 any
---@return any
function set_cam_zoom_id(arg1, arg2) end

---@param arg1 any
---@return any
function set_campaign_score(arg1) end

--- Gameplay and pause mode flags (`set_practice(b) / set_ghost_tap(b) / set_cutscene(b) / set_can_pause(b) / lock_keys(b)`)
---@param arg1 any
---@return any
function set_can_pause(arg1) end

---@param arg1 any
---@param arg2 any
---@param arg3 any
---@return any
function set_char_pos(arg1, arg2, arg3) end

---@param arg1 any
---@param arg2 any
---@return any
function set_char_z(arg1, arg2) end

--- Ordered grade and clear-type rules (first match wins; `none` before the first judged note); grades replace the score-line rank (`set_grades([#{name, accuracy, clear}, ...][, none]) / set_clear_types([#{name, only, max_breaks}, ...][, none]) / grade() / clear_type()`)
---@param arg1 any
---@param arg2? any
---@return any
function set_clear_types(arg1, arg2) end

--- Gameplay and pause mode flags (`set_practice(b) / set_ghost_tap(b) / set_cutscene(b) / set_can_pause(b) / lock_keys(b)`)
---@param arg1 any
---@return any
function set_cutscene(arg1) end

--- Dance animation suffix without touching sing animations (V-Slice idleSuffix), danceLeft/danceRight alternation (shouldAlternate; nil picks it from the animations), and holding a character's or prop's animation on its frame until resumed or another plays (`set_idle_suffix(t, suffix) / set_dance_alternate(t, alternate | nil) / pause_anim(t) / resume_anim(t)`)
---@param arg1 any
---@param arg2 any
---@return any
function set_dance_alternate(arg1, arg2) end

---@param arg1 any
---@param arg2 any
---@return any
function set_dance_every(arg1, arg2) end

--- HUD camera zoom it settles to, angle, screen offset (tween props hud_x / hud_y / default_hud_zoom), flash and fades (`hud_zoom() / default_hud_zoom() / set_default_hud_zoom(z) / hud_angle() / set_hud_angle(deg) / hud_pos() / set_hud_pos(x, y) / fade(hex, s, in, hud) / flash(hex, s)`)
---@param arg1 any
---@return any
function set_default_hud_zoom(arg1) end

--- Override or restore Discord Rich Presence from menu or gameplay scripts (`set_discord_presence(details[, state, large_image, large_text, small_image, small_text]) / clear_discord_presence()`)
---@param arg1 any
---@param arg2? any
---@param arg3? any
---@param arg4? any
---@param arg5? any
---@param arg6? any
---@return any
function set_discord_presence(arg1, arg2, arg3, arg4, arg5, arg6) end

---@param arg1 any
---@return any
function set_downscroll(arg1) end

---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5 any
---@param arg6 any
---@param arg7? any
---@param arg8? any
---@param arg9? any
---@param arg10? any
---@param arg11? any
---@param arg12? any
---@return any
function set_drop_shadow(arg1, arg2, arg3, arg4, arg5, arg6, arg7, arg8, arg9, arg10, arg11, arg12) end

--- Lock/unlock, hide, or reorder songs in Freeplay; choose view ('vslice'/'genesis'), style, background image, backing color, texts ('title', 'ost', 'hint', 'capsule:<song_id>', live 'rating:<song_id>[:<difficulty>]', 'card:1'..'card:3', 'instrumental'), and custom sprites (empty path removes) (`set_freeplay_locked(song_id, locked) / set_freeplay_order(song_id, priority) / set_story_level_order(level_id, priority) / set_freeplay_view(view) / set_freeplay_style(style_id) / set_freeplay_bg(path) / set_freeplay_backing_color(hex) / set_freeplay_hidden(song_id, hidden) / set_freeplay_text(slot, text) / spawn_freeplay_sprite(tag, path[, x, y[, scale[, z]]])`)
---@param arg1 any
---@return any
function set_freeplay_backing_color(arg1) end

--- Lock/unlock, hide, or reorder songs in Freeplay; choose view ('vslice'/'genesis'), style, background image, backing color, texts ('title', 'ost', 'hint', 'capsule:<song_id>', live 'rating:<song_id>[:<difficulty>]', 'card:1'..'card:3', 'instrumental'), and custom sprites (empty path removes) (`set_freeplay_locked(song_id, locked) / set_freeplay_order(song_id, priority) / set_story_level_order(level_id, priority) / set_freeplay_view(view) / set_freeplay_style(style_id) / set_freeplay_bg(path) / set_freeplay_backing_color(hex) / set_freeplay_hidden(song_id, hidden) / set_freeplay_text(slot, text) / spawn_freeplay_sprite(tag, path[, x, y[, scale[, z]]])`)
---@param arg1 any
---@return any
function set_freeplay_bg(arg1) end

--- Lock/unlock, hide, or reorder songs in Freeplay; choose view ('vslice'/'genesis'), style, background image, backing color, texts ('title', 'ost', 'hint', 'capsule:<song_id>', live 'rating:<song_id>[:<difficulty>]', 'card:1'..'card:3', 'instrumental'), and custom sprites (empty path removes) (`set_freeplay_locked(song_id, locked) / set_freeplay_order(song_id, priority) / set_story_level_order(level_id, priority) / set_freeplay_view(view) / set_freeplay_style(style_id) / set_freeplay_bg(path) / set_freeplay_backing_color(hex) / set_freeplay_hidden(song_id, hidden) / set_freeplay_text(slot, text) / spawn_freeplay_sprite(tag, path[, x, y[, scale[, z]]])`)
---@param arg1 any
---@param arg2 any
---@return any
function set_freeplay_hidden(arg1, arg2) end

--- Lock/unlock, hide, or reorder songs in Freeplay; choose view ('vslice'/'genesis'), style, background image, backing color, texts ('title', 'ost', 'hint', 'capsule:<song_id>', live 'rating:<song_id>[:<difficulty>]', 'card:1'..'card:3', 'instrumental'), and custom sprites (empty path removes) (`set_freeplay_locked(song_id, locked) / set_freeplay_order(song_id, priority) / set_story_level_order(level_id, priority) / set_freeplay_view(view) / set_freeplay_style(style_id) / set_freeplay_bg(path) / set_freeplay_backing_color(hex) / set_freeplay_hidden(song_id, hidden) / set_freeplay_text(slot, text) / spawn_freeplay_sprite(tag, path[, x, y[, scale[, z]]])`)
---@param arg1 any
---@param arg2 any
---@return any
function set_freeplay_locked(arg1, arg2) end

--- Lock/unlock, hide, or reorder songs in Freeplay; choose view ('vslice'/'genesis'), style, background image, backing color, texts ('title', 'ost', 'hint', 'capsule:<song_id>', live 'rating:<song_id>[:<difficulty>]', 'card:1'..'card:3', 'instrumental'), and custom sprites (empty path removes) (`set_freeplay_locked(song_id, locked) / set_freeplay_order(song_id, priority) / set_story_level_order(level_id, priority) / set_freeplay_view(view) / set_freeplay_style(style_id) / set_freeplay_bg(path) / set_freeplay_backing_color(hex) / set_freeplay_hidden(song_id, hidden) / set_freeplay_text(slot, text) / spawn_freeplay_sprite(tag, path[, x, y[, scale[, z]]])`)
---@param arg1 any
---@param arg2 any
---@return any
function set_freeplay_order(arg1, arg2) end

--- Lock/unlock, hide, or reorder songs in Freeplay; choose view ('vslice'/'genesis'), style, background image, backing color, texts ('title', 'ost', 'hint', 'capsule:<song_id>', live 'rating:<song_id>[:<difficulty>]', 'card:1'..'card:3', 'instrumental'), and custom sprites (empty path removes) (`set_freeplay_locked(song_id, locked) / set_freeplay_order(song_id, priority) / set_story_level_order(level_id, priority) / set_freeplay_view(view) / set_freeplay_style(style_id) / set_freeplay_bg(path) / set_freeplay_backing_color(hex) / set_freeplay_hidden(song_id, hidden) / set_freeplay_text(slot, text) / spawn_freeplay_sprite(tag, path[, x, y[, scale[, z]]])`)
---@param arg1 any
---@return any
function set_freeplay_style(arg1) end

--- Lock/unlock, hide, or reorder songs in Freeplay; choose view ('vslice'/'genesis'), style, background image, backing color, texts ('title', 'ost', 'hint', 'capsule:<song_id>', live 'rating:<song_id>[:<difficulty>]', 'card:1'..'card:3', 'instrumental'), and custom sprites (empty path removes) (`set_freeplay_locked(song_id, locked) / set_freeplay_order(song_id, priority) / set_story_level_order(level_id, priority) / set_freeplay_view(view) / set_freeplay_style(style_id) / set_freeplay_bg(path) / set_freeplay_backing_color(hex) / set_freeplay_hidden(song_id, hidden) / set_freeplay_text(slot, text) / spawn_freeplay_sprite(tag, path[, x, y[, scale[, z]]])`)
---@param arg1 any
---@param arg2 any
---@return any
function set_freeplay_text(arg1, arg2) end

--- Lock/unlock, hide, or reorder songs in Freeplay; choose view ('vslice'/'genesis'), style, background image, backing color, texts ('title', 'ost', 'hint', 'capsule:<song_id>', live 'rating:<song_id>[:<difficulty>]', 'card:1'..'card:3', 'instrumental'), and custom sprites (empty path removes) (`set_freeplay_locked(song_id, locked) / set_freeplay_order(song_id, priority) / set_story_level_order(level_id, priority) / set_freeplay_view(view) / set_freeplay_style(style_id) / set_freeplay_bg(path) / set_freeplay_backing_color(hex) / set_freeplay_hidden(song_id, hidden) / set_freeplay_text(slot, text) / spawn_freeplay_sprite(tag, path[, x, y[, scale[, z]]])`)
---@param arg1 any
---@return any
function set_freeplay_view(arg1) end

--- Customize the Game Over screen: music/loss-sound/animation suffixes, explicit audio, a one-death quote with optional subtitles and delay, a replacement character, background color, flash, whether the player can exit or retry, and whether the screen or scripts move the camera; on_game_over_confirm picks the confirm animation (e.anim) and fade delay (e.delay) or cancels the retry (`set_gameover_suffix(music[, sfx[, anim]]) / set_gameover_music(music[, confirm]) / set_gameover_sound(sfx) / set_gameover_quote(path[, subtitles[, delay_s]]) / set_gameover_char(char_id) / set_gameover_bg(hex) / set_gameover_flash(hex[, dur]) / set_gameover_can_exit(bool) / set_gameover_can_retry(bool) / set_gameover_follow(bool)`)
---@param arg1 any
---@return any
function set_gameover_bg(arg1) end

--- Customize the Game Over screen: music/loss-sound/animation suffixes, explicit audio, a one-death quote with optional subtitles and delay, a replacement character, background color, flash, whether the player can exit or retry, and whether the screen or scripts move the camera; on_game_over_confirm picks the confirm animation (e.anim) and fade delay (e.delay) or cancels the retry (`set_gameover_suffix(music[, sfx[, anim]]) / set_gameover_music(music[, confirm]) / set_gameover_sound(sfx) / set_gameover_quote(path[, subtitles[, delay_s]]) / set_gameover_char(char_id) / set_gameover_bg(hex) / set_gameover_flash(hex[, dur]) / set_gameover_can_exit(bool) / set_gameover_can_retry(bool) / set_gameover_follow(bool)`)
---@param arg1 any
---@return any
function set_gameover_can_exit(arg1) end

--- Customize the Game Over screen: music/loss-sound/animation suffixes, explicit audio, a one-death quote with optional subtitles and delay, a replacement character, background color, flash, whether the player can exit or retry, and whether the screen or scripts move the camera; on_game_over_confirm picks the confirm animation (e.anim) and fade delay (e.delay) or cancels the retry (`set_gameover_suffix(music[, sfx[, anim]]) / set_gameover_music(music[, confirm]) / set_gameover_sound(sfx) / set_gameover_quote(path[, subtitles[, delay_s]]) / set_gameover_char(char_id) / set_gameover_bg(hex) / set_gameover_flash(hex[, dur]) / set_gameover_can_exit(bool) / set_gameover_can_retry(bool) / set_gameover_follow(bool)`)
---@param arg1 any
---@return any
function set_gameover_can_retry(arg1) end

--- Customize the Game Over screen: music/loss-sound/animation suffixes, explicit audio, a one-death quote with optional subtitles and delay, a replacement character, background color, flash, whether the player can exit or retry, and whether the screen or scripts move the camera; on_game_over_confirm picks the confirm animation (e.anim) and fade delay (e.delay) or cancels the retry (`set_gameover_suffix(music[, sfx[, anim]]) / set_gameover_music(music[, confirm]) / set_gameover_sound(sfx) / set_gameover_quote(path[, subtitles[, delay_s]]) / set_gameover_char(char_id) / set_gameover_bg(hex) / set_gameover_flash(hex[, dur]) / set_gameover_can_exit(bool) / set_gameover_can_retry(bool) / set_gameover_follow(bool)`)
---@param arg1 any
---@return any
function set_gameover_char(arg1) end

--- Customize the Game Over screen: music/loss-sound/animation suffixes, explicit audio, a one-death quote with optional subtitles and delay, a replacement character, background color, flash, whether the player can exit or retry, and whether the screen or scripts move the camera; on_game_over_confirm picks the confirm animation (e.anim) and fade delay (e.delay) or cancels the retry (`set_gameover_suffix(music[, sfx[, anim]]) / set_gameover_music(music[, confirm]) / set_gameover_sound(sfx) / set_gameover_quote(path[, subtitles[, delay_s]]) / set_gameover_char(char_id) / set_gameover_bg(hex) / set_gameover_flash(hex[, dur]) / set_gameover_can_exit(bool) / set_gameover_can_retry(bool) / set_gameover_follow(bool)`)
---@param arg1 any
---@param arg2? any
---@return any
function set_gameover_flash(arg1, arg2) end

--- Customize the Game Over screen: music/loss-sound/animation suffixes, explicit audio, a one-death quote with optional subtitles and delay, a replacement character, background color, flash, whether the player can exit or retry, and whether the screen or scripts move the camera; on_game_over_confirm picks the confirm animation (e.anim) and fade delay (e.delay) or cancels the retry (`set_gameover_suffix(music[, sfx[, anim]]) / set_gameover_music(music[, confirm]) / set_gameover_sound(sfx) / set_gameover_quote(path[, subtitles[, delay_s]]) / set_gameover_char(char_id) / set_gameover_bg(hex) / set_gameover_flash(hex[, dur]) / set_gameover_can_exit(bool) / set_gameover_can_retry(bool) / set_gameover_follow(bool)`)
---@param arg1 any
---@return any
function set_gameover_follow(arg1) end

--- Customize the Game Over screen: music/loss-sound/animation suffixes, explicit audio, a one-death quote with optional subtitles and delay, a replacement character, background color, flash, whether the player can exit or retry, and whether the screen or scripts move the camera; on_game_over_confirm picks the confirm animation (e.anim) and fade delay (e.delay) or cancels the retry (`set_gameover_suffix(music[, sfx[, anim]]) / set_gameover_music(music[, confirm]) / set_gameover_sound(sfx) / set_gameover_quote(path[, subtitles[, delay_s]]) / set_gameover_char(char_id) / set_gameover_bg(hex) / set_gameover_flash(hex[, dur]) / set_gameover_can_exit(bool) / set_gameover_can_retry(bool) / set_gameover_follow(bool)`)
---@param arg1 any
---@param arg2? any
---@return any
function set_gameover_music(arg1, arg2) end

--- Customize the Game Over screen: music/loss-sound/animation suffixes, explicit audio, a one-death quote with optional subtitles and delay, a replacement character, background color, flash, whether the player can exit or retry, and whether the screen or scripts move the camera; on_game_over_confirm picks the confirm animation (e.anim) and fade delay (e.delay) or cancels the retry (`set_gameover_suffix(music[, sfx[, anim]]) / set_gameover_music(music[, confirm]) / set_gameover_sound(sfx) / set_gameover_quote(path[, subtitles[, delay_s]]) / set_gameover_char(char_id) / set_gameover_bg(hex) / set_gameover_flash(hex[, dur]) / set_gameover_can_exit(bool) / set_gameover_can_retry(bool) / set_gameover_follow(bool)`)
---@param arg1 any
---@param arg2? any
---@param arg3? any
---@return any
function set_gameover_quote(arg1, arg2, arg3) end

--- Customize the Game Over screen: music/loss-sound/animation suffixes, explicit audio, a one-death quote with optional subtitles and delay, a replacement character, background color, flash, whether the player can exit or retry, and whether the screen or scripts move the camera; on_game_over_confirm picks the confirm animation (e.anim) and fade delay (e.delay) or cancels the retry (`set_gameover_suffix(music[, sfx[, anim]]) / set_gameover_music(music[, confirm]) / set_gameover_sound(sfx) / set_gameover_quote(path[, subtitles[, delay_s]]) / set_gameover_char(char_id) / set_gameover_bg(hex) / set_gameover_flash(hex[, dur]) / set_gameover_can_exit(bool) / set_gameover_can_retry(bool) / set_gameover_follow(bool)`)
---@param arg1 any
---@return any
function set_gameover_sound(arg1) end

--- Customize the Game Over screen: music/loss-sound/animation suffixes, explicit audio, a one-death quote with optional subtitles and delay, a replacement character, background color, flash, whether the player can exit or retry, and whether the screen or scripts move the camera; on_game_over_confirm picks the confirm animation (e.anim) and fade delay (e.delay) or cancels the retry (`set_gameover_suffix(music[, sfx[, anim]]) / set_gameover_music(music[, confirm]) / set_gameover_sound(sfx) / set_gameover_quote(path[, subtitles[, delay_s]]) / set_gameover_char(char_id) / set_gameover_bg(hex) / set_gameover_flash(hex[, dur]) / set_gameover_can_exit(bool) / set_gameover_can_retry(bool) / set_gameover_follow(bool)`)
---@param arg1 any
---@param arg2? any
---@param arg3? any
---@return any
function set_gameover_suffix(arg1, arg2, arg3) end

--- Grayscale, HSV, mosaic, gaussian blur and inverse-dots sprite filters (`set_grayscale(t[, amount]) / set_hsv(t, hue, sat, val) / set_mosaic(t, w[, h]) / set_gaussian_blur(t[, amount]) / set_inverse_dots(t[, amount])`)
---@param arg1 any
---@param arg2? any
---@return any
function set_gaussian_blur(arg1, arg2) end

--- Gameplay and pause mode flags (`set_practice(b) / set_ghost_tap(b) / set_cutscene(b) / set_can_pause(b) / lock_keys(b)`)
---@param arg1 any
---@return any
function set_ghost_tap(arg1) end

--- Ordered grade and clear-type rules (first match wins; `none` before the first judged note); grades replace the score-line rank (`set_grades([#{name, accuracy, clear}, ...][, none]) / set_clear_types([#{name, only, max_breaks}, ...][, none]) / grade() / clear_type()`)
---@param arg1 any
---@param arg2? any
---@return any
function set_grades(arg1, arg2) end

--- Grayscale, HSV, mosaic, gaussian blur and inverse-dots sprite filters (`set_grayscale(t[, amount]) / set_hsv(t, hue, sat, val) / set_mosaic(t, w[, h]) / set_gaussian_blur(t[, amount]) / set_inverse_dots(t[, amount])`)
---@param arg1 any
---@param arg2? any
---@return any
function set_grayscale(arg1, arg2) end

--- Health control (`hp() / set_hp(v) / add_hp(d)`)
---@param arg1 any
---@return any
function set_hp(arg1) end

--- Grayscale, HSV, mosaic, gaussian blur and inverse-dots sprite filters (`set_grayscale(t[, amount]) / set_hsv(t, hue, sat, val) / set_mosaic(t, w[, h]) / set_gaussian_blur(t[, amount]) / set_inverse_dots(t[, amount])`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@return any
function set_hsv(arg1, arg2, arg3, arg4) end

--- HUD camera zoom it settles to, angle, screen offset (tween props hud_x / hud_y / default_hud_zoom), flash and fades (`hud_zoom() / default_hud_zoom() / set_default_hud_zoom(z) / hud_angle() / set_hud_angle(deg) / hud_pos() / set_hud_pos(x, y) / fade(hex, s, in, hud) / flash(hex, s)`)
---@param arg1 any
---@return any
function set_hud_angle(arg1) end

--- HUD zoom per camera bop (0 = off; kept over retries and chart bop events) and the botplay text position (`set_hud_bop(amount) / reset_hud_bop() / botplay_text_pos(x, y[, align])`)
---@param arg1 any
---@return any
function set_hud_bop(arg1) end

--- Show, hide or fade one HUD element: healthBar, healthBarBG, scoreText, iconP1, iconP2, comboPopUps (no alpha) (`hud_element_visible(name) / hud_element_visible(name, b) / hud_element_alpha(name) / set_hud_element_alpha(name, alpha[, s, ease])`)
---@param arg1 any
---@param arg2 any
---@param arg3? any
---@param arg4? any
---@return any
function set_hud_element_alpha(arg1, arg2, arg3, arg4) end

--- HUD camera zoom it settles to, angle, screen offset (tween props hud_x / hud_y / default_hud_zoom), flash and fades (`hud_zoom() / default_hud_zoom() / set_default_hud_zoom(z) / hud_angle() / set_hud_angle(deg) / hud_pos() / set_hud_pos(x, y) / fade(hex, s, in, hud) / flash(hex, s)`)
---@param arg1 any
---@param arg2 any
---@return any
function set_hud_pos(arg1, arg2) end

---@param arg1 any
---@return any
function set_hud_zoom(arg1) end

--- Health bar colors and icon state (`bar_colors(opp, ply) / set_icon(side, id) / icon_scale(side, s) / icon_bop(side, on)`)
---@param arg1 any
---@param arg2 any
---@return any
function set_icon(arg1, arg2) end

--- Dance animation suffix without touching sing animations (V-Slice idleSuffix), danceLeft/danceRight alternation (shouldAlternate; nil picks it from the animations), and holding a character's or prop's animation on its frame until resumed or another plays (`set_idle_suffix(t, suffix) / set_dance_alternate(t, alternate | nil) / pause_anim(t) / resume_anim(t)`)
---@param arg1 any
---@param arg2 any
---@return any
function set_idle_suffix(arg1, arg2) end

--- Grayscale, HSV, mosaic, gaussian blur and inverse-dots sprite filters (`set_grayscale(t[, amount]) / set_hsv(t, hue, sat, val) / set_mosaic(t, w[, h]) / set_gaussian_blur(t[, amount]) / set_inverse_dots(t[, amount])`)
---@param arg1 any
---@param arg2? any
---@return any
function set_inverse_dots(arg1, arg2) end

--- Any number of hit windows (ms, tightest wins; the widest is the hit window, any width), each counted as a V-Slice base tier, also with osu!lazer scoring; skin ui.judgments.<name> gives its popup (`set_judgements([#{name, window, base, health, score, combo_break, splash}, ...]) / reset_judgements() / judgement_count(name)`)
---@param arg1 any
---@return any
function set_judgements(arg1) end

--- Story difficulty images, menu watermarks and main menu backgrounds (menu screens only) (`set_story_diff_image([level, diff,] path) / watermark_text([side]) / set_watermark_text([side,] text) / set_menu_bg(path[, scale]) / set_menu_flash_bg(path[, scale])`)
---@param arg1 any
---@param arg2? any
---@return any
function set_menu_bg(arg1, arg2) end

--- Story difficulty images, menu watermarks and main menu backgrounds (menu screens only) (`set_story_diff_image([level, diff,] path) / watermark_text([side]) / set_watermark_text([side,] text) / set_menu_bg(path[, scale]) / set_menu_flash_bg(path[, scale])`)
---@param arg1 any
---@param arg2? any
---@return any
function set_menu_flash_bg(arg1, arg2) end

---@param arg1 any
---@return any
function set_middlescroll(arg1) end

--- StepMania-style modifiers (drunk, tipsy, reverse, rotate_x, stealth, ...) on a beat timeline; target = "both", "player", "opponent" or lane 0-7 (lane targets add to the side value) (`set_mod(name, v[, target]) / ease_mod(name, v, beats, ease[, target]) / set_mod_at(beat, name, v[, target]) / ease_mod_at(beat, name, v, beats, ease[, target]) / get_mod(name[, target]) / clear_mods([target])`)
---@param arg1 any
---@param arg2 any
---@param arg3? any
---@return any
function set_mod(arg1, arg2, arg3) end

--- StepMania-style modifiers (drunk, tipsy, reverse, rotate_x, stealth, ...) on a beat timeline; target = "both", "player", "opponent" or lane 0-7 (lane targets add to the side value) (`set_mod(name, v[, target]) / ease_mod(name, v, beats, ease[, target]) / set_mod_at(beat, name, v[, target]) / ease_mod_at(beat, name, v, beats, ease[, target]) / get_mod(name[, target]) / clear_mods([target])`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4? any
---@return any
function set_mod_at(arg1, arg2, arg3, arg4) end

--- Grayscale, HSV, mosaic, gaussian blur and inverse-dots sprite filters (`set_grayscale(t[, amount]) / set_hsv(t, hue, sat, val) / set_mosaic(t, w[, h]) / set_gaussian_blur(t[, amount]) / set_inverse_dots(t[, amount])`)
---@param arg1 any
---@param arg2 any
---@param arg3? any
---@return any
function set_mosaic(arg1, arg2, arg3) end

--- Active note inspection and mutation (set_note fields: time, dir, len, kind, scoreable, alpha); params are the note's V-Slice parameters by name (`notes() / add_note(t, dir, len, kind[, params]) / kill_note(id) / set_note(id, map)`)
---@param arg1 any
---@param arg2 any
---@return any
function set_note(arg1, arg2) end

--- Swap or preload a strumline's noteskin or the popup graphics at runtime (`noteskin(side) / set_noteskin(side, id) / popup_skin() / set_popup_skin(id) / preload_noteskin(id | [ids])`)
---@param arg1 any
---@param arg2 any
---@return any
function set_noteskin(arg1, arg2) end

---@param arg1 any
---@param arg2 any
---@return any
function set_overlay_blend(arg1, arg2) end

--- Pause music breakfast<suffix> (V-Slice PauseSubState.musicSuffix) and extra credit lines under the artist (`set_pause_music_suffix(suffix) / add_pause_credit(text)`)
---@param arg1 any
---@return any
function set_pause_music_suffix(arg1) end

--- Story playlist queue inspection and mutation; cutscenes_enabled() is false with --skip-cutscenes (`story_mode() / set_story_mode(b) / playlist() / set_playlist(arr) / campaign_score() / cutscenes_enabled()`)
---@param arg1 any
---@return any
function set_playlist(arg1) end

--- Swap or preload a strumline's noteskin or the popup graphics at runtime (`noteskin(side) / set_noteskin(side, id) / popup_skin() / set_popup_skin(id) / preload_noteskin(id | [ids])`)
---@param arg1 any
---@return any
function set_popup_skin(arg1) end

--- Gameplay and pause mode flags (`set_practice(b) / set_ghost_tap(b) / set_cutscene(b) / set_can_pause(b) / lock_keys(b)`)
---@param arg1 any
---@return any
function set_practice(arg1) end

---@param arg1 any
---@param arg2 any
---@param arg3 any
---@return any
function set_prop(arg1, arg2, arg3) end

--- Crop a sprite prop to a pixel sub-rectangle without stretching (Bevy Sprite::rect); clear_prop_clip restores the full image (`set_prop_clip(id, x, y, w, h) / clear_prop_clip(id)`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5 any
---@return any
function set_prop_clip(arg1, arg2, arg3, arg4, arg5) end

---@param arg1 any
---@param arg2 any
---@param arg3 any
---@return any
function set_prop_size(arg1, arg2, arg3) end

---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4? any
---@param arg5? any
---@return any
function set_rain(arg1, arg2, arg3, arg4, arg5) end

---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@return any
function set_rain_sprite(arg1, arg2, arg3, arg4) end

--- Score-line label of a clear rank (marvelous, perfect, excellent, great, good, loss); no label restores the default (`set_rank_name(rank[, label])`)
---@param arg1 any
---@param arg2? any
---@return any
function set_rank_name(arg1, arg2) end

---@param arg1 any
---@return any
function set_rate(arg1) end

--- Results screen: sticker pack of the exit transition, playable character, or skip it (`set_sticker_pack(id) / set_results_character(id) / skip_results([skip])`)
---@param arg1 any
---@return any
function set_results_character(arg1) end

--- Score control (`score() / set_score(v) / add_score(d)`)
---@param arg1 any
---@return any
function set_score(arg1) end

---@param arg1 any
---@return any
function set_score_text(arg1) end

---@param arg1 any
---@param arg2? any
---@return any
function set_scroll_speed(arg1, arg2) end

--- osu!mania / Quaver / V-Slice variable scroll velocity timeline & teleports (`scroll_vel([side]) / set_scroll_vel(v[, side]) / add_scroll_vel(ms, v[, opts]) / tween_scroll_vel(v, s[, ease, side]) / set_scroll_velocities(list[, side]) / scroll_teleport(d[, ms, side]) / scroll_pos([ms, side]) / clear_scroll_vel([side])`)
---@param arg1 any
---@param arg2? any
---@return any
function set_scroll_vel(arg1, arg2) end

--- osu!mania / Quaver / V-Slice variable scroll velocity timeline & teleports (`scroll_vel([side]) / set_scroll_vel(v[, side]) / add_scroll_vel(ms, v[, opts]) / tween_scroll_vel(v, s[, ease, side]) / set_scroll_velocities(list[, side]) / scroll_teleport(d[, ms, side]) / scroll_pos([ms, side]) / clear_scroll_vel([side])`)
---@param arg1 any
---@param arg2? any
---@return any
function set_scroll_velocities(arg1, arg2) end

--- Custom WGSL/WESL or OpenFL GLSL (.frag) shaders, blend modes and presets; GLSL uniforms are set by name with set_shader_val/set_shader_vec; copy_shader gives a target the built-in shader another has now (`set_shader(t, path) / set_shader_val(t, k, v) / set_shader_vec(...) / set_shader_tex(t, path) / set_blend(t, m) / clear_shader(t) / copy_shader(from, to)`)
---@param arg1 any
---@param arg2 any
---@return any
function set_shader(arg1, arg2) end

--- Custom WGSL/WESL or OpenFL GLSL (.frag) shaders, blend modes and presets; GLSL uniforms are set by name with set_shader_val/set_shader_vec; copy_shader gives a target the built-in shader another has now (`set_shader(t, path) / set_shader_val(t, k, v) / set_shader_vec(...) / set_shader_tex(t, path) / set_blend(t, m) / clear_shader(t) / copy_shader(from, to)`)
---@param arg1 any
---@param arg2 any
---@return any
function set_shader_tex(arg1, arg2) end

--- Custom WGSL/WESL or OpenFL GLSL (.frag) shaders, blend modes and presets; GLSL uniforms are set by name with set_shader_val/set_shader_vec; copy_shader gives a target the built-in shader another has now (`set_shader(t, path) / set_shader_val(t, k, v) / set_shader_vec(...) / set_shader_tex(t, path) / set_blend(t, m) / clear_shader(t) / copy_shader(from, to)`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@return any
function set_shader_val(arg1, arg2, arg3) end

--- Custom WGSL/WESL or OpenFL GLSL (.frag) shaders, blend modes and presets; GLSL uniforms are set by name with set_shader_val/set_shader_vec; copy_shader gives a target the built-in shader another has now (`set_shader(t, path) / set_shader_val(t, k, v) / set_shader_vec(...) / set_shader_tex(t, path) / set_blend(t, m) / clear_shader(t) / copy_shader(from, to)`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5 any
---@param arg6 any
---@return any
function set_shader_vec(arg1, arg2, arg3, arg4, arg5, arg6) end

--- Results screen: sticker pack of the exit transition, playable character, or skip it (`set_sticker_pack(id) / set_results_character(id) / skip_results([skip])`)
---@param arg1 any
---@return any
function set_sticker_pack(arg1) end

--- Story difficulty images, menu watermarks and main menu backgrounds (menu screens only) (`set_story_diff_image([level, diff,] path) / watermark_text([side]) / set_watermark_text([side,] text) / set_menu_bg(path[, scale]) / set_menu_flash_bg(path[, scale])`)
---@param arg1 any
---@param arg2? any
---@param arg3? any
---@return any
function set_story_diff_image(arg1, arg2, arg3) end

--- Dynamically override a Story Mode week's song playlist, the names listed under TRACKS, title image, background hex color, display name, prop asset paths, selectable variations (cycled with Q/E), custom variation selector arrows, or custom variation nametags; story_variation() returns the selected variation (`set_story_level_songs(level_id, songs) / set_story_level_tracks(level_id, names) / set_story_level_title(level_id, path) / set_story_level_bg(level_id, hex) / set_story_level_name(level_id, name) / set_story_level_prop(level_id, index, asset_path) / set_story_level_variations(level_id, variations) / set_story_selector_arrows(level_id, atlas_path, idle_prefix, toggle_prefix) / set_story_variation_nametag(level_id, variation, asset_path, scale_x, scale_y, off_x, off_y) / story_variation()`)
---@param arg1 any
---@param arg2 any
---@return any
function set_story_level_bg(arg1, arg2) end

--- Dynamically override a Story Mode week's song playlist, the names listed under TRACKS, title image, background hex color, display name, prop asset paths, selectable variations (cycled with Q/E), custom variation selector arrows, or custom variation nametags; story_variation() returns the selected variation (`set_story_level_songs(level_id, songs) / set_story_level_tracks(level_id, names) / set_story_level_title(level_id, path) / set_story_level_bg(level_id, hex) / set_story_level_name(level_id, name) / set_story_level_prop(level_id, index, asset_path) / set_story_level_variations(level_id, variations) / set_story_selector_arrows(level_id, atlas_path, idle_prefix, toggle_prefix) / set_story_variation_nametag(level_id, variation, asset_path, scale_x, scale_y, off_x, off_y) / story_variation()`)
---@param arg1 any
---@param arg2 any
---@return any
function set_story_level_name(arg1, arg2) end

--- Lock/unlock, hide, or reorder songs in Freeplay; choose view ('vslice'/'genesis'), style, background image, backing color, texts ('title', 'ost', 'hint', 'capsule:<song_id>', live 'rating:<song_id>[:<difficulty>]', 'card:1'..'card:3', 'instrumental'), and custom sprites (empty path removes) (`set_freeplay_locked(song_id, locked) / set_freeplay_order(song_id, priority) / set_story_level_order(level_id, priority) / set_freeplay_view(view) / set_freeplay_style(style_id) / set_freeplay_bg(path) / set_freeplay_backing_color(hex) / set_freeplay_hidden(song_id, hidden) / set_freeplay_text(slot, text) / spawn_freeplay_sprite(tag, path[, x, y[, scale[, z]]])`)
---@param arg1 any
---@param arg2 any
---@return any
function set_story_level_order(arg1, arg2) end

--- Dynamically override a Story Mode week's song playlist, the names listed under TRACKS, title image, background hex color, display name, prop asset paths, selectable variations (cycled with Q/E), custom variation selector arrows, or custom variation nametags; story_variation() returns the selected variation (`set_story_level_songs(level_id, songs) / set_story_level_tracks(level_id, names) / set_story_level_title(level_id, path) / set_story_level_bg(level_id, hex) / set_story_level_name(level_id, name) / set_story_level_prop(level_id, index, asset_path) / set_story_level_variations(level_id, variations) / set_story_selector_arrows(level_id, atlas_path, idle_prefix, toggle_prefix) / set_story_variation_nametag(level_id, variation, asset_path, scale_x, scale_y, off_x, off_y) / story_variation()`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@return any
function set_story_level_prop(arg1, arg2, arg3) end

--- Dynamically override a Story Mode week's song playlist, the names listed under TRACKS, title image, background hex color, display name, prop asset paths, selectable variations (cycled with Q/E), custom variation selector arrows, or custom variation nametags; story_variation() returns the selected variation (`set_story_level_songs(level_id, songs) / set_story_level_tracks(level_id, names) / set_story_level_title(level_id, path) / set_story_level_bg(level_id, hex) / set_story_level_name(level_id, name) / set_story_level_prop(level_id, index, asset_path) / set_story_level_variations(level_id, variations) / set_story_selector_arrows(level_id, atlas_path, idle_prefix, toggle_prefix) / set_story_variation_nametag(level_id, variation, asset_path, scale_x, scale_y, off_x, off_y) / story_variation()`)
---@param arg1 any
---@param arg2 any
---@return any
function set_story_level_songs(arg1, arg2) end

--- Dynamically override a Story Mode week's song playlist, the names listed under TRACKS, title image, background hex color, display name, prop asset paths, selectable variations (cycled with Q/E), custom variation selector arrows, or custom variation nametags; story_variation() returns the selected variation (`set_story_level_songs(level_id, songs) / set_story_level_tracks(level_id, names) / set_story_level_title(level_id, path) / set_story_level_bg(level_id, hex) / set_story_level_name(level_id, name) / set_story_level_prop(level_id, index, asset_path) / set_story_level_variations(level_id, variations) / set_story_selector_arrows(level_id, atlas_path, idle_prefix, toggle_prefix) / set_story_variation_nametag(level_id, variation, asset_path, scale_x, scale_y, off_x, off_y) / story_variation()`)
---@param arg1 any
---@param arg2 any
---@return any
function set_story_level_title(arg1, arg2) end

--- Dynamically override a Story Mode week's song playlist, the names listed under TRACKS, title image, background hex color, display name, prop asset paths, selectable variations (cycled with Q/E), custom variation selector arrows, or custom variation nametags; story_variation() returns the selected variation (`set_story_level_songs(level_id, songs) / set_story_level_tracks(level_id, names) / set_story_level_title(level_id, path) / set_story_level_bg(level_id, hex) / set_story_level_name(level_id, name) / set_story_level_prop(level_id, index, asset_path) / set_story_level_variations(level_id, variations) / set_story_selector_arrows(level_id, atlas_path, idle_prefix, toggle_prefix) / set_story_variation_nametag(level_id, variation, asset_path, scale_x, scale_y, off_x, off_y) / story_variation()`)
---@param arg1 any
---@param arg2 any
---@return any
function set_story_level_tracks(arg1, arg2) end

--- Dynamically override a Story Mode week's song playlist, the names listed under TRACKS, title image, background hex color, display name, prop asset paths, selectable variations (cycled with Q/E), custom variation selector arrows, or custom variation nametags; story_variation() returns the selected variation (`set_story_level_songs(level_id, songs) / set_story_level_tracks(level_id, names) / set_story_level_title(level_id, path) / set_story_level_bg(level_id, hex) / set_story_level_name(level_id, name) / set_story_level_prop(level_id, index, asset_path) / set_story_level_variations(level_id, variations) / set_story_selector_arrows(level_id, atlas_path, idle_prefix, toggle_prefix) / set_story_variation_nametag(level_id, variation, asset_path, scale_x, scale_y, off_x, off_y) / story_variation()`)
---@param arg1 any
---@param arg2 any
---@return any
function set_story_level_variations(arg1, arg2) end

--- Story playlist queue inspection and mutation; cutscenes_enabled() is false with --skip-cutscenes (`story_mode() / set_story_mode(b) / playlist() / set_playlist(arr) / campaign_score() / cutscenes_enabled()`)
---@param arg1 any
---@return any
function set_story_mode(arg1) end

--- Dynamically override a Story Mode week's song playlist, the names listed under TRACKS, title image, background hex color, display name, prop asset paths, selectable variations (cycled with Q/E), custom variation selector arrows, or custom variation nametags; story_variation() returns the selected variation (`set_story_level_songs(level_id, songs) / set_story_level_tracks(level_id, names) / set_story_level_title(level_id, path) / set_story_level_bg(level_id, hex) / set_story_level_name(level_id, name) / set_story_level_prop(level_id, index, asset_path) / set_story_level_variations(level_id, variations) / set_story_selector_arrows(level_id, atlas_path, idle_prefix, toggle_prefix) / set_story_variation_nametag(level_id, variation, asset_path, scale_x, scale_y, off_x, off_y) / story_variation()`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@return any
function set_story_selector_arrows(arg1, arg2, arg3, arg4) end

--- Dynamically override a Story Mode week's song playlist, the names listed under TRACKS, title image, background hex color, display name, prop asset paths, selectable variations (cycled with Q/E), custom variation selector arrows, or custom variation nametags; story_variation() returns the selected variation (`set_story_level_songs(level_id, songs) / set_story_level_tracks(level_id, names) / set_story_level_title(level_id, path) / set_story_level_bg(level_id, hex) / set_story_level_name(level_id, name) / set_story_level_prop(level_id, index, asset_path) / set_story_level_variations(level_id, variations) / set_story_selector_arrows(level_id, atlas_path, idle_prefix, toggle_prefix) / set_story_variation_nametag(level_id, variation, asset_path, scale_x, scale_y, off_x, off_y) / story_variation()`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5 any
---@param arg6 any
---@param arg7 any
---@return any
function set_story_variation_nametag(arg1, arg2, arg3, arg4, arg5, arg6, arg7) end

--- Set continuous alpha (0..1) for all lanes of player, opponent, or both strumlines (`set_strum_alpha(side, alpha)`)
---@param arg1 any
---@param arg2 any
---@return any
function set_strum_alpha(arg1, arg2) end

--- World and HUD dynamic text, optionally in coloured parts (`spawn_text(id, s, x, y, sz, hex) / spawn_hud_text(...) / set_text(id, s) / set_text_spans(id, [[s, hex], ...]) / text_style(id, sz, hex)`)
---@param arg1 any
---@param arg2 any
---@return any
function set_text(arg1, arg2) end

--- World and HUD dynamic text, optionally in coloured parts (`spawn_text(id, s, x, y, sz, hex) / spawn_hud_text(...) / set_text(id, s) / set_text_spans(id, [[s, hex], ...]) / text_style(id, sz, hex)`)
---@param arg1 any
---@param arg2 any
---@return any
function set_text_spans(arg1, arg2) end

--- Override the title screen background image and append extra [line1, line2] intro text pairs (`set_title_bg(path[, scale]) / add_intro_texts(pairs)`)
---@param arg1 any
---@param arg2? any
---@return any
function set_title_bg(arg1, arg2) end

--- Story difficulty images, menu watermarks and main menu backgrounds (menu screens only) (`set_story_diff_image([level, diff,] path) / watermark_text([side]) / set_watermark_text([side,] text) / set_menu_bg(path[, scale]) / set_menu_flash_bg(path[, scale])`)
---@param arg1 any
---@param arg2? any
---@return any
function set_watermark_text(arg1, arg2) end

---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5 any
---@return any
function set_wiggle(arg1, arg2, arg3, arg4, arg5) end

--- Camera zoom, pan, follow target, target offset and reset (`cam_zoom() / set_zoom(z) / zoom(z, s, ease) / pan_cam(x, y, s, ease) / cam_follow() / set_cam_follow(x, y) / cam_target_offset() / set_cam_target_offset(x, y) / reset_cam()`)
---@param arg1 any
---@return any
function set_zoom(arg1) end

---@param arg1 any
---@param arg2? any
---@return any
function sfx(arg1, arg2) end

---@param arg1 any
---@param arg2 any
---@return any
function shake(arg1, arg2) end

--- Rating counters and accuracy (`combo() / sicks() / goods() / bads() / shits() / misses() / acc() / rank()`)
---@return any
function shits() end

--- Rating counters and accuracy (`combo() / sicks() / goods() / bads() / shits() / misses() / acc() / rank()`)
---@return any
function sicks() end

--- Interpolation, beat math and RNG (`lerp(a, b, t) / clamp(v, lo, hi) / remap(...) / sin_beat(m, a) / cos_beat(m, a) / rand()`)
---@param arg1 any
---@param arg2 any
---@return any
function sin_beat(arg1, arg2) end

--- Queue a cutscene timeline from gameplay/cutscenes/<id>.json or a map of the same shape; hooks on_cutscene_start/on_cutscene_step/on_cutscene_end/on_cutscene_skip (`start_cutscene(id | map) / skip_cutscene() / cutscene_id()`)
---@return any
function skip_cutscene() end

---@return any
function skip_dialogue() end

--- Results screen: sticker pack of the exit transition, playable character, or skip it (`set_sticker_pack(id) / set_results_character(id) / skip_results([skip])`)
---@param arg1? any
---@return any
function skip_results(arg1) end

---@return any
function skip_video() end

--- Native effects on buses (master, music, sfx, ui, named), song stems (stem:inst/player/opponent/spectator/shared) and script sounds (snd:<tag>); kinds: lowpass, highpass, bandpass, notch, peak, lowshelf, highshelf, delay, reverb, drive, bitcrush, gain, limiter, script:<id> for effects/<id>.rhai|.lua (fn process(buf, p) per block on its own thread, ~48 ms delay hidden on stems), or wasm:<id> for effects/<id>.wasm (WebAssembly on the audio thread, no delay, instruction budget, params in effects/<id>.json); pan -1..1; tweens in beats on the song clock (`fx_add(target, name, kind) / fx_set(name, param, v) / fx_tween(name, param, v, beats[, ease]) / fx_bypass(name, on) / fx_remove(name) / fx_clear(target) / audio_pan(target, pan) / bus_create(name) / bus_volume(name, v) / snd_bus(tag, bus)`)
---@param arg1 any
---@param arg2 any
---@return any
function snd_bus(arg1, arg2) end

---@param arg1 any
---@param arg2 any
---@return any
function snd_pitch(arg1, arg2) end

---@param arg1 any
---@return any
function snd_playing(arg1) end

--- Tagged audio channel playback and control (`play_snd(tag, path[, vol, loop, pitch, start_ms]) / stop_snd(tag) / pause_snd(tag) / snd_vol(tag, v)`)
---@param arg1 any
---@param arg2 any
---@return any
function snd_vol(arg1, arg2) end

--- Song metadata and length in ms; instrumental() is the alternate instrumental playing ("" for the chart's own) (`song() / song_len() / diff() / stage() / instrumental()`)
---@return any
function song() end

--- V-Slice Save.hasBeatenSong / hasBeatenLevel: whether the save has a positive score on any of the difficulties (easy, normal and hard when nil or left out), in menus and songs (`song_beaten(song[, difficulties[, variation]]) / level_beaten(level[, difficulties[, variation]])`)
---@param arg1 any
---@param arg2? any
---@param arg3? any
---@return any
function song_beaten(arg1, arg2, arg3) end

--- Song metadata and length in ms; instrumental() is the alternate instrumental playing ("" for the chart's own) (`song() / song_len() / diff() / stage() / instrumental()`)
---@return any
function song_len() end

---@return any
function sound_volume() end

---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5 any
---@param arg6 any
---@param arg7? any
---@param arg8? any
---@return any
function spawn_atlas(arg1, arg2, arg3, arg4, arg5, arg6, arg7, arg8) end

--- Lock/unlock, hide, or reorder songs in Freeplay; choose view ('vslice'/'genesis'), style, background image, backing color, texts ('title', 'ost', 'hint', 'capsule:<song_id>', live 'rating:<song_id>[:<difficulty>]', 'card:1'..'card:3', 'instrumental'), and custom sprites (empty path removes) (`set_freeplay_locked(song_id, locked) / set_freeplay_order(song_id, priority) / set_story_level_order(level_id, priority) / set_freeplay_view(view) / set_freeplay_style(style_id) / set_freeplay_bg(path) / set_freeplay_backing_color(hex) / set_freeplay_hidden(song_id, hidden) / set_freeplay_text(slot, text) / spawn_freeplay_sprite(tag, path[, x, y[, scale[, z]]])`)
---@param arg1 any
---@param arg2 any
---@param arg3? any
---@param arg4? any
---@param arg5? any
---@param arg6? any
---@return any
function spawn_freeplay_sprite(arg1, arg2, arg3, arg4, arg5, arg6) end

---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5 any
---@param arg6 any
---@param arg7 any
---@return any
function spawn_hud_rect(arg1, arg2, arg3, arg4, arg5, arg6, arg7) end

---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5 any
---@return any
function spawn_hud_sprite(arg1, arg2, arg3, arg4, arg5) end

--- World and HUD dynamic text, optionally in coloured parts (`spawn_text(id, s, x, y, sz, hex) / spawn_hud_text(...) / set_text(id, s) / set_text_spans(id, [[s, hex], ...]) / text_style(id, sz, hex)`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5 any
---@param arg6 any
---@param arg7? any
---@param arg8? any
---@return any
function spawn_hud_text(arg1, arg2, arg3, arg4, arg5, arg6, arg7, arg8) end

--- A video file (path, or with .mp4/.mkv) as a 1280x720 prop centred on x, y, paused on its first frame; prop functions work on it; picture only (ffmpeg), held while the game is paused; on_video_end(e.id) when it ends (`spawn_video / spawn_hud_video(id, path, x, y, z) / resume_video(id) / pause_video(id) / seek_video(id, ms)`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5 any
---@return any
function spawn_hud_video(arg1, arg2, arg3, arg4, arg5) end

---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5 any
---@param arg6 any
---@param arg7 any
---@return any
function spawn_rect(arg1, arg2, arg3, arg4, arg5, arg6, arg7) end

---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5 any
---@param arg6 any
---@param arg7 any
---@return any
function spawn_rect_tl(arg1, arg2, arg3, arg4, arg5, arg6, arg7) end

--- Dynamic world/HUD props and velocity; `pixel` forces nearest sampling for spawn_sparrow / spawn_atlas (`spawn_sprite / spawn_sparrow(id, path, x, y, z, anims[, hud, pixel]) / prop_pos / prop_scroll / prop_flip / prop_z / prop_vel`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5 any
---@param arg6 any
---@param arg7? any
---@param arg8? any
---@return any
function spawn_sparrow(arg1, arg2, arg3, arg4, arg5, arg6, arg7, arg8) end

--- Dynamic world/HUD props and velocity; `pixel` forces nearest sampling for spawn_sparrow / spawn_atlas (`spawn_sprite / spawn_sparrow(id, path, x, y, z, anims[, hud, pixel]) / prop_pos / prop_scroll / prop_flip / prop_z / prop_vel`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5 any
---@return any
function spawn_sprite(arg1, arg2, arg3, arg4, arg5) end

---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5 any
---@return any
function spawn_sprite_tl(arg1, arg2, arg3, arg4, arg5) end

--- World and HUD dynamic text, optionally in coloured parts (`spawn_text(id, s, x, y, sz, hex) / spawn_hud_text(...) / set_text(id, s) / set_text_spans(id, [[s, hex], ...]) / text_style(id, sz, hex)`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5 any
---@param arg6 any
---@param arg7? any
---@param arg8? any
---@return any
function spawn_text(arg1, arg2, arg3, arg4, arg5, arg6, arg7, arg8) end

--- A video file (path, or with .mp4/.mkv) as a 1280x720 prop centred on x, y, paused on its first frame; prop functions work on it; picture only (ffmpeg), held while the game is paused; on_video_end(e.id) when it ends (`spawn_video / spawn_hud_video(id, path, x, y, z) / resume_video(id) / pause_video(id) / seek_video(id, ms)`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5 any
---@return any
function spawn_video(arg1, arg2, arg3, arg4, arg5) end

--- Strumline receptor animations, modchart and vwoosh (`lane_pos(l, x, y) / lane_home(l) / strum_anim(l, state) / splash(l) / strum_style(side, sc, sp) / vwoosh(side, in)`)
---@param arg1 any
---@return any
function splash(arg1) end

---@param arg1 any
---@return any
function splashes_vis(arg1) end

--- Song metadata and length in ms; instrumental() is the alternate instrumental playing ("" for the chart's own) (`song() / song_len() / diff() / stage() / instrumental()`)
---@return any
function stage() end

---@return any
function stage_zoom() end

--- Queue a cutscene timeline from gameplay/cutscenes/<id>.json or a map of the same shape; hooks on_cutscene_start/on_cutscene_step/on_cutscene_end/on_cutscene_skip (`start_cutscene(id | map) / skip_cutscene() / cutscene_id()`)
---@param arg1 any
---@return any
function start_cutscene(arg1) end

---@param arg1 any
---@return any
function start_dialogue(arg1) end

---@return any
function start_ms() end

---@param arg1 any
---@return any
function status(arg1) end

--- Conductor timing queries (`bpm() / time() / step() / beat() / beat_f()`)
---@return any
function step() end

---@return any
function step_f() end

---@return any
function step_ms() end

---@return any
function stop_cam() end

--- Tagged audio channel playback and control (`play_snd(tag, path[, vol, loop, pitch, start_ms]) / stop_snd(tag) / pause_snd(tag) / snd_vol(tag, v)`)
---@param arg1 any
---@return any
function stop_snd(arg1) end

--- Open screen (play, title, main_menu, story_menu, freeplay, options, credits) and Story Mode selection (`menu_state() / story_level() / story_diff()`)
---@return any
function story_diff() end

--- Open screen (play, title, main_menu, story_menu, freeplay, options, credits) and Story Mode selection (`menu_state() / story_level() / story_diff()`)
---@return any
function story_level() end

--- Story playlist queue inspection and mutation; cutscenes_enabled() is false with --skip-cutscenes (`story_mode() / set_story_mode(b) / playlist() / set_playlist(arr) / campaign_score() / cutscenes_enabled()`)
---@return any
function story_mode() end

--- Dynamically override a Story Mode week's song playlist, the names listed under TRACKS, title image, background hex color, display name, prop asset paths, selectable variations (cycled with Q/E), custom variation selector arrows, or custom variation nametags; story_variation() returns the selected variation (`set_story_level_songs(level_id, songs) / set_story_level_tracks(level_id, names) / set_story_level_title(level_id, path) / set_story_level_bg(level_id, hex) / set_story_level_name(level_id, name) / set_story_level_prop(level_id, index, asset_path) / set_story_level_variations(level_id, variations) / set_story_selector_arrows(level_id, atlas_path, idle_prefix, toggle_prefix) / set_story_variation_nametag(level_id, variation, asset_path, scale_x, scale_y, off_x, off_y) / story_variation()`)
---@return any
function story_variation() end

--- Strumline receptor animations, modchart and vwoosh (`lane_pos(l, x, y) / lane_home(l) / strum_anim(l, state) / splash(l) / strum_style(side, sc, sp) / vwoosh(side, in)`)
---@param arg1 any
---@param arg2 any
---@return any
function strum_anim(arg1, arg2) end

--- Receptor beat bop (amount 0.05 = +5%; 0 turns it off; ease = curve name, default quadOut) and hold notes drawn under the receptors (`strum_bop(side, amount[, every_beats, duration_beats, ease]) / holds_behind(side, behind)`)
---@param arg1 any
---@param arg2 any
---@param arg3? any
---@param arg4? any
---@param arg5? any
---@return any
function strum_bop(arg1, arg2, arg3, arg4, arg5) end

--- Strumline receptor animations, modchart and vwoosh (`lane_pos(l, x, y) / lane_home(l) / strum_anim(l, state) / splash(l) / strum_style(side, sc, sp) / vwoosh(side, in)`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@return any
function strum_style(arg1, arg2, arg3) end

---@param arg1 any
---@param arg2 any
---@return any
function strum_visible(arg1, arg2) end

--- Timed SRT/LRC/Enhanced-LRC subtitles & customizable lyric animations on the HUD (`subtitle_srt(path[, sync]) / subtitle_lrc(path[, sync]) / subtitle_load(path) / subtitle_config(map) / subtitle_style(tpl[, hl]) / subtitle_colors(act, inact) / subtitle_reset_config() / subtitle_clear()`)
---@return any
function subtitle_clear() end

--- Timed SRT/LRC/Enhanced-LRC subtitles & customizable lyric animations on the HUD (`subtitle_srt(path[, sync]) / subtitle_lrc(path[, sync]) / subtitle_load(path) / subtitle_config(map) / subtitle_style(tpl[, hl]) / subtitle_colors(act, inact) / subtitle_reset_config() / subtitle_clear()`)
---@param arg1 any
---@param arg2 any
---@return any
function subtitle_colors(arg1, arg2) end

--- Timed SRT/LRC/Enhanced-LRC subtitles & customizable lyric animations on the HUD (`subtitle_srt(path[, sync]) / subtitle_lrc(path[, sync]) / subtitle_load(path) / subtitle_config(map) / subtitle_style(tpl[, hl]) / subtitle_colors(act, inact) / subtitle_reset_config() / subtitle_clear()`)
---@param arg1 any
---@return any
function subtitle_config(arg1) end

--- Timed SRT/LRC/Enhanced-LRC subtitles & customizable lyric animations on the HUD (`subtitle_srt(path[, sync]) / subtitle_lrc(path[, sync]) / subtitle_load(path) / subtitle_config(map) / subtitle_style(tpl[, hl]) / subtitle_colors(act, inact) / subtitle_reset_config() / subtitle_clear()`)
---@param arg1 any
---@param arg2? any
---@return any
function subtitle_load(arg1, arg2) end

--- Timed SRT/LRC/Enhanced-LRC subtitles & customizable lyric animations on the HUD (`subtitle_srt(path[, sync]) / subtitle_lrc(path[, sync]) / subtitle_load(path) / subtitle_config(map) / subtitle_style(tpl[, hl]) / subtitle_colors(act, inact) / subtitle_reset_config() / subtitle_clear()`)
---@param arg1 any
---@param arg2? any
---@return any
function subtitle_lrc(arg1, arg2) end

--- Timed SRT/LRC/Enhanced-LRC subtitles & customizable lyric animations on the HUD (`subtitle_srt(path[, sync]) / subtitle_lrc(path[, sync]) / subtitle_load(path) / subtitle_config(map) / subtitle_style(tpl[, hl]) / subtitle_colors(act, inact) / subtitle_reset_config() / subtitle_clear()`)
---@return any
function subtitle_reset_config() end

--- Timed SRT/LRC/Enhanced-LRC subtitles & customizable lyric animations on the HUD (`subtitle_srt(path[, sync]) / subtitle_lrc(path[, sync]) / subtitle_load(path) / subtitle_config(map) / subtitle_style(tpl[, hl]) / subtitle_colors(act, inact) / subtitle_reset_config() / subtitle_clear()`)
---@param arg1 any
---@param arg2? any
---@return any
function subtitle_srt(arg1, arg2) end

--- Timed SRT/LRC/Enhanced-LRC subtitles & customizable lyric animations on the HUD (`subtitle_srt(path[, sync]) / subtitle_lrc(path[, sync]) / subtitle_load(path) / subtitle_config(map) / subtitle_style(tpl[, hl]) / subtitle_colors(act, inact) / subtitle_reset_config() / subtitle_clear()`)
---@param arg1 any
---@param arg2? any
---@return any
function subtitle_style(arg1, arg2) end

--- Character animations, transform and runtime swap (`play_anim(t, name[, force]) / play_anim_frame(t, name, frame[, force]) / dance(t[, force]) / char_pos(t) / char_flip(t, x, y) / swap_char(role, id)`)
---@param arg1 any
---@param arg2 any
---@return any
function swap_char(arg1, arg2) end

--- Swap the active stage at runtime, keeping dynamic script props and updating character slots/zoom (`swap_stage(stage_id)`)
---@param arg1 any
---@return any
function swap_stage(arg1) end

---@param arg1 any
---@return any
function swap_strums(arg1) end

---@param arg1 any
---@param arg2 any
---@return any
function text_font(arg1, arg2) end

--- World and HUD dynamic text, optionally in coloured parts (`spawn_text(id, s, x, y, sz, hex) / spawn_hud_text(...) / set_text(id, s) / set_text_spans(id, [[s, hex], ...]) / text_style(id, sz, hex)`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4? any
---@return any
function text_style(arg1, arg2, arg3, arg4) end

--- Conductor timing queries (`bpm() / time() / step() / beat() / beat_f()`)
---@return any
function time() end

--- Mod-sandboxed VFS and JSON utilities (`file_exists(p) / dir_exists(p) / ls(p) / read_file(p) / read_merged(p) / from_json(s) / to_json(v)`)
---@param arg1 any
---@return any
function to_json(arg1) end

---@param arg1 any
---@param arg2 any
---@return any
function trigger_event(arg1, arg2) end

--- Property tweens and scheduled callbacks (`tween(target, prop, to, s, ease[, done_fn]) / after(s, fn[, arg]) / every(s, fn, n[, arg])`)
---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5? any
---@param arg6? any
---@return any
function tween(arg1, arg2, arg3, arg4, arg5, arg6) end

---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5? any
---@return any
function tween_lane(arg1, arg2, arg3, arg4, arg5) end

---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4 any
---@param arg5 any
---@param arg6? any
---@return any
function tween_prop(arg1, arg2, arg3, arg4, arg5, arg6) end

---@param arg1 any
---@param arg2 any
---@param arg3 any
---@param arg4? any
---@return any
function tween_scroll_speed(arg1, arg2, arg3, arg4) end

--- osu!mania / Quaver / V-Slice variable scroll velocity timeline & teleports (`scroll_vel([side]) / set_scroll_vel(v[, side]) / add_scroll_vel(ms, v[, opts]) / tween_scroll_vel(v, s[, ease, side]) / set_scroll_velocities(list[, side]) / scroll_teleport(d[, ms, side]) / scroll_pos([ms, side]) / clear_scroll_vel([side])`)
---@param arg1 any
---@param arg2 any
---@param arg3? any
---@param arg4? any
---@return any
function tween_scroll_vel(arg1, arg2, arg3, arg4) end

---@return any
function variation() end

--- Rumble the active controller (haptics preference "All" only) (`vibrate(s[, amplitude])`)
---@param arg1 any
---@param arg2? any
---@return any
function vibrate(arg1, arg2) end

---@param arg1 any
---@return any
function vocals_vol(arg1) end

--- Strumline receptor animations, modchart and vwoosh (`lane_pos(l, x, y) / lane_home(l) / strum_anim(l, state) / splash(l) / strum_style(side, sc, sp) / vwoosh(side, in)`)
---@param arg1 any
---@param arg2 any
---@return any
function vwoosh(arg1, arg2) end

--- Log runtime message (`log(msg) / warn(msg) / err(msg)`)
---@param arg1 any
---@return any
function warn(arg1) end

--- Story difficulty images, menu watermarks and main menu backgrounds (menu screens only) (`set_story_diff_image([level, diff,] path) / watermark_text([side]) / set_watermark_text([side,] text) / set_menu_bg(path[, scale]) / set_menu_flash_bg(path[, scale])`)
---@param arg1? any
---@return any
function watermark_text(arg1) end

--- Camera zoom, pan, follow target, target offset and reset (`cam_zoom() / set_zoom(z) / zoom(z, s, ease) / pan_cam(x, y, s, ease) / cam_follow() / set_cam_follow(x, y) / cam_target_offset() / set_cam_target_offset(x, y) / reset_cam()`)
---@param arg1 any
---@param arg2 any
---@param arg3? any
---@return any
function zoom(arg1, arg2, arg3) end

