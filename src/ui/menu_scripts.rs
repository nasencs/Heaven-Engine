//! Global mod scripts on menu screens.
//!
//! V-Slice runs its modules in every state. Here the global scripts of each mod (`scripts/`,
//! `scripts/modules/`, `modules/`) also run on the title and main menu screens, but only
//! through the menu hooks (`state_change_end`, `menu_update`, `story_change`): a script
//! without them is never executed outside PlayState, so gameplay-only scripts are unaffected.
//! What the scripts change is kept in [`MenuScriptLook`], which the menu screens draw from.

use std::collections::HashMap;

use bevy::prelude::*;

use crate::core::preferences::UserPreferences;
use crate::mods::{ModRegistry, ModStore, ScriptScope};
use crate::scripting::ScriptHost;
use crate::scripting::api::{LogLevel, ScriptCommand, ScriptStateSnapshot};
use crate::scripting::events::{HookKind, ScriptEvent};

use super::main_menu::{MainMenuState, MainMenuSubScreen};
use super::menu_shared::{ActiveScene, AppScene};

/// Left watermark of the main menu unless a script replaces it.
pub(crate) const DEFAULT_WATERMARK: &str = "Heaven Engine (Friday Night Funkin')";

/// Menu hooks; a script needs one of them to run on menu screens.
const MENU_HOOKS: [HookKind; 3] = [
    HookKind::StateChangeEnd,
    HookKind::MenuUpdate,
    HookKind::StorySelectionChange,
];

/// Script-driven look of the menu screens. Survives leaving and re-entering the menus.
#[derive(Resource, Debug, Default)]
pub struct MenuScriptLook {
    /// `(level, difficulty)` (lowercase, `*` = any) to image path; `{diff}` is substituted.
    story_diff_images: HashMap<(String, String), String>,
    watermark: [Option<String>; 2],
    /// Main menu background and confirm flash background: image path and scale.
    menu_bg: [Option<(String, f32)>; 2],
    /// Sticker pack a menu script chose for the next sticker transition.
    sticker_pack: Option<String>,
    /// Bumped on every change so screens know to refresh.
    pub generation: u64,
}

impl MenuScriptLook {
    /// Sticker pack a menu script chose (`set_sticker_pack`), if any.
    pub fn sticker_pack(&self) -> Option<&str> {
        self.sticker_pack.as_deref()
    }

    /// Applies a menu command; returns `false` for commands that are not menu commands.
    pub fn apply(&mut self, cmd: &ScriptCommand) -> bool {
        match cmd {
            ScriptCommand::SetStoryDiffImage {
                level,
                difficulty,
                path,
            } => {
                let key = (level.to_ascii_lowercase(), difficulty.to_ascii_lowercase());
                if path.is_empty() {
                    self.story_diff_images.remove(&key);
                } else {
                    self.story_diff_images.insert(key, path.clone());
                }
            }
            ScriptCommand::SetWatermarkText { right, text } => {
                self.watermark[usize::from(*right)] = Some(text.clone());
            }
            ScriptCommand::SetMenuBg { flash, path, scale } => {
                self.menu_bg[usize::from(*flash)] =
                    (!path.is_empty()).then(|| (path.clone(), *scale));
            }
            ScriptCommand::SetStickerPack(id) => {
                self.sticker_pack = (!id.is_empty()).then(|| id.clone());
            }
            _ => return false,
        }
        self.generation = self.generation.wrapping_add(1);
        true
    }

    /// Image for the Story Mode difficulty `difficulty` of `level`, if a script set one. The
    /// most specific entry wins: exact, then any difficulty of the level, then any level.
    pub fn story_diff_image(&self, level: &str, difficulty: &str) -> Option<String> {
        let level = level.to_ascii_lowercase();
        let diff = difficulty.to_ascii_lowercase();
        [
            (level.clone(), diff.clone()),
            (level, "*".to_string()),
            ("*".to_string(), diff.clone()),
            ("*".to_string(), "*".to_string()),
        ]
        .iter()
        .find_map(|key| self.story_diff_images.get(key))
        .map(|path| path.replace("{diff}", &diff))
    }

    /// Text of the left (`right == false`) or right watermark.
    pub fn watermark_text(&self, right: bool) -> &str {
        match &self.watermark[usize::from(right)] {
            Some(text) => text,
            None if right => "",
            None => DEFAULT_WATERMARK,
        }
    }

