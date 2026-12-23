use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use bevy::prelude::*;

use crate::animations::animate_atlas::AnimateAtlas;
use crate::animations::atlas_composite::{CompositeClip, CompositePiece, SymbolAnchor};
use crate::animations::{AnimationController, BaseAnimationData, Bopper};
use crate::play::notes::CharNoteSignal;
use crate::play::notes::data::{NoteDirection, NoteKindManager};
use crate::play::stage::schema::StageCharacterSlot;

use super::schema::{CharacterData, CharacterRole};

/// Child `AnimateAtlas` attached to a keyword-matched symbol instance inside a character atlas.
#[derive(Debug, Clone)]
pub struct SymbolAtlasAttachment {
    pub id: String,
    pub textures: Vec<(Handle<Image>, Handle<TextureAtlasLayout>)>,
    pub frames: Vec<Vec<CompositePiece>>,
    pub bounds_min: [f32; 2],
    pub bounds_size: [f32; 2],
    pub cur_frame: usize,
    pub offset: [f32; 2],
    pub angle_deg: f32,
    /// `char_attach_pose` scale, about the attachment's centre.
    pub scale: [f32; 2],
    pub flip_x: bool,
    pub alpha: f32,
    pub visible: bool,
    /// Hides what the placeholder symbol draws itself (V-Slice scripts hide it by hand).
    pub hide_placeholder: bool,
    pub per_clip_anchors: HashMap<String, Vec<Vec<SymbolAnchor>>>,
}

#[derive(Debug, Clone)]
pub struct SheetSource {
    pub asset_key: String,
    pub texture: Handle<Image>,
    pub layout: Handle<TextureAtlasLayout>,
    pub extra_layers: Vec<(Handle<Image>, Handle<TextureAtlasLayout>)>,
    pub frame_sizes: HashMap<usize, [f32; 2]>,
}

impl SheetSource {
    pub fn atlas_pair(
        &self,
        spritemap_idx: usize,
    ) -> (&Handle<Image>, &Handle<TextureAtlasLayout>) {
        if spritemap_idx == 0 {
            (&self.texture, &self.layout)
        } else if let Some((tex, layout)) = self.extra_layers.get(spritemap_idx - 1) {
            (tex, layout)
        } else {
            (&self.texture, &self.layout)
        }
    }
}

#[derive(Debug, Clone)]
pub enum ClipVisual {
    Sheet {
        source_idx: usize,
    },
    Composite {
        source_idx: usize,
        // Boxed: keeps `ClipVisual` small next to the `Sheet` variant.
        clip: Box<CompositeClip>,
        stage_matrix: Option<[f32; 6]>,
        atlas: Option<Arc<AnimateAtlas>>,
        indices: Option<Arc<HashMap<String, usize>>>,
        anim_data: Option<Box<BaseAnimationData>>,
    },
}

/// Configuration for a character afterimage trail (`FunkTrail` parity).
#[derive(Debug, Clone)]
pub struct CharacterTrailConfig {
    pub length: usize,
    pub delay_s: f64,
    pub alpha: f32,
    pub diff: f32,
    pub z_layer: f32,
}

/// Captured sheet-space pose for a single character trail ghost.
#[derive(Debug, Clone)]
pub struct CharacterTrailSample {
    pub source_idx: usize,
    pub frame_idx: usize,
    pub world_cx: f32,
    pub world_cy: f32,
    pub foff: [f32; 2],
    pub scale: [f32; 2],
    pub flip: [bool; 2],
    pub rot: f32,
}

/// Ring-buffer state driving character trail capture and fade falloff.
#[derive(Debug, Clone)]
pub struct CharacterTrailState {
    pub config: CharacterTrailConfig,
    pub elapsed_s: f64,
    pub samples: VecDeque<CharacterTrailSample>,
}

impl CharacterTrailState {
    pub fn new(config: CharacterTrailConfig) -> Self {
        Self {
            config,
            elapsed_s: 0.0,
            samples: VecDeque::new(),
        }
    }

    pub fn reset(&mut self) {
        self.elapsed_s = 0.0;
        self.samples.clear();
    }

