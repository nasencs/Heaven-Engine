use std::collections::HashMap;

use bevy::asset::AssetId;
use bevy::core_pipeline::{Core2d, Core2dSystems, FullscreenShader, tonemapping::tonemapping};
use bevy::prelude::*;
use bevy::render::{
    Render, RenderApp, RenderStartup, RenderSystems,
    camera::ExtractedCamera,
    diagnostic::RecordDiagnostics,
    extract_component::{
        ComponentUniforms, DynamicUniformIndex, ExtractComponent, ExtractComponentPlugin,
        UniformComponentPlugin,
    },
    render_resource::{
        BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, Buffer, BufferId,
        CachedRenderPipelineId, ColorTargetState, ColorWrites, FragmentState, Operations,
        PipelineCache, RenderPassColorAttachment, RenderPassDescriptor, RenderPipelineDescriptor,
        Sampler, SamplerBindingType, SamplerDescriptor, ShaderStages, ShaderType, TextureFormat,
        TextureSampleType, TextureView,
        binding_types::{sampler, texture_2d, uniform_buffer},
    },
    renderer::{RenderContext, RenderDevice, ViewQuery},
    view::{
        ExtractedView, PostProcessBindGroupCache, PostProcessBindGroupCacheBuilder, ViewTarget,
    },
};

use super::glsl::{GlslUniform, write_uniform};

/// Uniform layout mapping GLSL uniform names to slots in `custom_0..custom_3`.
pub type GlslUniformLayout = Vec<GlslUniform>;

/// GPU uniform buffer bound at `@group(0) @binding(2)` for custom fullscreen camera post-process
/// shaders. Matches the 16-float custom parameter layout of sprite GLSL shaders.
#[derive(
    Component, ExtractComponent, Clone, Copy, ShaderType, Reflect, Default, Debug, PartialEq,
)]
#[extract_app(RenderApp)]
#[repr(C)]
pub struct CustomCameraPostUniform {
    /// `(elapsed_seconds, 0.0, viewport_width, viewport_height)`.
    pub time_and_res: Vec4,
    pub custom_0: Vec4,
    pub custom_1: Vec4,
    pub custom_2: Vec4,
    pub custom_3: Vec4,
}

impl CustomCameraPostUniform {
    pub fn custom_arrays(&self) -> [[f32; 4]; 4] {
        [
            self.custom_0.to_array(),
            self.custom_1.to_array(),
            self.custom_2.to_array(),
            self.custom_3.to_array(),
        ]
    }

    pub fn set_custom_arrays(&mut self, custom: [[f32; 4]; 4]) {
        self.custom_0 = Vec4::from_array(custom[0]);
        self.custom_1 = Vec4::from_array(custom[1]);
        self.custom_2 = Vec4::from_array(custom[2]);
        self.custom_3 = Vec4::from_array(custom[3]);
    }
}

/// Extracted handle to the active custom post-process fragment shader for a camera view.
#[derive(Component, ExtractComponent, Clone, Debug, PartialEq, Eq)]
#[extract_app(RenderApp)]
pub struct CustomCameraPostShader(pub Handle<Shader>);

/// Attaches a custom GLSL/WGSL fullscreen post-process shader to any `Camera2d`.
#[derive(Component, Clone, Debug)]
pub struct CustomCameraPost {
    pub shader: Handle<Shader>,
    pub uniforms: CustomCameraPostUniform,
    pub layout: GlslUniformLayout,
}

impl CustomCameraPost {
    pub fn new(shader: Handle<Shader>, layout: GlslUniformLayout) -> Self {
        Self {
            shader,
            uniforms: CustomCameraPostUniform::default(),
            layout,
        }
    }

    /// Sets a scalar float (or `int`/`bool`) uniform by name. Returns `false` if not in layout.
    pub fn set_float(&mut self, name: &str, value: f32) -> bool {
        self.set_vec(name, [value, 0.0, 0.0, 0.0])
    }

    /// Sets a vector uniform (up to 4 floats) by name. Returns `false` if not in layout.
    pub fn set_vec(&mut self, name: &str, values: [f32; 4]) -> bool {
        let Some(uniform) = self.layout.iter().find(|u| u.name == name) else {
            return false;
        };
        let mut custom = self.uniforms.custom_arrays();
        write_uniform(&mut custom, uniform, values);
        self.uniforms.set_custom_arrays(custom);
        true
    }
}

