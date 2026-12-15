//! wgpu + glyphon renderer: renders the terminal and UI into an offscreen
//! texture, then composites it to the window with optional opacity/rounded
//! corners. Terminal text is drawn from a GPU glyph atlas, never a browser.

use crate::scene::{FontFamily, Quad, Scene};
use crate::shaders::{COMPOSITE_WGSL, IMAGE_WGSL, QUAD_WGSL};
use darky_term::Image;
use glyphon::{
    Attrs, Buffer, Cache, Color, Family, FontSystem, Metrics, Resolution, Shaping, Style,
    SwashCache, TextArea, TextAtlas, TextBounds, TextRenderer, Viewport, Weight, Wrap,
};
use std::collections::HashMap;
use wgpu::util::DeviceExt;
use wgpu::{
    AddressMode, BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout,
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingResource, BindingType, BlendComponent,
    BlendState, BufferBindingType, BufferUsages, ColorTargetState, ColorWrites,
    CommandEncoderDescriptor, CompositeAlphaMode, Device, Extent3d, FilterMode, FragmentState,
    LoadOp, MultisampleState, Operations, PipelineCompilationOptions, PipelineLayoutDescriptor,
    PrimitiveState, PrimitiveTopology, Queue, RenderPassColorAttachment, RenderPassDescriptor,
    RenderPipeline, RenderPipelineDescriptor, Sampler, SamplerBindingType, SamplerDescriptor,
    ShaderModuleDescriptor, ShaderSource, ShaderStages, StoreOp, SurfaceConfiguration,
    SurfaceColorSpace, Texture, TextureDescriptor, TextureDimension, TextureFormat,
    TextureSampleType, TextureUsages, TextureView, TextureViewDescriptor, TextureViewDimension,
    VertexAttribute, VertexBufferLayout, VertexFormat, VertexState, VertexStepMode,
};

pub const OFFSCREEN_FORMAT: TextureFormat = TextureFormat::Rgba8UnormSrgb;

pub struct Renderer {
    globals_buffer: wgpu::Buffer,
    globals_bind_group: BindGroup,
    quad_layout: BindGroupLayout,
    image_layout: BindGroupLayout,
    composite_layout: BindGroupLayout,
    quad_pipeline: RenderPipeline,
    image_pipeline: RenderPipeline,
    composite_pipeline: RenderPipeline,
    sampler: Sampler,

    // glyphon
    font_system: FontSystem,
    swash_cache: SwashCache,
    _cache: Cache,
    viewport: Viewport,
    atlas: TextAtlas,
    text_renderer: TextRenderer,

    offscreen: Option<Offscreen>,
    images: HashMap<u32, GpuImage>,
    pub mono_family: String,
    pub ui_family: String,
}

struct Offscreen {
    width: u32,
    height: u32,
    view: TextureView,
    composite_bind_group: BindGroup,
}