    pub fn step_and_capture(&mut self, dt_s: f64, sample: CharacterTrailSample) -> bool {
        if self.config.length == 0 || dt_s <= 0.0 {
            return false;
        }
        self.elapsed_s += dt_s;
        let delay = self.config.delay_s.max(0.0);
        if self.elapsed_s < delay {
            return false;
        }
        self.elapsed_s = if delay > 0.0 {
            (self.elapsed_s - delay).min(delay)
        } else {
            0.0
        };
        self.samples.push_front(sample);
        self.samples.truncate(self.config.length);
        true
    }

    pub fn ghost_alpha(&self, index: usize, parent_alpha: f32) -> f32 {
        ((self.config.alpha - (index as f32) * self.config.diff) * parent_alpha).clamp(0.0, 1.0)
    }
}

/// Mirrors a primary character's animation and pose in a backing Z layer
/// (used by `-dark` overlays and script-driven character mirrors/reflections).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CharacterUnderlayConfig {
    pub parent_role: CharacterRole,
    pub offset: [f32; 2],
    pub flip_y: bool,
    pub fixed_alpha: Option<f32>,
}

/// World y (FNF pixels, y down, camera scroll excluded) of a character frame's top edge.
///
/// `frame_h` is the drawn frame's height (Sparrow frame or Animate clip bounds) and
/// `anim_off_y` the current animation's offset. A plain character subtracts the offset and
/// hangs its frame from the idle bottom. A `flip_y` underlay (reflection) is mirrored about
/// its anchor instead: the offset is added and the frame hangs downwards, so the reflection
/// follows the parent's pose rather than jumping with each animation's frame size.
#[allow(clippy::too_many_arguments)] // plain scalars of one formula; a struct would only rename them
pub(crate) fn char_frame_top_y(
    slot_y: f32,
    data_off_y: f32,
    scale_y: f32,
    anim_off_y: f32,
    idle_h: f32,
    frame_h: f32,
    mirror_y: bool,
) -> f32 {
    let base = slot_y + data_off_y * (1.0 + scale_y);
    if mirror_y {
        base + anim_off_y * scale_y - frame_h * scale_y
    } else {
        base - anim_off_y * scale_y - idle_h * scale_y
    }
}

/// Fallback offscreen render-target side length (px) when composite bounds are unavailable.
pub const COMPOSITE_RT_SIZE: u32 = 1600;
pub const COMPOSITE_RT_MIN_SIZE: u32 = 512;
pub const COMPOSITE_RT_MAX_SIZE: u32 = 2048;
const COMPOSITE_RT_PADDING: f32 = 128.0;

/// Computes clamped `[width, height]` for an offscreen composite `RenderTarget`,
/// falling back to `COMPOSITE_RT_SIZE` on any axis whose bounds are `<= 0.0` or non-finite.
pub(crate) fn compute_composite_rt_dimensions(
    ref_size: [f32; 2],
    max_clip_size: [f32; 2],
) -> [u32; 2] {
    let axis = |r: f32, c: f32| -> u32 {
        let r_ok = r.is_finite() && r > 0.0;
        let c_ok = c.is_finite() && c > 0.0;
        let extent = match (r_ok, c_ok) {
            (true, true) => r.max(2.0 * c - r),
            (true, false) => r,
            (false, true) => c,
            (false, false) => return COMPOSITE_RT_SIZE,
        };
        let padded = extent + COMPOSITE_RT_PADDING;
        if !padded.is_finite() || padded <= 0.0 {
            return COMPOSITE_RT_SIZE;
        }
        (padded.ceil() as u32).clamp(COMPOSITE_RT_MIN_SIZE, COMPOSITE_RT_MAX_SIZE)
    };
    [
        axis(ref_size[0], max_clip_size[0]),
        axis(ref_size[1], max_clip_size[1]),
    ]
}

#[derive(Component, Debug, Clone, Copy)]
pub struct CompositeRtCamera;

#[derive(Clone, Debug)]
pub struct CompositeRenderTarget {
    #[allow(dead_code)]
    // Retains a strong Handle<Image> for the offscreen RT independently of camera/quad entities.
    pub image: Handle<Image>,
    pub camera_entity: Entity,
    pub quad_entity: Entity,
    pub render_layer: usize,
}

impl CompositeRenderTarget {
    /// Despawns the offscreen RT camera and display quad entities.
    pub fn despawn(&self, commands: &mut Commands) {
        if self.camera_entity != Entity::PLACEHOLDER {
            commands.entity(self.camera_entity).despawn();
        }
        if self.quad_entity != Entity::PLACEHOLDER {
            commands.entity(self.quad_entity).despawn();
        }
    }
}

