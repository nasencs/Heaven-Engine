//! Freeplay screen in the Genesis Engine style: Alphabet song list on the left, the
//! `menu-desat` background tinted with the selected song's week colour, and a translucent
//! black box in the top-right corner with the difficulty, score and accuracy.
//!
//! Input and song launching stay in `ui::main_menu`; this module only draws `MainMenuState`.

use bevy::prelude::*;
use bevy::sprite::Anchor;
use bevy::text::Justify;

use crate::core::save::{GameSave, ScoreRecord, score_key};
use crate::mods::ModRegistry;
use crate::utils::alphabet::{
    AlphabetChar, AlphabetFontCache, AlphabetText, AtlasFont, set_alphabet_text_alpha,
    spawn_alphabet_text,
};
use crate::utils::constants::{SCREEN_HEIGHT, SCREEN_WIDTH};

use super::genesis_style::{
    flx, lerp_factor, lerp_rgb, load_menu_image, png_size, rect_tl, vcr_font, vcr_text, week_rgb,
};
use super::main_menu::{FREEPLAY_CONFIRM_S, MainMenuState, MainMenuSubScreen};
use super::menu_scripts::MenuScriptLook;
use super::menu_shared::{ActiveScene, AppScene};

const MENU_DESAT_PATH: &str = "ui/main-menu/menu-desat.png";

const Z_BG: f32 = 30.0;
const Z_ROWS: f32 = 40.0;
const Z_BOX: f32 = 50.0;

const ROW_SCALE: f32 = 1.1;
const LETTER_HEIGHT: f32 = 70.0;
const ROW_X: f32 = 100.0;
const ROW_SPACING: f32 = LETTER_HEIGHT * ROW_SCALE + 50.0;
const UNSELECTED_ALPHA: f32 = 0.6;
const LOCKED_ALPHA: f32 = 0.45;
const FLICKER_STEP_S: f32 = 0.09;

const BOX_W: f32 = 260.0;
const BOX_H: f32 = 130.0;

/// Draw state of the Freeplay screen.
#[derive(Resource, Default)]
struct FreeplayView {
    open: bool,
    /// Current Flixel y (top edge) of each song row, by song index.
    row_y: Vec<f32>,
    color: [f32; 3],
    last_diff: String,
    last_look_gen: u64,
    /// Song and difficulty the score box shows (`"<song>\n<score key>"`).
    last_score_key: String,
}

#[derive(Component)]
struct FreeplayEntity;

#[derive(Component)]
struct FreeplayBg;

#[derive(Component)]
struct FreeplayRow(usize);

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum FreeplayText {
    Difficulty,
    Score,
    Accuracy,
}

#[derive(bevy::ecs::system::SystemParam)]
struct FreeplayAssets<'w> {
    mods: Res<'w, ModRegistry>,
    asset_server: Res<'w, AssetServer>,
    layouts: ResMut<'w, Assets<TextureAtlasLayout>>,
    font_cache: ResMut<'w, AlphabetFontCache>,
    save: Option<Res<'w, GameSave>>,
}

#[allow(clippy::type_complexity)]
#[derive(bevy::ecs::system::SystemParam)]
struct FreeplayQueries<'w, 's> {
    entities: Query<'w, 's, Entity, With<FreeplayEntity>>,
    bg: Query<'w, 's, &'static mut Sprite, (With<FreeplayBg>, Without<AlphabetChar>)>,
    rows: Query<
        'w,
        's,
        (
            Entity,
            &'static FreeplayRow,
            &'static mut Transform,
            &'static mut Visibility,
        ),
    >,
    texts: Query<'w, 's, (&'static FreeplayText, &'static mut Text2d)>,
    alpha_texts: Query<'w, 's, &'static mut AlphabetText>,
    alpha_chars: Query<'w, 's, &'static mut Sprite, (With<AlphabetChar>, Without<FreeplayBg>)>,
}

/// Flixel y of a row `offset` places away from the selection (Genesis `updateLayout`).
fn row_target_y(offset: f32) -> f32 {
    SCREEN_HEIGHT * 0.5 + offset * ROW_SPACING - LETTER_HEIGHT * ROW_SCALE * 0.5
}

/// Alpha of the selected row while it flickers after confirming (on/off every 90 ms).
pub(crate) fn flicker_alpha(elapsed_s: f32) -> f32 {
    let step = (elapsed_s / FLICKER_STEP_S) as u32;
    if step >= 11 || !step.is_multiple_of(2) {
        1.0
    } else {
        0.0
    }
}

