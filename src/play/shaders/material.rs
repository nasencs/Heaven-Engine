use bevy::asset::{AssetPath, embedded_path};
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, BlendComponent, BlendFactor, BlendOperation, BlendState, RenderPipelineDescriptor,
    ShaderType, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;
use bevy::sprite_render::{AlphaMode2d, Material2dKey, Material2dPipeline, MaterialExtension2d};

use super::defs::{
    FunkinBlendMode, SHADER_FLAG_HAS_AUX_TEX, SHADER_FLAG_PREMULTIPLIED_INPUT,
    SHADER_FLAG_USE_ALT_MASK, SpriteShaderConfig,
};

#[derive(Clone, Copy, ShaderType, Debug, Reflect, PartialEq)]
pub struct FunkinSpriteUniform {
    pub flags: UVec4,
    pub time_and_extra: Vec4,
    pub wiggle_and_rain: Vec4,
    pub hue_col0: Vec4,
    pub hue_col1: Vec4,
    pub hue_col2: Vec4,
    pub sat_col0: Vec4,
    pub sat_col1: Vec4,
    pub sat_col2: Vec4,
    pub drop_color_and_mask: Vec4,
    pub drop_angle_and_rain: Vec4,
    pub custom_0: Vec4,
    pub custom_1: Vec4,
    pub custom_2: Vec4,
    pub custom_3: Vec4,
    /// .x = grayscale amount, .y = gaussian blur amount, .zw = mosaic block size (texels)
    pub filter_0: Vec4,
    /// .xyz = HSV multipliers, .w = inverse-dots amount
    pub filter_1: Vec4,
    /// .x = angle mask end x (frame pixels), .yzw = angle mask tint
    pub filter_2: Vec4,
    /// Pure colour (RGBA)
    pub filter_3: Vec4,
    /// .x = blue fade amount, .y = vertical fade threshold, .z = vertical fade spread
    pub filter_4: Vec4,
    /// Screen fade: .x = top, .y = bottom (world y, up), .z = spread
    pub filter_5: Vec4,
    /// .xyz = sRGB colour under an `AddSrgb` sprite
    pub filter_6: Vec4,
}

impl Default for FunkinSpriteUniform {
    fn default() -> Self {
        Self {
            flags: UVec4::ZERO,
            time_and_extra: Vec4::ZERO,
            wiggle_and_rain: Vec4::new(0.0, 0.0, 0.0, 0.8),
            hue_col0: Vec4::new(1.0, 0.0, 0.0, 0.0),
            hue_col1: Vec4::new(0.0, 1.0, 0.0, 1.0),
            hue_col2: Vec4::new(0.0, 0.0, 1.0, 0.0),
            sat_col0: Vec4::new(1.0, 0.0, 0.0, 15.0),
            sat_col1: Vec4::new(0.0, 1.0, 0.0, 1.0),
            sat_col2: Vec4::new(0.0, 0.0, 1.0, 0.1),
            drop_color_and_mask: Vec4::new(1.0, 1.0, 1.0, 0.5),
            drop_angle_and_rain: Vec4::new(1.0, 0.0, 0.4, 0.5),
            custom_0: Vec4::ZERO,
            custom_1: Vec4::ZERO,
            custom_2: Vec4::ZERO,
            custom_3: Vec4::ZERO,
            filter_0: Vec4::new(0.0, 0.0, 1.0, 1.0),
            filter_1: Vec4::new(1.0, 1.0, 1.0, 0.0),
            filter_2: Vec4::new(0.0, 1.0, 1.0, 1.0),
            filter_3: Vec4::ONE,
            filter_4: Vec4::new(1.0, 0.5, 0.25, 0.0),
            filter_5: Vec4::new(360.0, -360.0, 1.0, 0.0),
            filter_6: Vec4::ZERO,
        }
    }
}

