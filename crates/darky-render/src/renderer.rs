//! wgpu + glyphon renderer: renders the terminal and UI into an offscreen
//! texture, then composites it to the window with optional opacity/rounded
//! corners. Terminal text is drawn from a GPU glyph atlas, never a browser.

use crate::scene::{FontFamily, Quad, Scene, TextItem};
use crate::shaders::{COMPOSITE_WGSL, IMAGE_WGSL, QUAD_WGSL};
use darky_term::Image;
use glyphon::{
    cosmic_text::Hinting, Attrs, Buffer, Cache, Color, Family, FontSystem, Metrics, Resolution,
    Shaping, Style, SwashCache, TextArea, TextAtlas, TextBounds, TextRenderer, Viewport, Weight,
    Wrap,
};
use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use wgpu::{
    AddressMode, BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout,
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingResource, BindingType, BlendComponent,
    BlendState, BufferBindingType, BufferUsages, ColorTargetState, ColorWrites,
    CommandEncoderDescriptor, CompositeAlphaMode, Device, Extent3d, FilterMode, FragmentState,
    LoadOp, MultisampleState, Operations, PipelineCompilationOptions, PipelineLayoutDescriptor,
    PrimitiveState, PrimitiveTopology, Queue, RenderPassColorAttachment, RenderPassDescriptor,
    RenderPipeline, RenderPipelineDescriptor, Sampler, SamplerBindingType, SamplerDescriptor,
    ShaderModuleDescriptor, ShaderSource, ShaderStages, StoreOp, SurfaceColorSpace,
    SurfaceConfiguration, Texture, TextureDescriptor, TextureDimension, TextureFormat,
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

    surface_is_srgb: bool,
    surface_post_multiplied: bool,

    // glyphon
    font_system: FontSystem,
    swash_cache: SwashCache,
    _cache: Cache,
    viewport: Viewport,
    atlas: TextAtlas,
    text_renderer: TextRenderer,
    ui_text_renderer: TextRenderer,
    overlay_text_renderer: TextRenderer,
    top_overlay_text_renderer: TextRenderer,

    offscreen: Option<Offscreen>,
    images: HashMap<u64, GpuImage>,
    pub mono_family: String,
    pub ui_family: String,
    installed_cache: HashMap<String, bool>,

    // Per-frame GPU instance buffers are reused and grown in place.
    quad_buffer: GrowBuffer,
    ui_quad_buffer: GrowBuffer,
    overlay_buffer: GrowBuffer,
    top_overlay_buffer: GrowBuffer,
    image_buffer: GrowBuffer,
    below_image_buffer: GrowBuffer,
    // Shaped text buffers keyed by their content so unchanged rows never get
    // re-shaped. Position and clipping are applied per frame in `TextArea`.
    shaped: HashMap<ShapedKey, ShapedEntry>,
    frame: u64,
    viewport_size: (u32, u32),
}

/// A vertex buffer kept alive across frames and resized only when a frame
/// needs more room, so steady-state rendering performs no allocations.
struct GrowBuffer {
    buffer: wgpu::Buffer,
    capacity: u64,
    len: u64,
    label: &'static str,
    usage: BufferUsages,
}

impl GrowBuffer {
    fn new(device: &Device, label: &'static str, usage: BufferUsages) -> Self {
        let capacity = 4096;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: capacity,
            usage: usage | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            buffer,
            capacity,
            len: 0,
            label,
            usage,
        }
    }

    fn write(&mut self, device: &Device, queue: &Queue, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let needed = bytes.len() as u64;
        if needed > self.capacity {
            let mut capacity = self.capacity.max(4096);
            while capacity < needed {
                capacity = capacity.saturating_mul(2);
            }
            self.capacity = capacity;
            self.buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(self.label),
                size: capacity,
                usage: self.usage | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        queue.write_buffer(&self.buffer, 0, bytes);
        self.len = needed;
    }

    fn slice(&self) -> wgpu::BufferSlice<'_> {
        self.buffer.slice(..self.len)
    }
}

