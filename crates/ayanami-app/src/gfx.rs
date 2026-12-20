//! 2D sprite renderer on top of `wgpu`.
//!
//! Everything is drawn as textured quads (instanced, one draw call per run of
//! quads that share a texture) in a fixed virtual 1280x720 space which is
//! letter-boxed into the real window. The renderer works with a window surface
//! and without one ([`Gfx::new_headless`]), which is how screenshots and the
//! automated render tests are produced.

use std::sync::Arc;

use ayanami_core::sparrow::{Atlas, Frame};
use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

/// Width of the virtual screen in pixels (the original game is 1280x720).
pub const VIRTUAL_W: f32 = 1280.0;
/// Height of the virtual screen in pixels.
pub const VIRTUAL_H: f32 = 720.0;

/// Handle of a texture owned by [`Gfx`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TexId(pub usize);

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Instance {
    pos: [f32; 2],
    size: [f32; 2],
    uv_min: [f32; 2],
    uv_max: [f32; 2],
    tint: [f32; 4],
    pal_r: [f32; 4],
    pal_g: [f32; 4],
    pal_b: [f32; 4],
    /// x: 1.0 when the RGB palette shader is on, y: 1.0 for rotated atlas frames.
    flags: [f32; 2],
}

const INSTANCE_ATTRS: [wgpu::VertexAttribute; 9] = wgpu::vertex_attr_array![
    0 => Float32x2, 1 => Float32x2, 2 => Float32x2, 3 => Float32x2,
    4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4,
    8 => Float32x2
];

const SHADER: &str = r#"
struct Globals { screen: vec2<f32>, pad: vec2<f32> };
@group(0) @binding(0) var<uniform> g: Globals;
@group(1) @binding(0) var tex: texture_2d<f32>;
@group(1) @binding(1) var samp: sampler;

struct Inst {
    @location(0) pos: vec2<f32>,
    @location(1) size: vec2<f32>,
    @location(2) uv_min: vec2<f32>,
    @location(3) uv_max: vec2<f32>,
    @location(4) tint: vec4<f32>,
    @location(5) pal_r: vec4<f32>,
    @location(6) pal_g: vec4<f32>,
    @location(7) pal_b: vec4<f32>,
    @location(8) flags: vec2<f32>,
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) tint: vec4<f32>,
    @location(2) pal_r: vec4<f32>,
    @location(3) pal_g: vec4<f32>,
    @location(4) pal_b: vec4<f32>,
    @location(5) flags: vec2<f32>,
};

@vertex
fn vs(@builtin(vertex_index) vi: u32, i: Inst) -> VOut {
    // Triangle strip corners: (0,0) (1,0) (0,1) (1,1).
    let c = vec2<f32>(f32(vi & 1u), f32((vi >> 1u) & 1u));
    let p = i.pos + c * i.size;
    var o: VOut;
    o.clip = vec4<f32>(p.x / g.screen.x * 2.0 - 1.0, 1.0 - p.y / g.screen.y * 2.0, 0.0, 1.0);
    var t = c;
    if (i.flags.y > 0.5) {
        // Atlas frame stored rotated by 90 degrees counter-clockwise.
        t = vec2<f32>(c.y, 1.0 - c.x);
    }
    o.uv = mix(i.uv_min, i.uv_max, t);
    o.tint = i.tint;
    o.pal_r = i.pal_r;
    o.pal_g = i.pal_g;
    o.pal_b = i.pal_b;
    o.flags = i.flags;
    return o;
}

@fragment
fn fs(in: VOut) -> @location(0) vec4<f32> {
    var col = textureSample(tex, samp, in.uv);
    if (in.flags.x > 0.5 && col.a > 0.0) {
        // Port of the RGB palette shader used to colour the arrows: the red,
        // green and blue channels of the grey-scale sprite select the three colours.
        let rgb = min(col.r * in.pal_r.rgb + col.g * in.pal_g.rgb + col.b * in.pal_b.rgb, vec3<f32>(1.0));
        col = vec4<f32>(rgb, col.a);
    }
    return col * in.tint;
}
"#;

