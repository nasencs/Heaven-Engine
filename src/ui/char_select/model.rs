//! Character select rules without Bevy: the slot grid and its pages, cursor movement, where
//! everything is at each moment of the intro and exit, and the icons' and nametag's effects.
//! Numbers follow V-Slice `preview/public-playtest` (`funkin.ui.charSelect`).

use crate::utils::easing::EaseKind;

pub(crate) const SLOTS_PER_ROW: usize = 3;
pub(crate) const SLOTS_PER_PAGE: usize = 9;
/// Seconds of the slide out to Freeplay.
pub(crate) const EXIT_S: f32 = 0.8;
/// Seconds between confirming a character and leaving.
pub(crate) const CONFIRM_S: f32 = 1.5;
/// A held direction repeats on every music step after this long.
const HOLD_S: f32 = 0.5;
/// `iconSpread`.
const ICON_SPREAD: [f32; 2] = [107.0, 105.0];
/// A `position` past this is taken as this one: the grid has a page for every nine slots up to
/// the last character, and one typo in a mod should not make thousands of empty pages.
const MAX_POSITION: usize = 899;

/// The slot of each character: `(id, wanted position)` go to their position, or to the next
/// free one. The grid grows by whole pages, so any number of characters fits.
pub(crate) fn layout_slots(characters: &[(String, Option<i64>)]) -> Vec<Option<String>> {
    let mut slots: Vec<Option<String>> = vec![None; SLOTS_PER_PAGE];
    for (id, position) in characters {
        let mut slot = position
            .and_then(|p| usize::try_from(p).ok())
            .unwrap_or(0)
            .min(MAX_POSITION);
        while slots.get(slot).is_some_and(Option::is_some) {
            slot += 1;
        }
        if slot >= slots.len() {
            slots.resize((slot / SLOTS_PER_PAGE + 1) * SLOTS_PER_PAGE, None);
        }
        if let Some(free) = slots.get_mut(slot) {
            *free = Some(id.clone());
        }
    }
    slots
}

/// The slot reached from `slot` by one press: left and right stay in the row, up and down go
/// through every page and wrap from the last row to the first.
pub(crate) fn step_slot(slot: usize, dx: i32, dy: i32, total: usize) -> usize {
    let total = total.max(SLOTS_PER_ROW) as i32;
    let row = SLOTS_PER_ROW as i32;
    let slot = slot as i32;
    let slot = (slot + dy * row).rem_euclid(total);
    let col = (slot % row + dx).rem_euclid(row);
    (slot - slot % row + col) as usize
}

/// Column and row (0..3) of a slot in its page.
pub(crate) fn page_cell(slot: usize) -> (usize, usize) {
    let in_page = slot % SLOTS_PER_PAGE;
    (in_page % SLOTS_PER_ROW, in_page / SLOTS_PER_ROW)
}

/// Repeats a held direction on the music's steps. Directions are up, down, left, right.
#[derive(Debug, Default)]
pub(crate) struct DirectionRepeat {
    held_s: f32,
}

impl DirectionRepeat {
    /// The move `(dx, dy)` to make this frame.
    pub(crate) fn update(
        &mut self,
        just: [bool; 4],
        held: [bool; 4],
        dt_s: f32,
        step_hit: bool,
    ) -> Option<(i32, i32)> {
        let axes = |[up, down, left, right]: [bool; 4]| {
            let dx = i32::from(right) - i32::from(left);
            let dy = i32::from(down) - i32::from(up);
            (dx != 0 || dy != 0).then_some((dx, dy))
        };
        if just.contains(&true) {
            self.held_s = 0.0;
            return axes(just);
        }
        if !held.contains(&true) {
            self.held_s = 0.0;
            return None;
        }
        self.held_s += dt_s;
        (self.held_s >= HOLD_S && step_hit)
            .then(|| axes(held))
            .flatten()
    }
}

/// `FlxTween` progress.
pub(crate) fn tween(elapsed_s: f32, duration_s: f32, ease: EaseKind) -> f32 {
    ease.eval(f64::from(
        (elapsed_s / duration_s.max(1e-4)).clamp(0.0, 1.0),
    )) as f32
}

/// Offsets (Flixel pixels, y down) and fades of the scene.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Pose {
    /// Added to the camera's y.
    pub(crate) camera_y: f32,
    pub(crate) bar_y: f32,
    pub(crate) text_y: f32,
    pub(crate) nametag_y: f32,
    pub(crate) icons_y: f32,
    pub(crate) cursor_alpha: f32,
    /// `BlueFade`: 1 = plain image, 0 = black.
    pub(crate) fade: f32,
    /// Top of the upside-down gradient sheet.
    pub(crate) gradient_y: f32,
}

