use bevy::prelude::*;
use bevy::sprite::Anchor;
use bevy::text::Justify;
use serde::Deserialize;

use crate::animations::{AnimationController, BaseAnimationData};
use crate::core::missing_assets::report_missing;
use crate::core::preferences::UserPreferences;
use crate::core::preferences::registry::{
    DeviceCapabilities, SettingApply, SettingCategory, SettingKind,
};
use crate::input::{Action, Controls};
use crate::mods::ModRegistry;
use crate::play::song::difficulty::{
    canonical_difficulty, compare_difficulties, unsupported_difficulty_message,
};
use crate::play::song::{resolve_chart_file, song_difficulty_charts};
use crate::ui::freeplay_data::FreeplayChart;
use crate::utils::constants::{FONT_VCR_OSD_MONO, SCREEN_HEIGHT, SCREEN_WIDTH};
use crate::utils::ecs::set_atlas_index;

use super::menu_shared::{
    ActiveScene, AppScene, MenuReturnScreen, MenuSharedState, PendingSongLaunch,
    load_sparrow_sprite, play_menu_sfx,
};

mod freeplay_confirm;
mod levels;
mod options;
mod screen;

pub use freeplay_confirm::InstrumentalSelect;
pub(crate) use levels::*;
pub(crate) use options::*;
use screen::*;

pub(crate) const SCROLL_SFX_PATH: &str = "ui/main-menu/scroll-menu.ogg";
pub(crate) const CONFIRM_SFX_PATH: &str = "ui/main-menu/confirm-menu.ogg";
pub(crate) const CANCEL_SFX_PATH: &str = "ui/main-menu/cancel-menu.ogg";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MainMenuSubScreen {
    #[default]
    Root,
    StorySelect,
    FreeplaySelect,
    Options,
    /// Options > Controls > Controller Setup (drawn by `ui::controller_setup`).
    ControllerSetup,
    Credits,
    /// Drawn and driven by `ui::char_select`; opened from the V-Slice Freeplay.
    CharacterSelect,
}

/// Seconds the selected Story Mode week flashes before the song starts.
pub(crate) const STORY_CONFIRM_S: f32 = 1.5;
/// Seconds the selected Freeplay song flickers before the song starts.
pub(crate) const FREEPLAY_CONFIRM_S: f32 = 1.1;
/// Fade to black after the confirm flash.
const CONFIRM_FADE_S: f32 = 0.35;
/// The same fade in the V-Slice Freeplay (`funnyCam.fade`).
const VSLICE_CONFIRM_FADE_S: f32 = 0.2;

#[derive(Component)]
pub struct MainMenuEntity;

#[derive(Component)]
pub struct MainMenuBg(pub f32);

#[derive(Component)]
pub struct MainMenuMagentaBg;

/// Bottom-corner watermark text (V-Slice `leftWatermarkText`/`rightWatermarkText`).
#[derive(Component)]
pub struct MainMenuWatermark {
    pub right: bool,
}

#[derive(Component)]
pub struct MainMenuItemVisual {
    pub index: usize,
    pub base_y_world: f32,
}

#[derive(Component)]
pub struct MainMenuSubOverlay;

#[derive(Component)]
pub struct MainMenuOverlayText;

#[derive(Resource)]
pub struct MainMenuState {
    pub active: bool,
    pub remembered_index: usize,
    pub selected_index: usize,
    pub interacting: bool,
    pub flicker_timer_s: f32,
    pub flicker_accum_s: f32,
    pub magenta_visible: bool,
    pub fade_out_timer_s: f32,
    pub cam_follow_y: f32,
    pub cam_current_y: f32,
    pub sub_screen: MainMenuSubScreen,
    pub weeks: Vec<StoryWeekEntry>,
    pub week_idx: usize,
    /// Selected Story Mode difficulty id; kept across weeks that have it.
    pub story_difficulty: String,
    /// Selected Story Mode variation id (defaults to `"default"`).
    pub selected_story_variation: String,
    pub songs: Vec<FreeplaySongEntry>,
    pub song_idx: usize,
    /// Every difficulty found in Freeplay songs (lowercase); one is selected for all songs.
    pub freeplay_diffs: Vec<String>,
    pub freeplay_diff_idx: usize,
    pub options_idx: usize,
    pub rebinding_key: Option<(usize, usize)>,
    /// A mod key preference waiting for a key in Options.
    pub rebinding_mod_key: Option<ModKeyRebind>,
    pub overlay_dirty: bool,
    /// Seconds left of the confirm flash before `pending_confirm` launches.
    pub confirm_timer_s: f32,
    /// How long the running confirm flash lasts in all.
    pub confirm_total_s: f32,
    /// Fade to black that follows it.
    pub confirm_fade_s: f32,
    pub pending_confirm: Option<(PendingSongLaunch, MenuReturnScreen)>,
    /// The V-Slice Freeplay intro or exit runs: Freeplay takes no input and the main menu
    /// stays drawn behind it (V-Slice opens Freeplay as a sub-state over the main menu).
    pub freeplay_busy: bool,
    /// The V-Slice Freeplay is sliding out and uncovers this menu.
    pub freeplay_leaving: bool,
    /// The V-Slice Freeplay is fully open: nothing of this menu may show around it.
    pub freeplay_covers: bool,
    /// Back was pressed in the V-Slice Freeplay; the view plays its exit and then returns
    /// to the root menu.
    pub freeplay_back_requested: bool,
    /// Screen to open once the black wipe covers this one; input is ignored until then.
    pub pending_sub_screen: Option<MainMenuSubScreen>,
    /// The instrumental selector, open after confirming a chart with alternates.
    pub freeplay_inst_select: Option<InstrumentalSelect>,
}