struct Texture {
    bind_group: wgpu::BindGroup,
    width: u32,
    height: u32,
}

struct Batch {
    tex: TexId,
    start: u32,
    end: u32,
}

/// How a quad is coloured.
#[derive(Debug, Clone, Copy)]
pub struct Palette(pub [[f32; 3]; 3]);

impl Palette {
    /// Builds a palette from `0xAARRGGBB` colours.
    pub fn from_argb(colors: [u32; 3]) -> Palette {
        let c = |v: u32| [((v >> 16) & 0xff) as f32 / 255.0, ((v >> 8) & 0xff) as f32 / 255.0, (v & 0xff) as f32 / 255.0];
        Palette([c(colors[0]), c(colors[1]), c(colors[2])])
    }
}

/// One textured rectangle in virtual screen coordinates.
#[derive(Debug, Clone, Copy)]
pub struct Quad {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// `[u0, v0, u1, v1]`; swapping the values mirrors the image.
    pub uv: [f32; 4],
    pub tint: [f32; 4],
    pub palette: Option<Palette>,
    pub rotated: bool,
}

impl Quad {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Quad {
        Quad { x, y, w, h, uv: [0.0, 0.0, 1.0, 1.0], tint: [1.0; 4], palette: None, rotated: false }
    }

    pub fn tinted(mut self, tint: [f32; 4]) -> Quad {
        self.tint = tint;
        self
    }

    pub fn alpha(mut self, a: f32) -> Quad {
        self.tint[3] *= a;
        self
    }
}

/// Maps virtual coordinates to the window and back (letter-boxing).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Viewport {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Viewport {
    /// The largest 16:9 rectangle centred in a window of the given size.
    pub fn fit(window_w: f32, window_h: f32) -> Viewport {
        let scale = (window_w / VIRTUAL_W).min(window_h / VIRTUAL_H).max(f32::EPSILON);
        let w = VIRTUAL_W * scale;
        let h = VIRTUAL_H * scale;
        Viewport { x: (window_w - w) / 2.0, y: (window_h - h) / 2.0, w, h }
    }

    /// Window pixel -> virtual coordinates.
    pub fn to_virtual(&self, px: f32, py: f32) -> (f32, f32) {
        ((px - self.x) / self.w * VIRTUAL_W, (py - self.y) / self.h * VIRTUAL_H)
    }
}

pub struct Gfx {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub format: wgpu::TextureFormat,
    pipeline: wgpu::RenderPipeline,
    texture_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    globals: wgpu::BindGroup,
    textures: Vec<Texture>,
    instances: Vec<Instance>,
    batches: Vec<Batch>,
    instance_buffer: wgpu::Buffer,
    instance_capacity: usize,
    white: TexId,
}

