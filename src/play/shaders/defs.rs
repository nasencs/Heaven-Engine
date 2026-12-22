use std::f32::consts::PI;

pub const SHADER_MODE_ADJUST_COLOR: u32 = 1 << 0;
pub const SHADER_MODE_DROP_SHADOW: u32 = 1 << 1;
pub const SHADER_MODE_BUILDING: u32 = 1 << 2;
pub const SHADER_MODE_WIGGLE: u32 = 1 << 3;
pub const SHADER_MODE_OVERLAY_BLEND: u32 = 1 << 4;
pub const SHADER_MODE_RAIN_SPRITE: u32 = 1 << 5;
pub const SHADER_MODE_TEXTURE_SWAP: u32 = 1 << 7;
pub const SHADER_MODE_GRAYSCALE: u32 = 1 << 12;
pub const SHADER_MODE_HSV: u32 = 1 << 13;
pub const SHADER_MODE_MOSAIC: u32 = 1 << 14;
pub const SHADER_MODE_GAUSSIAN_BLUR: u32 = 1 << 15;
pub const SHADER_MODE_INVERSE_DOTS: u32 = 1 << 16;
pub const SHADER_MODE_ANGLE_MASK: u32 = 1 << 17;
pub const SHADER_MODE_PURE_COLOR: u32 = 1 << 18;
pub const SHADER_MODE_BLUE_FADE: u32 = 1 << 19;
pub const SHADER_MODE_FADE_TOP: u32 = 1 << 20;
pub const SHADER_MODE_FADE_BOTTOM: u32 = 1 << 21;
pub const SHADER_MODE_SCREEN_FADE: u32 = 1 << 22;

pub const SHADER_FLAG_USE_ALT_MASK: u32 = 1 << 8;
pub const SHADER_FLAG_HAS_AUX_TEX: u32 = 1 << 10;
pub const SHADER_FLAG_PREMULTIPLIED_INPUT: u32 = 1 << 11;

pub const FUNKIN_SCREEN_HEIGHT: f32 = 720.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, bevy::prelude::Reflect)]
#[repr(u32)]
pub enum WiggleEffectType {
    #[default]
    Dreamy = 0,
    Wavy = 1,
    HeatWaveHorizontal = 2,
    HeatWaveVertical = 3,
    Flag = 4,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, bevy::prelude::Reflect)]
#[repr(u32)]
pub enum FunkinBlendMode {
    #[default]
    Normal = 0,
    Add = 1,
    Multiply = 2,
    Screen = 3,
    /// `Add` with the strength Flixel gives it. The engine blends in linear light, where a faint
    /// additive glow comes out much brighter than on sRGB values; this scales the colour by its
    /// alpha on sRGB values, which matches over black or [`SpriteFilter::AddBackdrop`]. Menus
    /// only, not parsed.
    AddSrgb = 4,
}

