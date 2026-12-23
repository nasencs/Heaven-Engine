//! Song capsules: their sprites, rank badges, BPM and rating digits, pixel icons, and how they
//! move, jump and glow.

use super::*;

const Z_CAPSULE: f32 = 40.0;
/// `SongMenuItem.realScaled`.
const CAPSULE_SCALE: f32 = 0.8;
/// Height of the capsule frame canvas in `capsule-bf.xml`.
const CAPSULE_FRAME_H: f32 = 132.0;
/// Blur of the tight glow every title has.
const TITLE_HALO_BLUR: f32 = 0.35;
const FONT_WEEK_PATH: &str = "ui/fonts/YoureGone-Regular.otf";
const BPM_ICON_PATH: &str = "ui/freeplay/interface/freeplay-capsule/bpm.png";
const DIFF_LABEL_PATH: &str = "ui/freeplay/interface/freeplay-capsule/difficulty.png";
const SMALL_NUMBERS_SHEET: &str = "ui/freeplay/interface/freeplay-capsule/numbers-small";
const BIG_NUMBERS_SHEET: &str = "ui/freeplay/interface/freeplay-capsule/numbers-big";
const FAVORITE_SHEET: &str = "ui/freeplay/interface/favorite";
const RANK_BADGE_SHEET: &str = "ui/freeplay/interface/freeplay-capsule/rank-badge";

/// The capsule rank badge sheet's frames per rank.
#[derive(Clone)]
pub(super) struct RankBadgeFrames {
    pub(super) geom: FrameGeom,
    pub(super) canvas: [f32; 2],
    frames: Vec<(ClearRank, Vec<usize>)>,
}

impl RankBadgeFrames {
    pub(super) fn of(&self, rank: ClearRank) -> &[usize] {
        self.frames
            .iter()
            .find(|(r, _)| *r == rank)
            .map_or(&[][..], |(_, f)| f.as_slice())
    }
}

/// Pixel icon of a capsule: `idle` loops at 10 fps; confirming plays `confirm`, then loops
/// `confirm-hold`.
#[derive(Component)]
pub(crate) struct VSliceCapsuleIcon {
    slot: usize,
    geom: FrameGeom,
    origin: [f32; 2],
    idle: Vec<usize>,
    confirm: Vec<usize>,
    hold: Vec<usize>,
}

impl VSliceCapsuleIcon {
    fn frame(&self, time_s: f32, confirm_s: Option<f32>) -> Option<usize> {
        let step = |s: f32| (s.max(0.0) * 10.0) as usize;
        let looped = |frames: &[usize], n: usize| frames.get(n % frames.len().max(1)).copied();
        confirm_s
            .filter(|_| !self.confirm.is_empty())
            .and_then(|s| {
                let n = step(s);
                self.confirm.get(n).copied().or_else(|| {
                    looped(&self.hold, n - self.confirm.len())
                        .or_else(|| self.confirm.last().copied())
                })
            })
            .or_else(|| looped(&self.idle, step(time_s)))
    }
}

/// The week label of a capsule, scaled around its centre once its size is known.
#[derive(Component)]
pub(crate) struct VSliceCapsuleWeek {
    pub(super) pos: [f32; 2],
}

#[derive(Component)]
pub(crate) struct VSliceCapsule {
    /// Display slot (`0` = Random, `1..=visible.len()` = song rows).
    pub(super) slot: usize,
    /// Current Flixel top-left of the `SongMenuItem` group, eased towards its target.
    pub(super) pos: Vec2,
}

#[derive(Component)]
pub(crate) struct VSliceCapsuleBg {
    pub(super) slot: usize,
    geom: FrameGeom,
    /// Scale origin: the centre of the sheet's first frame canvas, as Flixel sets it.
    origin: [f32; 2],
}

/// The song title of a capsule (alpha 0.6 while unselected).
#[derive(Component)]
pub(crate) struct VSliceCapsuleTitle {
    pub(super) slot: usize,
    pub(super) song_id: Option<String>,
    pub(super) has_rank: bool,
}

/// The visible part of a title too long for its capsule, from the title sheet.
#[derive(Component)]
pub(crate) struct VSliceCapsuleTitleClip {
    pub(super) slot: usize,
}

/// The tight glow around a title (`CapsuleText`'s `GlowFilter`), on every capsule.
#[derive(Component)]
pub(crate) struct VSliceCapsuleTitleHalo {
    pub(super) slot: usize,
    pub(super) color: Color,
}

/// The clear-rank badge of a capsule (dimmed while unselected).
#[derive(Component)]
pub(crate) struct VSliceCapsuleRank {
    pub(super) slot: usize,
    /// Local z (the blurred glow sits under the sharp badge).
    pub(super) z: f32,
}

#[derive(Component)]
pub(crate) struct VSliceCapsuleGlowSprite;

#[derive(Component)]
pub(crate) struct VSliceCapsuleFav {
    slot: usize,
    song_id: String,
    /// `favIconBlurred`: a second copy (ADD) that brightens the selected capsule's.
    blurred: bool,
    pos: [f32; 2],
    canvas: [f32; 2],
    geom: FrameGeom,
    frames: Vec<usize>,
}

#[derive(Component)]
pub(crate) struct VSliceCapsuleRatingDigit {
    slot: usize,
    place: usize,
    geom: FrameGeom,
}

