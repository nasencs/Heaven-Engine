//! Story Mode screen in the Genesis Engine style: black top bar with the level score and
//! week name, the week-coloured band with the dancing character props, the stacked week
//! title images, the pink track list and the difficulty selector with arrows.
//!
//! Input and song launching stay in `ui::main_menu`; this module only draws `MainMenuState`.

use bevy::prelude::*;
use bevy::sprite::Anchor;
use bevy::text::{Justify, TextBounds};

use crate::animations::{AnimationController, BaseAnimationData};
use crate::core::save::{GameSave, score_key};
use crate::input::{Action, Controls};
use crate::mods::ModRegistry;
use crate::utils::constants::{SCREEN_HEIGHT, SCREEN_WIDTH};
use crate::utils::ecs::set_atlas_index;

use super::genesis_style::{
    TRACKS_PINK, flx, lerp_factor, lerp_rgb, load_menu_image, pixel_snapped_center, png_size,
    rect_tl, vcr_font, vcr_text, week_rgb,
};
use super::main_menu::{LevelPropData, MainMenuState, MainMenuSubScreen, StoryWeekEntry};
use super::menu_scripts::MenuScriptLook;
use super::menu_shared::{
    ActiveScene, AppScene, MENU_BPM, load_sparrow_sprite_with_size, load_sparrow_texture,
};
use super::screen_fade::{ScreenFade, tick_screen_fade_system};

const ARROWS_PATH: &str = "ui/story-mode/arrows";

const Z_BG: f32 = 30.0;
const Z_TITLES: f32 = 31.0;
const Z_BAND: f32 = 32.0;
const Z_PROPS: f32 = 33.0;
const Z_TOP: f32 = 36.0;
const Z_UI: f32 = 37.0;

const TOP_BAR_H: f32 = 56.0;
const BAND_H: f32 = 400.0;
const TITLE_CENTER_Y: f32 = 520.0;
const TITLE_PADDING: f32 = 30.0;
const TITLE_UNSELECTED_ALPHA: f32 = 0.6;
const TITLE_FLASH_FPS: f32 = 24.0;
const TITLE_FLASH_TINT: Color = Color::srgb(0.2, 1.0, 1.0);

const TRACKS_Y: f32 = 480.0;
/// Centre x of the track list.
const TRACKS_X: f32 = SCREEN_WIDTH * 0.5 - SCREEN_WIDTH * 0.33;
/// Space kept between the track list and the screen edge or the week titles.
const TRACKS_MARGIN: f32 = 12.0;
/// The track list never gets narrower than this, however wide the titles are.
const TRACKS_MIN_W: f32 = 240.0;
/// Updates the loaded images get to reach the GPU before the screen is uncovered.
const READY_FRAMES: u32 = 2;
const DIFF_Y: f32 = 525.0;
const DIFF_LEFT_X: f32 = SCREEN_WIDTH - 390.0;
const DIFF_RIGHT_X: f32 = SCREEN_WIDTH - 30.0;
const DIFF_TWEEN_S: f32 = 0.07;
const DIFF_DROP_PX: f32 = 15.0;

const VAR_ARROWS_Y: f32 = DIFF_Y + 100.0;
const VAR_ARROW_LEFT_X: f32 = DIFF_LEFT_X;
const VAR_ARROW_RIGHT_X: f32 = DIFF_RIGHT_X - 30.0;
const VAR_NAMETAG_BASE_X: f32 = DIFF_RIGHT_X - 30.0 - 381.0;
const VAR_NAMETAG_BASE_Y: f32 = DIFF_Y + 100.0 - 42.0;
const VAR_NAMETAG_TWEEN_S: f32 = 0.07;
const VAR_NAMETAG_DROP_PX: f32 = 20.0;

/// Draw state of the Story Mode screen.
#[derive(Resource, Default)]
struct StoryView {
    open: bool,
    /// Consecutive updates with every image loaded; the screen shows and starts dancing at
    /// [`READY_FRAMES`].
    ready_frames: u32,
    /// Week whose props, colour target and track list are shown.
    week_shown: usize,
    /// Current centre y (Flixel) and height of each week title.
    title_y: Vec<f32>,
    title_h: Vec<f32>,
    title_w: Vec<f32>,
    /// Current image path shown for each week title.
    title_paths: Vec<String>,
    band_color: [f32; 3],
    /// Difficulty id the difficulty sprite shows.
    diff_shown: String,
    /// Variation id the variation indicator label reflects.
    variation_shown: String,
    /// Level and difficulty the level score shows (`"<level>\n<score key>"`).
    level_score_key: String,
    /// Image of the difficulty sprite (scripts can pick per level, see `MenuScriptLook`).
    diff_path: String,
    diff_tween_s: f32,
    beat_timer_s: f32,
    beat: u32,
    flash_timer_s: f32,
    flash_on: bool,
    confirm_played: bool,
    last_look_gen: u64,
    /// Active custom variation selector arrows `(atlas_path, idle_prefix, toggle_prefix)`.
    var_arrows_key: Option<(String, String, String)>,
    /// Active custom variation nametag `(level_id, variation, asset_path)`.
    var_nametag_key: Option<(String, String, String)>,
    /// Drop-in tween progress for the variation nametag.
    var_nametag_tween_s: f32,
    /// Elapsed time used to pulse the `[Q/E]` variation hint alpha.
    var_hint_time_s: f32,
    /// Prop textures of every week, held while the screen is open so switching weeks never
    /// waits for (or unloads) a texture.
    prop_textures: Vec<Handle<Image>>,
}

#[derive(Component)]
struct StoryEntity;

#[derive(Component)]
struct StoryBand;

#[derive(Component)]
struct StoryTitle(usize);

#[derive(Component)]
struct StoryDiff;

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum StoryArrow {
    Left,
    Right,
}

#[derive(Component, Clone, Copy, PartialEq, Eq)]
struct StoryVarArrow;

#[derive(Component)]
struct StoryVarNametag;

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum StoryText {
    LevelScore,
    WeekName,
    Tracks,
    Variation,
}

