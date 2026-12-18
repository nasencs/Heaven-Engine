# Discord Rich Presence (RPC)

Heaven Engine includes a pure-Rust Discord Rich Presence IPC client (`src/core/discord_rpc.rs`)
with zero external native or crate dependencies.

## How it works

- **Desktop only:** active on Linux, Windows and macOS. On Android and iOS (where Discord's local
  IPC pipe does not exist), `DiscordRpcPlugin` installs a no-op resource and `enabledDiscordRPC`
  is hidden from the Options UI.
- **Non-blocking:** IPC I/O runs on a dedicated background thread (`heaven-discord-rpc`). If
  Discord is not running, the worker retries silently every 15 seconds without blocking frames or
  logging errors. Closing the game sends an IPC `CLOSE` frame so Discord clears the status
  immediately.
- **IPC transport:**
  - **Linux / macOS:** Unix domain sockets `discord-ipc-0`..`9` under `$XDG_RUNTIME_DIR` (native,
    Flatpak `app/com.discordapp.Discord*`, and Snap `snap.discord`), `$TMPDIR`/`$TMP`/`$TEMP`, and
    `/tmp`.
  - **Windows:** named pipes `\\.\pipe\discord-ipc-0`..`9`.
- **Live preference toggle:** `enabledDiscordRPC` (Options → General → **Discord RPC**) takes
  effect immediately—turning it off closes the IPC connection, turning it back on reconnects.

## Application ID resolution

The Discord Application ID (numeric snowflake) is resolved in priority order:

1. `HEAVEN_DISCORD_APP_ID` environment variable (if set to a valid numeric snowflake).
2. Highest-priority enabled mod that declares `discord_app_id` in `mod.toml`.
3. Engine default: `1583292366025138339`.

Default Rich Presence art asset key: `heaven_icon` (upload an image with key `heaven_icon` under
**Rich Presence → Art Assets** in the Discord Developer Portal).

## Automatic presence states

When no script override is active, the engine automatically reports:

| Scene / State | Details | State / Timestamp |
| :--- | :--- | :--- |
| Title screen | `In Title Screen` | — |
| Main Menu | `In Main Menu` | — |
| Story Mode | `Selecting a Week` | — |
| Freeplay | `Browsing Freeplay` | — |
| Options / Controller Setup | `Configuring Options` | — |
| Credits | `Viewing Credits` | — |
| PlayState (playing / countdown) | `<Song Name> (<Difficulty>)` | **Listening** (`type: 2`), `<Artist> · Playing/Botplay/Practice Mode` + Spotify-style progress bar (`timestamps.start` + `timestamps.end`) + album cover (`large_image`) & `heaven_icon` badge (`small_image`) |
| PlayState (paused / game over) | `<Song Name> (<Difficulty>)` | **Playing** (`type: 0`), `<Artist> · Paused/Game Over` (progress bar hidden) |
| Results screen | `Finished <Song> (<Difficulty>)` | `Rank: <RANK> \| <clear>%` |

## Album covers & Spotify-style progress bar

During active playback (`PlayPhase::Playing` / `Countdown`), Heaven Engine sends Discord
`ActivityType::Listening` (`type: 2`) with both `timestamps.start` (`now - elapsed`) and
`timestamps.end` (`now + remaining`), which makes Discord render a live Spotify-style progress
bar. Pausing switches back to `type: 0` without timestamps so the bar does not drift.

Because Discord Rich Presence cannot load local PNG files directly from disk, album covers are
resolved in order:

1. `albumCoverUrl` / `discordCoverUrl` (`https://...`) in the song's `meta.json` (`base` or per-difficulty).
2. `discordCoverUrl` / `coverUrl` (`https://...`) in `ui/freeplay/albums/<album_id>.json` (from mods or base `assets/`).
3. Sanitized `<album_id>` as a Discord Developer Portal Rich Presence Art Asset key (e.g.
   `volume1`, `volume2`, `volume3`, `volume4`, `expansion1`, `expansion2`, `spaghetti`, or a
   mod's custom album id when using its own `discord_app_id`).
4. Fallback: `heaven_icon`.

The base V-Slice album covers are already shipped in `assets/ui/freeplay/albums/` (`volume1.png`–
`volume4.png`, `expansion1.png`, `expansion2.png`, `spaghetti.png`). Upload them under
**Discord Developer Portal → Rich Presence → Art Assets** using their matching lowercase filenames
as keys (`volume1`, `volume2`, etc.) so Discord displays them automatically. Modders who do not
set a custom `discord_app_id` can simply add `"discordCoverUrl": "https://..."` to their
`ui/freeplay/albums/<id>.json` or song `meta.json`.

## Modding & scripting API

### Custom Discord Application ID in `mod.toml`

Total-conversion mods can supply their own Discord Application ID (so Discord displays the mod's
name and custom Rich Presence art assets):

```toml
id = "my-cool-mod"
title = "My Cool Mod"
scripting = "rhai"
discord_app_id = "1234567890123456789"
```

Accepted aliases in `mod.toml` / `mod.json`: `discord_app_id`, `discordAppId`,
`discord_client_id`, `discordClientId`.

### Script functions (Rhai and Lua)

Both gameplay scripts and global menu scripts can override or restore Rich Presence at any time:

- `set_discord_presence(details[, state[, large_image[, large_text[, small_image[, small_text]]]]])`
  (alias: `discord_rpc(...)`)
  - Overrides the automatic presence with custom text and optional Developer Portal asset keys.
  - Omitting `large_image` / `large_text` keeps the default (`heaven_icon` / `Heaven Engine`).
- `clear_discord_presence()` (alias: `reset_discord_presence()`)
  - Clears the script override and restores automatic engine presence.

Overrides set by a PlayState script are cleared automatically when leaving PlayState; overrides
set by a menu script are cleared automatically when entering PlayState.

#### Rhai example

```rhai
fn onCreate() {
    set_discord_presence("Vs. Boss — Phase 2", "Hard Mode", "boss_icon", "My Cool Mod");
}

fn onSongEnd() {
    clear_discord_presence();
}
```

#### Lua example

```lua
function onCreate()
    set_discord_presence("Vs. Boss — Phase 2", "Hard Mode", "boss_icon", "My Cool Mod")
end

function onSongEnd()
    clear_discord_presence()
end
```