#[derive(Component)]
#[allow(dead_code)]
pub struct CharacterActor {
    pub id: String,
    pub role: CharacterRole,
    pub sing_role: CharacterRole,
    pub default_sing_suffix: String,
    pub slot: StageCharacterSlot,
    pub data: CharacterData,
    pub controller: AnimationController,
    pub bopper: Bopper,
    pub sources: Vec<SheetSource>,
    pub clips: HashMap<String, ClipVisual>,
    pub deferred_gameover_anims: Vec<BaseAnimationData>,
    pub idle_size: [f32; 2],
    pub facing_flip_x: bool,
    pub camera_focus_point: [f64; 2],
    pub hold_timer: f64,
    pub cur_no_anim: bool,
    pub cur_suffix: String,
    pub combo_counts: Vec<u32>,
    pub drop_counts: Vec<u32>,
    pub sampler_applied: bool,
    pub mod_tint: [f32; 4],
    pub mod_visible: bool,
    pub mod_z: Option<f32>,
    pub script_anim_override: bool,
    pub sheet_entity: Entity,
    pub piece_entities: Vec<Entity>,
    pub composite_rt: Option<CompositeRenderTarget>,
    pub trail: Option<CharacterTrailState>,
    pub trail_entities: Vec<Entity>,
    pub mirror_of: Option<CharacterUnderlayConfig>,
    pub attachments: Vec<SymbolAtlasAttachment>,
    pub symbol_frame_overrides: HashMap<String, usize>,
    pub symbol_overrides_dirty: bool,
}

impl CharacterActor {
    pub fn despawn_composite_rt(&self, commands: &mut Commands) {
        if let Some(ref rt) = self.composite_rt {
            rt.despawn(commands);
        }
    }

    /// Forces a named Animate atlas symbol to render at `frame`. Pass `frame < 0` to remove
    /// the override for that symbol and resume normal timeline playback.
    pub fn set_symbol_frame(&mut self, symbol: &str, frame: i32) {
        let key = symbol.trim();
        if key.is_empty() || key == "*" {
            self.clear_symbol_overrides();
            return;
        }
        if frame < 0 {
            if self.symbol_frame_overrides.remove(key).is_some() {
                self.symbol_overrides_dirty = true;
            }
        } else {
            let target = frame as usize;
            if self.symbol_frame_overrides.insert(key.to_string(), target) != Some(target) {
                self.symbol_overrides_dirty = true;
            }
        }
    }

    /// Clears all active Animate atlas symbol frame overrides.
    pub fn clear_symbol_overrides(&mut self) {
        if !self.symbol_frame_overrides.is_empty() {
            self.symbol_frame_overrides.clear();
            self.symbol_overrides_dirty = true;
        }
    }
    pub fn reset_character(&mut self) {
        self.sing_role = self.role;
        self.default_sing_suffix.clear();
        self.bopper.idle_suffix.clear();
        self.bopper.should_alternate = None;
        self.bopper.dance_every = self.data.dance_every;
        self.bopper.can_play_other_anims = true;
        self.hold_timer = 0.0;
        self.cur_no_anim = false;
        self.cur_suffix.clear();
        if let Some(trail) = &mut self.trail {
            trail.reset();
        }

        let start = self.data.starting_animation.clone();
        if start != "idle" && self.controller.has_animation(&start) {
            self.controller.play(&start, true, false, 0);
            if start.starts_with("danceRight") {
                self.bopper.has_danced = true;
            }
        } else {
            // Not `dance`: a reset replaces any special animation still running (a death
            // animation on retry), it does not wait for it to finish.
            self.bopper.dance(&mut self.controller, true);
        }
        self.recompute_camera_focus();
    }

    pub fn total_scale(&self) -> [f32; 2] {
        [
            self.data.scale[0] * self.slot.scale[0],
            self.data.scale[1] * self.slot.scale[1],
        ]
    }

