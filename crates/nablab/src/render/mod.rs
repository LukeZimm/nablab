//! GPU rendering of 3D views (D-02, wgpu).
//!
//! Each view renders into its own offscreen colour + depth target with 4× MSAA, which is resolved and then copied
//! into egui's render pass by a paint callback. Offscreen targets give each view an independent size and sample
//! count and make PNG export (M9) a matter of reading the texture back.
//!
//! Draw order per view: surfaces (depth-writing, translucent; all back faces, then all front faces), then decoration lines (box/grid/axes) and mesh
//! lines, both depth-tested but not depth-writing: lines are hidden behind surfaces, never punch holes in them,
//! and coincident lines (grid and axes) can't z-fight. Lines are nudged towards the camera so mesh lines sit on
//! their surface and the grid stays visible on a surface lying in its plane.
//!
//! Meshes are uploaded once per mesh generation and shared by all views; each object has a uniform holding the
//! affine map from its mesh frame to the current box, its colours and flags.

use std::collections::HashMap;
use std::sync::Arc;

use eframe::egui_wgpu::{self, wgpu};
use nablab_mesh::SurfaceMesh;
use wgpu::util::DeviceExt as _;

/// Colour format of the offscreen targets. Colours are gamma-space and premultiplied, like egui's.
pub const OFFSCREEN_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// Preferred MSAA sample count (falls back to 1 where unsupported).
pub const MSAA: u32 = 4;
/// View id of the offscreen export render (PNG at a chosen size, D-48).
pub const EXPORT_VIEW_ID: u64 = u64::MAX;
/// Depth nudge (NDC units) so mesh lines win against the surface they lie on.
pub const MESH_LINE_BIAS: f32 = 6e-4;
/// Smaller nudge for decorations so the grid stays visible on a surface lying in the grid plane.
pub const DECORATION_BIAS: f32 = 2e-4;

pub const LINES_WGSL: &str = include_str!("lines.wgsl");
pub const SURFACE_WGSL: &str = include_str!("surface.wgsl");
pub const BLIT_WGSL: &str = include_str!("blit.wgsl");

/// One thick line segment.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LineInstance {
    pub a: [f32; 3],
    pub b: [f32; 3],
    /// Straight (non-premultiplied) gamma-space RGBA in 0..1, multiplied by the object's line colour.
    pub color: [f32; 4],
    /// Width in points.
    pub width_pt: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct SurfaceVertex {
    pos: [f32; 3],
    normal: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct ViewUniforms {
    view_proj: [[f32; 4]; 4],
    box_scale: [f32; 4],
    light: [f32; 4],
    viewport_px: [f32; 2],
    _pad: [f32; 2],
}

/// Per-object uniforms: mesh frame → box transform, colours, flags.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ObjectUniforms {
    pub scale: [f32; 4],
    pub offset: [f32; 4],
    pub fill: [f32; 4],
    pub line: [f32; 4],
    /// x: clip to box, y: lit, z: depth bias.
    pub params: [f32; 4],
}

impl ObjectUniforms {
    /// Identity transform, white lines, no clipping: used for the decorations.
    pub fn decorations() -> Self {
        Self {
            scale: [1.0, 1.0, 1.0, 0.0],
            offset: [0.0; 4],
            fill: [1.0; 4],
            line: [1.0; 4],
            params: [0.0, 0.0, DECORATION_BIAS, 0.0],
        }
    }
}

/// A surface to draw this frame.
#[derive(Clone, Debug)]
pub struct SceneObject {
    /// Stable id (the expression row).
    pub id: u64,
    /// Changes whenever the mesh changes (uploads happen only then).
    pub generation: u64,
    pub mesh: Arc<SurfaceMesh>,
    /// Mesh frame → box transform.
    pub scale: [f32; 3],
    pub offset: [f32; 3],
    /// Straight-alpha fill and mesh-line colours.
    pub fill: [f32; 4],
    pub line: [f32; 4],
    /// Width of the object's lines in points: 1 for mesh lines, thicker for curves; negative = round dots of
    /// that diameter (points).
    pub line_width: f32,
    pub lit: bool,
    pub show_lines: bool,
    /// Lines hidden behind surfaces are drawn faded instead of not at all (D-65: the learning tools' arrows).
    pub x_ray: bool,
}

