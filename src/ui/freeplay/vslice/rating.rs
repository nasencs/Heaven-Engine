//! The rating: `freeplay-stars` with their fire tiers (stars to 10, blue fire to 20, purple
//! fire to 30, `+` above), and the exact rating between the stars and the album.

use super::*;

const MAX_RATING_STARS: i32 = 15;
/// Above this rating the flames turn purple one by one, from the first.
const PURPLE_START_RATING: i32 = FLAME_START_RATING + FLAME_COUNT as i32;
/// `FreeplayFlames`: position of the first flame, step to the next, and delay between them.
const FLAME_POS: [f32; 2] = [913.0, 91.0];
const FLAME_STEP: [f32; 2] = [29.0, 6.0];
const FLAME_DELAY_S: f32 = 0.25;
/// `DifficultyStars` position; the atlas is drawn with its bounds' top-left there.
const STARS_POS: [f32; 2] = [950.0, 209.0];

/// `spritemap1` pieces: the difficulty star (`3`) and dot (`2`).
const STAR_RECT: Rect = Rect {
    min: Vec2::new(0.0, 150.0),
    max: Vec2::new(57.0, 207.0),
};

/// The lit star (`0`), which ratings above 10 keep and the others flash through.
const STAR_LIT_RECT: Rect = Rect {
    min: Vec2::new(0.0, 0.0),
    max: Vec2::new(58.0, 57.0),
};

/// The flash's last frame (`1`).
const STAR_FLASH_RECT: Rect = Rect {
    min: Vec2::new(0.0, 75.0),
    max: Vec2::new(58.0, 132.0),
};

/// One star or dot of a `diff stars` block, placed relative to the atlas bounds' top-left.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct StarPiece {
    pub star: bool,
    pub top_left: [f32; 2],
    pub scale: f32,
    /// Frame of the star's own timeline (see [`parse_star_frames`]) the block starts on.
    pub first_frame: usize,
    /// The star plays its timeline (`LP`) instead of holding `first_frame` (`SF`).
    pub looped: bool,
}

/// One 24 fps frame of the `difficulty stars` symbol.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct StarFrame {
    pub rect: Rect,
    /// Position inside the symbol.
    pub offset: [f32; 2],
    pub scale: f32,
}

/// Reads the timeline of the `difficulty stars` symbol: a black star that flashes near its end.
/// Its frame 65, which ratings above 10 hold, is the lit star.
pub(crate) fn parse_star_frames(raw: &str) -> Vec<StarFrame> {
    use serde_json::Value;
    let Ok(json) = serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}')) else {
        return Vec::new();
    };
    let symbols = json.pointer("/SD/S").and_then(Value::as_array);
    let frames_of_symbol = |name: &str| {
        symbols?
            .iter()
            .find(|s| s.get("SN").and_then(Value::as_str) == Some(name))?
            .pointer("/TL/L/0/FR")?
            .as_array()
    };
    // `(scale, x, y)` of an instance's matrix.
    let matrix = |instance: &Value| {
        let m = instance.get("MX")?.as_array()?;
        let at = |i: usize| m.get(i).and_then(Value::as_f64).map(|v| v as f32);
        Some((at(0)?, at(4)?, at(5)?))
    };
    let bitmap = |instance: &Value| {
        let (scale, x, y) = matrix(instance)?;
        let rect = match instance.get("N")?.as_str()? {
            "0" => STAR_LIT_RECT,
            "1" => STAR_FLASH_RECT,
            "3" => STAR_RECT,
            _ => return None,
        };
        Some(StarFrame {
            rect,
            offset: [x, y],
            scale,
        })
    };
    let mut out = Vec::new();
    for frame in frames_of_symbol("difficulty stars").into_iter().flatten() {
        let star = frame.pointer("/E/0").and_then(|element| {
            if let Some(instance) = element.get("ASI") {
                return bitmap(instance);
            }
            let instance = element.get("SI")?;
            let (scale, x, y) = matrix(instance)?;
            let inner = frames_of_symbol(instance.get("SN")?.as_str()?)?
                .first()?
                .pointer("/E/0/ASI")?;
            let star = bitmap(inner)?;
            Some(StarFrame {
                offset: [x + scale * star.offset[0], y + scale * star.offset[1]],
                scale: scale * star.scale,
                ..star
            })
        });
        let duration = frame.get("DU").and_then(Value::as_u64).unwrap_or(1);
        if let Some(star) = star {
            out.extend((0..duration.min(1000)).map(|_| star));
        }
    }
    out
}

