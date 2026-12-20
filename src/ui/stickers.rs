//! Sticker transition: stickers cover the screen one by one, the scene changes under them,
//! then they come off in the same order. Sticker packs are JSON files in
//! `ui/loading/stickers/stickerpacks/<id>.json`.

use std::io::Read;
use std::path::{Path, PathBuf};

use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use serde::Deserialize;

use crate::core::audio::backend::{AudioPlayer, AudioSource, PlaybackMode, PlaybackSettings};
use crate::mods::ModRegistry;
use crate::ui::menu_shared::flixel_to_bevy_tl;
use crate::utils::constants::{SCREEN_HEIGHT, SCREEN_WIDTH};

pub const STICKER_PACKS_DIR: &str = "ui/loading/stickers/stickerpacks";
pub const DEFAULT_STICKER_PACK: &str = "default";
/// Sounds of packs that do not list their own.
pub const DEFAULT_STICKER_SOUNDS: &str = "ui/loading/stickers/sounds";
const STICKER_RENDER_LAYER: usize = 27;
/// Above the loading screen (100), below script errors (110) and the sound tray (200).
const STICKER_CAMERA_ORDER: isize = 105;
/// Time over which every sticker is placed (and later removed).
const STICKER_SPREAD_S: f32 = 0.9;

/// A sticker pack file. `stickers` and `sounds` entries are image/sound paths without
/// extension, or (engine addition) folders whose every PNG/OGG is used.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct StickerPackData {
    #[serde(default)]
    pub stickers: Vec<String>,
    /// Engine addition: the pack's sounds (default: `ui/loading/stickers/sounds`).
    #[serde(default)]
    pub sounds: Option<OneOrMany>,
}

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum OneOrMany {
    One(String),
    Many(Vec<String>),
}

impl OneOrMany {
    fn entries(&self) -> Vec<String> {
        match self {
            Self::One(s) => vec![s.clone()],
            Self::Many(v) => v.clone(),
        }
    }
}

/// Reads a sticker pack by id.
pub fn load_sticker_pack(mods: &ModRegistry, id: &str) -> Option<StickerPackData> {
    let id = id.trim();
    if id.is_empty() || id.contains(['/', '\\']) || id.contains("..") {
        return None;
    }
    let raw = mods
        .read_to_string(&format!("{STICKER_PACKS_DIR}/{id}.json"))
        .ok()?;
    match serde_json::from_str(raw.trim_start_matches('\u{feff}')) {
        Ok(pack) => Some(pack),
        Err(err) => {
            warn!("[Stickers] sticker pack '{id}': {err}");
            None
        }
    }
}

/// Resolves pack entries to files with extension `ext`: a folder gives its files sorted by
/// name, a file path may leave the extension out. Paths with a library prefix
/// (`shared:path`) are read without it.
fn expand_entries(mods: &ModRegistry, entries: &[String], ext: &str) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    for entry in entries {
        let rel = crate::ui::results::data::strip_library(entry).trim_end_matches('/');
        if rel.is_empty() {
            continue;
        }
        let with_ext = if rel.to_ascii_lowercase().ends_with(&format!(".{ext}")) {
            rel.to_string()
        } else {
            format!("{rel}.{ext}")
        };
        if let Some(path) = mods.resolve_file(&with_ext) {
            out.push((with_ext, path));
            continue;
        }
        if mods.resolve_dir(rel).is_some() {
            for name in mods.list_dir_entries(rel) {
                if name.to_ascii_lowercase().ends_with(&format!(".{ext}")) {
                    let file = format!("{rel}/{name}");
                    if let Some(path) = mods.resolve_file(&file) {
                        out.push((file, path));
                    }
                }
            }
        } else {
            warn!("[Stickers] '{entry}' not found");
            crate::core::missing_assets::report_unresolved(entry.clone(), "sticker not found");
        }
    }
    out
}

