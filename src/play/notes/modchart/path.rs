//! Where a modchart puts a receptor, a note or a point of a hold body.
//!
//! Everything works in HUD pixels (origin at the screen centre, y up). A note is described by
//! its scroll distance from the receptor (`y_off_px`, positive before it is hit); the
//! modifiers bend that straight line into a path, rotate the strumline in 3D and project the
//! result with a perspective camera. Sprites stay flat cards facing the screen: 3D rotations
//! move them (and perspective sizes them), they do not squash or skew them.

use bevy::math::{Vec2, Vec3};

use super::modifiers::{LaneMods, Modifier};

/// Lane width the path amplitudes are measured in (StepMania's `ARROW_SIZE`).
const ARROW_PX: f32 = 112.0;
/// Screen height the boost/brake and drunk periods are measured in.
const FIELD_HEIGHT_PX: f32 = 720.0;
/// Below this distance from the eye a point is behind the camera and is not drawn.
const MIN_EYE_DISTANCE_PX: f32 = 1.0;

/// The fixed layout of one lane, before modifiers.
#[derive(Debug, Clone, Copy)]
pub struct LaneLayout {
    /// Lane index within its strumline (0-3).
    pub lane: usize,
    /// Receptor x with `lane_pos` applied.
    pub base_x: f32,
    /// `lane_pos` y offset of the receptor.
    pub offset_y: f32,
    /// Distance of the receptors from the vertical centre (always positive).
    pub edge_y: f32,
    pub downscroll: bool,
    /// Distance between neighbouring lanes.
    pub spacing: f32,
    /// Centre x of the strumline: the pivot of `rotate_*`.
    pub center_x: f32,
}

/// Song clock the time-based modifiers follow.
#[derive(Debug, Clone, Copy, Default)]
pub struct ModClock {
    pub beat: f64,
    pub time_s: f64,
    /// Length of one beat at the current tempo (for `dizzy`).
    pub beat_ms: f64,
}

/// What is being placed: receptors ignore `stealth`, notes ignore `dark`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaceKind {
    Receptor,
    Note,
    Hold,
}

/// Result of [`place`]: screen position, rotation (degrees, clockwise), scale and opacity.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub pos: Vec2,
    /// Depth after rotation, for sorting; positive is nearer the viewer.
    pub depth: f32,
    pub angle_deg: f32,
    pub scale: Vec2,
    pub alpha: f32,
    /// How white the sprite glows (0..1): notes flash white while `stealth`, `hidden` and
    /// `sudden` fade them, as in StepMania.
    pub glow: f32,
    pub visible: bool,
}

fn get(mods: &LaneMods, m: Modifier) -> f32 {
    mods[m.index()]
}

/// Scroll distance after the speed-shaping modifiers.
fn shaped_distance(mods: &LaneMods, y_off_px: f32) -> f32 {
    let mut y = y_off_px * get(mods, Modifier::Speed);
    let boost = get(mods, Modifier::Boost);
    if boost != 0.0 && y > 0.0 {
        let shaped = y * 1.5 / ((y + FIELD_HEIGHT_PX / 1.2) / FIELD_HEIGHT_PX);
        y += boost * (shaped - y);
    }
    let brake = get(mods, Modifier::Brake);
    if brake != 0.0 && y > 0.0 {
        let shaped = y * (y / FIELD_HEIGHT_PX).clamp(0.0, 1.0);
        y += brake * (shaped - y);
    }
    let wave = get(mods, Modifier::Wave);
    if wave != 0.0 {
        y += wave * 20.0 * (y / 38.0).sin();
    }
    y
}

/// Deterministic noise in `[-1, 1]`.
fn noise(seed: f32) -> f32 {
    ((seed * 12.9898).sin() * 43_758.547).fract() * 2.0 - 1.0
}

