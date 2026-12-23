//! Capsule titles: the offscreen title sheet with its blurred glow, and the slide of titles
//! too long for their capsule.

use super::*;

/// Render layer of the offscreen sheet the capsule titles are drawn to (see [`TitleSheet`]).
const TITLE_RT_LAYER: usize = 26;
/// Margin around a title inside its cell of the sheet, for the blur of its glow.
const TITLE_CELL_PAD: f32 = 12.0;
const TITLE_CELL_H: u32 = 64;
/// Upper bound of a `5by7` character's advance at the title size.
const TITLE_CHAR_W: u32 = 22;
const TITLE_CELL_MAX_W: u32 = 2048;
/// Cells per column and columns of the sheet, which keep it within every GPU's 8192 px limit.
const TITLE_SHEET_ROWS: usize = 64;
const TITLE_SHEET_COLUMNS: usize = 4;

/// Layout of the offscreen texture every capsule title is drawn to, one cell per slot. Text
/// cannot be clipped to a pixel, but a sprite showing part of this texture can: it draws the
/// titles too long for their capsule, and the glow of the selected one.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct TitleSheet {
    pub(crate) cell_w: u32,
    pub(crate) rows: usize,
    pub(crate) columns: usize,
}

impl TitleSheet {
    pub(crate) fn new<'a>(titles: impl Iterator<Item = &'a str>) -> Self {
        let (mut count, mut longest) = (0, 0);
        for title in titles {
            count += 1;
            longest = longest.max(title.chars().count());
        }
        let width = u32::try_from(longest)
            .unwrap_or(u32::MAX)
            .saturating_mul(TITLE_CHAR_W)
            .saturating_add(2 * TITLE_CELL_PAD as u32);
        Self {
            // Even, so that texels line up with the camera's pixels.
            cell_w: width.clamp(64, TITLE_CELL_MAX_W).next_multiple_of(2),
            rows: count.clamp(1, TITLE_SHEET_ROWS),
            columns: count
                .div_ceil(TITLE_SHEET_ROWS)
                .clamp(1, TITLE_SHEET_COLUMNS),
        }
    }

    pub(crate) fn size(&self) -> UVec2 {
        UVec2::new(
            self.cell_w * self.columns as u32,
            TITLE_CELL_H * self.rows as u32,
        )
    }

    /// Top-left of the title of `slot` in the texture; `None` past the sheet's capacity.
    pub(crate) fn title_pos(&self, slot: usize) -> Option<Vec2> {
        let column = slot / TITLE_SHEET_ROWS;
        (column < self.columns).then(|| {
            Vec2::new(
                (column as u32 * self.cell_w) as f32 + TITLE_CELL_PAD,
                (slot % TITLE_SHEET_ROWS) as f32 * TITLE_CELL_H as f32 + TITLE_CELL_PAD,
            )
        })
    }
}

/// Part of a title that shows, in pixels from its left edge.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TitleWindow {
    pub(crate) from: f32,
    pub(crate) to: f32,
    pub(crate) clipped: bool,
}

/// The window of a title `text_w` wide in a capsule that gives it `clip_px`, `selected_s` after
/// it was selected (`None`: it is not).
pub(crate) fn title_window(text_w: f32, clip_px: f32, selected_s: Option<f32>) -> TitleWindow {
    // FlxText's box has a 2 px gutter on each side.
    let overflow = text_w + 4.0 - clip_px;
    if overflow <= 0.0 {
        return TitleWindow {
            from: 0.0,
            to: text_w,
            clipped: false,
        };
    }
    let from = selected_s.map_or(0.0, |s| capsule_title_slide(s, overflow));
    TitleWindow {
        from,
        to: (from + clip_px - 2.0).min(text_w),
        clipped: true,
    }
}

/// The offscreen title sheet, its texts and the glow: rebuilt with the capsules.
#[derive(Component)]
pub(crate) struct VSliceTitleSheetPart;

