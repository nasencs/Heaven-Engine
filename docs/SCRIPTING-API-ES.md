# Guía de la API de Scripting de Heaven Engine (Español)

> Prefer reading in English? Check out [docs/SCRIPTING-API.md](SCRIPTING-API.md).

¡Bienvenido! En Heaven Engine puedes escribir scripts para tus mods en **Rhai** (Rust puro, aislado y fácil de escribir bien) o en **Lua** (LuaJIT, súper familiar si vienes de Psych Engine, y varias veces más rápido cuando un script hace mucho cálculo o bucles grandes; si casi solo llama al motor, los dos cuestan más o menos lo mismo). Ambos lenguajes comparten **exactamente la misma API**: cada función y cada hook funciona igual en los dos.

## Arranque rápido

1. Elige un lenguaje de scripting para tu mod en `mod.toml`:
   ```toml
   id = "mi-mod"
   title = "Mi Mod"
   scripting = "lua" # o "rhai"
   ```
2. Coloca tus scripts en la carpeta correspondiente dentro del mod:
   - `scripts/` — scripts globales (corren en todas las canciones; si definen hooks de menú, también corren en los menús).
   - `scripts/songs/<song-id>/` o `songs/<song-id>/` — scripts solo para una canción.
   - `scripts/stages/<stage-id>/`, `scripts/characters/<char-id>/`, `scripts/events/<nombre>/`, `scripts/notekinds/<tipo>/` — scripts con alcance específico.
3. **Autocompletado en VS Code para Lua:** añade [docs/heaven_api.lua](heaven_api.lua) a tu proyecto (o configura `workspace.library` en Lua Language Server apuntando a `docs/`) para tener sugerencias y documentación al escribir.

### Buenos hábitos (te ahorran dolores de cabeza)
- **Una sola API canónica (sin aliases heredados):** las funciones usan `snake_case` con verbos explícitos (`play_anim`, `set_shader`, `spawn_text`, `set_discord_presence`) y los hooks usan `snake_case` con prefijo `on_` (`on_create`, `on_update`, `on_beat`, `on_opp_hit`, `on_event`).
- **En Rhai, guarda el estado persistente en `this`**: inicialízalo en `on_create` (`this.t = 0.0;`) y llama a las funciones auxiliares que lo necesiten como `this.helper()`. Un `let` al principio del archivo solo se ve dentro de los propios hooks; una función auxiliar que lo use falla con "Variable not found". Sumar un número a un campo que nunca inicializaste (`()`) da error de tipos.
- **Los scripts descontrolados se detienen:** un hook o callback puede ejecutar hasta 1 millón de operaciones en Rhai o 250 ms en Lua (el tiempo esperando al motor no cuenta); al superarlo falla con un error en pantalla en vez de congelar el juego.
- **Números en Rhai:** las funciones de la API aceptan enteros (`640`) y decimales (`640.0`) por igual.
- **Unidades:** el tiempo de la canción va en **milisegundos (`ms`)**, las duraciones de tweens/timers en **segundos (`s`)** (salvo `fx_tween`, que va en **beats**).
- **Errores en pantalla:** los errores de script (en las canciones) y los archivos del juego que no se pudieron cargar (en todas las pantallas, con el mod al que pertenecen, o "not in the game or any mod" si ninguna capa tiene esa ruta) aparecen en el recuadro naranja de la esquina superior izquierda. Retroceso lo oculta y Shift+S abre el registro completo. Si el chart de una canción no se puede cargar, el juego se detiene con un informe "Missing game files".
- **Replays:** al terminar una canción se graban las teclas pulsadas (todas salvo pausa, reiniciar, volumen, pantalla completa, captura, depuración y Tab), así que las mecánicas con `key_down`/`key_hit`/`key_up` y `on_key_press` se reproducen. Salen fieles si tus scripts dependen del tiempo de la canción (`song_pos`, beats, steps) y de las APIs `random*` (el generador vuelve a la semilla grabada); la lógica que usa el tiempo de frame (`dt`) o que guarda estado entre reinicios puede salir distinta. Si las mecánicas de tu mod no se pueden reproducir, añade `replayable = false` a `mod.toml`: las canciones que ejecutan sus scripts no graban replay y solo guardan la mejor puntuación.
- **Rating de Freeplay:** el engine calcula el rating de cada dificultad a partir de las notas del jugador (densidad, jacks, acordes, notas pulsadas durante holds; no el BPM ni la velocidad de scroll) en la escala de V-Slice, redondeado de forma ordinaria al mostrarlo. Tu chart no puede bajarlo. Si las mecánicas, modcharts u obstáculos visuales hacen una dificultad más difícil que sus notas, súmale en `chart/meta.json` con `"difficulties": { "hard": { "ratingBonus": 1.5 } }` (un número, 0 o más; cualquier otra cosa sale en el recuadro de errores y se ignora).

---

## 1. Hooks y Eventos Personalizados

Solo define las funciones que necesites; el engine únicamente ejecuta los hooks que existan en tu script.

