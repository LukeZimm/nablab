// Copies a view's resolved offscreen image into egui's render pass (premultiplied alpha, gamma-space colours).

@group(0) @binding(0) var img: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;
// The part of the image in use (D-101): its size over the texture's, in x and y.
@group(0) @binding(2) var<uniform> scale: vec4<f32>;

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VOut {
    // Full-screen triangle covering the viewport egui set for this callback.
    let x = f32((vi << 1u) & 2u);
    let y = f32(vi & 2u);
    var out: VOut;
    out.pos = vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
    out.uv = vec2<f32>(x, y) * scale.xy;
    return out;
}

@fragment
fn fs_gamma(v: VOut) -> @location(0) vec4<f32> {
    return textureSample(img, samp, v.uv);
}

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    let lo = c / 12.92;
    let hi = pow((c + 0.055) / 1.055, vec3<f32>(2.4));
    return select(hi, lo, c <= vec3<f32>(0.04045));
}

// For sRGB framebuffers (egui does the same conversion in this case).
@fragment
fn fs_linear(v: VOut) -> @location(0) vec4<f32> {
    let c = textureSample(img, samp, v.uv);
    if (c.a <= 0.0) {
        return vec4<f32>(0.0);
    }
    return vec4<f32>(to_linear(c.rgb / c.a) * c.a, c.a);
}