/// Text a script shows instead of a capsule's rating digits (`rating:<song>` slot).
#[derive(Component)]
pub(crate) struct VSliceCapsuleRatingText {
    slot: usize,
}

/// `SongMenuItem` song title: `CapsuleText(capsule.width * 0.26, 45)` plus FlxText's 2 px
/// gutter, at `40 * realScaled` px.
pub(super) const CAPSULE_TITLE_POS: [f32; 2] = [612.0 * 0.26 + 2.0, 47.0];
pub(super) const CAPSULE_TITLE_SIZE: f32 = 32.0;
/// Size of a script's text in place of the rating digits.
const CAPSULE_RATING_TEXT_SIZE: f32 = 48.0;

/// `CapsuleNumber.set_digit`: `1` and `3` are nudged right by their offsets.
fn capsule_digit_shift(digit: u32) -> f32 {
    match digit {
        1 => 4.0,
        3 => 1.0,
        _ => 0.0,
    }
}

/// `SongMenuItem.updateBPM`: the three BPM digits (zero-padded) with their group-local x.
pub(crate) fn capsule_bpm_digits(bpm: u32) -> [(u32, f32); 3] {
    let shift_x = if bpm / 100 == 1 { 186.0 } else { 191.0 };
    let digits = [
        if bpm < 100 { 0 } else { (bpm / 100) % 10 },
        if bpm < 10 { 0 } else { (bpm / 10) % 10 },
        bpm % 10,
    ];
    let mut temp_shift = 0.0;
    let mut out = [(0, 0.0); 3];
    for (i, (slot, digit)) in out.iter_mut().zip(digits).enumerate() {
        if i == 1 && bpm >= 10 && digit == 1 {
            temp_shift = -4.0;
        }
        if i == 2 && digit == 1 {
            temp_shift -= 4.0;
        }
        *slot = (
            digit,
            shift_x + i as f32 * 11.0 + temp_shift + capsule_digit_shift(digit),
        );
    }
    out
}

/// `SongMenuItem.updateDifficultyRating`: two zero-padded digits.
pub(crate) fn capsule_rating_digit(rating: u32, place: usize) -> u32 {
    if place == 0 {
        (rating / 10) % 10
    } else {
        rating % 10
    }
}

/// Local centre of difficulty digit `place` (`CapsuleNumber(466 + i * 30, 32, big)`, 0.9).
fn rating_digit_center(geom: &FrameGeom, index: usize, place: usize, digit: u32) -> Vec3 {
    geom.center(
        index,
        [
            466.0 + place as f32 * 30.0 + capsule_digit_shift(digit),
            32.0,
        ],
        [0.0, 0.0],
        [0.9, 0.9],
        1.2,
    )
}

/// `rank-badge` animation of a clear rank (`ScoringRank.getFreeplayRankIconAsset`).
fn rank_badge_prefix(rank: ClearRank) -> &'static str {
    match rank {
        ClearRank::Marvelous => "PERFECT rank GOLD",
        ClearRank::Perfect => "PERFECT rank",
        ClearRank::Excellent => "EXCELLENT rank",
        ClearRank::Great => "GREAT rank",
        ClearRank::Good => "GOOD rank",
        ClearRank::Loss => "LOSS rank",
    }
}

/// `PixelatedIcon.setCharacter`: the longest `-`-separated prefix of `character` with a
/// `ui/freeplay/characters/<prefix>.png` (`mom-car` uses `mom`), without the extension.
pub(crate) fn pixel_icon_path(character: &str, exists: impl Fn(&str) -> bool) -> Option<String> {
    let mut name = String::new();
    let mut found = None;
    for (i, part) in character.split('-').enumerate() {
        if i > 0 {
            name.push('-');
        }
        name.push_str(part);
        let rel = format!("ui/freeplay/characters/{name}");
        if exists(&format!("{rel}.png")) {
            found = Some(rel);
        }
    }
    found
}

/// Flixel top-left `(x, y)` a capsule at `slot` moves to while `selected_slot` is selected:
/// V-Slice `FreeplayState.changeSelection` with `SongMenuItem.intendedX/intendedY` (16:9, so no
/// cutout shift). The selected capsule sits at index 1 under the Random one.
pub(crate) fn capsule_target_pos(slot: usize, selected_slot: usize) -> (f32, f32) {
    let index = slot as f32 + 1.0 - selected_slot as f32;
    let mut y = index * (CAPSULE_FRAME_H * CAPSULE_SCALE + 10.0) + 120.0;
    // Edge capsules go further offscreen, and the ones above the selection 100 px more.
    if index < 0.0 {
        y -= 50.0;
    } else if index > 4.0 {
        y += 10.0;
    }
    if slot + 1 < selected_slot {
        y -= 100.0;
    }
    (270.0 + 60.0 * index.sin(), y)
}

/// Maps `'0'..='9'` to Sparrow frames inside `numbers-small` / `numbers-big`.
fn build_capsule_digit_map(sheet: &SparrowSheet) -> HashMap<char, usize> {
    let names = [
        ('0', "ZERO"),
        ('1', "ONE"),
        ('2', "TWO"),
        ('3', "THREE"),
        ('4', "FOUR"),
        ('5', "FIVE"),
        ('6', "SIX"),
        ('7', "SEVEN"),
        ('8', "EIGHT"),
        ('9', "NINE"),
    ];
    let mut map = HashMap::new();
    for (ch, prefix) in names {
        if let Some(frame) = sheet
            .atlas
            .frames
            .iter()
            .find(|f| f.name.to_ascii_uppercase().starts_with(prefix))
            && let Some(&idx) = sheet.indices.get(&frame.name)
        {
            map.insert(ch, idx);
        }
    }
    map
}