#[allow(clippy::too_many_arguments)] // One Bevy system reading its inputs; no shared state to group.
fn draw_freeplay_system(
    time: Res<Time>,
    mut commands: Commands,
    app_scene: Res<AppScene>,
    menu: Res<MainMenuState>,
    model: Option<Res<super::freeplay::FreeplayModel>>,
    look: Option<Res<MenuScriptLook>>,
    mut view: ResMut<FreeplayView>,
    mut assets: FreeplayAssets,
    mut q: FreeplayQueries,
) {
    let open = app_scene.current == ActiveScene::MainMenu
        && menu.active
        && menu.sub_screen == MainMenuSubScreen::FreeplaySelect
        && model
            .as_deref()
            .is_some_and(|m| m.view_mode == super::freeplay::FreeplayViewMode::Genesis);
    if !open {
        if view.open {
            for e in &q.entities {
                commands.entity(e).despawn();
            }
            *view = FreeplayView::default();
        }
        return;
    }
    let look_ref = look.as_deref();
    let look_gen = look_ref.map_or(0, |l| l.generation);
    if !view.open || view.last_look_gen != look_gen {
        if view.open {
            for e in &q.entities {
                commands.entity(e).despawn();
            }
        }
        spawn_screen(&mut commands, &menu, look_ref, &mut view, &mut assets);
        return;
    }

    let dt = time.delta_secs().min(0.1);
    let current = menu.songs.get(menu.song_idx);

    // Background colour eases towards the selected song's week colour (~0.9 s).
    let target = week_rgb(current.map_or("", |s| s.color.as_str()));
    view.color = lerp_rgb(view.color, target, 1.0 - (-dt * 5.0).exp());
    for mut sprite in &mut q.bg {
        sprite.color = Color::srgb(view.color[0], view.color[1], view.color[2]);
    }

    let visible = match look_ref {
        Some(l) => menu.freeplay_visible_sorted(l),
        None => menu.freeplay_visible(),
    };
    let selected_pos = visible
        .iter()
        .position(|&i| i == menu.song_idx)
        .unwrap_or(0) as f32;
    let t = lerp_factor(dt, 0.015);
    let flicker_elapsed = FREEPLAY_CONFIRM_S - menu.confirm_timer_s;
    for (entity, row, mut tf, mut vis) in &mut q.rows {
        let Some(pos) = visible.iter().position(|&i| i == row.0) else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        vis.set_if_neq(Visibility::Inherited);
        let target_y = row_target_y(pos as f32 - selected_pos);
        let Some(y) = view.row_y.get_mut(row.0) else {
            continue;
        };
        *y += (target_y - *y) * t;
        tf.translation = flx(ROW_X, *y, Z_ROWS);
        let locked = menu
            .songs
            .get(row.0)
            .is_some_and(|s| look_ref.is_some_and(|l| l.is_freeplay_locked(&s.id)));
        let alpha = if locked {
            LOCKED_ALPHA
        } else if row.0 != menu.song_idx {
            UNSELECTED_ALPHA
        } else if menu.confirming() {
            flicker_alpha(flicker_elapsed)
        } else {
            1.0
        };
        set_alphabet_text_alpha(entity, alpha, &mut q.alpha_texts, &mut q.alpha_chars);
    }

    let diff = menu.freeplay_diff().to_uppercase();
    if view.last_diff != diff {
        for (kind, mut text) in &mut q.texts {
            if *kind == FreeplayText::Difficulty {
                **text = format!("< {diff} >");
            }
        }
        view.last_diff = diff;
    }

    let (score_id, score_key) = current.map_or((String::new(), String::new()), |song| {
        (
            song.id.clone(),
            score_key(menu.freeplay_diff(), &song.variation),
        )
    });
    let shown_key = format!("{score_id}\n{score_key}");
    if view.last_score_key != shown_key {
        let record = assets
            .save
            .as_deref()
            .and_then(|save| save.song_score(&score_id, &score_key));
        let (score, accuracy) = freeplay_score_lines(record);
        for (kind, mut text) in &mut q.texts {
            match kind {
                FreeplayText::Score => **text = score.clone(),
                FreeplayText::Accuracy => **text = accuracy.clone(),
                FreeplayText::Difficulty => {}
            }
        }
        view.last_score_key = shown_key;
    }
}

/// Score box lines for a saved score (zero when the song has none).
pub(crate) fn freeplay_score_lines(record: Option<&ScoreRecord>) -> (String, String) {
    let (score, percent) = record.map_or((0, 0), |r| {
        (r.score, (r.completion() * 100.0).floor() as u32)
    });
    (format!("SCORE: {score}"), format!("ACCURACY: {percent}%"))
}

