use crate::play::types::SongEventData;
use crate::utils::conductor::Conductor;
use crate::utils::easing::EaseKind;

const INTEGRATE_SLICES: usize = 64;
const NORMAL_VELOCITY_RANGE: f64 = 0.0001;

#[derive(Debug, Clone)]
pub struct ScrollVelocitySegment {
    pub time_ms: f64,
    pub from: f64,
    pub to: f64,
    pub duration_ms: f64,
    pub ease: Option<EaseKind>,
    pub set_start: bool,
    pub jump_ms: f64,
}

#[derive(Debug, Clone)]
pub struct ScrollVelocityTimeline {
    pub segments: Vec<ScrollVelocitySegment>,
    raw_starts: Vec<f64>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ScrollLagState {
    pub stretch_start: f64,
    pub lag_pixels: f64,
    pub lag_previous: f64,
    pub lag_song_time: f64,
}

fn target_matches_strumline(target: &str, strumline: &str) -> bool {
    let norm = target.trim().to_ascii_lowercase();
    match norm.as_str() {
        "" | "both" | "all" => true,
        "player" | "ply" | "bf" | "boyfriend" | "p1" | "0" => strumline == "player",
        "opponent" | "opp" | "dad" | "p2" | "1" => strumline == "opponent",
        _ => norm == strumline,
    }
}

impl ScrollVelocityTimeline {
    /// Builds a variable scroll-velocity timeline from `"ScrollVelocity"` song events for one strumline.
    pub fn from_events(
        events: &[SongEventData],
        strumline: &str,
        conductor: &Conductor,
    ) -> Option<Self> {
        let mut sv_events: Vec<&SongEventData> = events
            .iter()
            .filter(|e| {
                e.kind == "ScrollVelocity"
                    && target_matches_strumline(&e.strumline_target, strumline)
            })
            .collect();
        if sv_events.is_empty() {
            return None;
        }
        sv_events.sort_by(|a, b| a.time_ms.total_cmp(&b.time_ms));

        let mut timeline = Self {
            segments: vec![ScrollVelocitySegment {
                time_ms: 0.0,
                from: 1.0,
                to: 1.0,
                duration_ms: 0.0,
                ease: None,
                set_start: false,
                jump_ms: 0.0,
            }],
            raw_starts: vec![0.0],
        };

        for event in sv_events {
            let time_ms = event.time_ms.max(0.0);
            let cur_vel = timeline.velocity_at(time_ms);
            let jump_ms = event.jump_ms.unwrap_or(0.0);
            let velocity = event.scroll_velocity.unwrap_or(cur_vel);
            let from = if event.use_start {
                event.start_velocity.unwrap_or(cur_vel)
            } else {
                cur_vel
            };

            let is_instant = event.ease.eq_ignore_ascii_case("INSTANT");
            let ease_fn = if is_instant {
                None
            } else {
                EaseKind::from_name(&event.ease, &event.ease_dir).or(Some(EaseKind::Linear))
            };

            let duration_ms = if is_instant || ease_fn.is_none() {
                0.0
            } else if event.duration_s > 0.0 {
                event.duration_s * 1000.0
            } else if let Some(steps) = event.duration_steps.filter(|s| *s > 0.0) {
                let step = conductor.get_time_in_steps(time_ms);
                (conductor.get_step_time_in_ms(step + steps) - conductor.get_step_time_in_ms(step))
                    .max(0.0)
            } else {
                0.0
            };

            let prev = &timeline.segments[timeline.segments.len() - 1];
            let prev_start = timeline.raw_starts[timeline.raw_starts.len() - 1];
            let next_start = prev_start + integrate(prev, prev.time_ms, time_ms) + jump_ms;

            timeline.segments.push(ScrollVelocitySegment {
                time_ms,
                from,
                to: velocity,
                duration_ms,
                ease: if duration_ms > 0.0 { ease_fn } else { None },
                set_start: event.use_start && duration_ms > 0.0,
                jump_ms,
            });
            timeline.raw_starts.push(next_start);
        }

        if timeline.segments.len() <= 1 {
            return None;
        }
        Some(timeline)
    }

    pub fn has_events(&self) -> bool {
        self.segments.len() > 1
    }

    /// Instantaneous scroll velocity multiplier `M(t)` at `time_ms`.
    pub fn velocity_at(&self, time_ms: f64) -> f64 {
        if !time_ms.is_finite() || time_ms < 0.0 || self.segments.is_empty() {
            return 1.0;
        }
        let idx = self.segment_index_at(time_ms);
        velocity_of(&self.segments[idx], time_ms)
    }

