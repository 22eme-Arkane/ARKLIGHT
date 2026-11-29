// Réduction du canvas pour les moniteurs de l'interface : chaque point est la moyenne de 4 × 4
// échantillons de sa zone du canvas (pas de scintillement des détails fins).

@group(0) @binding(0) var canvas: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> VsOut {
    var p = array<vec2<f32>, 3>(vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0));
    var out: VsOut;
    out.pos = vec4<f32>(p[i], 0.0, 1.0);
    out.uv = vec2<f32>((p[i].x + 1.0) * 0.5, (1.0 - p[i].y) * 0.5);
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    // taille d'un point de l'image réduite, en coordonnées du canvas (512 points de large)
    let size = vec2<f32>(textureDimensions(canvas));
    let cell = vec2<f32>(1.0 / 512.0, size.x / size.y / 512.0);
    let origin = in.uv - cell * 0.5;
    var sum = vec3<f32>(0.0);
    for (var y = 0; y < 4; y++) {
        for (var x = 0; x < 4; x++) {
            let uv = origin + cell * (vec2<f32>(f32(x), f32(y)) + 0.5) / 4.0;
            sum += textureSampleLevel(canvas, samp, uv, 0.0).rgb;
        }
    }
    return vec4<f32>(sum / 16.0, 1.0);
}
