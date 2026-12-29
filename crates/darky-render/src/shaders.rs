//! GPU pipelines for solid rounded quads, textures and the final composite.

pub const QUAD_WGSL: &str = r#"
struct Globals {
    screen: vec2<f32>,
    radius: f32,
    encode_srgb: f32,
    post_multiplied: f32,
};

@group(0) @binding(0) var<uniform> globals: Globals;

struct InstanceIn {
    @location(0) pos: vec2<f32>,
    @location(1) size: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) params: vec4<f32>, // x = radius, y = border width
    @location(4) border_color: vec4<f32>,
    @location(5) clip: vec4<f32>,
};

struct VsOut {
    @builtin(position) position: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) size: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) params: vec4<f32>,
    @location(4) border_color: vec4<f32>,
    @location(5) screen_pos: vec2<f32>,
    @location(6) @interpolate(flat) clip: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) idx: u32, inst: InstanceIn) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
    );
    let corner = corners[idx];
    let local = corner * inst.size;
    let center = inst.pos + inst.size * 0.5;
    let local_center = (corner - vec2<f32>(0.5, 0.5)) * inst.size;
    let c = cos(inst.params.z);
    let s = sin(inst.params.z);
    let rotated = vec2<f32>(
        local_center.x * c - local_center.y * s,
        local_center.x * s + local_center.y * c,
    );
    let px = center + rotated;
    let ndc = vec2<f32>(
        px.x / globals.screen.x * 2.0 - 1.0,
        1.0 - px.y / globals.screen.y * 2.0,
    );
    var out: VsOut;
    out.position = vec4<f32>(ndc, 0.0, 1.0);
    out.local = local;
    out.size = inst.size;
    out.color = inst.color;
    out.params = inst.params;
    out.border_color = inst.border_color;
    out.screen_pos = px;
    out.clip = inst.clip;
    return out;
}

fn sdf_round_box(p: vec2<f32>, half: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - half + vec2<f32>(r, r);
    return length(max(q, vec2<f32>(0.0, 0.0))) + min(max(q.x, q.y), 0.0) - r;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    if (in.screen_pos.x < in.clip.x || in.screen_pos.y < in.clip.y || in.screen_pos.x > in.clip.z || in.screen_pos.y > in.clip.w) {
        discard;
    }
    let half = in.size * 0.5;
    let radius = min(in.params.x, min(half.x, half.y));
    let p = in.local - half;
    let d = sdf_round_box(p, half, radius);
    let aa = 0.75;
    let coverage = clamp(0.5 - d / aa, 0.0, 1.0);
    let border = in.params.y;
    if (border > 0.0) {
        // Anti-alias the inner border edge instead of ramping across the
        // whole border width, and mix in premultiplied alpha space so
        // transparent fills/borders do not pick up dark fringes.
        let border_mask = clamp(0.5 + (d + border) / aa, 0.0, 1.0);
        let fill = vec4<f32>(in.color.rgb * in.color.a, in.color.a);
        let border_pm = vec4<f32>(
            in.border_color.rgb * in.border_color.a,
            in.border_color.a,
        );
        let mixed = mix(fill, border_pm, border_mask);
        return vec4<f32>(mixed.rgb * coverage, mixed.a * coverage);
    }
    let a = in.color.a * coverage;
    return vec4<f32>(in.color.rgb * a, a);
}
"#;

pub const IMAGE_WGSL: &str = r#"
struct Globals {
    screen: vec2<f32>,
    radius: f32,
    encode_srgb: f32,
    post_multiplied: f32,
};

@group(0) @binding(0) var<uniform> globals: Globals;
@group(1) @binding(0) var tex: texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;

struct ImageIn {
    @location(0) pos: vec2<f32>,
    @location(1) size: vec2<f32>,
    @location(2) uv: vec4<f32>,
    @location(3) alpha: f32,
    @location(4) clip: vec4<f32>,
};

