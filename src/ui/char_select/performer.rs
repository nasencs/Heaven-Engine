//! A character on the stage (player or partner): its animations and how it enters, swaps and leaves.

use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Role {
    Player,
    Partner,
    /// The figure shown for a locked slot.
    Locked,
}

/// One figure on the stage. It keeps its entities after leaving, to come back at once.
pub(super) struct Performer {
    pub(super) id: String,
    pub(super) role: Role,
    pub(super) actor: Option<Actor>,
    /// On stage. A performer whose art is still loading appears when it is ready.
    pub(super) alive: bool,
    /// Clip to start with once the art is ready.
    pub(super) queued: &'static str,
    /// The partner's entrance or exit: whether it leaves, and its elapsed time.
    pub(super) slide: Option<(bool, f32)>,
    pub(super) dance_every: u32,
    pub(super) offsets: [f32; 2],
    /// Repeats `idle` without music (while an unlock waits).
    pub(super) loop_idle: bool,
}

impl Performer {
    /// Plays a clip; the exit is not interrupted unless forced (`playAnimation`).
    pub(super) fn play(&mut self, clip: &'static str, force: bool) {
        let Some(actor) = &mut self.actor else {
            self.queued = clip;
            return;
        };
        if !force && self.alive && actor.playback.clip == "slideOut" {
            return;
        }
        actor.play(clip);
    }

    pub(super) fn clip(&self) -> &str {
        self.actor.as_ref().map_or("", |a| &a.playback.clip)
    }

    /// Advances the clip and follows it with the next one (`onAnimationFinish`).
    pub(super) fn step(&mut self, dt_s: f32, beat: Option<u32>) {
        if !self.alive {
            return;
        }
        if let Some((_, elapsed_s)) = &mut self.slide {
            *elapsed_s += dt_s;
        }
        match self.slide {
            Some((true, elapsed_s)) if elapsed_s >= PARTNER_OUT_S => {
                self.slide = None;
                self.alive = false;
                return;
            }
            Some((false, elapsed_s)) if elapsed_s >= PARTNER_IN_S => self.slide = None,
            _ => {}
        }
        let Some(actor) = &mut self.actor else {
            return;
        };
        if actor.step(dt_s) {
            let ended = actor.playback.clip.clone();
            actor.play(&format!("{ended}-hold"));
            match ended.as_str() {
                "slideIn" => {
                    if !actor.play("slideInPoint") {
                        actor.play("idle");
                    }
                }
                "slideInPoint" | "locked" => {
                    actor.play("idle");
                }
                "unlock" if self.role != Role::Locked => {
                    actor.play("idle");
                }
                "unlock" | "slideOut" => self.alive = false,
                _ => {}
            }
        }
        let bops = beat.is_some_and(|b| b.is_multiple_of(self.dance_every.max(1)));
        if (bops || self.loop_idle) && actor.playback.clip == "idle" && actor.playback.finished {
            actor.play("idle");
        }
    }

    pub(super) fn pose(&self, camera: [f32; 2]) -> ActorPose {
        let size = self.actor.as_ref().map_or([0.0; 2], |a| a.sheet.size());
        let mut pose = ActorPose::at(self.offsets[0] - camera[0], self.offsets[1] - camera[1]);
        match self.slide {
            Some((true, t)) => {
                let p = tween(t, PARTNER_OUT_S, EaseKind::CubeOut);
                pose.alpha = 1.0 - p;
                pose.pos[1] -= size[1] * p;
            }
            Some((false, t)) => {
                let p = tween(t, PARTNER_IN_S, EaseKind::CubeOut);
                pose.alpha = p;
                pose.pos[0] -= size[0] * (1.0 - p);
            }
            None => {}
        }
        pose
    }
}

const PARTNER_OUT_S: f32 = 0.30;
const PARTNER_IN_S: f32 = 0.28;

/// V-Slice's `PlayerCharSelectData.getDefaultAnimations`.
pub(super) fn default_animations(role: Role) -> Vec<BaseAnimationData> {
    let list: &[(&str, &str, bool)] = match role {
        Role::Partner => &[
            ("idle", "idle", false),
            ("select", "confirm", true),
            ("deselect", "deselect", false),
        ],
        Role::Player => &[
            ("idle", "idle", false),
            ("unlock", "unlock", false),
            ("select", "select", false),
            ("deselect", "deselect", false),
            ("deselect-hold", "deselect loop start", false),
            ("slideOut", "slideout", false),
            ("slideIn", "slidein", false),
            ("slideInPoint", "slidein idle point", false),
        ],
        Role::Locked => &[
            ("idle", "idle", true),
            ("unlock", "unlock", false),
            ("locked", "cannot select", false),
            ("slideOut", "slideout", false),
            ("slideIn", "slidein", false),
        ],
    };
    labels(list)
}

pub(super) fn labels(list: &[(&str, &str, bool)]) -> Vec<BaseAnimationData> {
    list.iter()
        .map(|(name, prefix, looped)| BaseAnimationData {
            name: (*name).to_string(),
            prefix: (*prefix).to_string(),
            looped: *looped,
            ..Default::default()
        })
        .collect()
}
