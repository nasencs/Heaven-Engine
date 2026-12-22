//! Central texture loading (docs/PERFORMANCE-PLAN.md tasks 1.2 and 3.3).
//!
//! Every gameplay/UI texture goes through [`load_texture`]:
//! - Textures are **GPU-only** (`RenderAssetUsages::RENDER_WORLD`): Bevy drops the CPU-side
//!   pixels right after the upload. The `Image` entry stays in `Assets<Image>` with its size and
//!   format, but `data` becomes `None`, so nothing may read or mutate pixels afterwards.
//! - The sampler is chosen at load time (`nearest` for pixel art). Mutating an uploaded
//!   GPU-only image (for example `images.get_mut(..).sampler = ..`) cannot work: the data is
//!   already gone. [`ensure_nearest_sampler`] only exists as a fallback for textures that are
//!   loaded elsewhere without the flag.
//! - Every texture drawn with linear filtering (all but pixel art) is decoded here and gets an
//!   alpha bleed pass ([`bleed_transparent_rgb`]) so filtering never mixes the colour hidden in
//!   transparent texels into sprite edges. Only `nearest` textures use Bevy's loader directly.
//! - With `TextureQuality::Compressed` (and `Low`, see below) non-pixel-art textures are
//!   encoded to BC3 (DXT5) sRGB on a background task and cached on disk under
//!   `userdata/texture-cache/`. Source assets are never modified.
//!
//! BC textures need dimensions that are multiples of 4. Padding (transparent pixels at the
//! bottom/right) keeps the mapping of pixel rects to screen unchanged, because Bevy computes
//! sprite UVs as `rect / gpu_image_size`. It does change the size of the whole image, so only
//! textures declared [`TextureLoad::atlas_only`] (drawn only through `TextureAtlas`/`rect`, size
//! never read on the CPU) are padded. Other textures are compressed only when their size is
//! already a multiple of 4, otherwise they stay RGBA8 (still GPU-only).
//!
//! `Low` (half resolution) is not implemented: atlas layouts and sprite sizes are built by many
//! callers in pixel units of the full-size sheet, so halving the texture centrally would change
//! what is drawn. `Low` currently behaves exactly like `Compressed` (logged once).
//!
//! The quality setting is read when a texture is loaded, so a change applies to textures
//! loaded afterwards (next song or menu load).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use bevy::asset::{AssetPath, RenderAssetUsages, StrongHandle};
use bevy::image::{
    CompressedImageFormatSupport, CompressedImageFormats, ImageFilterMode, ImageLoaderSettings,
    ImageSampler, ImageType,
};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::tasks::AsyncComputeTaskPool;
use thiserror::Error;

use crate::core::preferences::{TextureQuality, UserPreferences};
use crate::play::notes::effects::blend_alpha::convert_screen_image_to_alpha;

/// Bumped whenever the encoder, its parameters or the cache file layout change, so old cache
/// entries are ignored.
pub(crate) const TEXTURE_ENCODER_VERSION: u32 = 2;
const CACHE_MAGIC: &[u8; 8] = b"OXTEXC01";
const CACHE_EXTENSION: &str = "oxtex";
/// Below this many 4x4 blocks a texture is encoded on the calling thread only.
const PARALLEL_MIN_BLOCKS: usize = 4096;
const MAX_ENCODE_THREADS: usize = 8;
/// Below this many pixels the alpha bleed pass runs on the calling thread only.
const BLEED_PARALLEL_MIN_PIXELS: usize = 1 << 20;

/// How a texture is used, which decides its sampler and whether it may be compressed/padded.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct TextureLoad {
    /// Pixel art: nearest sampler, never compressed.
    pub nearest: bool,
    /// Never compress (pixel art drawn with the default sampler, or content whose exact
    /// pixels matter).
    pub keep_uncompressed: bool,
    /// Drawn only through atlas rects (`TextureAtlas` or `Sprite::rect`) and its size is never
    /// read on the CPU, so padding to a multiple of 4 for BC is invisible.
    pub atlas_only: bool,
    /// Convert black-keyed screen/additive sheets to luminance alpha before upload
    /// (`blend_alpha::convert_screen_image_to_alpha`).
    pub screen_to_alpha: bool,
    /// The image has a faint, bright halo right against an opaque, darker shape: run
    /// [`soften_halo_edges`] before upload.
    pub soften_halo: bool,
}

impl TextureLoad {
    /// A plain sprite texture (whole image drawn, size may be read on the CPU).
    pub(crate) const PLAIN: Self = Self {
        nearest: false,
        keep_uncompressed: false,
        atlas_only: false,
        screen_to_alpha: false,
        soften_halo: false,
    };