/// Width and height of a PNG from its header, without decoding it.
pub(crate) fn png_size(path: &Path) -> Option<[f32; 2]> {
    let mut header = [0u8; 24];
    std::fs::File::open(path)
        .ok()?
        .read_exact(&mut header)
        .ok()?;
    if &header[1..4] != b"PNG" {
        return None;
    }
    let w = u32::from_be_bytes([header[16], header[17], header[18], header[19]]);
    let h = u32::from_be_bytes([header[20], header[21], header[22], header[23]]);
    (w > 0 && h > 0).then_some([w as f32, h as f32])
}

/// Small xorshift generator: sticker layout, sounds and results animation choices.
#[derive(Debug, Clone)]
pub struct StickerRng(u64);

impl StickerRng {
    pub fn new(seed: u64) -> Self {
        Self(seed | 1)
    }

    /// Seeded from the clock.
    pub fn from_time() -> Self {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0x9E37_79B9, |d| d.as_nanos() as u64);
        Self::new(nanos ^ 0x2545_F491_4F6C_DD1D)
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Uniform in `[0, 1)`.
    pub fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }

    pub fn range_f32(&mut self, min: f32, max: f32) -> f32 {
        min + (max - min) * self.unit() as f32
    }

    /// Uniform integer in `[min, max]`.
    pub fn range_i32(&mut self, min: i32, max: i32) -> i32 {
        let span = (i64::from(max) - i64::from(min) + 1).max(1) as u64;
        (i64::from(min) + (self.next_u64() % span) as i64) as i32
    }

    pub fn index(&mut self, len: usize) -> usize {
        if len == 0 {
            0
        } else {
            (self.next_u64() % len as u64) as usize
        }
    }

    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (1..items.len()).rev() {
            let j = self.index(i + 1);
            items.swap(i, j);
        }
    }
}

/// Where and when one sticker goes.
#[derive(Debug, Clone, PartialEq)]
pub struct StickerPlacement {
    /// Index into the pack's images.
    pub image: usize,
    /// Top-left corner, screen pixels from the top-left.
    pub top_left: [f32; 2],
    /// Clockwise degrees.
    pub angle_deg: f32,
    /// Seconds from the start of the transition (and of its removal).
    pub timing_s: f32,
    /// Seconds after appearing that the sticker "pops" to `pop_scale`.
    pub pop_delay_s: f32,
    pub pop_scale: f32,
}

