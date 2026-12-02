// Affichage d'une image de clip dans le canvas, proportions gardées (bandes noires), avec ses
// effets vidéo (jusqu'à 4, dans l'ordre : déformations de l'image, puis couleur).
// Hap Q : texture YCoCg (DXT5) convertie ici en RVB, d'après la référence HAP.
//
// Effets (numéro = rang dans VIDEO_EFFECTS de protocol/src/show.rs, à partir de 1) :
//  1 négatif · 2 noir et blanc · 3 sépia · 4 rotation de teinte · 5 postérisation · 6 vignette ·
//  7 pixelisation · 8 flou · 9 zoom · 10 miroir horizontal · 11 miroir vertical · 12 kaléidoscope ·
//  13 décalage RVB · 14 stroboscope

struct Params {
    scale: vec2<f32>,
    uv_scale: vec2<f32>,
    ycocg: f32,
    has_texture: f32,
    opacity: f32,
    /// 1 : la texture porte une transparence (Hap Alpha, Hap R)
    use_alpha: f32,
    /// effets : (genre, réglage) × 4
    fx_a: vec4<f32>,
    fx_b: vec4<f32>,
    /// temps de l'horloge (stroboscope), et taille du clip en points (pixelisation, flou)
    beat: f32,
    tex_w: f32,
    tex_h: f32,
    /// mode de fusion (rang de `Blend::ALL` : normal, ajout, écran, produit, éclaircir, assombrir)
    blend: f32,
    /// transformation : décalage x, y (fraction du canvas), rotation (radians), proportions du canvas
    xform: vec4<f32>,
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
    // échelle (cadrage compris), rotation dans l'espace du canvas (proportions gardées), décalage
    let aspect = max(params.xform.w, 0.0001);
    let p = xy * params.scale * vec2<f32>(aspect, 1.0);
    let c = cos(-params.xform.z);
    let s = sin(-params.xform.z);
    let r = vec2<f32>(p.x * c - p.y * s, p.x * s + p.y * c) / vec2<f32>(aspect, 1.0);
    out.pos = vec4<f32>(r + vec2<f32>(params.xform.x * 2.0, -params.xform.y * 2.0), 0.0, 1.0);
    // coordonnées 0..1 dans l'image du clip (la marge des blocs 4×4 est retirée au moment de lire)
    out.uv = vec2<f32>((xy.x + 1.0) * 0.5, (1.0 - xy.y) * 0.5);
    return out;
}

/// Couleur du clip au point `n` (0..1), Hap Q converti.
fn sample_clip(n: vec2<f32>) -> vec4<f32> {
    let c = textureSampleLevel(tex, samp, clamp(n, vec2<f32>(0.0), vec2<f32>(1.0)) * params.uv_scale, 0.0);
    if (params.ycocg > 0.5) {
        let o = c - vec4<f32>(0.50196078431373, 0.50196078431373, 0.0, 0.0);
        let s = (o.z * (255.0 / 8.0)) + 1.0;
        let co = o.x / s;
        let cg = o.y / s;
        let y = o.w;
        return vec4<f32>(y + co - cg, y + cg, y - co - cg, 1.0);
    }
    let a = select(1.0, c.a, params.use_alpha > 0.5);
    return vec4<f32>(c.rgb, a);
}

fn effect(k: i32) -> vec2<f32> {
    if (k == 0) { return params.fx_a.xy; }
    if (k == 1) { return params.fx_a.zw; }
    if (k == 2) { return params.fx_b.xy; }
    return params.fx_b.zw;
}

/// Déformations de l'image (avant la lecture du clip).
fn warp(n_in: vec2<f32>, kind: i32, amount: f32) -> vec2<f32> {
    var n = n_in;
    if (kind == 7) {
        // pixelisation : de 120 à 8 cases de large
        let cells = mix(120.0, 8.0, amount);
        let aspect = params.tex_h / max(params.tex_w, 1.0);
        let grid = vec2<f32>(cells, max(1.0, cells * aspect));
        n = (floor(n * grid) + 0.5) / grid;
    } else if (kind == 9) {
        // zoom vers le centre : jusqu'à ×3
        n = (n - 0.5) / mix(1.0, 3.0, amount) + 0.5;
    } else if (kind == 10) {
        n.x = 0.5 - abs(n.x - 0.5);
    } else if (kind == 11) {
        n.y = 0.5 - abs(n.y - 0.5);
    } else if (kind == 12) {
        // kaléidoscope : de 3 à 12 secteurs en miroir autour du centre
        let segments = floor(mix(3.0, 12.0, amount));
        let d = n - 0.5;
        let r = length(d);
        let sector = 6.2831853 / segments;
        var a = atan2(d.y, d.x);
        a = abs((a - sector * floor(a / sector)) - sector * 0.5);
        n = vec2<f32>(cos(a), sin(a)) * r + 0.5;
    }
    return n;
}