struct VsOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) alpha: f32,
    @location(2) @interpolate(flat) clip: vec4<f32>,
    @location(3) screen_pos: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) idx: u32, inst: ImageIn) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
    );
    let corner = corners[idx];
    let px = inst.pos + corner * inst.size;
    let ndc = vec2<f32>(
        px.x / globals.screen.x * 2.0 - 1.0,
        1.0 - px.y / globals.screen.y * 2.0,
    );
    var out: VsOut;
    out.position = vec4<f32>(ndc, 0.0, 1.0);
    out.uv = mix(inst.uv.xy, inst.uv.zw, corner);
    out.alpha = inst.alpha;
    out.clip = inst.clip;
    out.screen_pos = px;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    if (in.screen_pos.x < in.clip.x || in.screen_pos.y < in.clip.y || in.screen_pos.x > in.clip.z || in.screen_pos.y > in.clip.w) {
        discard;
    }
    let c = textureSample(tex, samp, in.uv);
    let a = c.a * in.alpha;
    return vec4<f32>(c.rgb * a, a);
}
"#;

pub const COMPOSITE_WGSL: &str = r#"
struct Globals {
    screen: vec2<f32>,
    radius: f32,
    encode_srgb: f32,
    post_multiplied: f32,
};

@group(0) @binding(0) var<uniform> globals: Globals;
@group(1) @binding(0) var tex: texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;

struct VsOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
    );
    let corner = corners[idx];
    let ndc = vec2<f32>(corner.x * 2.0 - 1.0, 1.0 - corner.y * 2.0);
    var out: VsOut;
    out.position = vec4<f32>(ndc, 0.0, 1.0);
    out.uv = corner;
    return out;
}

