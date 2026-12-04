// Surfaces (D-34): flat, slightly translucent fill in the expression's colour; optional lit shading.
// Fragments outside the box are discarded, which clips surfaces exactly at the box faces (IN-6).

struct View {
    view_proj: mat4x4<f32>,
    box_scale: vec4<f32>,
    light: vec4<f32>,
    viewport_px: vec2<f32>,
    _pad: vec2<f32>,
};

struct Object {
    scale: vec4<f32>,
    offset: vec4<f32>,
    fill: vec4<f32>,
    line: vec4<f32>,
    params: vec4<f32>,
};

@group(0) @binding(0) var<uniform> view: View;
@group(1) @binding(0) var<uniform> obj: Object;

struct VIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
};

struct VOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) box_pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
};

@vertex
fn vs_main(v: VIn) -> VOut {
    let b = v.pos * obj.scale.xyz + obj.offset.xyz;
    var out: VOut;
    let clip = view.view_proj * vec4<f32>(b, 1.0);
    out.pos = vec4<f32>(clip.xy, clip.z - obj.params.z * clip.w, clip.w);
    out.box_pos = b;
    // Normals transform with the inverse of the (diagonal) scale.
    out.normal = v.normal / obj.scale.xyz;
    return out;
}

@fragment
fn fs_main(v: VOut) -> @location(0) vec4<f32> {
    if (obj.params.x > 0.5 && any(abs(v.box_pos) > view.box_scale.xyz * 1.0001)) {
        discard;
    }
    var rgb = obj.fill.rgb;
    if (obj.params.y > 0.5) {
        let len = length(v.normal);
        var shade = 1.0;
        if (len > 0.0) {
            let n = v.normal / len;
            // Two-sided headlight-style lighting.
            shade = 0.45 + 0.55 * abs(dot(n, view.light.xyz));
        }
        rgb = rgb * shade;
    }
    let a = obj.fill.a;
    return vec4<f32>(rgb * a, a);
}