    /// A plain texture; pixel art gets the nearest sampler and stays uncompressed.
    pub(crate) fn plain(pixel_nearest: bool) -> Self {
        Self {
            nearest: pixel_nearest,
            ..Self::PLAIN
        }
    }

    /// An atlas sheet (Sparrow/Packer/Animate spritemap, noteskin sheets).
    pub(crate) fn atlas(pixel_nearest: bool) -> Self {
        Self {
            nearest: pixel_nearest,
            atlas_only: true,
            ..Self::PLAIN
        }
    }

    pub(crate) fn compressible(self) -> bool {
        !self.nearest && !self.keep_uncompressed
    }

    fn sampler(self) -> ImageSampler {
        if self.nearest {
            ImageSampler::nearest()
        } else {
            ImageSampler::Default
        }
    }

    fn bits(self) -> u8 {
        u8::from(self.nearest)
            | (u8::from(self.keep_uncompressed) << 1)
            | (u8::from(self.atlas_only) << 2)
            | (u8::from(self.screen_to_alpha) << 3)
            | (u8::from(self.soften_halo) << 4)
    }
}

/// GPU encoding actually used for a texture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum TextureEncoding {
    Rgba8,
    Bc3,
}

impl TextureEncoding {
    fn tag(self) -> &'static str {
        match self {
            Self::Rgba8 => "rgba8",
            Self::Bc3 => "bc3",
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Policy (requested quality + device support), synced from the ECS once per frame.
// ---------------------------------------------------------------------------------------------

const QUALITY_HIGH: u8 = 0;
const QUALITY_COMPRESSED: u8 = 1;
const QUALITY_LOW: u8 = 2;
const BC_UNKNOWN: u8 = 0;
const BC_YES: u8 = 1;
const BC_NO: u8 = 2;

// Global because texture loads happen in many places that only receive `&AssetServer`. The
// values are written by `sync_texture_quality` (PreStartup + First) and only read elsewhere.
static REQUESTED_QUALITY: AtomicU8 = AtomicU8::new(QUALITY_HIGH);
static BC_SUPPORT: AtomicU8 = AtomicU8::new(BC_UNKNOWN);
static LOW_FALLBACK_LOGGED: AtomicBool = AtomicBool::new(false);
static NO_BC_LOGGED: AtomicBool = AtomicBool::new(false);

fn quality_to_u8(q: TextureQuality) -> u8 {
    match q {
        TextureQuality::High => QUALITY_HIGH,
        TextureQuality::Compressed => QUALITY_COMPRESSED,
        TextureQuality::Low => QUALITY_LOW,
    }
}

fn quality_from_u8(v: u8) -> TextureQuality {
    match v {
        QUALITY_COMPRESSED => TextureQuality::Compressed,
        QUALITY_LOW => TextureQuality::Low,
        _ => TextureQuality::High,
    }
}

/// Encoding for a requested quality. `bc_supported == None` (no render device, e.g. tests or
/// headless) and `Some(false)` fall back to RGBA8.
pub(crate) fn encoding_for(
    requested: TextureQuality,
    bc_supported: Option<bool>,
) -> TextureEncoding {
    if requested == TextureQuality::High {
        return TextureEncoding::Rgba8;
    }
    if bc_supported != Some(true) {
        if bc_supported == Some(false) && !NO_BC_LOGGED.swap(true, Ordering::Relaxed) {
            warn!(
                "[Textures] textureQuality={} requested, but the GPU does not support BC \
                 texture compression: using High",
                requested.as_str()
            );
        }
        return TextureEncoding::Rgba8;
    }
    if requested == TextureQuality::Low && !LOW_FALLBACK_LOGGED.swap(true, Ordering::Relaxed) {
        info!(
            "[Textures] textureQuality=Low is not implemented yet (half resolution needs scaled \
             atlas layouts); using Compressed"
        );
    }
    TextureEncoding::Bc3
}

fn current_encoding() -> TextureEncoding {
    let requested = quality_from_u8(REQUESTED_QUALITY.load(Ordering::Relaxed));
    let bc = match BC_SUPPORT.load(Ordering::Relaxed) {
        BC_YES => Some(true),
        BC_NO => Some(false),
        _ => None,
    };
    encoding_for(requested, bc)
}

/// Registers [`sync_texture_quality`].
pub struct TextureQualityPlugin;

impl Plugin for TextureQualityPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PreStartup, sync_texture_quality)
            .add_systems(First, sync_texture_quality);
    }
}

