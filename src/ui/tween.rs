//! Flixel-style tweens for menu sprites placed with Flixel coordinates ([`FlxSparrow`],
//! [`FlxImage`]) and for [`SpriteTrail`]s, plus V-Slice Freeplay's exit movers.
//!
//! Like `FlxTween`, tweens of the same property all run: each frame they are applied in the
//! order they were added, so the newest one that has started wins.

// Nothing outside the tests builds these yet: the V-Slice Freeplay view will. `expect` fails
// the build once everything is in use.
#![cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "used by the V-Slice Freeplay view, not written yet"
    )
)]

use bevy::prelude::*;

use crate::ui::results::sprites::{FlxImage, FlxSparrow};
use crate::ui::trail::SpriteTrail;
use crate::utils::easing::EaseKind;

/// What a tween changes, in Flixel terms.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlxTweenProp {
    /// Left edge (`x`), screen pixels.
    X,
    /// Top edge (`y`), screen pixels.
    Y,
    /// Uniform scale ([`FlxSparrow`] only).
    Scale,
    Alpha,
}

/// One tween of a property towards `to`.
#[derive(Debug, Clone, PartialEq)]
pub struct FlxTween {
    pub prop: FlxTweenProp,
    pub to: f32,
    /// Start value; `None` takes the property's value when the tween starts.
    pub from: Option<f32>,
    pub duration_s: f32,
    pub delay_s: f32,
    pub ease: EaseKind,
    elapsed_s: f32,
}

impl FlxTween {
    pub fn to(prop: FlxTweenProp, to: f32, duration_s: f32) -> Self {
        Self {
            prop,
            to,
            from: None,
            duration_s,
            delay_s: 0.0,
            ease: EaseKind::Linear,
            elapsed_s: 0.0,
        }
    }

    pub fn ease(mut self, ease: EaseKind) -> Self {
        self.ease = ease;
        self
    }

    pub fn delay(mut self, delay_s: f32) -> Self {
        self.delay_s = delay_s;
        self
    }

    pub fn from(mut self, from: f32) -> Self {
        self.from = Some(from);
        self
    }

    /// Advances by `dt_s`; the value to apply now (`None` while waiting for the delay), and
    /// whether the tween is over. `current` is read when the tween starts.
    pub fn step(&mut self, dt_s: f32, current: f32) -> (Option<f32>, bool) {
        let before = self.elapsed_s;
        self.elapsed_s += dt_s.max(0.0);
        let active_s = self.elapsed_s - self.delay_s;
        if active_s < 0.0 {
            return (None, false);
        }
        if before <= self.delay_s && self.from.is_none() {
            self.from = Some(current);
        }
        let from = self.from.unwrap_or(current);
        let progress = if self.duration_s > 0.0 {
            (active_s / self.duration_s).min(1.0)
        } else {
            1.0
        };
        let eased = self.ease.eval(f64::from(progress)) as f32;
        (Some(from + (self.to - from) * eased), progress >= 1.0)
    }
}

/// The running tweens of an entity.
#[derive(Component, Debug, Clone, Default)]
pub struct FlxTweens(pub Vec<FlxTween>);

impl FlxTweens {
    pub fn add(&mut self, tween: FlxTween) {
        self.0.push(tween);
    }

    pub fn is_running(&self) -> bool {
        !self.0.is_empty()
    }
}

type Tweened<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut FlxTweens,
        Option<&'static mut FlxSparrow>,
        Option<&'static mut FlxImage>,
        Option<&'static mut SpriteTrail>,
    ),
>;

/// Steps every [`FlxTweens`] and writes the values to the sprite.
pub fn step_flx_tweens(time: Res<Time>, mut query: Tweened) {
    let dt = time.delta_secs();
    for (mut tweens, mut sparrow, mut image, mut trail) in &mut query {
        if tweens.0.is_empty() {
            continue;
        }
        let mut target = TweenTarget {
            sparrow: sparrow.as_deref_mut(),
            image: image.as_deref_mut(),
            trail: trail.as_deref_mut(),
        };
        tweens.0.retain_mut(|tween| {
            let current = target.get(tween.prop);
            let (value, done) = tween.step(dt, current.unwrap_or(0.0));
            if let Some(value) = value {
                target.set(tween.prop, value);
            }
            !done
        });
    }
}