struct ShapedEntry {
    buffer: Buffer,
    last_used: u64,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct ShapedKey {
    family: String,
    font_size_bits: u32,
    line_height_bits: u32,
    width_bits: Option<u32>,
    spans: Vec<ShapedSpan>,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct ShapedSpan {
    text: String,
    color_bits: [u32; 4],
    bold: bool,
    italic: bool,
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
    generation: u64,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct QuadInstance {
    pos: [f32; 2],
    size: [f32; 2],
    color: [f32; 4],
    params: [f32; 4],
    border_color: [f32; 4],
    clip: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ImageInstance {
    pos: [f32; 2],
    size: [f32; 2],
    uv: [f32; 4],
    alpha: f32,
    _pad: [f32; 3],
    clip: [f32; 4],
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

fn quad_instance(quad: Quad) -> Option<QuadInstance> {
    // Skip empty quads: snapping them to a one-pixel minimum made zero-width
    // dividers and collapsed panels visible.
    if !quad.w.is_finite() || !quad.h.is_finite() || quad.w <= 0.0 || quad.h <= 0.0 {
        return None;
    }
    // Axis-aligned rectangles snap to whole pixels so neighbours never leave seams.
    let snapped = quad.rotation == 0.0 && quad.radius <= 0.0 && quad.border <= 0.0;
    let (x, y, w, h) = if snapped {
        let x0 = quad.x.round();
        let y0 = quad.y.round();
        let x1 = (quad.x + quad.w).round().max(x0 + 1.0);
        let y1 = (quad.y + quad.h).round().max(y0 + 1.0);
        (x0, y0, x1 - x0, y1 - y0)
    } else {
        (quad.x, quad.y, quad.w, quad.h)
    };
    Some(QuadInstance {
        pos: [x, y],
        size: [w, h],
        color: linear_color(quad.color),
        params: [quad.radius, quad.border, quad.rotation, 0.0],
        border_color: linear_color(quad.border_color),
        clip: quad.clip,
    })
}

fn quad_instances(quads: &[Quad]) -> Vec<QuadInstance> {
    quads.iter().copied().filter_map(quad_instance).collect()
}

fn clamp_extent(value: u32, max_dimension: u32) -> u32 {
    value.clamp(1, max_dimension.max(1))
}

/// Snap a physical-pixel text metric so hinting and glyph positions stay on
/// the pixel grid instead of blurring across fractional coordinates.
fn snap_px(value: f32) -> f32 {
    if value.is_finite() {
        value.round().max(1.0)
    } else {
        1.0
    }
}

fn snap_coord(value: f32) -> f32 {
    if value.is_finite() {
        value.round()
    } else {
        0.0
    }
}

const UI_FONT_CANDIDATES: &[&str] = &[
    "Inter",
    "Adwaita Sans",
    "Noto Sans",
    "Cantarell",
    "Open Sans",
    "DejaVu Sans",
];

const SYSTEM_MONO_FALLBACKS: &[&str] = &[
    "Noto Sans Mono",
    "DejaVu Sans Mono",
    "Liberation Mono",
    "JetBrains Mono",
    "Adwaita Mono",
    "Hack",
    "Source Code Pro",
];

fn family_installed(font_system: &FontSystem, name: &str, mono: bool) -> bool {
    font_system.db().faces().any(|face| {
        face.families.iter().any(|(family, _)| family == name) && (!mono || face.monospaced)
    })
}

/// Parse `fc-match -s -f '%{family}|%{spacing}\n'` output into candidate
/// family names, in fontconfig preference order. For monospace queries only
/// entries fontconfig marks as monospaced (`spacing == 100`) are accepted.
fn parse_fc_match_families(output: &str, mono: bool) -> Vec<String> {
    let mut out = Vec::new();
    for line in output.lines() {
        let Some((families, spacing)) = line.split_once('|') else {
            continue;
        };
        if mono && spacing.trim() != "100" {
            continue;
        }
        for family in families.split(',') {
            let name = family.trim();
            if !name.is_empty() {
                out.push(name.to_string());
            }
        }
    }
    out
}

/// Ask fontconfig for the preferred installed family matching `pattern`,
/// keeping only families present in the renderer's font database.
fn fc_match_family(pattern: &str, mono: bool, font_system: &FontSystem) -> Option<String> {
    let output = std::process::Command::new("fc-match")
        .args(["-s", "-f", "%{family}|%{spacing}\n", pattern])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    parse_fc_match_families(&stdout, mono)
        .into_iter()
        .find(|name| family_installed(font_system, name, mono))
}

/// Resolve the desktop's monospace font. Fontconfig may alias `monospace` to
/// a proportional font for Persian/Latin coverage, so only genuinely
/// monospaced faces are accepted; if fontconfig is unavailable fall back to a
/// curated list and finally any installed monospaced family.
fn resolve_system_mono_family(font_system: &FontSystem) -> String {
    if let Some(name) = fc_match_family("monospace", true, font_system) {
        return name;
    }
    for name in SYSTEM_MONO_FALLBACKS {
        if family_installed(font_system, name, true) {
            return (*name).to_string();
        }
    }
    let mut families: Vec<String> = font_system
        .db()
        .faces()
        .filter(|face| face.monospaced && !face.post_script_name.contains("Emoji"))
        .flat_map(|face| face.families.iter().map(|(name, _)| name.clone()))
        .collect();
    families.sort();
    families
        .into_iter()
        .next()
        .unwrap_or_else(|| "Noto Sans Mono".to_string())
}

fn pick_installed_ui_font(font_system: &FontSystem) -> String {
    if let Some(name) = fc_match_family("sans-serif", false, font_system) {
        return name;
    }
    UI_FONT_CANDIDATES
        .iter()
        .find(|name| family_installed(font_system, name, false))
        .map(|name| (*name).to_string())
        .unwrap_or_else(|| "DejaVu Sans".to_string())
}

fn glyphon_color(color: [f32; 4]) -> Color {
    // glyphon (ColorMode::Accurate) expects sRGB input and converts itself.
    let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    Color::rgba(
        c(color[0]),
        c(color[1]),
        c(color[2]),
        (color[3].clamp(0.0, 1.0) * 255.0).round() as u8,
    )
}

#[allow(clippy::too_many_arguments)]
fn shape_items(
    font_system: &mut FontSystem,
    shaped: &mut HashMap<ShapedKey, ShapedEntry>,
    frame: u64,
    items: &[TextItem],
    mono_name: &str,
    ui_name: &str,
    mono_installed: bool,
    ui_installed: bool,
) -> Vec<ShapedKey> {
    let mut keys: Vec<ShapedKey> = Vec::with_capacity(items.len());
    for item in items {
        let (family_name, installed) = match item.family {
            FontFamily::Mono => (mono_name, mono_installed),
            FontFamily::Ui => (ui_name, ui_installed),
        };
        let font_size = snap_px(item.font_size);
        let line_height = snap_px(item.line_height.max(font_size));
        let key = ShapedKey {
            family: family_name.to_string(),
            font_size_bits: font_size.to_bits(),
            line_height_bits: line_height.to_bits(),
            width_bits: item.width.map(f32::to_bits),
            spans: item
                .spans
                .iter()
                .map(|span| ShapedSpan {
                    text: span.text.clone(),
                    color_bits: span.color.map(f32::to_bits),
                    bold: span.bold,
                    italic: span.italic,
                })
                .collect(),
        };
        if let Some(entry) = shaped.get_mut(&key) {
            entry.last_used = frame;
        } else {
            let family = pick_family(family_name, installed, item.family == FontFamily::Mono);
            let metrics = Metrics::new(font_size, line_height);
            let mut buffer = Buffer::new(font_system, metrics);
            buffer.set_hinting(Hinting::Enabled);
            buffer.set_wrap(if item.width.is_some() {
                Wrap::WordOrGlyph
            } else {
                Wrap::None
            });
            if let Some(w) = item.width {
                buffer.set_size(Some(w), None);
            } else {
                buffer.set_size(None, None);
            }
            let default_attrs = Attrs::new().family(family).weight(Weight(500));
            let spans: Vec<(&str, Attrs)> = item
                .spans
                .iter()
                .map(|span| {
                    let mut attrs = Attrs::new()
                        .family(family)
                        .weight(Weight(500))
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
            buffer.set_rich_text(spans, &default_attrs, Shaping::Advanced, None);
            buffer.shape_until_scroll(font_system, false);
            shaped.insert(
                key.clone(),
                ShapedEntry {
                    buffer,
                    last_used: frame,
                },
            );
        }
        keys.push(key);
    }
    keys
}

fn build_text_areas<'a>(
    items: &[TextItem],
    keys: &[ShapedKey],
    shaped: &'a HashMap<ShapedKey, ShapedEntry>,
    width: u32,
    height: u32,
) -> Vec<TextArea<'a>> {
    items
        .iter()
        .zip(keys.iter())
        .filter_map(|(item, key)| {
            let entry = shaped.get(key)?;
            let clip = item.clip.unwrap_or((0.0, 0.0, width as f32, height as f32));
            Some(TextArea {
                buffer: &entry.buffer,
                left: snap_coord(item.x),
                top: snap_coord(item.y),
                scale: 1.0,
                bounds: TextBounds {
                    left: clip.0.max(0.0) as i32,
                    top: clip.1.max(0.0) as i32,
                    right: clip.2.min(width as f32).ceil() as i32,
                    bottom: clip.3.min(height as f32).ceil() as i32,
                },
                default_color: Color::rgb(255, 255, 255),
                custom_glyphs: &[],
            })
        })
        .collect()
}

impl Renderer {
    pub fn new(
        device: &Device,
        queue: &Queue,
        surface_format: TextureFormat,
        alpha_mode: CompositeAlphaMode,
    ) -> Self {
        let globals_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("darky globals"),
            size: 32,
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

        let quad_pipeline_layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("darky quad pipeline layout"),
            bind_group_layouts: &[Some(&globals_layout)],
            immediate_size: 0,
        });
        let image_pipeline_layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("darky image pipeline layout"),
            bind_group_layouts: &[Some(&globals_layout), Some(&texture_layout)],
            immediate_size: 0,
        });
        let composite_pipeline_layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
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
                        VertexAttribute {
                            format: VertexFormat::Float32x4,
                            offset: 48,
                            shader_location: 4,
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
                    format: surface_format,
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

        let mut font_system = FontSystem::new();
        // cosmic-text hardcodes Noto Sans Mono / Open Sans after loading fonts;
        // override the generic families with what the desktop actually uses.
        let system_mono = resolve_system_mono_family(&font_system);
        font_system.db_mut().set_monospace_family(system_mono);
        if let Some(system_sans) = fc_match_family("sans-serif", false, &font_system) {
            font_system.db_mut().set_sans_serif_family(system_sans);
        }
        let ui_family = pick_installed_ui_font(&font_system);
        let swash_cache = SwashCache::new();
        let cache = Cache::new(device);
        let viewport = Viewport::new(device, &cache);
        let mut atlas = TextAtlas::new(device, queue, &cache, OFFSCREEN_FORMAT);
        let text_renderer =
            TextRenderer::new(&mut atlas, device, MultisampleState::default(), None);
        let ui_text_renderer =
            TextRenderer::new(&mut atlas, device, MultisampleState::default(), None);
        let overlay_text_renderer =
            TextRenderer::new(&mut atlas, device, MultisampleState::default(), None);
        let top_overlay_text_renderer =
            TextRenderer::new(&mut atlas, device, MultisampleState::default(), None);

        Self {
            surface_is_srgb: surface_format.is_srgb(),
            surface_post_multiplied: alpha_mode == CompositeAlphaMode::PostMultiplied,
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
            ui_text_renderer,
            overlay_text_renderer,
            top_overlay_text_renderer,
            offscreen: None,
            images: HashMap::new(),
            mono_family: "monospace".to_string(),
            ui_family,
            installed_cache: HashMap::new(),
            quad_buffer: GrowBuffer::new(device, "darky quad instances", BufferUsages::VERTEX),
            ui_quad_buffer: GrowBuffer::new(
                device,
                "darky ui quad instances",
                BufferUsages::VERTEX,
            ),
            overlay_buffer: GrowBuffer::new(
                device,
                "darky overlay instances",
                BufferUsages::VERTEX,
            ),
            top_overlay_buffer: GrowBuffer::new(
                device,
                "darky top overlay instances",
                BufferUsages::VERTEX,
            ),
            image_buffer: GrowBuffer::new(device, "darky image instances", BufferUsages::VERTEX),
            below_image_buffer: GrowBuffer::new(
                device,
                "darky background image instances",
                BufferUsages::VERTEX,
            ),
            shaped: HashMap::new(),
            frame: 0,
            viewport_size: (0, 0),
        }
    }

    fn is_installed(&mut self, name: &str) -> bool {
        if let Some(v) = self.installed_cache.get(name) {
            return *v;
        }
        let found = self
            .font_system
            .db()
            .faces()
            .any(|f| f.families.iter().any(|(n, _)| n == name));
        self.installed_cache.insert(name.to_string(), found);
        found
    }

    fn ensure_offscreen(&mut self, device: &Device, width: u32, height: u32) {
        let limit = device.limits().max_texture_dimension_2d.max(1);
        let width = clamp_extent(width, limit);
        let height = clamp_extent(height, limit);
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

    pub fn upload_images(&mut self, device: &Device, queue: &Queue, images: &[(u64, &Image)]) {
        let max_dim = device.limits().max_texture_dimension_2d.max(1);
        for (id, image) in images {
            let needs_upload = match self.images.get(id) {
                Some(existing) => existing.generation != image.generation,
                None => true,
            };
            if !needs_upload || image.width == 0 || image.height == 0 {
                continue;
            }
            if image.width > max_dim || image.height > max_dim {
                continue;
            }
            let expected_len = (image.width as usize)
                .checked_mul(image.height as usize)
                .and_then(|p| p.checked_mul(4));
            if expected_len != Some(image.pixels.len()) {
                continue;
            }
            let texture = device.create_texture(&TextureDescriptor {
                label: Some("darky inline image"),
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
                    generation: image.generation,
                },
            );
        }
        let live: HashSet<u64> = images.iter().map(|(id, _)| *id).collect();
        self.images.retain(|id, _| live.contains(id));
    }

    /// Measure the advance width of a single-line string in physical pixels.
    pub fn measure_text(&mut self, text: &str, family: FontFamily, font_size: f32) -> f32 {
        let mono = self.mono_family.clone();
        let ui = self.ui_family.clone();
        let family_name: &str = match family {
            FontFamily::Mono => &mono,
            FontFamily::Ui => &ui,
        };
        let installed = self.is_installed(family_name);
        let attrs = Attrs::new()
            .family(pick_family(
                family_name,
                installed,
                family == FontFamily::Mono,
            ))
            .weight(Weight(500));
        let font_size = snap_px(font_size);
        let metrics = Metrics::new(font_size, snap_px(font_size * 1.35));
        let mut buffer = Buffer::new(&mut self.font_system, metrics);
        buffer.set_hinting(Hinting::Enabled);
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
        let installed = self.is_installed(mono_family);
        let attrs = Attrs::new()
            .family(pick_family(mono_family, installed, true))
            .weight(Weight(500));
        let font_size = snap_px(font_size);
        let metrics = Metrics::new(font_size, snap_px(font_size * 1.2));
        let mut buffer = Buffer::new(&mut self.font_system, metrics);
        buffer.set_hinting(Hinting::Enabled);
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
        // Terminal cells are snapped to the same integer advance hinted
        // shaping uses so rows shaped as one run stay on the grid.
        (width.round().max(1.0), font_size * 1.2)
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
        images: &[(u64, &Image)],
        _background: [f32; 3],
        opacity: f32,
        corner_radius: f32,
        transparent: bool,
    ) {
        let max_dim = device.limits().max_texture_dimension_2d.max(1);
        let width = clamp_extent(width, max_dim);
        let height = clamp_extent(height, max_dim);
        self.ensure_offscreen(device, width, height);
        self.upload_images(device, queue, images);

        let effective_opacity = if transparent {
            opacity.clamp(0.6, 1.0)
        } else {
            1.0
        };
        let effective_radius = if transparent { corner_radius } else { 0.0 };
        // The composite shader only needs the screen size and corner radius;
        // window opacity is already carried by the alpha of every quad.
        let _ = effective_opacity;
        let globals = globals_uniform(
            width,
            height,
            max_dim,
            effective_radius,
            !self.surface_is_srgb,
            self.surface_post_multiplied,
        );
        queue.write_buffer(&self.globals_buffer, 0, bytemuck::cast_slice(&globals));

        // Derive physical pixel rects for the full screen.
        let _ = &self.quad_layout;

        // Shape only text that changed since the previous frame. The cache
        // key covers everything shaping depends on; position and clip stay
        // in the per-frame TextArea.
        self.frame = self.frame.wrapping_add(1);
        let frame = self.frame;
        if self.shaped.len() > 512 && frame.is_multiple_of(120) {
            self.shaped
                .retain(|_, entry| frame.saturating_sub(entry.last_used) < 60);
        }
        let mono_name = self.mono_family.clone();
        let ui_name = self.ui_family.clone();
        let mono_installed = self.is_installed(&mono_name);
        let ui_installed = self.is_installed(&ui_name);
        let term_keys = shape_items(
            &mut self.font_system,
            &mut self.shaped,
            frame,
            &scene.texts,
            &mono_name,
            &ui_name,
            mono_installed,
            ui_installed,
        );
        let ui_keys = shape_items(
            &mut self.font_system,
            &mut self.shaped,
            frame,
            &scene.ui_texts,
            &mono_name,
            &ui_name,
            mono_installed,
            ui_installed,
        );
        let overlay_keys = shape_items(
            &mut self.font_system,
            &mut self.shaped,
            frame,
            &scene.overlay_texts,
            &mono_name,
            &ui_name,
            mono_installed,
            ui_installed,
        );
        let top_overlay_keys = shape_items(
            &mut self.font_system,
            &mut self.shaped,
            frame,
            &scene.top_overlay_texts,
            &mono_name,
            &ui_name,
            mono_installed,
            ui_installed,
        );
        // Bound the shaping cache immediately during fast bursts of output.
        // Only evict entries from earlier frames so the current frame's text
        // is never dropped before it is drawn.
        if self.shaped.len() > 2048 {
            let mut stale: Vec<(u64, _)> = self
                .shaped
                .iter()
                .filter(|(_, entry)| entry.last_used < frame)
                .map(|(key, entry)| (entry.last_used, key.clone()))
                .collect();
            stale.sort_by_key(|(used, _)| *used);
            let remove_count = self.shaped.len().saturating_sub(2048);
            for (_, key) in stale.into_iter().take(remove_count) {
                self.shaped.remove(&key);
            }
        }

        if self.viewport_size != (width, height) {
            self.viewport.update(queue, Resolution { width, height });
            self.viewport_size = (width, height);
        }

        let has_term_text = !scene.texts.is_empty();
        let term_ready = has_term_text && {
            let areas = build_text_areas(&scene.texts, &term_keys, &self.shaped, width, height);
            match self.text_renderer.prepare(
                device,
                queue,
                &mut self.font_system,
                &mut self.atlas,
                &self.viewport,
                areas,
                &mut self.swash_cache,
            ) {
                Ok(()) => true,
                Err(err) => {
                    eprintln!("darky: text prepare failed: {err:?}");
                    false
                }
            }
        };
        let has_ui_text = !scene.ui_texts.is_empty();
        let ui_ready = has_ui_text && {
            let areas = build_text_areas(&scene.ui_texts, &ui_keys, &self.shaped, width, height);
            match self.ui_text_renderer.prepare(
                device,
                queue,
                &mut self.font_system,
                &mut self.atlas,
                &self.viewport,
                areas,
                &mut self.swash_cache,
            ) {
                Ok(()) => true,
                Err(err) => {
                    eprintln!("darky: ui text prepare failed: {err:?}");
                    false
                }
            }
        };

        let has_overlay_text = !scene.overlay_texts.is_empty();
        let overlay_ready = has_overlay_text && {
            let areas = build_text_areas(
                &scene.overlay_texts,
                &overlay_keys,
                &self.shaped,
                width,
                height,
            );
            match self.overlay_text_renderer.prepare(
                device,
                queue,
                &mut self.font_system,
                &mut self.atlas,
                &self.viewport,
                areas,
                &mut self.swash_cache,
            ) {
                Ok(()) => true,
                Err(err) => {
                    eprintln!("darky: overlay text prepare failed: {err:?}");
                    false
                }
            }
        };

        let has_top_overlay_text = !scene.top_overlay_texts.is_empty();
        let top_overlay_ready = has_top_overlay_text && {
            let areas = build_text_areas(
                &scene.top_overlay_texts,
                &top_overlay_keys,
                &self.shaped,
                width,
                height,
            );
            match self.top_overlay_text_renderer.prepare(
                device,
                queue,
                &mut self.font_system,
                &mut self.atlas,
                &self.viewport,
                areas,
                &mut self.swash_cache,
            ) {
                Ok(()) => true,
                Err(err) => {
                    eprintln!("darky: top overlay text prepare failed: {err:?}");
                    false
                }
            }
        };

        // Reuse the persistent instance buffers; only upload when non-empty.
        let term_quad_instances = quad_instances(&scene.quads);
        let quad_count = term_quad_instances.len() as u32;
        if quad_count > 0 {
            self.quad_buffer
                .write(device, queue, bytemuck::cast_slice(&term_quad_instances));
        }
        let ui_quad_instances = quad_instances(&scene.ui_quads);
        let ui_quad_count = ui_quad_instances.len() as u32;
        if ui_quad_count > 0 {
            self.ui_quad_buffer
                .write(device, queue, bytemuck::cast_slice(&ui_quad_instances));
        }
        let overlay_instances = quad_instances(&scene.overlays);
        let overlay_count = overlay_instances.len() as u32;
        if overlay_count > 0 {
            self.overlay_buffer
                .write(device, queue, bytemuck::cast_slice(&overlay_instances));
        }
        let top_overlay_instances = quad_instances(&scene.top_overlays);
        let top_overlay_count = top_overlay_instances.len() as u32;
        if top_overlay_count > 0 {
            self.top_overlay_buffer.write(
                device,
                queue,
                bytemuck::cast_slice(&top_overlay_instances),
            );
        }

        // Image instances (only those whose texture exists).
        let mut image_instances: Vec<ImageInstance> = Vec::new();
        let mut image_owners: Vec<u64> = Vec::new();
        for draw in &scene.images {
            if !self.images.contains_key(&draw.image_id) {
                continue;
            }
            image_instances.push(ImageInstance {
                pos: [draw.x, draw.y],
                size: [draw.w, draw.h],
                uv: draw.uv,
                alpha: draw.alpha,
                _pad: [0.0; 3],
                clip: draw.clip,
            });
            image_owners.push(draw.image_id);
        }
        let image_count = image_instances.len() as u32;
        if image_count > 0 {
            self.image_buffer
                .write(device, queue, bytemuck::cast_slice(&image_instances));
        }

        // Negative z-index placements: uploaded to their own buffer and
        // drawn before the glyphs.
        let mut below_instances: Vec<ImageInstance> = Vec::new();
        let mut below_owners: Vec<u64> = Vec::new();
        for draw in &scene.images_below {
            if !self.images.contains_key(&draw.image_id) {
                continue;
            }
            below_instances.push(ImageInstance {
                pos: [draw.x, draw.y],
                size: [draw.w, draw.h],
                uv: draw.uv,
                alpha: draw.alpha,
                _pad: [0.0; 3],
                clip: draw.clip,
            });
            below_owners.push(draw.image_id);
        }
        let below_count = below_instances.len() as u32;
        if below_count > 0 {
            self.below_image_buffer
                .write(device, queue, bytemuck::cast_slice(&below_instances));
        }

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
                        // The terminal/topbar quads paint the background with
                        // their own alpha; starting transparent avoids
                        // double-blending it and keeps text fully opaque.
                        load: LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            if quad_count > 0 {
                pass.set_pipeline(&self.quad_pipeline);
                pass.set_bind_group(0, &self.globals_bind_group, &[]);
                pass.set_vertex_buffer(0, self.quad_buffer.slice());
                pass.draw(0..6, 0..quad_count);
            }

            if below_count > 0 {
                pass.set_pipeline(&self.image_pipeline);
                pass.set_bind_group(0, &self.globals_bind_group, &[]);
                pass.set_vertex_buffer(0, self.below_image_buffer.slice());
                for (index, owner) in below_owners.iter().enumerate() {
                    if let Some(gpu_image) = self.images.get(owner) {
                        pass.set_bind_group(1, &gpu_image.bind_group, &[]);
                        pass.draw(0..6, index as u32..index as u32 + 1);
                    }
                }
            }

            if term_ready {
                if let Err(err) = self
                    .text_renderer
                    .render(&self.atlas, &self.viewport, &mut pass)
                {
                    eprintln!("darky: text render failed: {err:?}");
                }
            }

            if image_count > 0 {
                pass.set_pipeline(&self.image_pipeline);
                pass.set_bind_group(0, &self.globals_bind_group, &[]);
                pass.set_vertex_buffer(0, self.image_buffer.slice());
                for (index, owner) in image_owners.iter().enumerate() {
                    if let Some(gpu_image) = self.images.get(owner) {
                        pass.set_bind_group(1, &gpu_image.bind_group, &[]);
                        pass.draw(0..6, index as u32..index as u32 + 1);
                    }
                }
            }
        }

        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("darky ui pass"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &offscreen.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations {
                        load: LoadOp::Load,
                        store: StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });

            if ui_quad_count > 0 {
                pass.set_pipeline(&self.quad_pipeline);
                pass.set_bind_group(0, &self.globals_bind_group, &[]);
                pass.set_vertex_buffer(0, self.ui_quad_buffer.slice());
                pass.draw(0..6, 0..ui_quad_count);
            }

            if ui_ready {
                if let Err(err) =
                    self.ui_text_renderer
                        .render(&self.atlas, &self.viewport, &mut pass)
                {
                    eprintln!("darky: ui text render failed: {err:?}");
                }
            }

            if overlay_count > 0 {
                pass.set_pipeline(&self.quad_pipeline);
                pass.set_bind_group(0, &self.globals_bind_group, &[]);
                pass.set_vertex_buffer(0, self.overlay_buffer.slice());
                pass.draw(0..6, 0..overlay_count);
            }

            if overlay_ready {
                if let Err(err) =
                    self.overlay_text_renderer
                        .render(&self.atlas, &self.viewport, &mut pass)
                {
                    eprintln!("darky: overlay text render failed: {err:?}");
                }
            }

            if top_overlay_count > 0 {
                pass.set_pipeline(&self.quad_pipeline);
                pass.set_bind_group(0, &self.globals_bind_group, &[]);
                pass.set_vertex_buffer(0, self.top_overlay_buffer.slice());
                pass.draw(0..6, 0..top_overlay_count);
            }

            if top_overlay_ready {
                if let Err(err) =
                    self.top_overlay_text_renderer
                        .render(&self.atlas, &self.viewport, &mut pass)
                {
                    eprintln!("darky: top overlay text render failed: {err:?}");
                }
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

    pub fn needs_redraw_on_image_change(&self, images: &[(u64, &Image)]) -> bool {
        images.iter().any(|(id, image)| match self.images.get(id) {
            Some(existing) => existing.generation != image.generation,
            None => true,
        })
    }
}

fn pick_family(name: &str, installed: bool, mono: bool) -> Family<'_> {
    if mono && name.eq_ignore_ascii_case("monospace") {
        return Family::Monospace;
    }
    if installed {
        return Family::Name(name);
    }
    if mono {
        Family::Monospace
    } else {
        Family::SansSerif
    }
}

/// Pick an sRGB surface format when available, otherwise the first supported
/// format. Returns `None` when the compositor reports no formats.
fn pick_surface_format(formats: &[wgpu::TextureFormat]) -> Option<wgpu::TextureFormat> {
    formats
        .iter()
        .copied()
        .find(|f| f.is_srgb())
        .or_else(|| formats.first().copied())
}

/// Prefer vsync (Fifo), falling back to the first reported present mode.
/// Returns `None` when the compositor reports no present modes.
fn pick_present_mode(modes: &[wgpu::PresentMode]) -> Option<wgpu::PresentMode> {
    modes
        .iter()
        .copied()
        .find(|m| *m == wgpu::PresentMode::Fifo)
        .or_else(|| modes.first().copied())
}

/// Pick a surface configuration compatible with a transparent window when the
/// compositor supports it. Returns `None` when the surface has no usable
/// format or present mode (for example while minimized/reconnecting).
pub fn configure_surface(
    surface: &wgpu::Surface,
    adapter: &wgpu::Adapter,
    device: &Device,
    width: u32,
    height: u32,
) -> Option<(SurfaceConfiguration, bool)> {
    let caps = surface.get_capabilities(adapter);
    let format = pick_surface_format(&caps.formats)?;
    let alpha_mode = if caps
        .alpha_modes
        .contains(&CompositeAlphaMode::PreMultiplied)
    {
        CompositeAlphaMode::PreMultiplied
    } else if caps.alpha_modes.contains(&CompositeAlphaMode::Auto) {
        CompositeAlphaMode::Auto
    } else if caps.alpha_modes.contains(&CompositeAlphaMode::Opaque) {
        CompositeAlphaMode::Opaque
    } else {
        CompositeAlphaMode::PostMultiplied
    };
    let transparent = matches!(
        alpha_mode,
        CompositeAlphaMode::PreMultiplied | CompositeAlphaMode::PostMultiplied
    );
    let present_mode = pick_present_mode(&caps.present_modes)?;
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
    Some((config, transparent))
}

fn globals_uniform(
    width: u32,
    height: u32,
    max_dimension: u32,
    radius: f32,
    encode_srgb: bool,
    post_multiplied: bool,
) -> [f32; 8] {
    [
        clamp_extent(width, max_dimension) as f32,
        clamp_extent(height, max_dimension) as f32,
        radius,
        if encode_srgb { 1.0 } else { 0.0 },
        if post_multiplied { 1.0 } else { 0.0 },
        0.0,
        0.0,
        0.0,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn surface_selection_handles_empty_capabilities_without_panicking() {
        assert_eq!(pick_surface_format(&[]), None);
        assert_eq!(pick_present_mode(&[]), None);

        let formats = [
            wgpu::TextureFormat::Bgra8Unorm,
            wgpu::TextureFormat::Rgba8UnormSrgb,
        ];
        assert_eq!(
            pick_surface_format(&formats),
            Some(wgpu::TextureFormat::Rgba8UnormSrgb)
        );
        assert_eq!(
            pick_surface_format(&[wgpu::TextureFormat::Bgra8Unorm]),
            Some(wgpu::TextureFormat::Bgra8Unorm)
        );

        let modes = [wgpu::PresentMode::Immediate, wgpu::PresentMode::Fifo];
        assert_eq!(pick_present_mode(&modes), Some(wgpu::PresentMode::Fifo));
        assert_eq!(
            pick_present_mode(&[wgpu::PresentMode::Immediate]),
            Some(wgpu::PresentMode::Immediate)
        );
    }

    #[test]
    fn text_metrics_snap_to_physical_pixels() {
        assert_eq!(snap_px(13.2), 13.0);
        assert_eq!(snap_px(13.6), 14.0);
        assert_eq!(snap_px(0.1), 1.0);
        assert_eq!(snap_px(f32::NAN), 1.0);
        assert_eq!(snap_coord(14.4), 14.0);
        assert_eq!(snap_coord(14.6), 15.0);
        assert_eq!(snap_coord(f32::NAN), 0.0);
    }

    #[test]
    fn fc_match_parser_skips_proportional_alias_for_monospace() {
        let output = "Vazirmatn|\nNoto Sans Mono|100\nJetBrains Mono NL|100\n";
        assert_eq!(
            parse_fc_match_families(output, true),
            vec!["Noto Sans Mono", "JetBrains Mono NL"]
        );
        assert_eq!(
            parse_fc_match_families(output, false),
            vec!["Vazirmatn", "Noto Sans Mono", "JetBrains Mono NL"]
        );
        assert!(parse_fc_match_families("", true).is_empty());
        assert_eq!(
            parse_fc_match_families("Noto Sans Hebrew,Noto Sans Hebrew Light|\n", false),
            vec!["Noto Sans Hebrew", "Noto Sans Hebrew Light"]
        );
    }

    #[test]
    fn ui_font_candidates_are_ordered_by_preference() {
        assert_eq!(UI_FONT_CANDIDATES[0], "Inter");
        assert!(UI_FONT_CANDIDATES.contains(&"Adwaita Sans"));
        assert!(UI_FONT_CANDIDATES.contains(&"Noto Sans"));
    }

    #[test]
    fn globals_uniform_matches_shader_layout() {
        let globals = globals_uniform(980, 620, 8192, 12.0, false, false);
        assert_eq!(globals, [980.0, 620.0, 12.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        assert!(globals[2] > 0.0);
        let encode = globals_uniform(980, 620, 8192, 12.0, true, false);
        assert_eq!(encode[3], 1.0);
        assert_eq!(encode[4], 0.0);
        let post = globals_uniform(980, 620, 8192, 12.0, false, true);
        assert_eq!(post[3], 0.0);
        assert_eq!(post[4], 1.0);
        // WGSL uniform layout pads this struct to 32 bytes.
        assert_eq!(std::mem::size_of::<[f32; 8]>(), 32);
    }

    #[test]
    fn rotated_quads_keep_rotation_and_skip_pixel_snap() {
        let angle = std::f32::consts::FRAC_PI_4;
        let quad = Quad::rect(1.2, 2.3, 10.0, 1.5, [1.0; 4])
            .rounded(0.75)
            .rotated(angle);
        let instance = quad_instance(quad).expect("visible quad");
        assert_eq!(instance.pos, [1.2, 2.3]);
        assert_eq!(instance.size, [10.0, 1.5]);
        assert_eq!(instance.params[2], angle);
    }
    #[test]
    fn width_wrapped_text_uses_word_or_glyph_wrapping() {
        let mut font_system = FontSystem::new();
        let mut shaped = HashMap::new();
        let item = TextItem {
            x: 0.0,
            y: 0.0,
            font_size: 14.0,
            line_height: 18.0,
            family: FontFamily::Ui,
            spans: vec![crate::scene::TextSpan::new(
                "hello world wrapping test text",
                [1.0; 4],
            )],
            width: Some(40.0),
            clip: None,
        };
        let keys = shape_items(
            &mut font_system,
            &mut shaped,
            1,
            &[item],
            "monospace",
            "sans-serif",
            true,
            true,
        );
        let entry = shaped.get(&keys[0]).expect("shaped entry");
        let lines = entry.buffer.layout_runs().count();
        assert!(
            lines > 1,
            "width-limited text should wrap, got {lines} line(s)"
        );

        // Without a width the same text stays on a single line.
        let mut shaped = HashMap::new();
        let item = TextItem {
            width: None,
            ..TextItem::single(0.0, 0.0, 14.0, [1.0; 4], FontFamily::Ui, "hello world")
        };
        let keys = shape_items(
            &mut font_system,
            &mut shaped,
            1,
            &[item],
            "monospace",
            "sans-serif",
            true,
            true,
        );
        let entry = shaped.get(&keys[0]).expect("shaped entry");
        assert_eq!(entry.buffer.layout_runs().count(), 1);
    }
    #[test]
    fn zero_sized_quads_are_skipped() {
        let hidden = [
            Quad::rect(10.0, 10.0, 0.0, 4.0, [1.0; 4]),
            Quad::rect(10.0, 10.0, 4.0, 0.0, [1.0; 4]),
            Quad::rect(10.0, 10.0, -2.0, 4.0, [1.0; 4]),
        ];
        for quad in hidden {
            assert!(quad_instance(quad).is_none());
        }
        let visible = Quad::rect(10.0, 10.0, 0.25, 0.25, [1.0; 4]);
        assert!(quad_instance(visible).is_some());
        assert_eq!(quad_instances(&hidden).len(), 0);
    }

    #[test]
    fn globals_and_viewport_dimensions_are_clamped() {
        let limit = 16384;
        assert_eq!(clamp_extent(0, limit), 1);
        assert_eq!(clamp_extent(1920, limit), 1920);
        assert_eq!(clamp_extent(100_000, limit), limit);
        let globals = globals_uniform(100_000, 0, limit, 8.0, false, false);
        assert_eq!(globals[0], limit as f32);
        assert_eq!(globals[1], 1.0);
    }
}