/// A dancing character in one prop slot of the selected week.
///
/// Slots are reused across weeks: when the next week has an equal entry in the same slot the
/// sprite is kept as is, so it neither restarts its animation nor blinks.
#[derive(Component)]
struct StoryProp {
    /// Index in the level's `props` list.
    slot: usize,
    /// Level data the sprite was built from.
    data: LevelPropData,
    /// Flixel top-left corner.
    top_left: Vec2,
    /// Untrimmed frame size.
    size: Vec2,
    scale: f32,
    dance_every: u32,
    /// Uses `danceLeft`/`danceRight` instead of `idle`.
    dances_lr: bool,
    dance_left: bool,
    /// Stands on its first dance frame until its next beat (V-Slice pauses a new `LevelProp`),
    /// so a prop that appears mid-beat does not bop twice in a row.
    resting: bool,
}

/// Replacement for a slot whose prop differs in the newly selected week. It is applied once its
/// texture has loaded, so the old sprite stays on screen instead of an empty frame.
#[derive(Component)]
struct PendingStoryProp(Option<(Sprite, AnimationController, StoryProp)>);

#[derive(bevy::ecs::system::SystemParam)]
struct StoryAssets<'w> {
    mods: Res<'w, ModRegistry>,
    asset_server: Res<'w, AssetServer>,
    layouts: ResMut<'w, Assets<TextureAtlasLayout>>,
    images: Res<'w, Assets<Image>>,
    save: Option<Res<'w, GameSave>>,
}

#[allow(clippy::type_complexity)]
#[derive(bevy::ecs::system::SystemParam)]
struct StoryQueries<'w, 's> {
    entities: Query<'w, 's, Entity, With<StoryEntity>>,
    band: Query<
        'w,
        's,
        &'static mut Sprite,
        (
            With<StoryBand>,
            Without<StoryTitle>,
            Without<StoryArrow>,
            Without<StoryDiff>,
            Without<StoryVarArrow>,
            Without<StoryVarNametag>,
            Without<StoryProp>,
        ),
    >,
    titles: Query<
        'w,
        's,
        (
            &'static StoryTitle,
            &'static mut Transform,
            &'static mut Sprite,
        ),
        (
            Without<StoryProp>,
            Without<StoryBand>,
            Without<StoryArrow>,
            Without<StoryDiff>,
            Without<StoryVarArrow>,
            Without<StoryVarNametag>,
        ),
    >,
    props: Query<
        'w,
        's,
        (
            Entity,
            &'static mut StoryProp,
            &'static mut AnimationController,
            &'static mut Transform,
            &'static mut Sprite,
            &'static mut Visibility,
        ),
        (
            Without<StoryTitle>,
            Without<StoryArrow>,
            Without<StoryDiff>,
            Without<StoryBand>,
            Without<StoryVarArrow>,
            Without<StoryVarNametag>,
        ),
    >,
    arrows: Query<
        'w,
        's,
        (
            &'static StoryArrow,
            &'static mut AnimationController,
            &'static mut Sprite,
            &'static mut Visibility,
        ),
        (
            Without<StoryProp>,
            Without<StoryVarArrow>,
            Without<StoryVarNametag>,
            Without<StoryBand>,
            Without<StoryTitle>,
            Without<StoryDiff>,
        ),
    >,
    var_arrows: Query<
        'w,
        's,
        (
            Entity,
            &'static mut AnimationController,
            &'static mut Sprite,
        ),
        (
            With<StoryVarArrow>,
            Without<StoryProp>,
            Without<StoryArrow>,
            Without<StoryBand>,
            Without<StoryTitle>,
            Without<StoryDiff>,
            Without<StoryVarNametag>,
        ),
    >,
    var_nametag: Query<
        'w,
        's,
        (Entity, &'static mut Sprite, &'static mut Transform),
        (
            With<StoryVarNametag>,
            Without<StoryProp>,
            Without<StoryArrow>,
            Without<StoryVarArrow>,
            Without<StoryBand>,
            Without<StoryTitle>,
            Without<StoryDiff>,
        ),
    >,
    diff: Query<
        'w,
        's,
        (&'static mut Sprite, &'static mut Transform),
        (
            With<StoryDiff>,
            Without<StoryArrow>,
            Without<StoryTitle>,
            Without<StoryBand>,
            Without<StoryProp>,
            Without<StoryVarArrow>,
            Without<StoryVarNametag>,
        ),
    >,
    texts: Query<
        'w,
        's,
        (
            &'static StoryText,
            &'static mut Text2d,
            &'static mut TextColor,
            Option<&'static mut TextBounds>,
        ),
    >,
}

fn difficulty_image_path(diff: &str) -> String {
    format!("ui/story-mode/difficulties/{diff}.png")
}

/// Difficulty image of the current selection: a script's choice, else the global one.
fn selected_difficulty_image(menu: &MainMenuState, look: &MenuScriptLook) -> String {
    let (level, diff) = menu.story_selection();
    look.story_diff_image(level, diff)
        .unwrap_or_else(|| difficulty_image_path(diff))
}

fn title_image_path(week: &StoryWeekEntry) -> String {
    format!("{}.png", week.title_asset)
}

/// Size of a week title image; a missing one takes a usual title's height.
fn title_size(mods: &ModRegistry, path: &str) -> Vec2 {
    png_size(mods, path).unwrap_or(Vec2::new(0.0, 80.0))
}

fn effective_title_path(week: &StoryWeekEntry, look: &MenuScriptLook) -> String {
    if let Some(title) = look
        .story_level_override(&week.id)
        .and_then(|ov| ov.title.as_deref())
        .filter(|t| !t.is_empty())
    {
        if title.to_ascii_lowercase().ends_with(".png") {
            title.to_string()
        } else {
            format!("{title}.png")
        }
    } else {
        title_image_path(week)
    }
}

fn effective_bg<'a>(week: Option<&'a StoryWeekEntry>, look: &'a MenuScriptLook) -> &'a str {
    let Some(w) = week else {
        return "";
    };
    look.story_level_override(&w.id)
        .and_then(|ov| ov.bg.as_deref())
        .filter(|bg| !bg.is_empty())
        .unwrap_or(w.background.as_str())
}

fn effective_week_name(week: Option<&StoryWeekEntry>, look: &MenuScriptLook) -> String {
    let Some(w) = week else {
        return String::new();
    };
    look.story_level_override(&w.id)
        .and_then(|ov| ov.name.as_deref())
        .filter(|n| !n.is_empty())
        .unwrap_or(w.name.as_str())
        .to_string()
}