/// StepMania's beat bounce: 0 most of the time, a quick push on every beat (sign alternates).
fn beat_push(beat: f64) -> f32 {
    const ACCEL: f64 = 0.2;
    const TOTAL: f64 = 0.5;
    let b = beat + ACCEL;
    if b < 0.0 {
        return 0.0;
    }
    let even = (b.floor() as i64) % 2 != 0;
    let frac = b.fract();
    let amount = if frac >= TOTAL {
        0.0
    } else if frac < ACCEL {
        let t = frac / ACCEL;
        t * t
    } else {
        let t = 1.0 - (frac - ACCEL) / (TOTAL - ACCEL);
        1.0 - (1.0 - t) * (1.0 - t)
    };
    let amount = amount as f32;
    if even { -amount } else { amount }
}

/// Unprojected point of the path `y_off_px` away from the receptor, before field rotation.
fn path_point(layout: &LaneLayout, mods: &LaneMods, clock: ModClock, y_off_px: f32) -> Vec3 {
    let lane = layout.lane as f32;
    let t = clock.time_s as f32;
    let y = shaped_distance(mods, y_off_px);

    // Scroll direction: -1 notes come from below (upscroll), +1 from above.
    let reverse = get(mods, Modifier::Reverse);
    let rev = if layout.downscroll {
        1.0 - reverse
    } else {
        reverse
    };
    let dir = 2.0 * rev - 1.0;
    let mut receptor_y = layout.edge_y + (-2.0 * layout.edge_y) * rev;
    receptor_y += (0.0 - receptor_y) * get(mods, Modifier::Centered);
    receptor_y += layout.offset_y;

    // Sideways offsets along the path (perpendicular to the scroll).
    let mut side = 0.0;
    let drunk = get(mods, Modifier::Drunk);
    if drunk != 0.0 {
        let phase = t * get(mods, Modifier::DrunkSpeed) + lane * 0.2 + y * 10.0 / FIELD_HEIGHT_PX;
        side += drunk * phase.cos() * ARROW_PX * 0.5;
    }
    let tornado = get(mods, Modifier::Tornado);
    if tornado != 0.0 {
        // Swing between the outermost lanes, as StepMania's tornado.
        let min_x = -lane * layout.spacing;
        let max_x = (3.0 - lane) * layout.spacing;
        if max_x > min_x {
            let between = ((0.0 - min_x) / (max_x - min_x) * 2.0 - 1.0).clamp(-1.0, 1.0);
            let rads = between.acos() + y * 6.0 / FIELD_HEIGHT_PX;
            let adjusted = min_x + (rads.cos() + 1.0) * 0.5 * (max_x - min_x);
            side += tornado * adjusted;
        }
    }
    let beat = get(mods, Modifier::Beat);
    if beat != 0.0 {
        let shift = 40.0 * beat_push(clock.beat) * (y / 30.0 + std::f32::consts::FRAC_PI_2).sin();
        side += beat * shift;
    }
    let zigzag = get(mods, Modifier::Zigzag);
    if zigzag != 0.0 {
        let u = (y / ARROW_PX).rem_euclid(2.0);
        let tri = if u < 1.0 { u } else { 2.0 - u };
        side += zigzag * (tri * 2.0 - 1.0) * ARROW_PX * 0.5;
    }
    let square = get(mods, Modifier::Square);
    if square != 0.0 {
        let s = (std::f32::consts::PI * y / ARROW_PX).sin();
        side += square * s.signum() * ARROW_PX * 0.5;
    }

    // Lane swaps, measured in lanes.
    let flip = get(mods, Modifier::Flip);
    let invert = get(mods, Modifier::Invert);
    let swap = flip * (3.0 - 2.0 * lane) * layout.spacing
        + invert
            * if layout.lane.is_multiple_of(2) {
                1.0
            } else {
                -1.0
            }
            * layout.spacing;

    // Rotate the (side, scroll) offset so notes can come from any direction.
    let along = Vec2::new(side, dir * y);
    let path_angle = get(mods, Modifier::PathAngle).to_radians();
    let along = if path_angle != 0.0 {
        Vec2::from_angle(-path_angle).rotate(along)
    } else {
        along
    };

    let mut p = Vec3::new(
        layout.base_x + swap + along.x + get(mods, Modifier::X),
        receptor_y + along.y + get(mods, Modifier::Y),
        get(mods, Modifier::Z),
    );
    let tipsy = get(mods, Modifier::Tipsy);
    if tipsy != 0.0 {
        let phase = t * 1.2 * get(mods, Modifier::TipsySpeed) + lane * 1.8;
        p.y += tipsy * phase.cos() * ARROW_PX * 0.4;
    }
    let bumpy = get(mods, Modifier::Bumpy);
    if bumpy != 0.0 {
        p.z += bumpy * 40.0 * (y / 16.0).sin();
    }
    let vibrate = get(mods, Modifier::Vibrate);
    if vibrate != 0.0 {
        let seed = (t * 60.0).floor() + lane * 7.13 + y_off_px * 0.013;
        p.x += vibrate * 20.0 * noise(seed);
        p.y += vibrate * 20.0 * noise(seed + 3.7);
    }
    p
}

