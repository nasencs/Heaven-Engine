//! Drawing every frame: camera, props and icons; and closing the scene.

use super::*;

impl Scene {
    pub(super) fn draw(&mut self, dt_s: f32, veil: &mut CharSelectVeil, q: &mut SceneQueries) {
        let exit_s = match self.phase {
            Phase::Exiting(s) => Some(s),
            _ => None,
        };
        let pose = pose(self.open_s, exit_s);
        let camera = self.move_camera(&pose, exit_s.is_some(), dt_s);
        *veil = CharSelectVeil {
            covered: false,
            fade: pose.fade,
            gradient: Some((pose.gradient_y, true)),
        };

        self.draw_props(&pose, camera, dt_s, q);
        for performer in &self.cast {
            if let Some(actor) = &performer.actor {
                if performer.alive {
                    actor.draw(&mut q.pieces, performer.pose(camera));
                } else {
                    actor.hide(&mut q.pieces);
                }
            }
        }
        self.draw_icons(&pose, exit_s.is_some(), dt_s, q);

        let Some(tag) = &self.nametag else {
            return;
        };
        if let Ok((_, mut tf, mut vis, fx)) = q.stills.get_mut(tag.entity) {
            tf.translation = flx(1008.0, 100.0 + pose.nametag_y, Z_NAMETAG);
            *vis = Visibility::Visible;
            let block = nametag_mosaic(self.open_s - tag.since_s, tag.size.x, tag.size.y);
            let wanted = block.map_or_else(MenuSpriteFx::default, |block_px| {
                MenuSpriteFx::default().with(SpriteFilter::Mosaic { block_px })
            });
            if let Some(mut fx) = fx
                && *fx != wanted
            {
                *fx = wanted;
            }
        }
    }

    /// Follows the selected slot a little once the intro is over.
    fn move_camera(&mut self, pose: &Pose, leaving: bool, dt_s: f32) -> [f32; 2] {
        if leaving {
            return [self.camera[0], self.camera[1] + pose.camera_y];
        }
        if self.open_s < 1.5 {
            self.camera = [0.0, 0.0];
            return [0.0, pose.camera_y];
        }
        let (col, row) = page_cell(self.selected);
        let target = [(col as f32 - 1.0) * 10.0, (row as f32 - 1.0) * 10.0];
        // `FlxCamera.follow(..., 0.01)` at 60 fps.
        let t = 1.0 - 0.99_f32.powf(dt_s * 60.0);
        for (at, target) in self.camera.iter_mut().zip(target) {
            *at += (target - *at) * t;
        }
        self.camera
    }