    /// Script background of the main menu (`flash == false`) or of its confirm flash.
    pub fn menu_bg(&self, flash: bool) -> Option<(&str, f32)> {
        self.menu_bg[usize::from(flash)]
            .as_ref()
            .map(|(path, scale)| (path.as_str(), *scale))
    }
}

/// What happened on the menu screens this frame, for [`run_menu_hooks`].
#[derive(Debug, Clone, Copy)]
pub struct MenuFrame<'a> {
    pub state: &'a str,
    /// The screen opened this frame.
    pub entered: bool,
    /// Story Mode level id and difficulty, while Story Mode is open.
    pub story: Option<(&'a str, &'a str)>,
    pub story_changed: bool,
    pub dt_s: f64,
    /// The results screen's values, while it is open.
    pub results: Option<&'a crate::ui::results::ResultsSummary>,
}

/// Dispatches the menu hooks of one frame and returns the commands the scripts queued.
pub fn run_menu_hooks(
    host: &mut ScriptHost,
    registry: &ModRegistry,
    store: &mut ModStore,
    look: &MenuScriptLook,
    frame: MenuFrame<'_>,
) -> Vec<ScriptCommand> {
    let (story_level, story_difficulty) = frame.story.unwrap_or_default();
    let snapshot = ScriptStateSnapshot {
        menu_state: frame.state.to_string(),
        story_level: story_level.to_string(),
        story_difficulty: story_difficulty.to_string(),
        watermark_text: [
            look.watermark_text(false).to_string(),
            look.watermark_text(true).to_string(),
        ],
        dt_s: frame.dt_s,
        ..ScriptStateSnapshot::default()
    };
    let mut ctx = host.make_context(snapshot, registry, store);

    if frame.entered {
        let mut ev =
            ScriptEvent::new(HookKind::StateChangeEnd).with_field("state", frame.state.to_string());
        if let Some(results) = frame.results {
            ev = with_results_fields(ev, results);
        }
        host.dispatch(&HookKind::StateChangeEnd, &mut ev, &mut ctx);
    }
    if frame.story_changed
        && let Some((level, diff)) = frame.story
    {
        let mut ev = ScriptEvent::new(HookKind::StorySelectionChange)
            .with_field("level", level.to_string())
            .with_field("difficulty", diff.to_string());
        host.dispatch(&HookKind::StorySelectionChange, &mut ev, &mut ctx);
    }
    if host.has_hook_listeners(&HookKind::MenuUpdate) {
        let mut ev = ScriptEvent::new(HookKind::MenuUpdate)
            .with_field("dt", frame.dt_s)
            .with_field("state", frame.state.to_string());
        host.dispatch(&HookKind::MenuUpdate, &mut ev, &mut ctx);
    }
    host.tick_timers_and_tweens(frame.dt_s, &mut ctx);

    let mut ctx = host.finalize_context(ctx, store);
    std::mem::take(&mut ctx.commands)
}

/// The results screen's values as `state_change_end` fields.
fn with_results_fields(ev: ScriptEvent, r: &crate::ui::results::ResultsSummary) -> ScriptEvent {
    let t = &r.params.tallies;
    ev.with_field("rank", crate::ui::results::data::rank_script_id(r.rank))
        .with_field("score", r.params.score)
        .with_field("clear_percent", i64::from(r.clear_percent))
        .with_field("song", r.params.song_id.clone())
        .with_field("difficulty", r.params.difficulty.clone())
        .with_field("variation", r.params.variation.clone())
        .with_field("character", r.character.clone())
        .with_field("story_mode", r.params.story_mode)
        .with_field("sick", i64::from(t.sick))
        .with_field("good", i64::from(t.good))
        .with_field("bad", i64::from(t.bad))
        .with_field("shit", i64::from(t.shit))
        .with_field("missed", i64::from(t.missed))
        .with_field("max_combo", i64::from(t.max_combo))
        .with_field("total_notes", i64::from(t.total_notes))
}

/// Name of the open menu screen as scripts see it, or `None` outside the menus.
pub(crate) fn menu_state_name(app_scene: &AppScene, menu: &MainMenuState) -> Option<&'static str> {
    match app_scene.current {
        ActiveScene::Title => Some("title"),
        ActiveScene::Play => None,
        ActiveScene::Results => Some("results"),
        ActiveScene::MainMenu if !menu.active => None,
        ActiveScene::MainMenu => Some(match menu.sub_screen {
            MainMenuSubScreen::Root => "main_menu",
            MainMenuSubScreen::StorySelect => "story_menu",
            MainMenuSubScreen::FreeplaySelect => "freeplay",
            MainMenuSubScreen::Options | MainMenuSubScreen::ControllerSetup => "options",
            MainMenuSubScreen::Credits => "credits",
        }),
    }
}

