// Affichage d'une image de clip dans le canvas, proportions gardées (bandes noires), avec ses
// effets vidéo (jusqu'à 4, dans l'ordre : déformations de l'image, puis couleur).
// Hap Q : texture YCoCg (DXT5) convertie ici en RVB, d'après la référence HAP.
//
// Effets (numéro = rang dans VIDEO_EFFECTS de protocol/src/show.rs, à partir de 1) :
//  1 négatif · 2 noir et blanc · 3 sépia · 4 rotation de teinte · 5 postérisation · 6 vignette ·
//  7 pixelisation · 8 flou · 9 zoom · 10 miroir horizontal · 11 miroir vertical · 12 kaléidoscope ·
//  13 décalage RVB · 14 stroboscope
// Glitch, changés à chaque double croche (calés sur le tempo) :
//  15 tranches · 16 étirement · 17 coulure · 18 blocs · 19 aberration · 20 VHS · 21 onde liquide ·
//  22 éclats · 23 neige numérique · 24 couleurs cassées · 25 écho · 26 saccade · 27 traînées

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

/// Hasard reproductible (hash de Dave Hoskins, sans sinus : stable sur toutes les cartes).
fn hash2(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

fn hash1(x: f32) -> f32 {
    return hash2(vec2<f32>(x, x * 1.37 + 0.5));
}

/// Numéro de la double croche en cours (repart de 0 tous les 997, pour garder la précision).
fn tick(per_beat: f32) -> f32 {
    let t = floor(params.beat * per_beat);
    return t - 997.0 * floor(t / 997.0);
}

/// Éclats : l'image part en morceaux, surtout vers la droite ; (point lu, 1 si le morceau est là).
fn shatter(n: vec2<f32>, amount: f32) -> vec3<f32> {
    let cells = floor(mix(10.0, 28.0, amount));
    let grid = vec2<f32>(cells, max(1.0, cells * params.tex_h / max(params.tex_w, 1.0)));
    let cell = floor(n * grid);
    let h = hash2(cell + 0.37);
    let h2 = hash2(cell + 17.3);
    let side = smoothstep(0.25, 1.0, n.x);
    let d = vec2<f32>(h2 - 0.25, h - 0.5) * 0.18 * amount * side;
    let keep = select(1.0, 0.0, h > 1.0 - amount * side * 0.6);
    return vec3<f32>(n - d, keep);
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
    } else if (kind == 15) {
        // tranches : bandes horizontales décalées au hasard
        let t = tick(4.0);
        let bands = floor(mix(10.0, 40.0, hash1(t * 0.37)));
        let band = floor(n.y * bands);
        if (hash2(vec2<f32>(band, t)) < amount * 0.7) {
            n.x += (hash2(vec2<f32>(band, t + 0.5)) - 0.5) * 0.5 * amount;
        }
    } else if (kind == 16) {
        // étirement : au-delà d'une limite (par groupe de lignes), la dernière colonne est étirée
        let beat = tick(1.0);
        var edge = 1.0 - amount * (0.2 + 0.6 * hash2(vec2<f32>(floor(n.y * 8.0), beat)));
        edge += (hash2(vec2<f32>(floor(n.y * 70.0), beat)) - 0.5) * 0.03;
        if (n.x > edge) { n.x = edge; }
    } else if (kind == 17) {
        // coulure : certaines colonnes s'arrêtent et coulent vers le bas
        let col = floor(n.x * 90.0);
        let start = mix(0.95, 0.2, amount) + hash2(vec2<f32>(col, tick(1.0))) * 0.35;
        if (hash2(vec2<f32>(col, 7.0)) < 0.3 + amount * 0.6 && n.y > start) { n.y = start; }
    } else if (kind == 18) {
        // blocs : cases déplacées (les couleurs sont permutées plus bas)
        let t = tick(4.0);
        let cells = floor(mix(5.0, 16.0, hash1(t * 0.71)));
        let cell = floor(n * vec2<f32>(cells, cells * 0.6));
        if (hash2(cell + t) < amount * 0.5) {
            n += (vec2<f32>(hash2(cell + t + 3.1), hash2(cell + t + 5.7)) - 0.5) * 0.25 * amount;
        }
    } else if (kind == 20) {
        // VHS : petite ondulation et bande qui saute en défilant
        n.x += sin(n.y * 90.0 + params.beat * 9.0) * 0.002 * amount;
        let roll = fract(params.beat * 0.25);
        if (abs(n.y - roll) < 0.04 * amount + 0.005) { n.x += 0.06 * amount * (hash1(tick(4.0)) - 0.3); }
    } else if (kind == 21) {
        // onde liquide : ondulation horizontale, plus forte sur certaines bandes
        let w = step(1.0 - amount * 0.8, hash2(vec2<f32>(floor(n.y * 12.0), tick(1.0))));
        n.x += sin(n.y * mix(15.0, 60.0, amount) + params.beat * 3.14159) * 0.06 * amount * (0.3 + 0.7 * w);
    } else if (kind == 26) {
        // saccade : l'image saute, et roule parfois d'une demi-hauteur
        let t = tick(4.0);
        if (hash1(t * 1.3) < amount * 0.8) { n += (vec2<f32>(hash1(t + 2.0), hash1(t + 4.0)) - 0.5) * 0.12 * amount; }
        if (hash1(t + 9.0) < amount * 0.25) { n.y = fract(n.y + 0.5 * hash1(t + 11.0)); }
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
    } else if (kind == 18) {
        // blocs : canaux permutés ou négatif dans quelques cases
        let h = hash2(floor(n * vec2<f32>(9.0, 6.0)) + tick(4.0) * 1.7);
        if (h < amount * 0.25) { c = c.gbr; } else if (h < amount * 0.4) { c = vec3<f32>(1.0) - c; }
    } else if (kind == 20) {
        // VHS : lignes de balayage et grain
        let line = 0.5 + 0.5 * sin(n.y * 480.0 * 3.14159);
        c = c * (1.0 - 0.25 * amount * line);
        c += (hash2(n * 500.0 + tick(16.0)) - 0.5) * 0.15 * amount;
    } else if (kind == 23) {
        // neige numérique : grain, trous noirs et quelques blocs de couleur
        let t = tick(8.0);
        let g = hash2(floor(n * vec2<f32>(320.0, 200.0)) + t);
        c = mix(c, vec3<f32>(g), amount * 0.45);
        let h = hash2(floor(n * vec2<f32>(12.0, 30.0)) + t);
        if (h < amount * 0.12) { c = vec3<f32>(0.0); } else if (h < amount * 0.16) { c = vec3<f32>(g, 1.0 - g, 1.0); }
    } else if (kind == 24) {
        // couleurs cassées : peu de teintes, décalées à chaque temps
        let levels = floor(mix(8.0, 2.0, amount));
        c = floor(c * levels + 0.5) / levels;
        let shift = vec3<f32>(0.0, 0.33, 0.66) + hash1(tick(1.0));
        c = mix(c, fract(c * 2.0 + shift), amount * 0.8);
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
    var chroma = 0.0;
    var ghost = 0.0;
    var streak = 0.0;
    for (var i = 0; i < 4; i++) {
        let e = effect(i);
        let kind = i32(e.x + 0.5);
        n = warp(n, kind, e.y);
        if (kind == 13) { rgb_shift = e.y; }
        if (kind == 8) { blur = e.y; }
        if (kind == 19) { chroma = e.y; }
        if (kind == 25) { ghost = e.y; }
        if (kind == 27) { streak = e.y; }
        if (kind == 22) {
            let s = shatter(n, e.y);
            n = s.xy;
            alpha_gain *= s.z;
        }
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
    if (chroma > 0.0) {
        // aberration : rouge et bleu écartés depuis le centre, coups plus forts au hasard
        let dir = n - vec2<f32>(0.5);
        let k = chroma * 0.06 * (1.0 + 2.0 * step(0.7, hash1(tick(4.0))));
        c = vec4<f32>(sample_clip(n + dir * k).r, c.g, sample_clip(n - dir * k).b, c.a);
    }
    if (ghost > 0.0) {
        // écho : double image rouge d'un côté, cyan de l'autre
        let t = tick(4.0);
        let o = vec2<f32>(0.03 + 0.03 * hash1(t), 0.01 * (hash1(t + 1.0) - 0.5)) * ghost * 2.0;
        let a = sample_clip(n + o);
        let b = sample_clip(n - o);
        let mixed = c.rgb * (1.0 - 0.35 * ghost) + vec3<f32>(a.r, 0.0, 0.0) * ghost * 0.7 + vec3<f32>(0.0, b.g, b.b) * ghost * 0.7;
        c = vec4<f32>(clamp(mixed, vec3<f32>(0.0), vec3<f32>(1.0)), c.a);
    }
    if (streak > 0.0) {
        // traînées : le plus clair des points à gauche, sur une longueur tirée par ligne
        let len = hash2(vec2<f32>(floor(n.y * 220.0), tick(2.0))) * streak * 0.25;
        var m = c;
        for (var k = 1; k <= 6; k++) {
            let f = f32(k) / 6.0;
            m = max(m, sample_clip(n - vec2<f32>(len * f, 0.0)) * (1.0 - f * 0.75));
        }
        c = mix(c, m, clamp(streak * 1.5, 0.0, 1.0));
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
