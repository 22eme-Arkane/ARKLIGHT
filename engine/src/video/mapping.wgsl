// Mapping : dessin des surfaces d'une sortie. Chaque surface montre une zone du canvas, déformée
// par son maillage (préparé à l'avance), avec ses fondus de bords (edge blending), puis le masque
// de la sortie. Mire de calage : grille, bords et couleur propre à chaque surface.

struct Params {
    /// 1 : mire de calage affichée
    test_pattern: f32,
    _pad0: f32,
    _pad1: f32,
    _pad2: f32,
};

@group(0) @binding(0) var canvas: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var mask: texture_2d<f32>;
@group(0) @binding(3) var<uniform> params: Params;

struct VsIn {
    @location(0) pos: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) local: vec2<f32>,
    @location(3) extra: vec4<f32>,
    @location(4) blend: vec4<f32>,
};

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) local: vec2<f32>,
    @location(2) extra: vec4<f32>,
    @location(3) blend: vec4<f32>,
    @location(4) screen: vec2<f32>,
};

@vertex
fn vs_main(v: VsIn) -> VsOut {
    var out: VsOut;
    out.pos = vec4<f32>(v.pos.x * 2.0 - 1.0, 1.0 - v.pos.y * 2.0, 0.0, 1.0);
    out.uv = v.uv;
    out.local = v.local;
    out.extra = v.extra;
    out.blend = v.blend;
    out.screen = v.pos;
    return out;
}

// rampe de fondu d'un bord (douce, avec correction de gamma pour un raccord sans bande claire)
fn ramp(d: f32, width: f32) -> f32 {
    if (width <= 0.0) {
        return 1.0;
    }
    let t = clamp(d / width, 0.0, 1.0);
    return pow(t * t * (3.0 - 2.0 * t), 1.0 / 2.2);
}

fn hue(i: f32) -> vec3<f32> {
    let h = fract(i * 0.61803398875);
    let k = vec3<f32>(0.0, 2.0 / 3.0, 1.0 / 3.0);
    return clamp(abs(fract(vec3<f32>(h) + k) * 6.0 - 3.0) - 1.0, vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let opacity = in.extra.x;
    let edge = ramp(in.local.x, in.blend.x) * ramp(in.local.y, in.blend.y)
        * ramp(1.0 - in.local.x, in.blend.z) * ramp(1.0 - in.local.y, in.blend.w);
    let m = textureSample(mask, samp, in.screen).r;
    var rgb = textureSample(canvas, samp, in.uv).rgb;
    if (params.test_pattern > 0.5) {
        // mire : grille de 10 × 10 dans la surface, bords épais, teinte propre à la surface
        let g = abs(fract(in.local * 10.0 + 0.5) - 0.5) / fwidth(in.local * 10.0);
        let line = 1.0 - clamp(min(g.x, g.y), 0.0, 1.0);
        let b = min(min(in.local.x, in.local.y), min(1.0 - in.local.x, 1.0 - in.local.y)) / max(fwidth(in.local.x), fwidth(in.local.y));
        let border = 1.0 - clamp(b / 3.0, 0.0, 1.0);
        let cross = 1.0 - clamp(min(abs(in.local.x - 0.5), abs(in.local.y - 0.5)) / (2.0 * max(fwidth(in.local.x), fwidth(in.local.y))), 0.0, 1.0);
        rgb = mix(hue(in.extra.y) * 0.35, vec3<f32>(1.0), max(max(line, border), cross));
    }
    let a = clamp(opacity * edge * m, 0.0, 1.0);
    // couleur prémultipliée : les surfaces qui se recouvrent se fondent proprement
    return vec4<f32>(rgb * a, a);
}