fn effective_prop_data(
    week_id: &str,
    slot: usize,
    data: &LevelPropData,
    look: &MenuScriptLook,
) -> LevelPropData {
    let mut out = data.clone();
    if let Some(asset_path) = look
        .story_level_override(week_id)
        .and_then(|ov| ov.prop_assets.get(&slot))
        .filter(|p| !p.is_empty())
    {
        out.asset_path = asset_path.clone();
    }
    out
}

/// Track names shown under "TRACKS", honoring script track-name and song overrides.
fn tracks_text(week: Option<&StoryWeekEntry>, look: &MenuScriptLook, mods: &ModRegistry) -> String {
    let Some(w) = week else {
        return "NO TRACKS".to_string();
    };
    if let Some(tracks) = look
        .story_level_override(&w.id)
        .and_then(|ov| ov.tracks.as_ref())
    {
        return tracks.join("\n");
    }
    if let Some(songs) = look
        .story_level_override(&w.id)
        .and_then(|ov| ov.songs.as_ref())
        .filter(|s| !s.is_empty())
    {
        return songs
            .iter()
            .map(|s| super::main_menu::song_display_name(mods, s))
            .collect::<Vec<_>>()
            .join("\n");
    }
    if !w.track_names.is_empty() {
        w.track_names.join("\n")
    } else {
        "NO TRACKS".to_string()
    }
}

/// Indicator shown beneath the difficulty selector when the selected week has multiple variations.
fn variation_label(menu: &MainMenuState, look: &MenuScriptLook) -> String {
    let Some(week) = menu.weeks.get(menu.week_idx) else {
        return String::new();
    };
    let has_multiple = look
        .story_level_variations(&week.id)
        .is_some_and(|vars| vars.len() > 1);
    if has_multiple {
        format!("[Q/E] {}", menu.story_variation().to_ascii_uppercase())
    } else {
        String::new()
    }
}

/// Target centre y of every title: the selected one at [`TITLE_CENTER_Y`], the others stacked
/// above and below it with [`TITLE_PADDING`] between them (Genesis `StoryModeTitles`).
pub(crate) fn title_targets(heights: &[f32], selected: usize) -> Vec<f32> {
    let n = heights.len();
    let mut out = vec![TITLE_CENTER_Y; n];
    if n == 0 {
        return out;
    }
    let selected = selected.min(n - 1);
    for i in selected + 1..n {
        let gap = heights[i - 1] * 0.5 + heights[i] * 0.5 + TITLE_PADDING;
        out[i] = out[i - 1] + gap;
    }
    for i in (0..selected).rev() {
        let gap = heights[i + 1] * 0.5 + heights[i] * 0.5 + TITLE_PADDING;
        out[i] = out[i + 1] - gap;
    }
    out
}

/// Width the track list wraps at: centred on [`TRACKS_X`], it stays inside the screen and clear
/// of the titles shown beside it when week `selected` is chosen.
pub(crate) fn tracks_width(widths: &[f32], heights: &[f32], selected: usize) -> f32 {
    let widest = title_targets(heights, selected)
        .iter()
        .zip(heights)
        .zip(widths)
        .filter(|((y, h), _)| **y + **h * 0.5 > TRACKS_Y && **y - **h * 0.5 < SCREEN_HEIGHT)
        .map(|(_, w)| *w)
        .fold(0.0, f32::max);
    let to_titles = SCREEN_WIDTH * 0.5 - widest * 0.5 - TRACKS_X;
    ((to_titles.min(TRACKS_X) - TRACKS_MARGIN) * 2.0).max(TRACKS_MIN_W)
}

/// Keeps the screen covered until every image it shows, and the props of every week, have
/// loaded (or failed). Songs and scripts can open it without the main menu's wipe, so it
/// covers itself.
fn wait_for_story_images_system(
    asset_server: Res<AssetServer>,
    mut view: ResMut<StoryView>,
    mut fade: ResMut<ScreenFade>,
    sprites: Query<&Sprite, With<StoryEntity>>,
    mut waiting: Local<bool>,
) {
    if !view.open || view.ready_frames >= READY_FRAMES {
        if std::mem::take(&mut *waiting) {
            fade.release();
        }
        return;
    }
    *waiting = true;
    fade.hold();
    let done = |image: &Handle<Image>| {
        !matches!(
            asset_server.get_load_state(image.id()),
            Some(bevy::asset::LoadState::NotLoaded | bevy::asset::LoadState::Loading)
        )
    };
    let ready = !sprites.is_empty()
        && sprites.iter().all(|sprite| done(&sprite.image))
        && view.prop_textures.iter().all(done);
    view.ready_frames = if ready { view.ready_frames + 1 } else { 0 };
}

