//! `LetterSort`: the strip of letter filters and its bounce.

use super::*;

const Z_LETTERS: f32 = 45.0;
const MINI_ARROW_PATH: &str = "ui/freeplay/interface/mini-arrow.png";
const SORTED_LETTERS_DIR: &str = "ui/freeplay/interface/sorted-letters";
const SORTED_LETTERS_PNG: &str = "ui/freeplay/interface/sorted-letters/spritemap1.png";

/// The [`crate::ui::freeplay::transition::MoverGroup::LetterSort`] strip: rebuilt when the filter changes.
#[derive(Component)]
pub(crate) struct VSliceLetterStrip;

/// One `FreeplayLetter` category drawn from the `sorted-letters` atlas.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LetterIcon {
    /// Bitmap of the category's `movin <x>` symbol in `spritemap1.png`.
    pub(crate) rect: Rect,
    /// The bitmap is stored turned 90 degrees in the spritemap (`"rotated": true`).
    pub(crate) rotated: bool,
    /// Scale the `<X> move` timeline gives that symbol.
    pub(crate) scale: f32,
    /// Vertical offset of every 24 fps frame of `<X> move`, relative to its first frame
    /// (the bounce the selected letter loops; the others hold frame 0).
    pub(crate) bounce_y: Vec<f32>,
}

/// Reads the `sorted-letters` atlas, keyed by `<X> move` symbol name.
fn read_letter_icons(mods: &ModRegistry) -> HashMap<String, LetterIcon> {
    let read = |name: &str| {
        mods.resolve_file(&format!("{SORTED_LETTERS_DIR}/{name}"))
            .and_then(|p| std::fs::read_to_string(p).ok())
    };
    match (read("Animation.json"), read("spritemap1.json")) {
        (Some(anim), Some(map)) => parse_letter_icons(&anim, &map),
        _ => HashMap::new(),
    }
}

/// Parses an Animate `Animation.json` (long key names) and its `spritemap1.json`: every
/// symbol whose first layer nests another symbol holding a bitmap becomes a [`LetterIcon`].
pub(crate) fn parse_letter_icons(animation: &str, spritemap: &str) -> HashMap<String, LetterIcon> {
    use serde_json::Value;
    let parse = |raw: &str| serde_json::from_str::<Value>(raw.trim_start_matches('\u{feff}')).ok();
    let (Some(anim), Some(map)) = (parse(animation), parse(spritemap)) else {
        return HashMap::new();
    };
    let sprites: HashMap<&str, (Rect, bool)> = map
        .pointer("/ATLAS/SPRITES")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let s = s.get("SPRITE")?;
            let f = |k: &str| s.get(k).and_then(Value::as_f64).map(|v| v as f32);
            let (x, y, w, h) = (f("x")?, f("y")?, f("w")?, f("h")?);
            let rotated = s.get("rotated").and_then(Value::as_bool).unwrap_or(false);
            Some((
                s.get("name")?.as_str()?,
                (Rect::new(x, y, x + w, y + h), rotated),
            ))
        })
        .collect();
    let symbols: HashMap<&str, &Value> = anim
        .pointer("/SYMBOL_DICTIONARY/Symbols")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|sym| Some((sym.get("SYMBOL_name")?.as_str()?, sym)))
        .collect();
    let bitmap_of = |symbol: &str| {
        let name = symbols
            .get(symbol)?
            .pointer("/TIMELINE/LAYERS/0/Frames/0/elements/0/ATLAS_SPRITE_instance/name")?
            .as_str()?;
        sprites.get(name).copied()
    };
    symbols
        .iter()
        .filter_map(|(&name, sym)| {
            let frames = sym.pointer("/TIMELINE/LAYERS/0/Frames")?.as_array()?;
            let mut inner = None;
            let mut scale = 1.0;
            let mut bounce_y = Vec::new();
            for frame in frames {
                let inst = frame.pointer("/elements/0/SYMBOL_Instance")?;
                let matrix = inst.get("Matrix3D")?;
                let m = |k: &str| matrix.get(k).and_then(Value::as_f64).map(|v| v as f32);
                if inner.is_none() {
                    inner = Some(inst.get("SYMBOL_name")?.as_str()?);
                    scale = m("m00")?;
                }
                let duration = frame.get("duration").and_then(Value::as_u64).unwrap_or(1);
                for _ in 0..duration.max(1) {
                    bounce_y.push(m("m31")?);
                }
            }
            let (rect, rotated) = bitmap_of(inner?)?;
            let first = bounce_y.first().copied().unwrap_or(0.0);
            bounce_y.iter_mut().for_each(|y| *y -= first);
            Some((
                name.to_string(),
                LetterIcon {
                    rect,
                    rotated,
                    scale,
                    bounce_y,
                },
            ))
        })
        .collect()
}

/// The selected `FreeplayLetter`, looping its `<X> move` bounce at 24 fps.
#[derive(Component)]
pub(crate) struct VSliceLetterBounce {
    base: Vec3,
    bounce_y: Vec<f32>,
    elapsed_s: f32,
}

