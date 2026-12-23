//! Difficulty selector: its sprite and slide, the arrows and the dots.

use super::*;

/// Top-left of difficulty dot `i` of `count` (`refreshDots(5, ...)`: 30 px apart, centred
/// around (260, 170) with a 14.7 px group shift per dot, eight per row).
pub(crate) fn difficulty_dot_pos(i: usize, count: usize) -> [f32; 2] {
    const MAX_PER_ROW: usize = 8;
    let group_x = 260.0 - 14.7 * (count.clamp(1, MAX_PER_ROW) - 1) as f32;
    let shift = 30.0 * 5.0 / 2.0;
    [
        group_x + 30.0 * (i % MAX_PER_ROW) as f32 - shift,
        170.0 + 30.0 * (i / MAX_PER_ROW) as f32,
    ]
}

/// `DifficultyDot` colour: white when selected, dark grey otherwise (purple tones for
/// `erect`/`nightmare`); near black at 0.33 alpha when the song lacks that difficulty.
pub(crate) fn difficulty_dot_color(difficulty: &str, selected: bool, available: bool) -> Color {
    if !available {
        return Color::srgba_u8(0x12, 0x12, 0x12, 84);
    }
    let night = matches!(difficulty, "erect" | "nightmare");
    match (night, selected) {
        (false, true) => Color::srgb_u8(0xFA, 0xFA, 0xFA),
        (false, false) => Color::srgb_u8(0x48, 0x48, 0x48),
        (true, true) => Color::srgb_u8(0xC2, 0x8A, 0xFF),
        (true, false) => Color::srgb_u8(0x34, 0x29, 0x6A),
    }
}

/// Index of `wanted` in the selector's `list`, else `normal`'s, else the first.
pub(crate) fn select_difficulty(list: &[String], wanted: &str) -> usize {
    list.iter()
        .position(|d| d == wanted)
        .or_else(|| list.iter().position(|d| d == "normal"))
        .unwrap_or(0)
}

/// `DifficultySelector`: an arrow next to the difficulty image.
#[derive(Component)]
pub(crate) struct VSliceDiffArrow {
    pub(super) right: bool,
    pub(super) frames: Vec<usize>,
    pub(super) geom: FrameGeom,
    pub(super) canvas: [f32; 2],
}

/// How long a used arrow stays small and white (`moveShitDown`).
const ARROW_PRESS_S: f32 = 2.0 / 24.0;

/// Whether the arrow on the `right` (or left) shows as pressed, given the last difficulty change
/// (when, and whether it went right).
pub(crate) fn arrow_pressed(slide: Option<(f32, bool)>, right: bool, now_s: f32) -> bool {
    slide.is_some_and(|(at_s, went_right)| went_right == right && now_s - at_s < ARROW_PRESS_S)
}

/// `DifficultySprite`: an image, or a Sparrow sheet looping its `idle` frames (`nightmare`).
#[derive(Component, Default)]
pub(crate) struct VSliceDiffSprite {
    pub(super) idle_frames: Vec<usize>,
}

/// The previous difficulty's image, sliding out after a change.
#[derive(Component)]
pub(crate) struct VSliceDiffSpriteOut;

/// `grpDifficulties` resting place.
pub(super) const DIFF_SPRITE_POS: [f32; 2] = [90.0, 80.0];
const DIFF_SLIDE_S: f32 = 0.2;

/// Flixel x of the new and the previous difficulty image `elapsed_s` after moving `right` or
/// left in the selector (`changeDiff`: 0.2 s, `circInOut`).
pub(crate) fn difficulty_slide_x(elapsed_s: f32, right: bool) -> (f32, f32) {
    let t = f64::from((elapsed_s / DIFF_SLIDE_S).clamp(0.0, 1.0));
    let p = crate::utils::easing::EaseKind::CircInOut.eval(t) as f32;
    let (from, to) = if right {
        (500.0, -320.0)
    } else {
        (-320.0, 500.0)
    };
    let rest = DIFF_SPRITE_POS[0];
    (from + (rest - from) * p, rest + (to - rest) * p)
}

