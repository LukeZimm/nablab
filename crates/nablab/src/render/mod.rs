//! GPU rendering of 3D views (D-02, wgpu).
//!
//! Each view renders into its own offscreen colour + depth target with 4× MSAA, which is resolved and then copied
//! into egui's render pass by a paint callback. Offscreen targets give each view an independent size and sample
//! count and make PNG export (M9) a matter of reading the texture back.
//!
//! Geometry is in world (math) coordinates; the per-view uniform maps it to box space (see [`crate::ranges`]).

use std::collections::HashMap;

use eframe::egui_wgpu::{self, wgpu};

/// Colour format of the offscreen targets. Colours are gamma-space and premultiplied, like egui's.
pub const OFFSCREEN_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// Preferred MSAA sample count (falls back to 1 where unsupported).
pub const MSAA: u32 = 4;

pub const LINES_WGSL: &str = include_str!("lines.wgsl");
pub const BLIT_WGSL: &str = include_str!("blit.wgsl");

/// One thick line segment.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct LineInstance {
    pub a: [f32; 3],
    pub b: [f32; 3],
    /// Straight (non-premultiplied) gamma-space RGBA in 0..1.
    pub color: [f32; 4],
    /// Width in physical pixels.
    pub width_px: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    view_proj: [[f32; 4]; 4],
    scale: [f32; 4],
    offset: [f32; 4],
    viewport_px: [f32; 2],
    _pad: [f32; 2],
}

/// Everything needed to draw one view for one frame. Built on the UI thread, consumed by the paint callback.
#[derive(Clone, Debug)]
pub struct SceneFrame {
    /// Stable id of the view (one offscreen target per view).
    pub view_id: u64,
    pub size_px: [u32; 2],
    /// Box space → clip space.
    pub view_proj: [[f32; 4]; 4],
    /// World → box affine map: `b = w * scale + offset`.
    pub world_scale: [f32; 3],
    pub world_offset: [f32; 3],
    pub lines: Vec<LineInstance>,
}

impl SceneFrame {
    fn uniforms(&self) -> Uniforms {
        Uniforms {
            view_proj: self.view_proj,
            scale: [
                self.world_scale[0],
                self.world_scale[1],
                self.world_scale[2],
                0.0,
            ],
            offset: [
                self.world_offset[0],
                self.world_offset[1],
                self.world_offset[2],
                0.0,
            ],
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

struct ViewTarget {
    size: [u32; 2],
    msaa_view: Option<wgpu::TextureView>,
    resolve_view: wgpu::TextureView,
    depth_view: wgpu::TextureView,
    uniform_buf: wgpu::Buffer,
    uniform_bg: wgpu::BindGroup,
    instance_buf: wgpu::Buffer,
    instance_cap: usize,
    blit_bg: wgpu::BindGroup,
}

/// GPU pipelines plus the per-view offscreen targets. Lives in egui's callback resources.
pub struct SceneRenderer {
    msaa: u32,
    line_pipeline: wgpu::RenderPipeline,
    blit_pipeline: wgpu::RenderPipeline,
    uniform_layout: wgpu::BindGroupLayout,
    blit_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    targets: HashMap<u64, ViewTarget>,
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

impl SceneRenderer {
    fn new(device: &wgpu::Device, target_format: wgpu::TextureFormat, msaa: u32) -> Self {
        let lines_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("nablab_lines"),
            source: wgpu::ShaderSource::Wgsl(LINES_WGSL.into()),
        });
        let blit_mod = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("nablab_blit"),
            source: wgpu::ShaderSource::Wgsl(BLIT_WGSL.into()),
        });

        let uniform_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("nablab_scene_uniforms"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(std::mem::size_of::<Uniforms>() as u64),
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
            ],
        });

        let premultiplied = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
        };

        let line_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("nablab_lines"),
            bind_group_layouts: &[Some(&uniform_layout)],
            immediate_size: 0,
        });
        let line_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("nablab_lines"),
            layout: Some(&line_layout),
            vertex: wgpu::VertexState {
                module: &lines_mod,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<LineInstance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![
                        0 => Float32x3, 1 => Float32x3, 2 => Float32x4, 3 => Float32
                    ],
                })],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                // Lines are tested against surfaces (M3) but don't occlude each other, so coincident lines
                // (grid and axes) never z-fight.
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState {
                count: msaa,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            fragment: Some(wgpu::FragmentState {
                module: &lines_mod,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: OFFSCREEN_FORMAT,
                    blend: Some(premultiplied),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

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
                    blend: Some(premultiplied),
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
            blit_pipeline,
            uniform_layout,
            blit_layout,
            sampler,
            targets: HashMap::new(),
        }
    }

    /// Makes sure the view has a target of the right size.
    fn target(&mut self, device: &wgpu::Device, id: u64, size: [u32; 2]) {
        if self.targets.get(&id).is_none_or(|t| t.size != size) {
            let t = self.create_target(device, size);
            self.targets.insert(id, t);
        }
    }

    fn create_target(&self, device: &wgpu::Device, size: [u32; 2]) -> ViewTarget {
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
        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("nablab_view_uniforms"),
            size: std::mem::size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let uniform_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("nablab_view_uniforms"),
            layout: &self.uniform_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buf.as_entire_binding(),
            }],
        });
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
            ],
        });
        let (instance_buf, instance_cap) = Self::instance_buffer(device, 256);
        ViewTarget {
            size,
            msaa_view,
            resolve_view,
            depth_view,
            uniform_buf,
            uniform_bg,
            instance_buf,
            instance_cap,
            blit_bg,
        }
    }

    fn instance_buffer(device: &wgpu::Device, cap: usize) -> (wgpu::Buffer, usize) {
        let buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("nablab_lines"),
            size: (cap * std::mem::size_of::<LineInstance>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        (buf, cap)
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
        let max = device.limits().max_texture_dimension_2d;
        let size = [frame.size_px[0].min(max), frame.size_px[1].min(max)];
        self.target(device, frame.view_id, size);
        let Some(t) = self.targets.get_mut(&frame.view_id) else {
            return;
        };
        queue.write_buffer(&t.uniform_buf, 0, bytemuck::bytes_of(&frame.uniforms()));
        if frame.lines.len() > t.instance_cap {
            let cap = frame.lines.len().next_power_of_two();
            (t.instance_buf, t.instance_cap) = Self::instance_buffer(device, cap);
        }
        if !frame.lines.is_empty() {
            queue.write_buffer(&t.instance_buf, 0, bytemuck::cast_slice(&frame.lines));
        }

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
        if !frame.lines.is_empty() {
            pass.set_pipeline(&self.line_pipeline);
            pass.set_bind_group(0, &t.uniform_bg, &[]);
            pass.set_vertex_buffer(0, t.instance_buf.slice(..));
            pass.draw(0..6, 0..frame.lines.len() as u32);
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

#[cfg(test)]
mod tests {
    // REQ: DEP-2 — shaders must validate for every backend (WebGPU, WebGL2 via GLSL, Vulkan/Metal/DX12).
    use super::*;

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
        validate(BLIT_WGSL);
    }

    #[test]
    fn line_instance_layout_matches_shader() {
        // 3 + 3 + 4 + 1 floats, tightly packed (the vertex_attr_array offsets assume this).
        assert_eq!(std::mem::size_of::<LineInstance>(), 11 * 4);
        assert_eq!(std::mem::size_of::<Uniforms>() % 16, 0);
    }
}