| Hook | Campos del evento (`e`) | Cuándo se ejecuta |
| :--- | :--- | :--- |
| `on_create()` | — | Al inicializar el script de la canción/escena. |
| `on_destroy()` | — | Al cerrar la canción/escena. |
| `on_update(e)` | `e.elapsed` (o `e.dt`) | Cada frame en PlayState (en segundos). |
| `on_song_loaded()` | — | Al terminar de cargar chart, stage y personajes. |
| `on_song_start()` | — | Cuando acaba el conteo y empieza la música. |
| `on_song_end()` | — | Cuando termina la canción. |
| `on_beat(e)` / `on_step(e)` / `on_measure(e)` | `e.beat` / `e.step` / `e.measure` | En cada beat, step o compás. |
| `on_hit(e)` | `e.lane`, `e.kind`, `e.judgement`, `e.params` | El jugador acertó una nota. |
| `on_opp_hit(e)` | `e.lane`, `e.kind`, `e.params` | El oponente acertó una nota. |
| `on_miss(e)` | `e.lane`, `e.kind`, `e.params` | El jugador falló una nota. |
| `on_ghost_miss(e)` / `on_hold_drop(e)` | `e.lane` (`on_hold_drop` también `e.params`) | Ghost-tap, o soltar una nota larga. |
| `on_event(e)` | `e.name`, `e.value` | Se disparó un evento del chart. |
| `on_pause()` / `on_resume()` / `on_game_over()` | — | Pausa, reanudación o Game Over. |
| `on_game_over_confirm(e)` | `anim`, `delay` (editables) | Reintento confirmado en la pantalla de Game Over; cancelable. |
| `on_state_change_end(e)` | `e.state` (+ campos de resultados en `"results"`) | Script global de menú: se abrió una pantalla (`"character_select"` es la selección de personaje del Freeplay V-Slice). |
| `on_menu_update(e)` | `e.dt`, `e.state` | Script global de menú: cada frame en un menú. |
| `on_story_change(e)` | `e.level`, `e.difficulty` | Script global de menú: cambió la selección de Story Mode. |

- **Parámetros de nota:** `e.params` es un mapa con los parámetros V-Slice de la nota por nombre (`p: [{"n": "cg5Sing", "v": 1}]` en una nota V-Slice se lee como `e.params.cg5Sing`), o un mapa vacío. Una nota del chart cuyo `p` es esa lista toma el lado de `d` como en V-Slice (0-3 jugador, 4-7 oponente) en vez de `"pl"` / `"op"`. `notes()`, `add_note` y `on_note_spawn` también los llevan.
- `emit(nombre)` / `emit(nombre, valor)` — dispara un hook personalizado (`fn <nombre>(e)` / `function <nombre>(e)`) en todos los scripts activos, cuando termina el hook que lo llama; `valor` llega como `e.value` (también `e.data`) y `nombre` como `e.name`.

---

## 2. Canción, Conductor y Flujo

- **Metadatos y reloj:** `song()`, `song_len()` (ms), `diff()`, `stage()`, `bpm()`, `time()` (ms), `step()`, `beat()`, `beat_f()` (beat decimal).
- **Control de reproducción:** `end_song()`, `restart_song()`, `pause_song()`, `resume_song()`, `seek(ms)`, `countdown(act)`, `load_song(id[, difficulty[, variation[, instrumental]]])` (cambia a esa canción; `nil` salta un argumento; si se omite la instrumental se mantiene cuando la canción es la misma), `instrumental()` (la instrumental alternativa que suena, `""` para la propia del chart), `exit_song([menu])` (vuelve a `"main"` (por defecto), `"story"` o `"freeplay"` tras los stickers, como "Exit to Menu" de la pausa; no hace nada en una canción lanzada desde la línea de comandos). `countdown("skip")` desde `on_create` empieza la canción justo al terminar de cargar, con los receptores ya visibles (el `skipCountdown` de Psych).
- **Pantalla de pausa:** `set_pause_music_suffix(sufijo)` reproduce `ui/pause/music/breakfast<sufijo>/breakfast<sufijo>.ogg` (el `PauseSubState.musicSuffix` de V-Slice, con `breakfast` si no existe); sin él, el sufijo sale del personaje del jugador (`-pico`, `-pixel`). `add_pause_credit(texto)` añade una línea de créditos bajo el artista (`"Arrangement: CheeseWithCake"`); ambos duran hasta que carga otra canción.
- **Playlist de Story Mode:** `story_mode()`, `set_story_mode(b)`, `playlist()`, `set_playlist(arr)`, `campaign_score()`.
- **Cutscenes:** `cutscenes_enabled()` devuelve `false` cuando el juego se lanza con `--skip-cutscenes`; compruébalo antes de cancelar `on_countdown_start` / `on_song_end` para reproducir una cutscene. `play_video` y `start_dialogue` ya terminan al instante con esa flag.

---

## 3. Gameplay, Vida, Puntaje y Judgements Personalizados

- **Vida:** `hp()`, `set_hp(v)`, `add_hp(d)` (rango `0.0..2.0`; `1.0` es la mitad).
- **Puntaje y contadores:** `score()`, `set_score(v)`, `add_score(d)`, `combo()`, `sicks()`, `goods()`, `bads()`, `shits()`, `misses()`, `acc()`, `rank()`.
- **Reglas de partida:** `set_practice(b)`, `set_ghost_tap(b)`, `set_cutscene(b)`, `set_can_pause(b)`, `lock_keys(b)`.
- **Judgements a medida:** `set_judgements(lista)`, `reset_judgements()`, `judgement_count(nombre)`.
  Cada nivel es un mapa/tabla `{ name, window, base, health, score, combo_break, splash }` (gana la ventana `window` en ms más estricta).