/// `PixelatedIcon` position in the capsule.
const ICON_POS: [f32; 2] = [160.0, 35.0];

/// `PixelatedIcon`'s scale origin: V-Slice hard-codes it for two wide icons. Keyed by the icon
/// drawn (`rel`), which a character variant shares with its base.
pub(crate) fn pixel_icon_origin_x(rel: &str) -> f32 {
    match rel.rsplit('/').next().unwrap_or(rel) {
        "parents-christmas" => 140.0,
        "sserafim-kazuha" => 195.0,
        _ => 100.0,
    }
}

/// A Sparrow sheet of the capsules, loaded once per opening; `pixel` keeps it unfiltered.
/// `load` replaces how the sheet's texture is loaded.
fn capsule_sheet_of(
    cache: &mut HashMap<String, Option<Arc<SparrowSheet>>>,
    assets: &mut VSliceAssets,
    rel: &str,
    load: Option<TextureLoad>,
) -> Option<Arc<SparrowSheet>> {
    if let Some(sheet) = cache.get(rel) {
        return sheet.clone();
    }
    let mut sheet =
        SparrowSheet::load(&assets.mods, &assets.asset_server, &mut assets.layouts, rel);
    if let Some(load) = load
        && let Some(sheet) = sheet.as_mut()
        && let Some(path) = assets.mods.resolve_file(&format!("{rel}.png"))
    {
        sheet.texture = load_texture(
            &assets.asset_server,
            assets.mods.to_asset_server_path(&path),
            load,
        );
    }
    let sheet = sheet.map(Arc::new);
    cache.insert(rel.to_string(), sheet.clone());
    sheet
}

