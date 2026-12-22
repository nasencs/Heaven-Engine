//! Character animations of the results screen: Animate atlases (parsed and sampled on a
//! background thread while the screen's intro plays) and Sparrow sheets.

use std::collections::HashMap;
use std::path::PathBuf;

use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task};

use crate::animations::BaseAnimationData;
use crate::animations::animate_atlas::AnimateAtlas;
use crate::animations::atlas_composite::{
    CompositeClip, FlxAnimateTransformParams, build_composite_clip, compose_flx_piece_bevy_affine,
    flixel_whole_bounds, modulate_color, sample_default_composite_clip,
};
use crate::mods::ModRegistry;
use crate::play::characters::spawn::CompositeAffine2d;
use crate::utils::constants::{SCREEN_HEIGHT, SCREEN_WIDTH};

use super::ResultsEntity;
use super::data::{ResultsAnimationData, SymbolScale};
use super::sprites::SparrowSheet;

/// Key of the whole main timeline among an atlas animation's clips.
pub(crate) const MAIN_CLIP: &str = "";

/// What an animation does when its clip ends.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum OnFinish {
    /// Holds the last frame.
    Hold,
    /// Plays this frame label, looping.
    LoopLabel(String),
    /// Plays the whole timeline again from this frame.
    LoopFrame(usize),
    /// Plays the same clip again.
    Repeat,
}

impl OnFinish {
    /// The original game's order: `looped: false` holds, then `loopFrameLabel`, then
    /// `loopFrame`, else the clip loops.
    pub(crate) fn from_data(data: &ResultsAnimationData) -> Self {
        if !data.looped.unwrap_or(true) {
            Self::Hold
        } else if let Some(label) = data.loop_frame_label.as_ref().filter(|l| !l.is_empty()) {
            Self::LoopLabel(label.clone())
        } else if let Some(frame) = data.loop_frame {
            Self::LoopFrame(frame)
        } else {
            Self::Repeat
        }
    }
}

/// Playback of a clip-based (atlas) animation, independent of rendering.
#[derive(Debug, Clone)]
pub(crate) struct ClipPlayer {
    pub clip: String,
    pub frame: usize,
    elapsed_s: f32,
    looped: bool,
    held: bool,
    /// Stays on its last frame, whatever the animation's `on_finish`.
    hold_at_end: bool,
    /// `(start, end)`: past `end` the clip jumps back to `start` (a DJ's fist pump intro).
    segment: Option<(usize, usize)>,
}

impl ClipPlayer {
    pub(crate) fn new(clip: &str) -> Self {
        Self {
            clip: clip.to_string(),
            frame: 0,
            elapsed_s: 0.0,
            looped: false,
            held: false,
            hold_at_end: false,
            segment: None,
        }
    }

    /// Stays on the clip's last frame, whatever the animation's `on_finish`.
    pub(crate) fn hold(&mut self) {
        self.hold_at_end = true;
    }

    /// Advances by `dt`; `len_of` gives a clip's frame count.
    pub(crate) fn advance(
        &mut self,
        dt: f32,
        fps: f32,
        on_finish: &OnFinish,
        len_of: impl Fn(&str) -> usize,
    ) {
        if self.held {
            return;
        }
        let frame_s = 1.0 / fps.max(1.0);
        self.elapsed_s += dt;
        while self.elapsed_s >= frame_s {
            self.elapsed_s -= frame_s;
            let len = len_of(&self.clip);
            if self.frame + 1 < len {
                self.frame += 1;
                if let Some((start, end)) = self.segment
                    && self.frame > end
                {
                    self.frame = start.min(len - 1);
                }
                continue;
            }
            if self.looped {
                self.frame = 0;
                continue;
            }
            if self.hold_at_end {
                self.held = true;
                return;
            }
            match on_finish {
                OnFinish::Hold => {
                    self.held = true;
                    return;
                }
                OnFinish::LoopLabel(label) if len_of(label) > 0 => {
                    self.clip = label.clone();
                    self.frame = 0;
                    self.looped = true;
                }
                OnFinish::LoopFrame(frame) if len_of(MAIN_CLIP) > 0 => {
                    self.clip = MAIN_CLIP.to_string();
                    self.frame = (*frame).min(len_of(MAIN_CLIP) - 1);
                }
                _ => self.frame = 0,
            }
        }
    }
}