**Ejemplo (Lua — drenaje de vida cuando acierta el oponente):**
```lua
function on_opp_hit()
    if hp() > 0.2 then
        add_hp(-0.025)
    end
end
```

**Ejemplo (Rhai — sistema de judgements propio con Marvelous):**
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

## 4. Personajes y Animaciones

- `play_anim(target, nombre[, force])` — reproduce una animación en `"bf"`, `"dad"`, `"gf"` (o cualquier personaje/prop). `force` es `true` por defecto; pásale `false` si no quieres reiniciar la animación cuando ya se está reproduciendo. Las notas no cortan una animación forzada de un personaje hasta que termina (`playAnimation(..., ignoreOther)` de V-Slice); `play_sing` y los aciertos esperan.
- `play_anim_frame(target, nombre, frame[, force])` — salta directamente a un frame concreto.
- `dance(target[, force])` — reproduce el idle/baile (`force` es `false` por defecto).
- `set_idle_suffix(target, sufijo)` — el baile reproduce `idle<sufijo>` o `danceLeft<sufijo>` / `danceRight<sufijo>`; las animaciones de canto no cambian (`idleSuffix` de V-Slice; `char_suffix` cambia ambas). `set_dance_alternate(target, alternar)` hace que el personaje alterne `danceLeft` / `danceRight` (`true`) o reproduzca `idle` (`false`); `nil` (en Rhai `()`) lo vuelve a decidir según tenga `danceLeft` (`shouldAlternate` de V-Slice). Ambos se reinician al reintentar.
- `pause_anim(target)` / `resume_anim(target)` — congela la animación actual de un personaje o prop en su frame y la deja continuar; reproducir otra animación también la libera (`animation.curAnim.pause()` de Flixel).
- **Personajes y cambio de escenario:** `char_pos(target)`, `char_flip(target, x, y)`, `set_atlas_symbol_frame(target, symbol, frame)` (`frame < 0` limpia el override), `swap_stage(stage_id)`.
- **Adjuntos de atlas** (bocas de lip-sync, colas, altavoces dibujados dentro de un símbolo Animate del personaje): `char_attach_atlas(target, id, symbol, path[, hide_placeholder])` (`true` oculta lo que dibuja el propio símbolo marcador, como una boca guía), `char_attach_frame(target, id, frame)`, `char_attach_pose(target, id, x, y, angle[, scale | sx, sy])` (escala sobre el centro del adjunto; se conserva si se omite), `char_attach_style(target, id, flip_x, alpha)`, `char_attach_vis(target, id, b)`.
- **Personalización de Game Over:** `set_gameover_suffix(music[, sfx[, anim]])` elige la música `game-over<music>/`, el sonido `loss-sfx<sfx>.ogg` (por defecto, el sufijo de la música) y las animaciones tipo `firstDeath<anim>`; `set_gameover_music(music[, confirm])` y `set_gameover_sound(sfx)` dan rutas de audio explícitas; `set_gameover_quote(path[, subtitles[, delay_s]])` reproduce una frase solo en la siguiente muerte (llámala desde `on_game_over`): con el bucle de muerte sobre la música bajada, o `delay_s` segundos después de que empiece el bucle; `subtitles` nombra un archivo `.srt`/`.lrc` que se muestra mientras suena; `set_gameover_char(char_id)` muestra otro personaje en la pantalla; `set_gameover_bg(hex)` colorea el fondo (negro por defecto); `set_gameover_flash(hex[, dur])`; `set_gameover_can_exit(bool)`; `set_gameover_can_retry(bool)` retiene la pantalla al pulsar confirmar; `set_gameover_follow(false)` detiene el desplazamiento de la cámara hacia el personaje y la cede a las llamadas y tweens de cámara del script (`focus_at`, `set_zoom`, `cam_bop`, `shake`, ...). Al confirmar se ejecuta antes `on_game_over_confirm(e)`: asigna `e.anim` (por defecto `"deathConfirm"`) para otra animación de confirmación, `e.delay` para los segundos hasta el fundido (por defecto según la duración de la música de reintento), o cancélalo para seguir en la pantalla. Los props de script siguen animándose y moviéndose (`prop_vel`) durante el Game Over; el fondo está en `z` 400 y el personaje en 401, así que coloca los props superpuestos por encima de 401. Los ajustes se mantienen entre reintentos. La música y los sonidos se buscan en `gameplay/playable-characters/<dueño>/game-over/` y luego en `bf`, quitando `-segmentos` finales del sufijo hasta encontrar uno.
- `preload_char(id)` / `preload_char([ids])` — precarga en `on_create()` para cambiar de personaje a mitad de canción sin tirones.
- `swap_char(role, id)` — cambia `"player"` / `"opponent"` / `"spectator"` en tiempo real.

**Ejemplo (Lua — cambio de personaje en caliente sin lag):**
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

## 5. Props, Sprites, Texto y Subtítulos