/// Spawns the capsules of `model.list` under the Random one, jumping in from the right edge
/// (unless the intro is skipped), and their title sheet.
pub(super) fn spawn_capsules(
    commands: &mut Commands,
    menu: &MainMenuState,
    model: &FreeplayModel,
    look: Option<&MenuScriptLook>,
    view: &mut VSliceFreeplayView,
    assets: &mut VSliceAssets,
    ranked_song: Option<&(String, ClearRank)>,
) {
    let now_s = view.transition.open_s;
    view.capsule_jump_start_s = (!view.transition.skip_intro).then_some(now_s);
    view.selected_since_s = now_s;
    let diff = menu.freeplay_diff();
    let style = model.style.as_ref();
    let text_color = style
        .and_then(|s| s.capsule_text_colors.first())
        .map_or(Color::srgb(0.0, 0.8, 1.0), |h| {
            parse_hex_color(h, Color::srgb(0.0, 0.8, 1.0))
        });
    let glow_color = style
        .and_then(|s| s.capsule_text_colors.get(1))
        .map_or(text_color, |h| parse_hex_color(h, text_color));
    let font_5by7 = load_font(assets, FONT_5BY7_PATH);
    let font_week = load_font(assets, FONT_WEEK_PATH);

    // Capsules: Random at slot 0, followed by filtered visible songs.
    let capsule_rel = style
        .map(|s| s.capsule_asset.as_str())
        .unwrap_or("ui/freeplay/interface/freeplay-capsule/capsule/capsule-bf");
    // The capsule's faint cyan glow touches its dark, opaque edge.
    let capsule_load = TextureLoad {
        soften_halo: true,
        keep_uncompressed: true,
        ..TextureLoad::atlas(false)
    };
    let capsule_sheet = capsule_sheet_of(
        &mut view.capsule_sheets,
        assets,
        capsule_rel,
        Some(capsule_load),
    );
    view.capsule_sel_frames.clear();
    view.capsule_unsel_frames.clear();
    if let Some(sheet) = &capsule_sheet {
        let mut sel: Vec<(&str, usize)> = Vec::new();
        let mut unsel: Vec<(&str, usize)> = Vec::new();
        for f in &sheet.atlas.frames {
            if let Some(&idx) = sheet.indices.get(&f.name) {
                if f.name.contains("NOT SELECTED") {
                    unsel.push((f.name.as_str(), idx));
                } else {
                    sel.push((f.name.as_str(), idx));
                }
            }
        }
        sel.sort_by_key(|(name, _)| *name);
        unsel.sort_by_key(|(name, _)| *name);
        view.capsule_sel_frames = sel.into_iter().map(|(_, i)| i).collect();
        view.capsule_unsel_frames = unsel.into_iter().map(|(_, i)| i).collect();
    }

    let fav_sheet = capsule_sheet_of(&mut view.capsule_sheets, assets, FAVORITE_SHEET, None);
    let rank_sheet = capsule_sheet_of(&mut view.capsule_sheets, assets, RANK_BADGE_SHEET, None);
    let small_num_sheet =
        capsule_sheet_of(&mut view.capsule_sheets, assets, SMALL_NUMBERS_SHEET, None);
    let small_digit_map = small_num_sheet
        .as_deref()
        .map(build_capsule_digit_map)
        .unwrap_or_default();
    let big_num_sheet = capsule_sheet_of(&mut view.capsule_sheets, assets, BIG_NUMBERS_SHEET, None);
    view.big_digit_frames = big_num_sheet
        .as_deref()
        .map(build_capsule_digit_map)
        .unwrap_or_default();

    let bpm_tex = assets
        .mods
        .resolve_file(BPM_ICON_PATH)
        .map(|_| load_menu_image(&assets.mods, &assets.asset_server, BPM_ICON_PATH));
    let diff_lbl_tex = assets
        .mods
        .resolve_file(DIFF_LABEL_PATH)
        .map(|_| load_menu_image(&assets.mods, &assets.asset_server, DIFF_LABEL_PATH));

    let mut slots: Vec<(usize, Option<usize>)> = Vec::with_capacity(model.list.len() + 1);
    slots.push((0, None));
    for (i, &song_idx) in model.list.iter().enumerate() {
        slots.push((i + 1, Some(song_idx)));
    }

    view.slot_songs.clear();

    // `SongMenuItem` geometry: children sit at fixed offsets from the group's top-left and are
    // not scaled with the capsule.
    let selected_slot = model.selected_slot(menu.song_idx);
    view.selected_slot = selected_slot;
    let capsule_geom = capsule_sheet.as_deref().map(FrameGeom::of);
    let capsule_origin = capsule_sheet
        .as_deref()
        .map_or([306.0, 66.0], |s| [s.canvas[0] * 0.5, s.canvas[1] * 0.5]);
    let small_geom = small_num_sheet.as_deref().map(FrameGeom::of);
    let big_geom = big_num_sheet.as_deref().map(FrameGeom::of);
    let fav_geom = fav_sheet.as_deref().map(FrameGeom::of);
    let fav_frames = fav_sheet
        .as_deref()
        .map(|s| frames_of(s, "favorite heart"))
        .unwrap_or_default();
    let rank_geom = rank_sheet.as_deref().map(FrameGeom::of);
    view.rank_badges = rank_sheet
        .as_deref()
        .zip(rank_geom.clone())
        .map(|(sheet, geom)| RankBadgeFrames {
            geom,
            canvas: sheet.canvas,
            frames: ClearRank::ALL
                .iter()
                .map(|&r| (r, frames_of(sheet, rank_badge_prefix(r))))
                .collect(),
        });
    let bpm_size = png_size(&assets.mods, BPM_ICON_PATH).unwrap_or(Vec2::ZERO);
    let diff_lbl_size = png_size(&assets.mods, DIFF_LABEL_PATH).unwrap_or(Vec2::ZERO);
    // `setGraphicSize(width * 0.9)` without `updateHitbox`: scaled around the image centre.
    let label_center = |pos: [f32; 2], size: Vec2| {
        flx_frame_center(
            pos,
            [size.x * 0.5, size.y * 0.5],
            [0.9, 0.9],
            [0.0, 0.0],
            [size.x, size.y],
            1.0,
        )
    };

    let titles: Vec<String> = slots
        .iter()
        .map(|(_, song)| match song {
            None => "Random".to_string(),
            Some(idx) => menu.songs.get(*idx).map_or_else(String::new, |s| {
                let slot_key = format!("capsule:{}", s.id);
                look.and_then(|l| l.freeplay_text(&slot_key))
                    .unwrap_or(&s.name)
                    .to_string()
            }),
        })
        .collect();
    let title_texture = spawn_title_sheet(commands, view, assets, &titles, &font_5by7, glow_color);

    for ((slot, song_opt), title_str) in slots.into_iter().zip(titles) {
        let (x, y) = capsule_target_pos(slot, selected_slot);
        // `initPosition(FlxG.width, 0)` and `y = intendedY + 10` before `initJumpIn`.
        let (x, y) = if view.capsule_jump_start_s.is_some() {
            (SCREEN_WIDTH, y + 10.0)
        } else {
            (x, y)
        };
        let root = commands
            .spawn((
                Transform::from_translation(flx(x, y, Z_CAPSULE)),
                Visibility::Visible,
                VSliceEntity,
                VSliceCapsule {
                    slot,
                    pos: Vec2::new(x, y),
                },
            ))
            .id();

        if let (Some(sheet), Some(geom)) = (&capsule_sheet, &capsule_geom) {
            let init_idx = view.capsule_unsel_frames.first().copied().unwrap_or(0);
            let cap_sprite = commands
                .spawn((
                    Sprite::from_atlas_image(
                        sheet.texture.clone(),
                        TextureAtlas {
                            layout: sheet.layout.clone(),
                            index: init_idx,
                        },
                    ),
                    Anchor::CENTER,
                    Transform::from_translation(geom.center(
                        init_idx,
                        [0.0, 0.0],
                        capsule_origin,
                        [CAPSULE_SCALE; 2],
                        0.0,
                    ))
                    .with_scale(Vec3::new(CAPSULE_SCALE, CAPSULE_SCALE, 1.0)),
                    VSliceCapsuleBg {
                        slot,
                        geom: geom.clone(),
                        origin: capsule_origin,
                    },
                ))
                .id();
            commands.entity(root).add_child(cap_sprite);
        }

        let song = song_opt.and_then(|idx| menu.songs.get(idx));
        let chart = song.and_then(|song| {
            model
                .chart_for(&song.charts, diff)
                .or_else(|| song.charts.first())
        });
        // The song of a new rank shows it even before the save has it.
        let rank = song.and_then(|song| {
            let key = chart.map_or_else(
                || score_key(diff, &song.variation),
                |c| score_key(&c.difficulty, &c.variation),
            );
            ranked_song
                .filter(|(id, _)| *id == song.id)
                .map(|(_, rank)| *rank)
                .or_else(|| {
                    assets
                        .save
                        .as_deref()
                        .and_then(|s| s.song_score(&song.id, &key))
                        .map(|rec| rec.rank())
                })
        });

        let text_ent = commands
            .spawn((
                vcr_text(
                    &font_5by7,
                    title_str,
                    CAPSULE_TITLE_SIZE,
                    Color::WHITE,
                    Anchor::TOP_LEFT,
                    Justify::Left,
                    Vec3::new(
                        CAPSULE_TITLE_POS[0],
                        -CAPSULE_TITLE_POS[1],
                        Z_CAPSULE_TEXT - Z_CAPSULE,
                    ),
                ),
                VSliceCapsuleTitle {
                    slot,
                    song_id: song.map(|s| s.id.clone()),
                    has_rank: rank.is_some(),
                },
            ))
            .id();
        commands.entity(root).add_child(text_ent);
        let clip_ent = commands
            .spawn((
                Sprite {
                    image: title_texture.clone(),
                    rect: Some(Rect::default()),
                    ..default()
                },
                Anchor::TOP_LEFT,
                Transform::from_xyz(
                    CAPSULE_TITLE_POS[0],
                    -CAPSULE_TITLE_POS[1],
                    Z_CAPSULE_TEXT - Z_CAPSULE,
                ),
                Visibility::Hidden,
                VSliceCapsuleTitleClip { slot },
            ))
            .id();
        commands.entity(root).add_child(clip_ent);
        let halo_ent = commands
            .spawn((
                Sprite {
                    image: title_texture.clone(),
                    rect: Some(Rect::default()),
                    ..default()
                },
                Anchor::TOP_LEFT,
                Transform::from_xyz(0.0, 0.0, Z_CAPSULE_TEXT - Z_CAPSULE - 0.05),
                Visibility::Hidden,
                MenuSpriteFx::blend(FunkinBlendMode::Add).with(SpriteFilter::GaussianBlur {
                    amount: TITLE_HALO_BLUR,
                }),
                VSliceCapsuleTitleHalo {
                    slot,
                    color: glow_color,
                },
            ))
            .id();
        commands.entity(root).add_child(halo_ent);

        if let Some(song) = song {
            view.slot_songs.insert(slot, song.id.clone());

            // `weekText` (291, 88): the week the song belongs to, scale 0.9.
            if !song.week_label.text.is_empty() {
                let offsets = song.week_label.offsets;
                let week_ent = commands
                    .spawn((
                        vcr_text(
                            &font_week,
                            song.week_label.text.clone(),
                            20.0,
                            Color::srgb_u8(0x21, 0x24, 0x2E),
                            Anchor::CENTER,
                            Justify::Left,
                            Vec3::new(0.0, 0.0, 1.2),
                        ),
                        VSliceCapsuleWeek {
                            pos: [293.0 - offsets[0], 90.0 - offsets[1]],
                        },
                    ))
                    .id();
                commands.entity(root).add_child(week_ent);
            }

            // `PixelatedIcon(160, 35)`: scale 2 around origin x 100.
            let opp = chart.map_or("dad", |c| c.opponent.as_str());
            let icon_rel = pixel_icon_path(opp, |p| assets.mods.resolve_file(p).is_some());
            let icon_sheet = icon_rel.as_deref().and_then(|rel| {
                if !view.capsule_sheets.contains_key(rel)
                    && assets.mods.resolve_file(&format!("{rel}.xml")).is_none()
                {
                    // V-Slice draws an icon without animation data as a still image.
                    let still = SparrowSheet::load_static(
                        &assets.mods,
                        &assets.asset_server,
                        &mut assets.layouts,
                        rel,
                    );
                    if let Some(mut sheet) = still {
                        if let Some(path) = assets.mods.resolve_file(&format!("{rel}.png")) {
                            sheet.texture = load_texture(
                                &assets.asset_server,
                                assets.mods.to_asset_server_path(&path),
                                TextureLoad::atlas(true),
                            );
                        }
                        view.capsule_sheets
                            .insert(rel.to_string(), Some(Arc::new(sheet)));
                    }
                }
                capsule_sheet_of(
                    &mut view.capsule_sheets,
                    assets,
                    rel,
                    Some(TextureLoad::atlas(true)),
                )
            });
            if let (Some(sheet), Some(rel)) = (icon_sheet.as_deref(), icon_rel.as_deref()) {
                let origin = [pixel_icon_origin_x(rel), sheet.canvas[1] * 0.5];
                let geom = FrameGeom::of(sheet);
                let icon = VSliceCapsuleIcon {
                    slot,
                    idle: frames_of(sheet, "idle"),
                    confirm: frames_of(sheet, "confirm"),
                    hold: frames_of(sheet, "confirm-hold"),
                    origin,
                    geom,
                };
                let idx = icon.frame(0.0, None).unwrap_or(0);
                let mut sprite = sheet.sprite();
                if let Some(atlas) = sprite.texture_atlas.as_mut() {
                    atlas.index = idx;
                }
                let icon_ent = commands
                    .spawn((
                        sprite,
                        Anchor::CENTER,
                        Transform::from_translation(icon.geom.center(
                            idx,
                            ICON_POS,
                            origin,
                            [2.0, 2.0],
                            1.2,
                        ))
                        .with_scale(Vec3::new(2.0, 2.0, 1.0)),
                        icon,
                    ))
                    .id();
                commands.entity(root).add_child(icon_ent);
            }

            // BPM label + small BPM digits.
            if let Some(tex) = &bpm_tex {
                let bpm_ent = commands
                    .spawn((
                        Sprite::from_image(tex.clone()),
                        Anchor::CENTER,
                        Transform::from_translation(label_center([144.0, 87.0], bpm_size))
                            .with_scale(Vec3::new(0.9, 0.9, 1.0)),
                    ))
                    .id();
                commands.entity(root).add_child(bpm_ent);
            }
            if let (Some(sheet), Some(geom)) = (&small_num_sheet, &small_geom) {
                let bpm_val = chart.map_or(100, |c| c.bpm.round().clamp(0.0, 999.0) as u32);
                for (digit, digit_x) in capsule_bpm_digits(bpm_val) {
                    let Some(&idx) =
                        char::from_digit(digit, 10).and_then(|c| small_digit_map.get(&c))
                    else {
                        continue;
                    };
                    let digit_ent = commands
                        .spawn((
                            Sprite::from_atlas_image(
                                sheet.texture.clone(),
                                TextureAtlas {
                                    layout: sheet.layout.clone(),
                                    index: idx,
                                },
                            ),
                            Anchor::CENTER,
                            Transform::from_translation(geom.center(
                                idx,
                                [digit_x, 88.5],
                                [0.0, 0.0],
                                [0.9, 0.9],
                                1.0,
                            ))
                            .with_scale(Vec3::new(0.9, 0.9, 1.0)),
                        ))
                        .id();
                    commands.entity(root).add_child(digit_ent);
                }
            }

            // Difficulty label + big rating digits.
            if let Some(tex) = &diff_lbl_tex {
                let lbl_ent = commands
                    .spawn((
                        Sprite::from_image(tex.clone()),
                        Anchor::CENTER,
                        Transform::from_translation(label_center([414.0, 87.0], diff_lbl_size))
                            .with_scale(Vec3::new(0.9, 0.9, 1.0)),
                    ))
                    .id();
                commands.entity(root).add_child(lbl_ent);
            }
            if let (Some(sheet), Some(geom)) = (&big_num_sheet, &big_geom) {
                let rating = model.song_rating(song, diff).unwrap_or(0).clamp(0, 99) as u32;
                let mut digits_center = Vec3::ZERO;
                for place in 0..2 {
                    let digit = capsule_rating_digit(rating, place);
                    let idx = char::from_digit(digit, 10)
                        .and_then(|c| view.big_digit_frames.get(&c).copied())
                        .unwrap_or(0);
                    let r_ent = commands
                        .spawn((
                            Sprite::from_atlas_image(
                                sheet.texture.clone(),
                                TextureAtlas {
                                    layout: sheet.layout.clone(),
                                    index: idx,
                                },
                            ),
                            Anchor::CENTER,
                            Transform::from_translation(rating_digit_center(
                                geom, idx, place, digit,
                            ))
                            .with_scale(Vec3::new(0.9, 0.9, 1.0)),
                            VSliceCapsuleRatingDigit {
                                slot,
                                place,
                                geom: geom.clone(),
                            },
                        ))
                        .id();
                    commands.entity(root).add_child(r_ent);
                    digits_center += rating_digit_center(geom, idx, place, digit) * 0.5;
                }
                // `animate_vslice_capsules` shows it in place of the digits.
                let text_ent = commands
                    .spawn((
                        vcr_text(
                            &font_5by7,
                            "",
                            CAPSULE_RATING_TEXT_SIZE,
                            Color::WHITE,
                            Anchor::CENTER,
                            Justify::Center,
                            digits_center + Vec3::Z * 0.01,
                        ),
                        VSliceCapsuleRatingText { slot },
                    ))
                    // `vcr_text` brings its own `Visibility`; hidden until a script sets a text.
                    .insert(Visibility::Hidden)
                    .id();
                commands.entity(root).add_child(text_ent);
            }

            // `favIconBlurred` and `favIcon`, `setGraphicSize(50, 50)`, ADD: at x 405, or 370
            // to leave room for the rank badge. `animate_vslice_capsules` places their frame.
            if let (Some(sheet), Some(geom)) = (&fav_sheet, &fav_geom) {
                for blurred in [true, false] {
                    let fav_ent = commands
                        .spawn((
                            sheet.sprite(),
                            Anchor::CENTER,
                            Transform::default(),
                            Visibility::Hidden,
                            MenuSpriteFx::blend(FunkinBlendMode::Add),
                            VSliceCapsuleFav {
                                slot,
                                song_id: song.id.clone(),
                                blurred,
                                pos: [if rank.is_some() { 370.0 } else { 405.0 }, 40.0],
                                canvas: sheet.canvas,
                                geom: geom.clone(),
                                frames: fav_frames.clone(),
                            },
                        ))
                        .id();
                    commands.entity(root).add_child(fav_ent);
                }
            }
            // `FreeplayRank(420, 41)`, scale 0.9, ADD, resting on its last frame.
            if let (Some(sheet), Some(geom)) = (&rank_sheet, &rank_geom)
                && let Some(rank) = rank
                && let Some(idx) = last_frame_of(sheet, rank_badge_prefix(rank))
            {
                let dy = if matches!(rank, ClearRank::Good | ClearRank::Great) {
                    8.0
                } else {
                    0.0
                };
                // `ranking` and `blurredRanking`: the same badge twice (ADD), the second
                // blurred into a glow.
                for (fx, z) in [
                    (
                        MenuSpriteFx::blend(FunkinBlendMode::Add)
                            .with(SpriteFilter::GaussianBlur { amount: 1.0 }),
                        1.2,
                    ),
                    (MenuSpriteFx::blend(FunkinBlendMode::Add), 1.25),
                ] {
                    let badge = commands
                        .spawn((
                            Sprite::from_atlas_image(
                                sheet.texture.clone(),
                                TextureAtlas {
                                    layout: sheet.layout.clone(),
                                    index: idx,
                                },
                            ),
                            Anchor::CENTER,
                            Transform::from_translation(geom.center(
                                idx,
                                [420.0, 41.0 + dy],
                                [0.0, 0.0],
                                [0.9, 0.9],
                                z,
                            ))
                            .with_scale(Vec3::new(0.9, 0.9, 1.0)),
                            fx,
                            VSliceCapsuleRank { slot, z },
                        ))
                        .id();
                    commands.entity(root).add_child(badge);
                }
            }
        }
    }
}

