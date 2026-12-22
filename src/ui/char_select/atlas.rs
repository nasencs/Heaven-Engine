//! Sprites of the character select: one player for Animate atlases and for Sparrow and packer
//! sheets. A sheet is parsed once on a background thread ([`ActorLoad`]) and shared by every
//! [`Actor`] that draws it.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use bevy::asset::LoadState;
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, Task};

use crate::animations::BaseAnimationData;
use crate::animations::SparrowAtlas;
use crate::animations::animate_atlas::{AnimateAtlas, AnimateTimelineLayer};
use crate::animations::atlas_composite::{
    CompositeClip, CompositePiece, FlxAnimateTransformParams, build_composite_clip,
    compose_flx_piece_bevy_affine, flixel_whole_bounds, modulate_color,
    sample_default_composite_clip,
};
use crate::animations::packer::PackerAtlas;
use crate::animations::sparrow::SparrowFrame;
use crate::core::missing_assets::report_unresolved;
use crate::mods::ModRegistry;
use crate::play::characters::spawn::CompositeAffine2d;
use crate::play::shaders::defs::{FunkinBlendMode, SpriteFilter};
use crate::ui::genesis_style::png_size;
use crate::ui::results::character::apply_symbol_scales;
use crate::ui::results::data::SymbolScale;
use crate::ui::sprite_fx::MenuSpriteFx;
use crate::utils::constants::{SCREEN_HEIGHT, SCREEN_WIDTH};

/// Name of the clip that plays an atlas's whole main timeline.
pub(crate) const WHOLE_TIMELINE: &str = "";

/// How a piece is drawn. Pieces with the same style share a pool of entities, so a material is
/// made once per entity and not on every frame that uses it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum PieceStyle {
    Plain,
    /// Filled with the actor's tint (the locks' `color` layer).
    Tint,
    Add,
    Multiply,
    Screen,
    /// The characters' purple light. No hardware blend does `overlay`; multiplying by a pale
    /// purple is close on the dark art under it.
    Overlay,
}

const STYLES: [PieceStyle; 6] = [
    PieceStyle::Plain,
    PieceStyle::Tint,
    PieceStyle::Add,
    PieceStyle::Multiply,
    PieceStyle::Screen,
    PieceStyle::Overlay,
];