- **Props:** `spawn_sprite(id, path, x, y, z[, hud])`, `spawn_sparrow(id, path, x, y, z, anims[, hud, pixel])`, `prop_pos(id, x, y)`, `prop_scroll(id, sx, sy)`, `prop_flip(id, x, y)`, `prop_z(id, z)`, `prop_vel(id, vx, vy[, ax, ay])`, `prop_idle_suffix(id, suffix)`, `set_prop_clip(id, x, y, w, h)`, `clear_prop_clip(id)`. La `z` de un prop del mundo es una z del mundo: el escenario dibuja un `zIndex` n de V-Slice en `-500 + n / 10`, así que un prop entre los `zIndex` 100 y 200 lleva una z entre -490 y -480. Las cámaras solo dibujan z entre -1000 y 1000: un prop fuera de ese rango (por ejemplo, el `zIndex` 99999 de V-Slice usado como z) no se dibuja, y el engine registra un aviso con su nombre.
- **Props de vídeo:** `spawn_video(id, ruta, x, y, z)` / `spawn_hud_video(id, ruta, x, y, z)` muestran un archivo de vídeo (`ruta` tal cual, o con `.mp4` o `.mkv`) como un prop de 1280x720 centrado en `x, y`, pausado en su primer fotograma, como el `FunkinVideoSprite` de V-Slice; todas las funciones de props (`prop_pos`, `prop_scale`, `prop_alpha`, `prop_visible`, `prop_z`, `set_cam`, `tween`, `despawn`) funcionan con él. `resume_video(id)` lo reproduce, `pause_video(id)` lo pausa y `seek_video(id, ms)` salta (`seek_video(id, 0)` lo rebobina; sigue reproduciéndose o pausado como estaba). Solo muestra la imagen, decodificada con `ffmpeg` (sin él queda en blanco), y se detiene solo mientras el juego está en pausa, en Game Over y cargando. `on_video_end(e)` se ejecuta con `e.id` cuando termina, o al instante si se reproduce sin poder decodificarse. Créalo oculto y pausado en `on_create` para tenerlo listo: `spawn_hud_video("mid", "videos/cutscene", 640, 360, 50); prop_visible("mid", false);`, y luego `prop_visible("mid", true); resume_video("mid");` desde `on_event`.
- **Texto:** `spawn_text(id, s, x, y, size, hex)`, `spawn_hud_text(id, s, x, y, size, hex)`, `set_text(id, s)`, `text_style(id, size, hex)`, `set_text_spans(id, [[s, hex], ...])` (el texto en partes de colores, con la fuente y el tamaño que tenga el texto al llamarla; `set_text` lo devuelve a un solo color; un tween del alpha del texto solo afecta al color base).
- **Subtítulos y letras:** `subtitle_srt(path[, sync])`, `subtitle_lrc(path[, sync])`, `subtitle_load(path)`, `subtitle_config(map)`, `subtitle_style(tpl[, hl])`, `subtitle_colors(hex_activo, hex_inactivo)`, `subtitle_reset_config()`, `subtitle_clear()`.

**Ejemplo (Rhai — aviso en el HUD que aparece y se desvanece cada 4 beats):**
```rhai
fn on_create() {
    spawn_hud_text("aviso", "¡CUIDADO!", 640, 120, 40, "#FF3355");
    tween("aviso", "alpha", 0.0, 0.0, "linear");
}

fn on_beat(e) {
    if e.beat % 4 == 0 {
        tween("aviso", "alpha", 1.0, 0.0, "linear");
        tween("aviso", "alpha", 0.0, 0.45, "quadOut");
    }
}
```

---

## 6. Cámara y HUD

- **Cámara del escenario:** `cam_zoom()`, `set_zoom(z)`, `zoom(z, s, ease)`, `pan_cam(x, y, s, ease)`, `cam_follow()`, `set_cam_follow(x, y)`, `cam_target_offset()`, `set_cam_target_offset(x, y)`, `reset_cam()`.
- **Cámara HUD y flashes:** `hud_zoom()`, `hud_angle()`, `set_hud_angle(deg)`, `fade(hex, s, fade_in, hud)`, `flash(hex, s)`.
- **Posición y zoom de reposo del HUD:** `set_hud_pos(x, y)` / `hud_pos()` mueven todo el HUD en píxeles de pantalla (x a la derecha, y hacia abajo, como `camHUD.x/y` de Flixel); `set_default_hud_zoom(z)` / `default_hud_zoom()` fijan el zoom al que vuelve el HUD tras los bops (el `defaultHUDCameraZoom` de V-Slice). Se animan con `tween("cam", "hud_x" | "hud_y" | "default_hud_zoom", destino, s, ease)`.
- **Cámaras secundarias / Picture-in-Picture:** `create_cam(id, x, y, w, h[, zoom, layer, order])`, `set_cam_viewport(id, x, y, w, h)`, `set_cam_pos_id(id, x, y)`, `set_cam_zoom_id(id, zoom)`, `set_cam_angle_id(id, deg)`, `destroy_cam(id)` (coordenadas lógicas `1280x720`).
- **Elementos del HUD e íconos:** `hud_element_visible(nombre[, b])` (`healthBar`, `healthBarBG`, `scoreText`, `iconP1`, `iconP2`, `comboPopUps`), `set_hud_element_alpha(nombre, alpha[, s, ease])` / `hud_element_alpha(nombre)` (opacidad de un elemento sobre el fade del HUD, todos menos `comboPopUps`; se conserva al reintentar), `bar_colors(hex_opp, hex_ply)`, `set_icon(side, id)`, `icon_scale(side, s)`, `icon_bop(side, on)`.
- **Popups, grados y bop del HUD:** `popup(judge, combo)` (`sick`, `good`, `bad`, `shit`, `miss`, o cualquier nombre con imagen en `ui.judgments` de la skin de popups, como `"dodged"`), `popups_vis(b)`, `popups_off(x, y)`, `popup_style("classic" | "pulse" | map)`, `set_rank_name(rank[, label])`, `set_grades(reglas[, none])`, `set_clear_types(reglas[, none])`, `grade()`, `clear_type()`, `set_hud_bop(amount)`, `reset_hud_bop()`, `botplay_text_pos(x, y[, align])`.

