// Affichage plein écran d'une image de clip, proportions gardées (bandes noires).
// Hap Q : texture YCoCg (DXT5) convertie ici en RVB, d'après la référence HAP.

struct Params {
    scale: vec2<f32>,
    uv_scale: vec2<f32>,
    ycocg: f32,
    has_texture: f32,
    opacity: f32,
    /// 1 : la texture porte une transparence (Hap Alpha, Hap R)
    use_alpha: f32,
};

@group(0) @binding(0) var tex: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var<uniform> params: Params;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, 1.0),
        vec2<f32>(-1.0, 1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
    );
    let xy = corners[i];
    var out: VsOut;
    out.pos = vec4<f32>(xy * params.scale, 0.0, 1.0);
    out.uv = vec2<f32>((xy.x + 1.0) * 0.5, (1.0 - xy.y) * 0.5) * params.uv_scale;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let c = textureSample(tex, samp, in.uv);
    if (params.has_texture < 0.5) {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }
    if (params.ycocg > 0.5) {
        let o = c - vec4<f32>(0.50196078431373, 0.50196078431373, 0.0, 0.0);
        let s = (o.z * (255.0 / 8.0)) + 1.0;
        let co = o.x / s;
        let cg = o.y / s;
        let y = o.w;
        return vec4<f32>(y + co - cg, y + cg, y - co - cg, params.opacity);
    }
    let a = select(1.0, c.a, params.use_alpha > 0.5);
    return vec4<f32>(c.rgb, a * params.opacity);
}