#[allow(clippy::too_many_arguments)] // Bevy system: dependencies are parameters.
fn draw_story_system(
    time: Res<Time>,
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    controls: Res<Controls>,
    app_scene: Res<AppScene>,
    menu: Res<MainMenuState>,
    look: Res<MenuScriptLook>,
    mut view: ResMut<StoryView>,
    mut assets: StoryAssets,
    mut q: StoryQueries,
) {
    let open = app_scene.current == ActiveScene::MainMenu
        && menu.active
        && menu.sub_screen == MainMenuSubScreen::StorySelect;
    if !open {
        if view.open {
            for e in &q.entities {
                commands.entity(e).despawn();
            }
            *view = StoryView::default();
        }
        // The textures start loading while the wipe is still covering the main menu.
        if menu.pending_sub_screen != Some(MainMenuSubScreen::StorySelect) {
            view.prop_textures.clear();
        } else if view.prop_textures.is_empty() {
            view.prop_textures = preload_prop_textures(&menu.weeks, &assets);
        }
        return;
    }
    if !view.open {
        spawn_screen(&mut commands, &menu, &look, &mut view, &mut assets);
        return;
    }

    let dt = time.delta_secs().min(0.1);
    view.var_hint_time_s += dt;
    let week_idx = menu.week_idx.min(menu.weeks.len().saturating_sub(1));
    let week = menu.weeks.get(week_idx);
    let active_nametag =
        week.and_then(|w| look.story_variation_nametag(&w.id, menu.story_variation()));

    // Week changed, variation changed, or script overrides updated.
    let week_changed = view.week_shown != week_idx;
    let look_changed = view.last_look_gen != look.generation;
    let variation_changed = view.variation_shown != menu.story_variation();
    if week_changed || look_changed || variation_changed {
        view.week_shown = week_idx;
        view.last_look_gen = look.generation;
        view.variation_shown = menu.story_variation().to_string();
        if week_changed || look_changed {
            sync_props(&mut commands, week, &look, &mut assets, &mut q);
        }
        sync_var_arrows(&mut commands, week, &look, &mut view, &mut assets, &mut q);
        sync_var_nametag(
            &mut commands,
            week,
            menu.story_variation(),
            active_nametag,
            variation_changed,
            &mut view,
            &assets,
            &mut q,
        );
        for (kind, mut text, _, _) in &mut q.texts {
            match kind {
                StoryText::WeekName => {
                    if week_changed || look_changed {
                        **text = effective_week_name(week, &look);
                    }
                }
                StoryText::Tracks => {
                    if week_changed || look_changed {
                        **text = tracks_text(week, &look, &assets.mods);
                    }
                }
                StoryText::LevelScore => {}
                StoryText::Variation => {
                    if active_nametag.is_some() {
                        text.clear();
                    } else {
                        **text = variation_label(&menu, &look);
                    }
                }
            }
        }
        if look_changed {
            for (title, _, mut sprite) in &mut q.titles {
                let i = title.0;
                let Some(w) = menu.weeks.get(i) else {
                    continue;
                };
                let wanted_path = effective_title_path(w, &look);
                if view.title_paths.get(i).map(String::as_str) != Some(wanted_path.as_str()) {
                    let size = title_size(&assets.mods, &wanted_path);
                    if let Some(h) = view.title_h.get_mut(i) {
                        *h = size.y;
                    }
                    if let Some(w) = view.title_w.get_mut(i) {
                        *w = size.x;
                    }
                    sprite.image =
                        load_menu_image(&assets.mods, &assets.asset_server, &wanted_path);
                    if let Some(p) = view.title_paths.get_mut(i) {
                        *p = wanted_path;
                    }
                }
            }
        }
    }

    if week_changed || look_changed {
        let width = tracks_width(&view.title_w, &view.title_h, week_idx);
        // Every `Text2d` has bounds; only the track list wraps.
        for (kind, _, _, bounds) in &mut q.texts {
            if *kind == StoryText::Tracks
                && let Some(mut bounds) = bounds
            {
                bounds.width = Some(width);
            }
        }
    }

    // Saved score of the selected level and difficulty.
    let level_id = week.map_or("", |w| w.id.as_str());
    let level_key = score_key(&menu.story_launch_difficulty(), "");
    let shown_key = format!("{level_id}\n{level_key}");
    if view.level_score_key != shown_key {
        let score = assets
            .save
            .as_deref()
            .and_then(|save| save.level_score(level_id, &level_key))
            .map_or(0, |record| record.score);
        for (kind, mut text, _, _) in &mut q.texts {
            if *kind == StoryText::LevelScore {
                **text = format!("LEVEL SCORE: {score}");
            }
        }
        view.level_score_key = shown_key;
    }

    // Pulse the `[Q/E]` hint label alpha smoothly between 0.3 and 0.7.
    let hint_alpha = 0.5 + 0.2 * (view.var_hint_time_s * 2.0).sin();
    for (kind, _, mut color, _) in &mut q.texts {
        if *kind == StoryText::Variation {
            color.0 = Color::srgba(1.0, 1.0, 1.0, hint_alpha);
        }
    }

    // Custom variation selector arrows: trigger toggle on variation change and chain back to idle.
    for (_, mut ctrl, mut sprite) in &mut q.var_arrows {
        if variation_changed && ctrl.has_animation("toggle") {
            ctrl.play("toggle", true, false, 0);
        } else if ctrl.current_name() == Some("toggle")
            && ctrl.is_finished()
            && ctrl.has_animation("idle")
        {
            ctrl.play("idle", true, false, 0);
        }
        if let Some(idx) = ctrl.current_atlas_index() {
            set_atlas_index(&mut sprite, idx);
        }
    }

    // Custom variation nametag drop-in animation (0.07s, y - 20 -> y, alpha 0 -> 1).
    if let Some(tag) = active_nametag {
        view.var_nametag_tween_s = (view.var_nametag_tween_s + dt).min(VAR_NAMETAG_TWEEN_S);
        let u = view.var_nametag_tween_s / VAR_NAMETAG_TWEEN_S;
        let x = VAR_NAMETAG_BASE_X + tag.offsets[0];
        let y = VAR_NAMETAG_BASE_Y + tag.offsets[1] - VAR_NAMETAG_DROP_PX * (1.0 - u);
        for (_, mut sprite, mut tf) in &mut q.var_nametag {
            sprite.color = Color::srgba(1.0, 1.0, 1.0, u);
            tf.translation = flx(x, y, Z_UI);
            tf.scale = Vec3::new(tag.scale[0], tag.scale[1], 1.0);
        }
    }

    // Band colour eases towards the week colour (~0.9 s).
    let target = week_rgb(effective_bg(week, &look));
    view.band_color = lerp_rgb(view.band_color, target, 1.0 - (-dt * 5.0).exp());
    for mut sprite in &mut q.band {
        sprite.color = Color::srgb(view.band_color[0], view.band_color[1], view.band_color[2]);
    }

    // Titles slide to their stacked positions; the selected one flashes cyan after confirming.
    let targets = title_targets(&view.title_h, week_idx);
    let t = lerp_factor(dt, 0.015);
    if menu.confirming() {
        view.flash_timer_s += dt;
        let step = 1.0 / TITLE_FLASH_FPS;
        while view.flash_timer_s >= step {
            view.flash_timer_s -= step;
            view.flash_on = !view.flash_on;
        }
    } else {
        view.flash_on = false;
        view.flash_timer_s = 0.0;
    }
    for (title, mut tf, mut sprite) in &mut q.titles {
        let i = title.0;
        let (Some(&target_y), Some(y)) = (targets.get(i), view.title_y.get_mut(i)) else {
            continue;
        };
        *y += (target_y - *y) * t;
        tf.translation = flx(SCREEN_WIDTH * 0.5, *y, Z_TITLES);
        sprite.color = if i == week_idx && view.flash_on {
            TITLE_FLASH_TINT
        } else if i == week_idx {
            Color::WHITE
        } else {
            Color::srgba(1.0, 1.0, 1.0, TITLE_UNSELECTED_ALPHA)
        };
    }

    // Difficulty image: swap and drop in when the difficulty (or its image) changes.
    let diff_path = selected_difficulty_image(&menu, &look);
    if view.diff_shown != menu.story_diff() || view.diff_path != diff_path {
        view.diff_shown = menu.story_diff().to_string();
        view.diff_tween_s = 0.0;
        let image = load_menu_image(&assets.mods, &assets.asset_server, &diff_path);
        view.diff_path = diff_path;
        for (mut sprite, _) in &mut q.diff {
            sprite.image = image.clone();
        }
    }
    view.diff_tween_s = (view.diff_tween_s + dt).min(DIFF_TWEEN_S);
    let u = view.diff_tween_s / DIFF_TWEEN_S;
    let diff_center = Vec2::new(
        (DIFF_LEFT_X + DIFF_RIGHT_X) * 0.5,
        DIFF_Y - DIFF_DROP_PX * (1.0 - u),
    );
    for (mut sprite, mut tf) in &mut q.diff {
        sprite.color = Color::srgba(1.0, 1.0, 1.0, u);
        // Whole-pixel edges keep odd-sized images (e.g. 265 px wide) as sharp as in V-Slice.
        let center = assets
            .images
            .get(&sprite.image)
            .map_or(diff_center, |image| {
                let size = image.size_f32();
                Vec2::new(
                    pixel_snapped_center(diff_center.x, size.x),
                    pixel_snapped_center(diff_center.y, size.y),
                )
            });
        tf.translation = flx(center.x, center.y, Z_UI);
    }

    // Arrows show their pressed frame while left/right is held, and hide when the week has a
    // single difficulty (there is nothing to choose).
    let left_held = controls.pressed(&keys, Action::UiLeft) || keys.pressed(KeyCode::ArrowLeft);
    let right_held = controls.pressed(&keys, Action::UiRight) || keys.pressed(KeyCode::ArrowRight);
    let arrows_visible = menu.story_difficulties().len() > 1;
    for (arrow, mut ctrl, mut sprite, mut visibility) in &mut q.arrows {
        visibility.set_if_neq(if arrows_visible {
            Visibility::Visible
        } else {
            Visibility::Hidden
        });
        let held = match arrow {
            StoryArrow::Left => left_held,
            StoryArrow::Right => right_held,
        };
        let anim = if held { "confirm" } else { "idle" };
        if ctrl.current_name() != Some(anim) {
            ctrl.play(anim, true, false, 0);
            if let Some(idx) = ctrl.current_atlas_index() {
                set_atlas_index(&mut sprite, idx);
            }
        }
    }

    step_props(dt, &menu, &mut view, &mut q);
}