---

## 7. Notas, Strumlines, Modcharts y Scroll Velocity (SV)

- **Notas activas:** `notes()`, `add_note(ms, dir, len_ms, kind[, params])`, `kill_note(id)`, `set_note(id, map)` (campos `time`, `dir`, `len`, `kind`, `scoreable`, `alpha`; `notes()` devuelve el `alpha` y los `params` de cada nota).
- **Strumlines y modcharts:** `lane_pos(lane, x, y)`, `lane_home(lane)` (`[x, y]` centro del receptor antes de los offsets de `lane_pos`), `strum_anim(lane, state)`, `splash(lane)`, `strum_style(side, scale, spacing)`, `set_strum_alpha(side, alpha)`, `vwoosh(side, in)`, `strum_bop(side, amount[, every_beats, duration_beats, ease])`, `holds_behind(side, behind)`.
- **Noteskins:** `noteskin(side)`, `set_noteskin(side, id)`, `popup_skin()`, `set_popup_skin(id)`, `preload_noteskin(id | [ids])`.
- **Velocidad de scroll variable (SV):** `scroll_vel([side])`, `set_scroll_vel(v[, side])`, `add_scroll_vel(ms, v[, opts])`, `tween_scroll_vel(v, s[, ease, side])`, `set_scroll_velocities(list[, side])`, `scroll_teleport(d[, ms, side])`, `scroll_pos([ms, side])`, `clear_scroll_vel([side])`.

**Ejemplo (Rhai — modchart suave con onda seno):**
```rhai
fn on_create() {
    this.t = 0.0;
}

fn on_update(e) {
    this.t += e.elapsed;
    for lane in 0..4 {
        let dy = sin_beat(1.0, 14.0) * (if lane % 2 == 0 { 1.0 } else { -1.0 });
        lane_pos(lane, 0.0, dy);
    }
}
```

### Modcharts (modificadores nativos)

Modificadores al estilo StepMania / NotITG que el motor evalúa cada frame a partir de una **línea de tiempo por beats**: programa todo el modchart en `on_create` y los saltos, `--start-ms` y los reintentos se verán exactamente igual.

- `set_mod(nombre, valor[, target])` / `ease_mod(nombre, valor, beats, ease[, target])` — desde el beat actual.
- `set_mod_at(beat, nombre, valor[, target])` / `ease_mod_at(beat, nombre, valor, beats, ease[, target])` — en un beat de la canción (se admiten beats fraccionarios).
- `get_mod(nombre[, target])` — valor de este frame. `clear_mods([target])` borra todos los cambios programados.
- `target`: `"both"` (por defecto), `"player"`, `"opponent"` o un carril `0-7` (0-3 jugador, 4-7 oponente, como `lane_pos`). Un carril es una capa sobre el valor del lado, como los mods por columna de StepMania: se suma (`x` en el carril 0 más `x` en `"both"`), o se multiplica en los modificadores cuyo neutro es 1 (`scale`, `alpha`, …). `ease` es cualquier nombre de ease de `tween` o `"instant"`. Un ease parte del valor que tenga el modificador cuando empieza.
- Los cambios hechos con `set_mod` / `ease_mod` mientras suena la canción se descartan al reintentar (el script los vuelve a hacer); lo programado con `_at` se conserva.

| Modificadores | Neutro | Qué hacen |
| :--- | :--- | :--- |
| `x`, `y`, `z` | 0 | Desplazamiento en píxeles (`z` apunta al espectador: más cerca = más grande). |
| `angle` | 0 | Rotación del sprite en grados. |
| `rotate_x`, `rotate_y`, `rotate_z` | 0 | Giran todo el strumline en 3D alrededor de su centro (grados). |
| `fov` | 45 | Campo de visión de la perspectiva (grados). |
| `reverse`, `centered` | 0 | Invierte el sentido del scroll (0.5 = las notas llegan planas) / lleva los receptores al centro vertical. |
| `flip`, `invert` | 0 | Refleja los carriles / intercambia carriles vecinos. |
| `scale`, `scale_x`, `scale_y`, `alpha` | 1 | Multiplicadores de tamaño y opacidad. |
| `stealth`, `dark` | 0 | Ocultan las notas / los receptores. Como en StepMania, las notas que se desvanecen (`stealth`, `hidden`, `sudden`) brillan en blanco al irse: blancas del todo a la mitad y transparentes solo en la segunda mitad. |
| `hidden`, `sudden` (+ `hidden_offset`, `sudden_offset`) | 0 | Desvanecen las notas cerca / lejos de los receptores. |
| `confusion`, `dizzy`, `orient` | 0 | Giro (vueltas por beat), giro según la distancia, orientar las notas según su trayectoria. |
| `drunk`, `tipsy` (+ `drunk_speed`, `tipsy_speed` = 1) | 0 | Vaivén lateral a lo largo de la trayectoria / sube y baja. |
| `tornado`, `bumpy`, `wave`, `beat`, `zigzag`, `square`, `vibrate` | 0 | Formas de trayectoria: cruzar carriles, entrar/salir de la pantalla, ondas de velocidad, sacudidas por beat, zigzag, onda cuadrada, temblor. |
| `path_angle` | 0 | Dirección desde la que llegan las notas (grados). |
| `speed`, `boost`, `brake` | 1, 0, 0 | Multiplicador de velocidad, acelerar / frenar al acercarse. |