/// Result of the background load of one atlas animation.
pub(crate) struct LoadedAtlas {
    atlas: AnimateAtlas,
    clips: HashMap<String, CompositeClip>,
    bounds: ([f32; 2], [f32; 2]),
}

impl LoadedAtlas {
    /// `(min, size)` the pieces are placed against (tests).
    #[cfg(test)]
    pub(crate) fn bounds(&self) -> ([f32; 2], [f32; 2]) {
        self.bounds
    }
}

pub(crate) fn load_atlas(
    dir: PathBuf,
    labels: Vec<String>,
    scales: Vec<SymbolScale>,
) -> Option<LoadedAtlas> {
    let mut atlas = match AnimateAtlas::from_dir(&dir) {
        Ok(atlas) => atlas,
        Err(err) => {
            warn!("[Results] {err}");
            return None;
        }
    };
    let (_, indices) = atlas.build_layouts();
    // The bounds the pieces are centred on, measured like flixel-animate (the original game
    // places these animations against them) and, like it, when the timeline loads, before
    // `scaleElement` grows any symbol. Measured after, the huge flashes some ranks scale up
    // (Pico's Great/Excellent `white`/`black`) would move the centre, and with it the whole
    // character, off screen.
    let bounds = flixel_whole_bounds(&atlas);
    apply_symbol_scales(&mut atlas, &scales);
    let mut clips = HashMap::new();
    if let Some(main) = sample_default_composite_clip(&atlas, &indices) {
        clips.insert(MAIN_CLIP.to_string(), main);
    }
    for label in labels.into_iter().filter(|l| !l.is_empty()) {
        if clips.contains_key(&label) || atlas.find_frame_label_indices(&label).is_empty() {
            continue;
        }
        let anim = BaseAnimationData {
            name: label.clone(),
            prefix: label.clone(),
            anim_type: "framelabel".to_string(),
            ..Default::default()
        };
        if let Some(clip) = build_composite_clip(&atlas, &indices, &anim) {
            clips.insert(label, clip);
        }
    }
    Some(LoadedAtlas {
        atlas,
        clips,
        bounds,
    })
}

/// The original game's `scaleElement`: grows the first element of each listed symbol and
/// moves it by `-offset` on both axes.
pub(crate) fn apply_symbol_scales(atlas: &mut AnimateAtlas, scales: &[SymbolScale]) {
    for scale in scales {
        let Some(layers) = atlas.symbols.get_mut(&scale.symbol) else {
            warn!("[Results] symbol '{}' not found", scale.symbol);
            continue;
        };
        let element = layers
            .iter_mut()
            .filter_map(|layer| layer.frames.iter_mut().find(|f| f.index == 0))
            .find_map(|frame| frame.elements.first_mut());
        if let Some(element) = element {
            element.matrix[0] += scale.scale;
            element.matrix[3] += scale.scale;
            element.matrix[4] -= scale.offset;
            element.matrix[5] -= scale.offset;
        }
    }
}

/// Where to place an atlas sprite at `pos` that was scaled without `updateHitbox()`, as the
/// original results screen does (`scale.set` only).
///
/// `compose_flx_piece_bevy_affine` places a sprite whose hitbox was updated after scaling,
/// like gameplay characters: its origin lands at `pos + origin * scale`. Without the update,
/// flixel puts it at `pos + origin`, so the position moves back by `origin * (scale - 1)`.
/// The origin is half the bounds (times the stage matrix's scale when it is applied).
pub(crate) fn unhitboxed_top_left(
    pos: [f32; 2],
    bounds_size: [f32; 2],
    scale: f32,
    stage_matrix: Option<[f32; 6]>,
) -> [f32; 2] {
    let [sx, sy] = stage_matrix.map_or([1.0, 1.0], |m| [m[0], m[3]]);
    let origin = [bounds_size[0] * sx * 0.5, bounds_size[1] * sy * 0.5];
    [
        pos[0] - origin[0] * (scale - 1.0),
        pos[1] - origin[1] * (scale - 1.0),
    ]
}

enum Body {
    Loading(Task<Option<LoadedAtlas>>),
    Atlas {
        clips: HashMap<String, CompositeClip>,
        bounds: ([f32; 2], [f32; 2]),
        stage_matrix: Option<[f32; 6]>,
        textures: Vec<(Handle<Image>, Handle<TextureAtlasLayout>)>,
        pieces: Vec<Entity>,
        fps: f32,
        player: Option<ClipPlayer>,
    },
    Sparrow {
        entity: Entity,
        loop_frame: Option<usize>,
    },
    Failed,
}