type CapsuleRoots<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut VSliceCapsule,
        &'static mut Transform,
        &'static mut Visibility,
    ),
>;

/// Moves the capsules like V-Slice `SongMenuItem.update` (each eases to its own target with
/// `smoothLerpPrecision`, x over 0.256 s and y over 0.192 s), plays their 24 fps backing
/// animation with every frame's trim offset, and applies `updateSelected`'s look to unselected
/// ones: shifted 5 px right, dimmed rank. (V-Slice also sets a grayscale shader's amount, but
/// never gives that shader to the capsule.)
#[allow(clippy::type_complexity)] // Disjoint Bevy queries over the capsule parts.
pub(crate) fn animate_vslice_capsules(
    time: Res<Time>,
    view: Res<VSliceFreeplayView>,
    model: Res<FreeplayModel>,
    menu: Res<MainMenuState>,
    mut roots: CapsuleRoots,
    mut bgs: Query<(&VSliceCapsuleBg, &mut Sprite, &mut Transform), Without<VSliceCapsule>>,
    mut digits: Query<
        (
            &VSliceCapsuleRatingDigit,
            &mut Sprite,
            &mut Transform,
            &mut Visibility,
        ),
        (Without<VSliceCapsule>, Without<VSliceCapsuleBg>),
    >,
    mut ranks: Query<
        (&VSliceCapsuleRank, &mut Sprite),
        (Without<VSliceCapsuleBg>, Without<VSliceCapsuleRatingDigit>),
    >,
    mut rating_texts: Query<
        (&VSliceCapsuleRatingText, &mut Text2d, &mut Visibility),
        (Without<VSliceCapsule>, Without<VSliceCapsuleRatingDigit>),
    >,
    look: Option<Res<MenuScriptLook>>,
) {
    if !view.open {
        return;
    }
    // `initJumpIn` / `doJumpOut`: squash per 24 fps frame.
    let transition = &view.transition;
    let squash = match (transition.exit_s, view.capsule_jump_start_s) {
        (Some(exit_s), _) => capsule_jump_scale(exit_s),
        (None, Some(start_s)) => capsule_jump_scale(transition.open_s - start_s),
        (None, None) => [1.0, 1.0],
    };
    let dt = time.delta_secs().min(0.1);
    let selected_slot = view.selected_slot;

    for (mut cap, mut tf, mut vis) in &mut roots {
        let (tx, ty) = capsule_target_pos(cap.slot, selected_slot);
        if let Some(e) = transition.exit_s {
            cap.pos.x = capsule_jump_out_x(e);
        } else {
            cap.pos.x = smooth_lerp_precision(cap.pos.x, tx, dt, 0.256);
            cap.pos.y = smooth_lerp_precision(cap.pos.y, ty, dt, 0.192);
        }
        let hop_y = view
            .fav_toggle
            .as_ref()
            .filter(|f| view.slot_songs.get(&cap.slot) == Some(&f.song_id))
            .map_or(0.0, |f| f.hop_y(transition.open_s));
        let away_y = transition.char_select_offset(-250.0);
        tf.translation = flx(cap.pos.x, cap.pos.y + hop_y + away_y, Z_CAPSULE);
        let offscreen = cap.pos.y < -CAPSULE_FRAME_H * 2.0 || cap.pos.y > SCREEN_HEIGHT + 20.0;
        let want = if offscreen {
            Visibility::Hidden
        } else {
            Visibility::Visible
        };
        if *vis != want {
            *vis = want;
        }
    }

    let anim_step = (view.screen_time_s * 24.0) as usize;
    for (bg, mut spr, mut tf) in &mut bgs {
        let selected = bg.slot == selected_slot;
        let frames = if selected && !view.capsule_sel_frames.is_empty() {
            &view.capsule_sel_frames
        } else {
            &view.capsule_unsel_frames
        };
        let Some(&index) = frames.get(anim_step % frames.len().max(1)) else {
            continue;
        };
        if let Some(atlas) = spr.texture_atlas.as_mut()
            && atlas.index != index
        {
            atlas.index = index;
        }
        let offset_x = if selected { 0.0 } else { 5.0 };
        let scale = [CAPSULE_SCALE * squash[0], CAPSULE_SCALE * squash[1]];
        tf.translation = bg
            .geom
            .center(index, [offset_x, 0.0], bg.origin, scale, 0.0);
        tf.scale = Vec3::new(scale[0], scale[1], 1.0);
    }

    let diff = menu.freeplay_diff();
    let slot_song = |slot: usize| {
        let song_id = view.slot_songs.get(&slot)?;
        menu.songs.iter().find(|s| s.id == *song_id)
    };
    let rating_text = |slot: usize| {
        slot_song(slot).and_then(|song| rating_override(look.as_deref(), &model, song, diff))
    };
    for (rt, mut text, mut vis) in &mut rating_texts {
        let want = rating_text(rt.slot);
        let want_vis = if want.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        if *vis != want_vis {
            *vis = want_vis;
        }
        if let Some(want) = want
            && **text != want
        {
            **text = want.to_string();
        }
    }
    for (rd, mut spr, mut tf, mut vis) in &mut digits {
        let want_vis = if rating_text(rd.slot).is_some() {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
        if *vis != want_vis {
            *vis = want_vis;
        }
        let Some(song) = slot_song(rd.slot) else {
            continue;
        };
        let rating = model.song_rating(song, diff).unwrap_or(0).clamp(0, 99) as u32;
        let digit = capsule_rating_digit(rating, rd.place);
        let Some(index) =
            char::from_digit(digit, 10).and_then(|c| view.big_digit_frames.get(&c).copied())
        else {
            continue;
        };
        if let Some(atlas) = spr.texture_atlas.as_mut()
            && atlas.index != index
        {
            atlas.index = index;
            tf.translation = rating_digit_center(&rd.geom, index, rd.place, digit);
        }
    }

    for (rank, mut spr) in &mut ranks {
        let want = if rank.slot == selected_slot {
            Color::WHITE
        } else {
            Color::srgba_u8(0xAA, 0xAA, 0xAA, 178)
        };
        if spr.color != want {
            spr.color = want;
        }
    }
}

/// Plays the capsules' pixel icons (`PixelatedIcon`) and favourite hearts.
#[allow(clippy::type_complexity)] // Disjoint Bevy queries over the capsule parts.
pub(crate) fn animate_vslice_capsule_icons(
    view: Res<VSliceFreeplayView>,
    save: Option<Res<GameSave>>,
    mut icons: Query<(&VSliceCapsuleIcon, &mut Sprite, &mut Transform)>,
    mut favs: Query<
        (
            &VSliceCapsuleFav,
            &mut Sprite,
            &mut Transform,
            &mut Visibility,
        ),
        Without<VSliceCapsuleIcon>,
    >,
) {
    if !view.open {
        return;
    }
    for (icon, mut sprite, mut tf) in &mut icons {
        let confirm_s = view.confirm_s.filter(|_| icon.slot == view.selected_slot);
        let Some(index) = icon.frame(view.screen_time_s, confirm_s) else {
            continue;
        };
        if let Some(atlas) = sprite.texture_atlas.as_mut()
            && atlas.index != index
        {
            atlas.index = index;
            tf.translation = icon
                .geom
                .center(index, ICON_POS, icon.origin, [2.0, 2.0], 1.2);
        }
    }
    for (fav, mut sprite, mut tf, mut vis) in &mut favs {
        let selected = fav.slot == view.selected_slot;
        let is_fav = save.as_deref().is_some_and(|s| s.is_favorite(&fav.song_id));
        let (frame, shown) = view
            .fav_toggle
            .as_ref()
            .filter(|t| t.song_id == fav.song_id && t.now_favorite == is_fav)
            .map_or((usize::MAX, is_fav), |t| {
                t.heart(view.transition.open_s, fav.frames.len())
            });
        let index = fav.frames.get(frame).or(fav.frames.last()).copied();
        let (Some(index), true) = (index, shown && (selected || !fav.blurred)) else {
            if *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
            continue;
        };
        if *vis != Visibility::Inherited {
            *vis = Visibility::Inherited;
        }
        if let Some(atlas) = sprite.texture_atlas.as_mut()
            && atlas.index != index
        {
            atlas.index = index;
        }
        let want = Color::WHITE.with_alpha(if selected { 1.0 } else { 0.6 });
        if sprite.color != want {
            sprite.color = want;
        }
        // `setGraphicSize(50, 50)` stretches the canvas around its centre.
        let origin = [fav.canvas[0] * 0.5, fav.canvas[1] * 0.5];
        let scale = [50.0 / fav.canvas[0].max(1.0), 50.0 / fav.canvas[1].max(1.0)];
        let z = if fav.blurred { 1.2 } else { 1.25 };
        tf.translation = fav.geom.center(index, fav.pos, origin, scale, z);
        tf.scale = Vec3::new(scale[0], scale[1], 1.0);
    }
}