/// Spawns the camera and texts that draw every capsule title offscreen, and the glow of the
/// selected one; returns the texture.
pub(super) fn spawn_title_sheet(
    commands: &mut Commands,
    view: &mut VSliceFreeplayView,
    assets: &mut VSliceAssets,
    titles: &[String],
    font: &Handle<Font>,
    glow_color: Color,
) -> Handle<Image> {
    let sheet = TitleSheet::new(titles.iter().map(String::as_str));
    let size = sheet.size();
    let texture = assets.images.add(Image::new_target_texture(
        size.x,
        size.y,
        TextureFormat::Rgba8UnormSrgb,
        None,
    ));
    let layer = RenderLayers::layer(TITLE_RT_LAYER);
    commands.spawn((
        Camera2d,
        Camera {
            order: -5,
            // Transparent white: blending white text over it keeps straight alpha.
            clear_color: ClearColorConfig::Custom(Color::WHITE.with_alpha(0.0)),
            ..default()
        },
        RenderTarget::from(texture.clone()),
        Msaa::Off,
        Tonemapping::None,
        layer.clone(),
        VSliceEntity,
        VSliceTitleSheetPart,
    ));
    for (slot, title) in titles.iter().enumerate() {
        let Some(pos) = sheet.title_pos(slot) else {
            break;
        };
        commands.spawn((
            vcr_text(
                font,
                title.as_str(),
                CAPSULE_TITLE_SIZE,
                Color::WHITE,
                Anchor::TOP_LEFT,
                Justify::Left,
                Vec3::new(
                    pos.x - size.x as f32 * 0.5,
                    size.y as f32 * 0.5 - pos.y,
                    0.0,
                ),
            ),
            layer.clone(),
            VSliceEntity,
            VSliceTitleSheetPart,
        ));
    }
    commands.spawn((
        Sprite {
            image: texture.clone(),
            color: glow_color.with_alpha(0.95),
            rect: Some(Rect::default()),
            ..default()
        },
        Anchor::TOP_LEFT,
        Transform::from_xyz(0.0, 0.0, Z_CAPSULE_TEXT - 0.1),
        MenuSpriteFx::blend(FunkinBlendMode::Add).with(SpriteFilter::GaussianBlur { amount: 0.5 }),
        Visibility::Hidden,
        VSliceEntity,
        VSliceTitleSheetPart,
        VSliceCapsuleGlowSprite,
    ));
    view.title_sheet = sheet;
    texture
}

