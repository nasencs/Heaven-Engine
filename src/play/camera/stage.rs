use crate::play::scene::PlayState;
use crate::play::types::LinearTween;
use crate::utils::constants::{
    CAMERA_DECAY_RATE, DEFAULT_CAMERA_ZOOM, SCREEN_HEIGHT, SCREEN_WIDTH,
};
use crate::utils::easing::EaseKind;

impl PlayState {
    pub fn reset_camera(&mut self, reset_zoom: bool, cancel_tweens: bool, snap: bool) {
        if cancel_tweens {
            self.cancel_all_camera_tweens();
            self.camera.follow_target = None;
        }
        if reset_zoom {
            self.camera.current_zoom = self.camera.stage_zoom;
            self.camera.hud_zoom = self.camera.default_hud_zoom;
        }
        if snap {
            self.camera.bop_multiplier = 1.0;
        }
        self.camera.target_offset = [0.0, 0.0];
    }

    /// Puts the camera where a song starts: on the stage's first focus point, then on what the
    /// chart's camera events at or before 0 ms ask for, without easing.
    pub fn snap_camera_to_song_start(&mut self) {
        if let Some(pt) = self.camera.focus_points[1]
            .or(self.camera.focus_points[2])
            .or(self.camera.focus_points[0])
        {
            // Only the point: the target stays whatever `reset_camera` left (none) unless a
            // camera event below sets one.
            self.camera.follow_point = pt;
        }
        let initial: Vec<_> = self
            .song_events
            .iter()
            .filter(|ev| {
                ev.time_ms <= 0.0 && matches!(ev.kind.as_str(), "FocusCamera" | "ZoomCamera")
            })
            .cloned()
            .collect();
        for ev in &initial {
            self.apply_due_song_event(ev);
        }
        if let Some(target) = self.camera.follow_target {
            self.camera.follow_point = target;
        }
    }

    /// Sets the camera follow target directly so the normal follow lerp moves toward it.
    pub fn set_camera_follow_target(&mut self, x: f64, y: f64) {
        if !x.is_finite() || !y.is_finite() {
            return;
        }
        self.cancel_camera_follow_tween();
        self.camera.follow_target = Some([x, y]);
    }

    /// Returns the active camera follow target, or the current follow point when none is set.
    pub fn camera_follow_target_or_point(&self) -> [f64; 2] {
        self.camera
            .follow_target
            .unwrap_or(self.camera.follow_point)
    }

    /// Sets Flixel-style `targetOffset`, added to the follow target before the follow lerp.
    pub fn set_camera_target_offset(&mut self, x: f64, y: f64) {
        if !x.is_finite() || !y.is_finite() {
            return;
        }
        if (x != 0.0 || y != 0.0)
            && self.camera.follow_target.is_none()
            && self.camera.follow_x_tween.is_none()
            && self.camera.follow_y_tween.is_none()
        {
            // Keep the current camera point anchored so the offset nudges around it and
            // returns cleanly when cleared, matching Flixel's cameraFollowPoint target.
            self.camera.follow_target = Some(self.camera.follow_point);
        }
        self.camera.target_offset = [x, y];
    }

    pub fn tween_camera_to_position(&mut self, x: f64, y: f64, duration_s: f64) {
        self.tween_camera_to_position_eased(x, y, duration_s, EaseKind::Linear);
    }

    pub fn tween_camera_to_position_eased(
        &mut self,
        x: f64,
        y: f64,
        duration_s: f64,
        ease: EaseKind,
    ) {
        self.cancel_camera_follow_tween();
        self.camera.follow_target = None;
        if duration_s <= 0.0 {
            self.camera.follow_point = [x, y];
            return;
        }
        self.camera.follow_x_tween = Some(LinearTween::eased(
            self.camera.follow_point[0],
            x,
            duration_s,
            ease,
        ));
        self.camera.follow_y_tween = Some(LinearTween::eased(
            self.camera.follow_point[1],
            y,
            duration_s,
            ease,
        ));
    }

    pub fn cancel_camera_follow_tween(&mut self) {
        self.camera.follow_x_tween = None;
        self.camera.follow_y_tween = None;
    }

    #[allow(dead_code)]
    pub fn tween_camera_zoom(&mut self, zoom: f64, duration_s: f64, direct: bool) {
        self.tween_camera_zoom_eased(zoom, duration_s, direct, Some(EaseKind::Linear));
    }