/// What `piece` shows `elapsed_s` after its block started: bitmap, top-left and scale.
pub(crate) fn star_piece_pose(
    piece: &StarPiece,
    frames: &[StarFrame],
    elapsed_s: f32,
) -> (Rect, [f32; 2], f32) {
    if !piece.star {
        return (STAR_DOT_RECT, piece.top_left, piece.scale);
    }
    // The block lasts 100 frames and starts over (`DifficultyStars.update`).
    let played = if piece.looped {
        (elapsed_s.max(0.0) * 24.0) as usize % 100
    } else {
        0
    };
    let index = (piece.first_frame + played) % frames.len().max(1);
    let (Some(rest), Some(now)) = (frames.first(), frames.get(index)) else {
        return (STAR_RECT, piece.top_left, piece.scale);
    };
    let outer = piece.scale / rest.scale.max(1e-3);
    (
        now.rect,
        [
            piece.top_left[0] + outer * (now.offset[0] - rest.offset[0]),
            piece.top_left[1] + outer * (now.offset[1] - rest.offset[1]),
        ],
        outer * now.scale,
    )
}

/// Reads the first frame of each 100-frame difficulty block of the `freeplay-stars`
/// `Animation.json`: `difficulty stars` instances (a 57 px star at (1.3, 3.3), scaled 0.814)
/// and `diffuculty dot` instances (a 15 px dot), offset so the bounds of all blocks start at 0.
pub(crate) fn parse_stars_layout(raw: &str) -> Vec<Vec<StarPiece>> {
    let Ok(json) = serde_json::from_str::<serde_json::Value>(raw.trim_start_matches('\u{feff}'))
    else {
        return Vec::new();
    };
    let frames = json
        .pointer("/AN/TL/L/0/FR")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut blocks: Vec<Vec<StarPiece>> = frames
        .iter()
        .map(|frame| {
            frame
                .get("E")
                .and_then(serde_json::Value::as_array)
                .map(|elems| {
                    elems
                        .iter()
                        .filter_map(|e| {
                            let si = e.get("SI")?;
                            let name = si.get("SN")?.as_str()?;
                            let mx = si.get("MX")?.as_array()?;
                            let m = |i: usize| mx.get(i).and_then(serde_json::Value::as_f64);
                            let (scale, tx, ty) = (m(0)? as f32, m(4)? as f32, m(5)? as f32);
                            let star = name == "difficulty stars";
                            let top_left = if star {
                                [tx + scale * 1.3, ty + scale * 3.3]
                            } else {
                                [tx, ty]
                            };
                            let scale = if star { scale * 0.814 } else { scale };
                            let first_frame = si
                                .get("FF")
                                .and_then(serde_json::Value::as_u64)
                                .unwrap_or(0);
                            let looped =
                                si.get("LP").and_then(serde_json::Value::as_str) != Some("SF");
                            Some(StarPiece {
                                star,
                                top_left,
                                scale,
                                first_frame: usize::try_from(first_frame).unwrap_or(0),
                                looped,
                            })
                        })
                        .collect()
                })
                .unwrap_or_default()
        })
        .collect();
    let min = blocks.iter().flatten().fold([f32::MAX, f32::MAX], |m, p| {
        [m[0].min(p.top_left[0]), m[1].min(p.top_left[1])]
    });
    for piece in blocks.iter_mut().flatten() {
        piece.top_left = [piece.top_left[0] - min[0], piece.top_left[1] - min[1]];
    }
    blocks
}