/// Effets de couleur (après la lecture du clip).
fn tint(c_in: vec3<f32>, n: vec2<f32>, kind: i32, amount: f32) -> vec3<f32> {
    var c = c_in;
    let gray = dot(c, vec3<f32>(0.299, 0.587, 0.114));
    if (kind == 1) {
        c = mix(c, vec3<f32>(1.0) - c, clamp(amount * 2.0, 0.0, 1.0));
    } else if (kind == 2) {
        c = mix(c, vec3<f32>(gray), clamp(amount * 2.0, 0.0, 1.0));
    } else if (kind == 3) {
        let sepia = vec3<f32>(gray * 1.07, gray * 0.74, gray * 0.43);
        c = mix(c, clamp(sepia, vec3<f32>(0.0), vec3<f32>(1.0)), clamp(amount * 2.0, 0.0, 1.0));
    } else if (kind == 4) {
        // rotation de teinte (formule de Rodrigues autour de l'axe des gris)
        let angle = amount * 6.2831853;
        let k = vec3<f32>(0.57735);
        let cosa = cos(angle);
        c = c * cosa + cross(k, c) * sin(angle) + k * dot(k, c) * (1.0 - cosa);
    } else if (kind == 5) {
        let levels = floor(mix(16.0, 2.0, amount));
        c = floor(c * levels + 0.5) / levels;
    } else if (kind == 6) {
        let d = distance(n, vec2<f32>(0.5));
        c = c * (1.0 - smoothstep(0.75 - amount * 0.5, 0.95 - amount * 0.3, d * 1.414) * amount * 1.5);
    }
    return clamp(c, vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    if (params.has_texture < 0.5) {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }
    var n = in.uv;
    var alpha_gain = 1.0;
    var rgb_shift = 0.0;
    var blur = 0.0;
    for (var i = 0; i < 4; i++) {
        let e = effect(i);
        let kind = i32(e.x + 0.5);
        n = warp(n, kind, e.y);
        if (kind == 13) { rgb_shift = e.y; }
        if (kind == 8) { blur = e.y; }
        if (kind == 14) {
            // stroboscope : 1 à 8 éclairs par temps, allumé la moitié du temps
            let rate = floor(mix(1.0, 8.0, e.y));
            if (fract(params.beat * rate) > 0.5) { alpha_gain = 0.0; }
        }
    }
    var c = sample_clip(n);
    if (blur > 0.0) {
        // flou : 9 échantillons autour du point, rayon jusqu'à 1 % de l'image
        let r = blur * 0.012;
        var sum = c;
        sum += sample_clip(n + vec2<f32>(r, 0.0));
        sum += sample_clip(n - vec2<f32>(r, 0.0));
        sum += sample_clip(n + vec2<f32>(0.0, r));
        sum += sample_clip(n - vec2<f32>(0.0, r));
        sum += sample_clip(n + vec2<f32>(r, r) * 0.7);
        sum += sample_clip(n - vec2<f32>(r, r) * 0.7);
        sum += sample_clip(n + vec2<f32>(r, -r) * 0.7);
        sum += sample_clip(n + vec2<f32>(-r, r) * 0.7);
        c = sum / 9.0;
    }
    if (rgb_shift > 0.0) {
        let d = rgb_shift * 0.02;
        c = vec4<f32>(sample_clip(n + vec2<f32>(d, 0.0)).r, c.g, sample_clip(n - vec2<f32>(d, 0.0)).b, c.a);
    }
    var rgb = c.rgb;
    for (var i = 0; i < 4; i++) {
        let e = effect(i);
        rgb = tint(rgb, n, i32(e.x + 0.5), e.y);
    }
    let a = c.a * params.opacity * alpha_gain;
    let mode = i32(params.blend + 0.5);
    // ajout, écran, éclaircir : couleur prémultipliée ; produit, assombrir : mélangée vers le blanc
    if (mode == 1 || mode == 2 || mode == 4) {
        return vec4<f32>(rgb * a, a);
    }
    if (mode == 3 || mode == 5) {
        return vec4<f32>(mix(vec3<f32>(1.0), rgb, a), a);
    }
    return vec4<f32>(rgb, a);
}