    pub fn tween_camera_zoom_eased(
        &mut self,
        zoom: f64,
        duration_s: f64,
        direct: bool,
        ease: Option<EaseKind>,
    ) {
        let target = zoom
            * if direct {
                DEFAULT_CAMERA_ZOOM
            } else {
                self.camera.stage_zoom
            };
        if !target.is_finite() || !duration_s.is_finite() || duration_s < 0.0 {
            return;
        }
        let Some(ease_kind) = ease else {
            self.cancel_camera_zoom_tween();
            self.camera.current_zoom = target;
            return;
        };
        self.cancel_camera_zoom_tween();
        if duration_s <= 0.0 {
            self.camera.current_zoom = target;
            return;
        }
        self.camera.zoom_tween = Some(LinearTween::eased(
            self.camera.current_zoom,
            target,
            duration_s,
            ease_kind,
        ));
    }

    pub fn cancel_camera_zoom_tween(&mut self) {
        self.camera.zoom_tween = None;
    }

    pub fn cancel_all_camera_tweens(&mut self) {
        self.cancel_camera_follow_tween();
        self.cancel_camera_zoom_tween();
    }

    #[allow(dead_code)]
    pub fn tween_scroll_speed(
        &mut self,
        speed: f64,
        duration_s: f64,
        apply_player: bool,
        apply_opponent: bool,
    ) {
        self.tween_scroll_speed_eased(
            speed,
            duration_s,
            Some(EaseKind::Linear),
            None,
            apply_player,
            apply_opponent,
        );
    }

    pub fn tween_scroll_speed_eased(
        &mut self,
        speed: f64,
        duration_s: f64,
        ease: Option<EaseKind>,
        start_scroll: Option<f64>,
        apply_player: bool,
        apply_opponent: bool,
    ) {
        self.scroll_speed_tweens
            .retain(|(is_p, _)| !((*is_p && apply_player) || (!*is_p && apply_opponent)));

        if let Some(start) = start_scroll {
            if apply_player {
                self.player_strumline.scroll_speed = start;
            }
            if apply_opponent {
                self.opponent_strumline.scroll_speed = start;
            }
        }

        let Some(ease_kind) = ease else {
            if apply_player {
                self.player_strumline.scroll_speed = speed;
            }
            if apply_opponent {
                self.opponent_strumline.scroll_speed = speed;
            }
            return;
        };

        if duration_s <= 0.0 {
            if apply_player {
                self.player_strumline.scroll_speed = speed;
            }
            if apply_opponent {
                self.opponent_strumline.scroll_speed = speed;
            }
            return;
        }
        if apply_player {
            self.scroll_speed_tweens.push((
                true,
                LinearTween::eased(
                    self.player_strumline.scroll_speed,
                    speed,
                    duration_s,
                    ease_kind,
                ),
            ));
        }
        if apply_opponent {
            self.scroll_speed_tweens.push((
                false,
                LinearTween::eased(
                    self.opponent_strumline.scroll_speed,
                    speed,
                    duration_s,
                    ease_kind,
                ),
            ));
        }
    }

    pub fn cancel_scroll_speed_tweens(&mut self) {
        self.scroll_speed_tweens.clear();
    }

