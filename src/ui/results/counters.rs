//! The animated numbers: score digits, the tallies and the percentages.

use super::*;

const SCROLL_SFX: &str = "ui/main-menu/scroll-menu.ogg";
const CONFIRM_SFX: &str = "ui/main-menu/confirm-menu.ogg";

pub(super) struct ScoreDigit {
    pub(super) entity: Entity,
    pub(super) digit: u8,
    pub(super) glow: bool,
    pub(super) started: bool,
    pub(super) replayed: bool,
    pub(super) final_digit: u8,
    pub(super) start_s: Option<f32>,
    pub(super) ticks: u32,
    pub(super) tween_start_s: Option<f32>,
    pub(super) final_delay_s: f32,
    pub(super) replay_at_s: Option<f32>,
}

pub(super) struct TallyCounter {
    pub(super) needed: u32,
    pub(super) show_s: f32,
    pub(super) digits: Vec<Entity>,
}

pub(super) struct PercentCounter {
    pub(super) small: bool,
    pub(super) pos: [f32; 2],
    pub(super) number: u32,
    pub(super) text: Entity,
    /// Digit sprites and whether each uses the right-hand variant.
    pub(super) digits: Vec<(Entity, bool)>,
    pub(super) color: Color,
    pub(super) visible: bool,
}

pub(super) const SCORE_ANIMS: [(&str, &str); 12] = [
    ("0", "ZERO DIGITAL"),
    ("1", "ONE DIGITAL"),
    ("2", "TWO DIGITAL"),
    ("3", "THREE DIGITAL"),
    ("4", "FOUR DIGITAL"),
    ("5", "FIVE DIGITAL"),
    ("6", "SIX DIGITAL"),
    ("7", "SEVEN DIGITAL"),
    ("8", "EIGHT DIGITAL"),
    ("9", "NINE DIGITAL"),
    ("10", "DISABLED"),
    ("gone", "GONE"),
];

pub(super) const TALLY_ANIMS: [(&str, &str); 10] = [
    ("0", "0 small"),
    ("1", "1 small"),
    ("2", "2 small"),
    ("3", "3 small"),
    ("4", "4 small"),
    ("5", "5 small"),
    ("6", "6 small"),
    ("7", "7 small"),
    ("8", "8 small"),
    ("9", "9 small"),
];

const PERCENT_ANIMS: [(&str, &str); 10] = [
    ("0", "number 0 0"),
    ("1", "number 1 0"),
    ("2", "number 2 0"),
    ("3", "number 3 0"),
    ("4", "number 4 0"),
    ("5", "number 5 0"),
    ("6", "number 6 0"),
    ("7", "number 7 0"),
    ("8", "number 8 0"),
    ("9", "number 9 0"),
];

const DIGIT_NAMES: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];

pub(super) fn digits_of(mut n: u64) -> Vec<u8> {
    let mut out = Vec::new();
    while n > 0 {
        out.push((n % 10) as u8);
        n /= 10;
    }
    if out.is_empty() {
        out.push(0);
    }
    out.reverse();
    out
}

/// Score digits right-aligned in `count` slots; `None` slots stay blank. The number is capped
/// at what `count` digits hold.
pub(crate) fn score_slots(score: i64, count: usize) -> Vec<Option<u8>> {
    let cap = 10_u64.saturating_pow(count as u32).saturating_sub(1);
    let score = u64::try_from(score.max(0)).unwrap_or(0).min(cap);
    let mut slots = vec![None; count];
    if score == 0 {
        return slots;
    }
    for (slot, digit) in slots
        .iter_mut()
        .rev()
        .zip(digits_of(score).into_iter().rev())
    {
        *slot = Some(digit);
    }
    slots
}

/// Positions of a clear percent counter's digits relative to the counter.
pub(crate) fn percent_digit_offsets(count: usize, small: bool) -> Vec<[f32; 2]> {
    let shift: f32 = match count {
        1 => 1.0,
        3 => -1.0,
        _ => 0.0,
    };
    let size = if small { 32.0 } else { 72.0 };
    let rise = if small { -4.0 } else { 0.0 };
    (0..count)
        .map(|i| {
            let k = i as f32 + shift;
            [
                k * size + if small { -24.0 } else { 0.0 },
                k * rise + if small { 0.0 } else { 72.0 },
            ]
        })
        .collect()
}