#[derive(Resource)]
struct CustomCameraPostPipeline {
    layout: BindGroupLayoutDescriptor,
    screen_sampler: Sampler,
    pipelines: HashMap<(AssetId<Shader>, TextureFormat), CachedRenderPipelineId>,
}

#[derive(Component)]
struct CustomCameraPostPipelineId(CachedRenderPipelineId);

#[derive(Component)]
struct CustomCameraPostBindGroups {
    buffer_id: Option<BufferId>,
    cache: PostProcessBindGroupCache,
}

pub struct CustomCameraPostPlugin;

impl Plugin for CustomCameraPostPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            ExtractComponentPlugin::<CustomCameraPostShader>::default(),
            ExtractComponentPlugin::<CustomCameraPostUniform>::default(),
            UniformComponentPlugin::<CustomCameraPostUniform>::default(),
        ))
        .add_systems(Update, update_custom_camera_post_system);

        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };

        render_app
            .add_systems(RenderStartup, init_custom_camera_post_pipeline)
            .add_systems(
                Render,
                (
                    prepare_custom_camera_post_pipelines.in_set(RenderSystems::Prepare),
                    prepare_custom_camera_post_bind_groups.in_set(RenderSystems::PrepareBindGroups),
                ),
            )
            .add_systems(
                Core2d,
                custom_camera_post_system
                    .in_set(Core2dSystems::PostProcess)
                    .before(tonemapping),
            );
    }
}

/// Ticks elapsed time and viewport dimensions on every camera carrying [`CustomCameraPost`],
/// keeping the extracted [`CustomCameraPostShader`] and [`CustomCameraPostUniform`] in sync.
fn update_custom_camera_post_system(
    mut commands: Commands,
    time: Res<Time>,
    mut cameras: Query<(
        Entity,
        &Camera,
        &mut CustomCameraPost,
        Option<&mut CustomCameraPostShader>,
        Option<&mut CustomCameraPostUniform>,
    )>,
) {
    let dt = time.delta_secs();
    for (entity, camera, mut post, shader_opt, uniform_opt) in &mut cameras {
        post.uniforms.time_and_res.x += dt;
        if let Some(size) = camera.physical_viewport_size() {
            post.uniforms.time_and_res.z = size.x as f32;
            post.uniforms.time_and_res.w = size.y as f32;
        }

        if let Some(mut existing_shader) = shader_opt {
            if existing_shader.0 != post.shader {
                existing_shader.0 = post.shader.clone();
            }
        } else {
            commands
                .entity(entity)
                .insert(CustomCameraPostShader(post.shader.clone()));
        }

        if let Some(mut existing_uniform) = uniform_opt {
            if *existing_uniform != post.uniforms {
                *existing_uniform = post.uniforms;
            }
        } else {
            commands.entity(entity).insert(post.uniforms);
        }
    }
}

fn init_custom_camera_post_pipeline(mut commands: Commands, render_device: Res<RenderDevice>) {
    let layout = BindGroupLayoutDescriptor::new(
        "custom_camera_post_bind_group_layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (
                texture_2d(TextureSampleType::Float { filterable: true }),
                sampler(SamplerBindingType::Filtering),
                uniform_buffer::<CustomCameraPostUniform>(true),
            ),
        ),
    );
    let screen_sampler = render_device.create_sampler(&SamplerDescriptor::default());

    commands.insert_resource(CustomCameraPostPipeline {
        layout,
        screen_sampler,
        pipelines: HashMap::new(),
    });
}