impl Gfx {
    /// Creates the renderer for a window. Returns the surface alongside.
    pub async fn new_for_window(
        window: Arc<winit::window::Window>,
    ) -> Result<(Gfx, wgpu::Surface<'static>), String> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let surface = instance.create_surface(window).map_err(|e| format!("create surface: {e}"))?;
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            })
            .await
            .ok_or("no suitable GPU adapter found")?;
        let caps = surface.get_capabilities(&adapter);
        // The original game blends in gamma space, so avoid an sRGB surface.
        let format = caps.formats.iter().copied().find(|f| !f.is_srgb()).unwrap_or(caps.formats[0]);
        let gfx = Self::with_adapter(&instance, &adapter, format).await?;
        Ok((gfx, surface))
    }

    /// Creates a renderer that draws into off-screen textures only.
    pub async fn new_headless() -> Result<Gfx, String> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let mut adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: None,
                force_fallback_adapter: false,
            })
            .await;
        if adapter.is_none() {
            adapter = instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::LowPower,
                    compatible_surface: None,
                    force_fallback_adapter: true,
                })
                .await;
        }
        let adapter = adapter.ok_or("no GPU adapter (not even a software one) found")?;
        Self::with_adapter(&instance, &adapter, wgpu::TextureFormat::Rgba8Unorm).await
    }

    async fn with_adapter(
        _instance: &wgpu::Instance,
        adapter: &wgpu::Adapter,
        format: wgpu::TextureFormat,
    ) -> Result<Gfx, String> {
        log::info!("GPU adapter: {:?}", adapter.get_info());
        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("ayanami device"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
                    memory_hints: wgpu::MemoryHints::default(),
                },
                None,
            )
            .await
            .map_err(|e| format!("request device: {e}"))?;

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("sprite shader"),
            source: wgpu::ShaderSource::Wgsl(SHADER.into()),
        });

        let globals_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globals layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("texture layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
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

        let globals_data: [f32; 4] = [VIRTUAL_W, VIRTUAL_H, 0.0, 0.0];
        let globals_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("globals"),
            contents: bytemuck::cast_slice(&globals_data),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let globals = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("globals"),
            layout: &globals_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: globals_buffer.as_entire_binding() }],
        });

        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sprite pipeline layout"),
            bind_group_layouts: &[&globals_layout, &texture_layout],
            push_constant_ranges: &[],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("sprite pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Instance>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &INSTANCE_ATTRS,
                }],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("sprite sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let instance_capacity = 4096;
        let instance_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("instances"),
            size: (instance_capacity * std::mem::size_of::<Instance>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let mut gfx = Gfx {
            device,
            queue,
            format,
            pipeline,
            texture_layout,
            sampler,
            globals,
            textures: Vec::new(),
            instances: Vec::new(),
            batches: Vec::new(),
            instance_buffer,
            instance_capacity,
            white: TexId(0),
        };
        gfx.white = gfx.create_texture(1, 1, &[255, 255, 255, 255]);
        Ok(gfx)
    }

    /// Uploads RGBA8 pixels as a texture.
    pub fn create_texture(&mut self, width: u32, height: u32, rgba: &[u8]) -> TexId {
        let texture = self.device.create_texture_with_data(
            &self.queue,
            &wgpu::TextureDescriptor {
                label: Some("sprite texture"),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            rgba,
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("texture bind group"),
            layout: &self.texture_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
            ],
        });
        self.textures.push(Texture { bind_group, width, height });
        TexId(self.textures.len() - 1)
    }

    /// Largest texture side the GPU accepts.
    pub fn max_texture_size(&self) -> u32 {
        self.device.limits().max_texture_dimension_2d
    }

    /// Decodes a PNG and uploads it.
    ///
    /// Images larger than the GPU limit (many phones only allow 4096 pixels) are
    /// shrunk to fit. The returned size is always the *original* size, because
    /// atlas coordinates refer to it; texture coordinates are normalized, so
    /// they stay valid after shrinking.
    pub fn create_texture_from_png(&mut self, bytes: &[u8]) -> Result<(TexId, (u32, u32)), String> {
        let img = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
            .map_err(|e| format!("decode png: {e}"))?
            .to_rgba8();
        let (w, h) = img.dimensions();
        let limit = self.max_texture_size();
        if w.max(h) <= limit {
            return Ok((self.create_texture(w, h, img.as_raw()), (w, h)));
        }
        let k = limit as f32 / w.max(h) as f32;
        let (nw, nh) = (((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1));
        log::info!("shrinking {w}x{h} texture to {nw}x{nh} (GPU limit {limit})");
        let small = image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Triangle);
        Ok((self.create_texture(nw, nh, small.as_raw()), (w, h)))
    }

    pub fn texture_size(&self, tex: TexId) -> (u32, u32) {
        let t = &self.textures[tex.0];
        (t.width, t.height)
    }

    pub fn white(&self) -> TexId {
        self.white
    }

    /// Starts a new frame, dropping everything queued before. The virtual
    /// screen is filled with `background`; the letter-box bars stay black.
    pub fn begin(&mut self, background: [f32; 4]) {
        self.instances.clear();
        self.batches.clear();
        self.rect(0.0, 0.0, VIRTUAL_W, VIRTUAL_H, background);
    }

    /// Queues a quad. Quads are drawn in the order they are queued.
    pub fn push(&mut self, tex: TexId, quad: Quad) {
        let (flags_x, pal) = match quad.palette {
            Some(Palette(p)) => (1.0, p),
            None => (0.0, [[1.0; 3]; 3]),
        };
        let inst = Instance {
            pos: [quad.x, quad.y],
            size: [quad.w, quad.h],
            uv_min: [quad.uv[0], quad.uv[1]],
            uv_max: [quad.uv[2], quad.uv[3]],
            tint: quad.tint,
            pal_r: [pal[0][0], pal[0][1], pal[0][2], 1.0],
            pal_g: [pal[1][0], pal[1][1], pal[1][2], 1.0],
            pal_b: [pal[2][0], pal[2][1], pal[2][2], 1.0],
            flags: [flags_x, if quad.rotated { 1.0 } else { 0.0 }],
        };
        let index = self.instances.len() as u32;
        self.instances.push(inst);
        match self.batches.last_mut() {
            Some(b) if b.tex == tex => b.end = index + 1,
            _ => self.batches.push(Batch { tex, start: index, end: index + 1 }),
        }
    }

    /// Queues a solid rectangle.
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: [f32; 4]) {
        let white = self.white;
        self.push(white, Quad::new(x, y, w, h).tinted(color));
    }

    /// Number of quads queued since [`Gfx::begin`].
    pub fn quad_count(&self) -> usize {
        self.instances.len()
    }

    /// Draws everything queued into `view`.
    ///
    /// `target` is the size of the view in pixels; the virtual screen is fitted
    /// into it with black bars when the aspect ratio differs.
    pub fn render(&mut self, view: &wgpu::TextureView, target: (u32, u32)) {
        if self.instances.len() > self.instance_capacity {
            self.instance_capacity = self.instances.len().next_power_of_two();
            self.instance_buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("instances"),
                size: (self.instance_capacity * std::mem::size_of::<Instance>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        if !self.instances.is_empty() {
            self.queue.write_buffer(&self.instance_buffer, 0, bytemuck::cast_slice(&self.instances));
        }

        let vp = Viewport::fit(target.0 as f32, target.1 as f32);
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame") });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("frame pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            pass.set_viewport(vp.x, vp.y, vp.w, vp.h, 0.0, 1.0);
            pass.set_scissor_rect(
                vp.x.max(0.0) as u32,
                vp.y.max(0.0) as u32,
                (vp.w as u32).min(target.0),
                (vp.h as u32).min(target.1),
            );
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.globals, &[]);
            pass.set_vertex_buffer(0, self.instance_buffer.slice(..));
            for batch in &self.batches {
                pass.set_bind_group(1, &self.textures[batch.tex.0].bind_group, &[]);
                pass.draw(0..4, batch.start..batch.end);
            }
        }
        self.queue.submit(Some(encoder.finish()));
    }

    /// Renders the queued quads into an off-screen texture and returns RGBA8 pixels.
    pub fn render_to_pixels(&mut self, width: u32, height: u32) -> Vec<u8> {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("offscreen"),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        self.render(&view, (width, height));

        let unpadded = width * 4;
        let padded = unpadded.div_ceil(256) * 256;
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback"),
            size: u64::from(padded * height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("readback") });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        self.queue.submit(Some(encoder.finish()));

        let slice = buffer.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        self.device.poll(wgpu::Maintain::Wait);
        rx.recv().expect("map callback dropped").expect("map readback buffer");
        let data = slice.get_mapped_range();
        let mut pixels = Vec::with_capacity((unpadded * height) as usize);
        for row in 0..height {
            let start = (row * padded) as usize;
            pixels.extend_from_slice(&data[start..start + unpadded as usize]);
        }
        drop(data);
        buffer.unmap();
        pixels
    }
}