/// Copies the texture quality preference and the device's BC support into the loader policy.
/// Cheap per frame: the preferences snapshot is only taken when their revision changes.
pub fn sync_texture_quality(
    prefs: Option<Res<UserPreferences>>,
    support: Option<Res<CompressedImageFormatSupport>>,
    mut seen_rev: Local<Option<u64>>,
) {
    if let Some(support) = support {
        let v = if support.0.contains(CompressedImageFormats::BC) {
            BC_YES
        } else {
            BC_NO
        };
        BC_SUPPORT.store(v, Ordering::Relaxed);
    }
    if let Some(prefs) = prefs {
        let rev = prefs.revision();
        if *seen_rev != Some(rev) {
            *seen_rev = Some(rev);
            let q = prefs.snapshot().texture_quality;
            REQUESTED_QUALITY.store(quality_to_u8(q), Ordering::Relaxed);
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Loading
// ---------------------------------------------------------------------------------------------

/// Loads a texture GPU-only with the sampler and encoding described by `opts` and the current
/// texture quality. See the module docs.
pub(crate) fn load_texture(
    asset_server: &AssetServer,
    path: impl Into<String>,
    opts: TextureLoad,
) -> Handle<Image> {
    let path = path.into();
    let encoding = if opts.compressible() {
        current_encoding()
    } else {
        TextureEncoding::Rgba8
    };
    // Only pixel art keeps Bevy's own loader: every filtered texture needs the alpha bleed
    // pass of `prepare_texture`.
    if encoding == TextureEncoding::Rgba8 && !opts.screen_to_alpha && opts.nearest {
        return load_with_image_loader(asset_server, path, opts.nearest);
    }
    load_processed(asset_server, path, opts, encoding)
}

/// Bevy's own image loader with GPU-only usage and the sampler set at load time.
fn load_with_image_loader(
    asset_server: &AssetServer,
    path: String,
    pixel_nearest: bool,
) -> Handle<Image> {
    asset_server
        .load_builder()
        .with_settings(move |s: &mut ImageLoaderSettings| {
            s.asset_usage = RenderAssetUsages::RENDER_WORLD;
            if pixel_nearest {
                s.sampler = ImageSampler::nearest();
            }
        })
        .load(path)
}

type ProcessedKey = (String, TextureLoad, TextureEncoding);

/// Live handles of textures created through `add_async`, so loading the same path twice shares
/// one GPU texture like `AssetServer::load` does. Holds weak references only. The map is global
/// but asset ids are per `AssetServer`: `load_processed` only reuses a handle that the calling
/// server owns (several apps run side by side in the unit tests).
fn processed_handles() -> &'static Mutex<HashMap<ProcessedKey, Weak<StrongHandle>>> {
    static MAP: OnceLock<Mutex<HashMap<ProcessedKey, Weak<StrongHandle>>>> = OnceLock::new();
    MAP.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Forgets shared processed handles for `path` so the next load reads the file again (hot
/// reload). Entities keep their current texture until they are rebuilt.
pub(crate) fn forget_processed_texture(path: &str) {
    let mut map = processed_handles()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    map.retain(|(p, _, _), _| p != path);
}

fn load_processed(
    asset_server: &AssetServer,
    path: String,
    opts: TextureLoad,
    encoding: TextureEncoding,
) -> Handle<Image> {
    let key: ProcessedKey = (path.clone(), opts, encoding);
    let mut map = processed_handles()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(strong) = map.get(&key).and_then(Weak::upgrade)
        && owned_by(asset_server, &strong)
    {
        return Handle::Strong(strong);
    }
    let server = asset_server.clone();
    let cache_dir = (encoding == TextureEncoding::Bc3)
        .then(default_cache_dir)
        .flatten();
    let job_path = path.clone();
    // `add_async` registers the handle with this server as `Loading`, so
    // `PlayPreloadTracker` waits on it through `AssetServer::get_load_state`.
    let handle = asset_server.add_async(async move {
        let bytes = read_asset_bytes(&server, &job_path)
            .await
            .inspect_err(|err| {
                crate::core::missing_assets::report_missing(job_path.clone(), err.reason());
            })?;
        let job = move || {
            let started = std::time::Instant::now();
            let prepared = prepare_texture(&job_path, &bytes, opts, encoding, cache_dir.as_deref())
                .inspect_err(|err| {
                    crate::core::missing_assets::report_missing(job_path.clone(), err.reason());
                })?;
            let ms = started.elapsed().as_secs_f64() * 1000.0;
            match prepared.from {
                // First-time encodes are paid once per file and quality: worth an info line.
                PreparedFrom::Encoded => {
                    info!("[Textures] encoded {job_path} to BC3 in {ms:.1} ms")
                }
                PreparedFrom::Cache => debug!("[Textures] cache hit {job_path} in {ms:.1} ms"),
                PreparedFrom::Uncompressed => {
                    debug!("[Textures] prepared {job_path} in {ms:.1} ms")
                }
            }
            Ok::<Image, TextureError>(prepared.image)
        };
        match AsyncComputeTaskPool::try_get() {
            Some(pool) => pool.spawn(async move { job() }).await,
            None => job(),
        }
    });
    if let Handle::Strong(strong) = &handle {
        if map.len() > 256 {
            map.retain(|_, weak| weak.strong_count() > 0);
        }
        map.insert(key, Arc::downgrade(strong));
    }
    handle
}

/// `true` when `strong` is the live handle `asset_server` holds for its id, i.e. it was created
/// by this server and not by another app's server that happens to use the same asset index.
fn owned_by(asset_server: &AssetServer, strong: &Arc<StrongHandle>) -> bool {
    let id = Handle::<Image>::Strong(Arc::clone(strong)).id();
    matches!(
        asset_server.get_id_handle(id),
        Some(Handle::Strong(own)) if Arc::ptr_eq(&own, strong)
    )
}

fn default_cache_dir() -> Option<PathBuf> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| Some(heaven_app::resolve_user_paths().texture_cache_dir()))
        .clone()
}

async fn read_asset_bytes(server: &AssetServer, path: &str) -> Result<Vec<u8>, TextureError> {
    let asset_path =
        AssetPath::try_parse(path).map_err(|e| TextureError::Path(format!("{path}: {e}")))?;
    let source = server
        .get_source(asset_path.source().clone())
        .map_err(|e| TextureError::Path(format!("{path}: {e}")))?;
    let mut reader = source
        .reader()
        .read(asset_path.path())
        .await
        .map_err(|e| match e {
            bevy::asset::io::AssetReaderError::NotFound(_) => TextureError::NotFound(path.into()),
            other => TextureError::Read(format!("{path}: {other}")),
        })?;
    let mut bytes = Vec::new();
    reader
        .read_to_end(&mut bytes)
        .await
        .map_err(|e| TextureError::Read(format!("{path}: {e}")))?;
    Ok(bytes)
}

#[derive(Debug, Error)]
pub(crate) enum TextureError {
    #[error("invalid texture path {0}")]
    Path(String),
    #[error("texture not found: {0}")]
    NotFound(String),
    #[error("could not read texture {0}")]
    Read(String),
    #[error("could not decode texture {path}: {message}")]
    Decode { path: String, message: String },
}

impl TextureError {
    /// Short reason for the error panel.
    pub(crate) fn reason(&self) -> String {
        match self {
            Self::NotFound(_) => "not found".to_string(),
            Self::Path(detail) | Self::Read(detail) => detail.clone(),
            Self::Decode { message, .. } => format!("cannot decode: {message}"),
        }
    }
}

/// Where a prepared texture came from (for tests and timing logs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PreparedFrom {
    /// Decoded and kept as RGBA8.
    Uncompressed,
    /// Decoded and encoded to BC3 now.
    Encoded,
    /// Read from the BC3 disk cache.
    Cache,
}

pub(crate) struct PreparedTexture {
    pub image: Image,
    pub from: PreparedFrom,
}

/// CPU part of a processed load: optional disk-cache hit, decode, screen-to-alpha conversion,
/// BC3 padding/encoding and cache write. The returned image is GPU-only.
pub(crate) fn prepare_texture(
    asset_path: &str,
    bytes: &[u8],
    opts: TextureLoad,
    encoding: TextureEncoding,
    cache_dir: Option<&Path>,
) -> Result<PreparedTexture, TextureError> {
    let key =
        (encoding == TextureEncoding::Bc3).then(|| cache_key(asset_path, bytes, opts, encoding));
    if let (Some(dir), Some(key)) = (cache_dir, key.as_ref())
        && let Some(image) = read_cache(dir, key, opts.sampler())
    {
        return Ok(PreparedTexture {
            image,
            from: PreparedFrom::Cache,
        });
    }

    let ext = Path::new(asset_path)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_else(|| "png".to_string());
    let mut image = Image::from_buffer(
        bytes,
        ImageType::Extension(&ext),
        CompressedImageFormats::NONE,
        true,
        opts.sampler(),
        RenderAssetUsages::RENDER_WORLD,
    )
    .map_err(|e| TextureError::Decode {
        path: asset_path.to_string(),
        message: e.to_string(),
    })?;
    if opts.screen_to_alpha {
        convert_screen_image_to_alpha(&mut image);
    }
    if !opts.nearest
        && matches!(
            image.texture_descriptor.format,
            TextureFormat::Rgba8UnormSrgb | TextureFormat::Rgba8Unorm
        )
    {
        let (width, height) = (image.width(), image.height());
        if let Some(data) = image.data.as_mut() {
            if opts.soften_halo {
                soften_halo_edges(data, width, height);
            }
            bleed_transparent_rgb(data, width, height);
        }
    }
    let uncompressed = |image: Image| PreparedTexture {
        image,
        from: PreparedFrom::Uncompressed,
    };
    let Some(key) = key else {
        return Ok(uncompressed(image));
    };
    if image.texture_descriptor.format != TextureFormat::Rgba8UnormSrgb {
        return Ok(uncompressed(image));
    }
    let (width, height) = (image.width(), image.height());
    if !opts.atlas_only && (!width.is_multiple_of(4) || !height.is_multiple_of(4)) {
        return Ok(uncompressed(image));
    }
    let Some(rgba) = image.data.take() else {
        return Ok(uncompressed(image));
    };
    let Some((padded, pw, ph)) = pad_to_block_multiple(rgba, width, height) else {
        return Err(TextureError::Decode {
            path: asset_path.to_string(),
            message: "pixel data does not match the image size".to_string(),
        });
    };
    let Some(bc3) = encode_bc3(&padded, pw, ph) else {
        return Err(TextureError::Decode {
            path: asset_path.to_string(),
            message: "BC3 encoding failed".to_string(),
        });
    };
    drop(padded);
    if let Some(dir) = cache_dir {
        write_cache(dir, &key, pw, ph, &bc3);
    }
    Ok(PreparedTexture {
        image: bc3_image(bc3, pw, ph, opts.sampler()),
        from: PreparedFrom::Encoded,
    })
}

/// Texels this faint may take their neighbours' colour in [`soften_halo_edges`].
const HALO_MAX_ALPHA: u8 = 32;

/// Gives every faint texel that touches a much more opaque one the alpha-weighted average
/// colour of its 3x3 block, keeping its alpha.
///
/// Straight-alpha filtering mixes colours without weighting them by alpha, so a barely visible
/// bright glow next to an opaque dark edge draws a bright line halfway between the two texels.
/// [`bleed_transparent_rgb`] only handles fully transparent texels. Changing the colour of a
/// texel that is at most 12 % opaque cannot be seen. Returns `false` on a size mismatch.
pub(crate) fn soften_halo_edges(rgba: &mut [u8], width: u32, height: u32) -> bool {
    let (w, h) = (width as usize, height as usize);
    if w == 0 || h == 0 || w.checked_mul(h).and_then(|n| n.checked_mul(4)) != Some(rgba.len()) {
        return false;
    }
    let mut updates = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let at = (y * w + x) * 4;
            let Some(alpha) = rgba.get(at + 3).copied() else {
                continue;
            };
            if alpha == 0 || alpha > HALO_MAX_ALPHA {
                continue;
            }
            let mut sum = [0u32; 3];
            let mut weight = 0u32;
            let mut strongest = 0;
            for ny in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                for nx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                    let n = (ny * w + nx) * 4;
                    let Some(&[r, g, b, a]) = rgba.get(n..n + 4) else {
                        continue;
                    };
                    strongest = strongest.max(a);
                    let a = u32::from(a);
                    for (total, c) in sum.iter_mut().zip([r, g, b]) {
                        *total += u32::from(c) * a;
                    }
                    weight += a;
                }
            }
            if u32::from(strongest) < u32::from(alpha) * 4 || weight == 0 {
                continue;
            }
            // Each channel is at most 255 * weight / weight, so the casts cannot truncate.
            updates.push((at, sum.map(|c| ((c + weight / 2) / weight) as u8)));
        }
    }
    for (at, rgb) in updates {
        if let Some(px) = rgba.get_mut(at..at + 3) {
            px.copy_from_slice(&rgb);
        }
    }
    true
}