/// Plays the selected letter's bounce (`FreeplayLetter` replays `<X> move` when it ends).
pub(crate) fn animate_vslice_letters(
    time: Res<Time>,
    mut letters: Query<(&mut VSliceLetterBounce, &mut Transform)>,
) {
    for (mut letter, mut tf) in &mut letters {
        letter.elapsed_s += time.delta_secs();
        let len = letter.bounce_y.len();
        if len == 0 {
            continue;
        }
        let frame = (letter.elapsed_s * 24.0) as usize % len;
        let y = letter.base.y - letter.bounce_y.get(frame).copied().unwrap_or(0.0);
        if tf.translation.y != y {
            tf.translation.y = y;
        }
    }
}

/// Spawns the `LetterSort` strip centred on `sort`.
pub(super) fn spawn_letter_strip(
    commands: &mut Commands,
    assets: &VSliceAssets,
    sort: LetterSort,
    font_5by7: &Handle<Font>,
) {
    // `LetterSort(400, 75)`: arrows at (-20, 15) and (380, 15), five categories 80 px apart
    // (the selected one in the middle, the others at 0.8 scale and darkened by distance) and
    // separators at (i * 80 + 60, 20).
    const SORT_POS: [f32; 2] = [400.0, 75.0];
    if assets.mods.resolve_file(MINI_ARROW_PATH).is_some() {
        let arrow_tex = load_menu_image(&assets.mods, &assets.asset_server, MINI_ARROW_PATH);
        for (dx, flip_x) in [(-20.0, true), (380.0, false)] {
            commands.spawn((
                Sprite {
                    image: arrow_tex.clone(),
                    flip_x,
                    ..default()
                },
                Anchor::TOP_LEFT,
                Transform::from_translation(flx(SORT_POS[0] + dx, SORT_POS[1] + 15.0, Z_LETTERS)),
                VSliceEntity,
                VSliceMover::new(MoverGroup::LetterSort),
                VSliceLetterStrip,
            ));
        }
    }
    let sep_tex = assets
        .mods
        .resolve_file(SEPARATOR_PATH)
        .map(|_| load_menu_image(&assets.mods, &assets.asset_server, SEPARATOR_PATH));
    // `FreeplayLetter`s draw the `sorted-letters` atlas symbol of their category.
    let letter_icons = read_letter_icons(&assets.mods);
    let letter_tex = (!letter_icons.is_empty())
        .then(|| load_menu_image(&assets.mods, &assets.asset_server, SORTED_LETTERS_PNG));
    for offset in -2..=2isize {
        let i = (offset + 2) as f32;
        let darkness = (offset.unsigned_abs() as f32 / 6.0).max(0.01);
        let shade = 1.0 - darkness;
        let category = sort.step(offset);
        let center = flx(
            SORT_POS[0] + 30.0 + i * 80.0,
            SORT_POS[1] + 30.0,
            Z_LETTERS + 0.2,
        );
        let scale = if offset == 0 { 1.0 } else { 0.8 };
        match (&letter_tex, letter_icons.get(category.atlas_symbol())) {
            (Some(tex), Some(icon)) => {
                let scale = scale * icon.scale;
                let mut letter = commands.spawn((
                    Sprite {
                        image: tex.clone(),
                        rect: Some(icon.rect),
                        color: Color::srgb(shade, shade, shade),
                        ..default()
                    },
                    Anchor::CENTER,
                    // A rotated bitmap is stored turned clockwise; Animate draws it upright.
                    Transform::from_translation(center)
                        .with_scale(Vec3::new(scale, scale, 1.0))
                        .with_rotation(if icon.rotated {
                            Quat::from_rotation_z(std::f32::consts::FRAC_PI_2)
                        } else {
                            Quat::IDENTITY
                        }),
                    VSliceEntity,
                    VSliceMover::new(MoverGroup::LetterSort),
                    VSliceLetterStrip,
                ));
                // Only the selected letter plays its `move` loop; the others hold frame 0.
                if offset == 0 {
                    letter.insert(VSliceLetterBounce {
                        base: center,
                        bounce_y: icon.bounce_y.clone(),
                        elapsed_s: 0.0,
                    });
                }
                letter
            }
            _ => commands.spawn((
                vcr_text(
                    font_5by7,
                    category.label(),
                    30.0 * scale,
                    Color::srgb(shade, shade, shade),
                    Anchor::CENTER,
                    Justify::Center,
                    center,
                ),
                VSliceEntity,
                VSliceMover::new(MoverGroup::LetterSort),
                VSliceLetterStrip,
            )),
        };
        if offset < 2
            && let Some(tex) = &sep_tex
        {
            commands.spawn((
                Sprite {
                    image: tex.clone(),
                    color: Color::srgb(shade, shade, shade),
                    ..default()
                },
                Anchor::TOP_LEFT,
                Transform::from_translation(flx(
                    SORT_POS[0] + i * 80.0 + 60.0,
                    SORT_POS[1] + 20.0,
                    Z_LETTERS,
                )),
                VSliceEntity,
                VSliceMover::new(MoverGroup::LetterSort),
                VSliceLetterStrip,
            ));
        }
    }
}
