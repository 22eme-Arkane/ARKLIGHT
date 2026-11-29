// Réduction du canvas pour la lumière (pixel mapping, palette) : chaque point de l'image réduite
// est la moyenne de 8 × 8 échantillons de sa zone du canvas.

@group(0) @binding(0) var canvas: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> VsOut {
    // un triangle qui couvre toute l'image
    var p = array<vec2<f32>, 3>(vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0));
    var out: VsOut;
    out.pos = vec4<f32>(p[i], 0.0, 1.0);
    out.uv = vec2<f32>((p[i].x + 1.0) * 0.5, (1.0 - p[i].y) * 0.5);
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let cell = vec2<f32>(1.0) / vec2<f32>(textureDimensions(canvas)) * (vec2<f32>(textureDimensions(canvas)) / vec2<f32>(128.0, 72.0));
    let origin = in.uv - cell * 0.5;
    var sum = vec3<f32>(0.0);
    for (var y = 0; y < 8; y++) {
        for (var x = 0; x < 8; x++) {
            let uv = origin + cell * (vec2<f32>(f32(x), f32(y)) + 0.5) / 8.0;
            sum += textureSampleLevel(canvas, samp, uv, 0.0).rgb;
        }
    }
    return vec4<f32>(sum / 64.0, 1.0);
}