/// Alpha bleeding: gives every fully transparent texel that touches a visible one the
/// alpha-weighted average colour of its visible 8-neighbours, keeping its alpha at 0.
///
/// Sprites blend straight (non-premultiplied) alpha, and bilinear filtering mixes the colour of
/// transparent texels into the edges. Exporters usually store white or black there, which gives
/// light or dark fringes whenever a sprite is scaled or sits between pixels (Flixel/OpenFL use
/// premultiplied textures and never show it). Visible pixels are not changed, and transparent
/// texels stay invisible because every blend mode weights colour by alpha
/// (`funkin_sprite.wesl` premultiplies before the Multiply/Screen blend states). One texel is
/// enough for bilinear sampling. Returns `false` when `rgba` does not match the size.
pub(crate) fn bleed_transparent_rgb(rgba: &mut [u8], width: u32, height: u32) -> bool {
    let (w, h) = (width as usize, height as usize);
    if w == 0 || h == 0 || w.checked_mul(h).and_then(|n| n.checked_mul(4)) != Some(rgba.len()) {
        return false;
    }
    let threads = if w * h < BLEED_PARALLEL_MIN_PIXELS {
        1
    } else {
        std::thread::available_parallelism()
            .map_or(1, |n| n.get())
            .clamp(1, MAX_ENCODE_THREADS)
            .min(h)
    };
    // Updates are collected first and written afterwards: they only touch transparent texels
    // and only read visible ones, but the strips must share the whole image read-only.
    let source: &[u8] = rgba;
    let mut updates = Vec::new();
    if threads <= 1 {
        updates.push(bleed_rows(source, w, h, 0..h));
    } else {
        let rows_per_strip = h.div_ceil(threads);
        std::thread::scope(|scope| {
            let mut jobs = Vec::new();
            for y0 in (0..h).step_by(rows_per_strip) {
                let rows = y0..(y0 + rows_per_strip).min(h);
                let spawned = std::thread::Builder::new()
                    .name("heaven-bleed".to_string())
                    .spawn_scoped(scope, {
                        let rows = rows.clone();
                        move || bleed_rows(source, w, h, rows)
                    });
                match spawned {
                    Ok(job) => jobs.push(job),
                    Err(err) => {
                        warn!("[Textures] could not spawn an alpha bleed thread: {err}");
                        updates.push(bleed_rows(source, w, h, rows));
                    }
                }
            }
            for job in jobs {
                match job.join() {
                    Ok(strip) => updates.push(strip),
                    Err(_) => warn!("[Textures] an alpha bleed thread panicked"),
                }
            }
        });
    }
    for (at, rgb) in updates.into_iter().flatten() {
        if let Some(px) = rgba.get_mut(at..at + 3) {
            px.copy_from_slice(&rgb);
        }
    }
    true
}