/// Beat-synced dancing (menu BPM), the confirm animation, and trimmed-frame placement.
fn step_props(dt: f32, menu: &MainMenuState, view: &mut StoryView, q: &mut StoryQueries) {
    let crochet = (60.0 / MENU_BPM) as f32;
    // Nobody sees the first beats while the screen loads.
    if view.ready_frames >= READY_FRAMES {
        view.beat_timer_s += dt;
    }
    let mut beat_hit = false;
    while view.beat_timer_s >= crochet {
        view.beat_timer_s -= crochet;
        view.beat = view.beat.wrapping_add(1);
        beat_hit = true;
    }
    let start_confirm = menu.confirming() && !view.confirm_played;
    if start_confirm {
        view.confirm_played = true;
    }

    for (_, mut prop, mut ctrl, mut tf, mut sprite, _) in &mut q.props {
        let confirming = ctrl.current_name() == Some("confirm");
        if start_confirm && ctrl.has_animation("confirm") {
            wake_prop(&mut prop, &mut ctrl);
            ctrl.play("confirm", true, false, 0);
        } else if beat_hit && !confirming && view.beat.is_multiple_of(prop.dance_every) {
            wake_prop(&mut prop, &mut ctrl);
            if prop.dances_lr {
                prop.dance_left = !prop.dance_left;
                let anim = if prop.dance_left {
                    "danceLeft"
                } else {
                    "danceRight"
                };
                ctrl.play(anim, true, false, 0);
            } else if ctrl.has_animation("idle") {
                ctrl.play("idle", true, false, 0);
            }
        }
        // Frame and trim offset are set together, after `step_animations` and the beat `play()`,
        // so the sprite never shows the old frame at the new frame's offset (one-frame jump on
        // every bop), as the title screen does.
        if let Some(idx) = ctrl.current_atlas_index() {
            set_atlas_index(&mut sprite, idx);
        }
        let off = ctrl.current_frame_offset();
        // V-Slice's LevelProp scales around the frame centre without `updateHitbox()`, so the
        // centre stays at offsets + frame size / 2 whatever the scale.
        let center = prop_center(prop.top_left, prop.size);
        let center = flx(center.x, center.y, Z_PROPS);
        tf.translation = Vec3::new(
            center.x + off[0] * prop.scale,
            center.y + off[1] * prop.scale,
            center.z,
        );
        tf.rotation = if ctrl.current_frame_rotated() {
            Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)
        } else {
            Quat::IDENTITY
        };
    }
}

/// Puts a dancing prop on its first dance frame until [`wake_prop`]; one that only plays its
/// own animation (e.g. a looping spin) keeps playing it.
fn rest_prop(prop: &mut StoryProp, ctrl: &mut AnimationController) {
    let anim = if prop.dances_lr {
        "danceLeft"
    } else if ctrl.has_animation("idle") {
        "idle"
    } else {
        return;
    };
    ctrl.play(anim, true, false, 0);
    ctrl.time_scale = 0.0;
    prop.dance_left = false;
    prop.resting = true;
}

fn wake_prop(prop: &mut StoryProp, ctrl: &mut AnimationController) {
    if std::mem::take(&mut prop.resting) {
        ctrl.time_scale = 1.0;
    }
}

/// Screen-space centre of a story prop: Flixel keeps an unscaled hitbox, so `top_left + size/2`.
pub(crate) fn prop_center(top_left: Vec2, size: Vec2) -> Vec2 {
    top_left + size * 0.5
}