impl FunkinSpriteUniform {
    pub fn from_config(
        cfg: &SpriteShaderConfig,
        time_s: f32,
        has_aux_tex: bool,
        premultiplied_input: bool,
    ) -> Self {
        let mut extra_flags = cfg.wiggle.effect_type as u32;
        if cfg.drop_shadow.use_alt_mask {
            extra_flags |= SHADER_FLAG_USE_ALT_MASK;
        }
        if has_aux_tex {
            extra_flags |= SHADER_FLAG_HAS_AUX_TEX;
        }
        if premultiplied_input {
            extra_flags |= SHADER_FLAG_PREMULTIPLIED_INPUT;
        }

        let hm = cfg.adjust.hue_matrix();
        let sm = cfg.adjust.saturation_matrix();
        let total_ang = (cfg.drop_shadow.angle_deg + cfg.drop_shadow.angle_offset_deg).to_radians();
        let (ang_sin, ang_cos) = total_ang.sin_cos();

        Self {
            flags: UVec4::new(cfg.mode_flags, extra_flags, cfg.blend_mode as u32, 0),
            time_and_extra: Vec4::new(
                time_s,
                cfg.building.alpha_shit,
                cfg.wiggle.speed,
                cfg.wiggle.frequency,
            ),
            wiggle_and_rain: Vec4::new(
                cfg.wiggle.amplitude,
                cfg.rain_sprite.scale,
                cfg.rain_sprite.intensity,
                cfg.rain_sprite.rain_color[2],
            ),
            hue_col0: Vec4::new(hm[0][0], hm[0][1], hm[0][2], cfg.adjust.brightness_norm()),
            hue_col1: Vec4::new(hm[1][0], hm[1][1], hm[1][2], cfg.adjust.contrast_norm()),
            hue_col2: Vec4::new(hm[2][0], hm[2][1], hm[2][2], 0.0),
            sat_col0: Vec4::new(sm[0][0], sm[0][1], sm[0][2], cfg.drop_shadow.distance),
            sat_col1: Vec4::new(sm[1][0], sm[1][1], sm[1][2], cfg.drop_shadow.strength),
            sat_col2: Vec4::new(sm[2][0], sm[2][1], sm[2][2], cfg.drop_shadow.threshold),
            drop_color_and_mask: Vec4::new(
                cfg.drop_shadow.color[0],
                cfg.drop_shadow.color[1],
                cfg.drop_shadow.color[2],
                cfg.drop_shadow.mask_threshold,
            ),
            drop_angle_and_rain: Vec4::new(
                ang_cos,
                ang_sin,
                cfg.rain_sprite.rain_color[0],
                cfg.rain_sprite.rain_color[1],
            ),
            custom_0: Vec4::from_array(cfg.custom_params[0]),
            custom_1: Vec4::from_array(cfg.custom_params[1]),
            custom_2: Vec4::from_array(cfg.custom_params[2]),
            custom_3: Vec4::from_array(cfg.custom_params[3]),
            filter_0: Vec4::new(
                cfg.filter.grayscale_amount,
                cfg.filter.blur_amount,
                cfg.filter.mosaic_block_px[0],
                cfg.filter.mosaic_block_px[1],
            ),
            filter_1: Vec4::new(
                cfg.filter.hsv[0],
                cfg.filter.hsv[1],
                cfg.filter.hsv[2],
                cfg.filter.inverse_dots_amount,
            ),
            filter_2: Vec4::from_array(cfg.filter.angle_mask),
            filter_3: Vec4::from_array(cfg.filter.pure_color),
            filter_4: Vec4::new(
                cfg.filter.blue_fade_amount,
                cfg.filter.vertical_fade[0],
                cfg.filter.vertical_fade[1],
                0.0,
            ),
            filter_6: Vec3::from_array(cfg.filter.add_backdrop).extend(0.0),
            filter_5: Vec4::new(
                cfg.filter.screen_fade[0],
                cfg.filter.screen_fade[1],
                cfg.filter.screen_fade[2],
                0.0,
            ),
        }
    }
}

#[derive(Copy, Clone, PartialEq, Eq, Hash, Default, Debug, Reflect)]
pub struct FunkinSpriteMaterialKey {
    pub blend_mode: FunkinBlendMode,
    pub custom_shader_uuid: Option<[u8; 16]>,
}

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
#[bind_group_data(FunkinSpriteMaterialKey)]
pub struct FunkinSpriteMaterial {
    #[uniform(20)]
    pub uniform: FunkinSpriteUniform,
    #[texture(21)]
    #[sampler(22)]
    pub aux_texture: Option<Handle<Image>>,
    #[reflect(ignore)]
    pub config: SpriteShaderConfig,
    #[reflect(ignore)]
    pub custom_shader: Option<Handle<Shader>>,
    /// Uniform layout of a custom shader converted from GLSL: `set_shader_val`/`set_shader_vec` set
    /// its uniforms by name.
    #[reflect(ignore)]
    pub glsl: Option<std::sync::Arc<super::glsl::ConvertedShader>>,
    pub time_s: f32,
    pub premultiplied_input: bool,
}