/// Bleed colours for the transparent texels of `rows`, as (byte offset, rgb) pairs.
/// `rgba.len() == w * h * 4` is checked by the caller.
fn bleed_rows(
    rgba: &[u8],
    w: usize,
    h: usize,
    rows: std::ops::Range<usize>,
) -> Vec<(usize, [u8; 3])> {
    let mut out = Vec::new();
    for y in rows {
        for x in 0..w {
            let at = (y * w + x) * 4;
            if rgba.get(at + 3) != Some(&0) {
                continue;
            }
            let mut sum = [0u32; 3];
            let mut weight = 0u32;
            for ny in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                for nx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                    let n = (ny * w + nx) * 4;
                    let Some(&[r, g, b, a]) = rgba.get(n..n + 4) else {
                        continue;
                    };
                    if a == 0 {
                        continue;
                    }
                    let a = u32::from(a);
                    sum[0] += u32::from(r) * a;
                    sum[1] += u32::from(g) * a;
                    sum[2] += u32::from(b) * a;
                    weight += a;
                }
            }
            if weight == 0 {
                continue;
            }
            // Each channel is at most 255 * weight / weight, so the casts cannot truncate.
            let rgb = sum.map(|c| ((c + weight / 2) / weight) as u8);
            if rgba.get(at..at + 3) != Some(&rgb[..]) {
                out.push((at, rgb));
            }
        }
    }
    out
}