fn sdf_round_box(p: vec2<f32>, half: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - half + vec2<f32>(r, r);
    return length(max(q, vec2<f32>(0.0, 0.0))) + min(max(q.x, q.y), 0.0) - r;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let c = textureSample(tex, samp, in.uv);
    var mask = 1.0;
    if (globals.radius > 0.0) {
        let px = in.uv * globals.screen;
        let half = globals.screen * 0.5;
        let d = sdf_round_box(px - half, half, globals.radius);
        mask = clamp(0.5 - d, 0.0, 1.0);
    }
    var rgb = c.rgb;
    // If the window surface is not an sRGB format, encode the linear
    // offscreen result ourselves so colours are not displayed too dark.
    if (globals.encode_srgb > 0.5) {
        let a = max(c.a, 0.00001);
        let straight = clamp(rgb / a, vec3<f32>(0.0), vec3<f32>(1.0));
        let hi = 1.055 * pow(straight, vec3<f32>(1.0 / 2.4)) - 0.055;
        let lo = straight * 12.92;
        rgb = select(lo, hi, straight > vec3<f32>(0.0031308)) * a;
    }
    let out_a = c.a * mask;
    // PreMultiplied surfaces expect rgb already multiplied by alpha; a
    // PostMultiplied surface expects straight colour, so undo the
    // premultiplication (including the rounded-corner coverage mask).
    if (globals.post_multiplied > 0.5) {
        let a = max(c.a, 0.00001);
        return vec4<f32>(rgb / a, out_a);
    }
    return vec4<f32>(rgb * mask, out_a);
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn globals_block(shader: &str) -> &str {
        let start = shader.find("struct Globals").expect("Globals struct");
        let end = shader[start..].find("};").expect("Globals end");
        &shader[start..start + end + 2]
    }

    #[test]
    fn all_embedded_shaders_validate_with_naga() {
        for (name, source) in [
            ("QUAD_WGSL", QUAD_WGSL),
            ("IMAGE_WGSL", IMAGE_WGSL),
            ("COMPOSITE_WGSL", COMPOSITE_WGSL),
        ] {
            let module = naga::front::wgsl::parse_str(source).unwrap_or_else(|err| {
                panic!(
                    "{name} failed WGSL parsing:\n{}",
                    err.emit_to_string(source)
                )
            });
            let mut validator = naga::valid::Validator::new(
                naga::valid::ValidationFlags::all(),
                naga::valid::Capabilities::all(),
            );
            validator
                .validate(&module)
                .unwrap_or_else(|err| panic!("{name} failed naga validation: {err:?}"));
            assert!(
                !module.entry_points.is_empty(),
                "{name} must declare at least one entry point"
            );
        }
    }

    #[test]
    fn all_shaders_share_the_same_globals_layout() {
        for shader in [QUAD_WGSL, IMAGE_WGSL, COMPOSITE_WGSL] {
            let block = globals_block(shader);
            let screen = block.find("screen: vec2<f32>").expect("screen");
            let radius = block.find("radius: f32").expect("radius");
            let encode = block.find("encode_srgb: f32").expect("encode_srgb");
            let post = block.find("post_multiplied: f32").expect("post_multiplied");
            assert!(
                screen < radius && radius < encode && encode < post,
                "{block}"
            );
            assert!(!block.contains("opacity"), "{block}");
        }
    }

    #[test]
    fn quad_border_uses_antialiased_inner_edge_and_premultiplied_mix() {
        assert!(!QUAD_WGSL.contains("smoothstep"));
        assert!(QUAD_WGSL.contains("let border_mask = clamp(0.5 + (d + border) / aa, 0.0, 1.0);"));
        assert!(QUAD_WGSL.contains("in.color.rgb * in.color.a"));
        assert!(QUAD_WGSL.contains("in.border_color.rgb * in.border_color.a"));
        assert!(QUAD_WGSL.contains("mix(fill, border_pm, border_mask)"));
        assert!(!QUAD_WGSL.contains("mix(border_pm, fill, border_mask)"));
    }

    #[test]
    fn quad_border_sdf_math_keeps_interior_fill_and_paints_border_band() {
        fn border_mix(d: f32, border: f32, fill: [f32; 4], border_pm: [f32; 4]) -> [f32; 4] {
            let aa = 0.75;
            let border_mask = (0.5 + (d + border) / aa).clamp(0.0, 1.0);
            let mut out = [0.0; 4];
            for i in 0..4 {
                out[i] = fill[i] * (1.0 - border_mask) + border_pm[i] * border_mask;
            }
            out
        }
        let fill = [0.1, 0.2, 0.3, 0.4];
        let border_pm = [0.5, 0.6, 0.7, 0.8];
        let border = 1.0;
        assert_eq!(border_mix(-20.0, border, fill, border_pm), fill);
        assert_eq!(border_mix(-0.2, border, fill, border_pm), border_pm);
    }

    #[test]
    fn image_shader_clips_and_composite_uses_radius() {
        assert!(IMAGE_WGSL.contains("clip: vec4<f32>"));
        assert!(IMAGE_WGSL.contains("discard"));
        assert!(COMPOSITE_WGSL.contains("globals.radius > 0.0"));
        assert!(COMPOSITE_WGSL.contains("globals.encode_srgb > 0.5"));
        assert!(COMPOSITE_WGSL.contains("globals.post_multiplied > 0.5"));
        assert!(QUAD_WGSL.contains("in.clip"));
    }

    #[test]
    fn composite_unpremultiplies_for_post_multiplied_surfaces() {
        assert!(COMPOSITE_WGSL.contains("if (globals.post_multiplied > 0.5)"));
        assert!(COMPOSITE_WGSL.contains("let a = max(c.a, 0.00001);"));
        assert!(COMPOSITE_WGSL.contains("return vec4<f32>(rgb / a, out_a);"));
        // Premultiplied output still applies the mask to rgb.
        assert!(COMPOSITE_WGSL.contains("return vec4<f32>(rgb * mask, out_a);"));
    }
}
