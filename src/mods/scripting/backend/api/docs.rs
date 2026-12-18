use serde::Serialize;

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
        signature: "song() / song_len() / diff() / stage()",
        category: "song",
        summary: "Song metadata and length in ms",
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
        signature: "end_song() / restart_song() / pause_song() / resume_song() / seek(ms) / countdown(act) / load_song(id)",
        category: "gameplay",
        summary: "Song transport, countdown and playlist transitions",
    },
    ScriptApiDoc {
        name: "playlist",
        signature: "story_mode() / set_story_mode(b) / playlist() / set_playlist(arr) / campaign_score()",
        category: "gameplay",
        summary: "Story playlist queue inspection and mutation",
    },
    ScriptApiDoc {
        name: "cam",
        signature: "cam_zoom() / set_zoom(z) / zoom(z, s, ease) / pan_cam(x, y, s, ease) / cam_follow() / set_cam_follow(x, y) / cam_target_offset() / set_cam_target_offset(x, y) / reset_cam()",
        category: "camera",
        summary: "Camera zoom, pan, follow target, target offset and reset",
    },
    ScriptApiDoc {
        name: "hud_cam",
        signature: "hud_zoom() / hud_angle() / set_hud_angle(deg) / fade(hex, s, in, hud) / flash(hex, s)",
        category: "hud",
        summary: "HUD camera angle, flash and fades",
    },
    ScriptApiDoc {
        name: "icons",
        signature: "bar_colors(opp, ply) / set_icon(side, id) / icon_scale(side, s) / icon_bop(side, on)",
        category: "hud",
        summary: "Health bar colors and icon state",
    },
    ScriptApiDoc {
        name: "hud_elements",
        signature: "hud_element_visible(name) / hud_element_visible(name, b)",
        category: "hud",
        summary: "Show or hide one HUD element: healthBar, healthBarBG, scoreText, iconP1, iconP2, comboPopUps",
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
        summary: "Judgement and combo popup control",
    },
    ScriptApiDoc {
        name: "char",
        signature: "anim(t, name) / dance(t, force) / char_pos(t) / char_flip(t, x, y) / swap_char(role, id)",
        category: "character",
        summary: "Character animations, transform and runtime swap",
    },
    ScriptApiDoc {
        name: "preload_char",
        signature: "preload_char(id) / preload_char([ids])",
        category: "character",
        summary: "Load characters ahead of time so swap_char/char_spawn do not hitch mid-song",
    },
    ScriptApiDoc {
        name: "notes",
        signature: "notes() / add_note(t, dir, len, kind) / kill_note(id) / set_note(id, map)",
        category: "notes",
        summary: "Active note inspection and mutation",
    },
    ScriptApiDoc {
        name: "strums",
        signature: "lane_pos(l, x, y) / strum_anim(l, state) / splash(l) / strum_style(side, sc, sp) / vwoosh(side, in)",
        category: "notes",
        summary: "Strumline receptor animations, modchart and vwoosh",
    },
    ScriptApiDoc {
        name: "props",
        signature: "spawn_sprite / spawn_sparrow(id, path, x, y, z, anims[, hud, pixel]) / prop_pos / prop_scroll / prop_flip / prop_z / prop_vel",
        category: "props",
        summary: "Dynamic world/HUD props and velocity; `pixel` forces nearest sampling for spawn_sparrow / spawn_atlas",
    },
    ScriptApiDoc {
        name: "prop_idle_suffix",
        signature: "prop_idle_suffix(id, suffix)",
        category: "props",
        summary: "Bopper idle suffix of a prop (V-Slice idleSuffix): beat dances play idle<suffix> / danceLeft<suffix> / danceRight<suffix>",
    },
    ScriptApiDoc {
        name: "text",
        signature: "text(id, s, x, y, sz, hex) / hud_text(...) / set_text(id, s) / text_style(id, sz, hex)",
        category: "text",
        summary: "World and HUD dynamic text",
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
        signature: "play_snd(tag, path[, vol, loop, pitch]) / stop_snd(tag) / pause_snd(tag) / snd_vol(tag, v)",
        category: "audio",
        summary: "Tagged audio channel playback and control",
    },
    ScriptApiDoc {
        name: "audio_fx",
        signature: "fx_add(target, name, kind) / fx_set(name, param, v) / fx_tween(name, param, v, beats[, ease]) / fx_bypass(name, on) / fx_remove(name) / fx_clear(target) / audio_pan(target, pan) / bus_create(name) / bus_volume(name, v) / snd_bus(tag, bus)",
        category: "audio",
        summary: "Native effects on buses (master, music, sfx, ui, named), song stems (stem:inst/player/opponent/spectator/shared) and script sounds (snd:<tag>); kinds: lowpass, highpass, bandpass, notch, peak, lowshelf, highshelf, delay, reverb, drive, bitcrush, gain, limiter, or script:<id> for effects/<id>.rhai|.lua (fn process(buf, p) per block on its own thread, ~48 ms delay hidden on stems); pan -1..1; tweens in beats on the song clock",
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
        summary: "Keyboard, control, window and capture API",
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
        signature: "pref(k) / pref_saved(k) / pref_override(k, v) / pref_set(k, v[, save]) / pref_clear_override(k) / mod_pref_register(k, def) / mod_pref(k) / mod_pref_set(k, v[, save])",
        category: "preferences",
        summary: "V-Slice user preferences, session overrides, and mod custom settings",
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
        summary: "Queue a cutscene timeline from gameplay/cutscenes/<id>.json or a map of the same shape; hooks cutscene_start/step/end/skip",
    },
    ScriptApiDoc {
        name: "shader",
        signature: "shader(t, path) / shader_val(t, k, v) / shader_vec(...) / blend(t, m) / clear_shader(t)",
        category: "shader",
        summary: "Custom WGSL/WESL or OpenFL GLSL (.frag) shaders, blend modes and presets; GLSL uniforms are set by name with shader_val/shader_vec",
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
        summary: "Override or restore Discord Rich Presence from menu or gameplay scripts (aliases: discord_rpc, reset_discord_presence)",
    },
];