/// Opacity of the hidden parts of an x-ray object's lines (D-65).
pub const X_RAY_ALPHA: f32 = 0.35;

impl SceneObject {
    fn uniforms(&self, bias: f32) -> ObjectUniforms {
        ObjectUniforms {
            scale: [self.scale[0], self.scale[1], self.scale[2], 0.0],
            offset: [self.offset[0], self.offset[1], self.offset[2], 0.0],
            fill: self.fill,
            line: self.line,
            params: [1.0, if self.lit { 1.0 } else { 0.0 }, bias, 0.0],
        }
    }

    /// Uniforms for the hidden parts of the lines (D-65).
    fn hidden_uniforms(&self) -> ObjectUniforms {
        let mut u = self.uniforms(MESH_LINE_BIAS);
        u.line[3] *= X_RAY_ALPHA;
        u
    }
}

/// Everything needed to draw one view for one frame. Built on the UI thread, consumed by the paint callback.
#[derive(Clone, Debug)]
pub struct SceneFrame {
    /// Stable id of the view (one offscreen target per view).
    pub view_id: u64,
    pub size_px: [u32; 2],
    pub pixels_per_point: f32,
    /// Box space → clip space.
    pub view_proj: [[f32; 4]; 4],
    /// Half-extents of the box (for clipping).
    pub box_scale: [f32; 3],
    /// Light direction in box space (unit).
    pub light: [f32; 3],
    /// Box/grid/axes/ticks, in box space.
    pub decorations: Vec<LineInstance>,
    pub objects: Vec<SceneObject>,
}

impl SceneFrame {
    fn uniforms(&self) -> ViewUniforms {
        let b = self.box_scale;
        let l = self.light;
        ViewUniforms {
            view_proj: self.view_proj,
            box_scale: [b[0], b[1], b[2], self.pixels_per_point],
            light: [l[0], l[1], l[2], 0.0],
            viewport_px: [self.size_px[0] as f32, self.size_px[1] as f32],
            _pad: [0.0; 2],
        }
    }
}

/// Paint callback handed to egui for a view.
pub struct ViewCallback(pub SceneFrame);

impl egui_wgpu::CallbackTrait for ViewCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen: &egui_wgpu::ScreenDescriptor,
        encoder: &mut wgpu::CommandEncoder,
        resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(r) = resources.get_mut::<SceneRenderer>() {
            r.render(device, queue, encoder, &self.0);
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: eframe::egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &egui_wgpu::CallbackResources,
    ) {
        if let Some(r) = resources.get::<SceneRenderer>() {
            r.blit(self.0.view_id, pass);
        }
    }
}

/// A growable GPU buffer.
struct DynBuffer {
    buf: wgpu::Buffer,
    cap: u64,
    usage: wgpu::BufferUsages,
    label: &'static str,
}

impl DynBuffer {
    fn new(
        device: &wgpu::Device,
        label: &'static str,
        usage: wgpu::BufferUsages,
        cap: u64,
    ) -> Self {
        let cap = cap.max(256);
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: cap,
            usage: usage | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            buf,
            cap,
            usage,
            label,
        }
    }

    fn write(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, data: &[u8]) {
        if data.len() as u64 > self.cap {
            *self = Self::new(
                device,
                self.label,
                self.usage,
                (data.len() as u64).next_power_of_two(),
            );
        }
        if !data.is_empty() {
            queue.write_buffer(&self.buf, 0, data);
        }
    }
}