/// How many of the first stars burn, and how many of those burn purple: 1–10 are plain stars,
/// 11–20 light one blue flame each (V-Slice's own) and 21–30 turn them purple.
pub(crate) fn fire_counts(rating: i32) -> (usize, usize) {
    let above = |start: i32| {
        usize::try_from(rating.saturating_sub(start))
            .unwrap_or(0)
            .min(FLAME_COUNT)
    };
    (above(FLAME_START_RATING), above(PURPLE_START_RATING))
}

/// Text of the exact rating.
pub(crate) fn exact_rating_text(rating: Option<f64>) -> String {
    rating
        .filter(|r| r.is_finite())
        .map_or_else(String::new, |r| format!("{:.2}", r.max(0.0)))
}

/// Place of piece `index` among its block's stars, from the left.
fn star_order(pieces: &[StarPiece], index: usize) -> usize {
    let Some(x) = pieces.get(index).map(|p| p.top_left[0]) else {
        return 0;
    };
    pieces
        .iter()
        .filter(|p| p.star && p.top_left[0] < x)
        .count()
}

/// Whether `rating` is above what a full row of purple fire stands for.
pub(crate) fn beyond_the_stars(rating: i32) -> bool {
    rating > PURPLE_START_RATING + FLAME_COUNT as i32
}

#[derive(Component)]
pub(crate) struct VSliceExactRating;

#[derive(Component)]
pub(crate) struct VSliceRatingPlus;

#[derive(Component)]
pub(crate) struct VSliceRatingStar {
    pub(super) index: usize,
    pub(super) blue: Handle<Image>,
    /// Texture and rect of the purple lit star.
    pub(super) purple: Option<(Handle<Image>, Rect)>,
}

#[derive(Component)]
pub(crate) struct VSliceRatingFlame {
    pub(super) index: usize,
    pub(super) blue: Arc<FlameLook>,
    pub(super) purple: Arc<FlameLook>,
}

/// One colour of the flames.
pub(super) struct FlameLook {
    texture: Handle<Image>,
    layout: Handle<TextureAtlasLayout>,
    geom: FrameGeom,
    canvas: [f32; 2],
    frames: Vec<usize>,
}

impl FlameLook {
    pub(super) fn of(sheet: &SparrowSheet) -> Arc<Self> {
        Arc::new(Self {
            texture: sheet.texture.clone(),
            layout: sheet.layout.clone(),
            geom: FrameGeom::of(sheet),
            canvas: sheet.canvas,
            frames: frames_of(sheet, "fire loop full instance "),
        })
    }
}

/// Frame of a flame lit for `elapsed_s`: it plays once, then loops from its third frame.
pub(crate) fn flame_frame(elapsed_s: f32, frames: usize) -> usize {
    let frame = (elapsed_s.max(0.0) * 24.0) as usize;
    if frame < frames || frames <= 2 {
        frame.min(frames.saturating_sub(1))
    } else {
        2 + (frame - 2) % (frames - 2)
    }
}

/// `FreeplayFlames.set_flameCount`: puts out the flames past `count` and lights the missing
/// ones from `now_s`, [`FLAME_DELAY_S`] apart.
pub(crate) fn schedule_flames(lit: &mut [Option<f32>], count: usize, now_s: f32) {
    let mut waiting = 0;
    for (i, flame) in lit.iter_mut().enumerate() {
        if i >= count {
            *flame = None;
        } else if flame.is_none_or(|at| at > now_s) {
            *flame = Some(now_s + FLAME_DELAY_S * waiting as f32);
            waiting += 1;
        }
    }
}