Notas, receptores, splashes, hold covers y holds (dibujados como una tira que se curva) siguen la trayectoria. Los sprites siguen siendo tarjetas planas de cara a la pantalla: las rotaciones 3D (alrededor del centro actual del strumline, offsets de `lane_pos` incluidos) los mueven y la perspectiva cambia su tamaño; nunca se aplastan, reflejan ni deforman. El timing de los golpes no cambia nunca. Una canción sin eventos de modificadores se dibuja exactamente igual que antes.

**Ejemplo (Rhai):**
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

## 8. Tweens y Temporizadores

- `tween(target, prop, destino, segundos, ease[, callback])` — interpola propiedades (`x`, `y`, `alpha`, `angle`, `scale`, etc.). Curvas comunes: `"linear"`, `"quadOut"`, `"quadInOut"`, `"cubicOut"`, `"expoOut"`, `"elasticOut"`, `"backOut"`.
- `after(segundos, nombre_fn[, arg])` — ejecuta una función una vez tras `segundos`.
- `every(segundos, nombre_fn, veces[, arg])` — repite una función `veces` veces.

---

## 9. Shaders y Filtros de Sprite Integrados

No necesitas precargar ni configurar boilerplate de shaders: apunta `set_shader` a un `.wgsl`, `.wesl` o shader OpenFL/Flixel (`.frag`/`.glsl`) y el engine lo compila y cachea solo.

- **Shaders personalizados:** `set_shader(target, path)`, `set_shader_val(target, nombre_uniform, valor)`, `set_shader_vec(target, nombre_uniform, ...)`, `set_shader_tex(target, path)` (segunda textura), `set_blend(target, modo)`, `clear_shader(target)`, `copy_shader(desde, hacia)` (da a `hacia` el shader integrado que `desde` tiene en ese momento, como `set_drop_shadow` o `set_adjust_color`, o quita el de `hacia` si `desde` no tiene; los shaders personalizados no se copian).
- **Shaders post-proceso de cámara:** `set_cam_shader(cam, path)`, `set_cam_shader_val(cam, nombre_uniform, valor)`, `set_cam_shader_vec(cam, nombre_uniform, x, y[, z, w])`, `clear_cam_shader([cam])` — `cam` acepta `"game"`, `"hud"`, `"overlay"`, `"all"`, o el id de una sub-cámara. Soporta WGSL/WESL y OpenFL GLSL (`.frag`).
- **Filtros listos para usar (sin escribir archivos de shader):**
  - `set_grayscale(target[, cantidad])`
  - `set_hsv(target, hue, sat, val)`
  - `set_mosaic(target, w[, h])`
  - `set_gaussian_blur(target[, cantidad])`
  - `set_inverse_dots(target[, cantidad])`

**Ejemplo (Lua — efecto de flashback con escala de grises y desenfoque):**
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

## 10. Audio, Efectos DSP Nativos y Visualizador

Heaven Engine incluye una cadena de efectos DSP nativa que puedes aplicar a **buses de mezcla** (`master`, `music`, `sfx`, `ui` o buses propios), **stems de la canción** (`stem:inst`, `stem:player`, `stem:opponent`, `stem:spectator`, `stem:shared`) y **sonidos de script** (`snd:<tag>`).

- **Reproducción:** `play_snd(tag, path[, vol, loop, pitch, start_ms])`, `stop_snd(tag)`, `pause_snd(tag)`, `snd_vol(tag, v)`. `start_ms` empieza el sonido a mitad.
- **Vibración del mando:** `vibrate(s[, amplitud])` hace vibrar el mando activo `s` segundos (amplitud 0..1, 1 por defecto, por la intensidad de vibración de las preferencias). Solo vibra con la preferencia de vibración en "All".
- **Efectos y buses:** `fx_add(target, nombre, tipo)`, `fx_set(nombre, param, v)`, `fx_tween(nombre, param, v, beats[, ease])`, `fx_bypass(nombre, on)`, `fx_remove(nombre)`, `fx_clear(target)`, `audio_pan(target, pan)`, `bus_create(nombre)`, `bus_volume(nombre, v)`, `snd_bus(tag, bus)`.
  - Tipos nativos: `lowpass`, `highpass`, `bandpass`, `notch`, `peak`, `lowshelf`, `highshelf`, `delay`, `reverb`, `drive`, `bitcrush`, `gain`, `limiter`, `script:<id>` (DSP escrito en `effects/<id>.rhai|.lua`), o `wasm:<id>` (un módulo WebAssembly en `effects/<id>.wasm`, ver abajo).
  - Los efectos WebAssembly corren dentro del mezclador sin retraso añadido. El módulo no importa nada y exporta `memory`, `buffer() -> i32` (dirección de un búfer de 2048 muestras `f32` intercaladas), `process(frames: i32, channels: i32)` (en el sitio; se llama una vez con 0 frames al cargar) y, opcionalmente, `init(rate: f32)` y `set_param(index: i32, value: f32)`. Los parámetros se declaran en `effects/<id>.json` como `{ "params": [["nombre", min, max, defecto], ...] }`; el índice es el orden de declaración. La memoria tiene un tope de 4 MiB y cada bloque un presupuesto de instrucciones (400 por frame); un módulo que lo supere o falle (trap) se desactiva, suena en seco y se reporta.