/// Slides the difficulty images; the new one is half transparent for its first 24 fps frame.
/// Plays the selector's arrows, the one just used small and white.
#[allow(clippy::type_complexity)] // Disjoint Bevy queries over the two images.
pub(crate) fn animate_vslice_difficulty(
    mut commands: Commands,
    view: Res<VSliceFreeplayView>,
    mut current: Query<(&mut Transform, &mut Sprite), With<VSliceDiffSprite>>,
    mut previous: Query<
        (Entity, &mut Transform),
        (With<VSliceDiffSpriteOut>, Without<VSliceDiffSprite>),
    >,
    mut arrows: Query<
        (
            &VSliceDiffArrow,
            &mut Sprite,
            &mut Transform,
            &mut MenuSpriteFx,
        ),
        (Without<VSliceDiffSprite>, Without<VSliceDiffSpriteOut>),
    >,
) {
    let step = (view.screen_time_s * 24.0) as usize;
    for (arrow, mut sprite, mut tf, mut fx) in &mut arrows {
        let pressed = arrow_pressed(view.diff_slide, arrow.right, view.transition.open_s);
        let Some(&index) = arrow.frames.get(step % arrow.frames.len().max(1)) else {
            continue;
        };
        if let Some(atlas) = sprite.texture_atlas.as_mut() {
            atlas.index = index;
        }
        // At (20, 70) and (325, 70) (`grpDifficulties.y - 10`).
        let x = if arrow.right { 325.0 } else { 20.0 };
        let (scale, y) = if pressed { (0.5, 75.0) } else { (1.0, 70.0) };
        let origin = arrow.canvas.map(|v| v * 0.5);
        let center = arrow
            .geom
            .center(index, [x, y], origin, [scale, scale], Z_HUD);
        tf.translation = flx(center.x, -center.y, Z_HUD);
        tf.scale = Vec3::new(scale, scale, 1.0);
        if fx.filters.is_empty() == pressed {
            *fx = if pressed {
                MenuSpriteFx::default().with(SpriteFilter::PureColor { color: [1.0; 4] })
            } else {
                MenuSpriteFx::default()
            };
        }
    }
    let Some((at_s, right)) = view.diff_slide.filter(|_| view.open) else {
        return;
    };
    let elapsed = view.transition.open_s - at_s;
    let (new_x, old_x) = difficulty_slide_x(elapsed, right);
    for (mut tf, mut sprite) in &mut current {
        tf.translation = flx(new_x, DIFF_SPRITE_POS[1], Z_DIFF);
        let alpha = if elapsed < 1.0 / 24.0 { 0.5 } else { 1.0 };
        if sprite.color.alpha() != alpha {
            sprite.color.set_alpha(alpha);
        }
    }
    for (entity, mut tf) in &mut previous {
        if elapsed >= DIFF_SLIDE_S {
            commands.entity(entity).despawn();
        } else {
            tf.translation = flx(old_x, DIFF_SPRITE_POS[1], Z_DIFF - 0.01);
        }
    }
}

/// `DifficultySprite`'s graphic for `diff`: `ui/freeplay/difficulty/<id>` with the last `-part`
/// dropped until an image exists; a Sparrow sheet when an XML sits next to it.
pub(super) fn difficulty_sprite(
    mods: &ModRegistry,
    asset_server: &AssetServer,
    layouts: &mut Assets<TextureAtlasLayout>,
    diff: &str,
) -> (Sprite, VSliceDiffSprite) {
    let mut id = diff.to_string();
    let rel = loop {
        let rel = format!("ui/freeplay/difficulty/{id}");
        if mods.resolve_file(&format!("{rel}.png")).is_some() {
            break rel;
        }
        match id.rsplit_once('-') {
            Some((head, _)) => id = head.to_string(),
            None => break format!("ui/freeplay/difficulty/{diff}"),
        }
    };
    if let Some(sheet) = SparrowSheet::load(mods, asset_server, layouts, &rel) {
        let mut idle: Vec<(&str, usize)> = sheet
            .atlas
            .frames
            .iter()
            .enumerate()
            .filter(|(_, f)| f.name.starts_with("idle0"))
            .map(|(i, f)| (f.name.as_str(), i))
            .collect();
        idle.sort_by(|a, b| a.0.cmp(b.0));
        let idle_frames: Vec<usize> = idle.into_iter().map(|(_, i)| i).collect();
        let index = idle_frames.first().copied().unwrap_or(0);
        let sprite = Sprite::from_atlas_image(
            sheet.texture,
            TextureAtlas {
                layout: sheet.layout,
                index,
            },
        );
        return (sprite, VSliceDiffSprite { idle_frames });
    }
    let tex = load_menu_image(mods, asset_server, &format!("{rel}.png"));
    (Sprite::from_image(tex), VSliceDiffSprite::default())
}

/// Every image the difficulty selector and the album roll can show. Loading one on demand would
/// queue it behind the DJ's atlases, and it would appear after its animation had already played.
pub(super) fn selector_images(
    menu: &MainMenuState,
    assets: &mut VSliceAssets,
) -> Vec<Handle<Image>> {
    let mut images: Vec<Handle<Image>> = menu
        .freeplay_diffs
        .iter()
        .map(|diff| {
            difficulty_sprite(
                &assets.mods,
                &assets.asset_server,
                &mut assets.layouts,
                diff,
            )
            .0
            .image
        })
        .collect();
    let albums: std::collections::BTreeSet<&str> = menu
        .songs
        .iter()
        .flat_map(|song| &song.charts)
        .filter_map(|chart| chart.album.as_deref())
        .collect();
    for album in albums
        .into_iter()
        .filter_map(|id| load_album(&assets.mods, id))
    {
        for rel in [&album.album_art_asset, &album.album_title_asset] {
            let path = format!("{}.png", rel.trim_end_matches(".png"));
            if assets.mods.resolve_file(&path).is_some() {
                images.push(load_menu_image(&assets.mods, &assets.asset_server, &path));
            }
        }
    }
    images
}

#[derive(Component)]
pub(super) struct VSliceDiffDot(pub(super) usize);