impl PieceStyle {
    /// Adobe Animate's blend mode numbers (`B` of a symbol instance).
    fn of_blend(blend: u64) -> Option<Self> {
        match blend {
            0 => Some(Self::Add),
            9 => Some(Self::Multiply),
            11 => Some(Self::Overlay),
            12 => Some(Self::Screen),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SheetKind {
    Animate,
    Sparrow,
    MultiSparrow,
    Packer,
}

impl SheetKind {
    pub(crate) fn parse(render_type: Option<&str>) -> Self {
        match render_type.unwrap_or_default() {
            "sparrow" => Self::Sparrow,
            "multisparrow" => Self::MultiSparrow,
            "packer" => Self::Packer,
            _ => Self::Animate,
        }
    }
}

/// What to load.
#[derive(Debug, Clone)]
pub(crate) struct SheetSource {
    pub(crate) path: String,
    pub(crate) kind: SheetKind,
    /// Empty: the whole timeline, or every frame of a sheet, as [`WHOLE_TIMELINE`].
    pub(crate) animations: Vec<BaseAnimationData>,
    pub(crate) pixel_art: bool,
    /// Pieces drawn directly on layers with this name get [`PieceStyle::Tint`].
    pub(crate) tint_layer: Option<&'static str>,
    /// Symbols drawn bigger (`scaleElement`).
    pub(crate) symbol_scales: Vec<SymbolScale>,
}

impl SheetSource {
    pub(crate) fn whole(path: &str) -> Self {
        Self {
            path: path.to_string(),
            kind: SheetKind::Animate,
            animations: Vec::new(),
            pixel_art: false,
            tint_layer: None,
            symbol_scales: Vec::new(),
        }
    }
}

type PieceKey = (usize, usize);

/// A loaded sheet.
pub(crate) struct Sheet {
    clips: HashMap<String, CompositeClip>,
    bounds: ([f32; 2], [f32; 2]),
    stage_matrix: Option<[f32; 6]>,
    textures: Vec<(Handle<Image>, Handle<TextureAtlasLayout>)>,
    styles: HashMap<PieceKey, PieceStyle>,
}

impl Sheet {
    pub(crate) fn size(&self) -> [f32; 2] {
        self.bounds.1
    }

    fn style(&self, piece: &CompositePiece) -> PieceStyle {
        self.styles
            .get(&(piece.spritemap_idx, piece.sprite_index))
            .copied()
            .unwrap_or(PieceStyle::Plain)
    }

    /// Entities each style needs at most in one frame.
    fn pool_sizes(&self) -> [usize; STYLES.len()] {
        let mut sizes = [0; STYLES.len()];
        for frame in self.clips.values().flat_map(|c| &c.frames) {
            for (style, size) in STYLES.iter().zip(&mut sizes) {
                *size = (*size).max(frame.iter().filter(|p| self.style(p) == *style).count());
            }
        }
        sizes
    }

    pub(crate) fn images_loaded(&self, asset_server: &AssetServer) -> bool {
        self.textures
            .iter()
            .all(|(image, _)| image_settled(asset_server, image))
    }
}

/// The image is loaded, failed, or was never loaded from a file.
pub(crate) fn image_settled(asset_server: &AssetServer, image: &Handle<Image>) -> bool {
    !matches!(
        asset_server.get_load_state(image),
        Some(LoadState::NotLoaded | LoadState::Loading)
    )
}

/// An Animate atlas parsed on the background thread.
pub(crate) struct ParsedAtlas {
    dir: PathBuf,
    atlas: AnimateAtlas,
    clips: HashMap<String, CompositeClip>,
    bounds: ([f32; 2], [f32; 2]),
    styles: HashMap<PieceKey, PieceStyle>,
}

impl ParsedAtlas {
    /// Clip names, for tests.
    #[cfg(test)]
    pub(crate) fn clip_len(&self, clip: &str) -> Option<usize> {
        self.clips.get(clip).map(|c| c.frames.len())
    }

    #[cfg(test)]
    pub(crate) fn has_style(&self, style: PieceStyle) -> bool {
        self.styles.values().any(|s| *s == style)
    }
}

pub(crate) fn parse_atlas(
    dir: PathBuf,
    animations: &[BaseAnimationData],
    tint_layer: Option<&str>,
    symbol_scales: &[SymbolScale],
) -> Option<ParsedAtlas> {
    let mut atlas = match AnimateAtlas::from_dir(&dir) {
        Ok(atlas) => atlas,
        Err(err) => {
            warn!("[CharSelect] {err}");
            return None;
        }
    };
    let (_, indices) = atlas.build_layouts();
    let bounds = flixel_whole_bounds(&atlas);
    // After measuring, like flixel-animate.
    apply_symbol_scales(&mut atlas, symbol_scales);
    let mut clips = HashMap::new();
    if animations.is_empty() {
        clips.insert(
            WHOLE_TIMELINE.to_string(),
            sample_default_composite_clip(&atlas, &indices)?,
        );
    }
    for anim in animations {
        if let Some(clip) = build_composite_clip(&atlas, &indices, anim) {
            clips.insert(anim.name.clone(), clip);
        }
    }
    let styles = piece_styles(&atlas, &indices, &blended_symbols(&dir), tint_layer);
    Some(ParsedAtlas {
        dir,
        atlas,
        clips,
        bounds,
        styles,
    })
}

/// Symbols that some instance draws with a blend mode, read from `Animation.json`.
fn blended_symbols(dir: &Path) -> Vec<(String, PieceStyle)> {
    let Some(json) = std::fs::read_to_string(dir.join("Animation.json"))
        .ok()
        .and_then(|raw| {
            serde_json::from_str::<serde_json::Value>(raw.trim_start_matches('\u{feff}')).ok()
        })
    else {
        return Vec::new();
    };
    let mut found = Vec::new();
    let mut pending = vec![&json];
    while let Some(value) = pending.pop() {
        match value {
            serde_json::Value::Object(map) => {
                if let (Some(name), Some(style)) = (
                    map.get("SN").and_then(|v| v.as_str()),
                    map.get("B")
                        .and_then(serde_json::Value::as_u64)
                        .and_then(PieceStyle::of_blend),
                ) {
                    found.push((name.to_string(), style));
                }
                pending.extend(map.values());
            }
            serde_json::Value::Array(items) => pending.extend(items),
            _ => {}
        }
    }
    found
}

fn piece_styles(
    atlas: &AnimateAtlas,
    indices: &HashMap<String, usize>,
    blended: &[(String, PieceStyle)],
    tint_layer: Option<&str>,
) -> HashMap<PieceKey, PieceStyle> {
    let key = |sprite: &str| {
        let sheet = atlas.sprites.iter().find(|s| s.name == sprite)?;
        Some((sheet.spritemap_idx, indices.get(sprite).copied()?))
    };
    let mut styles = HashMap::new();
    for (symbol, style) in blended {
        // Every sprite inside the blended symbol, however deep.
        let mut seen: HashSet<&str> = HashSet::new();
        let mut pending = vec![symbol.as_str()];
        while let Some(name) = pending.pop() {
            if !seen.insert(name) {
                continue;
            }
            let Some(layers) = atlas.symbols.get(name) else {
                continue;
            };
            for element in elements(layers) {
                if let Some(sprite) = element.sprite_name.as_deref().and_then(key) {
                    styles.insert(sprite, *style);
                }
                pending.extend(element.symbol_name.as_deref());
            }
        }
    }
    if let Some(tint_layer) = tint_layer {
        for layer in atlas.symbols.values().flatten() {
            if layer.name != tint_layer {
                continue;
            }
            for element in elements(std::slice::from_ref(layer)) {
                if let Some(sprite) = element.sprite_name.as_deref().and_then(key) {
                    styles.insert(sprite, PieceStyle::Tint);
                }
            }
        }
    }
    styles
}

fn elements(
    layers: &[AnimateTimelineLayer],
) -> impl Iterator<Item = &crate::animations::animate_atlas::AnimateElement> {
    layers
        .iter()
        .flat_map(|l| &l.frames)
        .flat_map(|f| &f.elements)
}

/// A sheet being loaded.
pub(crate) enum ActorLoad {
    Loading(Task<Option<ParsedAtlas>>, bool),
    Ready(Arc<Sheet>),
    Failed,
}

impl ActorLoad {
    pub(crate) fn start(
        source: SheetSource,
        mods: &ModRegistry,
        asset_server: &AssetServer,
        layouts: &mut Assets<TextureAtlasLayout>,
    ) -> Self {
        if source.kind != SheetKind::Animate {
            return match load_sheet(&source, mods, asset_server, layouts) {
                Some(sheet) => Self::Ready(Arc::new(sheet)),
                None => {
                    report_unresolved(source.path, "sprite sheet not found");
                    Self::Failed
                }
            };
        }
        let Some(dir) = mods.resolve_dir(&source.path) else {
            report_unresolved(source.path, "atlas not found");
            return Self::Failed;
        };
        let pixel_art = source.pixel_art;
        Self::Loading(
            AsyncComputeTaskPool::get().spawn(async move {
                parse_atlas(
                    dir,
                    &source.animations,
                    source.tint_layer,
                    &source.symbol_scales,
                )
            }),
            pixel_art,
        )
    }

    /// Finishes the load when its background part is done.
    pub(crate) fn poll(
        &mut self,
        mods: &ModRegistry,
        asset_server: &AssetServer,
        layouts: &mut Assets<TextureAtlasLayout>,
        images: &mut Assets<Image>,
    ) {
        let Self::Loading(task, pixel_art) = self else {
            return;
        };
        let Some(parsed) = bevy::tasks::futures::check_ready(task) else {
            return;
        };
        let Some(mut parsed) = parsed else {
            *self = Self::Failed;
            return;
        };
        let (textures, _) = crate::play::characters::asset_cache::load_animate_textures_taking(
            &parsed.dir,
            &mut parsed.atlas,
            *pixel_art,
            mods,
            asset_server,
            layouts,
            images,
            None,
        );
        *self = Self::Ready(Arc::new(Sheet {
            clips: parsed.clips,
            bounds: parsed.bounds,
            stage_matrix: parsed.atlas.stage_matrix,
            textures,
            styles: parsed.styles,
        }));
    }

    pub(crate) fn ready(&self) -> Option<&Arc<Sheet>> {
        match self {
            Self::Ready(sheet) => Some(sheet),
            _ => None,
        }
    }

    /// Nothing more to wait for: drawable, or failed.
    pub(crate) fn settled(&self, asset_server: &AssetServer) -> bool {
        match self {
            Self::Loading(..) => false,
            Self::Ready(sheet) => sheet.images_loaded(asset_server),
            Self::Failed => true,
        }
    }
}

/// The frames of a Sparrow or packer sheet.
fn sheet_frames(kind: SheetKind, image: &Path, size: Option<Vec2>) -> Option<Vec<SparrowFrame>> {
    if kind == SheetKind::Packer {
        let atlas = PackerAtlas::from_file(image.with_extension("txt")).ok()?;
        return Some(
            atlas
                .frames
                .into_iter()
                .map(|f| SparrowFrame {
                    name: f.name,
                    x: f.x,
                    y: f.y,
                    width: f.w,
                    height: f.h,
                    frame_x: 0,
                    frame_y: 0,
                    frame_width: f.w,
                    frame_height: f.h,
                    rotated: false,
                })
                .collect(),
        );
    }
    let xml = image.with_extension("xml");
    if xml.is_file() {
        return Some(SparrowAtlas::from_file(xml).ok()?.frames);
    }
    // A static image: one frame that every animation shows.
    let size = size?;
    let (width, height) = (size.x as u32, size.y as u32);
    Some(vec![SparrowFrame {
        name: String::new(),
        x: 0,
        y: 0,
        width,
        height,
        frame_x: 0,
        frame_y: 0,
        frame_width: width,
        frame_height: height,
        rotated: false,
    }])
}

fn load_sheet(
    source: &SheetSource,
    mods: &ModRegistry,
    asset_server: &AssetServer,
    layouts: &mut Assets<TextureAtlasLayout>,
) -> Option<Sheet> {
    let base = source.path.trim_end_matches(".png").to_string();
    let mut paths = vec![base.clone()];
    if source.kind == SheetKind::MultiSparrow {
        for path in source
            .animations
            .iter()
            .filter_map(|a| a.asset_path.as_deref())
        {
            let path = path.trim_end_matches(".png").to_string();
            if !paths.contains(&path) {
                paths.push(path);
            }
        }
    }
    let mut textures = Vec::new();
    // `(frame name, piece)` of every sheet.
    let mut pieces: Vec<(String, CompositePiece)> = Vec::new();
    let mut canvas: Option<[f32; 2]> = None;
    for path in &paths {
        let png = format!("{path}.png");
        let Some(image) = mods.resolve_file(&png) else {
            if *path == base {
                return None;
            }
            report_unresolved(path.clone(), "sprite sheet not found");
            continue;
        };
        let frames = sheet_frames(source.kind, &image, png_size(mods, &png))?;
        let size = frames.iter().fold(UVec2::ONE, |size, f| {
            size.max(UVec2::new(f.x + f.width, f.y + f.height))
        });
        let mut layout = TextureAtlasLayout::new_empty(size);
        for f in frames {
            let sprite_index =
                layout.add_texture(URect::new(f.x, f.y, f.x + f.width, f.y + f.height));
            let (w, h) = if f.rotated {
                (f.height, f.width)
            } else {
                (f.width, f.height)
            };
            canvas.get_or_insert([f.frame_width.max(w) as f32, f.frame_height.max(h) as f32]);
            pieces.push((
                f.name.clone(),
                CompositePiece {
                    sprite_index,
                    spritemap_idx: textures.len(),
                    atlas_size: [f.width, f.height],
                    rotated: f.rotated,
                    matrix: [1.0, 0.0, 0.0, 1.0, -f.frame_x as f32, -f.frame_y as f32],
                    color: [1.0; 4],
                    attachment_idx: None,
                },
            ));
        }
        let texture = crate::core::render::texture_quality::load_texture(
            asset_server,
            mods.to_asset_server_path(&image),
            crate::core::render::texture_quality::TextureLoad::atlas(source.pixel_art),
        );
        textures.push((texture, layouts.add(layout)));
    }
    let canvas = canvas?;
    let whole = [BaseAnimationData::default()];
    let animations = if source.animations.is_empty() {
        &whole[..]
    } else {
        &source.animations[..]
    };
    let mut clips = HashMap::new();
    for anim in animations {
        let mut frames: Vec<&(String, CompositePiece)> = pieces
            .iter()
            .filter(|(name, _)| name.is_empty() || name.starts_with(&anim.prefix))
            .collect();
        if source.kind != SheetKind::Packer {
            frames.sort_by(|a, b| a.0.cmp(&b.0));
        }
        let mut frames: Vec<Vec<CompositePiece>> = frames
            .into_iter()
            .map(|(_, piece)| vec![piece.clone()])
            .collect();
        if !anim.frame_indices.is_empty() {
            frames = anim
                .frame_indices
                .iter()
                .filter_map(|&i| frames.get(i).cloned())
                .collect();
        }
        if frames.is_empty() {
            continue;
        }
        clips.insert(
            anim.name.clone(),
            CompositeClip {
                frames,
                fps: anim.frame_rate,
                looped: anim.looped,
                offset: anim.offsets,
                flip: anim.resolved_flip(),
                bounds_min: [0.0, 0.0],
                bounds_size: canvas,
            },
        );
    }
    (!clips.is_empty()).then_some(Sheet {
        clips,
        bounds: ([0.0, 0.0], canvas),
        stage_matrix: None,
        textures,
        styles: HashMap::new(),
    })
}

/// Which clip plays and where it is. A clip that is not looped holds its last frame.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Playback {
    pub(crate) clip: String,
    pub(crate) frame: usize,
    pub(crate) finished: bool,
    pub(crate) looped: bool,
    /// Shown from the last frame to the first.
    reversed: bool,
    elapsed_s: f32,
    /// First frame not reported by [`Self::crossed`] before the last step.
    from: usize,
}

impl Playback {
    pub(crate) fn start(clip: &str, looped: bool) -> Self {
        Self {
            clip: clip.to_string(),
            looped,
            ..Default::default()
        }
    }

    /// Advances by `dt_s`; `true` when the clip ended in this step.
    pub(crate) fn step(&mut self, dt_s: f32, fps: f32, len: usize) -> bool {
        self.from = self.frame + 1;
        if self.finished || len == 0 {
            return false;
        }
        let frame_s = 1.0 / fps.max(1.0);
        self.elapsed_s += dt_s;
        while self.elapsed_s >= frame_s {
            self.elapsed_s -= frame_s;
            if self.frame + 1 < len {
                self.frame += 1;
            } else if self.looped {
                self.frame = 0;
                self.from = 0;
            } else {
                self.finished = true;
                return true;
            }
        }
        false
    }

    /// The last step reached `frame` of `clip`.
    pub(crate) fn crossed(&self, clip: &str, frame: usize) -> bool {
        self.clip == clip && (self.from..=self.frame).contains(&frame)
    }
}

pub(crate) type PieceQuery<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Sprite,
        &'static mut Transform,
        &'static mut Visibility,
        &'static mut CompositeAffine2d,
        Option<&'static mut Mesh2d>,
    ),
    (With<ActorPiece>, Without<super::StillSprite>),
>;

/// Marks the entities [`Actor`] draws with.
#[derive(Component)]
pub(crate) struct ActorPiece;

/// Where and how to draw an actor.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ActorPose {
    /// Flixel position, before [`Self::scale`] grows it around its middle.
    pub(crate) pos: [f32; 2],
    pub(crate) scale: [f32; 2],
    pub(crate) alpha: f32,
}

