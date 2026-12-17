//! Story Mode screen in the Genesis Engine style: black top bar with the level score and
//! week name, the week-coloured band with the dancing character props, the stacked week
//! title images, the pink track list and the difficulty selector with arrows.
//!
//! Input and song launching stay in `ui::main_menu`; this module only draws `MainMenuState`.

use bevy::prelude::*;
use bevy::sprite::Anchor;
use bevy::text::Justify;

use crate::animations::{AnimationController, BaseAnimationData};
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
const DIFF_Y: f32 = 525.0;
const DIFF_LEFT_X: f32 = SCREEN_WIDTH - 390.0;
const DIFF_RIGHT_X: f32 = SCREEN_WIDTH - 30.0;
const DIFF_TWEEN_S: f32 = 0.07;
const DIFF_DROP_PX: f32 = 15.0;

/// Draw state of the Story Mode screen.
#[derive(Resource, Default)]
struct StoryView {
    open: bool,
    /// Week whose props, colour target and track list are shown.
    week_shown: usize,
    /// Current centre y (Flixel) and height of each week title.
    title_y: Vec<f32>,
    title_h: Vec<f32>,
    band_color: [f32; 3],
    /// Difficulty id the difficulty sprite shows.
    diff_shown: String,
    /// Image of the difficulty sprite (scripts can pick per level, see `MenuScriptLook`).
    diff_path: String,
    diff_tween_s: f32,
    beat_timer_s: f32,
    beat: u32,
    flash_timer_s: f32,
    flash_on: bool,
    confirm_played: bool,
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
enum StoryText {
    WeekName,
    Tracks,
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
        Without<StoryProp>,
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
        ),
    >,
    texts: Query<'w, 's, (&'static StoryText, &'static mut Text2d)>,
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

/// Track names shown under "TRACKS".
fn tracks_text(week: Option<&StoryWeekEntry>) -> String {
    match week {
        Some(w) if !w.track_names.is_empty() => w.track_names.join("\n"),
        _ => "NO TRACKS".to_string(),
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
        return;
    }
    if !view.open {
        spawn_screen(&mut commands, &menu, &look, &mut view, &mut assets);
        return;
    }

    let dt = time.delta_secs().min(0.1);
    let week_idx = menu.week_idx.min(menu.weeks.len().saturating_sub(1));
    let week = menu.weeks.get(week_idx);

    // Week changed: props, track list and week name.
    if view.week_shown != week_idx {
        view.week_shown = week_idx;
        sync_props(&mut commands, week, &mut assets, &mut q);
        for (kind, mut text) in &mut q.texts {
            match kind {
                StoryText::WeekName => **text = week.map_or(String::new(), |w| w.name.clone()),
                StoryText::Tracks => **text = tracks_text(week),
            }
        }
    }

    // Band colour eases towards the week colour (~0.9 s).
    let target = week_rgb(week.map_or("", |w| w.background.as_str()));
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
    view.beat_timer_s += dt;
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
            ctrl.play("confirm", true, false, 0);
        } else if beat_hit && !confirming && view.beat.is_multiple_of(prop.dance_every) {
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
    let (sprite, ctrl, size) = load_sparrow_sprite_with_size(
        &assets.mods,
        &assets.asset_server,
        &mut assets.layouts,
        &data.asset_path,
        &data.animations,
    )?;
    let dances_lr = ctrl.has_animation("danceLeft") && ctrl.has_animation("danceRight");
    let prop = StoryProp {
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
    };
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
fn spawn_props(commands: &mut Commands, week: &StoryWeekEntry, assets: &mut StoryAssets) {
    for (slot, data) in week.props.iter().enumerate() {
        if let Some((sprite, ctrl, prop)) = build_prop(slot, data, assets) {
            commands.spawn((prop_bundle(sprite, ctrl, prop), StoryEntity));
        }
    }
}

/// Brings the prop slots to `week`: an equal entry keeps its sprite and animation, a different
/// one is rebuilt (see [`PendingStoryProp`]), and slots the week does not use are hidden.
fn sync_props(
    commands: &mut Commands,
    week: Option<&StoryWeekEntry>,
    assets: &mut StoryAssets,
    q: &mut StoryQueries,
) {
    let wanted = week.map_or(&[][..], |w| w.props.as_slice());
    let mut has_entity = vec![false; wanted.len()];
    for (entity, prop, _, _, _, mut visibility) in &mut q.props {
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
            (PropSlotChange::Keep, _) => *visibility = Visibility::Visible,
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
    view.diff_shown = menu.story_diff().to_string();
    view.diff_tween_s = DIFF_TWEEN_S;
    view.band_color = week_rgb(week.map_or("", |w| w.background.as_str()));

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
    view.title_h = menu
        .weeks
        .iter()
        .map(|w| png_size(&assets.mods, &title_image_path(w)).map_or(80.0, |s| s.y))
        .collect();
    view.title_y = title_targets(&view.title_h, week_idx);
    for (i, w) in menu.weeks.iter().enumerate() {
        let alpha = if i == week_idx {
            1.0
        } else {
            TITLE_UNSELECTED_ALPHA
        };
        commands.spawn((
            Sprite {
                image: load_menu_image(&assets.mods, &assets.asset_server, &title_image_path(w)),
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
        StoryEntity,
    ));
    commands.spawn((
        vcr_text(
            &font,
            week.map_or(String::new(), |w| w.name.clone()),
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
    let tracks_x = SCREEN_WIDTH * 0.5 - SCREEN_WIDTH * 0.33;
    commands.spawn((
        vcr_text(
            &font,
            "TRACKS",
            40.0,
            TRACKS_PINK,
            Anchor::TOP_CENTER,
            Justify::Center,
            flx(tracks_x, TRACKS_Y, Z_UI),
        ),
        StoryEntity,
    ));
    commands.spawn((
        vcr_text(
            &font,
            tracks_text(week),
            32.0,
            TRACKS_PINK,
            Anchor::TOP_CENTER,
            Justify::Center,
            flx(tracks_x, TRACKS_Y + 40.0 + 15.0, Z_UI),
        ),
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

    view.prop_textures = preload_prop_textures(&menu.weeks, assets);
    if let Some(w) = week {
        spawn_props(commands, w, assets);
    }
}

/// Draws the Story Mode sub-screen after the main menu has handled input.
pub struct StoryMenuPlugin;

impl Plugin for StoryMenuPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<StoryView>().add_systems(
            Update,
            (apply_pending_props_system, draw_story_system)
                .chain()
                .after(super::main_menu::tick_main_menu_system)
                .after(crate::animations::sprite::step_animations)
                .after(super::menu_scripts::tick_menu_scripts_system),
        );
    }
}