fn prepare_custom_camera_post_pipelines(
    mut commands: Commands,
    pipeline_cache: Res<PipelineCache>,
    fullscreen_shader: Res<FullscreenShader>,
    mut pipeline: ResMut<CustomCameraPostPipeline>,
    views: Query<(Entity, &ExtractedView, Option<&CustomCameraPostShader>), With<ExtractedCamera>>,
) {
    for (entity, view, shader_opt) in &views {
        let Some(shader) = shader_opt else {
            commands
                .entity(entity)
                .remove::<CustomCameraPostPipelineId>();
            continue;
        };
        let key = (shader.0.id(), view.target_format);
        let layout = pipeline.layout.clone();
        let id = *pipeline.pipelines.entry(key).or_insert_with(|| {
            pipeline_cache.queue_render_pipeline(RenderPipelineDescriptor {
                label: Some("custom_camera_post_pipeline".into()),
                layout: vec![layout],
                vertex: fullscreen_shader.to_vertex_state(),
                fragment: Some(FragmentState {
                    shader: shader.0.clone(),
                    targets: vec![Some(ColorTargetState {
                        format: view.target_format,
                        blend: None,
                        write_mask: ColorWrites::ALL,
                    })],
                    ..default()
                }),
                ..default()
            })
        });
        commands
            .entity(entity)
            .insert(CustomCameraPostPipelineId(id));
    }
}

#[allow(clippy::too_many_arguments)] // One Bevy render system reading its inputs; no shared state to group.
fn prepare_custom_camera_post_bind_groups(
    mut commands: Commands,
    mut views: Query<(
        Entity,
        &ViewTarget,
        Option<&mut CustomCameraPostBindGroups>,
        Option<&CustomCameraPostShader>,
    )>,
    pipeline: Option<Res<CustomCameraPostPipeline>>,
    pipeline_cache: Res<PipelineCache>,
    uniforms: Res<ComponentUniforms<CustomCameraPostUniform>>,
    render_device: Res<RenderDevice>,
) {
    let Some(pipeline) = pipeline else {
        return;
    };
    let Some(settings_binding) = uniforms.uniforms().binding() else {
        return;
    };
    let cur_buffer_id = uniforms.uniforms().buffer().map(Buffer::id);

    for (entity, view_target, mut existing, shader_opt) in &mut views {
        if shader_opt.is_none() {
            commands
                .entity(entity)
                .remove::<CustomCameraPostBindGroups>();
            continue;
        }

        let builder = PostProcessBindGroupCacheBuilder::new(|screen_tex: &TextureView| {
            (
                screen_tex.id(),
                render_device.create_bind_group(
                    "custom_camera_post_bind_group",
                    &pipeline_cache.get_bind_group_layout(&pipeline.layout),
                    &BindGroupEntries::sequential((
                        screen_tex,
                        &pipeline.screen_sampler,
                        settings_binding.clone(),
                    )),
                ),
            )
        });

        if let Some(bg) = &mut existing {
            if bg.buffer_id != cur_buffer_id {
                bg.buffer_id = cur_buffer_id;
                bg.cache = builder.generate_bind_groups(view_target);
            } else if bg.cache.should_update(view_target) {
                bg.cache.update(view_target, builder);
            }
        } else {
            commands.entity(entity).insert(CustomCameraPostBindGroups {
                buffer_id: cur_buffer_id,
                cache: builder.generate_bind_groups(view_target),
            });
        }
    }
}

fn custom_camera_post_system(
    view: ViewQuery<(
        &ViewTarget,
        &DynamicUniformIndex<CustomCameraPostUniform>,
        &CustomCameraPostBindGroups,
        &CustomCameraPostPipelineId,
    )>,
    pipeline_cache: Res<PipelineCache>,
    mut ctx: RenderContext,
) {
    let (view_target, settings_index, bind_groups, pipeline_id) = view.into_inner();
    let Some(pipeline) = pipeline_cache.get_render_pipeline(pipeline_id.0) else {
        return;
    };

    let post_process = view_target.post_process_write();
    let bind_group = bind_groups
        .cache
        .get_current_bind_group(post_process.source);

    let pass_descriptor = RenderPassDescriptor {
        label: Some("custom_camera_post_pass"),
        color_attachments: &[Some(RenderPassColorAttachment {
            view: post_process.destination,
            depth_slice: None,
            resolve_target: None,
            ops: Operations::default(),
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    };

    let diagnostics = ctx.diagnostic_recorder();
    let diagnostics = diagnostics.as_deref();
    let mut render_pass = ctx.command_encoder().begin_render_pass(&pass_descriptor);
    let pass_span = diagnostics.pass_span(&mut render_pass, "custom_camera_post_pass");
    render_pass.set_pipeline(pipeline);
    render_pass.set_bind_group(0, bind_group, &[settings_index.index()]);
    render_pass.draw(0..3, 0..1);
    pass_span.end(&mut render_pass);
}