impl FunkinBlendMode {
    /// Parses a Funkin/Haxe blend mode identifier (`normal`, `add`, `multiply`, `screen`).
    #[allow(dead_code)] // Used by heaven crate targets; shader_parity_tests imports defs.rs via #[path].
    pub fn parse(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "add" | "additive" => Self::Add,
            "multiply" | "mult" => Self::Multiply,
            "screen" => Self::Screen,
            _ => Self::Normal,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CharShaderRole {
    Player,
    Spectator,
    Opponent,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct AdjustColorParams {
    pub hue: f32,
    pub saturation: f32,
    pub brightness: f32,
    pub contrast: f32,
}

impl AdjustColorParams {
    pub const fn new(hue: f32, saturation: f32, brightness: f32, contrast: f32) -> Self {
        Self {
            hue,
            saturation,
            brightness,
            contrast,
        }
    }

    pub fn brightness_norm(self) -> f32 {
        self.brightness / 255.0
    }

    /// Exact Funkin contrast curve from `AdjustColorShader.hx` and `DropShadowShader.hx`.
    pub fn contrast_norm(self) -> f32 {
        let mut val = 1.0 + self.contrast / 100.0;
        if val > 1.0 {
            val = (((0.00852259 * (4.76454 * (val - 1.0)).exp()) * 1.01) - 0.008_607_816) * 10.0;
            val += 1.0;
        }
        val
    }

    /// Exact Funkin saturation scaling from `AdjustColorShader.hx` and `DropShadowShader.hx`.
    pub fn saturation_factor(self) -> f32 {
        let mut s = self.saturation;
        if s > 0.0 {
            s *= 3.0;
        }
        1.0 + (s / 100.0)
    }

    /// Column-major 3x3 hue matrix matching OpenFL/GLSL `makeHueMatrix(hue * TO_RAD)`.
    pub fn hue_matrix(self) -> [[f32; 3]; 3] {
        let h = self.hue * (PI / 180.0);
        let c = h.cos();
        let s = h.sin();
        let wr = 0.299;
        let wg = 0.587;
        let wb = 0.114;

        [
            [
                wr + (1.0 - wr) * c - wr * s,
                wg - wg * c - wg * s,
                wb - wb * c + (1.0 - wb) * s,
            ],
            [
                wr - wr * c + 0.143 * s,
                wg + (1.0 - wg) * c + 0.140 * s,
                wb - wb * c - 0.283 * s,
            ],
            [
                wr - wr * c - (1.0 - wr) * s,
                wg - wg * c + wg * s,
                wb + (1.0 - wb) * c + wb * s,
            ],
        ]
    }

    /// Column-major 3x3 saturation matrix matching `makeSaturationMatrix`.
    pub fn saturation_matrix(self) -> [[f32; 3]; 3] {
        let s = self.saturation_factor();
        let lr = 0.2126;
        let lg = 0.7152;
        let lb = 0.0722;
        let inv = 1.0 - s;

        [
            [lr * inv + s, lg * inv, lb * inv],
            [lr * inv, lg * inv + s, lb * inv],
            [lr * inv, lg * inv, lb * inv + s],
        ]
    }

    /// CPU reference implementation of `applyHSBCEffect(color)` in sRGB `[0, 1]`.
    #[allow(dead_code)] // Exercised by standalone integration tests under tests/.
    pub fn apply_cpu_srgb(self, rgb: [f32; 3]) -> [f32; 3] {
        let b = self.brightness_norm();
        let added = [rgb[0] + b, rgb[1] + b, rgb[2] + b];
        let hm = self.hue_matrix();
        let bh = [
            added[0] * hm[0][0] + added[1] * hm[0][1] + added[2] * hm[0][2],
            added[0] * hm[1][0] + added[1] * hm[1][1] + added[2] * hm[1][2],
            added[0] * hm[2][0] + added[1] * hm[2][1] + added[2] * hm[2][2],
        ];
        let cn = self.contrast_norm();
        let c = [
            (bh[0] - 0.25) * cn + 0.25,
            (bh[1] - 0.25) * cn + 0.25,
            (bh[2] - 0.25) * cn + 0.25,
        ];
        let sm = self.saturation_matrix();
        [
            c[0] * sm[0][0] + c[1] * sm[0][1] + c[2] * sm[0][2],
            c[0] * sm[1][0] + c[1] * sm[1][1] + c[2] * sm[1][2],
            c[0] * sm[2][0] + c[1] * sm[2][1] + c[2] * sm[2][2],
        ]
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DropShadowParams {
    pub adjust: AdjustColorParams,
    pub color: [f32; 3],
    pub angle_deg: f32,
    pub angle_offset_deg: f32,
    pub distance: f32,
    pub strength: f32,
    pub threshold: f32,
    pub mask_threshold: f32,
    pub use_alt_mask: bool,
    pub alt_mask_path: Option<String>,
}

impl Default for DropShadowParams {
    fn default() -> Self {
        Self {
            adjust: AdjustColorParams::default(),
            color: [1.0, 1.0, 1.0],
            angle_deg: 0.0,
            angle_offset_deg: 0.0,
            distance: 15.0,
            strength: 1.0,
            threshold: 0.1,
            mask_threshold: 0.5,
            use_alt_mask: false,
            alt_mask_path: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct WiggleParams {
    pub effect_type: WiggleEffectType,
    pub speed: f32,
    pub frequency: f32,
    pub amplitude: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BuildingParams {
    pub alpha_shit: f32,
}

impl Default for BuildingParams {
    fn default() -> Self {
        Self { alpha_shit: 1.0 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RainSpriteParams {
    pub scale: f32,
    pub intensity: f32,
    pub rain_color: [f32; 3],
}

impl Default for RainSpriteParams {
    fn default() -> Self {
        Self {
            scale: FUNKIN_SCREEN_HEIGHT / 200.0 * 2.0,
            intensity: 0.4,
            rain_color: argb_to_rgb_f32(0xFF6680CC),
        }
    }
}

/// Colour and sampling filters for a single sprite, meant mostly for menu and UI sprites.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SpriteFilter {
    /// Mixes towards grayscale (`amount` 0 = unchanged, 1 = fully gray).
    Grayscale { amount: f32 },
    /// Multiplies hue, saturation and value (1.0 each = unchanged); the hue factor also
    /// scales lightness, as `hsv.frag` does.
    Hsv {
        hue: f32,
        saturation: f32,
        value: f32,
    },
    /// Pixelates the texture in blocks of `block_px` texture pixels.
    Mosaic { block_px: [f32; 2] },
    /// Horizontal + vertical 13-tap gaussian blur; `amount` scales the tap spacing in texels.
    GaussianBlur { amount: f32 },
    /// Inverts a 4x4 dot pattern, the look of a selected object in Adobe Flash.
    InverseDots { amount: f32 },
    /// V-Slice `AngleMask`: keeps the part of the frame right of the line from its top-left
    /// corner to `end_x_px` (frame pixels) on its bottom edge, and tints it by `tint`.
    AngleMask { end_x_px: f32, tint: [f32; 3] },
    /// V-Slice `PureColor`: every visible pixel becomes `color` (RGBA, 0..1), keeping the
    /// texture's coverage.
    PureColor { color: [f32; 4] },
    /// V-Slice `BlueFade`: `amount` 1 = unchanged; towards 0 the image keeps only its blue
    /// channel while it fades out.
    BlueFade { amount: f32 },
    /// The colour [`FunkinBlendMode::AddSrgb`] lands on (sRGB, 0..1; black by default), so that
    /// it adds the right amount of light there too.
    AddBackdrop { color: [f32; 3] },
    /// V-Slice `VerticalFadeShader`: fades the frame out from the top and/or bottom around
    /// `threshold` (0..1 of the frame height) over `spread`.
    VerticalFade {
        top: bool,
        bottom: bool,
        threshold: f32,
        spread: f32,
    },
    /// Shows the sprite only between two screen heights (Flixel pixels, y down), fading over
    /// `spread_px` inside each edge: a `clipRect` with soft edges shared by a whole group.
    ScreenFade {
        top_px: f32,
        bottom_px: f32,
        spread_px: f32,
    },
}

/// Parameters of the [`SpriteFilter`] modes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SpriteFilterParams {
    pub grayscale_amount: f32,
    pub blur_amount: f32,
    pub mosaic_block_px: [f32; 2],
    pub hsv: [f32; 3],
    pub inverse_dots_amount: f32,
    /// [`SpriteFilter::AngleMask`]: end x in frame pixels, then the tint.
    pub angle_mask: [f32; 4],
    pub pure_color: [f32; 4],
    pub blue_fade_amount: f32,
    /// [`SpriteFilter::VerticalFade`]: threshold and spread.
    pub vertical_fade: [f32; 2],
    /// [`SpriteFilter::ScreenFade`]: top and bottom as world y (up), then the spread.
    pub screen_fade: [f32; 3],
    /// [`SpriteFilter::AddBackdrop`].
    pub add_backdrop: [f32; 3],
}

impl Default for SpriteFilterParams {
    fn default() -> Self {
        Self {
            grayscale_amount: 0.0,
            blur_amount: 0.0,
            mosaic_block_px: [1.0, 1.0],
            hsv: [1.0, 1.0, 1.0],
            inverse_dots_amount: 0.0,
            angle_mask: [0.0, 1.0, 1.0, 1.0],
            pure_color: [1.0, 1.0, 1.0, 1.0],
            blue_fade_amount: 1.0,
            vertical_fade: [0.5, 0.25],
            screen_fade: [360.0, -360.0, 1.0],
            add_backdrop: [0.0; 3],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct SpriteShaderConfig {
    pub mode_flags: u32,
    pub blend_mode: FunkinBlendMode,
    pub adjust: AdjustColorParams,
    pub drop_shadow: DropShadowParams,
    pub wiggle: WiggleParams,
    pub building: BuildingParams,
    pub overlay_path: Option<String>,
    pub rain_sprite: RainSpriteParams,
    pub custom_params: [[f32; 4]; 4],
    pub filter: SpriteFilterParams,
}

impl SpriteShaderConfig {
    pub fn adjust_color(hue: f32, saturation: f32, brightness: f32, contrast: f32) -> Self {
        Self {
            mode_flags: SHADER_MODE_ADJUST_COLOR,
            adjust: AdjustColorParams::new(hue, saturation, brightness, contrast),
            ..Default::default()
        }
    }

    pub fn blend_only(blend_mode: FunkinBlendMode) -> Self {
        Self {
            blend_mode,
            ..Default::default()
        }
    }

    pub fn drop_shadow(params: DropShadowParams) -> Self {
        Self {
            mode_flags: SHADER_MODE_DROP_SHADOW,
            adjust: params.adjust,
            drop_shadow: params,
            ..Default::default()
        }
    }

    pub fn wiggle(
        effect_type: WiggleEffectType,
        speed: f32,
        frequency: f32,
        amplitude: f32,
    ) -> Self {
        Self {
            mode_flags: SHADER_MODE_WIGGLE,
            wiggle: WiggleParams {
                effect_type,
                speed,
                frequency,
                amplitude,
            },
            ..Default::default()
        }
    }

    pub fn building(alpha_shit: f32) -> Self {
        Self {
            mode_flags: SHADER_MODE_BUILDING,
            building: BuildingParams { alpha_shit },
            ..Default::default()
        }
    }

    pub fn overlay_blend(overlay_path: impl Into<String>) -> Self {
        Self {
            mode_flags: SHADER_MODE_OVERLAY_BLEND,
            overlay_path: Some(overlay_path.into()),
            ..Default::default()
        }
    }

    pub fn filter(filter: SpriteFilter) -> Self {
        Self::default().with_filter(filter)
    }

    /// Adds `filter` to the filters already on: each kind of filter keeps one setting, the
    /// last one given.
    pub fn with_filter(mut self, filter: SpriteFilter) -> Self {
        let params = &mut self.filter;
        let mode_flags = match filter {
            SpriteFilter::Grayscale { amount } => {
                params.grayscale_amount = amount;
                SHADER_MODE_GRAYSCALE
            }
            SpriteFilter::Hsv {
                hue,
                saturation,
                value,
            } => {
                params.hsv = [hue, saturation, value];
                SHADER_MODE_HSV
            }
            SpriteFilter::Mosaic { block_px } => {
                // A block under one texel would divide by zero in the shader.
                params.mosaic_block_px = [block_px[0].max(1.0), block_px[1].max(1.0)];
                SHADER_MODE_MOSAIC
            }
            SpriteFilter::GaussianBlur { amount } => {
                params.blur_amount = amount;
                SHADER_MODE_GAUSSIAN_BLUR
            }
            SpriteFilter::InverseDots { amount } => {
                params.inverse_dots_amount = amount;
                SHADER_MODE_INVERSE_DOTS
            }
            SpriteFilter::AngleMask { end_x_px, tint } => {
                params.angle_mask = [end_x_px, tint[0], tint[1], tint[2]];
                SHADER_MODE_ANGLE_MASK
            }
            SpriteFilter::PureColor { color } => {
                params.pure_color = color;
                SHADER_MODE_PURE_COLOR
            }
            // Read by the blend mode; no shader mode of its own.
            SpriteFilter::AddBackdrop { color } => {
                params.add_backdrop = color;
                0
            }
            SpriteFilter::BlueFade { amount } => {
                params.blue_fade_amount = amount;
                SHADER_MODE_BLUE_FADE
            }
            SpriteFilter::VerticalFade {
                top,
                bottom,
                threshold,
                spread,
            } => {
                params.vertical_fade = [threshold, spread];
                self.mode_flags &= !(SHADER_MODE_FADE_TOP | SHADER_MODE_FADE_BOTTOM);
                (if top { SHADER_MODE_FADE_TOP } else { 0 })
                    | (if bottom { SHADER_MODE_FADE_BOTTOM } else { 0 })
            }
            SpriteFilter::ScreenFade {
                top_px,
                bottom_px,
                spread_px,
            } => {
                params.screen_fade = [360.0 - top_px, 360.0 - bottom_px, spread_px.max(1e-3)];
                SHADER_MODE_SCREEN_FADE
            }
        };
        self.mode_flags |= mode_flags;
        self
    }

    pub fn rain_sprite(scale: f32, intensity: f32, rain_color: [f32; 3]) -> Self {
        Self {
            mode_flags: SHADER_MODE_RAIN_SPRITE,
            rain_sprite: RainSpriteParams {
                scale,
                intensity,
                rain_color,
            },
            ..Default::default()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CameraRainSpec {
    pub scale: f32,
    pub start_intensity: f32,
    pub end_intensity: f32,
    pub rain_color: [f32; 3],
    pub time_scale_decay: bool,
}

pub const fn argb_to_rgb_f32(argb: u32) -> [f32; 3] {
    let r = ((argb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((argb >> 8) & 0xFF) as f32 / 255.0;
    let b = (argb & 0xFF) as f32 / 255.0;
    [r, g, b]
}

#[allow(dead_code)] // Retained as shared ARGB-to-RGBA conversion helper for shader definitions/tests.
pub const fn argb_to_rgba_f32(argb: u32) -> [f32; 4] {
    let a = ((argb >> 24) & 0xFF) as f32 / 255.0;
    let r = ((argb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((argb >> 8) & 0xFF) as f32 / 255.0;
    let b = (argb & 0xFF) as f32 / 255.0;
    [r, g, b, a]
}
