//! Building the screen: `open_screen` and the sprite helpers it uses.

use super::*;

const SONG_FONT: &str = "ui/fonts/tardling.png";

const SONG_FONT_LETTERS: &str =
    "AaBbCcDdEeFfGgHhiIJjKkLlMmNnOoPpQqRrSsTtUuVvWwXxYyZz:1234567890().-";

const GLYPH_ADVANCE: f32 = 49.0 - 15.0;
const DIFFICULTY_MASK_X: f32 = DIFFICULTY_X - 30.0;
const HIGHSCORE_SHEET: &str = "ui/results/interface/highscore-new";
const HIGHSCORE_TOP_LEFT: [f32; 2] = [44.0, 557.0];

fn naughty(assets: &ResultsAssets) -> bool {
    assets
        .preferences
        .as_deref()
        .is_none_or(|p| p.snapshot().naughtyness)
}

/// Difficulty image of a difficulty id (`pico-hard` → `hard`).
fn difficulty_image(mods: &ModRegistry, difficulty: &str) -> String {
    let diff = difficulty
        .rsplit('-')
        .next()
        .unwrap_or(difficulty)
        .to_ascii_lowercase();
    let path = format!("ui/results/difficulty/{diff}.png");
    if mods.file_exists(&path) {
        path
    } else {
        "ui/results/difficulty/normal.png".to_string()
    }
}

pub(super) fn spawn_image(
    commands: &mut Commands,
    assets: &ResultsAssets,
    rel: &str,
    top_left: [f32; 2],
    z: f32,
    visible: bool,
) -> (Entity, [f32; 2]) {
    let size = assets
        .mods
        .resolve_file(rel)
        .and_then(|p| png_size(&p))
        .unwrap_or([1.0, 1.0]);
    let texture = load_plain(assets, rel);
    let entity = commands
        .spawn((
            Sprite::from_image(texture),
            Transform::from_xyz(0.0, 0.0, z),
            if visible {
                Visibility::Visible
            } else {
                Visibility::Hidden
            },
            FlxImage {
                top_left,
                size,
                z,
                color: Color::WHITE,
                clip_left_x: None,
            },
            ResultsEntity,
        ))
        .id();
    (entity, size)
}

pub(super) fn load_plain(assets: &ResultsAssets, rel: &str) -> Handle<Image> {
    let srv = assets
        .mods
        .resolve_asset_server_path(rel)
        .unwrap_or_else(|| rel.to_string());
    crate::core::render::texture_quality::load_texture(
        &assets.asset_server,
        srv,
        crate::core::render::texture_quality::TextureLoad::PLAIN,
    )
}