    /// Camera movement: follow tweens or the follow lerp, the zoom tween, bop decay and
    /// shakes. The Game Over screen runs only this once scripts took the camera.
    pub fn advance_camera_motion(&mut self, elapsed_s: f64) {
        if let Some(mut tween) = self.camera.follow_x_tween {
            tween.elapsed_s += elapsed_s;
            self.camera.follow_point[0] = tween.value();
            self.camera.follow_x_tween = (!tween.finished()).then_some(tween);
        }
        if let Some(mut tween) = self.camera.follow_y_tween {
            tween.elapsed_s += elapsed_s;
            self.camera.follow_point[1] = tween.value();
            self.camera.follow_y_tween = (!tween.finished()).then_some(tween);
        }
        if self.camera.follow_x_tween.is_none()
            && self.camera.follow_y_tween.is_none()
            && let Some(target) = self.camera.follow_target
        {
            let lerp = 1.0 - 0.96_f64.powf(elapsed_s * 60.0);
            let target_x = target[0] + self.camera.target_offset[0];
            let target_y = target[1] + self.camera.target_offset[1];
            self.camera.follow_point[0] += (target_x - self.camera.follow_point[0]) * lerp;
            self.camera.follow_point[1] += (target_y - self.camera.follow_point[1]) * lerp;
        }

        if let Some(mut tween) = self.camera.zoom_tween {
            tween.elapsed_s += elapsed_s;
            self.camera.current_zoom = tween.value();
            self.camera.zoom_tween = (!tween.finished()).then_some(tween);
        }

        let decay_factor = CAMERA_DECAY_RATE.powf(elapsed_s * 60.0);
        self.camera.bop_multiplier = 1.0 + (self.camera.bop_multiplier - 1.0) * decay_factor;
        self.camera.hud_zoom = self.camera.default_hud_zoom
            + (self.camera.hud_zoom - self.camera.default_hud_zoom) * decay_factor;

        if self.camera.shake_timer_s > 0.0 {
            self.camera.shake_timer_s = (self.camera.shake_timer_s - elapsed_s).max(0.0);
            if self.camera.shake_timer_s == 0.0 {
                self.camera.shake_intensity = 0.0;
                self.camera.shake_offset = [0.0, 0.0];
            } else {
                let (rx, ry) = next_shake_pair(&mut self.camera.shake_seed);
                let amp = self.camera.shake_intensity.max(0.0);
                self.camera.shake_offset = [rx * amp * SCREEN_WIDTH, ry * amp * SCREEN_HEIGHT];
            }
        }
        if self.camera.hud_shake_timer_s > 0.0 {
            self.camera.hud_shake_timer_s = (self.camera.hud_shake_timer_s - elapsed_s).max(0.0);
            if self.camera.hud_shake_timer_s == 0.0 {
                self.camera.hud_shake_intensity = 0.0;
                self.camera.hud_shake_offset = [0.0, 0.0];
            } else {
                let (rx, ry) = next_shake_pair(&mut self.camera.shake_seed);
                let amp = self.camera.hud_shake_intensity.max(0.0);
                self.camera.hud_shake_offset = [rx * amp * SCREEN_WIDTH, ry * amp * SCREEN_HEIGHT];
            }
        }
    }

    /// Runs the camera flashes and fades. Flixel cameras keep running them while a substate
    /// is open, so the Game Over screen calls this too: a flash fired at the moment of death
    /// fades out instead of covering the screen.
    pub fn advance_screen_effects(&mut self, elapsed_s: f64) {
        if self.camera.flash_timer_s > 0.0 {
            self.camera.flash_timer_s = (self.camera.flash_timer_s - elapsed_s).max(0.0);
        }
        if self.camera.hud_flash_timer_s > 0.0 {
            self.camera.hud_flash_timer_s = (self.camera.hud_flash_timer_s - elapsed_s).max(0.0);
        }
        if self.camera.fade_timer_s > 0.0 {
            self.camera.fade_timer_s = (self.camera.fade_timer_s - elapsed_s).max(0.0);
        }
        if self.camera.hud_fade_timer_s > 0.0 {
            self.camera.hud_fade_timer_s = (self.camera.hud_fade_timer_s - elapsed_s).max(0.0);
        }
        if self.camera.overlay_flash_timer_s > 0.0 {
            self.camera.overlay_flash_timer_s =
                (self.camera.overlay_flash_timer_s - elapsed_s).max(0.0);
        }
        if self.camera.overlay_fade_timer_s > 0.0 {
            self.camera.overlay_fade_timer_s =
                (self.camera.overlay_fade_timer_s - elapsed_s).max(0.0);
        }
    }

    pub fn advance_tweens(&mut self, elapsed_s: f64) {
        self.advance_camera_motion(elapsed_s);
        self.advance_screen_effects(elapsed_s);
        if let Some(mut tween) = self.hud_alpha_tween {
            tween.elapsed_s += elapsed_s;
            self.hud_alpha = tween.value().clamp(0.0, 1.0) as f32;
            self.hud_alpha_tween = (!tween.finished()).then_some(tween);
        }
        self.hud_element_alpha.update(elapsed_s);

        if !self.scroll_speed_tweens.is_empty() {
            let mut idx = 0;
            while idx < self.scroll_speed_tweens.len() {
                let (is_player, mut tween) = self.scroll_speed_tweens[idx];
                tween.elapsed_s += elapsed_s;
                let value = tween.value();
                if is_player {
                    self.player_strumline.scroll_speed = value;
                } else {
                    self.opponent_strumline.scroll_speed = value;
                }
                if tween.finished() {
                    self.scroll_speed_tweens.swap_remove(idx);
                } else {
                    self.scroll_speed_tweens[idx].1 = tween;
                    idx += 1;
                }
            }
        }
    }
}

fn next_shake_pair(seed: &mut u64) -> (f32, f32) {
    let mut step = || {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        let bits = ((*seed >> 40) as f32) / ((1_u32 << 24) as f32);
        bits * 2.0 - 1.0
    };
    (step(), step())
}