struct GpuImage {
    _texture: Texture,
    bind_group: BindGroup,
    width: u32,
    height: u32,
    pixels_len: usize,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct QuadInstance {
    pos: [f32; 2],
    size: [f32; 2],
    color: [f32; 4],
    params: [f32; 4],
    border_color: [f32; 4],
    clip: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ImageInstance {
    pos: [f32; 2],
    size: [f32; 2],
    uv: [f32; 4],
    alpha: f32,
}

fn to_bytes<T: Copy>(slice: &[T]) -> Vec<u8> {
    let size = std::mem::size_of::<T>();
    let ptr = slice.as_ptr() as *const u8;
    // Safety: all instance structs are `#[repr(C)]` with no padding holes
    // beyond what is explicitly zeroed.
    unsafe { std::slice::from_raw_parts(ptr, slice.len() * size) }.to_vec()
}

/// Convert an sRGB channel (0..=1) to linear light. The offscreen target and
/// the surface are both sRGB textures, so shader inputs must be linear.
fn linear(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn linear_color(color: [f32; 4]) -> [f32; 4] {
    [
        linear(color[0]),
        linear(color[1]),
        linear(color[2]),
        color[3].clamp(0.0, 1.0),
    ]
}

fn quad_instance(quad: Quad) -> QuadInstance {
    QuadInstance {
        pos: [quad.x, quad.y],
        size: [quad.w, quad.h],
        color: linear_color(quad.color),
        params: [quad.radius, quad.border, 0.0, 0.0],
        border_color: linear_color(quad.border_color),
        clip: quad.clip,
    }
}

fn glyphon_color(color: [f32; 4]) -> Color {
    let c = |v: f32| (linear(v) * 255.0).round().clamp(0.0, 255.0) as u8;
    Color::rgba(c(color[0]), c(color[1]), c(color[2]), (color[3].clamp(0.0, 1.0) * 255.0).round() as u8)
}

impl Renderer {
    pub fn new(device: &Device, queue: &Queue, _surface_format: TextureFormat) -> Self {
        let globals_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("darky globals"),
            size: 16,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let globals_layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("darky globals layout"),
            entries: &[BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::VERTEX_FRAGMENT,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });

        let globals_bind_group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("darky globals bind group"),
            layout: &globals_layout,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: globals_buffer.as_entire_binding(),
            }],
        });

        let texture_layout = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("darky texture layout"),
            entries: &[
                BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Texture {
                        sample_type: TextureSampleType::Float { filterable: true },
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                BindGroupLayoutEntry {
                    binding: 1,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Sampler(SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let quad_pipeline_layout =
            device.create_pipeline_layout(&PipelineLayoutDescriptor {
                label: Some("darky quad pipeline layout"),
                bind_group_layouts: &[Some(&globals_layout)],
                immediate_size: 0,
            });
        let image_pipeline_layout =
            device.create_pipeline_layout(&PipelineLayoutDescriptor {
                label: Some("darky image pipeline layout"),
                bind_group_layouts: &[Some(&globals_layout), Some(&texture_layout)],
                immediate_size: 0,
            });
        let composite_pipeline_layout =
            device.create_pipeline_layout(&PipelineLayoutDescriptor {
                label: Some("darky composite pipeline layout"),
                bind_group_layouts: &[Some(&globals_layout), Some(&texture_layout)],
                immediate_size: 0,
            });

        let quad_shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("darky quad shader"),
            source: ShaderSource::Wgsl(QUAD_WGSL.into()),
        });
        let image_shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("darky image shader"),
            source: ShaderSource::Wgsl(IMAGE_WGSL.into()),
        });
        let composite_shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("darky composite shader"),
            source: ShaderSource::Wgsl(COMPOSITE_WGSL.into()),
        });

        let premultiplied = BlendState {
            color: BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
        };

        let quad_pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("darky quad pipeline"),
            layout: Some(&quad_pipeline_layout),
            vertex: VertexState {
                module: &quad_shader,
                entry_point: Some("vs_main"),
                compilation_options: PipelineCompilationOptions::default(),
                buffers: &[Some(VertexBufferLayout {
                    array_stride: std::mem::size_of::<QuadInstance>() as u64,
                    step_mode: VertexStepMode::Instance,
                    attributes: &[
                        VertexAttribute {
                            format: VertexFormat::Float32x2,
                            offset: 0,
                            shader_location: 0,
                        },
                        VertexAttribute {
                            format: VertexFormat::Float32x2,
                            offset: 8,
                            shader_location: 1,
                        },
                        VertexAttribute {
                            format: VertexFormat::Float32x4,
                            offset: 16,
                            shader_location: 2,
                        },
                        VertexAttribute {
                            format: VertexFormat::Float32x4,
                            offset: 32,
                            shader_location: 3,
                        },
                        VertexAttribute {
                            format: VertexFormat::Float32x4,
                            offset: 48,
                            shader_location: 4,
                        },
                        VertexAttribute {
                            format: VertexFormat::Float32x4,
                            offset: 64,
                            shader_location: 5,
                        },
                    ],
                })],
            },
            primitive: PrimitiveState {
                topology: PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: MultisampleState::default(),
            fragment: Some(FragmentState {
                module: &quad_shader,
                entry_point: Some("fs_main"),
                compilation_options: PipelineCompilationOptions::default(),
                targets: &[Some(ColorTargetState {
                    format: OFFSCREEN_FORMAT,
                    blend: Some(premultiplied),
                    write_mask: ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        let image_pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("darky image pipeline"),
            layout: Some(&image_pipeline_layout),
            vertex: VertexState {
                module: &image_shader,
                entry_point: Some("vs_main"),
                compilation_options: PipelineCompilationOptions::default(),
                buffers: &[Some(VertexBufferLayout {
                    array_stride: std::mem::size_of::<ImageInstance>() as u64,
                    step_mode: VertexStepMode::Instance,
                    attributes: &[
                        VertexAttribute {
                            format: VertexFormat::Float32x2,
                            offset: 0,
                            shader_location: 0,
                        },
                        VertexAttribute {
                            format: VertexFormat::Float32x2,
                            offset: 8,
                            shader_location: 1,
                        },
                        VertexAttribute {
                            format: VertexFormat::Float32x4,
                            offset: 16,
                            shader_location: 2,
                        },
                        VertexAttribute {
                            format: VertexFormat::Float32,
                            offset: 32,
                            shader_location: 3,
                        },
                    ],
                })],
            },
            primitive: PrimitiveState {
                topology: PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: MultisampleState::default(),
            fragment: Some(FragmentState {
                module: &image_shader,
                entry_point: Some("fs_main"),
                compilation_options: PipelineCompilationOptions::default(),
                targets: &[Some(ColorTargetState {
                    format: OFFSCREEN_FORMAT,
                    blend: Some(premultiplied),
                    write_mask: ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        let composite_pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("darky composite pipeline"),
            layout: Some(&composite_pipeline_layout),
            vertex: VertexState {
                module: &composite_shader,
                entry_point: Some("vs_main"),
                compilation_options: PipelineCompilationOptions::default(),
                buffers: &[],
            },
            primitive: PrimitiveState {
                topology: PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: MultisampleState::default(),
            fragment: Some(FragmentState {
                module: &composite_shader,
                entry_point: Some("fs_main"),
                compilation_options: PipelineCompilationOptions::default(),
                targets: &[Some(ColorTargetState {
                    format: _surface_format,
                    blend: Some(premultiplied),
                    write_mask: ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });

        let sampler = device.create_sampler(&SamplerDescriptor {
            label: Some("darky sampler"),
            address_mode_u: AddressMode::ClampToEdge,
            address_mode_v: AddressMode::ClampToEdge,
            address_mode_w: AddressMode::ClampToEdge,
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        let font_system = FontSystem::new();
        let swash_cache = SwashCache::new();
        let cache = Cache::new(device);
        let viewport = Viewport::new(device, &cache);
        let mut atlas = TextAtlas::new(device, queue, &cache, OFFSCREEN_FORMAT);
        let text_renderer =
            TextRenderer::new(&mut atlas, device, MultisampleState::default(), None);

        Self {
            globals_buffer,
            globals_bind_group,
            quad_layout: globals_layout.clone(),
            image_layout: texture_layout.clone(),
            composite_layout: texture_layout,
            quad_pipeline,
            image_pipeline,
            composite_pipeline,
            sampler,
            font_system,
            swash_cache,
            _cache: cache,
            viewport,
            atlas,
            text_renderer,
            offscreen: None,
            images: HashMap::new(),
            mono_family: "JetBrainsMono Nerd Font".to_string(),
            ui_family: "DejaVu Sans".to_string(),
        }
    }

    fn ensure_offscreen(&mut self, device: &Device, width: u32, height: u32) {
        let width = width.max(1);
        let height = height.max(1);
        if let Some(off) = &self.offscreen {
            if off.width == width && off.height == height {
                return;
            }
        }
        let texture = device.create_texture(&TextureDescriptor {
            label: Some("darky offscreen"),
            size: Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: OFFSCREEN_FORMAT,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&TextureViewDescriptor::default());
        let bind_group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("darky composite bind group"),
            layout: &self.composite_layout,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(&view),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::Sampler(&self.sampler),
                },
            ],
        });
        self.offscreen = Some(Offscreen {
            width,
            height,
            view,
            composite_bind_group: bind_group,
        });
    }

    pub fn upload_images(
        &mut self,
        device: &Device,
        queue: &Queue,
        images: &[(u32, &Image)],
    ) {
        for (id, image) in images {
            let needs_upload = match self.images.get(id) {
                Some(existing) => {
                    existing.width != image.width
                        || existing.height != image.height
                        || existing.pixels_len != image.pixels.len()
                }
                None => true,
            };
            if !needs_upload || image.width == 0 || image.height == 0 {
                continue;
            }
            let texture = device.create_texture(&TextureDescriptor {
                label: Some("darky kitty image"),
                size: Extent3d {
                    width: image.width,
                    height: image.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: TextureFormat::Rgba8UnormSrgb,
                usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
                view_formats: &[],
            });
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &image.pixels,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(image.width * 4),
                    rows_per_image: Some(image.height),
                },
                Extent3d {
                    width: image.width,
                    height: image.height,
                    depth_or_array_layers: 1,
                },
            );
            let view = texture.create_view(&TextureViewDescriptor::default());
            let bind_group = device.create_bind_group(&BindGroupDescriptor {
                label: Some("darky image bind group"),
                layout: &self.image_layout,
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: BindingResource::TextureView(&view),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: BindingResource::Sampler(&self.sampler),
                    },
                ],
            });
            self.images.insert(
                *id,
                GpuImage {
                    _texture: texture,
                    bind_group,
                    width: image.width,
                    height: image.height,
                    pixels_len: image.pixels.len(),
                },
            );
        }
        self.images
            .retain(|id, _| images.iter().any(|(other, _)| other == id));
    }

    /// Measure the advance width of a single-line string in physical pixels.
    pub fn measure_text(&mut self, text: &str, family: FontFamily, font_size: f32) -> f32 {
        let mono = self.mono_family.clone();
        let ui = self.ui_family.clone();
        let family_name: &str = match family {
            FontFamily::Mono => &mono,
            FontFamily::Ui => &ui,
        };
        let attrs = Attrs::new().family(Family::Name(family_name));
        let metrics = Metrics::new(font_size, font_size * 1.35);
        let mut buffer = Buffer::new(&mut self.font_system, metrics);
        buffer.set_wrap(Wrap::None);
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.font_system, false);
        buffer
            .layout_runs()
            .map(|run| run.line_w)
            .fold(0.0f32, f32::max)
    }

    /// Measure the advance width of a single glyph (used for the terminal cell).
    pub fn measure_cell(&mut self, mono_family: &str, font_size: f32) -> (f32, f32) {
        let attrs = Attrs::new().family(Family::Name(mono_family));
        let metrics = Metrics::new(font_size, font_size * 1.2);
        let mut buffer = Buffer::new(&mut self.font_system, metrics);
        buffer.set_wrap(Wrap::None);
        buffer.set_text("M", &attrs, Shaping::Basic, None);
        buffer.shape_until_scroll(&mut self.font_system, false);
        let width = buffer
            .layout_runs()
            .map(|run| run.line_w)
            .fold(0.0f32, f32::max);
        let width = if width.is_finite() && width > 0.0 {
            width
        } else {
            font_size * 0.6
        };
        // Terminal cells are slightly wider than the raw bleedless glyph
        // advance so box-drawing and Nerd Font glyphs never collide.
        (width.ceil(), font_size * 1.2)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        device: &Device,
        queue: &Queue,
        target: &TextureView,
        width: u32,
        height: u32,
        scene: &Scene,
        images: &[(u32, &Image)],
        background: [f32; 3],
        opacity: f32,
        corner_radius: f32,
        transparent: bool,
    ) {
        let width = width.max(1);
        let height = height.max(1);
        self.ensure_offscreen(device, width, height);
        self.upload_images(device, queue, images);

        let effective_opacity = if transparent { opacity.clamp(0.3, 1.0) } else { 1.0 };
        let effective_radius = if transparent {
            corner_radius
        } else {
            0.0
        };
        let globals: [f32; 4] = [
            width as f32,
            height as f32,
            effective_opacity,
            effective_radius,
        ];
        queue.write_buffer(&self.globals_buffer, 0, to_bytes(&globals).as_slice());

        // Derive physical pixel rects for the full screen.
        let _ = &self.quad_layout;

        // Prepare text buffers.
        let mono_name = self.mono_family.clone();
        let ui_name = self.ui_family.clone();
        let mut buffers: Vec<Buffer> = Vec::with_capacity(scene.texts.len());
        for item in &scene.texts {
            let family_name: &str = match item.family {
                FontFamily::Mono => &mono_name,
                FontFamily::Ui => &ui_name,
            };
            let metrics = Metrics::new(item.font_size, item.line_height);
            let mut buffer = Buffer::new(&mut self.font_system, metrics);
            buffer.set_wrap(Wrap::None);
            if let Some(w) = item.width {
                buffer.set_size(Some(w), None);
            } else {
                buffer.set_size(None, None);
            }
            let default_attrs = Attrs::new().family(Family::Name(family_name));
            let spans: Vec<(&str, Attrs)> = item
                .spans
                .iter()
                .map(|span| {
                    let mut attrs = Attrs::new()
                        .family(Family::Name(family_name))
                        .color(glyphon_color(span.color));
                    if span.bold {
                        attrs = attrs.weight(Weight(700));
                    }
                    if span.italic {
                        attrs = attrs.style(Style::Italic);
                    }
                    (span.text.as_str(), attrs)
                })
                .collect();
            buffer.set_rich_text(
                spans,
                &default_attrs,
                Shaping::Advanced,
                None,
            );
            buffer.shape_until_scroll(&mut self.font_system, false);
            buffers.push(buffer);
        }

        self.viewport.update(
            queue,
            Resolution {
                width,
                height,
            },
        );

        let text_areas: Vec<TextArea> = scene
            .texts
            .iter()
            .zip(buffers.iter())
            .map(|(item, buffer)| {
                let clip = item
                    .clip
                    .unwrap_or((0.0, 0.0, width as f32, height as f32));
                TextArea {
                    buffer,
                    left: item.x,
                    top: item.y,
                    scale: 1.0,
                    bounds: TextBounds {
                        left: clip.0.max(0.0) as i32,
                        top: clip.1.max(0.0) as i32,
                        right: clip.2.min(width as f32).ceil() as i32,
                        bottom: clip.3.min(height as f32).ceil() as i32,
                    },
                    default_color: Color::rgb(255, 255, 255),
                    custom_glyphs: &[],
                }
            })
            .collect();

        let has_text = !scene.texts.is_empty();
        if has_text {
            let _ = self.text_renderer.prepare(
                device,
                queue,
                &mut self.font_system,
                &mut self.atlas,
                &self.viewport,
                text_areas,
                &mut self.swash_cache,
            );
        }

        // Quad instance buffers.
        let quad_instances: Vec<QuadInstance> = scene.quads.iter().copied().map(quad_instance).collect();
        let overlay_instances: Vec<QuadInstance> =
            scene.overlays.iter().copied().map(quad_instance).collect();
        let quad_buffer = if quad_instances.is_empty() {
            None
        } else {
            Some(device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("darky quad instances"),
                contents: &to_bytes(&quad_instances),
                usage: BufferUsages::VERTEX,
            }))
        };
        let overlay_buffer = if overlay_instances.is_empty() {
            None
        } else {
            Some(device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("darky overlay instances"),
                contents: &to_bytes(&overlay_instances),
                usage: BufferUsages::VERTEX,
            }))
        };

        // Image instances (only those whose texture exists).
        let mut image_instances: Vec<ImageInstance> = Vec::new();
        let mut image_owners: Vec<u32> = Vec::new();
        for draw in &scene.images {
            if !self.images.contains_key(&draw.image_id) {
                continue;
            }
            image_instances.push(ImageInstance {
                pos: [draw.x, draw.y],
                size: [draw.w, draw.h],
                uv: draw.uv,
                alpha: draw.alpha,
            });
            image_owners.push(draw.image_id);
        }
        let image_buffer = if image_instances.is_empty() {
            None
        } else {
            Some(device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("darky image instances"),
                contents: &to_bytes(&image_instances),
                usage: BufferUsages::VERTEX,
            }))
        };

        let offscreen = self.offscreen.as_ref().expect("offscreen created");
        let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("darky frame"),
        });

        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("darky offscreen pass"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &offscreen.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Clear(wgpu::Color {
                            r: linear(background[0]) as f64,
                            g: linear(background[1]) as f64,
                            b: linear(background[2]) as f64,
                            a: 1.0,
                        }),
                        store: StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            if let Some(buffer) = &quad_buffer {
                pass.set_pipeline(&self.quad_pipeline);
                pass.set_bind_group(0, &self.globals_bind_group, &[]);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..6, 0..quad_instances.len() as u32);
            }

            if let Some(buffer) = &image_buffer {
                pass.set_pipeline(&self.image_pipeline);
                pass.set_bind_group(0, &self.globals_bind_group, &[]);
                pass.set_vertex_buffer(0, buffer.slice(..));
                for (index, owner) in image_owners.iter().enumerate() {
                    if let Some(gpu_image) = self.images.get(owner) {
                        pass.set_bind_group(1, &gpu_image.bind_group, &[]);
                        pass.draw(0..6, index as u32..index as u32 + 1);
                    }
                }
            }

            if has_text {
                let _ = self.text_renderer.render(&self.atlas, &self.viewport, &mut pass);
            }

            if let Some(buffer) = &overlay_buffer {
                pass.set_pipeline(&self.quad_pipeline);
                pass.set_bind_group(0, &self.globals_bind_group, &[]);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..6, 0..overlay_instances.len() as u32);
            }
        }

        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("darky composite pass"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.composite_pipeline);
            pass.set_bind_group(0, &self.globals_bind_group, &[]);
            pass.set_bind_group(1, &offscreen.composite_bind_group, &[]);
            pass.draw(0..6, 0..1);
        }

        queue.submit(Some(encoder.finish()));
        self.atlas.trim();
    }

    pub fn needs_redraw_on_image_change(&self, images: &[(u32, &Image)]) -> bool {
        images.iter().any(|(id, image)| match self.images.get(id) {
            Some(existing) => {
                existing.width != image.width
                    || existing.height != image.height
                    || existing.pixels_len != image.pixels.len()
            }
            None => true,
        })
    }
}