/// Whether a level prop entry can be drawn as an animated sprite.
fn prop_is_drawable(data: &LevelPropData) -> bool {
    !data.asset_path.is_empty() && !data.animations.is_empty()
}

/// What a week change does to a prop slot that already has a sprite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PropSlotChange {
    /// Same prop: keep the sprite and its running animation.
    Keep,
    /// Different prop: build a new sprite for the slot.
    Rebuild,
    /// The new week has no drawable prop in this slot.
    Hide,
}

/// Decides what happens to a slot showing `current` when the selected week wants `wanted`.
pub(crate) fn prop_slot_change(
    current: &LevelPropData,
    wanted: Option<&LevelPropData>,
) -> PropSlotChange {
    match wanted {
        Some(data) if !prop_is_drawable(data) => PropSlotChange::Hide,
        Some(data) if data == current => PropSlotChange::Keep,
        Some(_) => PropSlotChange::Rebuild,
        None => PropSlotChange::Hide,
    }
}

/// Builds the sprite of `data` for prop slot `slot`.
fn build_prop(
    slot: usize,
    data: &LevelPropData,
    assets: &mut StoryAssets,
) -> Option<(Sprite, AnimationController, StoryProp)> {
    if !prop_is_drawable(data) {
        return None;
    }
    let (sprite, mut ctrl, size) = load_sparrow_sprite_with_size(
        &assets.mods,
        &assets.asset_server,
        &mut assets.layouts,
        &data.asset_path,
        &data.animations,
    )?;
    let dances_lr = ctrl.has_animation("danceLeft") && ctrl.has_animation("danceRight");
    let mut prop = StoryProp {
        slot,
        data: data.clone(),
        top_left: Vec2::new(
            data.offsets[0] + SCREEN_WIDTH * 0.25 * slot as f32,
            data.offsets[1],
        ),
        size: Vec2::new(size[0], size[1]),
        scale: data.scale.unwrap_or(1.0).max(0.01),
        dance_every: data.dance_every.unwrap_or(1.0).round().max(1.0) as u32,
        dances_lr,
        dance_left: false,
        resting: false,
    };
    rest_prop(&mut prop, &mut ctrl);
    Some((sprite, ctrl, prop))
}

/// Components of a prop entity; it starts off screen and `step_props` places it.
fn prop_bundle(sprite: Sprite, ctrl: AnimationController, prop: StoryProp) -> impl Bundle {
    let scale = prop.scale;
    (
        sprite,
        Anchor::CENTER,
        Transform::from_translation(flx(-2000.0, 0.0, Z_PROPS)).with_scale(Vec3::splat(scale)),
        Visibility::Visible,
        ctrl,
        prop,
    )
}

/// Spawns the props of the first week shown.
fn spawn_props(
    commands: &mut Commands,
    week: &StoryWeekEntry,
    look: &MenuScriptLook,
    assets: &mut StoryAssets,
) {
    for (slot, data) in week.props.iter().enumerate() {
        let effective = effective_prop_data(&week.id, slot, data, look);
        if let Some((sprite, ctrl, prop)) = build_prop(slot, &effective, assets) {
            commands.spawn((prop_bundle(sprite, ctrl, prop), StoryEntity));
        }
    }
}

/// Brings the prop slots to `week`: an equal entry keeps its sprite and animation, a different
/// one is rebuilt (see [`PendingStoryProp`]), and slots the week does not use are hidden.
fn sync_props(
    commands: &mut Commands,
    week: Option<&StoryWeekEntry>,
    look: &MenuScriptLook,
    assets: &mut StoryAssets,
    q: &mut StoryQueries,
) {
    let wanted: Vec<LevelPropData> = week.map_or_else(Vec::new, |w| {
        w.props
            .iter()
            .enumerate()
            .map(|(slot, data)| effective_prop_data(&w.id, slot, data, look))
            .collect()
    });
    let mut has_entity = vec![false; wanted.len()];
    for (entity, mut prop, mut ctrl, _, _, mut visibility) in &mut q.props {
        let data = wanted.get(prop.slot);
        if let Some(flag) = has_entity.get_mut(prop.slot) {
            *flag = true;
        }
        let change = prop_slot_change(&prop.data, data);
        let built = match (change, data) {
            (PropSlotChange::Rebuild, Some(data)) => build_prop(prop.slot, data, assets),
            _ => None,
        };
        // A pending swap from an earlier week change is dropped: it is no longer wanted.
        let mut entity_commands = commands.entity(entity);
        entity_commands.remove::<PendingStoryProp>();
        match (change, built) {
            (PropSlotChange::Keep, _) => {
                if *visibility == Visibility::Hidden {
                    rest_prop(&mut prop, &mut ctrl);
                }
                *visibility = Visibility::Visible;
            }
            (PropSlotChange::Rebuild, Some(built)) => {
                entity_commands.insert(PendingStoryProp(Some(built)));
            }
            _ => *visibility = Visibility::Hidden,
        }
    }
    for (slot, data) in wanted.iter().enumerate() {
        if has_entity.get(slot).copied().unwrap_or(true) {
            continue;
        }
        if let Some((sprite, ctrl, prop)) = build_prop(slot, data, assets) {
            commands.spawn((prop_bundle(sprite, ctrl, prop), StoryEntity));
        }
    }
}

/// Swaps in each pending prop once its texture is ready (or failed, so it never waits forever).
///
/// Runs before [`draw_story_system`], which then places the new frame in the same update.
fn apply_pending_props_system(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    mut pending: Query<(Entity, &mut PendingStoryProp)>,
) {
    for (entity, mut slot) in &mut pending {
        let ready = slot.0.as_ref().is_none_or(|(sprite, ..)| {
            let id = sprite.image.id();
            asset_server.is_loaded_with_dependencies(id)
                || matches!(
                    asset_server.get_load_state(id),
                    Some(bevy::asset::LoadState::Failed(_))
                )
        });
        if !ready {
            continue;
        }
        let mut entity_commands = commands.entity(entity);
        entity_commands.remove::<PendingStoryProp>();
        if let Some((sprite, ctrl, prop)) = slot.0.take() {
            entity_commands.insert(prop_bundle(sprite, ctrl, prop));
        }
    }
}

