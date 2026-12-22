use serde::{Deserialize, Serialize};
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum Api {
    #[default]
    #[serde(alias = "Economy")]
    Dx12,
    Vulkan,
    OpenGl,
}
impl Api {
    pub const ALL: [Self; 3] = [Self::Dx12, Self::Vulkan, Self::OpenGl];
    pub fn label(self) -> &'static str {
        match self {
            Self::Dx12 => "DirectX 12",
            Self::Vulkan => "Vulkan",
            Self::OpenGl => "OpenGL",
        }
    }
}
// Keep the old shader as a pixel-for-pixel reference for tests only.
// The portable application never creates a GPU device.
#[cfg(test)]
mod reference {
    use super::Api;
    use crate::model::{Sight, N};
    use image::RgbaImage;
    use wgpu::*;
    impl Api {
        fn backend(self) -> Backends {
            match self {
                Self::Dx12 => Backends::DX12,
                Self::Vulkan => Backends::VULKAN,
                Self::OpenGl => Backends::GL,
            }
        }
    }
    // Keep one small offscreen target. Windows composites its pixels via UpdateLayeredWindow.
    const STRIDE: u32 = 512;
    const SIZE: Extent3d = Extent3d {
        width: N,
        height: N,
        depth_or_array_layers: 1,
    };
    pub struct Renderer {
        pub api: Api,
        device: Device,
        queue: Queue,
        pipeline: RenderPipeline,
        bind: BindGroup,
        source: Texture,
        params: Buffer,
        target: Texture,
        readback: Buffer,
    }
    impl Renderer {
        pub fn new(api: Api) -> Result<Self, String> {
            let instance = Instance::new(&InstanceDescriptor {
                backends: api.backend(),
                ..Default::default()
            });
            let adapter =
                pollster::block_on(instance.request_adapter(&RequestAdapterOptions::default()))
                    .ok_or("No adapter")?;
            let info = adapter.get_info();
            if !matches!(
                (api, info.backend),
                (Api::Dx12, Backend::Dx12)
                    | (Api::Vulkan, Backend::Vulkan)
                    | (Api::OpenGl, Backend::Gl)
            ) {
                return Err("Unexpected graphics backend".into());
            }
            if info.device_type == DeviceType::Cpu {
                return Err("Software adapter".into());
            }
            let (device, queue) = pollster::block_on(adapter.request_device(
                &DeviceDescriptor {
                    required_limits:
                        Limits::downlevel_defaults().using_resolution(adapter.limits()),
                    ..Default::default()
                },
                None,
            ))
            .map_err(|e| e.to_string())?;
            device.push_error_scope(ErrorFilter::Validation);
            let texture = |usage| {
                device.create_texture(&TextureDescriptor {
                    label: None,
                    size: SIZE,
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: TextureDimension::D2,
                    format: TextureFormat::Rgba8Unorm,
                    usage,
                    view_formats: &[],
                })
            };
            let source = texture(TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST);
            let target = texture(TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC);
            let readback = device.create_buffer(&BufferDescriptor {
                label: None,
                size: (N * STRIDE) as u64,
                usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            let params = device.create_buffer(&BufferDescriptor {
                label: None,
                size: 16,
                usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let module = device.create_shader_module(ShaderModuleDescriptor {
                label: None,
                source: ShaderSource::Wgsl(include_str!("overlay.wgsl").into()),
            });
            let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
                label: None,
                layout: None,
                vertex: VertexState {
                    module: &module,
                    entry_point: Some("vertex"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(FragmentState {
                    module: &module,
                    entry_point: Some("fragment"),
                    targets: &[Some(ColorTargetState {
                        format: TextureFormat::Rgba8Unorm,
                        blend: None,
                        write_mask: ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: PrimitiveState::default(),
                depth_stencil: None,
                multisample: MultisampleState::default(),
                multiview: None,
                cache: None,
            });
            if let Some(e) = pollster::block_on(device.pop_error_scope()) {
                return Err(e.to_string());
            }
            let bind = device.create_bind_group(&BindGroupDescriptor {
                label: None,
                layout: &pipeline.get_bind_group_layout(0),
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: BindingResource::TextureView(
                            &source.create_view(&Default::default()),
                        ),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: params.as_entire_binding(),
                    },
                ],
            });
            Ok(Self {
                api,
                device,
                queue,
                pipeline,
                bind,
                source,
                params,
                target,
                readback,
            })
        }
        pub fn draw(&self, s: &Sight) -> Result<RgbaImage, String> {
            self.queue.write_texture(
                self.source.as_image_copy(),
                s.mask().as_raw(),
                TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(N * 4),
                    rows_per_image: None,
                },
                SIZE,
            );
            let mut params = [0u8; 16];
            params[0] = s.alpha;
            params[4] = s.needs_pixel_outline() as u8;
            self.queue.write_buffer(&self.params, 0, &params);
            let mut encoder = self.device.create_command_encoder(&Default::default());
            {
                let view = self.target.create_view(&Default::default());
                let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                    label: None,
                    color_attachments: &[Some(RenderPassColorAttachment {
                        view: &view,
                        resolve_target: None,
                        ops: Operations {
                            load: LoadOp::Clear(Color::TRANSPARENT),
                            store: StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
                pass.set_pipeline(&self.pipeline);
                pass.set_bind_group(0, &self.bind, &[]);
                pass.draw(0..3, 0..1);
            }
            encoder.copy_texture_to_buffer(
                self.target.as_image_copy(),
                TexelCopyBufferInfo {
                    buffer: &self.readback,
                    layout: TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(STRIDE),
                        rows_per_image: None,
                    },
                },
                SIZE,
            );
            self.queue.submit([encoder.finish()]);
            let slice = self.readback.slice(..);
            let (tx, rx) = std::sync::mpsc::channel();
            slice.map_async(MapMode::Read, move |res| {
                let _ = tx.send(res);
            });
            self.device.poll(Maintain::Wait);
            rx.recv()
                .map_err(|e| e.to_string())?
                .map_err(|e| e.to_string())?;
            let bytes = slice.get_mapped_range();
            let mut image = RgbaImage::new(N, N);
            for (out, row) in image
                .as_mut()
                .chunks_exact_mut((N * 4) as usize)
                .zip(bytes.chunks_exact(STRIDE as usize))
            {
                out.copy_from_slice(&row[..out.len()])
            }
            drop(bytes);
            self.readback.unmap();
            Ok(image)
        }
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn compare_devices() {
            let mut s = Sight::default();
            s.preset = "custom".into();
            s.pixels[23] = true;
            s.pixels[144] = true;
            s.alpha = 58;
            s.color = "#11fc74".into();
            for api in [Api::Dx12, Api::Vulkan, Api::OpenGl] {
                match Renderer::new(api) {
                    Ok(r) => {
                        assert_eq!(r.api, api);
                        for outline in [false, true] {
                            s.outline = outline;
                            let out = r.draw(&s).unwrap();
                            let reference = s.render();
                            let n = out
                                .pixels()
                                .zip(reference.pixels())
                                .filter(|(a, b)| a != b)
                                .count();
                            assert_eq!(n, 0, "{api:?}");
                        }
                        let mut ring = Sight::standard(2);
                        ring.size = 30;
                        for outline in [false, true] {
                            ring.outline = outline;
                            assert_eq!(
                                r.draw(&ring).unwrap().as_raw(),
                                ring.render().as_raw(),
                                "{api:?}"
                            );
                        }
                        println!("{api:?} OK")
                    }
                    Err(e) => println!("{api:?} unavailable: {e}"),
                }
            }
        }
    }
}
