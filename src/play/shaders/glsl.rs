//! OpenFL/Flixel GLSL mod shaders (`FlxRuntimeShader`-style `.frag` files) converted to the
//! engine's sprite shader.
//!
//! The dialect is rewritten line by line (keeping line numbers) into GLSL 450, where the
//! OpenFL inputs become calls to small engine functions (`heaven_uv()`, `heaven_tex(uv)`, ...)
//! and each `uniform` becomes a plain global filled from the material's sixteen custom floats.
//! naga translates that to WGSL; the engine functions' stand-in bodies are then dropped and the
//! result is wrapped in a WESL fragment shader that implements them with Bevy's sprite
//! bindings. Conversions are cached in `userdata/shader-cache/`.

use std::borrow::Cow;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// Bumped whenever the output for the same source changes, so stale cache entries are ignored.
const CONVERTER_VERSION: u32 = 1;
/// Floats available to a shader's uniforms (`FunkinSpriteUniform::custom_0..custom_3`).
pub const MAX_UNIFORM_FLOATS: usize = 16;

/// Engine functions the rewritten GLSL calls. Their GLSL bodies are stand-ins for naga; the
/// WESL wrapper ([`WRAPPER_FUNCTIONS`]) provides the real ones.
const STUB_FUNCTIONS: &[(&str, &str)] = &[
    ("heaven_uv", "vec2 heaven_uv() { return vec2(0.0); }"),
    (
        "heaven_tex_size",
        "vec2 heaven_tex_size() { return vec2(1.0); }",
    ),
    (
        "heaven_frag_coord",
        "vec4 heaven_frag_coord() { return vec4(0.0); }",
    ),
    ("heaven_alpha", "float heaven_alpha() { return 1.0; }"),
    (
        "heaven_tex",
        "vec4 heaven_tex(vec2 uv) { return vec4(uv, 0.0, 1.0); }",
    ),
    (
        "heaven_aux",
        "vec4 heaven_aux(vec2 uv) { return vec4(uv, 1.0, 1.0); }",
    ),
    (
        "heaven_param",
        "float heaven_param(int i) { return float(i); }",
    ),
];

/// Engine functions for fullscreen post-process GLSL shaders (adds `heaven_time()` for
/// `uTime`/`iTime`).
const POST_STUB_FUNCTIONS: &[(&str, &str)] = &[
    ("heaven_uv", "vec2 heaven_uv() { return vec2(0.0); }"),
    (
        "heaven_tex_size",
        "vec2 heaven_tex_size() { return vec2(1.0); }",
    ),
    (
        "heaven_frag_coord",
        "vec4 heaven_frag_coord() { return vec4(0.0); }",
    ),
    ("heaven_alpha", "float heaven_alpha() { return 1.0; }"),
    ("heaven_time", "float heaven_time() { return 0.0; }"),
    (
        "heaven_tex",
        "vec4 heaven_tex(vec2 uv) { return vec4(uv, 0.0, 1.0); }",
    ),
    (
        "heaven_aux",
        "vec4 heaven_aux(vec2 uv) { return vec4(uv, 1.0, 1.0); }",
    ),
    (
        "heaven_param",
        "float heaven_param(int i) { return float(i); }",
    ),
];

/// The main texture's name in OpenFL shaders.
const MAIN_SAMPLER: &str = "bitmap";

/// A shader `uniform` and where its value lives in the custom floats.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GlslUniform {
    pub name: String,
    /// First custom float.
    pub offset: usize,
    /// Number of floats (1 to 4).
    pub len: usize,
}

/// A converted shader: the WESL source and its uniform layout.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ConvertedShader {
    pub wesl: String,
    pub uniforms: Vec<GlslUniform>,
    /// The second `sampler2D`, bound to the texture set with `set_shader_tex`.
    pub aux_sampler: Option<String>,
}