impl From<&FunkinSpriteMaterial> for FunkinSpriteMaterialKey {
    fn from(material: &FunkinSpriteMaterial) -> Self {
        let custom_shader_uuid = material.custom_shader.as_ref().and_then(|h| match h.id() {
            bevy::asset::AssetId::Uuid { uuid } => Some(*uuid.as_bytes()),
            bevy::asset::AssetId::Index { .. } => None,
        });
        Self {
            blend_mode: material.config.blend_mode,
            custom_shader_uuid,
        }
    }
}

impl FunkinSpriteMaterial {
    pub fn from_config(config: SpriteShaderConfig, aux_texture: Option<Handle<Image>>) -> Self {
        Self::from_config_ex(config, aux_texture, false)
    }

    pub fn from_config_ex(
        config: SpriteShaderConfig,
        aux_texture: Option<Handle<Image>>,
        premultiplied_input: bool,
    ) -> Self {
        let uniform = FunkinSpriteUniform::from_config(
            &config,
            0.0,
            aux_texture.is_some(),
            premultiplied_input,
        );
        Self {
            uniform,
            aux_texture,
            config,
            custom_shader: None,
            glsl: None,
            time_s: 0.0,
            premultiplied_input,
        }
    }

    pub fn sync_uniform(&mut self) {
        self.uniform = FunkinSpriteUniform::from_config(
            &self.config,
            self.time_s,
            self.aux_texture.is_some(),
            self.premultiplied_input,
        );
    }
}

impl MaterialExtension2d for FunkinSpriteMaterial {
    fn fragment_shader() -> Option<ShaderRef> {
        Some(ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("funkin_sprite.wesl")).with_source("embedded"),
        ))
    }

    fn alpha_mode(&self) -> Option<AlphaMode2d> {
        Some(AlphaMode2d::Blend)
    }

    fn specialize(
        _pipeline: &Material2dPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        key: Material2dKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if let Some(fragment) = descriptor.fragment.as_mut() {
            if let Some(uuid_bytes) = key.bind_group_data.custom_shader_uuid {
                fragment.shader = Handle::Uuid(
                    bevy::asset::uuid::Uuid::from_bytes(uuid_bytes),
                    std::marker::PhantomData,
                );
            }
            if let Some(Some(target)) = fragment.targets.first_mut() {
                target.blend = Some(match key.bind_group_data.blend_mode {
                    FunkinBlendMode::Normal => BlendState::ALPHA_BLENDING,
                    FunkinBlendMode::Add => BlendState {
                        color: BlendComponent {
                            src_factor: BlendFactor::SrcAlpha,
                            dst_factor: BlendFactor::One,
                            operation: BlendOperation::Add,
                        },
                        alpha: BlendComponent::OVER,
                    },
                    FunkinBlendMode::AddSrgb => BlendState {
                        color: BlendComponent {
                            src_factor: BlendFactor::One,
                            dst_factor: BlendFactor::One,
                            operation: BlendOperation::Add,
                        },
                        alpha: BlendComponent::OVER,
                    },
                    FunkinBlendMode::Multiply => BlendState {
                        color: BlendComponent {
                            src_factor: BlendFactor::Dst,
                            dst_factor: BlendFactor::OneMinusSrcAlpha,
                            operation: BlendOperation::Add,
                        },
                        alpha: BlendComponent::OVER,
                    },
                    FunkinBlendMode::Screen => BlendState {
                        color: BlendComponent {
                            src_factor: BlendFactor::One,
                            dst_factor: BlendFactor::OneMinusSrc,
                            operation: BlendOperation::Add,
                        },
                        alpha: BlendComponent::OVER,
                    },
                });
            }
        }
        Ok(())
    }
}