/// Starts loading the prop textures of every week (see [`StoryView::prop_textures`]).
fn preload_prop_textures(weeks: &[StoryWeekEntry], assets: &StoryAssets) -> Vec<Handle<Image>> {
    let mut paths: Vec<&str> = weeks
        .iter()
        .flat_map(|w| w.props.iter())
        .filter(|p| prop_is_drawable(p))
        .map(|p| p.asset_path.as_str())
        .collect();
    paths.sort_unstable();
    paths.dedup();
    paths
        .into_iter()
        .filter_map(|path| load_sparrow_texture(&assets.mods, &assets.asset_server, path))
        .collect()
}

fn spawn_var_arrows(
    commands: &mut Commands,
    cfg: &(String, String, String),
    assets: &mut StoryAssets,
) {
    let (atlas_path, idle_prefix, toggle_prefix) = cfg;
    for (x, flip_x) in [(VAR_ARROW_LEFT_X, false), (VAR_ARROW_RIGHT_X, true)] {
        let anims = [
            BaseAnimationData {
                name: "idle".to_string(),
                prefix: idle_prefix.clone(),
                frame_rate: 24.0,
                looped: true,
                ..Default::default()
            },
            BaseAnimationData {
                name: "toggle".to_string(),
                prefix: toggle_prefix.clone(),
                frame_rate: 24.0,
                looped: false,
                ..Default::default()
            },
        ];
        if let Some((mut sprite, ctrl, _)) = load_sparrow_sprite_with_size(
            &assets.mods,
            &assets.asset_server,
            &mut assets.layouts,
            atlas_path,
            &anims,
        ) {
            sprite.flip_x = flip_x;
            commands.spawn((
                sprite,
                Anchor::CENTER,
                Transform::from_translation(flx(x, VAR_ARROWS_Y, Z_UI)),
                Visibility::Visible,
                ctrl,
                StoryVarArrow,
                StoryEntity,
            ));
        }
    }
}

fn sync_var_arrows(
    commands: &mut Commands,
    week: Option<&StoryWeekEntry>,
    look: &MenuScriptLook,
    view: &mut StoryView,
    assets: &mut StoryAssets,
    q: &mut StoryQueries,
) {
    let wanted = week.and_then(|w| {
        look.story_level_override(&w.id)
            .and_then(|ov| ov.selector_arrows.clone())
    });
    if view.var_arrows_key == wanted {
        return;
    }
    for (entity, _, _) in &q.var_arrows {
        commands.entity(entity).despawn();
    }
    if let Some(ref cfg) = wanted {
        spawn_var_arrows(commands, cfg, assets);
    }
    view.var_arrows_key = wanted;
}

fn spawn_var_nametag(
    commands: &mut Commands,
    tag: &super::menu_scripts::StoryVariationNametag,
    alpha: f32,
    y_offset: f32,
    assets: &StoryAssets,
) {
    let x = VAR_NAMETAG_BASE_X + tag.offsets[0];
    let y = VAR_NAMETAG_BASE_Y + tag.offsets[1] + y_offset;
    commands.spawn((
        Sprite {
            image: load_menu_image(&assets.mods, &assets.asset_server, &tag.asset_path),
            color: Color::srgba(1.0, 1.0, 1.0, alpha),
            ..default()
        },
        Anchor::TOP_LEFT,
        Transform::from_translation(flx(x, y, Z_UI)).with_scale(Vec3::new(
            tag.scale[0],
            tag.scale[1],
            1.0,
        )),
        Visibility::Visible,
        StoryVarNametag,
        StoryEntity,
    ));
}

#[allow(clippy::too_many_arguments)] // Helper of `draw_story_system` taking the parts it borrows apart.
fn sync_var_nametag(
    commands: &mut Commands,
    week: Option<&StoryWeekEntry>,
    variation: &str,
    active_nametag: Option<&super::menu_scripts::StoryVariationNametag>,
    variation_changed: bool,
    view: &mut StoryView,
    assets: &StoryAssets,
    q: &mut StoryQueries,
) {
    let wanted_key = match (week, active_nametag) {
        (Some(w), Some(tag)) => Some((
            w.id.to_ascii_lowercase(),
            variation.to_ascii_lowercase(),
            tag.asset_path.clone(),
        )),
        _ => None,
    };
    if view.var_nametag_key != wanted_key {
        for (entity, _, _) in &q.var_nametag {
            commands.entity(entity).despawn();
        }
        view.var_nametag_tween_s = 0.0;
        if let Some(tag) = active_nametag {
            spawn_var_nametag(commands, tag, 0.0, -VAR_NAMETAG_DROP_PX, assets);
        }
        view.var_nametag_key = wanted_key;
    } else if variation_changed && active_nametag.is_some() {
        view.var_nametag_tween_s = 0.0;
    }
}