/// A texture together with the atlas that cuts it into frames.
pub struct Sheet {
    pub tex: TexId,
    pub atlas: Atlas,
    pub width: f32,
    pub height: f32,
}

/// Where and how a frame of a [`Sheet`] is drawn.
#[derive(Debug, Clone, Copy)]
pub struct FrameDraw {
    /// Top-left corner of the *untrimmed* frame box in virtual coordinates.
    pub x: f32,
    pub y: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub flip_x: bool,
    pub flip_y: bool,
    pub tint: [f32; 4],
    pub palette: Option<Palette>,
}

impl FrameDraw {
    pub fn at(x: f32, y: f32) -> FrameDraw {
        FrameDraw { x, y, scale_x: 1.0, scale_y: 1.0, flip_x: false, flip_y: false, tint: [1.0; 4], palette: None }
    }
}

impl Sheet {
    /// `size` is the original image size the atlas coordinates refer to.
    pub fn new(tex: TexId, atlas: Atlas, size: (u32, u32)) -> Sheet {
        Sheet { tex, atlas, width: size.0 as f32, height: size.1 as f32 }
    }

    /// A sheet whose single frame is the whole texture.
    pub fn whole(tex: TexId, size: (u32, u32)) -> Sheet {
        let (w, h) = size;
        let atlas = Atlas {
            image_path: String::new(),
            frames: vec![Frame {
                name: String::new(),
                x: 0.0,
                y: 0.0,
                w: w as f32,
                h: h as f32,
                frame_x: 0.0,
                frame_y: 0.0,
                frame_w: w as f32,
                frame_h: h as f32,
                rotated: false,
            }],
        };
        Sheet { tex, atlas, width: w as f32, height: h as f32 }
    }