impl ConvertedShader {
    pub fn uniform(&self, name: &str) -> Option<&GlslUniform> {
        self.uniforms.iter().find(|u| u.name == name)
    }
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum GlslError {
    /// Something the converter does not support, at a 1-based line of the mod's file.
    #[error("line {line}: {message}")]
    Unsupported { line: usize, message: String },
    /// naga rejected the rewritten shader; `line` is the mod file's when it maps to it.
    #[error("{}{message}", line.map(|l| format!("line {l}: ")).unwrap_or_default())]
    Compile {
        line: Option<usize>,
        message: String,
    },
    #[error("uniforms need {needed} floats; a shader has {MAX_UNIFORM_FLOATS}")]
    TooManyUniforms { needed: usize },
}

/// Uniform type: floats per value and how the value is rebuilt from them.
fn uniform_kind(ty: &str) -> Option<(usize, &'static str)> {
    Some(match ty {
        "float" => (1, "float"),
        "vec2" => (2, "vec2"),
        "vec3" => (3, "vec3"),
        "vec4" => (4, "vec4"),
        "int" => (1, "int"),
        "ivec2" => (2, "ivec2"),
        "ivec3" => (3, "ivec3"),
        "ivec4" => (4, "ivec4"),
        "bool" => (1, "bool"),
        _ => return None,
    })
}

struct Rewritten {
    body: String,
    /// `(name, glsl type)` of each numeric uniform, in declaration order.
    uniforms: Vec<(String, &'static str, usize)>,
    aux_sampler: Option<String>,
}

/// `true` for characters that continue a GLSL identifier.
fn ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// Replaces whole-word `word` in `line` with `with`.
fn replace_word(line: &str, word: &str, with: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(at) = rest.find(word) {
        let before = rest[..at].chars().next_back();
        let after = rest[at + word.len()..].chars().next();
        out.push_str(&rest[..at]);
        if before.is_some_and(ident_char) || after.is_some_and(ident_char) {
            out.push_str(word);
        } else {
            out.push_str(with);
        }
        rest = &rest[at + word.len()..];
    }
    out.push_str(rest);
    out
}

/// Rewrites texture calls (`texture2D`, `flixel_texture2D`, `texture`) whose first argument
/// is a sampler name into the engine's sampling functions.
fn rewrite_samples(
    line: &str,
    line_no: usize,
    aux: Option<&str>,
    samplers: &[String],
) -> Result<String, GlslError> {
    let mut out = line.to_string();
    for func in ["flixel_texture2D", "texture2D", "texture"] {
        let mut result = String::with_capacity(out.len());
        let mut rest = out.as_str();
        while let Some(at) = rest.find(func) {
            let before = rest[..at].chars().next_back();
            let after_name = &rest[at + func.len()..];
            let open = after_name.trim_start();
            if before.is_some_and(ident_char)
                || after_name.chars().next().is_some_and(ident_char)
                || !open.starts_with('(')
            {
                result.push_str(&rest[..at + func.len()]);
                rest = after_name;
                continue;
            }
            let args = open[1..].trim_start();
            let name_len = args.find(|c: char| !ident_char(c)).unwrap_or(args.len());
            let name = &args[..name_len];
            let after_arg = args[name_len..].trim_start();
            if !after_arg.starts_with(',') {
                result.push_str(&rest[..at + func.len()]);
                rest = after_name;
                continue;
            }
            let target = if name == MAIN_SAMPLER {
                "heaven_tex"
            } else if Some(name) == aux {
                "heaven_aux"
            } else if samplers.iter().any(|s| s == name) {
                return Err(GlslError::Unsupported {
                    line: line_no,
                    message: format!(
                        "sampler '{name}': only '{MAIN_SAMPLER}' and one more texture (set with set_shader_tex) are supported"
                    ),
                });
            } else {
                result.push_str(&rest[..at + func.len()]);
                rest = after_name;
                continue;
            };
            result.push_str(&rest[..at]);
            result.push_str(target);
            result.push('(');
            rest = &after_arg[1..];
        }
        result.push_str(rest);
        out = result;
    }
    Ok(out)
}

/// Line-by-line rewrite of the OpenFL dialect (the output keeps the input's line count).
fn rewrite(source: &str) -> Result<Rewritten, GlslError> {
    rewrite_mode(source, false)
}

/// Shared rewrite implementation for sprite (`is_post = false`) and fullscreen post-process
/// (`is_post = true`) GLSL shaders. In post mode, `uTime` and `iTime` are automatically mapped
/// to `heaven_time()` (driven by `CustomCameraPostUniform::time_and_res.x`) without consuming
/// custom uniform slots.
fn rewrite_mode(source: &str, is_post: bool) -> Result<Rewritten, GlslError> {
    let mut uniforms = Vec::new();
    let mut samplers: Vec<String> = Vec::new();
    let mut lines: Vec<String> = Vec::new();
    // First pass: declarations.
    for (i, raw) in source.lines().enumerate() {
        let line_no = i + 1;
        let trimmed = raw.trim();
        let code = trimmed.split("//").next().unwrap_or("").trim();
        if code.starts_with("#version")
            || code.starts_with("#pragma")
            || code.starts_with("#extension")
            || code.starts_with("precision ")
            || code.starts_with("varying ")
            || code.starts_with("attribute ")
        {
            lines.push(String::new());
            continue;
        }
        if let Some(decl) = code.strip_prefix("uniform ") {
            let decl = decl.trim_end_matches(';').trim();
            let decl = decl
                .strip_prefix("lowp ")
                .or_else(|| decl.strip_prefix("mediump "))
                .or_else(|| decl.strip_prefix("highp "))
                .unwrap_or(decl)
                .trim();
            let (ty, names) =
                decl.split_once(char::is_whitespace)
                    .ok_or_else(|| GlslError::Unsupported {
                        line: line_no,
                        message: format!("could not read the uniform '{code}'"),
                    })?;
            if !code.ends_with(';') || code.matches(';').count() != 1 {
                return Err(GlslError::Unsupported {
                    line: line_no,
                    message: "put each uniform declaration on its own line".to_string(),
                });
            }
            let names: Vec<&str> = names.split(',').map(str::trim).collect();
            if ty == "sampler2D" {
                for name in names {
                    if name != MAIN_SAMPLER && !samplers.iter().any(|s| s == name) {
                        samplers.push(name.to_string());
                    }
                }
                lines.push(String::new());
                continue;
            }
            let Some((len, glsl_ty)) = uniform_kind(ty) else {
                return Err(GlslError::Unsupported {
                    line: line_no,
                    message: format!("uniform type '{ty}' (use float, int, bool or vecN)"),
                });
            };
            let mut kept = Vec::new();
            for name in &names {
                if name.is_empty() || !name.chars().all(ident_char) {
                    return Err(GlslError::Unsupported {
                        line: line_no,
                        message: format!("uniform '{name}': arrays are not supported"),
                    });
                }
                if is_post && ty == "float" && matches!(*name, "uTime" | "iTime") {
                    continue;
                }
                uniforms.push((name.to_string(), glsl_ty, len));
                kept.push(*name);
            }
            if kept.is_empty() {
                lines.push(String::new());
            } else {
                lines.push(format!("{ty} {};", kept.join(", ")));
            }
            continue;
        }
        lines.push(raw.to_string());
    }
    if samplers.len() > 1 {
        return Err(GlslError::Unsupported {
            line: 1,
            message: format!(
                "{} extra sampler2D uniforms: only one texture besides '{MAIN_SAMPLER}' is supported",
                samplers.len()
            ),
        });
    }
    let aux_sampler = samplers.first().cloned();
    // Second pass: OpenFL names and texture calls.
    let mut body = String::with_capacity(source.len() + 256);
    for (i, line) in lines.into_iter().enumerate() {
        let mut line = rewrite_samples(&line, i + 1, aux_sampler.as_deref(), &samplers)?;
        for (word, with) in [
            ("gl_FragColor", "heaven_frag_color"),
            ("openfl_TextureCoordv", "heaven_uv()"),
            ("openfl_TextureSize", "heaven_tex_size()"),
            ("openfl_Alphav", "heaven_alpha()"),
            ("gl_FragCoord", "heaven_frag_coord()"),
            ("main", "heaven_user_main"),
        ] {
            if line.contains(word) {
                line = replace_word(&line, word, with);
            }
        }
        if is_post {
            for (word, with) in [("uTime", "heaven_time()"), ("iTime", "heaven_time()")] {
                if line.contains(word) {
                    line = replace_word(&line, word, with);
                }
            }
        }
        body.push_str(&line);
        body.push('\n');
    }
    Ok(Rewritten {
        body,
        uniforms,
        aux_sampler,
    })
}

/// Lays the uniforms out in the custom floats, in declaration order.
fn layout(uniforms: &[(String, &'static str, usize)]) -> Result<Vec<GlslUniform>, GlslError> {
    let needed: usize = uniforms.iter().map(|(_, _, len)| len).sum();
    if needed > MAX_UNIFORM_FLOATS {
        return Err(GlslError::TooManyUniforms { needed });
    }
    let mut offset = 0;
    Ok(uniforms
        .iter()
        .map(|(name, _, len)| {
            let u = GlslUniform {
                name: name.clone(),
                offset,
                len: *len,
            };
            offset += len;
            u
        })
        .collect())
}

/// GLSL 450 fragment shader naga translates.
fn glsl_450_with_stubs(
    rewritten: &Rewritten,
    layout: &[GlslUniform],
    stubs: &[(&str, &str)],
) -> (String, usize) {
    let mut head = String::from(
        "#version 450\nlayout(location = 0) out vec4 heaven_out;\nvec4 heaven_frag_color;\n",
    );
    for (_, stub) in stubs {
        head.push_str(stub);
        head.push('\n');
    }
    let prefix_lines = head.lines().count();
    let mut src = head;
    src.push_str(&rewritten.body);
    src.push_str("void heaven_init_uniforms() {\n");
    for (u, (_, ty, _)) in layout.iter().zip(&rewritten.uniforms) {
        let parts: Vec<String> = (u.offset..u.offset + u.len)
            .map(|i| format!("heaven_param({i})"))
            .collect();
        let value = match *ty {
            "int" => format!("int({})", parts[0]),
            "bool" => format!("{} != 0.0", parts[0]),
            "float" => parts[0].clone(),
            ty => format!("{ty}({})", parts.join(", ")),
        };
        src.push_str(&format!("    {} = {value};\n", u.name));
    }
    src.push_str("}\nvoid main() {\n    heaven_init_uniforms();\n    heaven_frag_color = vec4(0.0);\n    heaven_user_main();\n    heaven_out = heaven_frag_color;\n}\n");
    (src, prefix_lines)
}

/// Removes the top-level WGSL item (function or struct) that starts with `header` from naga's
/// output, with the attribute lines right above it.
fn remove_item(wgsl: &mut String, header: &str) -> bool {
    let Some(at) = wgsl
        .match_indices(header)
        .map(|(i, _)| i)
        .find(|&i| i == 0 || wgsl.as_bytes().get(i - 1) == Some(&b'\n'))
    else {
        return false;
    };
    let Some(open) = wgsl[at..].find('{').map(|o| at + o) else {
        return false;
    };
    let mut depth = 0usize;
    let mut end = None;
    for (i, c) in wgsl[open..].char_indices() {
        match c {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    end = Some(open + i + 1);
                    break;
                }
            }
            _ => {}
        }
    }
    let Some(mut end) = end else {
        return false;
    };
    if wgsl[end..].starts_with('\n') {
        end += 1;
    }
    let mut start = at;
    while start > 0 {
        let prev_start = wgsl[..start - 1].rfind('\n').map_or(0, |p| p + 1);
        if wgsl[prev_start..start].trim_start().starts_with('@') {
            start = prev_start;
        } else {
            break;
        }
    }
    wgsl.replace_range(start..end, "");
    true
}

/// 1-based line of `span` in the generated GLSL, mapped to the mod file's line.
fn mod_line(
    span: naga::Span,
    glsl: &str,
    prefix_lines: usize,
    source_lines: usize,
) -> Option<usize> {
    if span == naga::Span::default() {
        return None;
    }
    let line = span.location(glsl).line_number as usize;
    line.checked_sub(prefix_lines)
        .filter(|l| (1..=source_lines).contains(l))
}

/// WGSL translation of the rewritten shader without the engine stand-ins and entry point.
fn translate_with_stubs(
    glsl: &str,
    prefix_lines: usize,
    source_lines: usize,
    stubs: &[(&str, &str)],
) -> Result<String, GlslError> {
    let mut frontend = naga::front::glsl::Frontend::default();
    let options = naga::front::glsl::Options::from(naga::ShaderStage::Fragment);
    let module = frontend.parse(&options, glsl).map_err(|errors| {
        let first = errors.errors.first();
        GlslError::Compile {
            line: first.and_then(|e| mod_line(e.meta, glsl, prefix_lines, source_lines)),
            message: first.map_or_else(|| errors.to_string(), |e| e.kind.to_string()),
        }
    })?;
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::default(),
    )
    .validate(&module)
    .map_err(|err| GlslError::Compile {
        line: err
            .spans()
            .next()
            .and_then(|(span, _)| mod_line(*span, glsl, prefix_lines, source_lines)),
        message: err.as_inner().to_string(),
    })?;
    let mut wgsl =
        naga::back::wgsl::write_string(&module, &info, naga::back::wgsl::WriterFlags::empty())
            .map_err(|err| GlslError::Compile {
                line: None,
                message: err.to_string(),
            })?;
    for (name, _) in stubs {
        remove_item(&mut wgsl, &format!("fn {name}("));
    }
    // The GLSL `main` becomes `main_1` (plus the `main` entry point and its output struct).
    remove_item(&mut wgsl, "fn main_1(");
    remove_item(&mut wgsl, "fn main(");
    remove_item(&mut wgsl, "struct FragmentOutput {");
    Ok(wgsl)
}

/// Engine functions behind the rewritten names, and the fragment entry point.
const WRAPPER_FUNCTIONS: &str = r"
var<private> heaven_mesh_uv: vec2<f32>;
var<private> heaven_mesh_position: vec4<f32>;

fn heaven_uv() -> vec2<f32> { return heaven_mesh_uv; }
fn heaven_tex_size() -> vec2<f32> {
    return max(vec2<f32>(textureDimensions(heaven_texture)), vec2<f32>(1.0));
}
fn heaven_frag_coord() -> vec4<f32> { return heaven_mesh_position; }
fn heaven_alpha() -> f32 { return 1.0; }

// OpenFL samples sRGB, premultiplied texels.
fn heaven_premultiplied_srgb(lin: vec4<f32>) -> vec4<f32> {
    let srgb = heaven_linear_to_srgb(max(lin.rgb, vec3<f32>(0.0)));
    if (heaven_fx.flags.y & 2048u) != 0u {
        return vec4<f32>(srgb, lin.a);
    }
    return vec4<f32>(srgb * lin.a, lin.a);
}
fn heaven_tex(uv: vec2<f32>) -> vec4<f32> {
    return heaven_premultiplied_srgb(textureSampleLevel(heaven_texture, heaven_sampler, uv, 0.0));
}
fn heaven_aux(uv: vec2<f32>) -> vec4<f32> {
    return heaven_premultiplied_srgb(textureSampleLevel(heaven_aux_texture, heaven_aux_sampler, uv, 0.0));
}
fn heaven_param(i: i32) -> f32 {
    let row = clamp(i, 0, 15) / 4;
    let col = clamp(i, 0, 15) % 4;
    var v = heaven_fx.custom_0;
    if row == 1 { v = heaven_fx.custom_1; }
    if row == 2 { v = heaven_fx.custom_2; }
    if row == 3 { v = heaven_fx.custom_3; }
    return v[col];
}

@fragment
fn fragment(mesh: VertexOutput) -> @location(0) vec4<f32> {
    let instance_index = mesh.instance_index;
    heaven_mesh_uv = heaven_sprite_functions::get_final_uv(mesh.uv, instance_index);
    heaven_mesh_position = mesh.position;
    heaven_init_uniforms();
    heaven_frag_color = vec4<f32>(0.0);
    heaven_user_main();
    // Back from OpenFL's premultiplied sRGB to the engine's straight linear colour.
    let out_srgb = heaven_frag_color;
    var straight = vec3<f32>(0.0);
    if out_srgb.a > 0.0 {
        straight = clamp(out_srgb.rgb / out_srgb.a, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    var lin_col = vec4<f32>(heaven_srgb_to_linear(straight), clamp(out_srgb.a, 0.0, 1.0));
    lin_col = heaven_sprite_functions::get_final_color(lin_col, instance_index);

@if(TONEMAP_IN_SHADER)
    lin_col = heaven_tonemapping::tone_mapping(lin_col, heaven_view.color_grading);

@if(SRGB_OUTPUT) {
    // sRGB compositing: encode, then premultiply for the Multiply and Screen blend states.
    var out_col = vec4<f32>(heaven_out_linear_to_srgb(max(lin_col.rgb, vec3<f32>(0.0))), lin_col.a);
    if heaven_fx.flags.z == 2u || heaven_fx.flags.z == 3u {
        out_col = vec4<f32>(out_col.rgb * out_col.a, out_col.a);
    }
    return out_col;
} @else {
    // Multiply and Screen blend states expect premultiplied colour.
    if heaven_fx.flags.z == 2u || heaven_fx.flags.z == 3u {
        lin_col = vec4<f32>(lin_col.rgb * lin_col.a, lin_col.a);
    }

@if(OKLAB_OUTPUT)
    lin_col = vec4<f32>(heaven_linear_rgb_to_oklab(lin_col.rgb), lin_col.a);

    return lin_col;
}
}
";

const WRAPPER_HEADER: &str = r"import bevy_sprite_render::{
    mesh2d::vertex_output::VertexOutput,
    mesh2d::view_bindings::view as heaven_view,
    sprite_mesh::bindings::{texture as heaven_texture, texture_sampler as heaven_sampler},
    sprite_mesh::functions as heaven_sprite_functions,
};
import bevy_render::color_operations::{
    linear_to_srgb as heaven_linear_to_srgb, srgb_to_linear as heaven_srgb_to_linear,
};

@if(TONEMAP_IN_SHADER)
import bevy_core_pipeline::tonemapping as heaven_tonemapping;
@if(SRGB_OUTPUT)
import bevy_render::color_operations::linear_to_srgb as heaven_out_linear_to_srgb;
@if(OKLAB_OUTPUT)
import bevy_render::color_operations::linear_rgb_to_oklab as heaven_linear_rgb_to_oklab;

struct HeavenSpriteUniform {
    flags: vec4<u32>,
    time_and_extra: vec4<f32>,
    wiggle_and_rain: vec4<f32>,
    hue_col0: vec4<f32>,
    hue_col1: vec4<f32>,
    hue_col2: vec4<f32>,
    sat_col0: vec4<f32>,
    sat_col1: vec4<f32>,
    sat_col2: vec4<f32>,
    drop_color_and_mask: vec4<f32>,
    drop_angle_and_rain: vec4<f32>,
    custom_0: vec4<f32>,
    custom_1: vec4<f32>,
    custom_2: vec4<f32>,
    custom_3: vec4<f32>,
    filter_0: vec4<f32>,
    filter_1: vec4<f32>,
};

@group(constants::MATERIAL_BIND_GROUP) @binding(20) var<uniform> heaven_fx: HeavenSpriteUniform;
@group(constants::MATERIAL_BIND_GROUP) @binding(21) var heaven_aux_texture: texture_2d<f32>;
@group(constants::MATERIAL_BIND_GROUP) @binding(22) var heaven_aux_sampler: sampler;
";

/// Fullscreen post-process WESL wrapper matching `stage_blend_post.rs` /
/// `funkin_rain_post.wesl` bindings and OpenFL's premultiplied sRGB round-trip.
const POST_WRAPPER_HEADER: &str = r"import bevy_core_pipeline::fullscreen_vertex_shader::FullscreenVertexOutput;

struct CustomCameraPostUniform {
    time_and_res: vec4<f32>,
    custom_0: vec4<f32>,
    custom_1: vec4<f32>,
    custom_2: vec4<f32>,
    custom_3: vec4<f32>,
};

@group(0) @binding(0) var screen_texture: texture_2d<f32>;
@group(0) @binding(1) var texture_sampler: sampler;
@group(0) @binding(2) var<uniform> heaven_fx: CustomCameraPostUniform;
";

const POST_WRAPPER_FUNCTIONS: &str = r"
var<private> heaven_post_uv: vec2<f32>;
var<private> heaven_post_position: vec4<f32>;

fn heaven_uv() -> vec2<f32> { return heaven_post_uv; }
fn heaven_tex_size() -> vec2<f32> {
    return max(vec2<f32>(textureDimensions(screen_texture)), vec2<f32>(1.0));
}
fn heaven_frag_coord() -> vec4<f32> { return heaven_post_position; }
fn heaven_alpha() -> f32 { return 1.0; }
fn heaven_time() -> f32 { return heaven_fx.time_and_res.x; }

// OpenFL samples sRGB, premultiplied texels. The cameras composite in sRGB
// (`CompositingSpace::Srgb`), so the screen texture already holds sRGB values.
fn heaven_tex(uv: vec2<f32>) -> vec4<f32> {
    let srgb = textureSampleLevel(screen_texture, texture_sampler, uv, 0.0);
    return vec4<f32>(srgb.rgb * srgb.a, srgb.a);
}
fn heaven_aux(uv: vec2<f32>) -> vec4<f32> {
    return heaven_tex(uv);
}
fn heaven_param(i: i32) -> f32 {
    let row = clamp(i, 0, 15) / 4;
    let col = clamp(i, 0, 15) % 4;
    var v = heaven_fx.custom_0;
    if row == 1 { v = heaven_fx.custom_1; }
    if row == 2 { v = heaven_fx.custom_2; }
    if row == 3 { v = heaven_fx.custom_3; }
    return v[col];
}

@fragment
fn fragment(in: FullscreenVertexOutput) -> @location(0) vec4<f32> {
    heaven_post_uv = in.uv;
    heaven_post_position = in.position;
    heaven_init_uniforms();
    heaven_frag_color = vec4<f32>(0.0);
    heaven_user_main();
    // Back from OpenFL's premultiplied sRGB to the render target's straight sRGB colour.
    let out_srgb = heaven_frag_color;
    var straight = vec3<f32>(0.0);
    if out_srgb.a > 0.0 {
        straight = clamp(out_srgb.rgb / out_srgb.a, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    return vec4<f32>(straight, clamp(out_srgb.a, 0.0, 1.0));
}
";

/// Converts an OpenFL/Flixel GLSL fragment shader to the engine's WESL sprite shader.
pub fn convert(source: &str) -> Result<ConvertedShader, GlslError> {
    let rewritten = rewrite(source)?;
    let uniforms = layout(&rewritten.uniforms)?;
    let (glsl, prefix_lines) = glsl_450_with_stubs(&rewritten, &uniforms, STUB_FUNCTIONS);
    let translated =
        translate_with_stubs(&glsl, prefix_lines, source.lines().count(), STUB_FUNCTIONS)?;
    let mut wesl = String::with_capacity(WRAPPER_HEADER.len() + translated.len() + 4096);
    wesl.push_str(WRAPPER_HEADER);
    wesl.push_str("\n// Converted from the mod's GLSL.\n");
    wesl.push_str(&translated);
    wesl.push_str(WRAPPER_FUNCTIONS);
    Ok(ConvertedShader {
        wesl,
        uniforms,
        aux_sampler: rewritten.aux_sampler,
    })
}

/// Converts an OpenFL/Flixel GLSL fragment shader to a fullscreen camera post-process WESL shader.
pub fn convert_post(source: &str) -> Result<ConvertedShader, GlslError> {
    let rewritten = rewrite_mode(source, true)?;
    let uniforms = layout(&rewritten.uniforms)?;
    let (glsl, prefix_lines) = glsl_450_with_stubs(&rewritten, &uniforms, POST_STUB_FUNCTIONS);
    let translated = translate_with_stubs(
        &glsl,
        prefix_lines,
        source.lines().count(),
        POST_STUB_FUNCTIONS,
    )?;
    let mut wesl = String::with_capacity(POST_WRAPPER_HEADER.len() + translated.len() + 4096);
    wesl.push_str(POST_WRAPPER_HEADER);
    wesl.push_str("\n// Converted from the mod's post-process GLSL.\n");
    wesl.push_str(&translated);
    wesl.push_str(POST_WRAPPER_FUNCTIONS);
    Ok(ConvertedShader {
        wesl,
        uniforms,
        aux_sampler: rewritten.aux_sampler,
    })
}

/// File extensions of GLSL mod shaders.
pub const GLSL_EXTENSIONS: [&str; 2] = ["frag", "glsl"];

/// `userdata/shader-cache/` (or the platform cache directory).
pub fn default_cache_dir() -> std::path::PathBuf {
    static DIR: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| heaven_app::resolve_user_paths().shader_cache_dir())
        .clone()
}

/// Writes `values` (as many as `uniform` takes) into the sixteen custom floats.
pub fn write_uniform(custom: &mut [[f32; 4]; 4], uniform: &GlslUniform, values: [f32; 4]) {
    for (i, value) in values.into_iter().take(uniform.len).enumerate() {
        let slot = uniform.offset + i;
        if let Some(row) = custom.get_mut(slot / 4) {
            row[slot % 4] = value;
        }
    }
}

/// Cache file of a source: optional prefix, converter version, and content hash.
fn cache_file_with_prefix(dir: &Path, prefix: &str, source: &str) -> std::path::PathBuf {
    let mut bytes = Vec::with_capacity(prefix.len() + 1 + source.len() + 4);
    bytes.extend_from_slice(&CONVERTER_VERSION.to_le_bytes());
    if !prefix.is_empty() {
        bytes.extend_from_slice(prefix.as_bytes());
        bytes.push(0);
    }
    bytes.extend_from_slice(source.as_bytes());
    let hash = crate::core::render::texture_quality::content_hash(&bytes);
    if prefix.is_empty() {
        dir.join(format!("{hash:016x}.json"))
    } else {
        dir.join(format!("{prefix}_{hash:016x}.json"))
    }
}

#[derive(Serialize, Deserialize)]
struct CacheEntry<'a> {
    version: u32,
    source: Cow<'a, str>,
    shader: ConvertedShader,
}

fn convert_cached_with_prefix(
    source: &str,
    dir: Option<&Path>,
    prefix: &str,
    converter: fn(&str) -> Result<ConvertedShader, GlslError>,
) -> Result<ConvertedShader, GlslError> {
    let Some(dir) = dir else {
        return converter(source);
    };
    let file = cache_file_with_prefix(dir, prefix, source);
    if let Ok(bytes) = std::fs::read(&file)
        && let Ok(entry) = serde_json::from_slice::<CacheEntry>(&bytes)
        && entry.version == CONVERTER_VERSION
        && entry.source == source
    {
        return Ok(entry.shader);
    }
    let shader = converter(source)?;
    let entry = CacheEntry {
        version: CONVERTER_VERSION,
        source: Cow::Borrowed(source),
        shader,
    };
    let written = serde_json::to_vec(&entry)
        .map_err(std::io::Error::other)
        .and_then(|json| {
            std::fs::create_dir_all(dir)?;
            let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
            std::fs::write(&tmp, json)?;
            std::fs::rename(&tmp, &file).inspect_err(|_| {
                let _ = std::fs::remove_file(&tmp);
            })
        });
    if let Err(err) = written {
        bevy::log::warn!(
            "[Shaders] could not write shader cache {}: {err}",
            file.display()
        );
    }
    Ok(entry.shader)
}

/// [`convert`] through the cache in `dir` (`None`: no cache). Entries hold the source they
/// came from, so a hash collision converts again instead of using the wrong shader.
pub fn convert_cached(source: &str, dir: Option<&Path>) -> Result<ConvertedShader, GlslError> {
    convert_cached_with_prefix(source, dir, "", convert)
}

/// [`convert_post`] through the cache in `dir` (`None`: no cache), stored under a `"post"`
/// prefix so the sprite shader cache is completely untouched.
pub fn convert_post_cached(source: &str, dir: Option<&Path>) -> Result<ConvertedShader, GlslError> {
    convert_cached_with_prefix(source, dir, "post", convert_post)
}

/// The converted GLSL shader `path` names (a `.frag` or `.glsl` file that no `.wgsl`/`.wesl`
/// file shadows), `Ok(None)` when it names something else. Errors carry the file's mod path.
#[allow(clippy::type_complexity)] // One-off pair of the error and the file it is about.
pub fn load_mod_shader(
    mods: &crate::mods::ModRegistry,
    path: &str,
) -> Result<Option<std::sync::Arc<ConvertedShader>>, (String, GlslError)> {
    let trimmed = path.trim();
    if trimmed.is_empty()
        || mods
            .resolve_with_extensions(trimmed, &["wgsl", "wesl"])
            .is_some()
    {
        return Ok(None);
    }
    let Some(file) = mods.resolve_with_extensions(trimmed, &GLSL_EXTENSIONS) else {
        return Ok(None);
    };
    let shown = mods.to_asset_server_path(&file);
    let source = std::fs::read_to_string(&file).map_err(|err| {
        (
            shown.clone(),
            GlslError::Compile {
                line: None,
                message: format!("could not read the file: {err}"),
            },
        )
    })?;
    let cache = default_cache_dir();
    convert_cached(&source, Some(&cache))
        .map(|shader| Some(std::sync::Arc::new(shader)))
        .map_err(|err| (shown, err))
}

/// The converted post-process GLSL shader `path` names (a `.frag` or `.glsl` file that no
/// `.wgsl`/`.wesl` file shadows), `Ok(None)` when it names something else.
#[allow(clippy::type_complexity)] // One-off pair of the error and the file it is about.
pub fn load_mod_post_shader(
    mods: &crate::mods::ModRegistry,
    path: &str,
) -> Result<Option<std::sync::Arc<ConvertedShader>>, (String, GlslError)> {
    let trimmed = path.trim();
    if trimmed.is_empty()
        || mods
            .resolve_with_extensions(trimmed, &["wgsl", "wesl"])
            .is_some()
    {
        return Ok(None);
    }
    let Some(file) = mods.resolve_with_extensions(trimmed, &GLSL_EXTENSIONS) else {
        return Ok(None);
    };
    let shown = mods.to_asset_server_path(&file);
    let source = std::fs::read_to_string(&file).map_err(|err| {
        (
            shown.clone(),
            GlslError::Compile {
                line: None,
                message: format!("could not read the file: {err}"),
            },
        )
    })?;
    let cache = default_cache_dir();
    convert_post_cached(&source, Some(&cache))
        .map(|shader| Some(std::sync::Arc::new(shader)))
        .map_err(|err| (shown, err))
}