/// Rotates `p` around the strumline centre by `rotate_x/y/z` (degrees).
fn rotate_field(layout: &LaneLayout, mods: &LaneMods, p: Vec3) -> Vec3 {
    let (rx, ry, rz) = (
        get(mods, Modifier::RotateX).to_radians(),
        get(mods, Modifier::RotateY).to_radians(),
        get(mods, Modifier::RotateZ).to_radians(),
    );
    if rx == 0.0 && ry == 0.0 && rz == 0.0 {
        return p;
    }
    let mut v = p - Vec3::new(layout.center_x, 0.0, 0.0);
    if rx != 0.0 {
        let (s, c) = rx.sin_cos();
        v = Vec3::new(v.x, v.y * c + v.z * s, -v.y * s + v.z * c);
    }
    if ry != 0.0 {
        let (s, c) = ry.sin_cos();
        v = Vec3::new(v.x * c + v.z * s, v.y, -v.x * s + v.z * c);
    }
    if rz != 0.0 {
        // Clockwise on screen, like every other angle in the script API.
        let (s, c) = (-rz).sin_cos();
        v = Vec3::new(v.x * c - v.y * s, v.x * s + v.y * c, v.z);
    }
    v + Vec3::new(layout.center_x, 0.0, 0.0)
}

/// Perspective projection around the screen centre: `(screen point, size factor)`.
fn project(mods: &LaneMods, p: Vec3) -> Option<(Vec2, f32)> {
    if p.z == 0.0 {
        return Some((p.truncate(), 1.0));
    }
    let fov = get(mods, Modifier::Fov).clamp(1.0, 179.0).to_radians();
    let eye = FIELD_HEIGHT_PX * 0.5 / (fov * 0.5).tan();
    let dist = eye - p.z;
    if dist < MIN_EYE_DISTANCE_PX {
        return None;
    }
    let k = eye / dist;
    Some((p.truncate() * k, k))
}

/// Screen point of the path `y_off_px` from the receptor, with its perspective size factor.
pub fn screen_point(
    layout: &LaneLayout,
    mods: &LaneMods,
    clock: ModClock,
    y_off_px: f32,
) -> Option<(Vec2, f32, f32)> {
    let p = rotate_field(layout, mods, path_point(layout, mods, clock, y_off_px));
    project(mods, p).map(|(xy, k)| (xy, k, p.z))
}