    /// Untrimmed size of a frame.
    pub fn frame_size(&self, frame: usize) -> (f32, f32) {
        self.atlas.frames.get(frame).map_or((0.0, 0.0), |f| (f.frame_w, f.frame_h))
    }

    /// Computes the quad of a frame.
    pub fn quad(&self, frame: usize, d: &FrameDraw) -> Option<Quad> {
        let f = self.atlas.frames.get(frame)?;
        // `w`/`h` describe the rectangle as stored; a rotated frame is displayed swapped.
        let (disp_w, disp_h) = if f.rotated { (f.h, f.w) } else { (f.w, f.h) };
        let u0 = f.x / self.width;
        let v0 = f.y / self.height;
        let u1 = (f.x + f.w) / self.width;
        let v1 = (f.y + f.h) / self.height;

        // Trimmed frames sit at (-frame_x, -frame_y) inside the untrimmed box.
        let off_x = -f.frame_x;
        let off_y = -f.frame_y;
        let (box_w, box_h) = (f.frame_w, f.frame_h);

        let mut x = off_x;
        let mut y = off_y;
        if d.flip_x {
            x = box_w - off_x - disp_w;
        }
        if d.flip_y {
            y = box_h - off_y - disp_h;
        }
        let mut uv = [u0, v0, u1, v1];
        // A rotated frame is sampled with (u, v) = (cy, 1 - cx), so a horizontal
        // mirror of the displayed image flips V and a vertical mirror flips U.
        let (flip_u, flip_v) = if f.rotated { (d.flip_y, d.flip_x) } else { (d.flip_x, d.flip_y) };
        if flip_u {
            uv.swap(0, 2);
        }
        if flip_v {
            uv.swap(1, 3);
        }
        let mut quad = Quad::new(d.x + x * d.scale_x, d.y + y * d.scale_y, disp_w * d.scale_x, disp_h * d.scale_y);
        quad.uv = uv;
        quad.tint = d.tint;
        quad.palette = d.palette;
        quad.rotated = f.rotated;
        Some(quad)
    }

