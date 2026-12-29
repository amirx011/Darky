//! Native GPU terminal renderer for Darky, built on wgpu + glyphon.

#![forbid(unsafe_code)]

pub mod renderer;
pub mod scene;
pub mod shaders;
pub mod theme;

pub use renderer::{configure_surface, Renderer};
pub use scene::{FontFamily, ImageDraw, Quad, Scene, TextItem, TextSpan};
pub use theme::{hex_to_rgb, presets, rgba, Config, LookDef, PresetFile, ThemeDef};
