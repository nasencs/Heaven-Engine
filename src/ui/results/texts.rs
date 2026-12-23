//! The song title marquee and the rank text.

use super::*;

const FONT_COLUMNS: usize = 10;
const DROP_Y: f32 = 122.0;
const SCROLL_ROWS: usize = 12;
const SCROLL_ANGLE_DEG: f32 = -3.8;
const SCROLL_SPACING: f32 = 10.0;
const VERTICAL_SPACING: f32 = 30.0;

/// The title, difficulty and small clear percent that drop in and scroll away.
pub(super) struct Marquee {
    pub(super) cycle_s: f32,
    pub(super) timer_s: f32,
    pub(super) auto_scroll: bool,
    pub(super) moving: bool,
    pub(super) speed_tween_s: Option<f32>,
    pub(super) base_speed: Vec2,
    pub(super) title: Vec2,
    pub(super) title_width: f32,
    pub(super) difficulty: Vec2,
    pub(super) difficulty_size: [f32; 2],
    pub(super) small: Vec2,
    pub(super) small_height: f32,
    pub(super) drops: [Option<(f32, f32, f32)>; 3],
}

impl Marquee {
    pub(super) fn start_cycle(&mut self, now_s: f32, timer_s: f32, auto_scroll: bool) {
        self.cycle_s = now_s;
        self.timer_s = timer_s;
        self.auto_scroll = auto_scroll;
        self.moving = false;
        self.speed_tween_s = None;
        self.difficulty = Vec2::new(DIFFICULTY_X, -self.difficulty_size[1]);
        self.small = Vec2::new(
            self.difficulty.x + self.difficulty_size[0] + 60.0,
            -self.small_height,
        );
        let fudge = -(self.title_width * 0.5) * TITLE_ANGLE_DEG.to_radians().sin() - 10.0;
        self.title = Vec2::new(self.small.x + 94.0, -GLYPH_SIZE[1]);
        self.drops = [
            Some((now_s + 0.8, self.difficulty.y, DROP_Y)),
            Some((now_s + 0.85, self.small.y, DROP_Y - 5.0)),
            Some((now_s + 0.9, self.title.y, DROP_Y - 25.0 - fudge)),
        ];
    }

    pub(super) fn update(&mut self, now_s: f32, dt: f32) {
        for (i, drop) in self.drops.iter_mut().enumerate() {
            let Some((start, from, to)) = *drop else {
                continue;
            };
            let Some(p) = progress(now_s, start, 0.5) else {
                continue;
            };
            let y = from + (to - from) * ease(EaseKind::ExpoOut, p);
            match i {
                0 => self.difficulty.y = y,
                1 => self.small.y = y,
                _ => self.title.y = y,
            }
            if p >= 1.0 {
                *drop = None;
            }
        }
        if self.speed_tween_s.is_none() && now_s >= self.cycle_s + self.timer_s {
            self.speed_tween_s = Some(now_s);
            self.moving = self.moving || self.auto_scroll;
        }
        if self.moving {
            let speed = match self.speed_tween_s {
                Some(start) => {
                    self.base_speed
                        * ease(EaseKind::QuadIn, progress(now_s, start, 0.7).unwrap_or(0.0))
                }
                None => self.base_speed,
            };
            let step = speed * 60.0 * dt;
            self.title += step;
            self.difficulty += step;
            self.small += step;
            if self.title.x + self.title_width < 100.0 {
                self.start_cycle(now_s, 3.0, true);
            }
        }
    }
}

pub(super) struct RankText {
    start_s: f32,
    rows: Vec<(Entity, usize, i32)>,
    column: Vec<(Entity, i32)>,
    scroll_size: [f32; 2],
    text_size: [f32; 2],
}

/// Places the title glyphs: rotated around the title's centre, cut left of the mask in the
/// title's own (unrotated) space like the original clip rectangle.
pub(super) fn draw_title(state: &ScreenState, q: &mut ResultsQueries) {
    let m = &state.marquee;
    let visible = state.now_s >= 10.0 / 24.0;
    let [gw, gh] = GLYPH_SIZE;
    let origin = Vec2::new(m.title.x + m.title_width * 0.5, m.title.y + gh * 0.5);
    let clip = (TITLE_MASK_X - m.title.x).max(0.0);
    let (sin, cos) = TITLE_ANGLE_DEG.to_radians().sin_cos();
    for &(entity, cell, local_x) in &state.title_glyphs {
        let Ok((mut sprite, mut tf, mut vis)) = q.free.get_mut(entity) else {
            continue;
        };
        let cut = (clip - local_x).clamp(0.0, gw);
        if !visible || cut >= gw {
            *vis = Visibility::Hidden;
            continue;
        }
        let col = (cell % FONT_COLUMNS) as f32;
        let row = (cell / FONT_COLUMNS) as f32;
        sprite.rect = Some(Rect::new(
            col * gw + cut,
            row * gh,
            col * gw + gw,
            row * gh + gh,
        ));
        let local = Vec2::new(local_x + cut + (gw - cut) * 0.5, gh * 0.5)
            - Vec2::new(m.title_width * 0.5, gh * 0.5);
        let screen =
            origin + Vec2::new(local.x * cos - local.y * sin, local.x * sin + local.y * cos);
        tf.translation = flixel_to_bevy_tl(screen.x, screen.y, tf.translation.z);
        tf.rotation = Quat::from_rotation_z(-TITLE_ANGLE_DEG.to_radians());
        *vis = Visibility::Visible;
    }
}