struct TweenTarget<'a> {
    sparrow: Option<&'a mut FlxSparrow>,
    image: Option<&'a mut FlxImage>,
    trail: Option<&'a mut SpriteTrail>,
}

impl TweenTarget<'_> {
    fn get(&self, prop: FlxTweenProp) -> Option<f32> {
        if let Some(s) = self.sparrow.as_deref() {
            return Some(match prop {
                FlxTweenProp::X => s.top_left[0],
                FlxTweenProp::Y => s.top_left[1],
                FlxTweenProp::Scale => s.scale,
                FlxTweenProp::Alpha => s.color.alpha(),
            });
        }
        if let Some(i) = self.image.as_deref() {
            return match prop {
                FlxTweenProp::X => Some(i.top_left[0]),
                FlxTweenProp::Y => Some(i.top_left[1]),
                FlxTweenProp::Scale => None,
                FlxTweenProp::Alpha => Some(i.color.alpha()),
            };
        }
        match (prop, self.trail.as_deref()) {
            (FlxTweenProp::Alpha, Some(t)) => Some(t.alpha),
            _ => None,
        }
    }

    fn set(&mut self, prop: FlxTweenProp, value: f32) {
        if let Some(s) = self.sparrow.as_deref_mut() {
            match prop {
                FlxTweenProp::X => s.top_left[0] = value,
                FlxTweenProp::Y => s.top_left[1] = value,
                FlxTweenProp::Scale => s.scale = value,
                FlxTweenProp::Alpha => s.color.set_alpha(value.clamp(0.0, 1.0)),
            }
        } else if let Some(i) = self.image.as_deref_mut() {
            match prop {
                FlxTweenProp::X => i.top_left[0] = value,
                FlxTweenProp::Y => i.top_left[1] = value,
                FlxTweenProp::Scale => {}
                FlxTweenProp::Alpha => i.color.set_alpha(value.clamp(0.0, 1.0)),
            }
        } else if let (FlxTweenProp::Alpha, Some(t)) = (prop, self.trail.as_deref_mut()) {
            t.alpha = value.clamp(0.0, 1.0);
        }
    }
}

/// Where a sprite goes when Freeplay closes (V-Slice `exitMovers`). Unset coordinates keep
/// the sprite's own.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct ExitMover {
    pub x: Option<f32>,
    pub y: Option<f32>,
    /// Tween length (V-Slice `speed`, 0.2 s when unset).
    pub speed_s: f32,
    /// Extra time the exit waits for this sprite; V-Slice does not delay the tween itself.
    pub wait_s: f32,
}

impl Default for ExitMover {
    fn default() -> Self {
        Self {
            x: None,
            y: None,
            speed_s: 0.2,
            wait_s: 0.0,
        }
    }
}

/// How far a sprite moves down when Freeplay opens Character Select (V-Slice
/// `exitMoversCharSel`): `y` is added to its own.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct CharSelectExitMover {
    pub y: f32,
    pub speed_s: f32,
}

/// Starts the exit tweens of every [`ExitMover`] (`expoIn`) and returns how long the exit
/// takes: the longest `speed + wait`.
pub fn start_exit_movers<'a>(
    movers: impl IntoIterator<Item = (&'a ExitMover, &'a mut FlxTweens)>,
) -> f32 {
    let mut longest_s: f32 = 0.0;
    for (mover, tweens) in movers {
        for (prop, to) in [(FlxTweenProp::X, mover.x), (FlxTweenProp::Y, mover.y)] {
            if let Some(to) = to {
                tweens.add(FlxTween::to(prop, to, mover.speed_s).ease(EaseKind::ExpoIn));
            }
        }
        longest_s = longest_s.max(mover.speed_s + mover.wait_s);
    }
    longest_s
}

/// Starts the [`CharSelectExitMover`] tweens (`backIn`, `y` added to each sprite's own).
pub fn start_char_select_exit_movers<'a>(
    movers: impl IntoIterator<Item = (&'a CharSelectExitMover, f32, &'a mut FlxTweens)>,
) {
    for (mover, current_y, tweens) in movers {
        tweens.add(
            FlxTween::to(FlxTweenProp::Y, current_y + mover.y, mover.speed_s)
                .ease(EaseKind::BackIn),
        );
    }
}
