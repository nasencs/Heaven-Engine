//! OpenFL/Flixel GLSL mod shaders converted to the engine's sprite shader.

use crate::play::shaders::glsl::{
    GlslError, convert, convert_cached, convert_post, convert_post_cached,
};

/// A typical `FlxRuntimeShader` fragment shader.
const WAVY: &str = "#pragma header
precision mediump float;

uniform float iTime;
uniform vec2 offset;
uniform bool enabled;

vec2 wave(vec2 uv) {
    return uv + vec2(sin(uv.y * 20.0 + iTime) * 0.01, 0.0) + offset;
}

void main()
{
    vec2 uv = openfl_TextureCoordv;
    if (enabled) {
        uv = wave(uv);
    }
    vec4 color = flixel_texture2D(bitmap, uv);
    gl_FragColor = vec4(color.rgb * 0.5, color.a) * openfl_Alphav;
}
";

#[test]
fn flixel_shaders_convert_to_a_sprite_shader_with_named_uniforms() {
    let shader = convert(WAVY).expect("converts");
    let names: Vec<(&str, usize, usize)> = shader
        .uniforms
        .iter()
        .map(|u| (u.name.as_str(), u.offset, u.len))
        .collect();
    assert_eq!(
        names,
        [("iTime", 0, 1), ("offset", 1, 2), ("enabled", 3, 1)]
    );
    assert_eq!(shader.aux_sampler, None);
    // The wrapper's entry point and the mod's code, without naga's stand-ins.
    assert!(shader.wesl.contains("fn fragment(mesh: VertexOutput)"));
    assert!(shader.wesl.contains("fn wave("));
    assert!(shader.wesl.contains("fn heaven_user_main("));
    assert_eq!(shader.wesl.matches("fn heaven_tex(").count(), 1);
    assert_eq!(shader.wesl.matches("fn heaven_param(").count(), 1);
    assert!(!shader.wesl.contains("FragmentOutput"));
}

#[test]
fn conversion_errors_point_at_the_mods_line() {
    let broken = "#pragma header\nuniform float iTime;\n\nvoid main()\n{\n    vec4 c = flixel_texture2D(bitmap, openfl_TextureCoordv);\n    gl_FragColor = c * undefinedThing;\n}\n";
    match convert(broken) {
        Err(GlslError::Compile { line, message }) => {
            assert_eq!(line, Some(7), "{message}");
            assert!(message.contains("undefinedThing"), "{message}");
        }
        other => panic!("expected a compile error, got {other:?}"),
    }

    let arrays =
        "#pragma header\nuniform float weights[4];\nvoid main() { gl_FragColor = vec4(1.0); }\n";
    assert!(matches!(
        convert(arrays),
        Err(GlslError::Unsupported { line: 2, .. })
    ));
    let samplers = "#pragma header\nuniform sampler2D a;\nuniform sampler2D b;\nvoid main() { gl_FragColor = vec4(1.0); }\n";
    assert!(matches!(
        convert(samplers),
        Err(GlslError::Unsupported { .. })
    ));
    let too_many = "#pragma header\nuniform vec4 a;\nuniform vec4 b;\nuniform vec4 c;\nuniform vec4 d;\nuniform float e;\nvoid main() { gl_FragColor = vec4(a.x + b.x + c.x + d.x + e); }\n";
    assert_eq!(
        convert(too_many),
        Err(GlslError::TooManyUniforms { needed: 17 })
    );
}

#[test]
fn a_second_sampler_reads_the_shader_tex_texture() {
    let source = "#pragma header\nuniform sampler2D mask;\nuniform int mode;\nvoid main()\n{\n    vec4 base = texture2D(bitmap, openfl_TextureCoordv);\n    vec4 m = texture2D(mask, openfl_TextureCoordv);\n    gl_FragColor = mode == 1 ? base * m.a : base;\n}\n";
    let shader = convert(source).expect("converts");
    assert_eq!(shader.aux_sampler.as_deref(), Some("mask"));
    assert!(shader.wesl.contains("heaven_aux("), "{}", shader.wesl);
    let mode = shader.uniform("mode").expect("mode uniform");
    assert_eq!((mode.offset, mode.len), (0, 1));
}

#[test]
fn uniforms_are_written_to_their_custom_floats() {
    use crate::play::shaders::glsl::{GlslUniform, write_uniform};
    let mut custom = [[0.0_f32; 4]; 4];
    let tint = GlslUniform {
        name: "tint".to_string(),
        offset: 3,
        len: 3,
    };
    write_uniform(&mut custom, &tint, [0.1, 0.2, 0.3, 0.9]);
    assert_eq!(custom[0], [0.0, 0.0, 0.0, 0.1]);
    assert_eq!(custom[1], [0.2, 0.3, 0.0, 0.0]);
    // Out-of-range layouts are ignored rather than panicking.
    let past_end = GlslUniform {
        name: "x".to_string(),
        offset: 15,
        len: 4,
    };
    write_uniform(&mut custom, &past_end, [1.0, 1.0, 1.0, 1.0]);
    assert_eq!(custom[3], [0.0, 0.0, 0.0, 1.0]);
}