    /// Computes dynamic offscreen `RenderTarget` dimensions `[width, height]` from
    /// composite clip bounds and `idle_size` scaled by `total_scale`, clamped to
    /// `[COMPOSITE_RT_MIN_SIZE, COMPOSITE_RT_MAX_SIZE]` with `COMPOSITE_RT_SIZE` fallback.
    pub fn composite_rt_size(&self) -> [u32; 2] {
        let raw_scale = self.total_scale();
        if !raw_scale[0].is_finite()
            || !raw_scale[1].is_finite()
            || raw_scale[0].abs() <= f32::EPSILON
            || raw_scale[1].abs() <= f32::EPSILON
        {
            return [COMPOSITE_RT_SIZE, COMPOSITE_RT_SIZE];
        }
        let scale = [raw_scale[0].abs(), raw_scale[1].abs()];
        let apply_sm = self.data.effective_atlas_settings().apply_stage_matrix;
        let mut max_clip = [0.0_f32, 0.0_f32];
        for vis in self.clips.values() {
            if let ClipVisual::Composite {
                clip, stage_matrix, ..
            } = vis
            {
                let mut bw = clip.bounds_size[0];
                let mut bh = clip.bounds_size[1];
                if apply_sm && let Some(sm) = stage_matrix {
                    bw *= sm[0].abs().max(0.01);
                    bh *= sm[3].abs().max(0.01);
                }
                if bw.is_finite() && bw > 0.0 {
                    max_clip[0] = max_clip[0].max(bw * scale[0]);
                }
                if bh.is_finite() && bh > 0.0 {
                    max_clip[1] = max_clip[1].max(bh * scale[1]);
                }
            }
        }
        let ref_size = [
            if self.idle_size[0].is_finite() && self.idle_size[0] > 0.0 {
                self.idle_size[0] * scale[0]
            } else {
                0.0
            },
            if self.idle_size[1].is_finite() && self.idle_size[1] > 0.0 {
                self.idle_size[1] * scale[1]
            } else {
                0.0
            },
        ];
        compute_composite_rt_dimensions(ref_size, max_clip)
    }

    pub fn effective_flip(&self) -> [bool; 2] {
        [self.facing_flip_x ^ self.slot.flip[0], self.slot.flip[1]]
    }

    pub fn recompute_camera_focus(&mut self) {
        let scale = self.total_scale();
        let cx = self.slot.position[0] + self.data.offsets[0];
        let cy =
            self.slot.position[1] - (self.idle_size[1] * scale[1]) * 0.5 + self.data.offsets[1];
        self.camera_focus_point = [
            f64::from(cx + self.data.camera_offsets[0] + self.slot.camera_offset[0]),
            f64::from(cy + self.data.camera_offsets[1] + self.slot.camera_offset[1]),
        ];
    }

    /// Where the Game Over camera looks: the character's midpoint (without its gameplay
    /// camera offsets) moved by `death.cameraOffsets`.
    pub fn death_camera_point(&self) -> [f64; 2] {
        let scale = self.total_scale();
        let cx = self.slot.position[0] + self.data.offsets[0];
        let cy =
            self.slot.position[1] - (self.idle_size[1] * scale[1]) * 0.5 + self.data.offsets[1];
        let offsets = self
            .data
            .death
            .as_ref()
            .and_then(|d| d.camera_offsets)
            .unwrap_or_default();
        [f64::from(cx + offsets[0]), f64::from(cy + offsets[1])]
    }

    /// Game Over camera zoom, relative to the stage zoom (`death.cameraZoom`).
    pub fn death_camera_zoom(&self) -> f64 {
        self.data
            .death
            .as_ref()
            .and_then(|d| d.camera_zoom)
            .filter(|z| z.is_finite() && *z > 0.0)
            .map_or(1.0, f64::from)
    }

    /// Wait between the death and the Game Over screen (`death.preTransitionDelay`).
    pub fn death_pre_transition_delay_s(&self) -> f64 {
        self.data
            .death
            .as_ref()
            .and_then(|d| d.pre_transition_delay)
            .filter(|s| s.is_finite() && *s > 0.0)
            .map_or(0.0, f64::from)
    }

    pub fn is_singing(&self) -> bool {
        self.controller
            .current_name()
            .is_some_and(|n| n.starts_with("sing") && !n.ends_with("-end"))
    }