struct ViewTarget {
    /// The textures' size: at least `used`, so a view that changes size every frame (dragging a phone's divider)
    /// doesn't make new textures every frame (D-101).
    size: [u32; 2],
    /// The part of the textures this frame draws into (top-left) and shows.
    used: [u32; 2],
    blit_buf: wgpu::Buffer,
    msaa_view: Option<wgpu::TextureView>,
    resolve_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
    view_buf: wgpu::Buffer,
    view_bg: wgpu::BindGroup,
    deco_obj_buf: wgpu::Buffer,
    deco_obj_bg: wgpu::BindGroup,
    deco_lines: DynBuffer,
    blit_bg: wgpu::BindGroup,
}

struct GpuObject {
    generation: u64,
    vertices: Option<wgpu::Buffer>,
    indices: Option<wgpu::Buffer>,
    index_count: u32,
    lines: Option<wgpu::Buffer>,
    line_count: u32,
    fill_buf: wgpu::Buffer,
    fill_bg: wgpu::BindGroup,
    line_buf: wgpu::Buffer,
    line_bg: wgpu::BindGroup,
    hidden_buf: wgpu::Buffer,
    hidden_bg: wgpu::BindGroup,
}

/// GPU pipelines plus per-view targets and per-object buffers. Lives in egui's callback resources.
pub struct SceneRenderer {
    msaa: u32,
    line_pipeline: wgpu::RenderPipeline,
    /// Lines where they are behind a surface (x-ray objects, D-65).
    hidden_line_pipeline: wgpu::RenderPipeline,
    /// Surfaces: back faces (first), front faces (second).
    surface_back: wgpu::RenderPipeline,
    surface_front: wgpu::RenderPipeline,
    blit_pipeline: wgpu::RenderPipeline,
    uniform_layout: wgpu::BindGroupLayout,
    blit_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    targets: HashMap<u64, ViewTarget>,
    objects: HashMap<u64, GpuObject>,
}

/// Creates the renderer and registers it with eframe's wgpu painter. Call once at startup.
pub fn install(rs: &egui_wgpu::RenderState) {
    let flags = rs
        .adapter
        .get_texture_format_features(OFFSCREEN_FORMAT)
        .flags;
    let depth_flags = rs.adapter.get_texture_format_features(DEPTH_FORMAT).flags;
    let msaa = if flags.sample_count_supported(MSAA) && depth_flags.sample_count_supported(MSAA) {
        MSAA
    } else {
        1
    };
    let renderer = SceneRenderer::new(&rs.device, rs.target_format, msaa);
    rs.renderer.write().callback_resources.insert(renderer);
}

fn premultiplied_blend() -> wgpu::BlendState {
    let c = wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    };
    wgpu::BlendState { color: c, alpha: c }
}

fn uniform_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    label: &str,
    size: u64,
) -> (wgpu::Buffer, wgpu::BindGroup) {
    let buf = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size,
        usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some(label),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: buf.as_entire_binding(),
        }],
    });
    (buf, bg)
}