impl ActorPose {
    pub(crate) fn at(x: f32, y: f32) -> Self {
        Self {
            pos: [x, y],
            scale: [1.0, 1.0],
            alpha: 1.0,
        }
    }
}

/// How an actor's entities are made.
#[derive(Debug, Clone, Default)]
pub(crate) struct ActorLook {
    pub(crate) z: f32,
    pub(crate) stage_matrix: bool,
    pub(crate) tint: [f32; 3],
    /// Effects of every piece, on top of its own style.
    pub(crate) fx: MenuSpriteFx,
}

/// One sprite on screen.
pub(crate) struct Actor {
    pub(crate) sheet: Arc<Sheet>,
    pub(crate) playback: Playback,
    look: ActorLook,
    pools: Vec<Vec<Entity>>,
}

impl Actor {
    /// `owner` marks every entity, for whoever removes them.
    pub(crate) fn spawn(
        commands: &mut Commands,
        sheet: Arc<Sheet>,
        look: ActorLook,
        owner: impl Component + Clone,
    ) -> Self {
        let pools = STYLES
            .iter()
            .zip(sheet.pool_sizes())
            .map(|(style, size)| {
                let mut fx = look.fx.clone();
                match style {
                    PieceStyle::Plain => {}
                    PieceStyle::Tint => {
                        let [r, g, b] = look.tint;
                        fx = fx.with(SpriteFilter::PureColor {
                            color: [r, g, b, 1.0],
                        });
                    }
                    PieceStyle::Add => fx.blend = FunkinBlendMode::AddSrgb,
                    PieceStyle::Multiply => fx.blend = FunkinBlendMode::Multiply,
                    PieceStyle::Screen => fx.blend = FunkinBlendMode::Screen,
                    PieceStyle::Overlay => {
                        fx.blend = FunkinBlendMode::Multiply;
                        fx = fx.with(SpriteFilter::PureColor {
                            color: [0.72, 0.7, 1.0, 1.0],
                        });
                    }
                }
                (0..size)
                    .map(|_| {
                        let mut entity = commands.spawn((
                            Sprite::default(),
                            Transform::from_xyz(0.0, 0.0, look.z),
                            Visibility::Hidden,
                            CompositeAffine2d::default(),
                            ActorPiece,
                            owner.clone(),
                        ));
                        if fx.config().is_some() {
                            entity.insert(fx.clone());
                        }
                        entity.id()
                    })
                    .collect()
            })
            .collect();
        Self {
            sheet,
            playback: Playback::default(),
            look,
            pools,
        }
    }