    pub fn is_playing_special_anim(&self) -> bool {
        if !self.bopper.can_play_other_anims {
            return !self.controller.is_finished();
        }
        self.controller.current_name().is_some_and(|cur| {
            !cur.starts_with("dance")
                && !cur.starts_with("idle")
                && !self.is_singing()
                && !self.controller.is_finished()
        })
    }

    pub fn dance(&mut self, force: bool) {
        if self.is_playing_special_anim() {
            return;
        }
        if !force && self.is_singing() {
            return;
        }
        self.bopper.dance(&mut self.controller, force);
    }

    pub fn on_step_hit(&mut self, step: i32) {
        if self.bopper.dance_every <= 0.0 || self.is_singing() || self.is_playing_special_anim() {
            return;
        }
        let period = (self.bopper.dance_every * 4.0).round() as i32;
        if period > 0 && step.rem_euclid(period) == 0 {
            let can_bop = match self.controller.current_name() {
                None => true,
                Some(cur) if cur.starts_with("dance") => true,
                Some(cur) if cur.starts_with("idle") => {
                    cur.ends_with("-hold") || self.controller.is_finished()
                }
                Some(_) => self.controller.is_finished(),
            };
            if can_bop {
                self.bopper.dance(&mut self.controller, true);
            }
        }
    }

    pub fn on_update(
        &mut self,
        elapsed_s: f64,
        song_pos_ms: Option<f64>,
        step_length_ms: f64,
        player_holding_note: bool,
    ) {
        self.controller.update(elapsed_s as f32, song_pos_ms);
        self.bopper.sync_finished(&self.controller);

        if self.controller.is_finished()
            && let Some(cur) = self.controller.current_name().map(str::to_string)
            && !cur.ends_with("-hold")
        {
            let hold_name = format!("{cur}-hold");
            if self.controller.has_animation(&hold_name) {
                self.controller.play(&hold_name, false, false, 0);
            }
        }

        if self.is_singing() {
            self.hold_timer += elapsed_s;
            let mut sing_time_sec = f64::from(self.data.sing_time) * (step_length_ms / 1000.0);
            if self
                .controller
                .current_name()
                .is_some_and(|n| n.ends_with("miss"))
            {
                sing_time_sec *= 2.0;
            }
            let should_stop = self.sing_role != CharacterRole::Player || !player_holding_note;
            if self.hold_timer > sing_time_sec && should_stop {
                self.hold_timer = 0.0;
                if let Some(cur) = self.controller.current_name() {
                    let base = cur.strip_suffix("-hold").unwrap_or(cur);
                    let end_name = format!("{base}-end");
                    if self.controller.has_animation(&end_name) {
                        self.controller.play(&end_name, true, false, 0);
                    } else {
                        self.dance(true);
                    }
                }
            }
        } else {
            self.hold_timer = 0.0;
        }

        if self.controller.is_finished()
            && self.controller.current_name().is_some_and(|n| {
                (n.ends_with("-end") && !n.starts_with("idle") && !n.starts_with("dance"))
                    || n.starts_with("combo")
                    || n.starts_with("drop")
            })
        {
            self.dance(true);
        }
    }

    pub fn handle_player_signal(&mut self, sig: &CharNoteSignal, kinds: &NoteKindManager) {
        match sig {
            CharNoteSignal::Hit {
                direction,
                note_kind,
                good_judgement,
                combo,
            } => {
                let kind = kinds.get(note_kind.as_deref());
                self.cur_no_anim = kind.is_some_and(|k| k.no_anim);
                self.cur_suffix = kind.map(|k| k.suffix.clone()).unwrap_or_default();
                if self.cur_no_anim {
                    return;
                }
                if self.sing_role == CharacterRole::Player {
                    let suffix = if self.cur_suffix.is_empty() {
                        self.default_sing_suffix.clone()
                    } else {
                        self.cur_suffix.clone()
                    };
                    self.play_sing(*direction, false, &suffix);
                } else if self.sing_role == CharacterRole::Spectator
                    && let Some(good) = good_judgement
                {
                    if *good {
                        self.play_combo(*combo);
                    } else {
                        self.play_drop(*combo);
                    }
                }
            }
            CharNoteSignal::TailHit {
                good_judgement,
                combo,
                ..
            } if self.sing_role == CharacterRole::Spectator => {
                if *good_judgement {
                    self.play_combo(*combo);
                } else {
                    self.play_drop(*combo);
                }
            }
            CharNoteSignal::HoldTick if self.sing_role == CharacterRole::Player => {
                self.hold_timer = 0.0;
            }
            CharNoteSignal::Miss {
                direction,
                combo_before,
            } => match self.sing_role {
                CharacterRole::Player => {
                    let suffix = self.default_sing_suffix.clone();
                    self.play_sing(*direction, true, &suffix);
                }
                CharacterRole::Spectator => self.play_drop(*combo_before),
                CharacterRole::Opponent | CharacterRole::Other => {}
            },
            CharNoteSignal::HoldDrop {
                direction,
                is_combo_break,
                combo_before,
            } => match self.sing_role {
                CharacterRole::Player => {
                    let suffix = self.default_sing_suffix.clone();
                    self.play_sing(*direction, true, &suffix);
                }
                CharacterRole::Spectator if *is_combo_break => self.play_drop(*combo_before),
                _ => {}
            },
            CharNoteSignal::GhostMiss { direction } if self.sing_role == CharacterRole::Player => {
                let suffix = self.default_sing_suffix.clone();
                self.play_sing(*direction, true, &suffix);
            }
            _ => {}
        }
    }