pub(super) fn spawn_rank_text(
    commands: &mut Commands,
    assets: &ResultsAssets,
    rank: ClearRank,
    now_s: f32,
) -> Option<RankText> {
    let (scroll_rel, text_rel) = data::rank_text_images(rank);
    let scroll_size = assets
        .mods
        .resolve_file(scroll_rel)
        .and_then(|p| png_size(&p))?;
    let text_size = assets
        .mods
        .resolve_file(text_rel)
        .and_then(|p| png_size(&p))?;
    let scroll = load_plain(assets, scroll_rel);
    let text = load_plain(assets, text_rel);
    let mut rows = Vec::new();
    for row in 0..SCROLL_ROWS {
        for k in -2..=2 {
            let entity = commands
                .spawn((
                    Sprite::from_image(scroll.clone()),
                    Transform::from_xyz(0.0, 0.0, 0.5 + row as f32 * 0.001),
                    Visibility::Hidden,
                    ResultsFree,
                    ResultsEntity,
                ))
                .id();
            rows.push((entity, row, k));
        }
    }
    let column = (-1..=2)
        .map(|k| {
            let entity = commands
                .spawn((
                    Sprite::from_image(text.clone()),
                    Transform::from_xyz(0.0, 0.0, z_of(990)),
                    Visibility::Hidden,
                    ResultsFree,
                    ResultsEntity,
                ))
                .id();
            (entity, k)
        })
        .collect();
    Some(RankText {
        start_s: now_s,
        rows,
        column,
        scroll_size,
        text_size,
    })
}

pub(super) fn draw_rank_text(state: &ScreenState, q: &mut ResultsQueries) {
    let Some(rank) = &state.rank_text else {
        return;
    };
    let t = state.now_s - rank.start_s;
    // Rows scroll sideways on a camera turned around the screen's top-left corner.
    let period = rank.scroll_size[0] + SCROLL_SPACING;
    let (sin, cos) = SCROLL_ANGLE_DEG.to_radians().sin_cos();
    for &(entity, row, k) in &rank.rows {
        let Ok((_, mut tf, mut vis)) = q.free.get_mut(entity) else {
            continue;
        };
        let speed = if row % 2 == 0 { -7.0 } else { 7.0 };
        let x = (SCREEN_WIDTH * 0.5 - 320.0 + speed * t).rem_euclid(period) + k as f32 * period;
        let y = 50.0 + 135.0 * row as f32 / 2.0 + 10.0;
        let c = Vec2::new(x + rank.scroll_size[0] * 0.5, y + rank.scroll_size[1] * 0.5);
        let r = Vec2::new(c.x * cos - c.y * sin, c.x * sin + c.y * cos);
        tf.translation = flixel_to_bevy_tl(r.x, r.y, tf.translation.z);
        tf.rotation = Quat::from_rotation_z(-SCROLL_ANGLE_DEG.to_radians());
        *vis = Visibility::Visible;
    }
    // The column flickers in, then scrolls up.
    let shown = t >= 6.0 / 24.0 || ((t / (2.0 / 24.0)).floor() as i32) % 2 == 0;
    let period = rank.text_size[1] + VERTICAL_SPACING;
    let y0 = (100.0 - 80.0 * (t - 30.0 / 24.0).max(0.0)).rem_euclid(period);
    for &(entity, k) in &rank.column {
        let Ok((_, mut tf, mut vis)) = q.free.get_mut(entity) else {
            continue;
        };
        let y = y0 + k as f32 * period;
        tf.translation = flixel_to_bevy_tl(
            SCREEN_WIDTH - 44.0 + rank.text_size[0] * 0.5,
            y + rank.text_size[1] * 0.5,
            tf.translation.z,
        );
        *vis = if shown {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
}