/// Builds a GPU-only BC3 sRGB image. `width`/`height` must be multiples of 4.
pub(crate) fn bc3_image(data: Vec<u8>, width: u32, height: u32, sampler: ImageSampler) -> Image {
    let mut image = Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Bc3RgbaUnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = sampler;
    image
}

/// Pads RGBA8 pixels with transparent texels at the right/bottom up to a multiple of 4.
/// Texel `(x, y)` of the source stays at `(x, y)`. Returns `None` if `rgba` is too short.
pub(crate) fn pad_to_block_multiple(
    mut rgba: Vec<u8>,
    width: u32,
    height: u32,
) -> Option<(Vec<u8>, u32, u32)> {
    if width == 0 || height == 0 {
        return None;
    }
    let (w, h) = (width as usize, height as usize);
    let src_row = w.checked_mul(4)?;
    let expected = src_row.checked_mul(h)?;
    if rgba.len() < expected {
        return None;
    }
    let pw = width.div_ceil(4).checked_mul(4)?;
    let ph = height.div_ceil(4).checked_mul(4)?;
    if pw == width && ph == height {
        rgba.truncate(expected);
        return Some((rgba, width, height));
    }
    let dst_row = (pw as usize).checked_mul(4)?;
    let dst_len = dst_row.checked_mul(ph as usize)?;
    let mut out = vec![0u8; dst_len];
    for (dst, src) in out
        .chunks_exact_mut(dst_row)
        .zip(rgba.chunks_exact(src_row))
    {
        if let (Some(d), Some(s)) = (dst.get_mut(..src_row), src.get(..src_row)) {
            d.copy_from_slice(s);
        }
    }
    Some((out, pw, ph))
}