/// Pick a surface configuration compatible with a transparent window when the
/// compositor supports it.
pub fn configure_surface(
    surface: &wgpu::Surface,
    adapter: &wgpu::Adapter,
    device: &Device,
    width: u32,
    height: u32,
) -> (SurfaceConfiguration, bool) {
    let caps = surface.get_capabilities(adapter);
    let format = caps
        .formats
        .iter()
        .copied()
        .find(|f| f.is_srgb())
        .unwrap_or(caps.formats[0]);
    let alpha_mode = if caps
        .alpha_modes
        .contains(&CompositeAlphaMode::PreMultiplied)
    {
        CompositeAlphaMode::PreMultiplied
    } else if caps.alpha_modes.contains(&CompositeAlphaMode::PostMultiplied) {
        CompositeAlphaMode::PostMultiplied
    } else {
        CompositeAlphaMode::Auto
    };
    let transparent = matches!(
        alpha_mode,
        CompositeAlphaMode::PreMultiplied | CompositeAlphaMode::PostMultiplied
    );
    let present_mode = caps
        .present_modes
        .iter()
        .copied()
        .find(|m| *m == wgpu::PresentMode::Fifo)
        .unwrap_or(caps.present_modes[0]);
    let config = SurfaceConfiguration {
        usage: TextureUsages::RENDER_ATTACHMENT,
        format,
        width: width.max(1),
        height: height.max(1),
        present_mode,
        alpha_mode,
        view_formats: vec![],
        desired_maximum_frame_latency: 2,
        color_space: SurfaceColorSpace::Auto,
    };
    surface.configure(device, &config);
    (config, transparent)
}