- **Análisis de audio en vivo (gameplay):** `audio_bands(src, count[, min_hz, max_hz])`, `audio_level(src)`, `audio_bars(src, count[, db_range, max_step_per_s])`.

**Ejemplo (Lua — efecto "bajo el agua" con lowpass en 4 beats):**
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

- `start_cutscene(id | map)` — lanza una cutscene desde `gameplay/cutscenes/<id>.json` o un mapa en línea.
- `skip_cutscene()`, `cutscene_id()`.
- Hooks relacionados: `on_cutscene_start`, `on_cutscene_step`, `on_cutscene_end`, `on_cutscene_skip`.

---

## 12. Menús, Resultados y Discord Rich Presence

- **Menús (scripts globales con hooks de menú):** `menu_state()`, `story_level()`, `story_diff()`, `story_variation()`, `set_story_diff_image([level, diff,] path)`, `set_story_level_name(level_id, name)`, `set_story_level_songs(level_id, songs)`, `set_story_level_tracks(level_id, names)` (los nombres listados bajo "TRACKS", sin cambiar la lista de canciones, como `Level.getSongDisplayNames` de V-Slice; `[]` lo quita), `set_story_level_title(level_id, path)`, `set_story_level_bg(level_id, hex)`, `set_story_level_prop(level_id, index, asset_path)`, `set_story_level_variations(level_id, variations)`, `set_story_selector_arrows(level_id, atlas_path, idle_prefix, toggle_prefix)`, `set_story_variation_nametag(level_id, variation, asset_path, sx, sy, ox, oy)`, `set_freeplay_locked(song_id, locked)`, `set_freeplay_order(song_id, priority)`, `set_story_level_order(level_id, priority)` (orden del modo historia: menor primero, `0` por defecto, los empates mantienen el orden habitual; llámala desde `on_create`, la lista se lee al abrir el menú principal), `set_freeplay_view(view)`, `set_freeplay_style(style_id)`, `set_freeplay_bg(path)`, `set_freeplay_backing_color(hex)`, `set_freeplay_hidden(song_id, hidden)`, `set_freeplay_text(slot, text)`, `load_song(song[, difficulty[, variation[, instrumental]]])` (empieza esa canción como si se eligiera en Freeplay, con el destello de confirmación; si se omite la dificultad se usa la seleccionada en Freeplay), `spawn_freeplay_sprite(tag, path[, x, y[, scale[, z]]])`, `set_title_bg(path[, scale])`, `add_intro_texts(pairs)`, `watermark_text([side])`, `set_watermark_text([side,] text)`, `set_menu_bg(path[, scale])`, `set_menu_flash_bg(path[, scale])`.
- **Hooks de Freeplay (scripts globales de menú):** `on_freeplay_open(e)` (`e.character`), `on_freeplay_select(e)` (`e.song`, `e.difficulty`, `e.variation`, `e.character`, `e.level`: el nivel de Story Mode en el que aparece la canción, `""` si ninguno, `e.random`: la cápsula Random, con `e.song` vacío), `on_freeplay_instrumentals(e)`, `on_freeplay_confirm(e)` (cancelable con `e.cancel()`; también `e.level`, `e.random` y `e.instrumental`), `on_freeplay_close(e)`. `set_freeplay_text` acepta los slots `"title"`, `"ost"`, `"hint"` (vacío por defecto, abajo a la izquierda), `"capsule:<song_id>"`, `"rating:<song_id>"` o `"rating:<song_id>:<difficulty>"` (un texto como `"??"` en lugar del rating de ese chart: dígitos de la cápsula, estrellas y rating exacto; `difficulty` es el id del engine, p. ej. `erect` o `pico-hard`), `"card:1"` a `"card:3"` (los textos que se desplazan en la tarjeta de fondo, `text1`–`text3` del personaje jugable) e `"instrumental"` (la etiqueta del selector de instrumental, `INSTRUMENTAL` por defecto); los slots `rating`, `card` e `instrumental` se actualizan al momento. Pasar `""` como texto restaura un slot, y como ruta a `spawn_freeplay_sprite` o `set_freeplay_bg` los elimina/restaura.
- **Instrumentales alternativas:** un chart las declara en `chart/meta.json` como `audio.altInstrumentals` (en `base` o en una dificultad); cada id apunta a pistas con la misma forma que `audio.instrumental`: `"altInstrumentals": {"legacy": {"inst": {"file": "Inst-legacy.ogg"}}}` (el `playData.characters.altInstrumentals` de V-Slice). Al confirmar ese chart en Freeplay se llama a `on_freeplay_instrumentals(e)` (`e.song`, `e.difficulty`, `e.variation`, `e.character`, `e.level` y `e.instrumentals`: `""` para la propia del chart y luego sus alternativas), que los scripts pueden sustituir por otro array de ids o de mapas `{id, name}`, igual que los mods de V-Slice sobrescriben `Song.listAltInstrumentalIds` (hay que asignar un array nuevo; los cambios in situ no se ven). Con más de una opción se abre el selector (izquierda/derecha para cambiar, aceptar para jugar, atrás para cerrar; los nombres son los ids en mayúscula inicial, `Default` para `""`, salvo que un mapa dé uno); con una sola se juega sin preguntar. Después se llama a `on_freeplay_confirm(e)` con la elección en `e.instrumental`: cancélalo y llama a `load_song(...)` para empezar otro chart, variación o canción. En la canción, `instrumental()` devuelve la elección; se mantiene al reintentar.
- **Progreso guardado (menús y canciones):** `song_beaten(song[, difficulties[, variation]])` y `level_beaten(level[, difficulties[, variation]])` son `Save.hasBeatenSong` / `hasBeatenLevel` de V-Slice: `true` si el guardado tiene una puntuación positiva en alguna de las `difficulties` (un nombre o un array; `nil` u omitido para `easy`, `normal` y `hard`) de `variation` (omitida para la variación por defecto). Sirven para bloquear canciones, dificultades o instrumentales hasta superar algo.
- **Fecha:** `date()` devuelve la fecha y hora locales como mapa: `year`, `month` (1–12), `day`, `hour`, `minute`, `second`, `weekday` (0 = domingo), para eventos con fecha como canciones del día de los inocentes.
- **Pantalla de resultados:** `set_sticker_pack(id)` (también se usa al salir de la canción sin resultados), `set_results_character(id)`, `skip_results([skip])`.
- **Discord RPC (menús y gameplay):**
  - `set_discord_presence(details[, state, large_image, large_text, small_image, small_text])`
  - `clear_discord_presence()`
  - Consulta [docs/DISCORD-RPC.md](DISCORD-RPC.md) para usar `discord_app_id` en `mod.toml` y portadas de álbum.