fn bc3_params() -> texpresso::Params {
    texpresso::Params {
        algorithm: texpresso::Algorithm::RangeFit,
        // Sprites are alpha blended: weigh colour by alpha so fully transparent texels do not
        // pull the block endpoints.
        weigh_colour_by_alpha: true,
        ..texpresso::Params::default()
    }
}

/// Encodes RGBA8 to BC3 (DXT5). `width`/`height` must be multiples of 4 and `rgba` exactly
/// `width * height * 4` bytes. Large images are split into strips of block rows encoded on
/// scoped threads.
pub(crate) fn encode_bc3(rgba: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    let (w, h) = (width as usize, height as usize);
    if w == 0
        || h == 0
        || !w.is_multiple_of(4)
        || !h.is_multiple_of(4)
        || rgba.len() != w.checked_mul(h)?.checked_mul(4)?
    {
        return None;
    }
    let format = texpresso::Format::Bc3;
    let mut out = vec![0u8; format.compressed_size(w, h)];
    let params = bc3_params();
    let block_rows = h / 4;
    let blocks = block_rows * (w / 4);
    let threads = if blocks < PARALLEL_MIN_BLOCKS {
        1
    } else {
        std::thread::available_parallelism()
            .map_or(1, |n| n.get())
            .clamp(1, MAX_ENCODE_THREADS)
            .min(block_rows)
    };
    if threads <= 1 {
        format.compress(rgba, w, h, params, &mut out);
        return Some(out);
    }
    let rows_per_strip = block_rows.div_ceil(threads);
    let in_strip = rows_per_strip * 4 * w * 4;
    let out_strip = rows_per_strip * (w / 4) * format.block_size();
    let mut spawn_failed = false;
    std::thread::scope(|scope| {
        for (src, dst) in rgba.chunks(in_strip).zip(out.chunks_mut(out_strip)) {
            let strip_h = src.len() / (w * 4);
            let spawned = std::thread::Builder::new()
                .name("heaven-bc3".to_string())
                .spawn_scoped(scope, move || format.compress(src, w, strip_h, params, dst));
            if let Err(err) = spawned {
                warn!("[Textures] could not spawn an encoder thread: {err}");
                spawn_failed = true;
                break;
            }
        }
    });
    if spawn_failed {
        // Every spawned strip has finished when the scope ends; redo the whole image here.
        format.compress(rgba, w, h, params, &mut out);
    }
    Some(out)
}

// ---------------------------------------------------------------------------------------------
// Disk cache
// ---------------------------------------------------------------------------------------------

/// Identifies one cached encoding of one source file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TextureCacheKey {
    /// Full identity stored in the file header and compared on read.
    pub ident: String,
    pub file_name: String,
}

/// Key from source path + file size + content hash + options + encoding + encoder version.
/// The content hash replaces the file modification time: Bevy's asset readers do not expose
/// metadata, and a hash also catches edits that keep size and mtime.
pub(crate) fn cache_key(
    asset_path: &str,
    bytes: &[u8],
    opts: TextureLoad,
    encoding: TextureEncoding,
) -> TextureCacheKey {
    let ident = format!(
        "v{TEXTURE_ENCODER_VERSION}|{}|o{}|{}|{}|{:016x}",
        encoding.tag(),
        opts.bits(),
        asset_path,
        bytes.len(),
        content_hash(bytes)
    );
    let file_name = format!("{:016x}.{CACHE_EXTENSION}", content_hash(ident.as_bytes()));
    TextureCacheKey { ident, file_name }
}

