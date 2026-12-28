//! Per-frame draw list consumed by the GPU renderer.

#[derive(Clone, Copy, Debug, Default)]
pub struct Quad {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub color: [f32; 4],
    pub radius: f32,
    pub border: f32,
    pub border_color: [f32; 4],
    /// Clockwise rotation in radians around the quad centre.
    pub rotation: f32,
    /// Clip rectangle `(left, top, right, bottom)` in physical pixels.
    pub clip: [f32; 4],
}

impl Quad {
    pub fn rect(x: f32, y: f32, w: f32, h: f32, color: [f32; 4]) -> Self {
        Self {
            x,
            y,
            w,
            h,
            color,
            radius: 0.0,
            border: 0.0,
            border_color: [0.0; 4],
            rotation: 0.0,
            clip: [-16_777_216.0, -16_777_216.0, 16_777_216.0, 16_777_216.0],
        }
    }

    pub fn clipped(mut self, clip: (f32, f32, f32, f32)) -> Self {
        self.clip = [clip.0, clip.1, clip.2, clip.3];
        self
    }

    pub fn rounded(mut self, radius: f32) -> Self {
        self.radius = radius;
        self
    }

    pub fn bordered(mut self, width: f32, color: [f32; 4]) -> Self {
        self.border = width;
        self.border_color = color;
        self
    }

    pub fn rotated(mut self, radians: f32) -> Self {
        self.rotation = radians;
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FontFamily {
    Mono,
    Ui,
}

#[derive(Clone, Debug)]
pub struct TextSpan {
    pub text: String,
    pub color: [f32; 4],
    pub bold: bool,
    pub italic: bool,
}

impl TextSpan {
    pub fn new(text: impl Into<String>, color: [f32; 4]) -> Self {
        Self {
            text: text.into(),
            color,
            bold: false,
            italic: false,
        }
    }

    pub fn bold(mut self) -> Self {
        self.bold = true;
        self
    }

    pub fn italic(mut self) -> Self {
        self.italic = true;
        self
    }
}

#[derive(Clone, Debug)]
pub struct TextItem {
    pub x: f32,
    pub y: f32,
    pub font_size: f32,
    pub line_height: f32,
    pub family: FontFamily,
    pub spans: Vec<TextSpan>,
    /// Optional wrapping width; `None` disables wrapping (single line).
    pub width: Option<f32>,
    /// Clip rectangle `(left, top, right, bottom)` in physical pixels.
    pub clip: Option<(f32, f32, f32, f32)>,
}

impl TextItem {
    pub fn single(
        x: f32,
        y: f32,
        font_size: f32,
        color: [f32; 4],
        family: FontFamily,
        text: impl Into<String>,
    ) -> Self {
        Self {
            x,
            y,
            font_size,
            line_height: font_size * 1.35,
            family,
            spans: vec![TextSpan::new(text, color)],
            width: None,
            clip: None,
        }
    }

    pub fn clipped(mut self, clip: (f32, f32, f32, f32)) -> Self {
        self.clip = Some(clip);
        self
    }

    pub fn line_height(mut self, line_height: f32) -> Self {
        self.line_height = line_height;
        self
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ImageDraw {
    pub image_id: u64,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Normalised source rectangle `(u0, v0, u1, v1)`.
    pub uv: [f32; 4],
    pub alpha: f32,
    /// Screen-space clip rectangle `(x0, y0, x1, y1)`.
    pub clip: [f32; 4],
}

#[derive(Default)]
pub struct Scene {
    /// Quads drawn underneath text and images.
    pub quads: Vec<Quad>,
    /// Text items positioned in physical pixels.
    pub texts: Vec<TextItem>,
    /// Inline graphics placements drawn in front of text.
    pub images: Vec<ImageDraw>,
    /// Inline graphics placements with a negative z-index (behind text).
    pub images_below: Vec<ImageDraw>,
    /// Chrome quads drawn above terminal text but beneath UI text/overlays.
    pub ui_quads: Vec<Quad>,
    /// Chrome text drawn above terminal text and `ui_quads`.
    pub ui_texts: Vec<TextItem>,
    /// Quads drawn above everything (window borders, dropdowns, modals).
    pub overlays: Vec<Quad>,
    /// Text drawn above `overlays` (dropdown labels, modal copy).
    pub overlay_texts: Vec<TextItem>,
    /// Tooltip and toast backgrounds drawn above all lower overlay text.
    pub top_overlays: Vec<Quad>,
    /// Tooltip and toast text drawn above `top_overlays`.
    pub top_overlay_texts: Vec<TextItem>,
}

impl Scene {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.quads.clear();
        self.texts.clear();
        self.images.clear();
        self.images_below.clear();
        self.ui_quads.clear();
        self.ui_texts.clear();
        self.overlays.clear();
        self.overlay_texts.clear();
        self.top_overlays.clear();
        self.top_overlay_texts.clear();
    }

    pub fn quad(&mut self, quad: Quad) {
        self.quads.push(quad);
    }

    pub fn overlay(&mut self, quad: Quad) {
        self.overlays.push(quad);
    }

    pub fn ui_quad(&mut self, quad: Quad) {
        self.ui_quads.push(quad);
    }

    pub fn text(&mut self, item: TextItem) {
        self.texts.push(item);
    }

    pub fn ui_text(&mut self, item: TextItem) {
        self.ui_texts.push(item);
    }

    pub fn overlay_text(&mut self, item: TextItem) {
        self.overlay_texts.push(item);
    }

    pub fn top_overlay(&mut self, quad: Quad) {
        self.top_overlays.push(quad);
    }

    pub fn top_overlay_text(&mut self, item: TextItem) {
        self.top_overlay_texts.push(item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quad_default_clip_is_finite() {
        let quad = Quad::rect(1.0, 2.0, 3.0, 4.0, [1.0; 4]);
        assert!(quad.clip.iter().all(|v| v.is_finite()));
    }
}
