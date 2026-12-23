//! Starting a Freeplay song: the instrumental selector V-Slice opens for charts with alternate
//! instrumentals (`CapsuleOptionsMenu`), the `on_freeplay_instrumentals` and
//! `on_freeplay_confirm` hooks, and songs menu scripts start with `load_song`.

use bevy::prelude::*;

use crate::mods::{ModRegistry, ModStore};
use crate::play::song::difficulty::resolve_variation;
use crate::ui::freeplay::FreeplayModel;
use crate::ui::menu_scripts::{FreeplayPick, InstrumentalChoice, ScriptSongLaunch};

use super::{
    CANCEL_SFX_PATH, CONFIRM_FADE_S, CONFIRM_SFX_PATH, FREEPLAY_CONFIRM_S, FreeplaySongEntry,
    MainMenuScriptParams, MainMenuState, MainMenuSubScreen, SCROLL_SFX_PATH, VSLICE_CONFIRM_FADE_S,
};
use crate::ui::menu_shared::{MenuReturnScreen, PendingSongLaunch, play_menu_sfx};

/// The Freeplay instrumental selector (V-Slice `CapsuleOptionsMenu`), open while the player
/// picks which instrumental the confirmed chart plays with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstrumentalSelect {
    /// Index of the song in [`MainMenuState::songs`].
    pub song_idx: usize,
    pub difficulty: String,
    pub variation: String,
    pub choices: Vec<InstrumentalChoice>,
    /// The choice shown.
    pub index: usize,
}

impl InstrumentalSelect {
    /// The choice shown.
    pub fn current(&self) -> Option<&InstrumentalChoice> {
        self.choices.get(self.index)
    }

    /// Left goes to the next choice and right to the previous one, as in V-Slice.
    pub fn step(&mut self, left: bool) {
        let n = self.choices.len().max(1);
        self.index = if left {
            (self.index + 1) % n
        } else {
            (self.index + n - 1) % n
        };
    }
}

/// Engine difficulty id and variation of the chart `wanted` (a selector difficulty such as
/// `hard`) plays for the current character: Darnell's `bf-easy` for BF.
pub(super) fn resolve_freeplay_chart(
    model: Option<&FreeplayModel>,
    entry: &FreeplaySongEntry,
    wanted: &str,
) -> (String, String) {
    if let Some(chart) = model.and_then(|m| m.chart_for(&entry.charts, wanted)) {
        return (chart.difficulty.clone(), chart.variation.clone());
    }
    let diff = if entry.difficulties.iter().any(|d| d == wanted) {
        wanted.to_string()
    } else {
        entry
            .difficulties
            .first()
            .cloned()
            .unwrap_or_else(|| "normal".to_string())
    };
    (diff, entry.variation.clone())
}

/// Accept on Freeplay song `song_idx`: asks scripts which instrumentals it offers and opens
/// the selector when there is more than one, else confirms the song.
#[allow(clippy::too_many_arguments)] // The system's resources, split out of it.
pub(super) fn accept_freeplay_song(
    commands: &mut Commands,
    mods: &ModRegistry,
    asset_server: &AssetServer,
    menu: &mut MainMenuState,
    scripts: &mut MainMenuScriptParams,
    song_idx: usize,
    random: bool,
    vslice: bool,
) {
    let Some(entry) = menu.songs.get(song_idx) else {
        return;
    };
    let (difficulty, variation) = resolve_freeplay_chart(
        scripts.freeplay_model.as_deref(),
        entry,
        menu.freeplay_diff(),
    );
    // V-Slice's Random capsule plays the chart's own instrumental.
    let choices = if random {
        vec![InstrumentalChoice::of_id("")]
    } else {
        let alt_ids = entry
            .charts
            .iter()
            .find(|c| c.difficulty == difficulty)
            .map(|c| c.alt_instrumentals.clone())
            .unwrap_or_default();
        let level = entry.level_id.clone().unwrap_or_default();
        let song_id = entry.id.clone();
        match (scripts.runtime.as_deref_mut(), scripts.look.as_deref_mut()) {
            (Some(rt), Some(look)) => {
                let mut fallback = ModStore::default();
                let store = scripts.mod_store.as_deref_mut().unwrap_or(&mut fallback);
                let character = scripts
                    .freeplay_model
                    .as_deref()
                    .map_or("bf", |m| m.character_id.as_str());
                let pick = FreeplayPick {
                    song_id: &song_id,
                    difficulty: &difficulty,
                    variation: &variation,
                    character,
                    level: &level,
                    random,
                };
                rt.dispatch_freeplay_instrumentals(mods, store, look, &pick, &alt_ids)
            }
            _ => std::iter::once("")
                .chain(alt_ids.iter().map(String::as_str))
                .map(InstrumentalChoice::of_id)
                .collect(),
        }
    };
    if choices.len() > 1 {
        menu.freeplay_inst_select = Some(InstrumentalSelect {
            song_idx,
            difficulty,
            variation,
            choices,
            index: 0,
        });
        return;
    }
    let instrumental = choices.into_iter().next().map(|c| c.id).unwrap_or_default();
    confirm_freeplay_song(
        commands,
        mods,
        asset_server,
        menu,
        scripts,
        FreeplayConfirm {
            song_idx,
            difficulty,
            variation,
            instrumental,
            random,
        },
        vslice,
    );
}