    pub fn handle_opponent_signal(&mut self, sig: &CharNoteSignal, kinds: &NoteKindManager) {
        if self.sing_role != CharacterRole::Opponent {
            return;
        }
        match sig {
            CharNoteSignal::Hit {
                direction,
                note_kind,
                ..
            } => {
                let kind = kinds.get(note_kind.as_deref());
                self.cur_no_anim = kind.is_some_and(|k| k.no_anim);
                self.cur_suffix = kind.map(|k| k.suffix.clone()).unwrap_or_default();
                if !self.cur_no_anim {
                    let suffix = if self.cur_suffix.is_empty() {
                        self.default_sing_suffix.clone()
                    } else {
                        self.cur_suffix.clone()
                    };
                    self.play_sing(*direction, false, &suffix);
                }
            }
            CharNoteSignal::HoldTick => self.hold_timer = 0.0,
            _ => {}
        }
    }

    pub fn play_sing(&mut self, dir: NoteDirection, miss: bool, suffix: &str) {
        let dir_upper = match dir {
            NoteDirection::Left => "LEFT",
            NoteDirection::Down => "DOWN",
            NoteDirection::Up => "UP",
            NoteDirection::Right => "RIGHT",
        };
        let miss_part = if miss { "miss" } else { "" };
        let chosen = if suffix.is_empty() {
            self.default_sing_suffix.as_str()
        } else {
            suffix
        };
        let clean_suffix = chosen.strip_prefix('-').unwrap_or(chosen);
        let raw_name = if clean_suffix.is_empty() {
            format!("sing{dir_upper}{miss_part}")
        } else {
            format!("sing{dir_upper}{miss_part}-{clean_suffix}")
        };
        self.hold_timer = 0.0;
        if let Some(resolved) = self.controller.resolve_name(&raw_name) {
            // V-Slice `playSingAnimation` goes through `playAnimation`: an animation played with
            // `ignoreOther` (a forced `play_anim`, combo/drop) is not cut by notes; only the
            // same animation restarts.
            if !self.bopper.can_play_other_anims
                && self.controller.current_name() != Some(resolved.as_str())
            {
                return;
            }
            self.controller.play(&resolved, true, false, 0);
        }
    }

    pub fn play_combo(&mut self, combo: u32) {
        let name = format!("combo{combo}");
        if self.controller.has_animation(&name) {
            self.bopper
                .play_animation(&mut self.controller, &name, true, true);
        }
    }

    pub fn play_drop(&mut self, combo: u32) {
        if let Some(count) = self
            .drop_counts
            .iter()
            .copied()
            .filter(|&c| combo >= c)
            .max()
        {
            let name = format!("drop{count}");
            self.bopper
                .play_animation(&mut self.controller, &name, true, true);
        }
    }
}

pub fn find_count_animations(controller: &AnimationController, prefix: &str) -> Vec<u32> {
    let mut nums: Vec<u32> = controller
        .animations
        .keys()
        .filter_map(|k| {
            k.strip_prefix(prefix)
                .and_then(|rest| rest.parse::<u32>().ok())
        })
        .collect();
    nums.sort_unstable();
    nums
}