fn set_score_digit(digit: &mut ScoreDigit, value: u8, ctrl: &mut AnimationController) {
    let name = value.to_string();
    if ctrl.current_name() != Some(name.as_str()) {
        if digit.glow {
            ctrl.play(&name, true, false, 0);
            digit.glow = false;
        } else {
            ctrl.play(&name, true, false, 4);
        }
    }
    digit.digit = value;
}

pub(super) fn step_score(state: &mut ScreenState, q: &mut ResultsQueries) {
    let now = state.now_s;
    for digit in &mut state.score_digits {
        let Some(start) = digit.start_s else {
            continue;
        };
        if now < start {
            continue;
        }
        let Ok((_, mut ctrl, _)) = q.sparrows.get_mut(digit.entity) else {
            continue;
        };
        if !digit.started {
            digit.started = true;
            let name = digit.digit.to_string();
            ctrl.play(&name, true, false, 0);
        }
        // 41 one-frame steps through the digits, then an eased count to the final digit.
        while digit.ticks < 41 && now >= start + (digit.ticks + 1) as f32 / 24.0 {
            digit.ticks += 1;
            let next = if digit.digit >= 9 { 0 } else { digit.digit + 1 };
            set_score_digit(digit, next, &mut ctrl);
            if digit.ticks == 41 {
                digit.tween_start_s = Some(start + 41.0 / 24.0);
            }
        }
        if let Some(tween) = digit.tween_start_s
            && digit.replay_at_s.is_none()
        {
            let p = progress(now, tween, 23.0 / 24.0).unwrap_or(0.0);
            let value = (f32::from(digit.final_digit.min(9)) * ease(EaseKind::QuadOut, p)).floor();
            set_score_digit(digit, value as u8, &mut ctrl);
            if p >= 1.0 {
                digit.replay_at_s = Some(tween + 23.0 / 24.0 + digit.final_delay_s);
            }
        }
        if let Some(at) = digit.replay_at_s
            && !digit.replayed
            && now >= at
        {
            digit.replayed = true;
            let name = digit.digit.to_string();
            ctrl.play(&name, true, false, 0);
        }
    }
}

pub(super) fn step_tallies(state: &mut ScreenState, q: &mut ResultsQueries) {
    let now = state.now_s;
    for tally in &state.tallies {
        let shown = progress(now, tally.show_s, 0.5)
            .map(|p| (tally.needed as f32 * ease(EaseKind::QuartOut, p)).round() as u64);
        let digits = shown.map(digits_of).unwrap_or_default();
        for (i, &entity) in tally.digits.iter().enumerate() {
            let Ok((_, mut ctrl, mut vis)) = q.sparrows.get_mut(entity) else {
                continue;
            };
            match digits.get(i) {
                Some(&d) => {
                    ctrl.play(DIGIT_NAMES[usize::from(d)], false, false, 0);
                    *vis = Visibility::Visible;
                }
                None => *vis = Visibility::Hidden,
            }
        }
    }
}

pub(super) fn spawn_percent(
    commands: &mut Commands,
    assets: &ResultsAssets,
    state: &ScreenState,
    small: bool,
) -> Option<PercentCounter> {
    state.percent_sheets.as_ref()?;
    let rel = if small {
        "ui/results/clear-percent/percent-small.png"
    } else {
        "ui/results/clear-percent/percent.png"
    };
    let (text, _) = spawn_image(commands, assets, rel, [0.0, 0.0], z_of(450), true);
    Some(PercentCounter {
        small,
        pos: [SCREEN_WIDTH * 0.5 + 190.0, SCREEN_HEIGHT * 0.5 - 70.0],
        number: state.clear_target.saturating_sub(36),
        text,
        digits: Vec::new(),
        color: Color::WHITE,
        visible: true,
    })
}