/// The scene `open_s` after it opened and, once leaving, `exit_s` into the exit.
pub(crate) fn pose(open_s: f32, exit_s: Option<f32>) -> Pose {
    use EaseKind::{BackIn, ExpoOut, QuadIn, QuadOut};
    let rest = |duration_s: f32| 1.0 - tween(open_s, duration_s, ExpoOut);
    let mut pose = Pose {
        camera_y: -150.0 * rest(1.5),
        bar_y: 80.0 * rest(1.3),
        text_y: 200.0 * rest(1.0),
        nametag_y: 200.0 * rest(1.0),
        icons_y: 300.0 * rest(1.0),
        cursor_alpha: 1.0,
        fade: tween(open_s, 0.8, QuadOut),
        gradient_y: -720.0 * (1.0 - rest(1.0)),
    };
    if let Some(exit_s) = exit_s {
        let back = tween(exit_s, EXIT_S, BackIn);
        pose.camera_y -= 150.0 * back;
        pose.bar_y += 80.0 * back;
        pose.text_y += 200.0 * back;
        pose.nametag_y += 80.0 * back;
        pose.icons_y += 300.0 * back;
        pose.cursor_alpha = 1.0 - tween(exit_s, EXIT_S, ExpoOut);
        pose.fade *= 1.0 - tween(exit_s, EXIT_S, QuadIn);
        pose.gradient_y += (-150.0 - pose.gradient_y) * back;
    }
    pose
}

/// Top-left of a `width` x `height` cursor over a slot.
pub(crate) fn cursor_pos(slot: usize, width: f32, height: f32) -> [f32; 2] {
    let (col, row) = page_cell(slot);
    [
        110.0 * (col as f32 - 1.0) + 640.0 - width * 0.5 - 16.0,
        110.0 * (row as f32 - 1.0) + 360.0 - height * 0.5 - 51.0,
    ]
}

/// Top-left of a slot's icon when the first page shows.
pub(crate) fn icon_pos(slot: usize) -> [f32; 2] {
    [
        (slot % SLOTS_PER_ROW) as f32 * ICON_SPREAD[0] + 450.0,
        (slot / SLOTS_PER_ROW) as f32 * ICON_SPREAD[1] + 135.0,
    ]
}

/// How far the icons scroll to show the page of `slot`.
pub(crate) fn page_scroll_y(slot: usize) -> f32 {
    -((slot / SLOTS_PER_PAGE * SLOTS_PER_ROW) as f32) * ICON_SPREAD[1]
}

/// Icons of the current page are opaque; the nearest row of the pages next to it shows
/// through, the rest is hidden.
pub(crate) fn icon_alpha(slot: usize, selected: usize) -> f32 {
    let page = slot / SLOTS_PER_PAGE;
    let current = selected / SLOTS_PER_PAGE;
    let row = page_cell(slot).1;
    if page == current {
        1.0
    } else if (page == current + 1 && row == 0) || (page + 1 == current && row == 2) {
        0.5
    } else {
        0.0
    }
}

/// `Lock.AVAILABLE_COLORS`, walked back and forth by slot.
pub(crate) fn lock_tint(slot: usize) -> [f32; 3] {
    const COLORS: [u32; 9] = [
        0x31F2A5, 0x20ECCD, 0x24D9E8, 0x20ECCD, 0x20C8D4, 0x209BDD, 0x209BDD, 0x2362C9, 0x243FB9,
    ];
    let wrapped = slot % (COLORS.len() * 2);
    let index = if wrapped < COLORS.len() {
        wrapped
    } else {
        COLORS.len() * 2 - 1 - wrapped
    };
    let rgb = COLORS.get(index).copied().unwrap_or(0xFFFFFF);
    [16, 8, 0].map(|shift| ((rgb >> shift) & 0xFF) as f32 / 255.0)
}

/// Mosaic block of the nametag `elapsed_s` after it changed; `None` when it is over.
pub(crate) fn nametag_mosaic(elapsed_s: f32, width: f32, height: f32) -> Option<[f32; 2]> {
    let coarse = [width / 10.0, height / 10.0];
    match (elapsed_s.max(0.0) * 30.0) as usize {
        0 => Some(coarse),
        1 => Some([width / 73.0, height / 6.0]),
        2 => Some([1.0, 1.0]),
        3 => Some([width / 27.0, height / 26.0]),
        4 => Some(coarse),
        _ => None,
    }
}

/// `icon-bop/info.txt` (`x y alpha scaleX scaleY` per 24 fps frame): scale to add to the icon
/// on each frame, relative to where the animation settles.
pub(crate) fn parse_icon_bop(raw: &str) -> Vec<[f32; 2]> {
    let scales: Vec<[f32; 2]> = raw
        .lines()
        .filter_map(|line| {
            let mut values = line.split_whitespace().skip(3).map(str::parse::<f32>);
            match (values.next(), values.next()) {
                (Some(Ok(x)), Some(Ok(y))) if x.is_finite() && y.is_finite() => Some([x, y]),
                _ => None,
            }
        })
        .collect();
    let Some(&[last_x, last_y]) = scales.last() else {
        return Vec::new();
    };
    scales
        .iter()
        .map(|[x, y]| [x - last_x, y - last_y])
        .collect()
}