/// Shows the `diff stars` block of the selected rating (`DifficultyStars.set_difficulty`: 1–15
/// use block `rating - 1`, 0 or less block 15) on the star sprite pool.
/// The flames above 10 light up behind them one by one in blue, and turn purple above 20 (see
/// [`fire_counts`]).
#[allow(clippy::type_complexity)] // Disjoint Bevy queries over the stars and flames.
pub(crate) fn animate_vslice_stars(
    view: Res<VSliceFreeplayView>,
    mut stars: Query<
        (
            &VSliceRatingStar,
            &mut Sprite,
            &mut Transform,
            &mut Visibility,
        ),
        Without<VSliceRatingFlame>,
    >,
    mut flames: Query<(
        &VSliceRatingFlame,
        &mut Sprite,
        &mut Transform,
        &mut Visibility,
    )>,
) {
    if !view.open {
        return;
    }
    let block = view.shown_rating.map(|rating| {
        if rating <= 0 {
            MAX_RATING_STARS as usize
        } else {
            (rating.min(MAX_RATING_STARS) - 1) as usize
        }
    });
    let pieces = block.and_then(|b| view.stars_layout.get(b));
    let (fire_count, purple_count) = fire_counts(view.shown_rating.unwrap_or(0));
    let now_s = view.transition.open_s;
    for (star, mut spr, mut tf, mut vis) in &mut stars {
        let Some((pieces, piece)) = pieces.and_then(|p| Some((p, p.get(star.index)?))) else {
            *vis = Visibility::Hidden;
            continue;
        };
        *vis = Visibility::Visible;
        // Past 15 the atlas has no block: its last one with more stars held lit.
        let mut piece = *piece;
        if piece.star
            && piece.looped
            && star_order(pieces, star.index) < fire_count
            && let Some(lit) = pieces.iter().find(|p| p.star && !p.looped)
        {
            piece.looped = false;
            piece.first_frame = lit.first_frame;
        }
        let (rect, top_left, scale) =
            star_piece_pose(&piece, &view.star_frames, now_s - view.rating_since_s);
        // The lit star turns purple on the last tier.
        let (image, rect) = match &star.purple {
            Some((image, purple)) if rect == STAR_LIT_RECT => {
                if star_order(pieces, star.index) < purple_count {
                    (image, *purple)
                } else {
                    (&star.blue, rect)
                }
            }
            _ => (&star.blue, rect),
        };
        if spr.image != *image {
            spr.image = image.clone();
        }
        if spr.rect != Some(rect) {
            spr.rect = Some(rect);
        }
        tf.translation = flx(
            STARS_POS[0] + top_left[0],
            STARS_POS[1] + top_left[1],
            Z_HUD + star.index as f32 * 0.01,
        );
        tf.scale = Vec3::new(scale, scale, 1.0);
    }
    for (flame, mut spr, mut tf, mut vis) in &mut flames {
        let lit_s = view
            .flames_at
            .get(flame.index)
            .copied()
            .flatten()
            .map(|at| now_s - at)
            .filter(|s| *s >= 0.0);
        let look = if flame.index < purple_count {
            &flame.purple
        } else {
            &flame.blue
        };
        let index = lit_s.and_then(|s| look.frames.get(flame_frame(s, look.frames.len())).copied());
        let Some(index) = index else {
            *vis = Visibility::Hidden;
            continue;
        };
        *vis = Visibility::Visible;
        if spr.image != look.texture {
            spr.image = look.texture.clone();
        }
        if let Some(atlas) = spr.texture_atlas.as_mut()
            && (atlas.index != index || atlas.layout != look.layout)
        {
            atlas.index = index;
            atlas.layout = look.layout.clone();
        }
        let i = flame.index as f32;
        let z = tf.translation.z;
        tf.translation = look.geom.center(
            index,
            [
                FLAME_POS[0] + FLAME_STEP[0] * i,
                FLAME_POS[1] + FLAME_STEP[1] * i,
            ],
            [look.canvas[0] * 0.5, look.canvas[1] * 0.5],
            [1.0, 1.0],
            z,
        ) + flx(0.0, 0.0, 0.0);
    }
}
