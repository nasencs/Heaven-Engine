use std::collections::BTreeMap;
use std::fmt::Write as _;

use serde::Serialize;

use super::bindings::collect_api_entries;

#[derive(Debug, Clone, Copy, Serialize)]
pub struct ScriptApiDoc {
    pub name: &'static str,
    pub signature: &'static str,
    pub category: &'static str,
    pub summary: &'static str,
}

/// Cross-backend catalog entry type alias used for ABI documentation and verification.
pub type ScriptApiCatalogEntry = ScriptApiDoc;

/// Authoritative API catalog shared across backends (Rhai today; Lua/Wasm in the future).
pub const SCRIPT_API_CATALOG: &[ScriptApiDoc] = &[
    ScriptApiDoc {
        name: "log",
        signature: "log(msg) / warn(msg) / err(msg)",
        category: "debug",
        summary: "Log runtime message",
    },
    ScriptApiDoc {
        name: "song",
        signature: "song() / song_len() / diff() / stage() / instrumental()",
        category: "song",
        summary: "Song metadata and length in ms; instrumental() is the alternate instrumental playing (\"\" for the chart's own)",
    },
    ScriptApiDoc {
        name: "bpm",
        signature: "bpm() / time() / step() / beat() / beat_f()",
        category: "song",
        summary: "Conductor timing queries",
    },
    ScriptApiDoc {
        name: "scroll_sv",
        signature: "scroll_vel([side]) / set_scroll_vel(v[, side]) / add_scroll_vel(ms, v[, opts]) / tween_scroll_vel(v, s[, ease, side]) / set_scroll_velocities(list[, side]) / scroll_teleport(d[, ms, side]) / scroll_pos([ms, side]) / clear_scroll_vel([side])",
        category: "notes",
        summary: "osu!mania / Quaver / V-Slice variable scroll velocity timeline & teleports",
    },
    ScriptApiDoc {
        name: "emit",
        signature: "emit(name) / emit(name, val)",
        category: "events",
        summary: "Dispatch HookKind::Custom(name) across scripts",
    },
    ScriptApiDoc {
        name: "hp",
        signature: "hp() / set_hp(v) / add_hp(d)",
        category: "gameplay",
        summary: "Health control",
    },
    ScriptApiDoc {
        name: "score",
        signature: "score() / set_score(v) / add_score(d)",
        category: "gameplay",
        summary: "Score control",
    },
    ScriptApiDoc {
        name: "tallies",
        signature: "combo() / sicks() / goods() / bads() / shits() / misses() / acc() / rank()",
        category: "gameplay",
        summary: "Rating counters and accuracy",
    },
    ScriptApiDoc {
        name: "rules",
        signature: "set_practice(b) / set_ghost_tap(b) / set_cutscene(b) / set_can_pause(b) / lock_keys(b)",
        category: "gameplay",
        summary: "Gameplay and pause mode flags",
    },
    ScriptApiDoc {
        name: "flow",
        signature: "end_song() / restart_song() / pause_song() / resume_song() / seek(ms) / countdown(act) / load_song(id[, difficulty[, variation[, instrumental]]]) / exit_song([menu])",
        category: "gameplay",
        summary: "Song transport, countdown, playlist transitions (load_song also starts a song from the menus, with an alternate instrumental) and leaving for a menu (main, story, freeplay)",
    },
    ScriptApiDoc {
        name: "pause_screen",
        signature: "set_pause_music_suffix(suffix) / add_pause_credit(text)",
        category: "gameplay",
        summary: "Pause music breakfast<suffix> (V-Slice PauseSubState.musicSuffix) and extra credit lines under the artist",
    },
    ScriptApiDoc {
        name: "playlist",
        signature: "story_mode() / set_story_mode(b) / playlist() / set_playlist(arr) / campaign_score() / cutscenes_enabled()",
        category: "gameplay",
        summary: "Story playlist queue inspection and mutation; cutscenes_enabled() is false with --skip-cutscenes",
    },
    ScriptApiDoc {
        name: "cam",
        signature: "cam_zoom() / set_zoom(z) / zoom(z, s, ease) / pan_cam(x, y, s, ease) / cam_follow() / set_cam_follow(x, y) / cam_target_offset() / set_cam_target_offset(x, y) / reset_cam()",
        category: "camera",
        summary: "Camera zoom, pan, follow target, target offset and reset",
    },
    ScriptApiDoc {
        name: "hud_cam",
        signature: "hud_zoom() / default_hud_zoom() / set_default_hud_zoom(z) / hud_angle() / set_hud_angle(deg) / hud_pos() / set_hud_pos(x, y) / fade(hex, s, in, hud) / flash(hex, s)",
        category: "hud",
        summary: "HUD camera zoom it settles to, angle, screen offset (tween props hud_x / hud_y / default_hud_zoom), flash and fades",
    },
    ScriptApiDoc {
        name: "icons",
        signature: "bar_colors(opp, ply) / set_icon(side, id) / icon_scale(side, s) / icon_bop(side, on)",
        category: "hud",
        summary: "Health bar colors and icon state",
    },
    ScriptApiDoc {
        name: "hud_elements",
        signature: "hud_element_visible(name) / hud_element_visible(name, b) / hud_element_alpha(name) / set_hud_element_alpha(name, alpha[, s, ease])",
        category: "hud",
        summary: "Show, hide or fade one HUD element: healthBar, healthBarBG, scoreText, iconP1, iconP2, comboPopUps (no alpha)",
    },
    ScriptApiDoc {
        name: "noteskins",
        signature: "noteskin(side) / set_noteskin(side, id) / popup_skin() / set_popup_skin(id) / preload_noteskin(id | [ids])",
        category: "notes",
        summary: "Swap or preload a strumline's noteskin or the popup graphics at runtime",
    },
    ScriptApiDoc {
        name: "menu_state",
        signature: "menu_state() / story_level() / story_diff()",
        category: "menus",
        summary: "Open screen (play, title, main_menu, story_menu, freeplay, options, credits) and Story Mode selection",
    },
    ScriptApiDoc {
        name: "menu_look",
        signature: "set_story_diff_image([level, diff,] path) / watermark_text([side]) / set_watermark_text([side,] text) / set_menu_bg(path[, scale]) / set_menu_flash_bg(path[, scale])",
        category: "menus",
        summary: "Story difficulty images, menu watermarks and main menu backgrounds (menu screens only)",
    },
    ScriptApiDoc {
        name: "results",
        signature: "set_sticker_pack(id) / set_results_character(id) / skip_results([skip])",
        category: "menus",
        summary: "Results screen: sticker pack of the exit transition, playable character, or skip it",
    },
    ScriptApiDoc {
        name: "popups",
        signature: "popup(judge, combo) / popups_vis(b) / popups_off(x, y)",
        category: "hud",
        summary: "Judgement and combo popup control; popup() also shows any image the popup skin names in ui.judgments",
    },
    ScriptApiDoc {
        name: "char",
        signature: "play_anim(t, name[, force]) / play_anim_frame(t, name, frame[, force]) / dance(t[, force]) / char_pos(t) / char_flip(t, x, y) / swap_char(role, id)",
        category: "character",
        summary: "Character animations, transform and runtime swap",
    },
    ScriptApiDoc {
        name: "char_dance",
        signature: "set_idle_suffix(t, suffix) / set_dance_alternate(t, alternate | nil) / pause_anim(t) / resume_anim(t)",
        category: "character",
        summary: "Dance animation suffix without touching sing animations (V-Slice idleSuffix), danceLeft/danceRight alternation (shouldAlternate; nil picks it from the animations), and holding a character's or prop's animation on its frame until resumed or another plays",
    },
    ScriptApiDoc {
        name: "preload_char",
        signature: "preload_char(id) / preload_char([ids])",
        category: "character",
        summary: "Load characters ahead of time so swap_char/char_spawn do not hitch mid-song",
    },
    ScriptApiDoc {
        name: "notes",
        signature: "notes() / add_note(t, dir, len, kind[, params]) / kill_note(id) / set_note(id, map)",
        category: "notes",
        summary: "Active note inspection and mutation (set_note fields: time, dir, len, kind, scoreable, alpha); params are the note's V-Slice parameters by name",
    },
    ScriptApiDoc {
        name: "strums",
        signature: "lane_pos(l, x, y) / lane_home(l) / strum_anim(l, state) / splash(l) / strum_style(side, sc, sp) / vwoosh(side, in)",
        category: "notes",
        summary: "Strumline receptor animations, modchart and vwoosh",
    },
    ScriptApiDoc {
        name: "modchart",
        signature: "set_mod(name, v[, target]) / ease_mod(name, v, beats, ease[, target]) / set_mod_at(beat, name, v[, target]) / ease_mod_at(beat, name, v, beats, ease[, target]) / get_mod(name[, target]) / clear_mods([target])",
        category: "notes",
        summary: "StepMania-style modifiers (drunk, tipsy, reverse, rotate_x, stealth, ...) on a beat timeline; target = \"both\", \"player\", \"opponent\" or lane 0-7 (lane targets add to the side value)",
    },
    ScriptApiDoc {
        name: "props",
        signature: "spawn_sprite / spawn_sparrow(id, path, x, y, z, anims[, hud, pixel]) / prop_pos / prop_scroll / prop_flip / prop_z / prop_vel",
        category: "props",
        summary: "Dynamic world/HUD props and velocity; `pixel` forces nearest sampling for spawn_sparrow / spawn_atlas",
    },
    ScriptApiDoc {
        name: "video_props",
        signature: "spawn_video / spawn_hud_video(id, path, x, y, z) / resume_video(id) / pause_video(id) / seek_video(id, ms)",
        category: "props",
        summary: "A video file (path, or with .mp4/.mkv) as a 1280x720 prop centred on x, y, paused on its first frame; prop functions work on it; picture only (ffmpeg), held while the game is paused; on_video_end(e.id) when it ends",
    },
    ScriptApiDoc {
        name: "prop_idle_suffix",
        signature: "prop_idle_suffix(id, suffix)",
        category: "props",
        summary: "Bopper idle suffix of a prop (V-Slice idleSuffix): beat dances play idle<suffix> / danceLeft<suffix> / danceRight<suffix>",
    },
    ScriptApiDoc {
        name: "spawn_text",
        signature: "spawn_text(id, s, x, y, sz, hex) / spawn_hud_text(...) / set_text(id, s) / set_text_spans(id, [[s, hex], ...]) / text_style(id, sz, hex)",
        category: "text",
        summary: "World and HUD dynamic text, optionally in coloured parts",
    },
    ScriptApiDoc {
        name: "subtitles",
        signature: "subtitle_srt(path[, sync]) / subtitle_lrc(path[, sync]) / subtitle_load(path) / subtitle_config(map) / subtitle_style(tpl[, hl]) / subtitle_colors(act, inact) / subtitle_reset_config() / subtitle_clear()",
        category: "text",
        summary: "Timed SRT/LRC/Enhanced-LRC subtitles & customizable lyric animations on the HUD",
    },
    ScriptApiDoc {
        name: "tween",
        signature: "tween(target, prop, to, s, ease[, done_fn]) / after(s, fn[, arg]) / every(s, fn, n[, arg])",
        category: "tween",
        summary: "Property tweens and scheduled callbacks",
    },
    ScriptApiDoc {
        name: "audio",
        signature: "play_snd(tag, path[, vol, loop, pitch, start_ms]) / stop_snd(tag) / pause_snd(tag) / snd_vol(tag, v)",
        category: "audio",
        summary: "Tagged audio channel playback and control",
    },
    ScriptApiDoc {
        name: "vibrate",
        signature: "vibrate(s[, amplitude])",
        category: "input",
        summary: "Rumble the active controller (haptics preference \"All\" only)",
    },
    ScriptApiDoc {
        name: "char_attach",
        signature: "char_attach_atlas(t, id, symbol, path[, hide_placeholder]) / char_attach_frame(t, id, frame) / char_attach_pose(t, id, x, y, angle[, scale | sx, sy]) / char_attach_style(t, id, flip_x, alpha) / char_attach_vis(t, id, b)",
        category: "character",
        summary: "Animate atlases drawn inside a character's symbol (lip-sync, tails): frame, pose and scale about the centre, style, visibility; hide_placeholder hides what the symbol draws itself",
    },
    ScriptApiDoc {
        name: "audio_fx",
        signature: "fx_add(target, name, kind) / fx_set(name, param, v) / fx_tween(name, param, v, beats[, ease]) / fx_bypass(name, on) / fx_remove(name) / fx_clear(target) / audio_pan(target, pan) / bus_create(name) / bus_volume(name, v) / snd_bus(tag, bus)",
        category: "audio",
        summary: "Native effects on buses (master, music, sfx, ui, named), song stems (stem:inst/player/opponent/spectator/shared) and script sounds (snd:<tag>); kinds: lowpass, highpass, bandpass, notch, peak, lowshelf, highshelf, delay, reverb, drive, bitcrush, gain, limiter, script:<id> for effects/<id>.rhai|.lua (fn process(buf, p) per block on its own thread, ~48 ms delay hidden on stems), or wasm:<id> for effects/<id>.wasm (WebAssembly on the audio thread, no delay, instruction budget, params in effects/<id>.json); pan -1..1; tweens in beats on the song clock",
    },
    ScriptApiDoc {
        name: "audio_analysis",
        signature: "audio_bands(src, count[, min_hz, max_hz]) / audio_level(src) / audio_bars(src, count[, db_range, max_step_per_s])",
        category: "audio",
        summary: "Visualizer data (gameplay only) from a bus or a stem (stem:inst/player/opponent/spectator/shared), as heard now: log-spaced band levels (default 30-16000 Hz, up to 128) or the overall level, 0..1 on a -60..0 dBFS scale with instant rise and ~0.12 s fall; or FNF speaker bars (up to 32, 1/16 steps over db_range dB, default 40, moving at most max_step_per_s, default 6); unknown sources read as silence",
    },
    ScriptApiDoc {
        name: "input",
        signature: "key_down(k) / key_hit(k) / ctrl_down(c) / ctrl_hit(c) / screen_size() / screenshot([name])",
        category: "input",
        summary: "Keyboard, control, window and capture API; key_down/key_hit/key_up also take an array of key names (true if any matches), such as a mod_pref_key binding",
    },
    ScriptApiDoc {
        name: "vfs",
        signature: "file_exists(p) / dir_exists(p) / ls(p) / read_file(p) / read_merged(p) / from_json(s) / to_json(v)",
        category: "vfs",
        summary: "Mod-sandboxed VFS and JSON utilities",
    },
    ScriptApiDoc {
        name: "store",
        signature: "save_get(k) / save_set(k, v) / save_del(k) / save_keys() / save_flush() / global_set(k, v)",
        category: "store",
        summary: "Persistent mod-scoped key-value store",
    },
    ScriptApiDoc {
        name: "preferences",
        signature: "pref(k) / pref_saved(k) / pref_override(k, v) / pref_set(k, v[, save]) / pref_clear_override(k) / mod_pref_register(k, def) / mod_pref_key(k, label, desc, default) / mod_pref(k) / mod_pref_set(k, v[, save])",
        category: "preferences",
        summary: "V-Slice user preferences, session overrides, and mod custom settings; mod_pref_key declares a key binding (a key name or [primary, alternate]) the player rebinds under Options > Controls, read back as a two-name array for key_hit",
    },
    ScriptApiDoc {
        name: "math",
        signature: "lerp(a, b, t) / clamp(v, lo, hi) / remap(...) / sin_beat(m, a) / cos_beat(m, a) / rand()",
        category: "math",
        summary: "Interpolation, beat math and RNG",
    },
    ScriptApiDoc {
        name: "start_cutscene",
        signature: "start_cutscene(id | map) / skip_cutscene() / cutscene_id()",
        category: "cutscene",
        summary: "Queue a cutscene timeline from gameplay/cutscenes/<id>.json or a map of the same shape; hooks on_cutscene_start/on_cutscene_step/on_cutscene_end/on_cutscene_skip",
    },
    ScriptApiDoc {
        name: "set_shader",
        signature: "set_shader(t, path) / set_shader_val(t, k, v) / set_shader_vec(...) / set_shader_tex(t, path) / set_blend(t, m) / clear_shader(t) / copy_shader(from, to)",
        category: "shader",
        summary: "Custom WGSL/WESL or OpenFL GLSL (.frag) shaders, blend modes and presets; GLSL uniforms are set by name with set_shader_val/set_shader_vec; copy_shader gives a target the built-in shader another has now",
    },
    ScriptApiDoc {
        name: "sprite_filters",
        signature: "set_grayscale(t[, amount]) / set_hsv(t, hue, sat, val) / set_mosaic(t, w[, h]) / set_gaussian_blur(t[, amount]) / set_inverse_dots(t[, amount])",
        category: "shader",
        summary: "Grayscale, HSV, mosaic, gaussian blur and inverse-dots sprite filters",
    },
    ScriptApiDoc {
        name: "judgements",
        signature: "set_judgements([#{name, window, base, health, score, combo_break, splash}, ...]) / reset_judgements() / judgement_count(name)",
        category: "gameplay",
        summary: "Any number of hit windows (ms, tightest wins; the widest is the hit window, any width), each counted as a V-Slice base tier, also with osu!lazer scoring; skin ui.judgments.<name> gives its popup",
    },
    ScriptApiDoc {
        name: "set_rank_name",
        signature: "set_rank_name(rank[, label])",
        category: "hud",
        summary: "Score-line label of a clear rank (marvelous, perfect, excellent, great, good, loss); no label restores the default",
    },
    ScriptApiDoc {
        name: "grades",
        signature: "set_grades([#{name, accuracy, clear}, ...][, none]) / set_clear_types([#{name, only, max_breaks}, ...][, none]) / grade() / clear_type()",
        category: "hud",
        summary: "Ordered grade and clear-type rules (first match wins; `none` before the first judged note); grades replace the score-line rank",
    },
    ScriptApiDoc {
        name: "hud_bop",
        signature: "set_hud_bop(amount) / reset_hud_bop() / botplay_text_pos(x, y[, align])",
        category: "hud",
        summary: "HUD zoom per camera bop (0 = off; kept over retries and chart bop events) and the botplay text position",
    },
    ScriptApiDoc {
        name: "popup_style",
        signature: "popup_style(\"classic\" | \"pulse\" | #{mode, x, y, scale, duration, hide, combo_y, combo_spacing, ease})",
        category: "hud",
        summary: "Judgement popups: V-Slice falling popups, or one popup at a fixed screen point that pulses and hides",
    },
    ScriptApiDoc {
        name: "strum_bop",
        signature: "strum_bop(side, amount[, every_beats, duration_beats, ease]) / holds_behind(side, behind)",
        category: "notes",
        summary: "Receptor beat bop (amount 0.05 = +5%; 0 turns it off; ease = curve name, default quadOut) and hold notes drawn under the receptors",
    },
    ScriptApiDoc {
        name: "discord_rpc",
        signature: "set_discord_presence(details[, state, large_image, large_text, small_image, small_text]) / clear_discord_presence()",
        category: "system",
        summary: "Override or restore Discord Rich Presence from menu or gameplay scripts",
    },
    ScriptApiDoc {
        name: "cam_shader",
        signature: "set_cam_shader(cam, path) / set_cam_shader_val(cam, key, v) / set_cam_shader_vec(cam, key, x, y[, z, w]) / clear_cam_shader([cam])",
        category: "shader",
        summary: "Fullscreen WGSL/WESL or OpenFL GLSL (.frag) post-process shaders on game, hud, overlay, or named sub-cameras",
    },
    ScriptApiDoc {
        name: "sub_camera",
        signature: "create_cam(id, x, y, w, h[, zoom, layer, order]) / set_cam_viewport(id, x, y, w, h) / set_cam_pos_id(id, x, y) / set_cam_zoom_id(id, zoom) / set_cam_angle_id(id, deg) / destroy_cam(id)",
        category: "camera",
        summary: "Dynamic secondary / picture-in-picture cameras with logical 1280x720 viewports",
    },
    ScriptApiDoc {
        name: "set_atlas_symbol_frame",
        signature: "set_atlas_symbol_frame(target, symbol, frame)",
        category: "character",
        summary: "Override the displayed frame of a named symbol inside a character's Adobe Animate atlas (frame < 0 clears)",
    },
    ScriptApiDoc {
        name: "swap_stage",
        signature: "swap_stage(stage_id)",
        category: "stage",
        summary: "Swap the active stage at runtime, keeping dynamic script props and updating character slots/zoom",
    },
    ScriptApiDoc {
        name: "gameover_config",
        signature: "set_gameover_suffix(music[, sfx[, anim]]) / set_gameover_music(music[, confirm]) / set_gameover_sound(sfx) / set_gameover_quote(path[, subtitles[, delay_s]]) / set_gameover_char(char_id) / set_gameover_bg(hex) / set_gameover_flash(hex[, dur]) / set_gameover_can_exit(bool) / set_gameover_can_retry(bool) / set_gameover_follow(bool)",
        category: "gameplay",
        summary: "Customize the Game Over screen: music/loss-sound/animation suffixes, explicit audio, a one-death quote with optional subtitles and delay, a replacement character, background color, flash, whether the player can exit or retry, and whether the screen or scripts move the camera; on_game_over_confirm picks the confirm animation (e.anim) and fade delay (e.delay) or cancels the retry",
    },
    ScriptApiDoc {
        name: "set_strum_alpha",
        signature: "set_strum_alpha(side, alpha)",
        category: "notes",
        summary: "Set continuous alpha (0..1) for all lanes of player, opponent, or both strumlines",
    },
    ScriptApiDoc {
        name: "freeplay_modding",
        signature: "set_freeplay_locked(song_id, locked) / set_freeplay_order(song_id, priority) / set_story_level_order(level_id, priority) / set_freeplay_view(view) / set_freeplay_style(style_id) / set_freeplay_bg(path) / set_freeplay_backing_color(hex) / set_freeplay_hidden(song_id, hidden) / set_freeplay_text(slot, text) / spawn_freeplay_sprite(tag, path[, x, y[, scale[, z]]])",
        category: "menu",
        summary: "Lock/unlock, hide, or reorder songs in Freeplay; choose view ('vslice'/'genesis'), style, background image, backing color, texts ('title', 'ost', 'hint', 'capsule:<song_id>', live 'rating:<song_id>[:<difficulty>]', 'card:1'..'card:3', 'instrumental'), and custom sprites (empty path removes)",
    },
    ScriptApiDoc {
        name: "progress",
        signature: "song_beaten(song[, difficulties[, variation]]) / level_beaten(level[, difficulties[, variation]])",
        category: "menu",
        summary: "V-Slice Save.hasBeatenSong / hasBeatenLevel: whether the save has a positive score on any of the difficulties (easy, normal and hard when nil or left out), in menus and songs",
    },
    ScriptApiDoc {
        name: "date",
        signature: "date()",
        category: "system",
        summary: "Local date and time: {year, month (1-12), day, hour, minute, second, weekday (0 = Sunday)}",
    },
    ScriptApiDoc {
        name: "title_modding",
        signature: "set_title_bg(path[, scale]) / add_intro_texts(pairs)",
        category: "menu",
        summary: "Override the title screen background image and append extra [line1, line2] intro text pairs",
    },
    ScriptApiDoc {
        name: "story_level_overrides",
        signature: "set_story_level_songs(level_id, songs) / set_story_level_tracks(level_id, names) / set_story_level_title(level_id, path) / set_story_level_bg(level_id, hex) / set_story_level_name(level_id, name) / set_story_level_prop(level_id, index, asset_path) / set_story_level_variations(level_id, variations) / set_story_selector_arrows(level_id, atlas_path, idle_prefix, toggle_prefix) / set_story_variation_nametag(level_id, variation, asset_path, scale_x, scale_y, off_x, off_y) / story_variation()",
        category: "menu",
        summary: "Dynamically override a Story Mode week's song playlist, the names listed under TRACKS, title image, background hex color, display name, prop asset paths, selectable variations (cycled with Q/E), custom variation selector arrows, or custom variation nametags; story_variation() returns the selected variation",
    },
    ScriptApiDoc {
        name: "prop_clip",
        signature: "set_prop_clip(id, x, y, w, h) / clear_prop_clip(id)",
        category: "stage",
        summary: "Crop a sprite prop to a pixel sub-rectangle without stretching (Bevy Sprite::rect); clear_prop_clip restores the full image",
    },
];