fn spawn_screen(
    commands: &mut Commands,
    menu: &MainMenuState,
    look: Option<&MenuScriptLook>,
    view: &mut FreeplayView,
    assets: &mut FreeplayAssets,
) {
    view.open = true;
    view.last_look_gen = look.map_or(0, |l| l.generation);
    let mods = &*assets.mods;
    let asset_server = &*assets.asset_server;

    // Background scaled to the screen width, keeping its aspect ratio.
    let bg_size = png_size(mods, MENU_DESAT_PATH)
        .filter(|s| s.x > 0.0)
        .map_or(Vec2::new(SCREEN_WIDTH, SCREEN_HEIGHT), |s| {
            Vec2::new(SCREEN_WIDTH, s.y * SCREEN_WIDTH / s.x)
        });
    view.color = week_rgb(
        menu.songs
            .get(menu.song_idx)
            .map_or("", |s| s.color.as_str()),
    );
    commands.spawn((
        Sprite {
            image: load_menu_image(mods, asset_server, MENU_DESAT_PATH),
            color: Color::srgb(view.color[0], view.color[1], view.color[2]),
            custom_size: Some(bg_size),
            ..default()
        },
        Anchor::CENTER,
        Transform::from_xyz(0.0, 0.0, Z_BG),
        Visibility::Visible,
        FreeplayBg,
        FreeplayEntity,
    ));

    // Song rows, placed at their final positions on the first frame.
    let visible = match look {
        Some(l) => menu.freeplay_visible_sorted(l),
        None => menu.freeplay_visible(),
    };
    let selected_pos = visible
        .iter()
        .position(|&i| i == menu.song_idx)
        .unwrap_or(0) as f32;
    view.row_y = vec![row_target_y(0.0); menu.songs.len()];
    if let Some(font) = assets.font_cache.get_or_load(
        AtlasFont::Bold,
        Some(mods),
        asset_server,
        &mut assets.layouts,
    ) {
        for (i, song) in menu.songs.iter().enumerate() {
            let pos = visible.iter().position(|&v| v == i);
            let y = pos.map_or(-2000.0, |p| row_target_y(p as f32 - selected_pos));
            view.row_y[i] = y;
            let locked = look.is_some_and(|l| l.is_freeplay_locked(&song.id));
            let alpha = if locked {
                LOCKED_ALPHA
            } else if i == menu.song_idx {
                1.0
            } else {
                UNSELECTED_ALPHA
            };
            let mut label = song.name.to_uppercase();
            if locked {
                label.push_str(" [LOCKED]");
            }
            let ent = spawn_alphabet_text(
                commands,
                AtlasFont::Bold,
                font,
                &label,
                flx(ROW_X, y, Z_ROWS),
                ROW_SCALE,
                alpha,
                None,
            );
            let vis = if pos.is_some() {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            commands
                .entity(ent)
                .insert((vis, FreeplayRow(i), FreeplayEntity));
        }
    }

    // Top-right box: difficulty, score and accuracy.
    commands.spawn((
        rect_tl(
            SCREEN_WIDTH - BOX_W,
            0.0,
            BOX_W,
            BOX_H,
            Z_BOX,
            Color::srgba(0.0, 0.0, 0.0, 0.6),
        ),
        FreeplayEntity,
    ));
    let font = vcr_font(mods, asset_server);
    let diff = menu.freeplay_diff().to_uppercase();
    let lines = [
        (FreeplayText::Difficulty, format!("< {diff} >"), 20.0, 32.0),
        (FreeplayText::Score, "SCORE: 0".to_string(), 60.0, 24.0),
        (
            FreeplayText::Accuracy,
            "ACCURACY: 0%".to_string(),
            90.0,
            24.0,
        ),
    ];
    for (kind, value, y, size) in lines {
        commands.spawn((
            vcr_text(
                &font,
                value,
                size,
                Color::WHITE,
                Anchor::TOP_RIGHT,
                Justify::Right,
                flx(SCREEN_WIDTH - 20.0, y, Z_BOX + 1.0),
            ),
            kind,
            FreeplayEntity,
        ));
    }
    view.last_diff = diff;
}

/// Draws the Freeplay sub-screen after the main menu has handled input.
pub struct FreeplayMenuPlugin;

impl Plugin for FreeplayMenuPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<FreeplayView>().add_systems(
            Update,
            draw_freeplay_system
                .after(super::main_menu::tick_main_menu_system)
                .after(super::menu_scripts::tick_menu_scripts_system),
        );
    }
}
