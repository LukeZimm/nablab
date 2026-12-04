// Thick anti-aliased (via MSAA) line segments, expanded to screen-space quads in the vertex shader.
// One instance per segment; 6 vertices per instance. Positions are in the object's frame and mapped to box space
// by the object's affine transform (identity for the box/grid/axes decorations).

struct View {
    view_proj: mat4x4<f32>,
    // xyz: half-extents of the box (for clipping); w: pixels per point
    box_scale: vec4<f32>,
    // xyz: light direction in box space
    light: vec4<f32>,
    viewport_px: vec2<f32>,
    _pad: vec2<f32>,
};

struct Object {
    scale: vec4<f32>,
    offset: vec4<f32>,
    fill: vec4<f32>,
    line: vec4<f32>,
    // x: clip to box (0/1), y: lit (0/1), z: depth bias towards the camera (NDC units)
    params: vec4<f32>,
};

@group(0) @binding(0) var<uniform> view: View;
@group(1) @binding(0) var<uniform> obj: Object;

struct Instance {
    @location(0) a: vec3<f32>,
    @location(1) b: vec3<f32>,
    @location(2) color: vec4<f32>,
    // Width in points; negative: a round dot of that diameter (points are zero-length segments).
    @location(3) width_pt: f32,
};

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) color: vec4<f32>,
    @location(1) box_pos: vec3<f32>,
    // Position across the quad in [-1, 1]², and whether to cut it to a disc (1) or not (0).
    @location(2) local: vec2<f32>,
    @location(3) round: f32,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, inst: Instance) -> VOut {
    // (t along segment, side)
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(0.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
    );
    let c = corners[vi];
    let pa = inst.a * obj.scale.xyz + obj.offset.xyz;
    let pb = inst.b * obj.scale.xyz + obj.offset.xyz;
    let ca = view.view_proj * vec4<f32>(pa, 1.0);
    let cb = view.view_proj * vec4<f32>(pb, 1.0);
    let half_vp = view.viewport_px * 0.5;
    let sa = ca.xy / ca.w * half_vp;
    let sb = cb.xy / cb.w * half_vp;
    var dir = sb - sa;
    if (length(dir) < 1e-5) {
        dir = vec2<f32>(1.0, 0.0);
    }
    dir = normalize(dir);
    let n = vec2<f32>(-dir.y, dir.x);
    let clip = mix(ca, cb, c.x);
    let width_px = abs(inst.width_pt) * view.box_scale.w;
    // Half-width sideways, plus a half-width square cap so polylines join without gaps.
    let off_px = (n * c.y + dir * (c.x * 2.0 - 1.0)) * (width_px * 0.5);
    var out: VOut;
    out.pos = vec4<f32>(clip.xy + off_px / half_vp * clip.w, clip.z - obj.params.z * clip.w, clip.w);
    let col = inst.color * obj.line;
    out.color = vec4<f32>(col.rgb * col.a, col.a);
    out.box_pos = mix(pa, pb, c.x);
    out.local = vec2<f32>(c.x * 2.0 - 1.0, c.y);
    out.round = select(0.0, 1.0, inst.width_pt < 0.0);
    return out;
}

@fragment
fn fs_main(v: VOut) -> @location(0) vec4<f32> {
    if (obj.params.x > 0.5 && any(abs(v.box_pos) > view.box_scale.xyz * 1.0001)) {
        discard;
    }
    if (v.round > 0.5 && dot(v.local, v.local) > 1.0) {
        discard;
    }
    return v.color;
}