/// Generates a Lua Language Server (`---@meta`) definition file covering every registered
/// scripting API function and canonical hook.
///
/// Regenerate `docs/heaven_api.lua` with `cargo run -- --dump-lua-defs:docs/heaven_api.lua`
/// whenever scripting bindings or [`SCRIPT_API_CATALOG`] change.
pub fn generate_lua_definitions() -> String {
    let mut out = String::with_capacity(16 * 1024);
    out.push_str(
        "---@meta\n\
         -- Heaven Engine Scripting API definitions for Lua Language Server (VS Code / LuaLS).\n\
         -- Auto-generated from `SCRIPT_API_CATALOG` and `collect_api_entries()`.\n\
         -- Regenerate with: `cargo run -- --dump-lua-defs:docs/heaven_api.lua`\n\
         --\n\
         -- Canonical naming convention (both Lua and Rhai):\n\
         --   - Functions: snake_case with explicit verbs (`play_anim`, `set_shader`, `set_discord_presence`).\n\
         --   - Hooks:     snake_case with `on_` prefix (`on_create`, `on_update`, `on_beat`, `on_opp_hit`, `on_event`).\n\n\
         ---@class HeavenEvent\n\
         ---@field elapsed? number Frame delta time in seconds (`on_update`, `on_menu_update`).\n\
         ---@field dt? number Alias of `elapsed`.\n\
         ---@field beat? integer Current song beat (`on_beat`).\n\
         ---@field step? integer Current song step (`on_step`).\n\
         ---@field measure? integer Current song measure (`on_measure`).\n\
         ---@field name? string Event name (`on_event`).\n\
         ---@field value? any Event payload (`on_event`).\n\
         ---@field lane? integer Note lane 0..3 (`on_hit`, `on_opp_hit`, `on_miss`).\n\
         ---@field dir? integer Alias of `lane`.\n\
         ---@field kind? string Note kind (`on_hit`, `on_opp_hit`, `on_miss`).\n\
         ---@field judgement? string Judgement name (`on_hit`).\n\
         ---@field params? table<string, any> V-Slice note parameters by name (`on_hit`, `on_opp_hit`, `on_miss`, `on_hold_drop`).\n\
         ---@field state? string Active menu screen (`on_state_change_end`, `on_menu_update`, `on_freeplay_*`).\n\
         ---@field level? string Story level id (`on_story_change`), or the one the Freeplay song is listed under (`on_freeplay_*`).\n\
         ---@field difficulty? string Selected difficulty (`on_story_change`, `on_state_change_end`, `on_freeplay_*`).\n\
         ---@field song? string Selected song id (`on_freeplay_select`, `on_freeplay_confirm`, `on_freeplay_close`).\n\
         ---@field variation? string Selected chart variation (`on_freeplay_select`, `on_freeplay_confirm`, `on_freeplay_close`).\n\
         ---@field character? string Active playable character id (`on_freeplay_*`).\n\
         ---@field random? boolean Whether the Random capsule is selected (`on_freeplay_select`, `on_freeplay_confirm`).\n\
         ---@field instrumentals? (string|table)[] Instrumentals to choose from: ids (`\"\"` the chart's own) or `{id, name}`; assign a new array (`on_freeplay_instrumentals`).\n\
         ---@field instrumental? string Alternate instrumental chosen, `\"\"` for the chart's own (`on_freeplay_confirm`).\n\n\
         -- ============================================================================\n\
         -- Canonical Hooks (implement any of these in your script)\n\
         -- ============================================================================\n\
         -- function on_create() end\n\
         -- function on_destroy() end\n\
         -- function on_update(e) end          -- e.elapsed (seconds)\n\
         -- function on_song_loaded() end\n\
         -- function on_song_start() end\n\
         -- function on_song_end() end\n\
         -- function on_beat(e) end            -- e.beat\n\
         -- function on_step(e) end            -- e.step\n\
         -- function on_measure(e) end         -- e.measure\n\
         -- function on_hit(e) end             -- e.lane, e.kind, e.judgement\n\
         -- function on_opp_hit(e) end         -- e.lane, e.kind\n\
         -- function on_miss(e) end            -- e.lane, e.kind\n\
         -- function on_ghost_miss(e) end\n\
         -- function on_hold_drop(e) end\n\
         -- function on_event(e) end           -- e.name, e.value\n\
         -- function on_pause() end\n\
         -- function on_resume() end\n\
         -- function on_game_over() end\n\
         -- function on_game_over_confirm(e) end -- cancelable; e.anim, e.delay (writable)\n\
         -- function on_retry() end\n\
         -- function on_video_end(e) end       -- e.id (spawn_video)\n\
         -- function on_state_change_end(e) end -- global menu scripts\n\
         -- function on_menu_update(e) end      -- global menu scripts\n\
         -- function on_story_change(e) end     -- global menu scripts\n\
         -- function on_freeplay_open(e) end    -- global menu scripts (e.character)\n\
         -- function on_freeplay_select(e) end  -- global menu scripts (e.song, e.difficulty, e.variation, e.character, e.random)\n\
         -- function on_freeplay_instrumentals(e) end -- global menu scripts (replace e.instrumentals)\n\
         -- function on_freeplay_confirm(e) end -- cancelable (return false or e.cancel()); e.instrumental\n\
         -- function on_freeplay_close(e) end   -- global menu scripts\n\n\
         -- ============================================================================\n\
         -- API Reference Overview (from SCRIPT_API_CATALOG)\n\
         -- ============================================================================\n",
    );

    for doc in SCRIPT_API_CATALOG {
        let _ = writeln!(
            out,
            "-- [{}] {}: {}",
            doc.category, doc.signature, doc.summary
        );
    }

    out.push_str(
        "\n-- ============================================================================\n\
         -- Global Functions (all registered runtime bindings)\n\
         -- ============================================================================\n\n",
    );

    // Collect every unique function name -> sorted arities + matching catalog doc if available.
    let mut by_name: BTreeMap<&'static str, Vec<usize>> = BTreeMap::new();
    for entry in collect_api_entries() {
        for &name in entry.names {
            let slot = by_name.entry(name).or_default();
            for &arity in entry.arities {
                if !slot.contains(&arity) {
                    slot.push(arity);
                }
            }
        }
    }

    for (name, mut arities) in by_name {
        arities.sort_unstable();
        let min_arity = arities.first().copied().unwrap_or(0);
        let max_arity = arities.last().copied().unwrap_or(0);

        if let Some(doc) = find_catalog_doc(name) {
            let _ = writeln!(out, "--- {} (`{}`)", doc.summary, doc.signature);
        }

        let mut params = Vec::with_capacity(max_arity);
        for idx in 1..=max_arity {
            let p = format!("arg{idx}");
            if idx > min_arity {
                let _ = writeln!(out, "---@param {p}? any");
            } else {
                let _ = writeln!(out, "---@param {p} any");
            }
            params.push(p);
        }
        let _ = writeln!(out, "---@return any");
        let _ = writeln!(out, "function {name}({}) end\n", params.join(", "));
    }

    out
}

fn find_catalog_doc(fn_name: &str) -> Option<&'static ScriptApiDoc> {
    SCRIPT_API_CATALOG.iter().find(|doc| {
        doc.name == fn_name
            || doc.signature.split('/').any(|part| {
                part.trim()
                    .split('(')
                    .next()
                    .is_some_and(|head| head.trim() == fn_name)
            })
    })
}