/// One animation of the rank (also reused by the V-Slice Freeplay DJ).
pub(crate) struct CharacterAnim {
    data: ResultsAnimationData,
    start_label: String,
    on_finish: OnFinish,
    start_s: f32,
    started: bool,
    z: f32,
    body: Body,
    /// Extra Flixel offset applied when drawing (the Freeplay DJ's exit slide).
    offset: [f32; 2],
}

impl CharacterAnim {
    /// Moves the drawn animation by `offset` Flixel pixels.
    pub(crate) fn set_offset(&mut self, offset: [f32; 2]) {
        self.offset = offset;
    }

    /// Frame label playing now; `None` while loading or before it starts.
    pub(crate) fn current_clip(&self) -> Option<&str> {
        match &self.body {
            Body::Atlas {
                player: Some(player),
                ..
            } => Some(player.clip.as_str()),
            _ => None,
        }
    }

    /// Plays frame label `clip` from `frame`; with `segment`, frames past its end jump back to
    /// its start (`BaseFreeplayDJ.onAnimationFrame`). When the clip ends, the animation's
    /// `on_finish` applies. Does nothing until the atlas has loaded or without that label.
    pub(crate) fn play(&mut self, clip: &str, frame: usize, segment: Option<(usize, usize)>) {
        if let Body::Atlas { clips, player, .. } = &mut self.body
            && let Some(len) = clips.get(clip).map(|c| c.frames.len())
            && len > 0
        {
            let mut next = ClipPlayer::new(clip);
            next.frame = frame.min(len - 1);
            next.segment = segment;
            *player = Some(next);
            self.started = true;
        }
    }

    /// [`Self::play`] that stays on the clip's last frame.
    pub(crate) fn play_and_hold(&mut self, clip: &str) {
        self.play(clip, 0, None);
        if let Body::Atlas {
            player: Some(player),
            ..
        } = &mut self.body
            && player.clip == clip
        {
            player.hold();
        }
    }

    /// The animation failed to load and will never play.
    pub(crate) fn failed(&self) -> bool {
        matches!(self.body, Body::Failed)
    }

    /// Starts loading `data`. `start_label` is the label it will start with; `cue_s` is when
    /// the character's animations begin.
    pub(crate) fn new(
        commands: &mut Commands,
        mods: &ModRegistry,
        asset_server: &AssetServer,
        layouts: &mut Assets<TextureAtlasLayout>,
        data: ResultsAnimationData,
        start_label: String,
        cue_s: f32,
        z: f32,
    ) -> Self {
        Self::with_labels(
            commands,
            mods,
            asset_server,
            layouts,
            data,
            start_label,
            Vec::new(),
            cue_s,
            z,
        )
    }

    /// [`Self::new`] that also parses `extra_labels`, so [`Self::play`] can switch to them.
    #[allow(clippy::too_many_arguments)] // `new`'s arguments plus the extra labels.
    pub(crate) fn with_labels(
        commands: &mut Commands,
        mods: &ModRegistry,
        asset_server: &AssetServer,
        layouts: &mut Assets<TextureAtlasLayout>,
        data: ResultsAnimationData,
        start_label: String,
        extra_labels: Vec<String>,
        cue_s: f32,
        z: f32,
    ) -> Self {
        let on_finish = OnFinish::from_data(&data);
        let start_s = cue_s + data.delay.unwrap_or(0.0).max(0.0);
        let body = match data.asset_path() {
            None => Body::Failed,
            Some(path) if data.is_sparrow() => {
                spawn_sparrow(commands, mods, asset_server, layouts, path, &data, z)
            }
            Some(path) => match mods.resolve_dir(path) {
                Some(dir) => {
                    let mut labels = vec![start_label.clone()];
                    if let OnFinish::LoopLabel(label) = &on_finish {
                        labels.push(label.clone());
                    }
                    for label in extra_labels {
                        if !labels.contains(&label) {
                            labels.push(label);
                        }
                    }
                    let scales = data.symbol_scales.clone();
                    Body::Loading(
                        AsyncComputeTaskPool::get()
                            .spawn(async move { load_atlas(dir, labels, scales) }),
                    )
                }
                None => {
                    warn!("[Results] atlas '{path}' not found");
                    crate::core::missing_assets::report_unresolved(path, "atlas not found");
                    Body::Failed
                }
            },
        };
        Self {
            data,
            start_label,
            on_finish,
            start_s,
            started: false,
            z,
            body,
            offset: [0.0, 0.0],
        }
    }