impl SceneRenderer {
    fn new(device: &wgpu::Device, target_format: wgpu::TextureFormat, msaa: u32) -> Self {
        let module = |label, src: &'static str| {
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(src.into()),
            })
        };
        let lines_mod = module("nablab_lines", LINES_WGSL);
        let surface_mod = module("nablab_surface", SURFACE_WGSL);
        let blit_mod = module("nablab_blit", BLIT_WGSL);

        // One layout serves both the view uniforms (group 0) and the object uniforms (group 1).
        let uniform_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("nablab_uniforms"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let blit_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("nablab_blit"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });

        let scene_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("nablab_scene"),
            bind_group_layouts: &[Some(&uniform_layout), Some(&uniform_layout)],
            immediate_size: 0,
        });
        let multisample = wgpu::MultisampleState {
            count: msaa,
            mask: !0,
            alpha_to_coverage_enabled: false,
        };
        let color_target = [Some(wgpu::ColorTargetState {
            format: OFFSCREEN_FORMAT,
            blend: Some(premultiplied_blend()),
            write_mask: wgpu::ColorWrites::ALL,
        })];
        let depth_with = |write: bool, compare: wgpu::CompareFunction| {
            Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: Some(write),
                depth_compare: Some(compare),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            })
        };
        let depth = |write: bool| depth_with(write, wgpu::CompareFunction::LessEqual);
        let line_buffers = [Some(wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<LineInstance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![
                0 => Float32x3, 1 => Float32x3, 2 => Float32x4, 3 => Float32
            ],
        })];
        let line_pipeline = |label, depth_stencil: Option<wgpu::DepthStencilState>| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&scene_layout),
                vertex: wgpu::VertexState {
                    module: &lines_mod,
                    entry_point: Some("vs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &line_buffers,
                },
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil,
                multisample,
                fragment: Some(wgpu::FragmentState {
                    module: &lines_mod,
                    entry_point: Some("fs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &color_target,
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let hidden_line_pipeline = line_pipeline(
            "nablab_hidden_lines",
            depth_with(false, wgpu::CompareFunction::Greater),
        );
        let line_pipeline = line_pipeline("nablab_lines", depth(false));

        // Two passes per frame — back faces, then front faces — so a closed translucent surface looks the same
        // whatever order its triangles come in (its far side is always blended first).
        let surface_pipeline = |label, cull: wgpu::Face| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&scene_layout),
                vertex: wgpu::VertexState {
                    module: &surface_mod,
                    entry_point: Some("vs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<SurfaceVertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3],
                    })],
                },
                primitive: wgpu::PrimitiveState {
                    cull_mode: Some(cull),
                    ..wgpu::PrimitiveState::default()
                },
                depth_stencil: depth(true),
                multisample,
                fragment: Some(wgpu::FragmentState {
                    module: &surface_mod,
                    entry_point: Some("fs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &color_target,
                }),
                multiview_mask: None,
                cache: None,
            })
        };
        let surface_back = surface_pipeline("nablab_surface_back", wgpu::Face::Front);
        let surface_front = surface_pipeline("nablab_surface_front", wgpu::Face::Back);

        let blit_pl_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("nablab_blit"),
            bind_group_layouts: &[Some(&blit_layout)],
            immediate_size: 0,
        });
        let blit_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("nablab_blit"),
            layout: Some(&blit_pl_layout),
            vertex: wgpu::VertexState {
                module: &blit_mod,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            // egui's own pass: no depth buffer, single sample (eframe defaults, see main.rs).
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &blit_mod,
                entry_point: Some(if target_format.is_srgb() {
                    "fs_linear"
                } else {
                    "fs_gamma"
                }),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(premultiplied_blend()),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("nablab_blit"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        Self {
            msaa,
            line_pipeline,
            hidden_line_pipeline,
            surface_back,
            surface_front,
            blit_pipeline,
            uniform_layout,
            blit_layout,
            sampler,
            targets: HashMap::new(),
            objects: HashMap::new(),
        }
    }

    /// Frees a view's offscreen target (the export's, once it is drawn).
    pub fn drop_target(&mut self, id: u64) {
        self.targets.remove(&id);
    }

    /// Makes sure the view has a target that fits `size` (D-101): one made for this size, or a bigger one already
    /// there. Growing, it gets room to spare (rounded up to [`TARGET_STEP`] pixels); it's made again smaller once
    /// `size` covers under a quarter of it.
    fn ensure_target(&mut self, device: &wgpu::Device, id: u64, size: [u32; 2], max: u32) {
        let alloc = match self.targets.get(&id) {
            None => Some(size),
            Some(t) => target_size(t.size, size, max),
        };
        if let Some(alloc) = alloc {
            let t = self.create_target(device, alloc);
            self.targets.insert(id, t);
        }
        if let Some(t) = self.targets.get_mut(&id) {
            t.used = size;
        }
    }

    fn create_target(&self, device: &wgpu::Device, size: [u32; 2]) -> ViewTarget {
        let blit_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("nablab_blit_scale"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let extent = wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        };
        let tex = |label, format, samples, usage| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: extent,
                    mip_level_count: 1,
                    sample_count: samples,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        };
        let resolve_view = tex(
            "nablab_view_color",
            OFFSCREEN_FORMAT,
            1,
            wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
        );
        let msaa_view = (self.msaa > 1).then(|| {
            tex(
                "nablab_view_msaa",
                OFFSCREEN_FORMAT,
                self.msaa,
                wgpu::TextureUsages::RENDER_ATTACHMENT,
            )
        });
        let depth_view = tex(
            "nablab_view_depth",
            DEPTH_FORMAT,
            self.msaa,
            wgpu::TextureUsages::RENDER_ATTACHMENT,
        );
        let (view_buf, view_bg) = uniform_bind_group(
            device,
            &self.uniform_layout,
            "nablab_view_uniforms",
            std::mem::size_of::<ViewUniforms>() as u64,
        );
        let (deco_obj_buf, deco_obj_bg) = uniform_bind_group(
            device,
            &self.uniform_layout,
            "nablab_decoration_object",
            std::mem::size_of::<ObjectUniforms>() as u64,
        );
        let blit_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("nablab_blit"),
            layout: &self.blit_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&resolve_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: blit_buf.as_entire_binding(),
                },
            ],
        });
        ViewTarget {
            size,
            used: size,
            blit_buf,
            msaa_view,
            resolve_view,
            depth_view,
            view_buf,
            view_bg,
            deco_obj_buf,
            deco_obj_bg,
            deco_lines: DynBuffer::new(
                device,
                "nablab_decorations",
                wgpu::BufferUsages::VERTEX,
                256 * std::mem::size_of::<LineInstance>() as u64,
            ),
            blit_bg,
        }
    }

    /// Uploads a mesh (or reuses the upload if the generation is unchanged) and writes its uniforms.
    fn ensure_object(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, o: &SceneObject) {
        let stale = self
            .objects
            .get(&o.id)
            .is_none_or(|g| g.generation != o.generation);
        if stale {
            let m = &o.mesh;
            let verts: Vec<SurfaceVertex> = m
                .positions
                .iter()
                .zip(&m.normals)
                .map(|(p, n)| SurfaceVertex {
                    pos: *p,
                    normal: *n,
                })
                .collect();
            let lines: Vec<LineInstance> = m
                .lines
                .iter()
                .map(|[a, b]| LineInstance {
                    a: *a,
                    b: *b,
                    color: [1.0; 4],
                    width_pt: o.line_width,
                })
                .collect();
            let init = |label, contents: &[u8], usage| {
                (!contents.is_empty()).then(|| {
                    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some(label),
                        contents,
                        usage,
                    })
                })
            };
            let size = std::mem::size_of::<ObjectUniforms>() as u64;
            let (fill_buf, fill_bg) =
                uniform_bind_group(device, &self.uniform_layout, "nablab_object_fill", size);
            let (line_buf, line_bg) =
                uniform_bind_group(device, &self.uniform_layout, "nablab_object_lines", size);
            let (hidden_buf, hidden_bg) =
                uniform_bind_group(device, &self.uniform_layout, "nablab_object_hidden", size);
            self.objects.insert(
                o.id,
                GpuObject {
                    generation: o.generation,
                    vertices: init(
                        "nablab_surface_vertices",
                        bytemuck::cast_slice(&verts),
                        wgpu::BufferUsages::VERTEX,
                    ),
                    indices: init(
                        "nablab_surface_indices",
                        bytemuck::cast_slice(&m.indices),
                        wgpu::BufferUsages::INDEX,
                    ),
                    index_count: m.indices.len() as u32,
                    lines: init(
                        "nablab_mesh_lines",
                        bytemuck::cast_slice(&lines),
                        wgpu::BufferUsages::VERTEX,
                    ),
                    line_count: lines.len() as u32,
                    fill_buf,
                    fill_bg,
                    line_buf,
                    line_bg,
                    hidden_buf,
                    hidden_bg,
                },
            );
        }
        if let Some(g) = self.objects.get(&o.id) {
            queue.write_buffer(&g.fill_buf, 0, bytemuck::bytes_of(&o.uniforms(0.0)));
            queue.write_buffer(
                &g.line_buf,
                0,
                bytemuck::bytes_of(&o.uniforms(MESH_LINE_BIAS)),
            );
            if o.x_ray {
                queue.write_buffer(&g.hidden_buf, 0, bytemuck::bytes_of(&o.hidden_uniforms()));
            }
        }
    }

    fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        frame: &SceneFrame,
    ) {
        if frame.size_px[0] == 0 || frame.size_px[1] == 0 {
            return;
        }
        // Objects: upload new meshes, drop ones no longer shown.
        for o in &frame.objects {
            self.ensure_object(device, queue, o);
        }
        // (An export draws one view: it must not drop what other views show.)
        if frame.view_id != EXPORT_VIEW_ID {
            self.objects
                .retain(|id, _| frame.objects.iter().any(|o| o.id == *id));
        }

        let max = device.limits().max_texture_dimension_2d;
        let size = [frame.size_px[0].min(max), frame.size_px[1].min(max)];
        self.ensure_target(device, frame.view_id, size, max);
        let Some(t) = self.targets.get_mut(&frame.view_id) else {
            return;
        };
        // The blit shows the used part of the textures.
        let scale = [
            t.used[0] as f32 / t.size[0].max(1) as f32,
            t.used[1] as f32 / t.size[1].max(1) as f32,
            0.0,
            0.0,
        ];
        queue.write_buffer(&t.blit_buf, 0, bytemuck::cast_slice(&scale));
        queue.write_buffer(&t.view_buf, 0, bytemuck::bytes_of(&frame.uniforms()));
        queue.write_buffer(
            &t.deco_obj_buf,
            0,
            bytemuck::bytes_of(&ObjectUniforms::decorations()),
        );
        t.deco_lines
            .write(device, queue, bytemuck::cast_slice(&frame.decorations));

        let t = &self.targets[&frame.view_id];
        let (view, resolve) = match &t.msaa_view {
            Some(m) => (m, Some(&t.resolve_view)),
            None => (&t.resolve_view, None),
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("nablab_view"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: resolve,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &t.depth_view,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_viewport(0.0, 0.0, t.used[0] as f32, t.used[1] as f32, 0.0, 1.0);
        pass.set_bind_group(0, &t.view_bg, &[]);

        for pipeline in [&self.surface_back, &self.surface_front] {
            pass.set_pipeline(pipeline);
            for o in &frame.objects {
                let Some(g) = self.objects.get(&o.id) else {
                    continue;
                };
                if let (Some(vb), Some(ib)) = (&g.vertices, &g.indices) {
                    pass.set_bind_group(1, &g.fill_bg, &[]);
                    pass.set_vertex_buffer(0, vb.slice(..));
                    pass.set_index_buffer(ib.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..g.index_count, 0, 0..1);
                }
            }
        }

        pass.set_pipeline(&self.line_pipeline);
        if !frame.decorations.is_empty() {
            pass.set_bind_group(1, &t.deco_obj_bg, &[]);
            pass.set_vertex_buffer(0, t.deco_lines.buf.slice(..));
            pass.draw(0..6, 0..frame.decorations.len() as u32);
        }

        for o in frame.objects.iter().filter(|o| o.show_lines) {
            let Some(g) = self.objects.get(&o.id) else {
                continue;
            };
            if let Some(lb) = &g.lines {
                pass.set_bind_group(1, &g.line_bg, &[]);
                pass.set_vertex_buffer(0, lb.slice(..));
                pass.draw(0..6, 0..g.line_count);
            }
        }

        // D-65: the parts of x-ray lines that the surfaces hide, faded.
        pass.set_pipeline(&self.hidden_line_pipeline);
        for o in frame.objects.iter().filter(|o| o.show_lines && o.x_ray) {
            let Some(g) = self.objects.get(&o.id) else {
                continue;
            };
            if let Some(lb) = &g.lines {
                pass.set_bind_group(1, &g.hidden_bg, &[]);
                pass.set_vertex_buffer(0, lb.slice(..));
                pass.draw(0..6, 0..g.line_count);
            }
        }
    }

    fn blit(&self, view_id: u64, pass: &mut wgpu::RenderPass<'static>) {
        if let Some(t) = self.targets.get(&view_id) {
            pass.set_pipeline(&self.blit_pipeline);
            pass.set_bind_group(0, &t.blit_bg, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}

/// Targets grow in steps of this many pixels (D-101).
const TARGET_STEP: u32 = 256;

/// The size to make a view's target again, if it must be: `None` while `have` fits `want` (and `want` covers at least a
/// quarter of it). Growing, rounded up to [`TARGET_STEP`] pixels and kept at least as big as before, up to `max`.
fn target_size(have: [u32; 2], want: [u32; 2], max: u32) -> Option<[u32; 2]> {
    let fits = want[0] <= have[0] && want[1] <= have[1];
    let area = |s: [u32; 2]| u64::from(s[0]) * u64::from(s[1]);
    if fits && area(want) * 4 >= area(have) {
        return None;
    }
    if !fits {
        // (A side that still fits keeps its size; one that grows is rounded up.)
        let up = |want: u32, have: u32| {
            if want <= have {
                have
            } else {
                want.div_ceil(TARGET_STEP)
                    .saturating_mul(TARGET_STEP)
                    .min(max)
                    .max(want)
            }
        };
        return Some([up(want[0], have[0]), up(want[1], have[1])]);
    }
    Some(want)
}

#[cfg(test)]
mod tests {
    // REQ: DEP-2 — shaders must validate for every backend (WebGPU, WebGL2 via GLSL, Vulkan/Metal/DX12).
    use super::*;

    #[test]
    fn view_targets_arent_remade_every_frame_while_a_view_changes_size() {
        // REQ: UI-11, D-101 — dragging a phone's divider changes the graph's height every frame: its textures are kept
        // while they fit, grow with room to spare, and shrink only once the view uses under a quarter of them.
        assert_eq!(target_size([1080, 1200], [1080, 1190], 8192), None);
        assert_eq!(
            target_size([1080, 1200], [1080, 1210], 8192),
            Some([1080, 1280])
        );
        assert_eq!(target_size([1080, 1280], [1080, 1270], 8192), None);
        assert_eq!(
            target_size([1080, 1280], [1080, 400], 8192),
            None,
            "a third of it: kept"
        );
        assert_eq!(
            target_size([1080, 1280], [500, 400], 8192),
            Some([500, 400]),
            "a seventh: smaller"
        );
        assert_eq!(
            target_size([1000, 1000], [1000, 1100], 1050),
            Some([1000, 1100]),
            "never past the limit, but fits"
        );
        // A drag from 30 % to 80 % of a 2400-pixel-high phone (1200 pixels) makes new textures once per 256 pixels of
        // growth, not every frame.
        let mut have = [1080, 720];
        let mut made = 0;
        for h in 720..=1920 {
            if let Some(s) = target_size(have, [1080, h], 8192) {
                have = s;
                made += 1;
            }
        }
        assert!(made <= 6, "{made}");
    }

    fn validate(src: &str) {
        let module = naga::front::wgsl::parse_str(src).expect("WGSL parses");
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .expect("WGSL validates");
    }

    #[test]
    fn shaders_validate() {
        validate(LINES_WGSL);
        validate(SURFACE_WGSL);
        validate(BLIT_WGSL);
    }

    #[test]
    fn layouts_match_shaders() {
        // 3 + 3 + 4 + 1 floats, tightly packed (the vertex_attr_array offsets assume this).
        assert_eq!(std::mem::size_of::<LineInstance>(), 11 * 4);
        assert_eq!(std::mem::size_of::<SurfaceVertex>(), 6 * 4);
        // WGSL uniform structs: sizes are multiples of 16.
        assert_eq!(std::mem::size_of::<ViewUniforms>(), 16 * 4 + 16 + 16 + 16);
        assert_eq!(std::mem::size_of::<ObjectUniforms>(), 5 * 16);
    }
}