fn spawn_screen(
    commands: &mut Commands,
    menu: &MainMenuState,
    look: &MenuScriptLook,
    view: &mut StoryView,
    assets: &mut StoryAssets,
) {
    let week_idx = menu.week_idx.min(menu.weeks.len().saturating_sub(1));
    let week = menu.weeks.get(week_idx);
    view.open = true;
    view.week_shown = week_idx;
    view.last_look_gen = look.generation;
    view.diff_shown = menu.story_diff().to_string();
    view.variation_shown = menu.story_variation().to_string();
    view.diff_tween_s = DIFF_TWEEN_S;
    view.band_color = week_rgb(effective_bg(week, look));

    let font = vcr_font(&assets.mods, &assets.asset_server);

    // Black backdrop (covers the main menu) and the week band.
    commands.spawn((
        rect_tl(0.0, 0.0, SCREEN_WIDTH, SCREEN_HEIGHT, Z_BG, Color::BLACK),
        StoryEntity,
    ));
    commands.spawn((
        rect_tl(
            0.0,
            TOP_BAR_H,
            SCREEN_WIDTH,
            BAND_H,
            Z_BAND,
            Color::srgb(view.band_color[0], view.band_color[1], view.band_color[2]),
        ),
        StoryBand,
        StoryEntity,
    ));

    // Week titles, stacked around the selected one.
    view.title_paths = menu
        .weeks
        .iter()
        .map(|w| effective_title_path(w, look))
        .collect();
    (view.title_w, view.title_h) = view
        .title_paths
        .iter()
        .map(|path| title_size(&assets.mods, path).into())
        .unzip();
    view.title_y = title_targets(&view.title_h, week_idx);
    for (i, path) in view.title_paths.iter().enumerate() {
        let alpha = if i == week_idx {
            1.0
        } else {
            TITLE_UNSELECTED_ALPHA
        };
        commands.spawn((
            Sprite {
                image: load_menu_image(&assets.mods, &assets.asset_server, path),
                color: Color::srgba(1.0, 1.0, 1.0, alpha),
                ..default()
            },
            Anchor::CENTER,
            Transform::from_translation(flx(SCREEN_WIDTH * 0.5, view.title_y[i], Z_TITLES)),
            Visibility::Visible,
            StoryTitle(i),
            StoryEntity,
        ));
    }

    // Top bar: level score and week name (the bar hides titles that scroll up).
    commands.spawn((
        rect_tl(0.0, 0.0, SCREEN_WIDTH, TOP_BAR_H, Z_TOP, Color::BLACK),
        StoryEntity,
    ));
    commands.spawn((
        vcr_text(
            &font,
            "LEVEL SCORE: 0",
            32.0,
            Color::WHITE,
            Anchor::TOP_LEFT,
            Justify::Left,
            flx(10.0, 10.0, Z_UI),
        ),
        StoryText::LevelScore,
        StoryEntity,
    ));
    commands.spawn((
        vcr_text(
            &font,
            effective_week_name(week, look),
            32.0,
            Color::srgba(1.0, 1.0, 1.0, 0.7),
            Anchor::TOP_RIGHT,
            Justify::Right,
            flx(SCREEN_WIDTH - 10.0, 10.0, Z_UI),
        ),
        StoryText::WeekName,
        StoryEntity,
    ));

    // "TRACKS" and the week's songs.
    commands.spawn((
        vcr_text(
            &font,
            "TRACKS",
            40.0,
            TRACKS_PINK,
            Anchor::TOP_CENTER,
            Justify::Center,
            flx(TRACKS_X, TRACKS_Y, Z_UI),
        ),
        StoryEntity,
    ));
    commands.spawn((
        vcr_text(
            &font,
            tracks_text(week, look, &assets.mods),
            32.0,
            TRACKS_PINK,
            Anchor::TOP_CENTER,
            Justify::Center,
            flx(TRACKS_X, TRACKS_Y + 40.0 + 15.0, Z_UI),
        ),
        TextBounds::new_horizontal(tracks_width(&view.title_w, &view.title_h, week_idx)),
        StoryText::Tracks,
        StoryEntity,
    ));

    // Difficulty selector: arrows and the difficulty image between them.
    for (arrow, x, prefix) in [
        (StoryArrow::Left, DIFF_LEFT_X, "left"),
        (StoryArrow::Right, DIFF_RIGHT_X, "right"),
    ] {
        let anims = [
            BaseAnimationData {
                name: "idle".to_string(),
                prefix: format!("{prefix}Idle"),
                ..Default::default()
            },
            BaseAnimationData {
                name: "confirm".to_string(),
                prefix: format!("{prefix}Confirm"),
                ..Default::default()
            },
        ];
        if let Some((sprite, ctrl, _)) = load_sparrow_sprite_with_size(
            &assets.mods,
            &assets.asset_server,
            &mut assets.layouts,
            ARROWS_PATH,
            &anims,
        ) {
            commands.spawn((
                sprite,
                Anchor::CENTER,
                Transform::from_translation(flx(x, DIFF_Y, Z_UI)),
                Visibility::Visible,
                ctrl,
                arrow,
                StoryEntity,
            ));
        }
    }
    view.diff_path = selected_difficulty_image(menu, look);
    commands.spawn((
        Sprite::from_image(load_menu_image(
            &assets.mods,
            &assets.asset_server,
            &view.diff_path,
        )),
        Anchor::CENTER,
        Transform::from_translation(flx((DIFF_LEFT_X + DIFF_RIGHT_X) * 0.5, DIFF_Y, Z_UI)),
        Visibility::Visible,
        StoryDiff,
        StoryEntity,
    ));
    let active_nametag =
        week.and_then(|w| look.story_variation_nametag(&w.id, menu.story_variation()));
    let initial_var_label = if active_nametag.is_some() {
        String::new()
    } else {
        variation_label(menu, look)
    };
    commands.spawn((
        vcr_text(
            &font,
            initial_var_label,
            20.0,
            Color::srgba(1.0, 1.0, 1.0, 0.5),
            Anchor::TOP_CENTER,
            Justify::Center,
            flx((DIFF_LEFT_X + DIFF_RIGHT_X) * 0.5, DIFF_Y + 62.0, Z_UI),
        ),
        StoryText::Variation,
        StoryEntity,
    ));

    view.var_arrows_key = week.and_then(|w| {
        look.story_level_override(&w.id)
            .and_then(|ov| ov.selector_arrows.clone())
    });
    if let Some(ref cfg) = view.var_arrows_key {
        spawn_var_arrows(commands, cfg, assets);
    }

    view.var_nametag_tween_s = VAR_NAMETAG_TWEEN_S;
    view.var_nametag_key = match (week, active_nametag) {
        (Some(w), Some(tag)) => {
            spawn_var_nametag(commands, tag, 1.0, 0.0, assets);
            Some((
                w.id.to_ascii_lowercase(),
                menu.story_variation().to_ascii_lowercase(),
                tag.asset_path.clone(),
            ))
        }
        _ => None,
    };

    if view.prop_textures.is_empty() {
        view.prop_textures = preload_prop_textures(&menu.weeks, assets);
    }
    if let Some(w) = week {
        spawn_props(commands, w, look, assets);
    }
}

/// Draws the Story Mode sub-screen after the main menu has handled input.
pub struct StoryMenuPlugin;

impl Plugin for StoryMenuPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<StoryView>()
            .init_resource::<ScreenFade>()
            .add_systems(
                Update,
                (
                    apply_pending_props_system,
                    draw_story_system,
                    wait_for_story_images_system,
                    tick_screen_fade_system,
                )
                    .chain()
                    .after(super::main_menu::tick_main_menu_system)
                    .after(crate::animations::sprite::step_animations)
                    .after(super::menu_scripts::tick_menu_scripts_system),
            );
    }
}
