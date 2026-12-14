// SPDX-License-Identifier: GPL-3.0-or-later
//! Window opacity is applied after flattening, so overlapping references stay equally translucent.
use super::{RenderError, Target};
/// One rebuildable screen-sized texture has a separate, explicit budget.
pub(super) const BUDGET: u64 = 64 * 1024 * 1024;
struct Frame {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    bind: wgpu::BindGroup,
    bytes: u64,
}
pub(super) struct Pass {
    format: wgpu::TextureFormat,
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::RenderPipeline,
    corner_pipeline: wgpu::RenderPipeline,
    corner_bind: wgpu::BindGroup,
    clear_pipeline: wgpu::RenderPipeline,
    clear_bind: wgpu::BindGroup,
    parameters: wgpu::Buffer,
    frame: Option<Frame>,
}
impl Pass {
    pub(super) fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("flattened opacity"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("flattened opacity"),
            source: wgpu::ShaderSource::Wgsl(include_str!("opacity.wgsl").into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("flattened opacity"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("flattened opacity"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        });
        let parameters = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("view opacity"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let create_pass = |label: &'static str, entry_point: &'static str, blend| {
            let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: None,
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry_point),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            });
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[wgpu::BindGroupEntry {
                    binding: 1,
                    resource: parameters.as_entire_binding(),
                }],
            });
            (pipeline, bind)
        };
        let (clear_pipeline, clear_bind) = create_pass("canvas damage clear", "fs_clear", None);
        let mask = wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Zero,
            dst_factor: wgpu::BlendFactor::SrcAlpha,
            operation: wgpu::BlendOperation::Add,
        };
        let (corner_pipeline, corner_bind) = create_pass(
            "window corners",
            "fs_corner",
            Some(wgpu::BlendState {
                color: mask,
                alpha: mask,
            }),
        );
        Self {
            format,
            layout,
            pipeline,
            corner_pipeline,
            corner_bind,
            clear_pipeline,
            clear_bind,
            parameters,
            frame: None,
        }
    }
    pub(super) fn clear_region(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: Target<'_>,
        [x, y, width, height]: [u32; 4],
        grid: Option<(&wgpu::RenderPipeline, &wgpu::BindGroup)>,
    ) {
        let wgpu::Color { r, g, b, a } = target.clear;
        queue.write_buffer(
            &self.parameters,
            0,
            bytemuck::cast_slice(&[r as f32, g as f32, b as f32, a as f32]),
        );
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("canvas damage clear"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target.view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_scissor_rect(x, y, width, height);
            pass.set_pipeline(&self.clear_pipeline);
            pass.set_bind_group(0, &self.clear_bind, &[]);
            pass.draw(0..3, 0..1);
            if let Some((pipeline, bind)) = grid {
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, bind, &[]);
                pass.draw(0..3, 0..1);
            }
        }
        queue.submit([encoder.finish()]);
    }
    pub(super) fn prepare(
        &mut self,
        device: &wgpu::Device,
        size: wgpu::Extent3d,
    ) -> Result<wgpu::TextureView, RenderError> {
        let bytes = self.frame_bytes(size);
        if bytes > BUDGET {
            return Err(RenderError::OpacityBudget);
        }
        if self.frame.as_ref().is_none_or(|f| f.texture.size() != size) {
            self.clear();
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("flattened reference board"),
                size,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            let view = texture.create_view(&Default::default());
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("flattened reference board"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: self.parameters.as_entire_binding(),
                    },
                ],
            });
            self.frame = Some(Frame {
                texture,
                view,
                bind,
                bytes,
            });
        }
        Ok(self
            .frame
            .as_ref()
            .expect("prepare creates a bounded frame above")
            .view
            .clone())
    }
    pub(super) fn fits(&self, size: wgpu::Extent3d, budget: u64) -> bool {
        self.frame_bytes(size) <= budget.min(BUDGET)
    }
    fn frame_bytes(&self, size: wgpu::Extent3d) -> u64 {
        u64::from(size.width)
            .checked_mul(u64::from(size.height))
            .and_then(|pixels| {
                pixels.checked_mul(u64::from(self.format.block_copy_size(None).unwrap_or(16)))
            })
            .unwrap_or(u64::MAX)
    }
    pub(super) fn present(&self, device: &wgpu::Device, queue: &wgpu::Queue, target: Target<'_>) {
        let Some(frame) = &self.frame else {
            return;
        };
        queue.write_buffer(
            &self.parameters,
            0,
            bytemuck::cast_slice(&[target.opacity, 0., 0., 0.]),
        );
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("view opacity"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(target.clear),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &frame.bind, &[]);
            pass.draw(0..3, 0..1);
        }
        queue.submit([encoder.finish()]);
    }
    pub(super) fn bytes(&self) -> u64 {
        self.frame.as_ref().map_or(0, |f| f.bytes)
    }
    pub(super) fn clear(&mut self) {
        self.frame = None;
    }
}

impl super::Registry {
    /// Apply coverage to premultiplied color and alpha after the last UI draw.
    pub fn clip_window_corners(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        queue: &wgpu::Queue,
        [width, height]: [u32; 2],
        radius: f32,
    ) {
        let radius = radius.min((width.min(height) / 2) as f32);
        let side = radius.ceil() as u32;
        if side == 0 {
            return;
        }
        let mask = &self.opacity;
        queue.write_buffer(
            &mask.parameters,
            0,
            bytemuck::cast_slice(&[width as f32, height as f32, radius, 0.]),
        );
        pass.set_pipeline(&mask.corner_pipeline);
        pass.set_bind_group(0, &mask.corner_bind, &[]);
        pass.set_viewport(0., 0., width as f32, height as f32, 0., 1.);
        for x in [0, width - side] {
            for y in [0, height - side] {
                pass.set_scissor_rect(x, y, side, side);
                pass.draw(0..3, 0..1);
            }
        }
    }
}