impl Default for MainMenuState {
    fn default() -> Self {
        Self {
            active: false,
            remembered_index: 0,
            selected_index: 0,
            interacting: false,
            flicker_timer_s: 0.0,
            flicker_accum_s: 0.0,
            magenta_visible: false,
            fade_out_timer_s: 0.0,
            cam_follow_y: 0.0,
            cam_current_y: 0.0,
            sub_screen: MainMenuSubScreen::Root,
            weeks: Vec::new(),
            week_idx: 0,
            story_difficulty: "normal".to_string(),
            selected_story_variation: "default".to_string(),
            songs: Vec::new(),
            song_idx: 0,
            freeplay_diffs: Vec::new(),
            freeplay_diff_idx: 0,
            options_idx: 0,
            rebinding_key: None,
            rebinding_mod_key: None,
            overlay_dirty: false,
            confirm_timer_s: 0.0,
            confirm_total_s: 0.0,
            confirm_fade_s: CONFIRM_FADE_S,
            pending_confirm: None,
            freeplay_busy: false,
            freeplay_leaving: false,
            freeplay_covers: false,
            freeplay_back_requested: false,
            pending_sub_screen: None,
            freeplay_inst_select: None,
        }
    }
}

impl MainMenuState {
    /// Level id and difficulty selected in Story Mode.
    pub(crate) fn story_selection(&self) -> (&str, &str) {
        let level = self.weeks.get(self.week_idx).map_or("", |w| w.id.as_str());
        (level, self.story_diff())
    }

    /// Selected Story Mode variation id (never empty; defaults to `"default"`).
    pub(crate) fn story_variation(&self) -> &str {
        if self.selected_story_variation.is_empty() {
            "default"
        } else {
            &self.selected_story_variation
        }
    }

    /// Resets `selected_story_variation` to the selected week's first registered variation, or
    /// `"default"` if none are registered.
    pub(crate) fn reset_story_variation(
        &mut self,
        look: Option<&super::menu_scripts::MenuScriptLook>,
    ) {
        let first = self
            .weeks
            .get(self.week_idx)
            .and_then(|w| look.and_then(|l| l.story_level_variations(&w.id)))
            .and_then(|vars| vars.first())
            .map(String::as_str)
            .unwrap_or("default");
        self.selected_story_variation = first.to_string();
    }

    /// Cycles `selected_story_variation` within the selected week's registered variations when
    /// it has more than one. Returns `true` if the variation changed.
    pub(crate) fn cycle_story_variation(
        &mut self,
        look: Option<&super::menu_scripts::MenuScriptLook>,
    ) -> bool {
        let Some(week) = self.weeks.get(self.week_idx) else {
            return false;
        };
        let Some(vars) = look.and_then(|l| l.story_level_variations(&week.id)) else {
            return false;
        };
        if vars.len() <= 1 {
            return false;
        }
        let cur_idx = vars
            .iter()
            .position(|v| v.eq_ignore_ascii_case(self.story_variation()))
            .unwrap_or(0);
        let next = &vars[(cur_idx + 1) % vars.len()];
        self.selected_story_variation = next.clone();
        true
    }

    /// Difficulty selected in Freeplay (lowercase).
    pub(crate) fn freeplay_diff(&self) -> &str {
        self.freeplay_diffs
            .get(self.freeplay_diff_idx)
            .map_or("normal", String::as_str)
    }

    /// Indexes of the Freeplay songs that have the selected difficulty (all songs if none has it).
    pub(crate) fn freeplay_visible(&self) -> Vec<usize> {
        let diff = self.freeplay_diff();
        let visible: Vec<usize> = self
            .songs
            .iter()
            .enumerate()
            .filter(|(_, s)| s.difficulties.iter().any(|d| d == diff))
            .map(|(i, _)| i)
            .collect();
        if visible.is_empty() {
            (0..self.songs.len()).collect()
        } else {
            visible
        }
    }

    /// Indexes of the visible Freeplay songs (excluding script-hidden ones), stably sorted by
    /// `(look.freeplay_priority(&song.id), original_index)`.
    pub(crate) fn freeplay_visible_sorted(
        &self,
        look: &super::menu_scripts::MenuScriptLook,
    ) -> Vec<usize> {
        let mut visible: Vec<usize> = self
            .freeplay_visible()
            .into_iter()
            .filter(|&i| !look.is_freeplay_hidden(&self.songs[i].id))
            .collect();
        visible.sort_by_key(|&i| (look.freeplay_priority(&self.songs[i].id), i));
        visible
    }

    /// Keeps `song_idx` on a visible song after the difficulty filter changed.
    fn clamp_freeplay_selection(&mut self) {
        let visible = self.freeplay_visible();
        if !visible.contains(&self.song_idx) {
            self.song_idx = visible.first().copied().unwrap_or(0);
        }
    }

    /// Difficulties the selected Story Mode week offers.
    pub(crate) fn story_difficulties(&self) -> &[String] {
        self.weeks
            .get(self.week_idx)
            .map_or(&[][..], |w| w.difficulties.as_slice())
    }