pub(super) fn step_big_percent(
    state: &mut ScreenState,
    commands: &mut Commands,
    assets: &ResultsAssets,
    q: &mut ResultsQueries,
) {
    let now = state.now_s;
    let Some(start) = state
        .fired
        .contains(&Cue::Score)
        .then(|| cue_time(Cue::Score, state.timing))
    else {
        return;
    };
    let from = state.clear_target.saturating_sub(36);
    let target = state.clear_target;
    let count_s = 58.0 / 24.0;
    let p = progress(now, start, count_s).unwrap_or(0.0);
    let number =
        (from as f32 + (target as f32 - from as f32) * ease(EaseKind::QuartOut, p)).round() as u32;
    if number != state.big_percent_last && !state.big_percent_done {
        state.big_percent_last = number;
        play_menu_sfx(
            commands,
            &assets.mods,
            &assets.asset_server,
            SCROLL_SFX,
            1.0,
        );
    }
    let end = start + count_s;
    if p >= 1.0 && !state.big_percent_done {
        state.big_percent_done = true;
        play_menu_sfx(
            commands,
            &assets.mods,
            &assets.asset_server,
            CONFIRM_SFX,
            1.0,
        );
    }
    let alpha = 1.0
        - ease(
            EaseKind::QuartOut,
            progress(now, end + 0.75, 0.5).unwrap_or(0.0),
        );
    let flashing = (end..end + 0.4).contains(&now);
    let Some(sheets) = state.percent_sheets.as_ref() else {
        return;
    };
    let Some(counter) = state.big_percent.as_mut() else {
        return;
    };
    counter.number = if p >= 1.0 { target } else { number };
    counter.visible = alpha > 0.0;
    counter.color = if flashing {
        FLASH_WHITE
    } else {
        Color::srgba(1.0, 1.0, 1.0, alpha)
    };
    draw_percent(commands, counter, sheets, q, None, z_of(450));
}

pub(super) fn draw_percent(
    commands: &mut Commands,
    counter: &mut PercentCounter,
    sheets: &[SparrowSheet; 3],
    q: &mut ResultsQueries,
    clip: Option<f32>,
    z: f32,
) {
    let digits = digits_of(u64::from(counter.number));
    let offsets = percent_digit_offsets(digits.len(), counter.small);
    let vis = if counter.visible {
        Visibility::Visible
    } else {
        Visibility::Hidden
    };
    for (i, (&d, off)) in digits.iter().zip(offsets).enumerate() {
        let top_left = [counter.pos[0] + off[0], counter.pos[1] + off[1]];
        if i >= counter.digits.len() {
            // The left/right variant is chosen when a digit first appears.
            let right = if digits.len() == 3 { i + 1 >= 2 } else { true };
            let sheet = if counter.small {
                &sheets[2]
            } else if right {
                &sheets[1]
            } else {
                &sheets[0]
            };
            let entity = spawn_sparrow_playing(
                commands,
                sheet,
                &PERCENT_ANIMS,
                Some(DIGIT_NAMES[usize::from(d)]),
                top_left,
                z + i as f32 * 0.0001,
            );
            commands.entity(entity).insert((
                vis,
                FlxSparrow {
                    color: counter.color,
                    clip_left_x: clip,
                    ..sheet.placement(top_left, z + i as f32 * 0.0001)
                },
            ));
            counter.digits.push((entity, right));
            continue;
        }
        let Some(&(entity, _)) = counter.digits.get(i) else {
            continue;
        };
        if let Ok((mut flx, mut ctrl, mut v)) = q.sparrows.get_mut(entity) {
            flx.top_left = top_left;
            flx.color = counter.color;
            flx.clip_left_x = clip;
            ctrl.play(DIGIT_NAMES[usize::from(d)], false, false, 0);
            *v = vis;
        }
    }
    for &(entity, _) in counter.digits.iter().skip(digits.len()) {
        if let Ok((_, _, mut v)) = q.sparrows.get_mut(entity) {
            *v = Visibility::Hidden;
        }
    }
    if let Ok((mut img, mut v)) = q.images.get_mut(counter.text) {
        img.top_left = [
            counter.pos[0] + if counter.small { 40.0 } else { 0.0 },
            counter.pos[1],
        ];
        img.color = counter.color;
        img.clip_left_x = clip;
        *v = vis;
    }
}