    fn draw_props(&mut self, pose: &Pose, camera: [f32; 2], dt_s: f32, q: &mut SceneQueries) {
        let target = self.cursor_target();
        let confirmed = matches!(self.phase, Phase::Confirmed(_))
            || matches!(self.phase, Phase::Exiting(_))
                && self.music.is_some_and(|m| m.pitch_s > 0.0);
        let Some(props) = &mut self.props else {
            return;
        };
        for (entity, [x, y], scroll) in &props.stills {
            if let Ok((_, mut tf, _, _)) = q.stills.get_mut(*entity) {
                let z = tf.translation.z;
                tf.translation = flx(x - camera[0] * scroll, y - camera[1] * scroll, z);
            }
        }
        let scrolled = |x: f32, y: f32, scroll: f32| {
            ActorPose::at(x - camera[0] * scroll, y - camera[1] * scroll)
        };
        let poses = [
            (&mut props.crowd, scrolled(28.0, 0.0, 0.3)),
            (&mut props.stage, scrolled(-2.0, 1.0, 1.0)),
            (
                &mut props.bar,
                ActorPose {
                    scale: [2.5, 1.0],
                    ..ActorPose::at(0.0, pose.bar_y)
                },
            ),
            (
                &mut props.speakers,
                ActorPose {
                    scale: [1.05, 1.05],
                    ..scrolled(-10.0, 0.0, 1.8)
                },
            ),
            (&mut props.text, ActorPose::at(0.0, pose.text_y)),
        ];
        for (actor, pose) in poses {
            let Some(actor) = actor else {
                continue;
            };
            actor.step(dt_s);
            actor.draw(&mut q.pieces, pose);
        }

        // The dark cursor chases the light one, which chases the main one.
        let [main, light, dark] = &mut self.cursor_at;
        for axis in 0..2 {
            main[axis] = smooth_lerp_precision(main[axis], target[axis], dt_s, 0.1);
            if (main[axis] - target[axis]).abs() < 1.0 {
                main[axis] = target[axis];
            }
            light[axis] = smooth_lerp_precision(light[axis], main[axis], dt_s, 0.202);
            dark[axis] = smooth_lerp_precision(dark[axis], target[axis], dt_s, 0.404);
        }
        // `0xFFFF00` to `0xFFCC00` and back, 0.2 s each way.
        let swing = 1.0 - ((self.open_s / 0.2).rem_euclid(2.0) - 1.0).abs();
        let colors = [
            Color::srgb(1.0, 1.0 - 0.2 * swing, 0.0),
            Color::srgb_u8(0x3E, 0xBB, 0xFF),
            Color::srgb_u8(0x3C, 0x74, 0xF7),
        ];
        for ((entity, at), color) in props.cursors.iter().zip(self.cursor_at).zip(colors) {
            if let Ok((mut sprite, mut tf, mut vis, _)) = q.stills.get_mut(*entity) {
                sprite.color = color.with_alpha(pose.cursor_alpha);
                let z = tf.translation.z;
                tf.translation = flx(at[0], at[1], z);
                *vis = if confirmed || pose.cursor_alpha <= 0.0 {
                    Visibility::Hidden
                } else {
                    Visibility::Visible
                };
            }
        }
        let [x, y] = self.cursor_at[0];
        let over = ActorPose {
            alpha: pose.cursor_alpha,
            ..ActorPose::at(x - 2.0, y - 4.0)
        };
        if let Some(actor) = &mut props.confirm {
            actor.step(dt_s);
            if confirmed {
                actor.draw(&mut q.pieces, over);
            } else {
                actor.hide(&mut q.pieces);
            }
        }
        if let Some(actor) = &mut props.denied {
            if self.denied {
                self.denied = !actor.step(dt_s);
                actor.draw(&mut q.pieces, over);
            } else {
                actor.hide(&mut q.pieces);
            }
        }
    }

    fn draw_icons(&mut self, pose: &Pose, leaving: bool, dt_s: f32, q: &mut SceneQueries) {
        let page_y = page_scroll_y(self.selected);
        let settled = self.icons_settled || self.open_s >= 1.0;
        let scroll_y = match self.icons_y {
            Some(y) if settled && !leaving => smooth_lerp_precision(y, page_y, dt_s, 0.1),
            Some(y) if leaving => y,
            _ => page_y,
        };
        self.icons_y = Some(scroll_y);
        let intro_y = if settled && !leaving {
            0.0
        } else {
            pose.icons_y
        };
        let selected = self.selected;
        for icon in &mut self.icons {
            icon.actor.step(dt_s);
            if icon.actor.playback.finished && icon.actor.playback.clip == "confirm" {
                icon.actor.play("confirm-hold");
            }
            let [x, y] = icon_pos(icon.slot);
            let y = y + scroll_y + intro_y;
            let mut at = if icon.is_lock {
                ActorPose::at(x - 230.0, y - 110.0)
            } else {
                // `setGraphicSize(128, 128)` leaves the frame centred on a 128 px box.
                let [w, h] = icon.actor.sheet.size();
                ActorPose {
                    scale: [2.0; 2],
                    ..ActorPose::at(
                        x + 64.0 - w * 0.5 + icon.offsets[0],
                        y + 64.0 - h * 0.5 + icon.offsets[1],
                    )
                }
            };
            at.alpha = icon_alpha(icon.slot, selected);
            if !icon.is_lock && icon.slot == selected {
                at.scale = [2.6; 2];
                if let Some(bop_s) = &mut icon.bop_s {
                    *bop_s += dt_s;
                    let grow = self.icon_bop.get((*bop_s * 24.0) as usize);
                    let [dx, dy] = grow.copied().unwrap_or_default();
                    at.scale = [2.6 + dx, 2.6 + dy];
                }
                for (offset, actor) in &mut self.halo {
                    actor.playback = icon.actor.playback.clone();
                    let mut under = at;
                    under.pos[0] += offset[0];
                    under.pos[1] += offset[1];
                    actor.draw(&mut q.pieces, under);
                }
            }
            icon.actor.draw(&mut q.pieces, at);
        }
    }

    pub(super) fn close(
        mut self,
        commands: &mut Commands,
        owned: &Query<Entity, With<CharSelectEntity>>,
    ) {
        if let Some(video) = self.video.take() {
            video.stop(commands);
        }
        for entity in owned {
            commands.entity(entity).despawn();
        }
    }
}