**Ejemplo (Lua — marca de agua propia y estado en Discord desde el menú):**
```lua
function on_state_change_end(e)
    if e.state == "main_menu" then
        set_watermark_text("left", "Mi Mod Genial v1.0")
        set_discord_presence("Explorando Mi Mod Genial", "Menú Principal")
    end
end
```

---

## 13. Input, VFS, Guardado, Preferencias y Utilidades

- **Input y ventana:** `key_down(k)`, `key_hit(k)`, `ctrl_down(c)`, `ctrl_hit(c)`, `screen_size()`, `screenshot([nombre])`. `key_down`/`key_hit`/`key_up` también aceptan un array de nombres de tecla y son verdaderos si coincide alguno, así que `key_hit(mod_pref("dodge"))` comprueba una tecla del mod.
- **VFS sandboxed y JSON:** `file_exists(p)`, `dir_exists(p)`, `ls(p)`, `read_file(p)`, `read_merged(p)`, `from_json(s)`, `to_json(v)`.
- **Almacenamiento persistente del mod:** `save_get(k)`, `save_set(k, v)`, `save_del(k)`, `save_keys()`, `save_flush()`, `global_set(k, v)`.
- **Preferencias del usuario y del mod:** `pref(k)`, `pref_saved(k)`, `pref_override(k, v)`, `pref_set(k, v[, save])`, `pref_clear_override(k)`, `mod_pref_register(k, def)`, `mod_pref_key(k, label, desc, default)`, `mod_pref(k)`, `mod_pref_set(k, v[, save])`.
- **Página de opciones del mod:** las preferencias de cada mod (`mod_pref_checkbox`, `mod_pref_number`, `mod_pref_percentage`, `mod_pref_enum`, `mod_pref_register`) tienen su propia pestaña en Opciones, titulada con el `title` del mod y con su `version` encima del panel, en orden de registro. Las opciones de un enum pueden ser valores sueltos o mapas `{id, name}`: `id` es lo que se guarda y devuelve `mod_pref`, `name` lo que muestra el menú (`mod_pref_enum("lang", "Language", "", [#{ id: "english", name: "English" }, #{ id: "spanish", name: "Spanish" }], "english")`).
- **Teclas del mod:** `mod_pref_key("dodge", "Dodge", "Esquiva la sierra", "Space")` (o `["Space", "Shift"]`; `mod_pref_register` también acepta `type: "key"`) declara una tecla que el jugador reasigna en Opciones > Controles, como las de las notas: [Enter] principal, [Derecha] alternativa, [Retroceso] borra la alternativa. Su valor es `[principal, alternativa]` con nombres de tecla (`""` sin asignar) y se guarda con las demás preferencias del mod; compruébala con `key_hit(mod_pref("dodge"))` y muéstrala con `mod_pref("dodge")[0]`. Declárala en el `on_create` de un script global para que aparezca desde el menú principal.
- **Matemáticas y logs:** `lerp(a, b, t)`, `clamp(v, lo, hi)`, `remap(v, a1, a2, b1, b2)`, `sin_beat(mult, amp)`, `cos_beat(mult, amp)`, `rand()`, `log(msg)`, `warn(msg)`, `err(msg)`.