/// Lays stickers over the whole screen in rows, shuffles their order and ends with one
/// sticker in the centre. `sizes` are the pack images' sizes.
pub fn plan_stickers(sizes: &[[f32; 2]], rng: &mut StickerRng) -> Vec<StickerPlacement> {
    if sizes.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let (mut x, mut y) = (-100.0_f32, -100.0_f32);
    while x <= SCREEN_WIDTH {
        let image = rng.index(sizes.len());
        let width = sizes[image][0].max(2.0);
        out.push(StickerPlacement {
            image,
            top_left: [x, y],
            angle_deg: rng.range_i32(-60, 70) as f32,
            timing_s: 0.0,
            pop_delay_s: 0.0,
            pop_scale: 1.0,
        });
        x += width * 0.5;
        if x >= SCREEN_WIDTH && y <= SCREEN_HEIGHT {
            x = -100.0;
            y += rng.range_f32(70.0, 120.0);
        }
    }
    rng.shuffle(&mut out);
    let image = rng.index(sizes.len());
    let [w, h] = sizes[image];
    out.push(StickerPlacement {
        image,
        top_left: [(SCREEN_WIDTH - w) * 0.5, (SCREEN_HEIGHT - h) * 0.5],
        angle_deg: 0.0,
        timing_s: 0.0,
        pop_delay_s: 0.0,
        pop_scale: 1.0,
    });
    let count = out.len();
    for (i, sticker) in out.iter_mut().enumerate() {
        sticker.timing_s = i as f32 / count as f32 * STICKER_SPREAD_S;
        let frames = if i + 1 == count {
            2
        } else {
            rng.range_i32(0, 2)
        };
        sticker.pop_delay_s = frames as f32 / 24.0;
        sticker.pop_scale = rng.range_f32(0.97, 1.02);
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Phase {
    #[default]
    Idle,
    Covering,
    /// Every sticker is down; waiting for the scene change.
    Covered,
    Uncovering,
}

struct LiveSticker {
    entity: Entity,
    placement: StickerPlacement,
    shown: bool,
    popped: bool,
}

#[derive(Component)]
struct StickerVisual;

#[derive(Component)]
struct StickerCamera;

/// The running sticker transition. Start it with [`StickerTransition::start`]; once
/// [`StickerTransition::take_covered`] reports the screen covered, change the scene and call
/// [`StickerTransition::uncover`].
#[derive(Resource)]
pub struct StickerTransition {
    phase: Phase,
    elapsed_s: f32,
    stickers: Vec<LiveSticker>,
    sounds: Vec<Handle<AudioSource>>,
    camera: Option<Entity>,
    rng: StickerRng,
    covered: bool,
}

impl Default for StickerTransition {
    fn default() -> Self {
        Self {
            phase: Phase::Idle,
            elapsed_s: 0.0,
            stickers: Vec::new(),
            sounds: Vec::new(),
            camera: None,
            rng: StickerRng::from_time(),
            covered: false,
        }
    }
}

impl StickerTransition {
    pub fn is_active(&self) -> bool {
        self.phase != Phase::Idle
    }

    /// Starts covering the screen with the stickers of `pack_id` (`default` when it cannot
    /// be read). Returns `false`, starting nothing, when the pack has no usable image.
    pub fn start(
        &mut self,
        commands: &mut Commands,
        mods: &ModRegistry,
        asset_server: &AssetServer,
        pack_id: &str,
    ) -> bool {
        self.clear(commands);
        let pack = load_sticker_pack(mods, pack_id)
            .or_else(|| {
                warn!(
                    "[Stickers] sticker pack '{pack_id}' not found, using '{DEFAULT_STICKER_PACK}'"
                );
                load_sticker_pack(mods, DEFAULT_STICKER_PACK)
            })
            .unwrap_or_default();
        let images: Vec<(String, [f32; 2])> = expand_entries(mods, &pack.stickers, "png")
            .into_iter()
            .filter_map(|(rel, path)| png_size(&path).map(|size| (rel, size)))
            .collect();
        if images.is_empty() {
            return false;
        }
        let sound_entries = pack.sounds.as_ref().map_or_else(
            || vec![DEFAULT_STICKER_SOUNDS.to_string()],
            OneOrMany::entries,
        );
        self.sounds = expand_entries(mods, &sound_entries, "ogg")
            .into_iter()
            .map(|(_, path)| asset_server.load(mods.to_asset_server_path(&path)))
            .collect();

        let textures: Vec<Handle<Image>> = images
            .iter()
            .map(|(rel, _)| {
                let srv = mods
                    .resolve_asset_server_path(rel)
                    .unwrap_or_else(|| rel.clone());
                crate::core::render::texture_quality::load_texture(
                    asset_server,
                    srv,
                    crate::core::render::texture_quality::TextureLoad::PLAIN,
                )
            })
            .collect();
        let sizes: Vec<[f32; 2]> = images.iter().map(|(_, s)| *s).collect();
        let plan = plan_stickers(&sizes, &mut self.rng);

        let layer = RenderLayers::layer(STICKER_RENDER_LAYER);
        self.camera = Some(
            commands
                .spawn((
                    Camera2d,
                    Camera {
                        order: STICKER_CAMERA_ORDER,
                        clear_color: ClearColorConfig::None,
                        ..default()
                    },
                    Msaa::Off,
                    layer.clone(),
                    StickerCamera,
                ))
                .id(),
        );
        for (i, placement) in plan.into_iter().enumerate() {
            let size = sizes.get(placement.image).copied().unwrap_or([1.0, 1.0]);
            let Some(texture) = textures.get(placement.image) else {
                continue;
            };
            let [x, y] = placement.top_left;
            let entity = commands
                .spawn((
                    Sprite::from_image(texture.clone()),
                    Transform {
                        translation: flixel_to_bevy_tl(
                            x + size[0] * 0.5,
                            y + size[1] * 0.5,
                            1.0 + i as f32 * 0.001,
                        ),
                        rotation: Quat::from_rotation_z(-placement.angle_deg.to_radians()),
                        scale: Vec3::ONE,
                    },
                    Visibility::Hidden,
                    layer.clone(),
                    StickerVisual,
                ))
                .id();
            self.stickers.push(LiveSticker {
                entity,
                placement,
                shown: false,
                popped: false,
            });
        }
        self.phase = Phase::Covering;
        self.elapsed_s = 0.0;
        self.covered = false;
        true
    }

    /// `true` once, when the last sticker is down.
    pub fn take_covered(&mut self) -> bool {
        std::mem::take(&mut self.covered)
    }

    /// Starts taking the stickers off.
    pub fn uncover(&mut self) {
        if self.phase == Phase::Covered || self.phase == Phase::Covering {
            self.phase = Phase::Uncovering;
            self.elapsed_s = 0.0;
        }
    }

    fn clear(&mut self, commands: &mut Commands) {
        for sticker in self.stickers.drain(..) {
            commands.entity(sticker.entity).despawn();
        }
        if let Some(cam) = self.camera.take() {
            commands.entity(cam).despawn();
        }
        self.sounds.clear();
        self.phase = Phase::Idle;
        self.covered = false;
    }

    fn play_sound(&mut self, commands: &mut Commands) {
        if self.sounds.is_empty() {
            return;
        }
        let idx = self.rng.index(self.sounds.len());
        if let Some(sound) = self.sounds.get(idx) {
            commands.spawn((
                AudioPlayer(sound.clone()),
                PlaybackSettings {
                    mode: PlaybackMode::Despawn,
                    ..default()
                },
                crate::core::audio::backend::AudioRoute::UI,
            ));
        }
    }
}

fn tick_sticker_transition(
    time: Res<Time>,
    mut commands: Commands,
    mut transition: ResMut<StickerTransition>,
    mut visuals: Query<(&mut Transform, &mut Visibility), With<StickerVisual>>,
) {
    if !transition.is_active() || transition.phase == Phase::Covered {
        return;
    }
    let dt = time.delta_secs().min(0.1);
    transition.elapsed_s += dt;
    let elapsed = transition.elapsed_s;
    let count = transition.stickers.len();
    let mut sounds = 0;
    let mut done = false;
    match transition.phase {
        Phase::Covering => {
            for (i, sticker) in transition.stickers.iter_mut().enumerate() {
                let p = &sticker.placement;
                if !sticker.shown && elapsed >= p.timing_s {
                    sticker.shown = true;
                    sounds += 1;
                    if let Ok((_, mut vis)) = visuals.get_mut(sticker.entity) {
                        *vis = Visibility::Visible;
                    }
                }
                if sticker.shown && !sticker.popped && elapsed >= p.timing_s + p.pop_delay_s {
                    sticker.popped = true;
                    if let Ok((mut tf, _)) = visuals.get_mut(sticker.entity) {
                        tf.scale = Vec3::new(p.pop_scale, p.pop_scale, 1.0);
                    }
                    if i + 1 == count {
                        done = true;
                    }
                }
            }
            if done || count == 0 {
                transition.phase = Phase::Covered;
                transition.covered = true;
            }
        }
        Phase::Uncovering => {
            for (i, sticker) in transition.stickers.iter_mut().enumerate() {
                if sticker.shown && elapsed >= sticker.placement.timing_s {
                    sticker.shown = false;
                    sounds += 1;
                    if let Ok((_, mut vis)) = visuals.get_mut(sticker.entity) {
                        *vis = Visibility::Hidden;
                    }
                    if i + 1 == count {
                        done = true;
                    }
                }
            }
            if done || transition.stickers.iter().all(|s| !s.shown) {
                transition.clear(&mut commands);
            }
        }
        Phase::Idle | Phase::Covered => {}
    }
    for _ in 0..sounds.min(4) {
        transition.play_sound(&mut commands);
    }
}

pub struct StickerTransitionPlugin;

impl Plugin for StickerTransitionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<StickerTransition>()
            .add_systems(Update, tick_sticker_transition);
    }
}