/// Places a receptor (`y_off_px = 0`), a note or a hold point. `beats_away` is the note's
/// distance from the receptor in beats (for `dizzy`).
pub fn place(
    layout: &LaneLayout,
    mods: &LaneMods,
    clock: ModClock,
    y_off_px: f32,
    beats_away: f32,
    kind: PlaceKind,
) -> Placement {
    let hidden = Placement {
        pos: Vec2::ZERO,
        depth: 0.0,
        angle_deg: 0.0,
        scale: Vec2::ZERO,
        alpha: 0.0,
        glow: 0.0,
        visible: false,
    };
    let Some((pos, k, depth)) = screen_point(layout, mods, clock, y_off_px) else {
        return hidden;
    };

    let mut angle = get(mods, Modifier::Angle) + get(mods, Modifier::RotateZ);
    if kind != PlaceKind::Hold {
        angle += (clock.beat as f32 * get(mods, Modifier::Confusion) * 360.0).rem_euclid(360.0);
        angle += (beats_away * get(mods, Modifier::Dizzy) * 360.0).rem_euclid(360.0);
        let orient = get(mods, Modifier::Orient);
        if orient != 0.0
            && let Some((behind, _, _)) = screen_point(layout, mods, clock, y_off_px + 2.0)
        {
            // Turn the arrow from its straight travel direction to the path's.
            let travel = pos - behind;
            let straight = screen_straight_travel(layout, mods, clock, y_off_px);
            if travel.length_squared() > 1e-6 && straight.length_squared() > 1e-6 {
                let turn = straight.angle_to(travel).to_degrees();
                angle += orient * -turn;
            }
        }
    }

    let scale = get(mods, Modifier::Scale);
    let scale = Vec2::new(
        scale * get(mods, Modifier::ScaleX),
        scale * get(mods, Modifier::ScaleY),
    ) * k;

    let mut alpha = get(mods, Modifier::Alpha);
    let mut glow = 0.0;
    match kind {
        PlaceKind::Receptor => alpha *= 1.0 - get(mods, Modifier::Dark),
        PlaceKind::Note | PlaceKind::Hold => {
            let mut visible = 1.0 - get(mods, Modifier::Stealth);
            let hid = get(mods, Modifier::Hidden);
            if hid != 0.0 {
                let start = 120.0 + get(mods, Modifier::HiddenOffset);
                let fade = ((y_off_px - start) / 100.0).clamp(0.0, 1.0);
                visible *= 1.0 - hid * (1.0 - fade);
            }
            let sud = get(mods, Modifier::Sudden);
            if sud != 0.0 {
                let start = 300.0 + get(mods, Modifier::SuddenOffset);
                let fade = ((y_off_px - start) / 100.0).clamp(0.0, 1.0);
                visible *= 1.0 - sud * fade;
            }
            // StepMania's fade: the note turns white on the way out (full glow at half
            // visibility) and only becomes transparent in the last half.
            let visible = visible.clamp(0.0, 1.0);
            alpha *= (visible * 2.0).min(1.0);
            glow = (1.3 * (1.0 - (visible - 0.5).abs() * 2.0)).clamp(0.0, 1.0);
        }
    }

    Placement {
        pos,
        depth,
        angle_deg: angle,
        scale,
        alpha: alpha.clamp(0.0, 1.0),
        glow,
        visible: true,
    }
}

/// Travel direction of a note on a straight path (no path modifiers), on screen.
fn screen_straight_travel(layout: &LaneLayout, mods: &LaneMods, clock: ModClock, y: f32) -> Vec2 {
    let mut straight = *mods;
    for m in [
        Modifier::Drunk,
        Modifier::Tornado,
        Modifier::Beat,
        Modifier::Zigzag,
        Modifier::Square,
        Modifier::Vibrate,
        Modifier::Bumpy,
        Modifier::Wave,
        Modifier::Boost,
        Modifier::Brake,
    ] {
        straight[m.index()] = m.neutral();
    }
    match (
        screen_point(layout, &straight, clock, y),
        screen_point(layout, &straight, clock, y + 2.0),
    ) {
        (Some((a, _, _)), Some((b, _, _))) => a - b,
        _ => Vec2::ZERO,
    }
}