    pub fn draw(&self, gfx: &mut Gfx, frame: usize, d: &FrameDraw) {
        if let Some(q) = self.quad(frame, d) {
            gfx.push(self.tex, q);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn viewport_letterboxes_wider_and_taller_windows() {
        let vp = Viewport::fit(1280.0, 720.0);
        assert_eq!((vp.x, vp.y, vp.w, vp.h), (0.0, 0.0, 1280.0, 720.0));

        // A 20:9 phone in landscape gets bars on the left and right.
        let vp = Viewport::fit(2400.0, 1080.0);
        assert!((vp.h - 1080.0).abs() < 1e-3 && (vp.w - 1920.0).abs() < 1e-3);
        assert!((vp.x - 240.0).abs() < 1e-3 && vp.y.abs() < 1e-3);

        // A portrait window gets bars above and below.
        let vp = Viewport::fit(720.0, 1280.0);
        assert!((vp.w - 720.0).abs() < 1e-3 && (vp.y - (1280.0 - 405.0) / 2.0).abs() < 1e-3);
    }

    #[test]
    fn pointer_maps_back_to_virtual_space() {
        let vp = Viewport::fit(2400.0, 1080.0);
        let (x, y) = vp.to_virtual(240.0 + 960.0, 540.0);
        assert!((x - 640.0).abs() < 1e-3 && (y - 360.0).abs() < 1e-3);
        let (x, _) = vp.to_virtual(0.0, 0.0);
        assert!(x < 0.0, "points in the bars map outside the virtual screen");
    }

    #[test]
    fn palette_from_argb() {
        let p = Palette::from_argb([0xFFC24B99, 0xFFFFFFFF, 0xFF3C1F56]);
        assert!((p.0[0][0] - 194.0 / 255.0).abs() < 1e-6);
        assert_eq!(p.0[1], [1.0, 1.0, 1.0]);
        assert!((p.0[2][2] - 86.0 / 255.0).abs() < 1e-6);
    }

    fn sheet_with(frame: Frame) -> Sheet {
        Sheet {
            tex: TexId(0),
            atlas: Atlas { image_path: String::new(), frames: vec![frame] },
            width: 100.0,
            height: 100.0,
        }
    }

    fn frame(rotated: bool) -> Frame {
        Frame { name: "f".into(), x: 10.0, y: 20.0, w: 30.0, h: 40.0, frame_x: -4.0, frame_y: -6.0, frame_w: 50.0, frame_h: 60.0, rotated }
    }

    #[test]
    fn trimmed_frames_are_offset_inside_their_box() {
        let s = sheet_with(frame(false));
        let q = s.quad(0, &FrameDraw::at(100.0, 200.0)).unwrap();
        assert_eq!((q.x, q.y, q.w, q.h), (104.0, 206.0, 30.0, 40.0));
        assert_eq!(q.uv, [0.1, 0.2, 0.4, 0.6]);
    }

    #[test]
    fn flipping_mirrors_inside_the_box() {
        let s = sheet_with(frame(false));
        let mut d = FrameDraw::at(0.0, 0.0);
        d.flip_x = true;
        let q = s.quad(0, &d).unwrap();
        // Box is 50 wide, the 30 wide image started 4 from the left: it now ends 4 from the right.
        assert_eq!(q.x, 50.0 - 4.0 - 30.0);
        assert_eq!(q.uv[0], 0.4);
        assert_eq!(q.uv[2], 0.1);
    }

    #[test]
    fn rotated_frames_display_with_swapped_size() {
        let s = sheet_with(frame(true));
        let q = s.quad(0, &FrameDraw::at(0.0, 0.0)).unwrap();
        assert_eq!((q.w, q.h), (40.0, 30.0));
        assert!(q.rotated);
    }

    #[test]
    fn scale_applies_to_offsets_and_size() {
        let s = sheet_with(frame(false));
        let mut d = FrameDraw::at(0.0, 0.0);
        d.scale_x = 2.0;
        d.scale_y = 0.5;
        let q = s.quad(0, &d).unwrap();
        assert_eq!((q.x, q.y, q.w, q.h), (8.0, 3.0, 60.0, 20.0));
    }
}
