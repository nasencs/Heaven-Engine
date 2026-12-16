//! Replaces the sprites of one strumline when its noteskin changes at runtime, and caches
//! noteskins preloaded ahead of time by scripts (`preload_noteskin`).

use crate::core::audio::backend::prelude::*;
use std::collections::HashMap;

use bevy::ecs::world::CommandQueue;
use bevy::prelude::*;

use crate::mods::ModRegistry;
use crate::play::hud::popups::{PopupAssets, load_popup_assets};
use crate::play::notes::effects::effect_pools::{spawn_hold_cover_pool, spawn_splash_pool};
use crate::play::notes::effects::{HoldCoverVisual, NoteSplashVisual};
use crate::play::notes::render::visuals::{
    NoteVisual, NoteskinAssets, ReceptorVisual, StrumlineSkins, SustainBodyVisual, SustainEndVisual,
};
use crate::play::notes::render::{load_noteskin_assets, spawn_strumline_side};
use crate::play::notes::skin::NoteStyle;
use crate::play::scene::PlayState;

/// Parsed style and loaded GPU/audio handles for one noteskin, reusable across strumline and
/// popup swaps without re-reading disk assets mid-song.
#[derive(Clone)]
pub struct PreloadedNoteskin {
    pub style: NoteStyle,
    pub assets: NoteskinAssets,
    pub popups: PopupAssets,
    pub miss_sounds: Vec<Handle<AudioSource>>,
}

/// Noteskins loaded ahead of time by scripts (`preload_noteskin`), keyed by lowercase id.
/// Cleared when a song loads/ends or when noteskin files hot-reload.
#[derive(Resource, Default)]
pub struct NoteskinPreloadCache {
    entries: HashMap<String, PreloadedNoteskin>,
}

impl NoteskinPreloadCache {
    pub fn contains(&self, skin_id: &str) -> bool {
        self.entries.contains_key(&skin_id.to_ascii_lowercase())
    }

    pub fn get(&self, skin_id: &str) -> Option<&PreloadedNoteskin> {
        self.entries.get(&skin_id.to_ascii_lowercase())
    }

    pub fn insert(&mut self, skin_id: &str, loaded: PreloadedNoteskin) {
        self.entries.insert(skin_id.to_ascii_lowercase(), loaded);
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

/// Loads one noteskin bundle (style, note/strum assets, popup assets, miss sounds), reusing a
/// preloaded entry from `cache` when available.
pub fn load_noteskin_cached(
    cache: Option<&NoteskinPreloadCache>,
    mods: &ModRegistry,
    skin_id: &str,
    asset_server: &AssetServer,
    layouts: &mut Assets<TextureAtlasLayout>,
) -> Result<PreloadedNoteskin, String> {
    if let Some(entry) = cache.and_then(|c| c.get(skin_id)) {
        return Ok(entry.clone());
    }
    let style = NoteStyle::load_in(mods, skin_id).map_err(|err| err.to_string())?;
    let assets =
        load_noteskin_assets(mods, &style, asset_server, layouts).map_err(|err| err.to_string())?;
    let popups = load_popup_assets(mods, &style, asset_server);
    let miss_sounds = style
        .miss_sound_assets_in(mods)
        .into_iter()
        .map(|rel| asset_server.load(rel))
        .collect();
    Ok(PreloadedNoteskin {
        style,
        assets,
        popups,
        miss_sounds,
    })
}

/// Despawns one strumline's receptors, note/sustain pools and effects, and spawns them again
/// with `assets`. Before the song's noteskin step has run there is nothing to replace: the
/// strumline's `note_style` is already set and the load step builds from it.
pub fn replace_strumline_skin(world: &mut World, is_player: bool, assets: NoteskinAssets) {
    if !world.contains_resource::<StrumlineSkins>() {
        return;
    }
    let mut doomed: Vec<Entity> = Vec::new();
    doomed.extend(
        world
            .query::<(Entity, &ReceptorVisual)>()
            .iter(world)
            .filter(|(_, v)| v.is_player == is_player)
            .map(|(e, _)| e),
    );
    doomed.extend(
        world
            .query::<(Entity, &NoteVisual)>()
            .iter(world)
            .filter(|(_, v)| v.is_player == is_player)
            .map(|(e, _)| e),
    );
    doomed.extend(
        world
            .query::<(Entity, &SustainBodyVisual)>()
            .iter(world)
            .filter(|(_, v)| v.is_player == is_player)
            .map(|(e, _)| e),
    );
    doomed.extend(
        world
            .query::<(Entity, &SustainEndVisual)>()
            .iter(world)
            .filter(|(_, v)| v.is_player == is_player)
            .map(|(e, _)| e),
    );
    doomed.extend(
        world
            .query::<(Entity, &HoldCoverVisual)>()
            .iter(world)
            .filter(|(_, v)| v.is_player == is_player)
            .map(|(e, _)| e),
    );
    if is_player {
        doomed.extend(
            world
                .query_filtered::<Entity, With<NoteSplashVisual>>()
                .iter(world),
        );
    }
    for entity in doomed {
        world.despawn(entity);
    }

    let mut queue = CommandQueue::default();
    if let Some(state) = world.get_resource::<PlayState>() {
        let strum = if is_player {
            &state.player_strumline
        } else {
            &state.opponent_strumline
        };
        let mut cmds = Commands::new(&mut queue, world);
        spawn_strumline_side(&mut cmds, strum, &assets, is_player);
        spawn_hold_cover_pool(&mut cmds, &assets, is_player);
        if is_player {
            spawn_splash_pool(&mut cmds, &assets);
        }
    }
    queue.apply(world);
    if let Some(mut skins) = world.get_resource_mut::<StrumlineSkins>() {
        *skins.side_mut(is_player) = assets;
    }
}