/// Input while the instrumental selector is open; it takes all of Freeplay's input.
#[allow(clippy::too_many_arguments)] // The system's resources, split out of it.
pub(super) fn update_instrumental_select(
    commands: &mut Commands,
    mods: &ModRegistry,
    asset_server: &AssetServer,
    menu: &mut MainMenuState,
    scripts: &mut MainMenuScriptParams,
    input: [bool; 4],
    vslice: bool,
) {
    let [left_hit, right_hit, accept_hit, back_hit] = input;
    if back_hit {
        menu.freeplay_inst_select = None;
        play_menu_sfx(commands, mods, asset_server, CANCEL_SFX_PATH, 0.7);
        return;
    }
    if accept_hit {
        let Some(select) = menu.freeplay_inst_select.take() else {
            return;
        };
        let instrumental = select.current().map(|c| c.id.clone()).unwrap_or_default();
        confirm_freeplay_song(
            commands,
            mods,
            asset_server,
            menu,
            scripts,
            FreeplayConfirm {
                song_idx: select.song_idx,
                difficulty: select.difficulty,
                variation: select.variation,
                instrumental,
                random: false,
            },
            vslice,
        );
        return;
    }
    if left_hit != right_hit
        && let Some(select) = menu.freeplay_inst_select.as_mut()
    {
        select.step(left_hit);
        play_menu_sfx(commands, mods, asset_server, SCROLL_SFX_PATH, 0.7);
    }
}

/// A Freeplay chart about to start.
struct FreeplayConfirm {
    song_idx: usize,
    difficulty: String,
    variation: String,
    instrumental: String,
    random: bool,
}

/// Starts the chart unless `on_freeplay_confirm` cancels it; a `load_song` from that hook
/// starts its song instead.
#[allow(clippy::too_many_arguments)] // The system's resources, split out of it.
fn confirm_freeplay_song(
    commands: &mut Commands,
    mods: &ModRegistry,
    asset_server: &AssetServer,
    menu: &mut MainMenuState,
    scripts: &mut MainMenuScriptParams,
    confirm: FreeplayConfirm,
    vslice: bool,
) {
    let Some(entry) = menu.songs.get(confirm.song_idx) else {
        return;
    };
    let song_id = entry.id.clone();
    let level = entry.level_id.clone().unwrap_or_default();
    let mut canceled = false;
    if let (Some(rt), Some(look)) = (scripts.runtime.as_deref_mut(), scripts.look.as_deref_mut()) {
        let mut fallback = ModStore::default();
        let store = scripts.mod_store.as_deref_mut().unwrap_or(&mut fallback);
        let character = scripts
            .freeplay_model
            .as_deref()
            .map_or("bf", |m| m.character_id.as_str());
        let pick = FreeplayPick {
            song_id: &song_id,
            difficulty: &confirm.difficulty,
            variation: &confirm.variation,
            character,
            level: &level,
            random: confirm.random,
        };
        canceled = rt.dispatch_freeplay_confirm(mods, store, look, &pick, &confirm.instrumental);
    }
    let requested = scripts
        .look
        .as_deref_mut()
        .and_then(|l| l.take_requested_launch());
    let launch = match requested {
        Some(request) => Some(script_launch(
            menu,
            scripts.freeplay_model.as_deref(),
            request,
        )),
        None if canceled => None,
        None => Some(PendingSongLaunch {
            song_id,
            difficulty: confirm.difficulty,
            variation: confirm.variation,
            instrumental: confirm.instrumental,
            story_mode: false,
            playlist_songs: Vec::new(),
            level_title: None,
            level_id: None,
            replay: None,
        }),
    };
    match launch {
        Some(launch) => start_launch(commands, mods, asset_server, menu, scripts, launch, vslice),
        None => play_menu_sfx(commands, mods, asset_server, CANCEL_SFX_PATH, 0.7),
    }
}