    /// Cumulative scroll position integral `P(t) = ∫ v(τ) dτ + Σ jumps` in equivalent `ms`.
    pub fn scroll_position_at(&self, time_ms: f64) -> f64 {
        if !time_ms.is_finite() {
            return 0.0;
        }
        if time_ms < 0.0 || self.segments.is_empty() {
            return time_ms;
        }
        let idx = self.segment_index_at(time_ms);
        let seg = &self.segments[idx];
        self.raw_starts[idx] + integrate(seg, seg.time_ms, time_ms)
    }

    /// Scroll distance in equivalent `ms` between `song_time_ms` and `target_time_ms` (`P(target) - P(song)`).
    pub fn distance_ms(&self, song_time_ms: f64, target_time_ms: f64) -> f64 {
        self.scroll_position_at(target_time_ms) - self.scroll_position_at(song_time_ms)
    }

    /// Backwards-compatible alias for [`Self::scroll_position_at`].
    pub fn visual_time(&self, time_ms: f64) -> f64 {
        self.scroll_position_at(time_ms)
    }

    /// Returns a conservative future timestamp horizon up to which notes could already be on-screen
    /// despite slow (`< 1x`), frozen (`0x`), negative (`< 0x`), or teleporting SV segments.
    pub fn visible_horizon_ms(&self, song_time_ms: f64, render_distance_ms: f64) -> f64 {
        let cur_pos = self.scroll_position_at(song_time_ms);
        let reach = render_distance_ms.abs().max(1.0) * 1.35;
        let mut horizon = song_time_ms + reach;

        let start_idx = self.segment_index_at(song_time_ms.max(0.0));
        for idx in start_idx..self.segments.len() {
            let seg = &self.segments[idx];
            if let Some(next_seg) = self.segments.get(idx + 1) {
                let p_a = self.scroll_position_at(seg.time_ms);
                let p_b = self.scroll_position_at(next_seg.time_ms);
                let lo = p_a.min(p_b);
                let hi = p_a.max(p_b);
                if lo <= cur_pos + reach && hi >= cur_pos - reach {
                    horizon = horizon.max(next_seg.time_ms);
                }
            } else {
                let ramp_end = (seg.time_ms + seg.duration_ms).max(song_time_ms);
                horizon = horizon.max(ramp_end);
                let p_ramp = self.scroll_position_at(ramp_end);
                let v_end = seg.to;
                if v_end.abs() > NORMAL_VELOCITY_RANGE {
                    let rem = if v_end > 0.0 {
                        (cur_pos + reach - p_ramp).max(0.0)
                    } else {
                        (p_ramp - (cur_pos - reach)).max(0.0)
                    };
                    let extra = (rem / v_end.abs()).min(render_distance_ms.abs() * 10.0);
                    horizon = horizon.max(ramp_end + extra);
                } else {
                    horizon = horizon.max(ramp_end + reach * 4.0);
                }
            }
        }
        horizon
    }

    fn segment_index_at(&self, time_ms: f64) -> usize {
        let mut low = 0usize;
        let mut high = self.segments.len().saturating_sub(1);
        while low < high {
            let mid = (low + high + 1) >> 1;
            if self.segments[mid].time_ms <= time_ms {
                low = mid;
            } else {
                high = mid - 1;
            }
        }
        low
    }
}

fn velocity_of(seg: &ScrollVelocitySegment, time_ms: f64) -> f64 {
    let Some(ease) = seg.ease else {
        return seg.to;
    };
    if seg.duration_ms <= 0.0 || time_ms >= seg.time_ms + seg.duration_ms {
        return seg.to;
    }
    if time_ms <= seg.time_ms {
        return seg.from;
    }
    seg.from + (seg.to - seg.from) * ease.eval((time_ms - seg.time_ms) / seg.duration_ms)
}

fn integrate(seg: &ScrollVelocitySegment, from: f64, to: f64) -> f64 {
    if to <= from {
        return 0.0;
    }
    if seg.ease.is_none() || seg.duration_ms <= 0.0 {
        return seg.to * (to - from);
    }
    let ease_end = to.min(seg.time_ms + seg.duration_ms);
    let mut total = 0.0;
    if ease_end > from {
        let slice = (ease_end - from) / INTEGRATE_SLICES as f64;
        for i in 0..INTEGRATE_SLICES {
            total += velocity_of(seg, from + slice * (i as f64 + 0.5)) * slice;
        }
    }
    if to > ease_end {
        total += seg.to * (to - ease_end.max(from));
    }
    total
}