/// A vertical two-colour gradient covering the screen.
fn spawn_gradient(
    commands: &mut Commands,
    images: &mut Assets<Image>,
    top: [u8; 3],
    bottom: [u8; 3],
    z: f32,
    visible: bool,
) -> Entity {
    use bevy::asset::RenderAssetUsages;
    use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
    const STEPS: u32 = 64;
    let mut rgba = Vec::with_capacity(STEPS as usize * 4);
    for i in 0..STEPS {
        let t = i as f32 / (STEPS - 1) as f32;
        for c in 0..3 {
            let v = f32::from(top[c]) + (f32::from(bottom[c]) - f32::from(top[c])) * t;
            rgba.push(v.round() as u8);
        }
        rgba.push(255);
    }
    let image = Image::new(
        Extent3d {
            width: 1,
            height: STEPS,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        rgba,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    commands
        .spawn((
            Sprite {
                image: images.add(image),
                custom_size: Some(Vec2::new(SCREEN_WIDTH, SCREEN_HEIGHT)),
                ..default()
            },
            Transform::from_xyz(0.0, 0.0, z),
            if visible {
                Visibility::Visible
            } else {
                Visibility::Hidden
            },
            ResultsFree,
            ResultsEntity,
        ))
        .id()
}

fn spawn_sparrow(
    commands: &mut Commands,
    sheet: &SparrowSheet,
    anims: &[(&str, &str)],
    top_left: [f32; 2],
    z: f32,
) -> Entity {
    spawn_sparrow_playing(commands, sheet, anims, None, top_left, z)
}

/// Like [`spawn_sparrow`], already playing `initial`.
pub(super) fn spawn_sparrow_playing(
    commands: &mut Commands,
    sheet: &SparrowSheet,
    anims: &[(&str, &str)],
    initial: Option<&str>,
    top_left: [f32; 2],
    z: f32,
) -> Entity {
    let mut ctrl = sheet.controller(anims);
    if let Some(name) = initial {
        ctrl.play(name, true, false, 0);
    }
    commands
        .spawn((
            sheet.sprite(),
            Transform::from_xyz(0.0, 0.0, z),
            Visibility::Hidden,
            ctrl,
            sheet.placement(top_left, z),
            ResultsEntity,
        ))
        .id()
}

pub(super) fn open_screen(
    commands: &mut Commands,
    assets: &mut ResultsAssets,
    params: ResultsParams,
    replay_key: Option<KeyCode>,
) -> ScreenState {
    let mods = assets.mods.clone();
    let replay = params.replay.clone().filter(|_| replay_key.is_some());
    if let (Some(_), Some(key)) = (&replay, replay_key) {
        let font = crate::ui::genesis_style::vcr_font(&mods, &assets.asset_server);
        commands.spawn((
            crate::ui::genesis_style::vcr_text(
                &font,
                format!(
                    "[{}] Watch replay",
                    crate::input::controls::primary_keycode_name(key)
                ),
                24.0,
                Color::WHITE,
                bevy::sprite::Anchor::BOTTOM_RIGHT,
                bevy::text::Justify::Right,
                crate::ui::genesis_style::flx(
                    SCREEN_WIDTH - 20.0,
                    SCREEN_HEIGHT - 16.0,
                    z_of(1400),
                ),
            ),
            crate::ui::text_outline::TextOutline::black(2.0),
            ResultsEntity,
        ));
    }
    let rank = data::results_rank_with(&params.tallies, params.lazer_accuracy);
    let timing = data::rank_timing(rank);
    let clear_target = data::clear_percent_with(&params.tallies, params.lazer_accuracy);
    let character = params
        .results_character
        .clone()
        .filter(|c| !c.trim().is_empty())
        .unwrap_or_else(|| data::results_character_id(&mods, &params.character_id));
    let character_data = data::load_playable_character(&mods, &character);
    let mut rng = StickerRng::from_time();

    // Background and flash gradients.
    spawn_gradient(
        commands,
        &mut assets.images,
        [0xFE, 0xCC, 0x5C],
        [0xFD, 0xC0, 0x5C],
        0.0,
        true,
    );
    let bg_flash = spawn_gradient(
        commands,
        &mut assets.images,
        [0xFF, 0xF1, 0xA6],
        [0xFF, 0xF1, 0xBE],
        z_of(20),
        false,
    );

    let mut eps = 0.0_f32;
    let mut z = |z_index: i32| {
        eps += 0.0001;
        z_of(z_index) + eps
    };
    let mut one_shots = Vec::new();
    let layouts = &mut assets.layouts;
    let load = |layouts: &mut Assets<TextureAtlasLayout>, rel: &str| {
        SparrowSheet::load(&mods, &assets.asset_server, layouts, rel)
    };
    for (rel, anim, prefix, top_left, z_index, cue) in [
        (
            "ui/results/interface/sound-system",
            "idle",
            "sound system",
            [-15.0, -180.0],
            1100,
            Cue::SoundSystem,
        ),
        (
            "ui/results/interface/results",
            "result",
            "results instance 1",
            [SCREEN_WIDTH - 1480.0, -10.0],
            1200,
            Cue::ResultsAnim,
        ),
        (
            "ui/results/interface/ratings-popin",
            "idle",
            "Categories",
            [-135.0, 135.0],
            1200,
            Cue::Ratings,
        ),
        (
            "ui/results/interface/score-popin",
            "score",
            "tally score",
            [-180.0, 515.0],
            1200,
            Cue::ScorePopin,
        ),
    ] {
        if let Some(sheet) = load(layouts, rel) {
            let entity = spawn_sparrow(commands, &sheet, &[(anim, prefix)], top_left, z(z_index));
            one_shots.push(OneShot { entity, anim, cue });
        }
    }
    // `NEW HIGHSCORE`, shown at the rank's highscore time (`ResultState.highscoreNew`).
    let highscore = if params.new_highscore {
        load(layouts, HIGHSCORE_SHEET).map(|sheet| {
            spawn_sparrow(
                commands,
                &sheet,
                &[(HIGHSCORE_ANIM, "highscoreAnim0")],
                HIGHSCORE_TOP_LEFT,
                z(1200),
            )
        })
    } else {
        None
    };

    // Difficulty, title and the small clear percent that drop in together.
    let diff_path = difficulty_image(&mods, &params.difficulty);
    let (difficulty, difficulty_size) = spawn_image(
        commands,
        assets,
        &diff_path,
        [DIFFICULTY_X, -100.0],
        z(1000),
        true,
    );
    commands.entity(difficulty).insert(FlxImage {
        top_left: [DIFFICULTY_X, -difficulty_size[1]],
        size: difficulty_size,
        z: z(1000),
        color: Color::WHITE,
        clip_left_x: Some(DIFFICULTY_MASK_X),
    });
    let font = load_plain(assets, SONG_FONT);
    let title_z = z(1000);
    let title_glyphs: Vec<(Entity, usize, f32)> = params
        .title
        .chars()
        .enumerate()
        .filter_map(|(i, ch)| {
            let cell = SONG_FONT_LETTERS.chars().position(|c| c == ch)?;
            let entity = commands
                .spawn((
                    Sprite::from_image(font.clone()),
                    Transform::from_xyz(0.0, 0.0, title_z),
                    Visibility::Hidden,
                    ResultsFree,
                    ResultsEntity,
                ))
                .id();
            Some((entity, cell, i as f32 * GLYPH_ADVANCE))
        })
        .collect();
    let title_chars = params.title.chars().count() as f32;
    let title_width = if title_chars > 0.0 {
        title_chars * GLYPH_ADVANCE + (GLYPH_SIZE[0] - GLYPH_ADVANCE)
    } else {
        0.0
    };

    let (top_bar, _) = spawn_image(
        commands,
        assets,
        "ui/results/interface/top-bar-black.png",
        [0.0, -TOP_BAR_HEIGHT],
        z(1010),
        true,
    );

    // Score: ten digital digits.
    let layouts = &mut assets.layouts;
    let mut score_digits = Vec::new();
    let mut score_sheet_start = 10;
    if let Some(sheet) = load(layouts, "ui/results/interface/score-digital-numbers") {
        let slots = score_slots(params.score, 10);
        score_sheet_start = slots.iter().position(Option::is_some).unwrap_or(10);
        let score_z = z(1200);
        for (i, slot) in slots.iter().enumerate() {
            // The original group adds its own position to each digit's.
            let initial = if slot.is_some() { "gone" } else { "10" };
            let entity = spawn_sparrow_playing(
                commands,
                &sheet,
                &SCORE_ANIMS,
                Some(initial),
                [35.0 * 2.0 + 65.0 * i as f32, 305.0 * 2.0],
                score_z,
            );
            score_digits.push(ScoreDigit {
                entity,
                digit: 10,
                glow: true,
                started: false,
                replayed: false,
                final_digit: slot.unwrap_or(10),
                start_s: None,
                ticks: 0,
                tween_start_s: None,
                final_delay_s: 0.0,
                replay_at_s: None,
            });
        }
    }

    // Tallies: notes hit, max combo, then each judgement.
    let t = &params.tallies;
    let wide = t.total_notes_hit >= 1000;
    let tally_rows: [(u32, f32, f32, Option<[u8; 3]>); 7] = [
        (
            t.total_notes_hit,
            if wide { 345.0 } else { 375.0 },
            150.0,
            None,
        ),
        (t.max_combo, if wide { 345.0 } else { 375.0 }, 200.0, None),
        (t.sick, 230.0, 277.0, Some([0x89, 0xE5, 0x9E])),
        (t.good, 210.0, 331.0, Some([0x89, 0xC9, 0xE5])),
        (t.bad, 190.0, 385.0, Some([0xE6, 0xCF, 0x8A])),
        (t.shit, 220.0, 439.0, Some([0xE6, 0x8C, 0x8A])),
        (t.missed, 260.0, 493.0, Some([0xC6, 0x8A, 0xE6])),
    ];
    let mut tallies = Vec::new();
    if let Some(sheet) = load(layouts, "ui/results/interface/tallie-number") {
        let tally_z = z(1200);
        for (ind, (needed, x, y, color)) in tally_rows.into_iter().enumerate() {
            let digits = (0..digits_of(u64::from(needed)).len())
                .map(|i| {
                    let entity = spawn_sparrow(
                        commands,
                        &sheet,
                        &TALLY_ANIMS,
                        [x + 43.0 * i as f32, y],
                        tally_z,
                    );
                    if let Some([r, g, b]) = color {
                        commands.entity(entity).insert(FlxSparrow {
                            color: Color::srgb_u8(r, g, b),
                            ..sheet.placement([x + 43.0 * i as f32, y], tally_z)
                        });
                    }
                    entity
                })
                .collect();
            tallies.push(TallyCounter {
                needed,
                show_s: 1.2 + 0.3 * ind as f32,
                digits,
            });
        }
    }

    // Clear percent counters share three digit sheets.
    let percent_sheets = [
        load(layouts, "ui/results/clear-percent/number-left"),
        load(layouts, "ui/results/clear-percent/number-right"),
        load(layouts, "ui/results/clear-percent/number-small"),
    ];
    let percent_sheets = match percent_sheets {
        [Some(left), Some(right), Some(small)] => Some([left, right, small]),
        _ => {
            warn!("[Results] clear percent sheets not found");
            None
        }
    };
    let (small_text, small_text_size) = spawn_image(
        commands,
        assets,
        "ui/results/clear-percent/percent-small.png",
        [0.0, 0.0],
        z(1000),
        false,
    );
    let small_height = small_text_size[1].max(
        percent_sheets
            .as_ref()
            .map_or(0.0, |sheets| sheets[2].canvas[1]),
    );
    let small_percent = PercentCounter {
        small: true,
        pos: [0.0, 0.0],
        number: clear_target,
        text: small_text,
        digits: Vec::new(),
        color: Color::WHITE,
        visible: false,
    };

    let mut marquee = Marquee {
        cycle_s: 0.0,
        timer_s: 1.0,
        auto_scroll: false,
        moving: false,
        speed_tween_s: None,
        base_speed: Vec2::new(
            -TITLE_ANGLE_DEG.to_radians().cos(),
            -TITLE_ANGLE_DEG.to_radians().sin(),
        ),
        title: Vec2::ZERO,
        title_width,
        difficulty: Vec2::ZERO,
        difficulty_size,
        small: Vec2::ZERO,
        small_height,
        drops: [None; 3],
    };
    marquee.start_cycle(0.0, 1.0, false);

    // The character's animations for the rank.
    let naughty = naughty(assets);
    let mut characters = Vec::new();
    if let Some(results) = character_data.as_ref().and_then(|c| c.results.as_ref()) {
        for anim in results.animations(rank) {
            if !anim.passes_filter(naughty) {
                continue;
            }
            let start = anim.start_frame_label.pick(|| rng.unit() * 100.0);
            let anim_z = z_of(anim.z_index.unwrap_or(500));
            characters.push(CharacterAnim::new(
                commands,
                &mods,
                &assets.asset_server,
                &mut assets.layouts,
                anim.clone(),
                start,
                timing.character_s,
                anim_z,
            ));
        }
    }
    let music_dir = character_data
        .as_ref()
        .and_then(|c| c.results.as_ref())
        .and_then(|r| r.music(rank))
        .map_or_else(
            || data::default_results_music(rank).to_string(),
            str::to_string,
        );
    let sticker_pack = data::resolve_sticker_pack(
        params.script_sticker_pack.as_deref(),
        params.song_sticker_pack.as_deref(),
        character_data
            .as_ref()
            .and_then(|c| c.sticker_pack.as_deref()),
    );
    let return_screen = if params.story_mode {
        MenuReturnScreen::StorySelect
    } else {
        MenuReturnScreen::FreeplaySelect
    };
    let summary = ResultsSummary {
        params,
        rank,
        clear_percent: clear_target,
        character,
    };
    ScreenState {
        summary,
        timing,
        clear_target,
        now_s: 0.0,
        fired: Vec::new(),
        one_shots,
        highscore,
        bg_flash,
        bg_flash_tween: None,
        top_bar,
        difficulty,
        title_glyphs,
        marquee,
        score_digits,
        score_sheet_start,
        tallies,
        big_percent: None,
        big_percent_last: 0,
        big_percent_done: false,
        small_percent,
        percent_sheets,
        characters,
        rank_text: None,
        music: Music::Waiting,
        music_dir,
        exit: None,
        sticker_pack,
        return_screen,
        replay,
    }
}