    /// Story Mode difficulty (lowercase): the selected one when the week has it, else the
    /// week's last one.
    pub(crate) fn story_diff(&self) -> &str {
        let diffs = self.story_difficulties();
        if diffs.is_empty() || diffs.contains(&self.story_difficulty) {
            return &self.story_difficulty;
        }
        diffs.last().map_or("normal", String::as_str)
    }

    /// Difficulty a Story Mode launch plays: [`Self::story_diff`] with the selected variation's
    /// prefix (`pico-hard`), which is also the key the level score is saved under.
    pub(crate) fn story_launch_difficulty(&self) -> String {
        let variation = self.story_variation();
        let base_diff = self.story_diff();
        if variation != "default" && !base_diff.starts_with(&format!("{variation}-")) {
            format!("{variation}-{base_diff}")
        } else {
            base_diff.to_string()
        }
    }

    /// Moves the Story Mode difficulty by `step` within the week's own list, wrapping; a week
    /// with one difficulty cannot change it. Returns whether the selection changed.
    pub(crate) fn step_story_difficulty(&mut self, step: isize) -> bool {
        let diffs = self.story_difficulties();
        let current = self.story_diff();
        let Some(idx) = diffs.iter().position(|d| d == current) else {
            return false;
        };
        let n = diffs.len() as isize;
        let next = (idx as isize + step).rem_euclid(n) as usize;
        let Some(next) = diffs.get(next).cloned() else {
            return false;
        };
        let changed = next != current;
        self.story_difficulty = next;
        changed
    }

    /// Adopts the difficulty the newly selected week shows, so it is kept from then on.
    pub(crate) fn settle_story_difficulty(&mut self) {
        self.story_difficulty = self.story_diff().to_string();
    }

    /// True while a selection flashes before the song starts.
    fn start_confirm(
        &mut self,
        launch: PendingSongLaunch,
        back_to: MenuReturnScreen,
        flash_s: f32,
        fade_s: f32,
    ) {
        self.pending_confirm = Some((launch, back_to));
        self.confirm_timer_s = flash_s;
        self.confirm_total_s = flash_s;
        self.confirm_fade_s = fade_s;
    }

    pub(crate) fn confirming(&self) -> bool {
        self.confirm_timer_s > 0.0
    }
}

#[derive(bevy::ecs::system::SystemParam)]
pub struct MainMenuQueries<'w, 's> {
    entities: Query<'w, 's, Entity, With<MainMenuEntity>>,
    items_q: Query<
        'w,
        's,
        (
            &'static MainMenuItemVisual,
            &'static mut Sprite,
            &'static mut AnimationController,
            &'static mut Transform,
            &'static mut Visibility,
        ),
    >,
    mag_q: Query<
        'w,
        's,
        &'static mut Visibility,
        (
            With<MainMenuMagentaBg>,
            Without<MainMenuItemVisual>,
            Without<MainMenuSubOverlay>,
            Without<MainMenuOverlayText>,
        ),
    >,
    bg_q: Query<'w, 's, (&'static MainMenuBg, &'static mut Transform), Without<MainMenuItemVisual>>,
    sub_bg_q: Query<
        'w,
        's,
        &'static mut Visibility,
        (
            With<MainMenuSubOverlay>,
            Without<MainMenuItemVisual>,
            Without<MainMenuMagentaBg>,
            Without<MainMenuOverlayText>,
        ),
    >,
    sub_txt_q: Query<
        'w,
        's,
        (&'static mut Text2d, &'static mut Visibility),
        (
            With<MainMenuOverlayText>,
            Without<MainMenuSubOverlay>,
            Without<MainMenuItemVisual>,
            Without<MainMenuMagentaBg>,
        ),
    >,
}

#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct MainMenuScriptParams<'w> {
    look: Option<ResMut<'w, super::menu_scripts::MenuScriptLook>>,
    runtime: Option<ResMut<'w, super::menu_scripts::MenuScriptRuntime>>,
    mod_store: Option<ResMut<'w, crate::mods::ModStore>>,
    freeplay_model: Option<ResMut<'w, super::freeplay::FreeplayModel>>,
    fade: Option<ResMut<'w, super::screen_fade::ScreenFade>>,
}

/// Opens `target` behind the black wipe, or at once when there is none.
fn fade_to_sub_screen(
    menu: &mut MainMenuState,
    fade: Option<&mut super::screen_fade::ScreenFade>,
    target: MainMenuSubScreen,
) {
    match fade {
        Some(fade) => {
            fade.start();
            menu.pending_sub_screen = Some(target);
        }
        None => {
            menu.sub_screen = target;
            menu.overlay_dirty = true;
        }
    }
}

/// Whether a main menu item shows behind the V-Slice Freeplay: only the chosen one while it
/// slides in, all of them while it slides out.
pub(crate) fn shown_behind_freeplay(busy: bool, leaving: bool, selected: bool) -> bool {
    leaving || (busy && selected)
}