    /// Advances the animation at screen time `now_s`. Returns the sound to play when it
    /// starts this frame.
    #[allow(clippy::too_many_arguments)] // Bevy resources the atlas upload needs.
    pub(crate) fn update(
        &mut self,
        commands: &mut Commands,
        mods: &ModRegistry,
        asset_server: &AssetServer,
        layouts: &mut Assets<TextureAtlasLayout>,
        images: &mut Assets<Image>,
        now_s: f32,
        dt: f32,
        sparrows: &mut super::SparrowQuery,
    ) -> Option<String> {
        self.finish_loading(commands, mods, asset_server, layouts, images);
        let mut sound = None;
        if !self.started && now_s >= self.start_s {
            // An atlas still loading starts as soon as it is ready.
            if matches!(self.body, Body::Loading(_)) {
                return None;
            }
            self.started = true;
            sound = self.data.sound.clone().filter(|s| !s.is_empty());
            match &mut self.body {
                Body::Atlas { clips, player, .. } => {
                    let clip = if clips.contains_key(&self.start_label) {
                        self.start_label.as_str()
                    } else {
                        MAIN_CLIP
                    };
                    *player = Some(ClipPlayer::new(clip));
                    return sound;
                }
                Body::Sparrow { entity, .. } => {
                    if let Ok((_, mut ctrl, mut vis)) = sparrows.get_mut(*entity) {
                        ctrl.play("idle", true, false, 0);
                        *vis = Visibility::Visible;
                    }
                }
                Body::Loading(_) | Body::Failed => {}
            }
        }
        match &mut self.body {
            Body::Atlas {
                clips,
                fps,
                player: Some(player),
                ..
            } => {
                player.advance(dt, *fps, &self.on_finish, |name| {
                    clips.get(name).map_or(0, |c| c.frames.len())
                });
            }
            Body::Sparrow {
                entity,
                loop_frame: Some(frame),
            } => {
                if let Ok((_, mut ctrl, _)) = sparrows.get_mut(*entity)
                    && ctrl.is_finished()
                {
                    ctrl.play("idle", true, false, *frame);
                }
            }
            _ => {}
        }
        sound
    }

    fn finish_loading(
        &mut self,
        commands: &mut Commands,
        mods: &ModRegistry,
        asset_server: &AssetServer,
        layouts: &mut Assets<TextureAtlasLayout>,
        images: &mut Assets<Image>,
    ) {
        let Body::Loading(task) = &mut self.body else {
            return;
        };
        let Some(loaded) = bevy::tasks::futures::check_ready(task) else {
            return;
        };
        let Some(mut loaded) = loaded else {
            self.body = Body::Failed;
            return;
        };
        let Some(dir) = self.data.asset_path().and_then(|p| mods.resolve_dir(p)) else {
            self.body = Body::Failed;
            return;
        };
        let (textures, _) = crate::play::characters::asset_cache::load_animate_textures_taking(
            &dir,
            &mut loaded.atlas,
            false,
            mods,
            asset_server,
            layouts,
            images,
            None,
        );
        let max_pieces = loaded
            .clips
            .values()
            .flat_map(|c| c.frames.iter())
            .map(Vec::len)
            .max()
            .unwrap_or(0);
        let pieces = match textures.first() {
            Some((tex, layout)) if max_pieces > 0 => (0..max_pieces)
                .map(|i| {
                    commands
                        .spawn((
                            Sprite::from_atlas_image(
                                tex.clone(),
                                TextureAtlas {
                                    layout: layout.clone(),
                                    index: 0,
                                },
                            ),
                            Transform::from_xyz(0.0, 0.0, self.z + i as f32 * 0.0001),
                            Visibility::Hidden,
                            CompositeAffine2d::default(),
                            ResultsEntity,
                        ))
                        .id()
                })
                .collect(),
            _ => Vec::new(),
        };
        let fps = loaded.atlas.framerate.max(1.0);
        self.body = Body::Atlas {
            clips: loaded.clips,
            bounds: loaded.bounds,
            stage_matrix: loaded.atlas.stage_matrix,
            textures,
            pieces,
            fps,
            player: None,
        };
    }

