//! Runtime noteskin preloading and swaps requested by scripts
//! (`preload_noteskin`, `set_noteskin`, `set_popup_skin`).
//!
//! Loading happens here (reusing `NoteskinPreloadCache` when preloaded); replacing the sprites is
//! queued as a world command so it runs after the current batch, like V-Slice rebuilding a
//! strumline after `noteStyle` changes.

use bevy::prelude::*;

use crate::play::hud::popups::replace_popup_skin;
use crate::play::notes::skin_swap::{load_noteskin_cached, replace_strumline_skin};
use crate::play::scene::PlayState;
use crate::scripting::ScriptCommand;

use super::super::{AudioTickParams, ScriptTickParams};

pub(super) fn handle_skin_cmd(
    cmd: &ScriptCommand,
    commands: &mut Commands,
    state: &mut PlayState,
    audio_res: &mut AudioTickParams,
    scripts: &mut ScriptTickParams,
) {
    match cmd {
        ScriptCommand::PreloadNoteskins(ids) => {
            for skin_id in ids {
                if scripts.noteskin_cache.contains(skin_id) {
                    continue;
                }
                match load_noteskin_cached(
                    None,
                    &scripts.mods,
                    skin_id,
                    &scripts.asset_server,
                    &mut scripts.layouts,
                ) {
                    Ok(loaded) => {
                        if let Some(tr) = scripts.preload.as_deref_mut() {
                            tr.register_noteskin(&loaded.assets);
                            tr.register_popups(&loaded.popups);
                            tr.register_sfx(&loaded.miss_sounds);
                        }
                        scripts.noteskin_cache.insert(skin_id, loaded);
                    }
                    Err(err) => warn!("preload_noteskin('{skin_id}') failed: {err}"),
                }
            }
        }
        ScriptCommand::SetStrumSkin {
            player,
            opponent,
            skin_id,
        } => {
            let was_cached = scripts.noteskin_cache.contains(skin_id);
            let loaded = match load_noteskin_cached(
                Some(&*scripts.noteskin_cache),
                &scripts.mods,
                skin_id,
                &scripts.asset_server,
                &mut scripts.layouts,
            ) {
                Ok(loaded) => loaded,
                Err(err) => {
                    warn!("set_noteskin('{skin_id}'): {err}");
                    return;
                }
            };
            if !was_cached {
                if let Some(tr) = scripts.preload.as_deref_mut() {
                    tr.register_noteskin(&loaded.assets);
                    tr.register_popups(&loaded.popups);
                    tr.register_sfx(&loaded.miss_sounds);
                }
                scripts.noteskin_cache.insert(skin_id, loaded.clone());
            }
            for (is_player, wanted) in [(false, *opponent), (true, *player)] {
                if !wanted {
                    continue;
                }
                if is_player {
                    state.player_strumline.note_style = loaded.style.clone();
                    // Miss sounds come from the player's noteskin (as at song load).
                    audio_res.sfx.miss_sounds = loaded.miss_sounds.clone();
                    audio_res.sfx.miss_volume = loaded.style.miss_volume;
                    audio_res.sfx.miss_cursor = 0;
                } else {
                    state.opponent_strumline.note_style = loaded.style.clone();
                }
                let side_assets = loaded.assets.clone();
                commands.queue(move |world: &mut World| {
                    replace_strumline_skin(world, is_player, side_assets);
                });
            }
        }
        ScriptCommand::SetPopupSkin(skin_id) => {
            let was_cached = scripts.noteskin_cache.contains(skin_id);
            let loaded = match load_noteskin_cached(
                Some(&*scripts.noteskin_cache),
                &scripts.mods,
                skin_id,
                &scripts.asset_server,
                &mut scripts.layouts,
            ) {
                Ok(loaded) => loaded,
                Err(err) => {
                    warn!("set_popup_skin('{skin_id}'): {err}");
                    return;
                }
            };
            if !was_cached {
                if let Some(tr) = scripts.preload.as_deref_mut() {
                    tr.register_noteskin(&loaded.assets);
                    tr.register_popups(&loaded.popups);
                    tr.register_sfx(&loaded.miss_sounds);
                }
                scripts.noteskin_cache.insert(skin_id, loaded.clone());
            }
            state.popup_skin = Some(skin_id.clone());
            let popups = loaded.popups;
            commands.queue(move |world: &mut World| replace_popup_skin(world, popups));
        }
        _ => {}
    }
}