/// Stable 64-bit hash (not cryptographic) used for cache keys.
pub(crate) fn content_hash(bytes: &[u8]) -> u64 {
    const K: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut h: u64 = 0xCBF2_9CE4_8422_2325 ^ (bytes.len() as u64);
    let (words, rest) = bytes.as_chunks::<8>();
    for word in words {
        h = (h.rotate_left(5) ^ u64::from_le_bytes(*word)).wrapping_mul(K);
    }
    for &b in rest {
        h = (h.rotate_left(5) ^ u64::from(b)).wrapping_mul(K);
    }
    h ^ (h >> 29)
}

fn read_u32(buf: &[u8], at: usize) -> Option<u32> {
    let bytes: [u8; 4] = buf.get(at..at.checked_add(4)?)?.try_into().ok()?;
    Some(u32::from_le_bytes(bytes))
}

/// Reads a cached BC3 texture; `None` on a miss, a mismatching key or a malformed file.
pub(crate) fn read_cache(
    dir: &Path,
    key: &TextureCacheKey,
    sampler: ImageSampler,
) -> Option<Image> {
    let mut buf = std::fs::read(dir.join(&key.file_name)).ok()?;
    if buf.get(..CACHE_MAGIC.len())? != CACHE_MAGIC {
        return None;
    }
    let mut at = CACHE_MAGIC.len();
    let ident_len = read_u32(&buf, at)? as usize;
    at = at.checked_add(4)?;
    let ident_end = at.checked_add(ident_len)?;
    let ident = buf.get(at..ident_end)?;
    if ident != key.ident.as_bytes() {
        return None;
    }
    at = ident_end;
    let width = read_u32(&buf, at)?;
    let height = read_u32(&buf, at.checked_add(4)?)?;
    at = at.checked_add(8)?;
    if width == 0 || height == 0 || !width.is_multiple_of(4) || !height.is_multiple_of(4) {
        return None;
    }
    let blocks = (width as usize / 4).checked_mul(height as usize / 4)?;
    let expected = blocks.checked_mul(texpresso::Format::Bc3.block_size())?;
    if buf.len().checked_sub(at)? != expected {
        return None;
    }
    buf.drain(..at);
    Some(bc3_image(buf, width, height, sampler))
}

/// Writes a cache entry atomically (temp file + rename). Failures are logged and ignored: the
/// texture is still used, only the next load pays the encode again.
pub(crate) fn write_cache(dir: &Path, key: &TextureCacheKey, width: u32, height: u32, data: &[u8]) {
    static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);
    let result = (|| -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let ident = key.ident.as_bytes();
        let ident_len =
            u32::try_from(ident.len()).map_err(|_| std::io::Error::other("cache key too long"))?;
        let mut out = Vec::with_capacity(CACHE_MAGIC.len() + 12 + ident.len() + data.len());
        out.extend_from_slice(CACHE_MAGIC);
        out.extend_from_slice(&ident_len.to_le_bytes());
        out.extend_from_slice(ident);
        out.extend_from_slice(&width.to_le_bytes());
        out.extend_from_slice(&height.to_le_bytes());
        out.extend_from_slice(data);
        let tmp = dir.join(format!(
            "{}.{}.{}.tmp",
            key.file_name,
            std::process::id(),
            TMP_COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::write(&tmp, &out)?;
        std::fs::rename(&tmp, dir.join(&key.file_name)).inspect_err(|_| {
            let _ = std::fs::remove_file(&tmp);
        })
    })();
    if let Err(err) = result {
        warn!(
            "[Textures] could not write texture cache {}: {err}",
            dir.join(&key.file_name).display()
        );
    }
}

// ---------------------------------------------------------------------------------------------
// Samplers
// ---------------------------------------------------------------------------------------------

pub(crate) fn is_nearest_sampler(sampler: &ImageSampler) -> bool {
    matches!(sampler, ImageSampler::Descriptor(d)
        if d.mag_filter == ImageFilterMode::Nearest && d.min_filter == ImageFilterMode::Nearest)
}

/// Fallback for pixel-art textures that were not loaded with `nearest`: switches the sampler
/// while the CPU copy still exists (before the upload). Never touches an image that already
/// uses nearest or whose pixels are gone (an uploaded GPU-only image cannot change its
/// sampler without a re-upload). Returns `true` once the image exists (nothing left to do).
pub(crate) fn ensure_nearest_sampler(images: &mut Assets<Image>, handle: &Handle<Image>) -> bool {
    let Some(img) = images.get(handle) else {
        return false;
    };
    if is_nearest_sampler(&img.sampler) || img.data.is_none() {
        return true;
    }
    if let Some(mut img) = images.get_mut(handle) {
        img.sampler = ImageSampler::nearest();
    }
    true
}