    /// Plays `clip` from its first frame; `false` when the sheet does not have it.
    pub(crate) fn play(&mut self, clip: &str) -> bool {
        let Some(found) = self.sheet.clips.get(clip) else {
            return false;
        };
        self.playback = Playback::start(clip, found.looped);
        true
    }

    /// Plays `clip` backwards, once.
    pub(crate) fn play_reversed(&mut self, clip: &str) {
        if self.play(clip) {
            self.playback.looped = false;
            self.playback.reversed = true;
        }
    }

    /// Advances the clip; `true` when it ended in this step.
    pub(crate) fn step(&mut self, dt_s: f32) -> bool {
        match self.sheet.clips.get(&self.playback.clip) {
            Some(clip) => self.playback.step(dt_s, clip.fps, clip.frames.len()),
            None => false,
        }
    }

    pub(crate) fn hide(&self, pieces: &mut PieceQuery) {
        for &entity in self.pools.iter().flatten() {
            if let Ok((_, _, mut vis, _, _)) = pieces.get_mut(entity)
                && *vis != Visibility::Hidden
            {
                *vis = Visibility::Hidden;
            }
        }
    }

    pub(crate) fn draw(&self, pieces: &mut PieceQuery, pose: ActorPose) {
        let Some(clip) = self.sheet.clips.get(&self.playback.clip) else {
            self.hide(pieces);
            return;
        };
        let index = if self.playback.reversed {
            (clip.frames.len().max(1) - 1).saturating_sub(self.playback.frame)
        } else {
            self.playback.frame
        };
        let frame = clip.frames.get(index).filter(|_| pose.alpha > 0.0);
        let (bounds_min, bounds_size) = self.sheet.bounds;
        let matrix = self.sheet.stage_matrix.filter(|_| self.look.stage_matrix);
        // Placed without `updateHitbox`: scaling keeps the sprite's middle where it was.
        let [mx, my] = matrix.map_or([1.0, 1.0], |m| [m[0], m[3]]);
        let top_left = [
            pose.pos[0] - clip.offset[0] - bounds_size[0] * mx * 0.5 * (pose.scale[0] - 1.0),
            pose.pos[1] - clip.offset[1] - bounds_size[1] * my * 0.5 * (pose.scale[1] - 1.0),
        ];
        let params = FlxAnimateTransformParams {
            bounds_min,
            bounds_size,
            top_left,
            scale: pose.scale,
            angle_deg: 0.0,
            flip: clip.flip,
            stage_matrix: self.sheet.stage_matrix,
            apply_stage_matrix: self.look.stage_matrix,
            post_stage_matrix_apply: false,
            screen_size: [SCREEN_WIDTH, SCREEN_HEIGHT],
            zoom: 1.0,
        };
        let mut used = [0; STYLES.len()];
        for (order, piece) in frame.into_iter().flatten().enumerate() {
            let style = self.sheet.style(piece);
            let Some(pool) = STYLES.iter().position(|s| *s == style) else {
                continue;
            };
            let Some(&entity) = self.pools.get(pool).and_then(|p| p.get(used[pool])) else {
                continue;
            };
            used[pool] += 1;
            let Some((image, layout)) = self
                .sheet
                .textures
                .get(piece.spritemap_idx)
                .or_else(|| self.sheet.textures.first())
            else {
                continue;
            };
            let Ok((mut sprite, mut tf, mut vis, mut affine, mesh)) = pieces.get_mut(entity) else {
                continue;
            };
            let ([x, y], cols) = compose_flx_piece_bevy_affine(piece, &params);
            if sprite.image != *image {
                sprite.image = image.clone();
            }
            let atlas = TextureAtlas {
                layout: layout.clone(),
                index: piece.sprite_index,
            };
            if sprite.texture_atlas.as_ref() != Some(&atlas) {
                sprite.texture_atlas = Some(atlas);
            }
            let color = modulate_color(Color::WHITE.with_alpha(pose.alpha), piece.color);
            if sprite.color != color {
                sprite.color = color;
            }
            let z = self.look.z + order as f32 * 0.0001;
            if tf.translation.z != z
                && let Some(mut mesh) = mesh
            {
                // Bevy sorts a 2D mesh by the z it was queued with.
                mesh.set_changed();
            }
            let translation = Vec3::new(x, y, z);
            tf.translation = translation;
            tf.scale = Vec3::new(
                Vec2::new(cols[0], cols[1]).length().max(1e-4),
                Vec2::new(cols[2], cols[3]).length().max(1e-4),
                1.0,
            );
            *affine = CompositeAffine2d {
                active: true,
                cols,
                translation,
            };
            if *vis != Visibility::Visible {
                *vis = Visibility::Visible;
            }
        }
        for (pool, used) in self.pools.iter().zip(used) {
            for &entity in pool.iter().skip(used) {
                if let Ok((_, _, mut vis, _, _)) = pieces.get_mut(entity)
                    && *vis != Visibility::Hidden
                {
                    *vis = Visibility::Hidden;
                }
            }
        }
    }

    pub(crate) fn despawn(self, commands: &mut Commands) {
        for entity in self.pools.into_iter().flatten() {
            if let Ok(mut entity) = commands.get_entity(entity) {
                entity.despawn();
            }
        }
    }
}