#[test]
fn conversions_are_cached_per_source() {
    let dir = std::env::temp_dir().join(format!(
        "heaven-shader-cache-test-{}-{}",
        std::process::id(),
        line!()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    let first = convert_cached(WAVY, Some(&dir)).expect("converts");
    let files: Vec<_> = std::fs::read_dir(&dir)
        .expect("cache dir")
        .filter_map(Result::ok)
        .collect();
    assert_eq!(files.len(), 1);
    // A cached entry is used as is: corrupting its WESL shows it was read back.
    let path = files[0].path();
    let text = std::fs::read_to_string(&path).expect("cache file");
    std::fs::write(&path, text.replace("fn wave(", "fn wave_cached(")).expect("rewrite");
    let second = convert_cached(WAVY, Some(&dir)).expect("cached");
    assert!(second.wesl.contains("fn wave_cached("));
    assert_eq!(second.uniforms, first.uniforms);
    // Another source gets its own entry; an unreadable entry converts again.
    std::fs::write(&path, b"not json").expect("corrupt");
    assert_eq!(convert_cached(WAVY, Some(&dir)).expect("reconverts"), first);
    let _ = std::fs::remove_dir_all(&dir);
}

/// An OpenFL camera filter: reads the screen through `bitmap` like a sprite shader does.
const CHROMATIC: &str = r#"
    #pragma header
    uniform float rOffset;
    uniform float gOffset;
    uniform float bOffset;
    uniform float uTime;

    void main() {
        vec2 uv = openfl_TextureCoordv;
        float wobble = sin(uTime * 2.0 + uv.y * openfl_TextureSize.y * 0.01) * 0.001;
        vec4 r = flixel_texture2D(bitmap, uv + vec2(rOffset + wobble, 0.0));
        vec4 g = flixel_texture2D(bitmap, uv + vec2(gOffset, 0.0));
        vec4 b = flixel_texture2D(bitmap, uv + vec2(bOffset - wobble, 0.0));
        gl_FragColor = vec4(r.r, g.g, b.b, g.a);
    }
"#;

#[test]
fn camera_filters_convert_to_a_fullscreen_post_process_shader() {
    let converted = convert_post(CHROMATIC).expect("post shader should convert cleanly");
    assert!(converted.wesl.contains("FullscreenVertexOutput"));
    assert!(
        converted
            .wesl
            .contains("@group(0) @binding(0) var screen_texture: texture_2d<f32>;")
    );
    assert!(
        converted
            .wesl
            .contains("@group(0) @binding(1) var texture_sampler: sampler;")
    );
    assert!(
        converted
            .wesl
            .contains("@group(0) @binding(2) var<uniform> heaven_fx: CustomCameraPostUniform;")
    );
    // The cameras composite in sRGB, so the screen texture is read and written as sRGB, only
    // premultiplied for the OpenFL shader and back.
    assert!(
        converted
            .wesl
            .contains("vec4<f32>(srgb.rgb * srgb.a, srgb.a)")
    );
    assert!(!converted.wesl.contains("heaven_linear_to_srgb"));
    assert!(!converted.wesl.contains("heaven_srgb_to_linear"));
    assert!(converted.wesl.contains("heaven_time()"));
    assert!(converted.wesl.contains("textureDimensions(screen_texture)"));
    assert!(!converted.wesl.contains("MATERIAL_BIND_GROUP"));

    // `uTime` is mapped directly to `heaven_time()` without consuming a custom slot.
    assert_eq!(converted.uniforms.len(), 3);
    let offset = |name: &str| converted.uniform(name).map(|u| u.offset);
    assert_eq!(offset("rOffset"), Some(0));
    assert_eq!(offset("gOffset"), Some(1));
    assert_eq!(offset("bOffset"), Some(2));
    assert!(converted.uniform("uTime").is_none());
}

#[test]
fn camera_filter_conversions_are_cached_apart_from_sprite_shaders() {
    let dir = std::env::temp_dir().join(format!(
        "heaven-shader-cache-test-{}-{}",
        std::process::id(),
        line!()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    // The same source converted both ways gets two entries; the post one is prefixed.
    let sprite = convert_cached(CHROMATIC, Some(&dir)).expect("sprite conversion");
    let post = convert_post_cached(CHROMATIC, Some(&dir)).expect("post conversion");
    assert_ne!(sprite.wesl, post.wesl);
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .expect("cache dir")
        .filter_map(Result::ok)
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names.len(), 2, "{names:?}");
    assert_eq!(
        names.iter().filter(|n| n.starts_with("post_")).count(),
        1,
        "{names:?}"
    );
    // Reading back returns the post shader, not the sprite shader stored beside it.
    assert_eq!(
        convert_post_cached(CHROMATIC, Some(&dir)).expect("cached post"),
        post
    );
    let _ = std::fs::remove_dir_all(&dir);
}