    /// Places the atlas pieces of the current frame.
    pub(crate) fn draw(&self, pieces_q: &mut super::PieceQuery) {
        let Body::Atlas {
            clips,
            bounds,
            stage_matrix,
            textures,
            pieces,
            player,
            ..
        } = &self.body
        else {
            return;
        };
        let frame = player
            .as_ref()
            .and_then(|p| clips.get(&p.clip).and_then(|c| c.frames.get(p.frame)));
        let scale = self.data.scale.unwrap_or(1.0);
        let [ox, oy] = self.data.offsets.unwrap_or([0.0, 0.0]);
        let [ox, oy] = [ox + self.offset[0], oy + self.offset[1]];
        let apply_stage_matrix = self.data.apply_stage_matrix.unwrap_or(false);
        let params = FlxAnimateTransformParams {
            bounds_min: bounds.0,
            bounds_size: bounds.1,
            top_left: unhitboxed_top_left(
                [ox, oy],
                bounds.1,
                scale,
                stage_matrix.filter(|_| apply_stage_matrix),
            ),
            scale: [scale, scale],
            angle_deg: 0.0,
            flip: [false, false],
            stage_matrix: *stage_matrix,
            apply_stage_matrix,
            post_stage_matrix_apply: false,
            screen_size: [SCREEN_WIDTH, SCREEN_HEIGHT],
            zoom: 1.0,
        };
        for (i, &entity) in pieces.iter().enumerate() {
            let Ok((mut sprite, mut tf, mut vis, mut affine)) = pieces_q.get_mut(entity) else {
                continue;
            };
            let Some(piece) = frame.and_then(|f| f.get(i)) else {
                if *vis != Visibility::Hidden {
                    *vis = Visibility::Hidden;
                }
                continue;
            };
            let Some((tex, layout)) = textures
                .get(piece.spritemap_idx)
                .or_else(|| textures.first())
            else {
                continue;
            };
            let ([bx, by], cols) = compose_flx_piece_bevy_affine(piece, &params);
            if sprite.image != *tex {
                sprite.image = tex.clone();
            }
            match &mut sprite.texture_atlas {
                Some(atlas) => {
                    if atlas.layout != *layout {
                        atlas.layout = layout.clone();
                    }
                    atlas.index = piece.sprite_index;
                }
                None => {
                    sprite.texture_atlas = Some(TextureAtlas {
                        layout: layout.clone(),
                        index: piece.sprite_index,
                    });
                }
            }
            sprite.color = modulate_color(Color::WHITE, piece.color);
            let z = self.z + i as f32 * 0.0001;
            tf.translation = Vec3::new(bx, by, z);
            tf.scale = Vec3::new(
                Vec2::new(cols[0], cols[1]).length().max(1e-4),
                Vec2::new(cols[2], cols[3]).length().max(1e-4),
                1.0,
            );
            affine.active = true;
            affine.cols = cols;
            affine.translation = Vec3::new(bx, by, z);
            *vis = Visibility::Visible;
        }
    }

    /// Despawns the entities created by this animation.
    pub(crate) fn despawn(self, commands: &mut Commands) {
        match self.body {
            Body::Atlas { pieces, .. } => {
                for p in pieces {
                    if let Ok(mut e) = commands.get_entity(p) {
                        e.despawn();
                    }
                }
            }
            Body::Sparrow { entity, .. } => {
                if let Ok(mut e) = commands.get_entity(entity) {
                    e.despawn();
                }
            }
            Body::Loading(_) | Body::Failed => {}
        }
    }
}

fn spawn_sparrow(
    commands: &mut Commands,
    mods: &ModRegistry,
    asset_server: &AssetServer,
    layouts: &mut Assets<TextureAtlasLayout>,
    path: &str,
    data: &ResultsAnimationData,
    z: f32,
) -> Body {
    let Some(sheet) = SparrowSheet::load(mods, asset_server, layouts, path) else {
        warn!("[Results] sparrow sheet '{path}' not found");
        crate::core::missing_assets::report_unresolved(path, "sprite sheet not found");
        return Body::Failed;
    };
    // The original game adds every frame of the sheet as one non-looping animation.
    let mut ctrl = sheet.all_frames_controller("idle");
    ctrl.play("idle", true, false, 0);
    let [x, y] = data.offsets.unwrap_or([0.0, 0.0]);
    let entity = commands
        .spawn((
            sheet.sprite(),
            Transform::from_xyz(0.0, 0.0, z),
            Visibility::Hidden,
            ctrl,
            sheet.placement([x, y], z),
            ResultsEntity,
        ))
        .id();
    Body::Sparrow {
        entity,
        loop_frame: data.loop_frame,
    }
}