/// Starts a song a menu script asked for with `load_song` from any hook, if there is one.
pub(super) fn start_requested_launch(
    commands: &mut Commands,
    mods: &ModRegistry,
    asset_server: &AssetServer,
    menu: &mut MainMenuState,
    scripts: &mut MainMenuScriptParams,
    vslice: bool,
) {
    let Some(request) = scripts
        .look
        .as_deref_mut()
        .and_then(|l| l.take_requested_launch())
    else {
        return;
    };
    menu.freeplay_inst_select = None;
    let launch = script_launch(menu, scripts.freeplay_model.as_deref(), request);
    start_launch(commands, mods, asset_server, menu, scripts, launch, vslice);
}

/// The launch of a `load_song` request: a difficulty left out is the one Freeplay has
/// selected, and a variation left out the one that difficulty plays.
fn script_launch(
    menu: &MainMenuState,
    model: Option<&FreeplayModel>,
    request: ScriptSongLaunch,
) -> PendingSongLaunch {
    let entry = menu.songs.iter().find(|s| s.id == request.song_id);
    let (difficulty, variation) = match (request.difficulty, entry) {
        (Some(difficulty), _) => {
            let variation = request
                .variation
                .clone()
                .unwrap_or_else(|| resolve_variation(&difficulty, ""));
            (difficulty, variation)
        }
        (None, Some(entry)) => resolve_freeplay_chart(model, entry, menu.freeplay_diff()),
        (None, None) => {
            let difficulty = menu.freeplay_diff().to_string();
            let variation = resolve_variation(&difficulty, "");
            (difficulty, variation)
        }
    };
    PendingSongLaunch {
        song_id: request.song_id,
        difficulty,
        variation: request.variation.unwrap_or(variation),
        instrumental: request.instrumental,
        story_mode: false,
        playlist_songs: Vec::new(),
        level_title: None,
        level_id: None,
        replay: None,
    }
}

/// Plays the confirm sound and flash, then starts `launch`.
#[allow(clippy::too_many_arguments)] // The system's resources, split out of it.
fn start_launch(
    commands: &mut Commands,
    mods: &ModRegistry,
    asset_server: &AssetServer,
    menu: &mut MainMenuState,
    scripts: &MainMenuScriptParams,
    launch: PendingSongLaunch,
    vslice: bool,
) {
    play_menu_sfx(commands, mods, asset_server, CONFIRM_SFX_PATH, 0.7);
    let back_to = match menu.sub_screen {
        MainMenuSubScreen::FreeplaySelect => MenuReturnScreen::FreeplaySelect,
        MainMenuSubScreen::StorySelect => MenuReturnScreen::StorySelect,
        _ => MenuReturnScreen::Root,
    };
    // V-Slice waits its style's `startDelay` while the DJ confirms.
    let start_delay_s = scripts
        .freeplay_model
        .as_deref()
        .filter(|_| vslice && back_to == MenuReturnScreen::FreeplaySelect)
        .and_then(|m| m.style.as_ref())
        .map(|s| s.start_delay_s)
        .filter(|s| s.is_finite() && *s > 0.0);
    let (flash_s, fade_s) = start_delay_s.map_or((FREEPLAY_CONFIRM_S, CONFIRM_FADE_S), |delay_s| {
        (delay_s, VSLICE_CONFIRM_FADE_S)
    });
    menu.start_confirm(launch, back_to, flash_s, fade_s);
}
