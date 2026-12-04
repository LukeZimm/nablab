// Thick anti-aliased (via MSAA) line segments, expanded to screen-space quads in the vertex shader.
// One instance per segment; 6 vertices per instance. Positions are in world (math) coordinates and mapped to box
// space with a per-view affine transform, so changing the axis ranges never requires re-uploading geometry.

struct Uniforms {
    view_proj: mat4x4<f32>,
    // world → box: b = w * scale + offset
    scale: vec4<f32>,
    offset: vec4<f32>,
    viewport_px: vec2<f32>,
    _pad: vec2<f32>,
};

@group(0) @binding(0) var<uniform> u: Uniforms;

struct Instance {
    @location(0) a: vec3<f32>,
    @location(1) b: vec3<f32>,
    @location(2) color: vec4<f32>,
    @location(3) width_px: f32,
};

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, inst: Instance) -> VOut {
    // (t along segment, side)
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
    );
    let c = corners[vi];
    let pa = inst.a * u.scale.xyz + u.offset.xyz;
    let pb = inst.b * u.scale.xyz + u.offset.xyz;
    let ca = u.view_proj * vec4<f32>(pa, 1.0);
    let cb = u.view_proj * vec4<f32>(pb, 1.0);
    let half_vp = u.viewport_px * 0.5;
    let sa = ca.xy / ca.w * half_vp;
    let sb = cb.xy / cb.w * half_vp;
    var dir = sb - sa;
    if (length(dir) < 1e-5) {
        dir = vec2<f32>(1.0, 0.0);
    }
    dir = normalize(dir);
    let n = vec2<f32>(-dir.y, dir.x);
    let clip = mix(ca, cb, c.x);
    // Half-width sideways, plus a half-width square cap so polylines join without gaps.
    let off_px = (n * c.y + dir * (c.x * 2.0 - 1.0)) * (inst.width_px * 0.5);
    var out: VOut;
    out.pos = vec4<f32>(clip.xy + off_px / half_vp * clip.w, clip.z, clip.w);
    out.color = vec4<f32>(inst.color.rgb * inst.color.a, inst.color.a);
    return out;
}

@fragment
fn fs_main(v: VOut) -> @location(0) vec4<f32> {
    return v.color;
}