/// Draws the capsule titles (`CapsuleText`): clipped to the room they have, the selected one
/// sliding when it does not fit, with its glow once the entrance is over; and places the week
/// labels.
#[allow(clippy::type_complexity)] // Disjoint Bevy queries over the title parts.
pub(crate) fn animate_vslice_titles(
    view: Res<VSliceFreeplayView>,
    save: Option<Res<GameSave>>,
    roots: Query<&Transform, With<VSliceCapsule>>,
    mut titles: Query<
        (
            &VSliceCapsuleTitle,
            &TextLayoutInfo,
            &mut TextColor,
            &mut Transform,
            &mut Visibility,
            &ChildOf,
        ),
        Without<VSliceCapsule>,
    >,
    mut clips: Query<
        (
            &VSliceCapsuleTitleClip,
            &mut Sprite,
            &mut Transform,
            &mut Visibility,
        ),
        (Without<VSliceCapsule>, Without<VSliceCapsuleTitle>),
    >,
    mut glow: Query<
        (&mut Sprite, &mut Transform, &mut Visibility),
        (
            With<VSliceCapsuleGlowSprite>,
            Without<VSliceCapsule>,
            Without<VSliceCapsuleTitle>,
            Without<VSliceCapsuleTitleClip>,
        ),
    >,
    mut halos: Query<
        (
            &VSliceCapsuleTitleHalo,
            &mut Sprite,
            &mut Transform,
            &mut Visibility,
        ),
        (
            Without<VSliceCapsule>,
            Without<VSliceCapsuleTitle>,
            Without<VSliceCapsuleTitleClip>,
            Without<VSliceCapsuleGlowSprite>,
        ),
    >,
    mut weeks: Query<
        (&VSliceCapsuleWeek, &TextLayoutInfo, &mut Transform),
        (
            Without<VSliceCapsule>,
            Without<VSliceCapsuleTitle>,
            Without<VSliceCapsuleTitleClip>,
            Without<VSliceCapsuleTitleHalo>,
            Without<VSliceCapsuleGlowSprite>,
        ),
    >,
) {
    if !view.open {
        return;
    }
    let now_s = view.transition.open_s;
    // `textAppear`: the titles stretch in with the capsules' jump.
    let appear = view
        .capsule_jump_start_s
        .map_or([1.0, 1.0], |start| capsule_text_appear_scale(now_s - start));
    // The glow waits until the DJ intro and the capsules' jump are over.
    let entered = view.transition.intro_done_s.is_some()
        && view.transition.exit_s.is_none()
        && view
            .capsule_jump_start_s
            .is_none_or(|start| now_s - start >= CAPSULE_JUMP_S);
    let slide_from_s = view
        .selected_since_s
        .max(view.transition.intro_done_s.unwrap_or(now_s));
    // `flickerText`: 19 steps at 24 fps between white and light grey.
    let flicker = view
        .confirm_s
        .map(|s| (s * 24.0) as u32)
        .filter(|step| *step < 19)
        .map(|step| step % 2 == 1);

    let mut windows: HashMap<usize, (TitleWindow, Color)> = HashMap::new();
    let mut glow_at = None;
    for (title, layout, mut color, mut tf, mut vis, parent) in &mut titles {
        let selected = title.slot == view.selected_slot;
        let favorite = title
            .song_id
            .as_deref()
            .is_some_and(|id| save.as_deref().is_some_and(|s| s.is_favorite(id)));
        let clip_px = capsule_title_clip_px(title.has_rank, favorite);
        let text_w = layout.size.x / layout.scale_factor.max(1e-3);
        // A confirmed title stops at its start (`resetText`).
        let selected_s =
            (selected && view.confirm_s.is_none()).then(|| (now_s - slide_from_s).max(0.0));
        let mut window = title_window(text_w, clip_px, selected_s);
        window.clipped &= view.title_sheet.title_pos(title.slot).is_some();
        let want = match (selected, flicker) {
            (true, Some(false)) => Color::srgb_u8(0xDD, 0xDD, 0xDD),
            (true, _) => Color::WHITE,
            (false, _) => Color::WHITE.with_alpha(0.6),
        };
        if color.0 != want {
            color.0 = want;
        }
        tf.scale = Vec3::new(appear[0], appear[1], 1.0);
        let show = if window.clipped {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        };
        if *vis != show {
            *vis = show;
        }
        if selected && let Ok(root) = roots.get(parent.parent()) {
            glow_at = Some((window, root.translation));
        }
        windows.insert(title.slot, (window, want));
    }

    // The part of the sheet `window` shows, widened by `pad` where the title begins or ends.
    let sheet_rect = |slot: usize, window: TitleWindow, pad: f32| {
        let pos = view.title_sheet.title_pos(slot)?;
        let left = window.from - (pad - window.from).max(0.0);
        let right = window.to + if window.clipped { 0.0 } else { pad };
        Some(Rect {
            min: pos + Vec2::new(left, -pad),
            max: pos + Vec2::new(right, TITLE_CELL_H as f32 - TITLE_CELL_PAD * 2.0 + pad),
        })
    };
    for (clip, mut sprite, mut tf, mut vis) in &mut clips {
        let shown = windows
            .get(&clip.slot)
            .filter(|(window, _)| window.clipped)
            .and_then(|(window, color)| Some((sheet_rect(clip.slot, *window, 0.0)?, *color)));
        let Some((rect, color)) = shown else {
            if *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
            continue;
        };
        if *vis != Visibility::Inherited {
            *vis = Visibility::Inherited;
        }
        tf.scale = Vec3::new(appear[0], appear[1], 1.0);
        if sprite.rect != Some(rect) || sprite.color != color {
            sprite.rect = Some(rect);
            sprite.color = color;
        }
    }
    for (halo, mut sprite, mut tf, mut vis) in &mut halos {
        let shown = windows.get(&halo.slot).and_then(|(window, color)| {
            let rect = sheet_rect(halo.slot, *window, TITLE_CELL_PAD)?;
            Some((*window, *color, rect))
        });
        let Some((window, text_color, rect)) = shown else {
            if *vis != Visibility::Hidden {
                *vis = Visibility::Hidden;
            }
            continue;
        };
        if *vis != Visibility::Inherited {
            *vis = Visibility::Inherited;
        }
        let left_pad = (TITLE_CELL_PAD - window.from).max(0.0);
        tf.translation.x = CAPSULE_TITLE_POS[0] - left_pad * appear[0];
        tf.translation.y = -CAPSULE_TITLE_POS[1] + TITLE_CELL_PAD * appear[1];
        tf.scale = Vec3::new(appear[0], appear[1], 1.0);
        // The confirm flicker takes the glow's colour with it.
        let flickers = halo.slot == view.selected_slot && flicker.is_some();
        let color = if flickers {
            text_color
        } else {
            halo.color.with_alpha(text_color.alpha().powi(2))
        };
        if sprite.rect != Some(rect) || sprite.color != color {
            sprite.rect = Some(rect);
            sprite.color = color;
        }
    }
    for (mut sprite, mut tf, mut vis) in &mut glow {
        let shown = glow_at.filter(|_| entered).and_then(|(window, root)| {
            let rect = sheet_rect(view.selected_slot, window, TITLE_CELL_PAD)?;
            Some((window, root, rect))
        });
        let Some((window, root, rect)) = shown else {
            *vis = Visibility::Hidden;
            continue;
        };
        *vis = Visibility::Visible;
        let left_pad = (TITLE_CELL_PAD - window.from).max(0.0);
        tf.translation = Vec3::new(
            root.x + CAPSULE_TITLE_POS[0] - left_pad,
            root.y - CAPSULE_TITLE_POS[1] + TITLE_CELL_PAD,
            Z_CAPSULE_TEXT - 0.1,
        );
        if sprite.rect != Some(rect) {
            sprite.rect = Some(rect);
        }
    }

    for (week, layout, mut tf) in &mut weeks {
        let size = layout.size / layout.scale_factor.max(1e-3);
        let want = Vec3::new(
            week.pos[0] + size.x * 0.5,
            -week.pos[1] - size.y * 0.5,
            tf.translation.z,
        );
        if tf.translation != want {
            tf.translation = want;
            tf.scale = Vec3::new(0.9, 0.9, 1.0);
        }
    }
}