#[allow(clippy::too_many_arguments)]
pub fn tick_main_menu_system(
    time: Res<Time>,
    mut commands: Commands,
    mods: Res<ModRegistry>,
    asset_server: Res<AssetServer>,
    mut layouts: ResMut<Assets<TextureAtlasLayout>>,
    keys: Res<ButtonInput<KeyCode>>,
    controls: Res<Controls>,
    preferences: Option<Res<crate::core::preferences::UserPreferences>>,
    device_caps: Option<Res<DeviceCapabilities>>,
    quick_panel: Option<Res<crate::ui::QuickPanelState>>,
    mut scripts: MainMenuScriptParams,
    mut app_scene: ResMut<AppScene>,
    mut shared: ResMut<MenuSharedState>,
    mut menu: ResMut<MainMenuState>,
    mut queries: MainMenuQueries,
) {
    let look = scripts.look.as_deref();
    if app_scene.current != ActiveScene::MainMenu {
        if menu.active {
            cleanup_main_menu(&mut commands, &mut menu, &queries.entities);
            shared.request_heap_trim();
        }
        return;
    }

    let dt = time.delta_secs().min(0.1);

    if !menu.active {
        menu.active = true;
        menu.weeks = load_story_weeks(&mods);
        if let Some(look) = look {
            // Stable: levels with the same priority keep the base-game-then-mods order.
            menu.weeks
                .sort_by_key(|week| look.story_level_priority(&week.id));
        }
        menu.songs = load_freeplay_songs(&mods, &menu.weeks);
        menu.week_idx = menu.week_idx.min(menu.weeks.len().saturating_sub(1));
        menu.settle_story_difficulty();
        menu.reset_story_variation(look);
        let previous_diff = menu.freeplay_diffs.get(menu.freeplay_diff_idx).cloned();
        menu.freeplay_diffs = collect_freeplay_difficulties(&menu.songs);
        let wanted = previous_diff.unwrap_or_else(|| "normal".to_string());
        menu.freeplay_diff_idx = menu
            .freeplay_diffs
            .iter()
            .position(|d| *d == wanted)
            .unwrap_or(0);
        menu.song_idx = menu.song_idx.min(menu.songs.len().saturating_sub(1));
        menu.clamp_freeplay_selection();
        menu.sub_screen = match app_scene.return_screen {
            MenuReturnScreen::Root => MainMenuSubScreen::Root,
            MenuReturnScreen::StorySelect => MainMenuSubScreen::StorySelect,
            MenuReturnScreen::FreeplaySelect => MainMenuSubScreen::FreeplaySelect,
        };
        app_scene.return_screen = MenuReturnScreen::Root;
        menu.overlay_dirty = true;
        spawn_main_menu_root(
            &mut commands,
            &mods,
            &asset_server,
            &mut layouts,
            &mut menu,
            &mut shared,
        );
        return;
    }

    // Smoothly track cam_follow_y
    let lerp_t = (1.0 - (1.0 - 0.06_f32).powf(dt * 60.0)).clamp(0.0, 1.0);
    menu.cam_current_y += (menu.cam_follow_y - menu.cam_current_y) * lerp_t;

    for (bg, mut tf) in &mut queries.bg_q {
        tf.translation.y = -menu.cam_current_y * bg.0;
    }

    // Step item animations + positions
    let fade_alpha = if menu.interacting && menu.fade_out_timer_s > 0.0 {
        (menu.fade_out_timer_s / 0.4).clamp(0.0, 1.0)
    } else if menu.pending_sub_screen.is_some() {
        0.0
    } else {
        1.0
    };
    for (item, mut spr, ctrl, mut tf, mut vis) in &mut queries.items_q {
        if let Some(idx) = ctrl.current_atlas_index() {
            set_atlas_index(&mut spr, idx);
        }
        // Trimmed "selected" frames differ in size: place each one by its untrimmed frame so
        // the item stays still while its animation plays (Flixel applies the frame offset).
        let off = ctrl.current_frame_offset();
        tf.translation.x = off[0];
        tf.translation.y = item.base_y_world - menu.cam_current_y * 0.4 + off[1];
        tf.rotation = if ctrl.current_frame_rotated() {
            Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)
        } else {
            Quat::IDENTITY
        };
        if menu.sub_screen != MainMenuSubScreen::Root {
            let selected = item.index == menu.selected_index;
            *vis = if shown_behind_freeplay(menu.freeplay_busy, menu.freeplay_leaving, selected) {
                spr.color = Color::WHITE;
                Visibility::Visible
            } else {
                Visibility::Hidden
            };
        } else if menu.interacting || menu.pending_sub_screen.is_some() {
            if item.index == menu.selected_index {
                *vis = Visibility::Visible;
                spr.color = Color::WHITE;
            } else {
                *vis = Visibility::Visible;
                spr.color = Color::srgba(1.0, 1.0, 1.0, fade_alpha);
            }
        } else {
            *vis = Visibility::Visible;
            spr.color = Color::WHITE;
        }
    }

    // The black wipe is covering this screen; the next one opens behind it.
    if let Some(target) = menu.pending_sub_screen {
        if scripts.fade.as_deref().is_none_or(|f| f.is_covered()) {
            menu.pending_sub_screen = None;
            menu.sub_screen = target;
            menu.overlay_dirty = true;
        }
        return;
    }

    // Magenta flicker during item confirm
    if menu.interacting {
        if menu.flicker_timer_s > 0.0 {
            menu.flicker_timer_s = (menu.flicker_timer_s - dt).max(0.0);
            menu.flicker_accum_s += dt;
            if menu.flicker_accum_s >= 0.15 {
                menu.flicker_accum_s -= 0.15;
                menu.magenta_visible = !menu.magenta_visible;
            }
        } else {
            menu.magenta_visible = false;
        }
        for mut vis in &mut queries.mag_q {
            *vis = if menu.magenta_visible {
                Visibility::Visible
            } else {
                Visibility::Hidden
            };
        }

        menu.fade_out_timer_s -= dt;
        if menu.fade_out_timer_s <= 0.0 {
            menu.interacting = false;
            menu.magenta_visible = false;
            for mut vis in &mut queries.mag_q {
                *vis = Visibility::Hidden;
            }
            match menu.selected_index {
                0 => fade_to_sub_screen(
                    &mut menu,
                    scripts.fade.as_deref_mut(),
                    MainMenuSubScreen::StorySelect,
                ),
                1 => menu.sub_screen = MainMenuSubScreen::FreeplaySelect,
                2 => {
                    // Merch stays on menu
                }
                3 => menu.sub_screen = MainMenuSubScreen::Options,
                4 => menu.sub_screen = MainMenuSubScreen::Credits,
                _ => {}
            }
            menu.overlay_dirty = true;
        }
        return;
    }

    // Sync subscreen overlay visibility & text
    let show_overlay = uses_shared_overlay(menu.sub_screen);
    for mut vis in &mut queries.sub_bg_q {
        *vis = if show_overlay {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
    if menu.overlay_dirty {
        menu.overlay_dirty = false;
        let body = format_subscreen_text(&menu);
        for (mut t2d, mut vis) in &mut queries.sub_txt_q {
            **t2d = body.clone();
            *vis = if show_overlay {
                Visibility::Visible
            } else {
                Visibility::Hidden
            };
        }
    }

    // A confirmed week/song flashes first (Genesis Engine timing), then launches.
    if menu.confirming() {
        menu.confirm_timer_s = (menu.confirm_timer_s - dt).max(0.0);
        if menu.confirm_timer_s <= 0.0
            && let Some((launch, return_screen)) = menu.pending_confirm.take()
        {
            app_scene.return_screen = return_screen;
            app_scene.pending_launch = Some(launch);
            shared.transition_to(ActiveScene::Play, menu.confirm_fade_s);
        }
        return;
    }
    // Fading out to a song, or the screen is still loading: nothing else can be chosen.
    if shared.pending_scene.is_some() || scripts.fade.as_deref().is_some_and(|f| f.blocks_input()) {
        return;
    }

    if quick_panel.is_some_and(|qp| qp.is_open()) {
        return;
    }

    let up_hit = controls.just_pressed(&keys, Action::UiUp)
        || keys.just_pressed(KeyCode::ArrowUp)
        || keys.just_pressed(KeyCode::KeyW);
    let down_hit = controls.just_pressed(&keys, Action::UiDown)
        || keys.just_pressed(KeyCode::ArrowDown)
        || keys.just_pressed(KeyCode::KeyS);
    let left_hit = controls.just_pressed(&keys, Action::UiLeft)
        || keys.just_pressed(KeyCode::ArrowLeft)
        || keys.just_pressed(KeyCode::KeyA);
    let right_hit = controls.just_pressed(&keys, Action::UiRight)
        || keys.just_pressed(KeyCode::ArrowRight)
        || keys.just_pressed(KeyCode::KeyD);
    let accept_hit = controls.just_pressed(&keys, Action::Accept)
        || keys.just_pressed(KeyCode::Enter)
        || keys.just_pressed(KeyCode::Space);
    let back_hit = controls.just_pressed(&keys, Action::Back)
        || keys.just_pressed(KeyCode::Escape)
        || keys.just_pressed(KeyCode::Backspace);

    let vslice_view = menu.sub_screen == MainMenuSubScreen::FreeplaySelect
        && scripts
            .freeplay_model
            .as_deref()
            .is_some_and(|m| m.view_mode == super::freeplay::FreeplayViewMode::VSlice);
    // A menu script's `load_song` starts its song from any of these screens.
    freeplay_confirm::start_requested_launch(
        &mut commands,
        &mods,
        &asset_server,
        &mut menu,
        &mut scripts,
        vslice_view,
    );
    if menu.confirming() {
        return;
    }
    let look = scripts.look.as_deref();

    match menu.sub_screen {
        MainMenuSubScreen::Root => {
            let count = MENU_ITEM_DEFS.len();
            let mut changed = false;
            if up_hit {
                menu.selected_index = (menu.selected_index + count - 1) % count;
                changed = true;
            } else if down_hit {
                menu.selected_index = (menu.selected_index + 1) % count;
                changed = true;
            }
            if changed {
                play_menu_sfx(&mut commands, &mods, &asset_server, SCROLL_SFX_PATH, 0.7);
                for (item, _, mut ctrl, _, _) in &mut queries.items_q {
                    if item.index == menu.selected_index {
                        ctrl.play("selected", true, false, 0);
                        menu.cam_follow_y = item.base_y_world;
                    } else {
                        ctrl.play("idle", true, false, 0);
                    }
                }
            }
            if accept_hit {
                menu.remembered_index = menu.selected_index;
                menu.interacting = true;
                menu.flicker_timer_s = 1.1;
                menu.flicker_accum_s = 0.0;
                menu.magenta_visible = true;
                menu.fade_out_timer_s = 0.4;
                play_menu_sfx(&mut commands, &mods, &asset_server, CONFIRM_SFX_PATH, 0.7);
            } else if back_hit {
                menu.remembered_index = menu.selected_index;
                play_menu_sfx(&mut commands, &mods, &asset_server, CANCEL_SFX_PATH, 0.7);
                shared.transition_to(ActiveScene::Title, 0.35);
            }
        }
        MainMenuSubScreen::StorySelect => {
            let count = menu.weeks.len().max(1);
            let cycle_var_hit =
                keys.just_pressed(KeyCode::KeyQ) || keys.just_pressed(KeyCode::KeyE);
            if up_hit {
                menu.week_idx = (menu.week_idx + count - 1) % count;
                menu.settle_story_difficulty();
                menu.reset_story_variation(look);
                menu.overlay_dirty = true;
                play_menu_sfx(&mut commands, &mods, &asset_server, SCROLL_SFX_PATH, 0.7);
            } else if down_hit {
                menu.week_idx = (menu.week_idx + 1) % count;
                menu.settle_story_difficulty();
                menu.reset_story_variation(look);
                menu.overlay_dirty = true;
                play_menu_sfx(&mut commands, &mods, &asset_server, SCROLL_SFX_PATH, 0.7);
            } else if left_hit || right_hit {
                // Only the week's own difficulties cycle; with one there is nothing to change.
                if menu.step_story_difficulty(if left_hit { -1 } else { 1 }) {
                    menu.overlay_dirty = true;
                    play_menu_sfx(&mut commands, &mods, &asset_server, SCROLL_SFX_PATH, 0.7);
                }
            } else if cycle_var_hit {
                if menu.cycle_story_variation(look) {
                    menu.overlay_dirty = true;
                    play_menu_sfx(&mut commands, &mods, &asset_server, SCROLL_SFX_PATH, 0.7);
                }
            } else if accept_hit {
                if let Some(week) = menu.weeks.get(menu.week_idx) {
                    let override_songs = look
                        .and_then(|l| l.story_level_override(&week.id))
                        .and_then(|ov| ov.songs.as_ref())
                        .filter(|s| !s.is_empty());
                    let songs = override_songs.unwrap_or(&week.songs);
                    if let Some(first_song) = songs.first() {
                        let variation = menu.story_variation().to_string();
                        let difficulty = menu.story_launch_difficulty();
                        let launch = PendingSongLaunch {
                            song_id: first_song.clone(),
                            difficulty,
                            variation,
                            instrumental: String::new(),
                            story_mode: true,
                            playlist_songs: songs.clone(),
                            level_title: Some(week.name.clone()),
                            level_id: Some(week.id.clone()),
                            replay: None,
                        };
                        play_menu_sfx(&mut commands, &mods, &asset_server, CONFIRM_SFX_PATH, 0.7);
                        menu.start_confirm(
                            launch,
                            MenuReturnScreen::StorySelect,
                            STORY_CONFIRM_S,
                            CONFIRM_FADE_S,
                        );
                    }
                }
            } else if back_hit {
                fade_to_sub_screen(
                    &mut menu,
                    scripts.fade.as_deref_mut(),
                    MainMenuSubScreen::Root,
                );
                play_menu_sfx(&mut commands, &mods, &asset_server, CANCEL_SFX_PATH, 0.7);
            }
        }
        MainMenuSubScreen::FreeplaySelect => {
            if menu.freeplay_busy
                || menu.freeplay_back_requested
                || scripts
                    .freeplay_model
                    .as_deref()
                    .is_some_and(|m| m.replays_open)
            {
                return;
            }
            if menu.freeplay_inst_select.is_some() {
                freeplay_confirm::update_instrumental_select(
                    &mut commands,
                    &mods,
                    &asset_server,
                    &mut menu,
                    &mut scripts,
                    [left_hit, right_hit, accept_hit, back_hit],
                    vslice_view,
                );
                return;
            }
            let dt_s = time.delta_secs().min(0.1);
            let vslice_model = scripts
                .freeplay_model
                .as_deref_mut()
                .filter(|m| m.view_mode == super::freeplay::FreeplayViewMode::VSlice);
            // The V-Slice view lists fewer songs than the Genesis one (character, letter sort)
            // and adds the Random capsule: it navigates the very list it draws.
            let vslice = vslice_model.is_some();
            let mut moved = false;
            let mut chosen = None;
            let mut random = false;
            if let Some(model) = vslice_model {
                let up_held = controls.pressed(&keys, Action::UiUp)
                    || keys.any_pressed([KeyCode::ArrowUp, KeyCode::KeyW]);
                let down_held = controls.pressed(&keys, Action::UiDown)
                    || keys.any_pressed([KeyCode::ArrowDown, KeyCode::KeyS]);
                let step = model
                    .hold_scroll
                    .update(up_held != down_held, up_hit != down_hit, dt_s);
                if step {
                    let up = if up_hit != down_hit { up_hit } else { up_held };
                    let mut song_idx = menu.song_idx;
                    model.step_selection(&mut song_idx, if up { -1 } else { 1 });
                    menu.song_idx = song_idx;
                    moved = true;
                }
                random = model.random_selected;
                if accept_hit && random {
                    let playable: Vec<usize> = model
                        .list
                        .iter()
                        .copied()
                        .filter(|&i| {
                            menu.songs
                                .get(i)
                                .is_some_and(|s| look.is_none_or(|l| !l.is_freeplay_locked(&s.id)))
                        })
                        .collect();
                    chosen = super::freeplay::FreeplayModel::pick_random(playable.len())
                        .and_then(|i| playable.get(i).copied());
                } else if accept_hit {
                    chosen = Some(menu.song_idx).filter(|i| model.list.contains(i));
                }
            } else {
                let visible = match look {
                    Some(l) => menu.freeplay_visible_sorted(l),
                    None => menu.freeplay_visible(),
                };
                if (up_hit || down_hit) && !visible.is_empty() {
                    let pos = visible
                        .iter()
                        .position(|&i| i == menu.song_idx)
                        .unwrap_or(0);
                    let count = visible.len();
                    let next = if up_hit {
                        (pos + count - 1) % count
                    } else {
                        (pos + 1) % count
                    };
                    if let Some(&song) = visible.get(next) {
                        menu.song_idx = song;
                    }
                    moved = true;
                }
                chosen = (accept_hit && !visible.is_empty()).then_some(menu.song_idx);
            }
            if moved {
                menu.overlay_dirty = true;
                play_menu_sfx(&mut commands, &mods, &asset_server, SCROLL_SFX_PATH, 0.7);
            } else if left_hit || right_hit {
                let n = menu.freeplay_diffs.len().max(1);
                menu.freeplay_diff_idx = if left_hit {
                    (menu.freeplay_diff_idx + n - 1) % n
                } else {
                    (menu.freeplay_diff_idx + 1) % n
                };
                // The V-Slice view moves the selection itself when it updates its list.
                if !vslice {
                    menu.clamp_freeplay_selection();
                }
                menu.overlay_dirty = true;
                play_menu_sfx(&mut commands, &mods, &asset_server, SCROLL_SFX_PATH, 0.7);
            } else if accept_hit {
                match chosen.filter(|&i| {
                    menu.songs
                        .get(i)
                        .is_some_and(|entry| !look.is_some_and(|l| l.is_freeplay_locked(&entry.id)))
                }) {
                    Some(song_idx) => freeplay_confirm::accept_freeplay_song(
                        &mut commands,
                        &mods,
                        &asset_server,
                        &mut menu,
                        &mut scripts,
                        song_idx,
                        random,
                        vslice,
                    ),
                    // Locked, or Random with nothing to pick from.
                    _ => play_menu_sfx(&mut commands, &mods, &asset_server, CANCEL_SFX_PATH, 0.7),
                }
            }
            if back_hit {
                if vslice {
                    // The V-Slice view slides everything out first (`goBack`).
                    menu.freeplay_back_requested = true;
                } else {
                    menu.sub_screen = MainMenuSubScreen::Root;
                    menu.overlay_dirty = true;
                }
                play_menu_sfx(&mut commands, &mods, &asset_server, CANCEL_SFX_PATH, 0.7);
            }
        }
        MainMenuSubScreen::Options => {
            if let Some((lane, slot)) = menu.rebinding_key {
                if keys.just_pressed(KeyCode::Escape) {
                    menu.rebinding_key = None;
                    menu.overlay_dirty = true;
                    play_menu_sfx(&mut commands, &mods, &asset_server, CANCEL_SFX_PATH, 0.7);
                } else if let Some(&pressed) = keys.get_just_pressed().find(|k| {
                    crate::input::parse_keycode(&crate::input::keycode_pref_name(**k)).is_some()
                }) {
                    if let Some(p) = preferences.as_deref() {
                        p.set_note_keybind(lane, slot, Some(pressed));
                    }
                    menu.rebinding_key = None;
                    menu.overlay_dirty = true;
                    play_menu_sfx(&mut commands, &mods, &asset_server, CONFIRM_SFX_PATH, 0.7);
                }
                return;
            }
            if let Some(rebind) = menu.rebinding_mod_key.clone() {
                if keys.just_pressed(KeyCode::Escape) {
                    menu.rebinding_mod_key = None;
                    menu.overlay_dirty = true;
                    play_menu_sfx(&mut commands, &mods, &asset_server, CANCEL_SFX_PATH, 0.7);
                } else if let Some(&pressed) = keys.get_just_pressed().find(|k| {
                    crate::input::parse_keycode(&crate::input::keycode_pref_name(**k)).is_some()
                }) {
                    if let Some(p) = preferences.as_deref() {
                        p.set_mod_pref_key(&rebind.mod_id, &rebind.key, rebind.slot, Some(pressed));
                    }
                    menu.rebinding_mod_key = None;
                    menu.overlay_dirty = true;
                    play_menu_sfx(&mut commands, &mods, &asset_server, CONFIRM_SFX_PATH, 0.7);
                }
                return;
            }
            // Q/E (or Page Up/Down) jump between the category tabs.
            let prev_tab = keys.just_pressed(KeyCode::KeyQ) || keys.just_pressed(KeyCode::PageUp);
            let next_tab = keys.just_pressed(KeyCode::KeyE) || keys.just_pressed(KeyCode::PageDown);
            if !(up_hit
                || down_hit
                || left_hit
                || right_hit
                || accept_hit
                || back_hit
                || prev_tab
                || next_tab)
            {
                return;
            }
            let caps = device_caps.as_deref().copied().unwrap_or_default();
            let items = build_options_items_for_caps(&app_scene, preferences.as_deref(), caps);
            let total_options = items.len().max(1);
            if menu.options_idx >= total_options {
                menu.options_idx = total_options - 1;
            }
            if prev_tab || next_tab {
                let dir = if prev_tab { -1 } else { 1 };
                menu.options_idx = options_category_jump(&items, menu.options_idx, dir);
                menu.overlay_dirty = true;
                play_menu_sfx(&mut commands, &mods, &asset_server, SCROLL_SFX_PATH, 0.7);
                return;
            }
            let action = items.get(menu.options_idx).map(|item| item.action.clone());
            let keybind_lane = match action {
                Some(OptionsAction::KeybindLane(lane)) => Some(lane),
                _ => None,
            };
            let mod_key = match &action {
                Some(OptionsAction::ModPref { mod_id, key })
                    if preferences
                        .as_deref()
                        .is_some_and(|p| p.is_mod_key_pref(mod_id, key)) =>
                {
                    Some((mod_id.clone(), key.clone()))
                }
                _ => None,
            };
            if up_hit {
                menu.options_idx = (menu.options_idx + total_options - 1) % total_options;
                menu.overlay_dirty = true;
                play_menu_sfx(&mut commands, &mods, &asset_server, SCROLL_SFX_PATH, 0.7);
            } else if down_hit {
                menu.options_idx = (menu.options_idx + 1) % total_options;
                menu.overlay_dirty = true;
                play_menu_sfx(&mut commands, &mods, &asset_server, SCROLL_SFX_PATH, 0.7);
            } else if let Some(lane) = keybind_lane
                && keys.just_pressed(KeyCode::Backspace)
            {
                if let Some(p) = preferences.as_deref() {
                    p.set_note_keybind(lane, 1, None);
                }
                menu.overlay_dirty = true;
                play_menu_sfx(&mut commands, &mods, &asset_server, CANCEL_SFX_PATH, 0.5);
            } else if let Some(lane) = keybind_lane
                && (accept_hit || right_hit)
            {
                let slot = usize::from(right_hit && !accept_hit);
                menu.rebinding_key = Some((lane, slot));
                menu.overlay_dirty = true;
                play_menu_sfx(&mut commands, &mods, &asset_server, SCROLL_SFX_PATH, 0.7);
            } else if let Some((mod_id, key)) = &mod_key
                && keys.just_pressed(KeyCode::Backspace)
            {
                if let Some(p) = preferences.as_deref() {
                    p.set_mod_pref_key(mod_id, key, 1, None);
                }
                menu.overlay_dirty = true;
                play_menu_sfx(&mut commands, &mods, &asset_server, CANCEL_SFX_PATH, 0.5);
            } else if let Some((mod_id, key)) = mod_key
                && (accept_hit || right_hit)
            {
                let slot = usize::from(right_hit && !accept_hit);
                menu.rebinding_mod_key = Some(ModKeyRebind { mod_id, key, slot });
                menu.overlay_dirty = true;
                play_menu_sfx(&mut commands, &mods, &asset_server, SCROLL_SFX_PATH, 0.7);
            } else if accept_hit && action == Some(OptionsAction::ControllerSetup) {
                menu.sub_screen = MainMenuSubScreen::ControllerSetup;
                menu.overlay_dirty = true;
                play_menu_sfx(&mut commands, &mods, &asset_server, CONFIRM_SFX_PATH, 0.7);
            } else if left_hit || right_hit || accept_hit {
                let dir = if left_hit { -1 } else { 1 };
                if let Some(action) = &action {
                    apply_option_action(action, dir, &mut app_scene, preferences.as_deref());
                }
                menu.overlay_dirty = true;
                play_menu_sfx(&mut commands, &mods, &asset_server, CONFIRM_SFX_PATH, 0.5);
            } else if back_hit {
                menu.rebinding_key = None;
                menu.rebinding_mod_key = None;
                menu.sub_screen = MainMenuSubScreen::Root;
                menu.overlay_dirty = true;
                play_menu_sfx(&mut commands, &mods, &asset_server, CANCEL_SFX_PATH, 0.7);
            }
        }
        // Input is handled by `ui::controller_setup`, which runs after this system.
        MainMenuSubScreen::ControllerSetup => {}
        // Reads its own keys (`ui::char_select`).
        MainMenuSubScreen::CharacterSelect => {}
        MainMenuSubScreen::Credits => {
            if back_hit || accept_hit {
                menu.sub_screen = MainMenuSubScreen::Root;
                menu.overlay_dirty = true;
                play_menu_sfx(&mut commands, &mods, &asset_server, CANCEL_SFX_PATH, 0.7);
            }
        }
    }
}

pub struct MainMenuPlugin;

impl Plugin for MainMenuPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<MainMenuState>()
            .add_systems(
                Update,
                (
                    tick_main_menu_system.after(crate::animations::sprite::step_animations),
                    apply_menu_script_look.after(super::menu_scripts::tick_menu_scripts_system),
                    black_out_covered_menu.after(super::freeplay::transition::apply_vslice_movers),
                ),
            )
            .add_plugins((
                super::menu_scripts::MenuScriptsPlugin,
                super::freeplay::FreeplayPlugin,
                super::char_select::CharSelectPlugin,
                super::story_menu::StoryMenuPlugin,
                super::options_menu::OptionsMenuPlugin,
            ));
    }
}