/// Script host of the menu screens, created the first time a menu opens.
#[derive(Resource, Default)]
pub struct MenuScriptRuntime {
    host: Option<ScriptHost>,
    has_menu_hooks: bool,
    last_state: Option<&'static str>,
    last_story: Option<(String, String)>,
}

fn load_menu_host(mods: &ModRegistry, preferences: Option<&UserPreferences>) -> ScriptHost {
    let prefs = preferences
        .cloned()
        .unwrap_or_else(UserPreferences::in_memory);
    let mut host = ScriptHost::with_registry_and_preferences(mods.clone(), prefs);
    let globals: Vec<_> = mods
        .scripts_for_context("", None, &[], &[], &[])
        .into_iter()
        .filter(|s| matches!(s.scope, ScriptScope::Global))
        .collect();
    host.load_discovered(&globals);
    for err in &host.compile_errors {
        warn!("[menu scripts] {err}");
    }
    host
}

#[allow(clippy::too_many_arguments)] // Bevy system: one parameter per resource it reads.
pub(crate) fn tick_menu_scripts_system(
    time: Res<Time>,
    mods: Res<ModRegistry>,
    app_scene: Res<AppScene>,
    menu: Res<MainMenuState>,
    preferences: Option<Res<UserPreferences>>,
    store: Option<ResMut<ModStore>>,
    mut runtime: ResMut<MenuScriptRuntime>,
    mut look: ResMut<MenuScriptLook>,
    mut discord_rpc: Option<ResMut<crate::core::discord_rpc::DiscordRpcState>>,
    results: Option<Res<crate::ui::results::ResultsScreen>>,
) {
    let Some(state) = menu_state_name(&app_scene, &menu) else {
        runtime.last_state = None;
        runtime.last_story = None;
        return;
    };
    if runtime.host.is_none() {
        let host = load_menu_host(&mods, preferences.as_deref());
        runtime.has_menu_hooks = MENU_HOOKS.iter().any(|h| host.has_hook_listeners(h));
        runtime.host = Some(host);
    }
    if !runtime.has_menu_hooks {
        return;
    }

    let entered = runtime.last_state != Some(state);
    runtime.last_state = Some(state);
    let story = (state == "story_menu").then(|| menu.story_selection());
    let story_key = story.map(|(level, diff)| (level.to_string(), diff.to_string()));
    let story_changed = story_key.is_some() && runtime.last_story != story_key;
    runtime.last_story = story_key;

    let mut fallback_store = ModStore::default();
    let store_ref: &mut ModStore = match store {
        Some(s) => s.into_inner(),
        None => &mut fallback_store,
    };
    let Some(host) = runtime.host.as_mut() else {
        return;
    };
    let frame = MenuFrame {
        state,
        entered,
        story,
        story_changed,
        dt_s: f64::from(time.delta_secs().min(0.1)),
        results: results.as_deref().and_then(|r| r.summary()),
    };
    for cmd in run_menu_hooks(host, &mods, store_ref, &look, frame) {
        if look.apply(&cmd) {
            continue;
        }
        if let Some(rpc) = discord_rpc.as_deref_mut()
            && rpc.apply_script_command(&cmd, app_scene.current)
        {
            continue;
        }
        if let ScriptCommand::Log {
            level,
            mod_id,
            message,
        } = cmd
        {
            match level {
                LogLevel::Info => info!("[mod:{mod_id}] {message}"),
                LogLevel::Warn => warn!("[mod:{mod_id}] {message}"),
                LogLevel::Error => error!("[mod:{mod_id}] {message}"),
            }
        }
        // Gameplay commands have no target on menu screens.
    }
}

/// Runs global mod scripts on menu screens.
pub struct MenuScriptsPlugin;

impl Plugin for MenuScriptsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MenuScriptRuntime>()
            .init_resource::<MenuScriptLook>()
            .add_systems(
                Update,
                tick_menu_scripts_system
                    .after(super::main_menu::tick_main_menu_system)
                    .after(super::results::ResultsSystems),
            );
    }
}
