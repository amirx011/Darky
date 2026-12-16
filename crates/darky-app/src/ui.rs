//! Scene construction for the native Darky UI and terminal viewport.

use crate::i18n::{fmt_percent, fmt_px, fmt_ratio, look_label, messages, theme_label, Lang};
use crate::{Selection, TabInfo};
use darky_render::{
    hex_to_rgb, rgba, Config, FontFamily, ImageDraw, PresetFile, Quad, Renderer, Scene, TextItem,
    TextSpan, ThemeDef,
};
use darky_term::{Color, CursorShape, Terminal};
use std::collections::HashMap;

pub const LOGO_SMALL_ID: u32 = 0xFFFF_FFE0;
pub const LOGO_BIG_ID: u32 = 0xFFFF_FFE1;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn center_x(&self) -> f32 {
        self.x + self.w * 0.5
    }
    pub fn center_y(&self) -> f32 {
        self.y + self.h * 0.5
    }
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.right() && py >= self.y && py <= self.bottom()
    }
    pub fn intersects(&self, other: &Rect) -> bool {
        self.x < other.right()
            && self.right() > other.x
            && self.y < other.bottom()
            && self.bottom() > other.y
    }
    pub fn intersect(&self, other: &Rect) -> Option<Rect> {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        let r = self.right().min(other.right());
        let b = self.bottom().min(other.bottom());
        if r > x && b > y {
            Some(Rect::new(x, y, r - x, b - y))
        } else {
            None
        }
    }
    pub fn tuple(&self) -> (f32, f32, f32, f32) {
        (self.x, self.y, self.right(), self.bottom())
    }
    pub fn inset(&self, dx: f32, dy: f32) -> Rect {
        Rect::new(
            self.x + dx,
            self.y + dy,
            self.w - 2.0 * dx,
            self.h - 2.0 * dy,
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SliderKind {
    Opacity,
    FontSize,
    LineHeight,
    Padding,
}

impl SliderKind {
    pub fn range(self) -> (f32, f32) {
        match self {
            SliderKind::Opacity => (0.6, 1.0),
            SliderKind::FontSize => (10.0, 22.0),
            SliderKind::LineHeight => (1.0, 1.6),
            SliderKind::Padding => (0.0, 28.0),
        }
    }
}

#[derive(Clone, Debug)]
pub enum HitAction {
    NewTab,
    CloseTab(usize),
    SelectTab(usize),
    SettingsToggle,
    SettingsClose,
    WinMin,
    WinMax,
    WinClose,
    Theme(String),
    Look(String),
    Slider(SliderKind),
    CursorStyle(String),
    CursorBlink,
    CloseOnExit,
    FontFamily,
    ShellInput,
    Reset,
    PaletteItem(usize),
    PasteConfirm,
    PasteCancel,
    SearchBar,
    SearchCase,
    SearchRegex,
}

#[derive(Clone, Debug)]
pub struct HitBox {
    pub rect: Rect,
    pub action: HitAction,
    pub clip: Option<Rect>,
}

#[derive(Clone, Copy, Debug)]
pub struct GridGeom {
    pub origin_x: f32,
    pub origin_y: f32,
    pub cell_w: f32,
    pub cell_h: f32,
    pub cols: usize,
    pub rows: usize,
    pub clip: Rect,
}

#[derive(Default)]
pub struct UiState {
    pub settings_open: bool,
    pub settings_scroll: f32,
    pub max_settings_scroll: f32,
    pub shell_focus: bool,
    pub shell_buf: String,
    pub hits: Vec<HitBox>,
    pub hover: Option<(f32, f32)>,
    pub drag_slider: Option<SliderKind>,
    pub grid: Option<GridGeom>,
    pub panel_rect: Option<Rect>,
    pub term_rect: Option<Rect>,
    pub topbar_rect: Option<Rect>,
    pub hover_tab: Option<usize>,
    pub tooltip_rect: Option<Rect>,
    pub tooltip_text: Option<(String, Rect)>,
    pub tooltip_above: bool,
    pub preedit: String,
}

impl UiState {
    pub fn hit_at(&self, x: f32, y: f32) -> Option<&HitBox> {
        self.hits
            .iter()
            .rev()
            .find(|hit| hit.rect.contains(x, y) && hit.clip.is_none_or(|clip| clip.contains(x, y)))
    }
}

#[derive(Default)]
pub struct MeasureCache {
    widths: HashMap<(String, u8, String, i32), f32>,
}

const MAX_MEASURE_CACHE: usize = 4096;

impl MeasureCache {
    pub fn width(
        &mut self,
        renderer: &mut Renderer,
        text: &str,
        family: FontFamily,
        size: f32,
    ) -> f32 {
        let (fam, font_name) = match family {
            FontFamily::Mono => (1u8, renderer.mono_family.clone()),
            FontFamily::Ui => (0u8, renderer.ui_family.clone()),
        };
        let key = (
            text.to_string(),
            fam,
            font_name,
            (size * 10.0).round() as i32,
        );
        if let Some(w) = self.widths.get(&key) {
            return *w;
        }
        let w = renderer.measure_text(text, family, size);
        if self.widths.len() >= MAX_MEASURE_CACHE {
            self.widths.clear();
        }
        self.widths.insert(key, w);
        w
    }
}

pub struct Layout {
    pub scale: f32,
    pub width: f32,
    pub height: f32,
    pub topbar_h: f32,
    pub settings_overlay: bool,
    pub panel: Option<Rect>,
    pub term: Rect,
    pub font_px: f32,
    pub pad: f32,
    pub cell_w: f32,
    pub cell_h: f32,
    pub rtl: bool,
    pub corner_radius: f32,
    pub bg_alpha: f32,
}

fn panel_and_term_rects(
    width: f32,
    height: f32,
    scale: f32,
    settings_open: bool,
    rtl: bool,
) -> (bool, Option<Rect>, Rect) {
    let topbar_h = 44.0 * scale;
    let settings_w = (340.0 * scale).min(width * 0.92);
    let settings_overlay = width < 760.0 * scale;
    let panel = if settings_open {
        let x = if rtl { 0.0 } else { width - settings_w };
        Some(Rect::new(x, topbar_h, settings_w, height - topbar_h))
    } else {
        None
    };
    let term_w = if settings_open && !settings_overlay {
        width - settings_w
    } else {
        width
    };
    let term_x = if rtl && settings_open && !settings_overlay {
        settings_w
    } else {
        0.0
    };
    let term = Rect::new(term_x, topbar_h, term_w, (height - topbar_h).max(1.0));
    (settings_overlay, panel, term)
}

/// Snap the layout font size and cell height to physical pixels so glyphs
/// and cell backgrounds share one crisp grid at every DPI scale.
fn snapped_layout_metrics(font_size: f32, scale: f32, line_height: f32) -> (f32, f32) {
    let font_px = (font_size * scale).round().max(6.0);
    let cell_h = (font_px * line_height).round().max(font_px);
    (font_px, cell_h)
}

pub fn compute_layout(
    renderer: &mut Renderer,
    width: f32,
    height: f32,
    scale: f32,
    config: &Config,
    settings_open: bool,
    rtl: bool,
) -> Layout {
    let topbar_h = 44.0 * scale;
    let (font_px, cell_h) = snapped_layout_metrics(config.font_size, scale, config.line_height);
    let probe = renderer.measure_text("M", FontFamily::Mono, font_px);
    let cell_w = if probe.is_finite() && probe > 0.0 {
        probe.ceil()
    } else {
        font_px * 0.6
    };
    let pad = config.padding * scale;
    let (settings_overlay, panel, term) =
        panel_and_term_rects(width, height, scale, settings_open, rtl);
    Layout {
        scale,
        width,
        height,
        topbar_h,
        settings_overlay,
        panel,
        term,
        font_px,
        pad,
        cell_w,
        cell_h,
        rtl,
        corner_radius: 12.0 * scale,
        bg_alpha: 1.0,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Start,
    Center,
    End,
}

fn rgb_f32(rgb: [u8; 3]) -> [f32; 3] {
    [
        rgb[0] as f32 / 255.0,
        rgb[1] as f32 / 255.0,
        rgb[2] as f32 / 255.0,
    ]
}

pub fn mix_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        (a[0] as f32 + (b[0] as f32 - a[0] as f32) * t).round() as u8,
        (a[1] as f32 + (b[1] as f32 - a[1] as f32) * t).round() as u8,
        (a[2] as f32 + (b[2] as f32 - a[2] as f32) * t).round() as u8,
    ]
}

fn col(rgb: [u8; 3], alpha: f32) -> [f32; 4] {
    let c = rgb_f32(rgb);
    [c[0], c[1], c[2], alpha]
}

#[derive(Clone, Copy)]
struct Colors {
    bg: [u8; 3],
    fg: [u8; 3],
    accent: [u8; 3],
    light: bool,
    panel_bg: [u8; 3],
    border: [f32; 4],
    control_bg: [f32; 4],
    control_bg_hover: [f32; 4],
    control_border: [f32; 4],
    input_bg: [f32; 4],
    track: [f32; 4],
    muted: [f32; 4],
    accent_bg: [f32; 4],
    window_border: [f32; 4],
}

impl Colors {
    fn new(theme: &ThemeDef) -> Self {
        let bg = hex_to_rgb(&theme.background);
        let fg = hex_to_rgb(&theme.foreground);
        let accent = hex_to_rgb(&theme.accent);
        let light = theme.light;
        let panel_bg = if light {
            mix_rgb(bg, [0, 0, 0], 0.045)
        } else {
            mix_rgb(bg, [0, 0, 0], 0.18)
        };
        Self {
            bg,
            fg,
            accent,
            light,
            panel_bg,
            border: if light {
                col([0, 0, 0], 0.10)
            } else {
                col([255, 255, 255], 0.10)
            },
            control_bg: if light {
                col([0, 0, 0], 0.045)
            } else {
                col([255, 255, 255], 0.04)
            },
            control_bg_hover: if light {
                col([0, 0, 0], 0.08)
            } else {
                col([255, 255, 255], 0.075)
            },
            control_border: if light {
                col([0, 0, 0], 0.13)
            } else {
                col([255, 255, 255], 0.11)
            },
            input_bg: if light {
                col([255, 255, 255], 0.55)
            } else {
                col([0, 0, 0], 0.28)
            },
            track: if light {
                col([0, 0, 0], 0.15)
            } else {
                col([255, 255, 255], 0.16)
            },
            muted: col(fg, 0.64),
            accent_bg: col(accent, 0.14),
            window_border: if light {
                col([0, 0, 0], 0.14)
            } else {
                col([255, 255, 255], 0.14)
            },
        }
    }
}

pub struct SplashInfo {
    pub logo: Rect,
    pub alpha: f32,
}

/// How a terminal run is shaped. ASCII cells are monospace and can share one
/// buffer; other glyphs are pinned to the cells they own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RunKind {
    Ascii,
    Cell,
    Rtl,
}

struct TermRun {
    start: usize,
    end: usize,
    kind: RunKind,
    text: String,
    color: [f32; 4],
    bold: bool,
    italic: bool,
}

/// Arabic, Hebrew, Syriac, Thaana, NKo and the Arabic presentation forms.
fn is_rtl_char(ch: char) -> bool {
    matches!(ch as u32,
        0x0590..=0x08FF
        | 0xFB1D..=0xFDFF
        | 0xFE70..=0xFEFF
        | 0x10800..=0x10FFF
        | 0x1E800..=0x1EFFF)
}

#[derive(Clone, Copy, Debug)]
pub struct SearchMatch {
    pub abs_row: u64,
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Copy)]
pub struct PaneView<'a> {
    pub tab_id: usize,
    pub term: &'a Terminal,
    pub rect: Rect,
    pub selection: Option<Selection>,
    pub focused: bool,
}

#[derive(Clone, Debug)]
pub struct SplitHandleUi {
    pub path: Vec<bool>,
    pub columns: bool,
    pub area: Rect,
    pub rect: Rect,
}

pub struct SearchOverlay {
    pub query: String,
    pub case_sensitive: bool,
    pub regex: bool,
    pub count: usize,
    pub current: usize,
}

pub struct PaletteOverlay {
    pub query: String,
    pub items: Vec<String>,
    pub selected: usize,
}

pub struct FrameOverlays<'a> {
    pub search: Option<SearchOverlay>,
    pub palette: Option<PaletteOverlay>,
    pub paste_confirm: bool,
    pub search_matches: &'a [SearchMatch],
    pub search_current: Option<usize>,
    pub split_handles: &'a [SplitHandleUi],
}

pub struct FrameBuilder<'a> {
    pub renderer: &'a mut Renderer,
    pub scene: &'a mut Scene,
    pub measure: &'a mut MeasureCache,
    pub layout: Layout,
    pub lang: Lang,
    pub config: &'a Config,
    pub presets: &'a PresetFile,
    pub theme: &'a ThemeDef,
    pub ui: &'a mut UiState,
    pub tabs: &'a [TabInfo<'a>],
    pub active: usize,
    pub panes: &'a [PaneView<'a>],
    pub blink_on: bool,
    pub splash: Option<SplashInfo>,
    pub overlays: FrameOverlays<'a>,
    colors: Colors,
    new_hits: Vec<HitBox>,
    quad_clip: Option<Rect>,
    ui_layer: bool,
}

impl<'a> FrameBuilder<'a> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        renderer: &'a mut Renderer,
        scene: &'a mut Scene,
        measure: &'a mut MeasureCache,
        layout: Layout,
        lang: Lang,
        config: &'a Config,
        presets: &'a PresetFile,
        theme: &'a ThemeDef,
        ui: &'a mut UiState,
        tabs: &'a [TabInfo<'a>],
        active: usize,
        panes: &'a [PaneView<'a>],
        blink_on: bool,
        splash: Option<SplashInfo>,
        overlays: FrameOverlays<'a>,
    ) -> Self {
        let colors = Colors::new(theme);
        Self {
            renderer,
            scene,
            measure,
            layout,
            lang,
            config,
            presets,
            theme,
            ui,
            tabs,
            active,
            panes,
            blink_on,
            splash,
            overlays,
            colors,
            new_hits: Vec::new(),
            quad_clip: None,
            ui_layer: false,
        }
    }

    fn s(&self) -> f32 {
        self.layout.scale
    }

    fn msg(&self) -> &'static crate::i18n::Msg {
        messages(self.lang)
    }

    fn measure_w(&mut self, text: &str, family: FontFamily, size: f32) -> f32 {
        self.measure.width(self.renderer, text, family, size)
    }

    fn elide(&mut self, text: &str, family: FontFamily, size: f32, max_w: f32) -> String {
        if max_w <= 0.0 {
            return String::new();
        }
        if self.measure_w(text, family, size) <= max_w {
            return text.to_string();
        }
        let mut out = String::new();
        for ch in text.chars() {
            let mut candidate = out.clone();
            candidate.push(ch);
            candidate.push('…');
            if self.measure_w(&candidate, family, size) > max_w {
                break;
            }
            out.push(ch);
        }
        out.push('…');
        out
    }

    fn hovered(&self, rect: &Rect) -> bool {
        self.ui.hover.is_some_and(|(x, y)| rect.contains(x, y))
    }

    fn push_quad(&mut self, mut quad: Quad) {
        if let Some(clip) = self.quad_clip {
            if quad.y + quad.h < clip.y
                || quad.y > clip.bottom()
                || quad.x + quad.w < clip.x
                || quad.x > clip.right()
            {
                return;
            }
            quad = quad.clipped(clip.tuple());
        }
        if self.ui_layer {
            self.scene.ui_quad(quad);
        } else {
            self.scene.quad(quad);
        }
    }

    fn quad(&mut self, x: f32, y: f32, w: f32, h: f32, color: [f32; 4]) {
        self.push_quad(Quad::rect(x, y, w, h, color));
    }

    fn rounded(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: [f32; 4]) {
        self.push_quad(Quad::rect(x, y, w, h, color).rounded(radius));
    }

    #[allow(clippy::too_many_arguments)]
    fn bordered(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        color: [f32; 4],
        border: f32,
        border_color: [f32; 4],
    ) {
        self.push_quad(
            Quad::rect(x, y, w, h, color)
                .rounded(radius)
                .bordered(border, border_color),
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn text(
        &mut self,
        x: f32,
        y: f32,
        font_size: f32,
        color: [f32; 4],
        family: FontFamily,
        text: &str,
        bold: bool,
        clip: Option<(f32, f32, f32, f32)>,
    ) {
        if text.is_empty() {
            return;
        }
        let line_height = font_size * 1.35;
        let item = TextItem {
            x,
            y,
            font_size,
            line_height,
            family,
            spans: vec![TextSpan {
                text: text.to_string(),
                color,
                bold,
                italic: false,
            }],
            width: None,
            clip,
        };
        if self.ui_layer {
            self.scene.ui_text(item);
        } else {
            self.scene.text(item);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn text_aligned(
        &mut self,
        rect: Rect,
        text: &str,
        font_size: f32,
        color: [f32; 4],
        family: FontFamily,
        bold: bool,
        align: Align,
        clip: Option<(f32, f32, f32, f32)>,
    ) -> f32 {
        let w = self.measure_w(text, family, font_size);
        let x = match align {
            Align::Start => rect.x,
            Align::Center => rect.x + (rect.w - w) * 0.5,
            Align::End => rect.right() - w,
        };
        let line_h = font_size * 1.35;
        let y = rect.y + (rect.h - line_h) * 0.5;
        self.text(x, y, font_size, color, family, text, bold, clip);
        w
    }

    fn register(&mut self, mut rect: Rect, action: HitAction, clip: Option<Rect>) {
        if let Some(c) = clip {
            let y0 = rect.y.max(c.y);
            let y1 = rect.bottom().min(c.bottom());
            let x0 = rect.x.max(c.x);
            let x1 = rect.right().min(c.right());
            if y1 - y0 < 1.0 || x1 - x0 < 1.0 {
                return;
            }
            rect = Rect::new(x0, y0, x1 - x0, y1 - y0);
        }
        self.new_hits.push(HitBox { rect, action, clip });
    }

    pub fn build(mut self) {
        let full = Rect::new(0.0, 0.0, self.layout.width, self.layout.height);
        self.ui.hits.clear();
        self.ui.panel_rect = None;
        self.ui.term_rect = None;
        self.ui.tooltip_rect = None;
        self.ui.grid = None;

        if let Some(splash) = &self.splash {
            let info = SplashInfo {
                logo: splash.logo,
                alpha: splash.alpha,
            };
            self.draw_splash(full, &info);
            self.ui.hits = std::mem::take(&mut self.new_hits);
            return;
        }

        self.ui_layer = false;
        self.draw_topbar();
        let term_rect = self.layout.term;
        let c_bg = self.colors.bg;
        self.quad(
            term_rect.x,
            term_rect.y,
            term_rect.w,
            term_rect.h,
            col(c_bg, self.layout.bg_alpha),
        );
        let panes = self.panes;
        for pane in panes.iter().filter(|pane| !pane.focused) {
            self.draw_terminal(pane.tab_id, pane.rect, pane.term, pane.selection, false);
        }
        for pane in panes.iter().filter(|pane| pane.focused) {
            self.draw_terminal(pane.tab_id, pane.rect, pane.term, pane.selection, true);
        }
        self.ui_layer = true;
        self.draw_split_handles();
        if let Some(panel) = self.layout.panel {
            self.draw_settings(panel);
        }
        if self.overlays.search.is_some() {
            self.draw_search_bar();
        }
        if self.overlays.palette.is_some() {
            self.draw_palette();
        }
        if self.overlays.paste_confirm {
            self.draw_paste_modal();
        }
        self.draw_tooltip();
        self.ui_layer = false;
        // Rounded window outline.
        let border_w = 1.0 * self.s();
        let radius = self.layout.corner_radius;
        self.scene.overlay(
            Quad::rect(0.0, 0.0, self.layout.width, self.layout.height, [0.0; 4])
                .rounded(radius)
                .bordered(border_w, self.colors.window_border),
        );
        self.ui.hits = std::mem::take(&mut self.new_hits);
    }

    fn draw_splash(&mut self, full: Rect, info: &SplashInfo) {
        let s = self.s();
        let c = self.colors;
        let bg = col(c.bg, info.alpha);
        self.quad(full.x, full.y, full.w, full.h, bg);
        // Soft accent halo behind the logo.
        let halo_w = 340.0 * s;
        let halo_h = 340.0 * s;
        let halo_x = full.center_x() - halo_w * 0.5;
        let halo_y = full.center_y() - 190.0 * s - halo_h * 0.35;
        self.push_quad(
            Quad::rect(
                halo_x,
                halo_y,
                halo_w,
                halo_h,
                col(c.accent, 0.05 * info.alpha),
            )
            .rounded(170.0 * s),
        );
        let logo = info.logo;
        self.scene.images.push(ImageDraw {
            image_id: LOGO_BIG_ID as u64,
            x: logo.x,
            y: logo.y,
            w: logo.w,
            h: logo.h,
            uv: [0.0, 0.0, 1.0, 1.0],
            alpha: info.alpha,
            clip: [0.0, 0.0, self.layout.width, self.layout.height],
        });
        let title = "Darky";
        let title_size = 28.0 * s;
        let title_w = self.measure_w(title, FontFamily::Ui, title_size);
        let title_y = logo.bottom() + 14.0 * s;
        self.text(
            full.center_x() - title_w * 0.5,
            title_y,
            title_size,
            col(c.fg, info.alpha),
            FontFamily::Ui,
            title,
            true,
            None,
        );
        let tag = self.msg().splash_tagline;
        let tag_size = 12.0 * s;
        let tag_w = self.measure_w(tag, FontFamily::Ui, tag_size);
        self.text(
            full.center_x() - tag_w * 0.5,
            title_y + 42.0 * s,
            tag_size,
            col(c.fg, 0.64 * info.alpha),
            FontFamily::Ui,
            tag,
            false,
            None,
        );
    }

    fn draw_topbar(&mut self) {
        let s = self.s();
        let w = self.layout.width;
        let h = self.layout.topbar_h;
        let c = self.colors;
        let top_bg = if c.light {
            mix_rgb(c.bg, [255, 255, 255], 0.35)
        } else {
            mix_rgb(c.bg, [255, 255, 255], 0.055)
        };
        self.ui.topbar_rect = Some(Rect::new(0.0, 0.0, w, h));
        self.quad(0.0, 0.0, w, h, col(top_bg, self.layout.bg_alpha));
        self.quad(0.0, h - 1.0 * s, w, 1.0 * s, c.control_border);

        let rtl = self.layout.rtl;
        let margin = 10.0 * s;
        let brand_font = 13.5 * s;
        let brand_text_w = self.measure_w("Darky", FontFamily::Ui, brand_font);
        let logo_sz = 22.0 * s;
        let brand_w = logo_sz + 7.0 * s + brand_text_w + 6.0 * s;
        let ctrl_w = 30.0 * s;
        let ctrl_h = 28.0 * s;
        let controls_w = ctrl_w * 3.0 + 2.0 * s;
        let icon_btn = 28.0 * s;

        let brand_x = if rtl { w - margin - brand_w } else { margin };
        let brand_rect = Rect::new(brand_x, 0.0, brand_w, h);
        let brand_y = (h - logo_sz) * 0.5;
        self.scene.images.push(ImageDraw {
            image_id: LOGO_SMALL_ID as u64,
            x: brand_x + 2.0 * s,
            y: brand_y,
            w: logo_sz,
            h: logo_sz,
            uv: [0.0, 0.0, 1.0, 1.0],
            alpha: 1.0,
            clip: [0.0, 0.0, self.layout.width, self.layout.height],
        });
        let btxt_x = brand_x + 2.0 * s + logo_sz + 7.0 * s;
        let btxt_y = (h - brand_font * 1.35) * 0.5;
        self.text(
            btxt_x,
            btxt_y,
            brand_font,
            col(self.colors.fg, 0.95),
            FontFamily::Ui,
            "Darky",
            true,
            None,
        );

        // Window controls.
        let controls_x = if rtl {
            margin
        } else {
            w - 8.0 * s - controls_w
        };
        let cy = (h - ctrl_h) * 0.5;
        let buttons = [
            (self.msg().minimize, HitAction::WinMin, true),
            (self.msg().maximize, HitAction::WinMax, false),
            (self.msg().close, HitAction::WinClose, false),
        ];
        let symbols = ["–", "□", "×"];
        for (i, (label, action, _)) in buttons.iter().enumerate() {
            let bx = controls_x + i as f32 * (ctrl_w + 1.0 * s);
            let rect = Rect::new(bx, cy, ctrl_w, ctrl_h);
            let is_close = matches!(action, HitAction::WinClose);
            let hovered = self.hovered(&rect);
            let bg = if is_close && hovered {
                [224.0 / 255.0, 72.0 / 255.0, 72.0 / 255.0, 0.85]
            } else if hovered {
                self.colors.control_bg_hover
            } else {
                [0.0; 4]
            };
            if bg[3] > 0.0 {
                self.rounded(rect.x, rect.y, rect.w, rect.h, 8.0 * s, bg);
            }
            if hovered {
                self.tooltip_under(rect, label);
            }
            let fg = if is_close && hovered {
                [1.0, 1.0, 1.0, 1.0]
            } else if hovered {
                col(self.colors.fg, 1.0)
            } else {
                self.colors.muted
            };
            let sym = symbols[i];
            let sym_size = if i == 1 { 12.0 * s } else { 14.0 * s };
            self.text_aligned(
                rect,
                sym,
                sym_size,
                fg,
                FontFamily::Ui,
                false,
                Align::Center,
                None,
            );
            self.register(rect, action.clone(), None);
        }

        // Settings toggle.
        let settings_x = if rtl {
            margin + controls_w + 6.0 * s
        } else {
            controls_x - 6.0 * s - icon_btn
        };
        let settings_rect = Rect::new(settings_x, (h - icon_btn) * 0.5, icon_btn, icon_btn);
        let settings_hover = self.hovered(&settings_rect);
        if self.ui.settings_open {
            self.rounded(
                settings_rect.x,
                settings_rect.y,
                settings_rect.w,
                settings_rect.h,
                8.0 * s,
                self.colors.accent_bg,
            );
        } else if settings_hover {
            self.rounded(
                settings_rect.x,
                settings_rect.y,
                settings_rect.w,
                settings_rect.h,
                8.0 * s,
                self.colors.control_bg_hover,
            );
        }
        let icon_color = if self.ui.settings_open {
            col(self.colors.accent, 1.0)
        } else if settings_hover {
            col(self.colors.fg, 1.0)
        } else {
            self.colors.muted
        };
        // Sliders icon: three lines with knobs.
        let cx = settings_rect.center_x();
        let cy = settings_rect.center_y();
        let line_w = 13.0 * s;
        let knobs = [-3.0f32, 2.0, -1.0];
        for (i, k) in knobs.iter().enumerate() {
            let ly = cy - 4.5 * s + i as f32 * 4.5 * s;
            self.rounded(
                cx - line_w * 0.5,
                ly - 0.75 * s,
                line_w,
                1.5 * s,
                0.75 * s,
                icon_color,
            );
            let kx = cx + *k * s;
            self.rounded(
                kx - 2.0 * s,
                ly - 2.0 * s,
                4.0 * s,
                4.0 * s,
                2.0 * s,
                icon_color,
            );
        }
        if settings_hover {
            let label = self.msg().settings;
            self.tooltip_under(settings_rect, label);
        }
        self.register(settings_rect, HitAction::SettingsToggle, None);

        // New tab button.
        let new_x = if rtl {
            settings_x + icon_btn + 4.0 * s
        } else {
            settings_x - 4.0 * s - icon_btn
        };
        let new_rect = Rect::new(new_x, (h - icon_btn) * 0.5, icon_btn, icon_btn);
        let new_hover = self.hovered(&new_rect);
        if new_hover {
            self.rounded(
                new_rect.x,
                new_rect.y,
                new_rect.w,
                new_rect.h,
                8.0 * s,
                self.colors.control_bg_hover,
            );
        }
        let plus_color = if new_hover {
            col(self.colors.fg, 1.0)
        } else {
            self.colors.muted
        };
        let pcx = new_rect.center_x();
        let pcy = new_rect.center_y();
        self.rounded(
            pcx - 6.0 * s,
            pcy - 0.9 * s,
            12.0 * s,
            1.8 * s,
            0.9 * s,
            plus_color,
        );
        self.rounded(
            pcx - 0.9 * s,
            pcy - 6.0 * s,
            1.8 * s,
            12.0 * s,
            0.9 * s,
            plus_color,
        );
        if new_hover {
            let label = self.msg().new_tab;
            self.tooltip_under(new_rect, label);
        }
        self.register(new_rect, HitAction::NewTab, None);

        // Tabs.
        let tabs_left = if rtl {
            new_x + icon_btn + 6.0 * s
        } else {
            brand_rect.right() + 8.0 * s
        };
        let tabs_right = if rtl {
            brand_x - 8.0 * s
        } else {
            new_x - 6.0 * s
        };
        let tabs_region = Rect::new(tabs_left, 0.0, (tabs_right - tabs_left).max(0.0), h);
        self.draw_tabs(tabs_region);
    }

    fn draw_tabs(&mut self, region: Rect) {
        let s = self.s();
        let n = self.tabs.len();
        if n == 0 || region.w <= 0.0 {
            self.ui.hover_tab = None;
            return;
        }
        let gap = 4.0 * s;
        let title_size = 12.0 * s;
        let close_w = 17.0 * s;
        let pad_l = 9.0 * s;
        let pad_r = 6.0 * s;
        let icon_w = 14.0 * s;
        let icon_gap = 6.0 * s;
        let max_w = 190.0 * s;
        let mut natural: Vec<f32> = Vec::with_capacity(n);
        for tab in self.tabs {
            let tw = self.measure_w(tab.title, FontFamily::Ui, title_size);
            let w =
                (pad_l + icon_w + icon_gap + tw + 4.0 * s + close_w + pad_r).clamp(84.0 * s, max_w);
            natural.push(w);
        }
        let total_gap = gap * (n.saturating_sub(1)) as f32;
        let avail = (region.w - total_gap).max(0.0);
        let natural_sum: f32 = natural.iter().sum();
        let tab_w = if natural_sum <= avail {
            None
        } else {
            Some((avail / n as f32).max(56.0 * s))
        };

        let tab_h = 30.0 * s;
        let ty = (self.layout.topbar_h - tab_h) * 0.5;
        let mut x = region.x;
        let mut hover_tab = None;
        for i in 0..n {
            let w = tab_w.unwrap_or(natural[i]).min(max_w);
            if x + w > region.right() + 0.5 {
                break;
            }
            let rect = Rect::new(x, ty, w, tab_h);
            let active = i == self.active;
            let hovered = self.hovered(&rect);
            if hovered {
                hover_tab = Some(i);
            }
            let c = self.colors;
            if active {
                let bg = c.accent_bg;
                let border = col(c.accent, 0.27);
                self.bordered(rect.x, rect.y, rect.w, rect.h, 9.0 * s, bg, 1.0 * s, border);
            } else if hovered {
                let bg = c.control_bg_hover;
                self.rounded(rect.x, rect.y, rect.w, rect.h, 9.0 * s, bg);
            }
            let fg = if active {
                col(self.colors.fg, 1.0)
            } else if hovered {
                col(self.colors.fg, 0.9)
            } else {
                self.colors.muted
            };
            // Folder icon.
            let fx = rect.x + pad_l;
            let fy = rect.center_y() - 5.0 * s;
            let folder = if active {
                col(self.colors.accent, 0.95)
            } else {
                col(self.colors.fg, 0.62)
            };
            self.rounded(fx + 5.0 * s, fy, 6.0 * s, 3.0 * s, 1.0 * s, folder);
            self.rounded(fx, fy + 2.0 * s, 13.0 * s, 8.0 * s, 2.0 * s, folder);
            // Title.
            let tx = fx + icon_w + icon_gap;
            let title_avail = (rect.right() - close_w - pad_r - 2.0 * s - tx).max(0.0);
            let clip = Rect::new(tx - 1.0, rect.y, title_avail + 2.0, rect.h);
            let _ = title_avail;
            let fallback = self.msg().default_tab;
            let title = if self.tabs[i].title.is_empty() {
                fallback
            } else {
                self.tabs[i].title
            };
            let text_y = rect.y + (tab_h - title_size * 1.35) * 0.5;
            self.text(
                tx,
                text_y,
                title_size,
                fg,
                FontFamily::Ui,
                title,
                active,
                Some(clip.tuple()),
            );
            // Close button.
            let close_rect = Rect::new(
                rect.right() - pad_r - close_w,
                rect.center_y() - close_w * 0.5,
                close_w,
                close_w,
            );
            let close_hover = self.hovered(&close_rect);
            if close_hover {
                self.rounded(
                    close_rect.x,
                    close_rect.y,
                    close_rect.w,
                    close_rect.h,
                    5.0 * s,
                    col(self.colors.accent, 0.2),
                );
            }
            let close_color = if close_hover || active || hovered {
                col(self.colors.fg, 0.9)
            } else {
                col(self.colors.fg, 0.5)
            };
            self.text_aligned(
                close_rect,
                "×",
                12.0 * s,
                close_color,
                FontFamily::Ui,
                false,
                Align::Center,
                None,
            );
            if close_hover {
                let label = self.msg().close_tab;
                self.tooltip_under(close_rect, label);
            }
            self.register(rect, HitAction::SelectTab(i), Some(region));
            self.register(close_rect, HitAction::CloseTab(i), Some(region));
            x += w + gap;
        }
        self.ui.hover_tab = hover_tab;
        if let Some(i) = hover_tab {
            if let Some(tab) = self.tabs.get(i) {
                let path = tab.cwd;
                let close_under = self
                    .ui
                    .tooltip_text
                    .as_ref()
                    .is_some_and(|(label, _)| *label == self.msg().close_tab);
                if !path.is_empty() && !close_under {
                    // Compute rect position again.
                    let mut tx = region.x;
                    for natural_w in natural.iter().take(i) {
                        let w = tab_w.unwrap_or(*natural_w).min(max_w);
                        tx += w + gap;
                    }
                    let tw = self.measure_w(path, FontFamily::Ui, 11.0 * s);
                    let max_tw = 420.0 * s;
                    let label = if tw > max_tw {
                        let mut clipped = path.to_string();
                        while !clipped.is_empty()
                            && self.measure_w(&clipped, FontFamily::Ui, 11.0 * s) > max_tw
                        {
                            clipped.remove(0);
                        }
                        format!("…{}", clipped)
                    } else {
                        path.to_string()
                    };
                    let lw = self.measure_w(&label, FontFamily::Ui, 11.0 * s);
                    let tip_w = lw + 18.0 * s;
                    let tip_h = 24.0 * s;
                    let mut tip_x = tx;
                    if tip_x + tip_w > self.layout.width - 6.0 * s {
                        tip_x = (self.layout.width - 6.0 * s - tip_w).max(6.0 * s);
                    }
                    let tip = Rect::new(tip_x, self.layout.topbar_h + 6.0 * s, tip_w, tip_h);
                    self.ui.tooltip_rect = Some(tip);
                    self.ui.tooltip_above = false;
                    self.ui.tooltip_text = Some((label, tip));
                }
            }
        }
    }

    fn tooltip_under(&mut self, anchor: Rect, label: &str) {
        self.ui.tooltip_above = false;
        self.show_tooltip(anchor, label);
    }

    fn show_tooltip(&mut self, anchor: Rect, label: &str) {
        let s = self.s();
        let size = 11.0 * s;
        let max_w = 420.0 * s;
        let w = self.measure_w(label, FontFamily::Ui, size);
        let shown = if w > max_w {
            let mut clipped = label.to_string();
            while !clipped.is_empty() && self.measure_w(&clipped, FontFamily::Ui, size) > max_w {
                let mut chars = clipped.chars();
                chars.next();
                clipped = chars.as_str().to_string();
            }
            format!("…{}", clipped)
        } else {
            label.to_string()
        };
        let lw = self.measure_w(&shown, FontFamily::Ui, size);
        let tip_w = lw + 18.0 * s;
        let tip_h = 24.0 * s;
        let tip_x = (anchor.x + anchor.w * 0.5 - tip_w * 0.5)
            .clamp(6.0 * s, (self.layout.width - 6.0 * s - tip_w).max(6.0 * s));
        let tip_y = if self.ui.tooltip_above {
            (anchor.y - tip_h - 6.0 * s).max(6.0 * s)
        } else {
            anchor.bottom() + 6.0 * s
        };
        let tip = Rect::new(tip_x, tip_y, tip_w, tip_h);
        self.ui.tooltip_rect = Some(tip);
        self.ui.tooltip_text = Some((shown, tip));
    }

    fn draw_tooltip(&mut self) {
        let Some((label, rect)) = self.ui.tooltip_text.take() else {
            return;
        };
        let s = self.s();
        let tip_bg = if self.colors.light {
            [238.0 / 255.0, 242.0 / 255.0, 248.0 / 255.0, 1.0]
        } else {
            [18.0 / 255.0, 26.0 / 255.0, 36.0 / 255.0, 0.98]
        };
        self.bordered(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            7.0 * s,
            tip_bg,
            1.0 * s,
            self.colors.control_border,
        );
        let size = 11.0 * s;
        let text_y = rect.y + (rect.h - size * 1.35) * 0.5;
        let clip = rect.inset(4.0 * s, 0.0);
        self.text(
            rect.x + 9.0 * s,
            text_y,
            size,
            col(self.colors.fg, 0.92),
            FontFamily::Ui,
            &label,
            false,
            Some(clip.tuple()),
        );
    }

    fn draw_terminal(
        &mut self,
        tab_id: usize,
        term_rect: Rect,
        term: &Terminal,
        selection: Option<Selection>,
        focused: bool,
    ) {
        let s = self.s();
        let c_bg = term.theme_default_bg();
        self.quad(
            term_rect.x,
            term_rect.y,
            term_rect.w,
            term_rect.h,
            col(c_bg, self.layout.bg_alpha),
        );

        let pad = self.layout.pad;
        let cell_w = self.layout.cell_w;
        let cell_h = self.layout.cell_h;
        let font_px = self.layout.font_px;
        let ox = term_rect.x + pad;
        let oy = term_rect.y + pad;
        let cols = term.cols;
        let rows = term.rows;
        let clip = term_rect;
        let grid = GridGeom {
            origin_x: ox,
            origin_y: oy,
            cell_w,
            cell_h,
            cols,
            rows,
            clip,
        };

        // Region that stays visible if the settings panel overlays the terminal.
        let mut var_clip = clip;
        if let Some(panel) = self.layout.panel {
            if self.layout.settings_overlay {
                var_clip = if self.layout.rtl {
                    if let Some(inter) = var_clip.intersect(&Rect::new(
                        panel.right(),
                        panel.y,
                        var_clip.right() - panel.right(),
                        var_clip.h,
                    )) {
                        inter
                    } else {
                        var_clip
                    }
                } else if let Some(inter) = var_clip.intersect(&Rect::new(
                    var_clip.x,
                    panel.y,
                    panel.x - var_clip.x,
                    var_clip.h,
                )) {
                    inter
                } else {
                    var_clip
                };
            }
        }
        if focused {
            let mut grid = grid;
            grid.clip = var_clip;
            self.ui.grid = Some(grid);
            self.ui.term_rect = Some(term_rect);
        }
        let sel = selection.map(|sel| sel.normalized());
        let scroll = term.scroll_offset;
        let cursor = term.cursor_position();
        let cursor_color = term.theme_cursor();
        // Matches the web build's xterm theme: selection is a translucent
        // cursor-color wash with an explicit selection foreground.
        let sel_bg = cursor_color;
        let sel_fg = hex_to_rgb(&self.theme.selection_foreground);

        // Kitty graphics placements.
        let mut placements: Vec<_> = term.graphics.placements.iter().collect();
        placements.sort_by_key(|p| p.z_index);
        for placement in placements {
            let Some(image) = term.graphics.images.get(&placement.image_id) else {
                continue;
            };
            if image.width == 0 || image.height == 0 {
                continue;
            }
            let px = ox + placement.cell_x as f32 * cell_w + placement.x_offset as f32 * s;
            let top = term.scrolled_lines as i64 - term.scroll_offset as i64;
            let row = placement.abs_row as i64 - top;
            let py = oy + row as f32 * cell_h + placement.y_offset as f32 * s;
            let (dw, dh) = if placement.cols > 0 && placement.rows > 0 {
                (
                    placement.cols as f32 * cell_w,
                    placement.rows as f32 * cell_h,
                )
            } else if placement.cols > 0 {
                let w = placement.cols as f32 * cell_w;
                (w, w * image.height as f32 / image.width as f32)
            } else if placement.rows > 0 {
                let h = placement.rows as f32 * cell_h;
                (h * image.width as f32 / image.height as f32, h)
            } else {
                (image.width as f32 * s, image.height as f32 * s)
            };
            let src_x = placement.src_x.min(image.width) as f32 / image.width as f32;
            let src_y = placement.src_y.min(image.height) as f32 / image.height as f32;
            let src_w = if placement.src_w == 0 {
                1.0 - src_x
            } else {
                (placement.src_w as f32 / image.width as f32).min(1.0 - src_x)
            };
            let src_h = if placement.src_h == 0 {
                1.0 - src_y
            } else {
                (placement.src_h as f32 / image.height as f32).min(1.0 - src_y)
            };
            let dst = Rect::new(px, py, dw, dh);
            if !dst.intersects(&var_clip) {
                continue;
            }
            let draw = ImageDraw {
                image_id: ((tab_id as u64) << 32) | image.id as u64,
                x: px,
                y: py,
                w: dw,
                h: dh,
                uv: [src_x, src_y, src_x + src_w, src_y + src_h],
                alpha: 1.0,
                clip: var_clip.tuple().into(),
            };
            if placement.z_index < 0 {
                self.scene.images_below.push(draw);
            } else {
                self.scene.images.push(draw);
            }
        }

        let mut run: Option<TermRun> = None;
        let flush_run = |scene: &mut Scene,
                         run: &mut Option<TermRun>,
                         row_y: f32,
                         ox: f32,
                         cell_w: f32,
                         font_px: f32,
                         cell_h: f32,
                         clip: Rect| {
            let Some(run) = run.take() else { return };
            if run.text.is_empty() {
                return;
            }
            let x = ox + run.start as f32 * cell_w;
            let w = run.end.saturating_sub(run.start).max(1) as f32 * cell_w;
            // Glyphs from fallback fonts (Persian, CJK, emoji, Nerd Icons) do
            // not have a monospace advance equal to `cell_w`. Clip every
            // non-ASCII run to its own cells so one glyph can never shift the
            // rest of the row.
            let clip_rect = if run.kind == RunKind::Ascii {
                Some(clip)
            } else {
                clip.intersect(&Rect::new(x, row_y, w, cell_h))
            };
            let Some(clip_rect) = clip_rect else { return };
            scene.text(TextItem {
                x,
                y: row_y,
                font_size: font_px,
                line_height: cell_h,
                family: FontFamily::Mono,
                spans: vec![TextSpan {
                    text: run.text,
                    color: run.color,
                    bold: run.bold,
                    italic: run.italic,
                }],
                width: None,
                clip: Some(clip_rect.tuple()),
            });
        };

        for row in 0..rows {
            let row_y = oy + row as f32 * cell_h;
            if row_y + cell_h < var_clip.y || row_y > var_clip.bottom() {
                continue;
            }
            let Some(line) = term.view_line(row, scroll) else {
                continue;
            };
            for col_i in 0..cols {
                let Some(cell) = line.cells.get(col_i) else {
                    break;
                };
                if cell.is_spacer() {
                    continue;
                }
                let span = if cell.width >= 2 { 2 } else { 1 };
                let x = ox + col_i as f32 * cell_w;
                let cw = cell_w * span as f32;
                if x + cw <= var_clip.x || x >= var_clip.right() {
                    flush_run(
                        self.scene, &mut run, row_y, ox, cell_w, font_px, cell_h, var_clip,
                    );
                    continue;
                }
                // Selection test.
                let selected = sel.is_some_and(|((r0, c0), (r1, c1))| {
                    let idx = (row, col_i);
                    idx >= (r0, c0) && idx <= (r1, c1)
                });
                let mut fg_rgb = term.rgb_for(cell.fg);
                let mut bg_rgb = term.bg_rgb_for(cell.bg);
                let attrs = cell.attrs;
                if attrs.reverse {
                    std::mem::swap(&mut fg_rgb, &mut bg_rgb);
                }
                if attrs.dim {
                    fg_rgb = mix_rgb(fg_rgb, bg_rgb, 0.45);
                }
                if selected {
                    fg_rgb = sel_fg;
                }
                // Background.
                if bg_rgb != c_bg {
                    self.quad(x, row_y, cw, cell_h, col(bg_rgb, 1.0));
                }
                if selected {
                    self.quad(x, row_y, cw, cell_h, col(sel_bg, 0.32));
                }
                // Scrollback search highlights (current match is warmer).
                if focused && !self.overlays.search_matches.is_empty() {
                    let abs_row = if term.alt_active() {
                        term.scrolled_lines + row as u64
                    } else {
                        term.scrolled_lines.saturating_sub(scroll as u64) + row as u64
                    };
                    let matches = self.overlays.search_matches;
                    let row_start = matches.partition_point(|m| m.abs_row < abs_row);
                    let row_end =
                        row_start + matches[row_start..].partition_point(|m| m.abs_row <= abs_row);
                    for (offset, m) in matches[row_start..row_end].iter().enumerate() {
                        if col_i >= m.start && col_i < m.end {
                            let mi = row_start + offset;
                            let current = self.overlays.search_current == Some(mi);
                            let color = if current {
                                [1.0, 0.62, 0.12, 0.48]
                            } else {
                                [1.0, 0.86, 0.25, 0.28]
                            };
                            self.quad(x, row_y, cw, cell_h, color);
                            break;
                        }
                    }
                }

                // Decorations.
                let deco_color = if cell.underline_color != Color::Default {
                    col(term.rgb_for(cell.underline_color), 1.0)
                } else {
                    col(fg_rgb, 1.0)
                };
                if (attrs.underline != darky_term::UnderlineStyle::None || cell.hyperlink.is_some())
                    && !attrs.hidden
                {
                    use darky_term::UnderlineStyle;
                    let thickness = if attrs.underline == UnderlineStyle::Double {
                        2.0 * s
                    } else {
                        (1.0 * s).max(1.0)
                    };
                    let uy = row_y + cell_h - thickness - 1.0 * s;
                    match attrs.underline {
                        UnderlineStyle::Double => {
                            self.quad(x, uy, cw, thickness, deco_color);
                            self.quad(x, uy - 2.0 * s, cw, thickness, deco_color);
                        }
                        UnderlineStyle::Dotted => {
                            let dot = thickness.max(1.0);
                            let step = (4.0 * s).max(dot * 2.0);
                            let mut dx = 0.0;
                            while dx < cw {
                                self.quad(x + dx, uy, (dot).min(cw - dx), thickness, deco_color);
                                dx += step;
                            }
                        }
                        UnderlineStyle::Dashed => {
                            let dash = (cw * 0.55).max(2.0 * s);
                            self.quad(x, uy, dash.min(cw), thickness, deco_color);
                        }
                        UnderlineStyle::Curly => {
                            let amp = (1.5 * s).max(1.0);
                            let seg = (cw / 4.0).max(2.0);
                            let mut dx = 0.0;
                            let mut i = 0;
                            while dx < cw && i < 4 {
                                let w = seg.min(cw - dx);
                                let dy = if i % 2 == 0 { 0.0 } else { -amp };
                                self.quad(x + dx, uy + dy, w, thickness, deco_color);
                                dx += seg;
                                i += 1;
                            }
                        }
                        _ => self.quad(x, uy, cw, thickness, deco_color),
                    }
                }
                if attrs.strike && !attrs.hidden {
                    let thickness = (1.0 * s).max(1.0);
                    self.quad(
                        x,
                        row_y + cell_h * 0.5 - thickness * 0.5,
                        cw,
                        thickness,
                        deco_color,
                    );
                }
                if attrs.overline && !attrs.hidden {
                    let thickness = (1.0 * s).max(1.0);
                    self.quad(x, row_y + 1.0 * s, cw, thickness, deco_color);
                }

                // Text.
                if attrs.hidden {
                    flush_run(
                        self.scene, &mut run, row_y, ox, cell_w, font_px, cell_h, var_clip,
                    );
                    continue;
                }
                let ch = cell.ch;
                let is_blank = ch == ' ' && cell.extra.is_none();
                if is_blank {
                    flush_run(
                        self.scene, &mut run, row_y, ox, cell_w, font_px, cell_h, var_clip,
                    );
                    continue;
                }
                let mut text_color = col(fg_rgb, 1.0);
                // Block cursor inverts the glyph on the cursor cell.
                let cursor_here = scroll == 0
                    && term.cursor_visible
                    && row == cursor.1
                    && col_i == cursor.0
                    && matches!(term.cursor_shape, CursorShape::Block);
                if cursor_here && self.blink_on {
                    text_color = col(c_bg, 1.0);
                }
                let bold = attrs.bold;
                let italic = attrs.italic;
                let mut glyph = String::new();
                glyph.push(ch);
                if let Some(extra) = &cell.extra {
                    glyph.push_str(extra);
                }
                // ASCII rows shape as one run (fast path). Everything else is
                // laid out against its own cell: right-to-left scripts keep
                // their bidi order, wide/emoji/icon glyphs cannot push their
                // neighbours out of the grid.
                let kind = if cell.extra.is_some() || !ch.is_ascii() {
                    if is_rtl_char(ch) {
                        RunKind::Rtl
                    } else {
                        RunKind::Cell
                    }
                } else {
                    RunKind::Ascii
                };
                let same = match &run {
                    Some(prev) => {
                        prev.kind == kind
                            && prev.color == text_color
                            && prev.bold == bold
                            && prev.italic == italic
                    }
                    None => false,
                };
                if !same {
                    flush_run(
                        self.scene, &mut run, row_y, ox, cell_w, font_px, cell_h, var_clip,
                    );
                    run = Some(TermRun {
                        start: col_i,
                        end: col_i + span,
                        kind,
                        text: glyph,
                        color: text_color,
                        bold,
                        italic,
                    });
                } else if let Some(prev) = &mut run {
                    prev.text.push_str(&glyph);
                    prev.end = col_i + span;
                }
            }
            flush_run(
                self.scene, &mut run, row_y, ox, cell_w, font_px, cell_h, var_clip,
            );
        }

        if !focused {
            return;
        }
        // IME preedit sits on top of the cursor cell until committed.
        if !self.ui.preedit.is_empty() {
            let cx = ox + cursor.0 as f32 * cell_w;
            let cy = oy + cursor.1 as f32 * cell_h;
            let w = (self.ui.preedit.chars().count() as f32 * cell_w)
                .max(cell_w)
                .min((cols as f32 - cursor.0 as f32).max(1.0) * cell_w);
            self.quad(cx, cy, w, cell_h, col(c_bg, 1.0));
            self.quad(
                cx,
                cy + cell_h - 2.0 * s,
                w,
                2.0 * s,
                col(cursor_color, 1.0),
            );
            let preedit = self.ui.preedit.clone();
            self.text(
                cx,
                cy,
                font_px,
                col(term.theme_default_fg(), 1.0),
                FontFamily::Mono,
                &preedit,
                false,
                Some(var_clip.tuple()),
            );
        }

        // Cursor.
        if scroll == 0 && term.cursor_visible && self.blink_on {
            let cx = ox + cursor.0 as f32 * cell_w;
            let cy = oy + cursor.1 as f32 * cell_h;
            let rect = Rect::new(cx, cy, cell_w, cell_h);
            let visible = rect.intersects(&var_clip);
            if visible && cursor.0 < cols && cursor.1 < rows {
                let cursor_col = col(cursor_color, 0.9);
                match term.cursor_shape {
                    CursorShape::Block => {
                        // Quads are drawn before glyphs, so the cell text is
                        // rendered in the background color on top of this block.
                        self.quad(cx, cy, cell_w, cell_h, col(cursor_color, 1.0));
                    }
                    CursorShape::Bar => {
                        let w = 2.0 * self.s();
                        self.quad(cx, cy, w, cell_h, cursor_col);
                    }
                    CursorShape::Underline => {
                        let h = (2.0 * self.s()).max(2.0);
                        self.quad(cx, cy + cell_h - h, cell_w, h, cursor_col);
                    }
                }
            }
        }
    }

    fn draw_split_handles(&mut self) {
        let handles = self.overlays.split_handles.to_vec();
        for handle in handles {
            let thickness = (2.0 * self.s()).max(1.0);
            let (x, y, w, h) = if handle.columns {
                (
                    handle.rect.x - thickness,
                    handle.rect.y,
                    thickness * 2.0,
                    handle.rect.h,
                )
            } else {
                (
                    handle.rect.x,
                    handle.rect.y - thickness,
                    handle.rect.w,
                    thickness * 2.0,
                )
            };
            self.quad(x, y, w, h, self.colors.border);
        }
    }

    fn draw_search_bar(&mut self) {
        let Some(search) = self.overlays.search.as_ref() else {
            return;
        };
        let s = self.s();
        let query = search.query.clone();
        let (case_sensitive, regex, count, current) = (
            search.case_sensitive,
            search.regex,
            search.count,
            search.current,
        );
        let area = self.layout.term;
        let w = (430.0 * s).min((area.w - 24.0 * s).max(120.0));
        let h = 40.0 * s;
        let x = area.right() - w - 12.0 * s;
        let y = area.y + 10.0 * s;
        let bar = Rect::new(x, y, w, h);
        self.bordered(
            x,
            y,
            w,
            h,
            9.0 * s,
            col(self.colors.panel_bg, 0.97),
            1.0 * s,
            self.colors.control_border,
        );
        self.register(bar, HitAction::SearchBar, None);
        let counter = if query.is_empty() {
            String::new()
        } else if count == 0 {
            "0/0".to_string()
        } else {
            format!("{}/{}", current + 1, count)
        };
        let pad = 12.0 * s;
        let font = 13.0 * s;
        let small = font * 0.88;
        let text_color = col(self.colors.fg, 0.96);
        let msg = self.msg();
        let shown = if query.is_empty() {
            msg.search_placeholder.to_string()
        } else {
            query.clone()
        };
        let color = if query.is_empty() {
            self.colors.muted
        } else {
            text_color
        };

        // Reserve the right side for the case/regex toggles and match counter
        // so the query text never draws underneath them.
        let counter_w = if counter.is_empty() {
            0.0
        } else {
            self.measure_w(&counter, FontFamily::Ui, small)
        };
        let btn_h = (h - 8.0 * s).max(12.0 * s);
        let btn_pad = 5.0 * s;
        let case_w = self.measure_w("Aa", FontFamily::Ui, small) + btn_pad * 2.0;
        let regex_w = self.measure_w(".*", FontFamily::Ui, small) + btn_pad * 2.0;
        let mut right = x + w - pad;
        if counter_w > 0.0 {
            right -= counter_w;
            self.text(
                right,
                y + (h - small * 1.35) * 0.5,
                small,
                self.colors.muted,
                FontFamily::Ui,
                &counter,
                false,
                Some(bar.tuple()),
            );
            right -= 6.0 * s;
        }
        let regex_rect = Rect::new(right - regex_w, y + 4.0 * s, regex_w, btn_h);
        let case_rect = Rect::new(regex_rect.x - 3.0 * s - case_w, y + 4.0 * s, case_w, btn_h);
        let input_right = (case_rect.x - 6.0 * s).max(x + pad);
        let input_clip = Some((x + pad, y, input_right, y + h));
        self.text(
            x + pad,
            y + (h - font * 1.35) * 0.5,
            font,
            color,
            FontFamily::Ui,
            &shown,
            false,
            input_clip,
        );
        for (rect, label, active, action) in [
            (case_rect, "Aa", case_sensitive, HitAction::SearchCase),
            (regex_rect, ".*", regex, HitAction::SearchRegex),
        ] {
            if active || self.hovered(&rect) {
                self.rounded(
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    5.0 * s,
                    if active {
                        self.colors.accent_bg
                    } else {
                        self.colors.control_bg_hover
                    },
                );
            }
            self.text(
                rect.x + btn_pad,
                y + (h - small * 1.35) * 0.5,
                small,
                if active {
                    col(self.colors.accent, 1.0)
                } else {
                    self.colors.muted
                },
                FontFamily::Ui,
                label,
                active,
                Some(bar.tuple()),
            );
            self.register(rect, action, Some(bar));
        }
    }

    fn draw_palette(&mut self) {
        let Some(palette) = self.overlays.palette.as_ref() else {
            return;
        };
        let s = self.s();
        let query = palette.query.clone();
        let items = palette.items.clone();
        let selected = palette.selected;
        let area = Rect::new(0.0, 0.0, self.layout.width, self.layout.height);
        self.quad(area.x, area.y, area.w, area.h, [0.0, 0.0, 0.0, 0.35]);
        let w = (560.0 * s).min((self.layout.width - 32.0 * s).max(200.0));
        let row_h = 32.0 * s;
        let max_rows = items.len().clamp(1, 8);
        let h = 52.0 * s + max_rows as f32 * row_h + 10.0 * s;
        let x = (self.layout.width - w) * 0.5;
        let y = (self.layout.height * 0.18).max(24.0 * s);
        self.bordered(
            x,
            y,
            w,
            h,
            12.0 * s,
            col(self.colors.panel_bg, 0.98),
            1.0 * s,
            self.colors.control_border,
        );
        let pad = 16.0 * s;
        let font = 14.0 * s;
        let msg = self.msg();
        let shown = if query.is_empty() {
            msg.palette_placeholder.to_string()
        } else {
            query.clone()
        };
        let clip = Some((x + pad, y, x + w - pad, y + h));
        self.text(
            x + pad,
            y + 10.0 * s,
            font,
            if query.is_empty() {
                self.colors.muted
            } else {
                col(self.colors.fg, 0.98)
            },
            FontFamily::Ui,
            &shown,
            false,
            clip,
        );
        let divider_y = y + 50.0 * s;
        self.quad(
            x + pad,
            divider_y,
            w - 2.0 * pad,
            1.0 * self.s(),
            self.colors.border,
        );
        if items.is_empty() {
            self.text(
                x + pad,
                divider_y + 10.0 * s,
                13.0 * s,
                self.colors.muted,
                FontFamily::Ui,
                msg.palette_empty,
                false,
                clip,
            );
            return;
        }
        let first = if selected >= 8 { selected + 1 - 8 } else { 0 };
        let visible = items.len().saturating_sub(first).min(8);
        for row in 0..visible {
            let index = first + row;
            let label = items[index].clone();
            let ry = divider_y + 6.0 * s + row as f32 * row_h;
            let rect = Rect::new(x + 8.0 * s, ry, w - 16.0 * s, row_h);
            if index == selected {
                self.rounded(
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    7.0 * s,
                    self.colors.accent_bg,
                );
            }
            let text_y = ry + (row_h - 13.0 * s * 1.35) * 0.5;
            self.text(
                rect.x + 10.0 * s,
                text_y,
                13.0 * s,
                col(self.colors.fg, 0.97),
                FontFamily::Ui,
                &label,
                false,
                Some((x + pad, ry, x + w - pad, ry + row_h)),
            );
            self.register(rect, HitAction::PaletteItem(index), None);
        }
        if items.len() > 8 {
            let status = format!(
                "{} / {}   {}",
                selected + 1,
                items.len(),
                self.msg().palette_hint
            );
            self.text(
                x + pad,
                y + h - 20.0 * s,
                11.0 * s,
                self.colors.muted,
                FontFamily::Ui,
                &status,
                false,
                clip,
            );
        }
    }

    fn draw_paste_modal(&mut self) {
        let s = self.s();
        let area = Rect::new(0.0, 0.0, self.layout.width, self.layout.height);
        self.quad(area.x, area.y, area.w, area.h, [0.0, 0.0, 0.0, 0.45]);
        let w = (430.0 * s).min((self.layout.width - 28.0 * s).max(200.0));
        let h = 176.0 * s;
        let x = (self.layout.width - w) * 0.5;
        let y = (self.layout.height - h) * 0.5;
        self.bordered(
            x,
            y,
            w,
            h,
            12.0 * s,
            col(self.colors.panel_bg, 0.99),
            1.0 * s,
            self.colors.control_border,
        );
        let pad = 18.0 * s;
        let clip = Some((x + pad, y, x + w - pad, y + h));
        let msg = self.msg();
        self.text(
            x + pad,
            y + 16.0 * s,
            15.0 * s,
            col(self.colors.fg, 0.98),
            FontFamily::Ui,
            msg.paste_title,
            true,
            clip,
        );
        self.text(
            x + pad,
            y + 44.0 * s,
            12.5 * s,
            self.colors.muted,
            FontFamily::Ui,
            msg.paste_line1,
            false,
            clip,
        );
        self.text(
            x + pad,
            y + 62.0 * s,
            12.5 * s,
            self.colors.muted,
            FontFamily::Ui,
            msg.paste_line2,
            false,
            clip,
        );
        let btn_w = (w - 2.0 * pad - 10.0 * s) * 0.5;
        let btn_h = 34.0 * s;
        let btn_y = y + h - btn_h - 16.0 * s;
        let paste_rect = Rect::new(x + pad, btn_y, btn_w, btn_h);
        let cancel_rect = Rect::new(x + pad + btn_w + 10.0 * s, btn_y, btn_w, btn_h);
        let hover_paste = self.hovered(&paste_rect);
        self.rounded(
            paste_rect.x,
            paste_rect.y,
            paste_rect.w,
            paste_rect.h,
            8.0 * s,
            if hover_paste {
                self.colors.accent_bg
            } else {
                self.colors.control_bg
            },
        );
        self.text(
            paste_rect.x + 14.0 * s,
            paste_rect.y + (btn_h - 13.0 * s * 1.35) * 0.5,
            13.0 * s,
            col(self.colors.fg, 0.98),
            FontFamily::Ui,
            msg.paste_confirm,
            false,
            clip,
        );
        self.register(paste_rect, HitAction::PasteConfirm, None);
        let hover_cancel = self.hovered(&cancel_rect);
        self.rounded(
            cancel_rect.x,
            cancel_rect.y,
            cancel_rect.w,
            cancel_rect.h,
            8.0 * s,
            if hover_cancel {
                self.colors.control_bg_hover
            } else {
                self.colors.control_bg
            },
        );
        self.text(
            cancel_rect.x + 14.0 * s,
            cancel_rect.y + (btn_h - 13.0 * s * 1.35) * 0.5,
            13.0 * s,
            col(self.colors.fg, 0.96),
            FontFamily::Ui,
            msg.paste_cancel,
            false,
            clip,
        );
        self.register(cancel_rect, HitAction::PasteCancel, None);
    }

    fn draw_settings(&mut self, panel: Rect) {
        let s = self.s();
        let c_bg = self.colors.panel_bg;
        let panel_alpha = if self.colors.light { 0.88 } else { 0.82 };
        self.quad_clip = None;
        self.quad(panel.x, panel.y, panel.w, panel.h, col(c_bg, panel_alpha));
        let border_x = if self.layout.rtl {
            panel.right() - 1.0 * s
        } else {
            panel.x
        };
        self.quad(border_x, panel.y, 1.0 * s, panel.h, self.colors.border);
        self.ui.panel_rect = Some(panel);

        let rtl = self.layout.rtl;
        let lang = self.lang;
        let msg = self.msg();
        let heading_size = 10.0 * s;
        let body_size = 11.5 * s;
        let small_size = 9.5 * s;
        let fg = col(self.colors.fg, 1.0);
        let muted = self.colors.muted;
        let accent = self.colors.accent;

        let pad = 16.0 * s;
        let inner_x = panel.x + pad;
        let inner_w = (panel.w - 2.0 * pad - 4.0 * s).max(10.0);
        let label_x = if rtl { inner_x + inner_w } else { inner_x };

        // Fixed header; only the body below scrolls.
        let header_h = 62.0 * s;
        let header_clip = Rect::new(panel.x, panel.y, panel.w, header_h);
        let body = Rect::new(
            panel.x,
            panel.y + header_h,
            panel.w,
            (panel.h - header_h).max(1.0),
        );
        let clip = body;
        self.quad_clip = Some(body);

        let mut y = body.y + 18.0 * s - self.ui.settings_scroll;

        // ── Color theme ─────────────────────────────
        self.section_heading(
            y,
            label_x,
            inner_w,
            rtl,
            msg.color_theme,
            heading_size,
            clip,
        );
        y += 18.0 * s;
        let gap = 6.0 * s;
        let card_w = (inner_w - gap) * 0.5;
        let card_h = 40.0 * s;
        let theme_ids = [
            "blue",
            "orange",
            "purple",
            "green",
            "blue-light",
            "orange-light",
            "purple-light",
            "green-light",
        ];
        for (idx, id) in theme_ids.iter().enumerate() {
            let Some(theme) = self.presets.themes.get(*id) else {
                continue;
            };
            let col_i = idx % 2;
            let row_i = idx / 2;
            let cx = if rtl {
                inner_x + (1 - col_i) as f32 * (card_w + gap)
            } else {
                inner_x + col_i as f32 * (card_w + gap)
            };
            let cy = y + row_i as f32 * (card_h + gap);
            let rect = Rect::new(cx, cy, card_w, card_h);
            self.draw_theme_card(
                rect, id, theme, inner_x, inner_w, clip, lang, msg, &theme_ids,
            );
        }
        let rows_used = (theme_ids.len() as f32 / 2.0).ceil();
        y += rows_used * (card_h + gap);
        y = self.section_divider(y, 12.0 * s, inner_x, inner_w, s);

        // ── Surface ─────────────────────────────────
        self.section_heading(y, label_x, inner_w, rtl, msg.surface, heading_size, clip);
        y += 18.0 * s;
        let look_ids = ["glass", "matte", "solid"];
        let look_gap = 6.0 * s;
        let look_w = (inner_w - 2.0 * look_gap) / 3.0;
        let look_h = 40.0 * s;
        for (idx, id) in look_ids.iter().enumerate() {
            let Some(look) = self.presets.looks.get(*id) else {
                continue;
            };
            let lx = if rtl {
                inner_x + inner_w - (idx as f32 + 1.0) * look_w - idx as f32 * look_gap
            } else {
                inner_x + idx as f32 * (look_w + look_gap)
            };
            let rect = Rect::new(lx, y, look_w, look_h);
            self.draw_look_card(rect, id, look, clip, inner_x, inner_w, lang, msg);
        }
        y += look_h + 12.0 * s;

        let opacity = self.config.opacity;
        self.slider(
            &mut y,
            inner_x,
            inner_w,
            label_x,
            rtl,
            msg.opacity,
            &fmt_percent(lang, opacity),
            SliderKind::Opacity,
            opacity,
            clip,
            panel,
        );
        y = self.section_divider(y, 10.0 * s, inner_x, inner_w, s);

        // ── Typography ──────────────────────────────
        self.section_heading(y, label_x, inner_w, rtl, msg.typography, heading_size, clip);
        y += 18.0 * s;
        let row_h = 32.0 * s;
        let label_w = 120.0 * s;
        let font_label = msg.font_family;
        self.row_label(
            y, label_x, rtl, font_label, body_size, fg, small_size, clip, row_h,
        );
        let btn_w = (inner_w - label_w).max(80.0 * s);
        let btn_x = if rtl {
            inner_x
        } else {
            inner_x + inner_w - btn_w
        };
        let ff_rect = Rect::new(btn_x, y, btn_w, row_h);
        let ff_raw = if self.config.font_family == "monospace" {
            msg.font_system.to_string()
        } else {
            self.config.font_family.clone()
        };
        let ff_text = self.elide(
            &ff_raw,
            FontFamily::Ui,
            11.0 * s,
            (btn_w - 34.0 * s).max(10.0),
        );
        let ff_hover = self.hovered(&ff_rect);
        self.bordered(
            ff_rect.x,
            ff_rect.y,
            ff_rect.w,
            ff_rect.h,
            8.0 * s,
            if ff_hover {
                self.colors.control_bg_hover
            } else {
                self.colors.control_bg
            },
            1.0 * s,
            self.colors.control_border,
        );
        let ff_inner = ff_rect.inset(9.0 * s, 0.0);
        let ff_clip = ff_rect.inset(4.0 * s, 0.0);
        self.text_aligned(
            ff_inner,
            &ff_text,
            11.0 * s,
            fg,
            FontFamily::Ui,
            false,
            if rtl { Align::End } else { Align::Start },
            Some(ff_clip.tuple()),
        );
        self.text_aligned(
            ff_rect,
            "▾",
            10.0 * s,
            muted,
            FontFamily::Ui,
            false,
            if rtl { Align::Start } else { Align::End },
            Some(ff_clip.tuple()),
        );
        self.register(ff_rect, HitAction::FontFamily, Some(clip));
        y += row_h + 6.0 * s;

        self.slider(
            &mut y,
            inner_x,
            inner_w,
            label_x,
            rtl,
            msg.font_size,
            &fmt_px(lang, self.config.font_size),
            SliderKind::FontSize,
            self.config.font_size,
            clip,
            panel,
        );
        self.slider(
            &mut y,
            inner_x,
            inner_w,
            label_x,
            rtl,
            msg.line_height,
            &fmt_ratio(lang, self.config.line_height),
            SliderKind::LineHeight,
            self.config.line_height,
            clip,
            panel,
        );
        self.slider(
            &mut y,
            inner_x,
            inner_w,
            label_x,
            rtl,
            msg.padding,
            &fmt_px(lang, self.config.padding),
            SliderKind::Padding,
            self.config.padding,
            clip,
            panel,
        );
        y = self.section_divider(y, 10.0 * s, inner_x, inner_w, s);

        // ── Terminal ────────────────────────────────
        self.section_heading(y, label_x, inner_w, rtl, msg.terminal, heading_size, clip);
        y += 18.0 * s;
        let seg_w = (inner_w - label_w - 4.0 * s).max(90.0 * s);
        self.row_label(
            y, label_x, rtl, msg.cursor, body_size, fg, small_size, clip, row_h,
        );
        let seg_x = if rtl {
            inner_x
        } else {
            inner_x + inner_w - seg_w
        };
        let styles = [
            ("block", msg.cursor_block),
            ("bar", msg.cursor_bar),
            ("underline", msg.cursor_underline),
        ];
        let each = (seg_w - 4.0 * s) / 3.0;
        for (idx, (id, label)) in styles.iter().enumerate() {
            let bx = if rtl {
                seg_x + seg_w - (idx as f32 + 1.0) * each - idx as f32 * 2.0 * s
            } else {
                seg_x + idx as f32 * (each + 2.0 * s)
            };
            let rect = Rect::new(bx, y, each, 28.0 * s);
            let active = self.config.cursor_style == *id;
            let hovered = self.hovered(&rect);
            let bg = if active {
                col(accent, 0.16)
            } else if hovered {
                self.colors.control_bg_hover
            } else {
                self.colors.control_bg
            };
            let border = if active {
                col(accent, 0.55)
            } else {
                self.colors.control_border
            };
            self.bordered(rect.x, rect.y, rect.w, rect.h, 7.0 * s, bg, 1.0 * s, border);
            self.text_aligned(
                rect,
                label,
                10.0 * s,
                if active { col(accent, 1.0) } else { fg },
                FontFamily::Ui,
                active,
                Align::Center,
                Some(clip.tuple()),
            );
            self.register(rect, HitAction::CursorStyle((*id).to_string()), Some(clip));
        }
        y += row_h + 6.0 * s;

        // Cursor blink checkbox.
        let check_rect = Rect::new(inner_x, y, inner_w, 24.0 * s);
        let box_rect = Rect::new(
            if rtl {
                inner_x + inner_w - 16.0 * s
            } else {
                inner_x
            },
            y + 4.0 * s,
            16.0 * s,
            16.0 * s,
        );
        let bx_hover = self.hovered(&check_rect);
        if bx_hover {
            self.rounded(
                check_rect.x,
                check_rect.y,
                check_rect.w,
                check_rect.h,
                6.0 * s,
                col(self.colors.fg, 0.04),
            );
        }
        let checked = self.config.cursor_blink;
        if checked {
            self.bordered(
                box_rect.x,
                box_rect.y,
                box_rect.w,
                box_rect.h,
                4.0 * s,
                col(accent, 0.9),
                1.0 * s,
                col(accent, 0.9),
            );
            self.text_aligned(
                box_rect,
                "✓",
                11.0 * s,
                col([12, 18, 26], 1.0),
                FontFamily::Ui,
                true,
                Align::Center,
                Some(clip.tuple()),
            );
        } else {
            self.bordered(
                box_rect.x,
                box_rect.y,
                box_rect.w,
                box_rect.h,
                4.0 * s,
                self.colors.control_bg,
                1.0 * s,
                self.colors.control_border,
            );
        }
        let blink_label = msg.cursor_blink;
        let blink_w = self.measure_w(blink_label, FontFamily::Ui, body_size);
        let blink_x = if rtl {
            box_rect.x - 8.0 * s - blink_w
        } else {
            box_rect.right() + 8.0 * s
        };
        let blink_y = y + (24.0 * s - body_size * 1.35) * 0.5;
        self.text(
            blink_x,
            blink_y,
            body_size,
            fg,
            FontFamily::Ui,
            blink_label,
            false,
            Some(clip.tuple()),
        );
        self.register(check_rect, HitAction::CursorBlink, Some(clip));
        y += 24.0 * s + 12.0 * s;

        // Close on exit.
        let exit_hit = Rect::new(inner_x, y, inner_w, 24.0 * s);
        let exit_box = Rect::new(
            if rtl {
                inner_x + inner_w - 16.0 * s
            } else {
                inner_x
            },
            y + 4.0 * s,
            16.0 * s,
            16.0 * s,
        );
        let exit_checked = self.config.close_on_exit;
        if exit_checked {
            self.bordered(
                exit_box.x,
                exit_box.y,
                exit_box.w,
                exit_box.h,
                4.0 * s,
                col(accent, 0.9),
                1.0 * s,
                col(accent, 0.9),
            );
            self.text_aligned(
                exit_box,
                "✓",
                11.0 * s,
                col([12, 18, 26], 1.0),
                FontFamily::Ui,
                true,
                Align::Center,
                Some(clip.tuple()),
            );
        } else {
            self.bordered(
                exit_box.x,
                exit_box.y,
                exit_box.w,
                exit_box.h,
                4.0 * s,
                self.colors.control_bg,
                1.0 * s,
                self.colors.control_border,
            );
        }
        let exit_label = msg.close_on_exit;
        let exit_w = self.measure_w(exit_label, FontFamily::Ui, body_size);
        let exit_x = if rtl {
            exit_box.x - 8.0 * s - exit_w
        } else {
            exit_box.right() + 8.0 * s
        };
        let exit_y = y + (24.0 * s - body_size * 1.35) * 0.5;
        self.text(
            exit_x,
            exit_y,
            body_size,
            fg,
            FontFamily::Ui,
            exit_label,
            false,
            Some(clip.tuple()),
        );
        self.register(exit_hit, HitAction::CloseOnExit, Some(clip));
        y += 24.0 * s + 12.0 * s;

        // Shell override.
        let shell_label = msg.shell_override;
        let shell_hint = msg.shell_override_hint;
        let sl_y = y;
        let shell_lw = self.measure_w(shell_label, FontFamily::Ui, body_size);
        let hint_w = self.measure_w(shell_hint, FontFamily::Ui, small_size);
        if rtl {
            self.text(
                label_x - shell_lw,
                sl_y,
                body_size,
                fg,
                FontFamily::Ui,
                shell_label,
                false,
                Some(clip.tuple()),
            );
            self.text(
                inner_x + inner_w - shell_lw - hint_w - 4.0 * s,
                sl_y + 1.0 * s,
                small_size,
                muted,
                FontFamily::Ui,
                shell_hint,
                false,
                Some(clip.tuple()),
            );
        } else {
            self.text(
                label_x,
                sl_y,
                body_size,
                fg,
                FontFamily::Ui,
                shell_label,
                false,
                Some(clip.tuple()),
            );
            self.text(
                label_x + shell_lw + 4.0 * s,
                sl_y + 1.0 * s,
                small_size,
                muted,
                FontFamily::Ui,
                shell_hint,
                false,
                Some(clip.tuple()),
            );
        }
        y += 22.0 * s;
        let input_rect = Rect::new(inner_x, y, inner_w, 32.0 * s);
        let focused = self.ui.shell_focus;
        self.bordered(
            input_rect.x,
            input_rect.y,
            input_rect.w,
            input_rect.h,
            8.0 * s,
            self.colors.input_bg,
            1.0 * s,
            if focused {
                col(accent, 0.72)
            } else {
                self.colors.control_border
            },
        );
        let shell_value = if focused {
            self.ui.shell_buf.clone()
        } else {
            self.config.shell.trim().to_string()
        };
        let placeholder = "/bin/zsh";
        let empty = shell_value.is_empty();
        let display = if empty {
            placeholder.to_string()
        } else {
            shell_value
        };
        let display_color = if empty { col(self.colors.fg, 0.35) } else { fg };
        let input_size = 11.5 * s;
        let input_clip = input_rect.inset(6.0 * s, 0.0);
        let value_w = self.measure_w(&display, FontFamily::Mono, input_size);
        let show_tail = value_w > input_clip.w;
        let shown = if show_tail {
            let mut tail = display;
            while !tail.is_empty()
                && self.measure_w(&tail, FontFamily::Mono, input_size) > input_clip.w
            {
                let mut chars = tail.chars();
                chars.next();
                tail = chars.as_str().to_string();
            }
            tail
        } else {
            display
        };
        let shown_w = self.measure_w(&shown, FontFamily::Mono, input_size);
        let input_text_y = input_rect.y + (input_rect.h - input_size * 1.35) * 0.5;
        let input_text_x = if rtl {
            input_rect.right() - 9.0 * s - shown_w
        } else {
            input_rect.x + 9.0 * s
        };
        self.text(
            input_text_x,
            input_text_y,
            input_size,
            display_color,
            FontFamily::Mono,
            &shown,
            false,
            Some(input_clip.tuple()),
        );
        if focused && !show_tail {
            let caret_x = if rtl {
                input_text_x - 1.5 * s
            } else {
                input_text_x + shown_w + 1.5 * s
            };
            self.quad(
                caret_x,
                input_rect.y + 7.0 * s,
                1.5 * s,
                input_rect.h - 14.0 * s,
                col(accent, 0.9),
            );
        }
        self.register(input_rect, HitAction::ShellInput, Some(clip));
        y += 32.0 * s + 16.0 * s;

        // Reset button.
        let reset_rect = Rect::new(inner_x, y, inner_w, 34.0 * s);
        let reset_hover = self.hovered(&reset_rect);
        self.bordered(
            reset_rect.x,
            reset_rect.y,
            reset_rect.w,
            reset_rect.h,
            9.0 * s,
            if reset_hover {
                self.colors.control_bg_hover
            } else {
                self.colors.control_bg
            },
            1.0 * s,
            if reset_hover {
                col(accent, 0.35)
            } else {
                self.colors.control_border
            },
        );
        self.text_aligned(
            reset_rect,
            msg.reset_defaults,
            11.5 * s,
            fg,
            FontFamily::Ui,
            false,
            Align::Center,
            Some(clip.tuple()),
        );
        self.register(reset_rect, HitAction::Reset, Some(clip));
        y += 34.0 * s + 18.0 * s;

        let content_h = y + self.ui.settings_scroll - body.y;
        let max_scroll = (content_h - body.h).max(0.0);
        self.ui.max_settings_scroll = max_scroll;
        if self.ui.settings_scroll > max_scroll {
            self.ui.settings_scroll = max_scroll;
        }
        self.quad_clip = None;

        // Scrollbar.
        if max_scroll > 0.0 {
            let bar_w = 3.0 * s;
            let bar_x = if rtl {
                panel.x + 3.0 * s
            } else {
                panel.right() - 6.0 * s
            };
            let bar_y = body.y + 6.0 * s;
            let bar_h = body.h - 12.0 * s;
            self.rounded(
                bar_x,
                bar_y,
                bar_w,
                bar_h,
                bar_w * 0.5,
                col(self.colors.fg, 0.08),
            );
            let thumb_h = (bar_h * (body.h / content_h)).clamp(24.0 * s, bar_h);
            let thumb_y = bar_y + (bar_h - thumb_h) * (self.ui.settings_scroll / max_scroll);
            self.rounded(
                bar_x,
                thumb_y,
                bar_w,
                thumb_h,
                bar_w * 0.5,
                col(self.colors.fg, 0.28),
            );
        }

        // Fixed header: title, subtitle, close button and divider.
        let title_size = 15.0 * s;
        let title = msg.appearance;
        let title_w = self.measure_w(title, FontFamily::Ui, title_size);
        let title_x = if rtl { label_x - title_w } else { label_x };
        self.text(
            title_x,
            panel.y + 16.0 * s,
            title_size,
            fg,
            FontFamily::Ui,
            title,
            true,
            Some(header_clip.tuple()),
        );
        let sub = msg.appearance_subtitle;
        let sub_size = 11.0 * s;
        let sub_w = self.measure_w(sub, FontFamily::Ui, sub_size);
        let sub_x = if rtl { label_x - sub_w } else { label_x };
        self.text(
            sub_x,
            panel.y + 38.0 * s,
            sub_size,
            muted,
            FontFamily::Ui,
            sub,
            false,
            Some(header_clip.tuple()),
        );
        let close_sz = 26.0 * s;
        let close_rect = Rect::new(
            if rtl {
                inner_x
            } else {
                inner_x + inner_w - close_sz
            },
            panel.y + 12.0 * s,
            close_sz,
            close_sz,
        );
        let close_hover = self.hovered(&close_rect);
        if close_hover {
            self.rounded(
                close_rect.x,
                close_rect.y,
                close_rect.w,
                close_rect.h,
                7.0 * s,
                self.colors.control_bg_hover,
            );
        }
        self.text_aligned(
            close_rect,
            "×",
            14.0 * s,
            if close_hover { fg } else { muted },
            FontFamily::Ui,
            false,
            Align::Center,
            None,
        );
        self.quad(
            inner_x,
            panel.y + header_h - 1.0 * s,
            inner_w,
            1.0 * s,
            self.colors.control_border,
        );
        if close_hover {
            let label = msg.close_settings;
            self.tooltip_under(close_rect, label);
        }
        self.register(close_rect, HitAction::SettingsClose, Some(header_clip));
    }

    fn section_divider(&mut self, y: f32, gap: f32, x: f32, w: f32, s: f32) -> f32 {
        let top = y + gap * 0.5;
        self.quad(x, top, w, 1.0 * s, self.colors.control_border);
        top + gap
    }

    #[allow(clippy::too_many_arguments)]
    fn section_heading(
        &mut self,
        y: f32,
        label_x: f32,
        _inner_w: f32,
        rtl: bool,
        text: &str,
        size: f32,
        clip: Rect,
    ) {
        let w = self.measure_w(text, FontFamily::Ui, size);
        let x = if rtl { label_x - w } else { label_x };
        self.text(
            x,
            y,
            size,
            self.colors.muted,
            FontFamily::Ui,
            text,
            true,
            Some(clip.tuple()),
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_theme_card(
        &mut self,
        rect: Rect,
        id: &str,
        theme: &ThemeDef,
        _inner_x: f32,
        _inner_w: f32,
        clip: Rect,
        _lang: Lang,
        _msg: &crate::i18n::Msg,
        lang_holder: &[&str; 8],
    ) {
        let _ = lang_holder;
        let s = self.s();
        let active = self.config.theme == id;
        let hovered = self.hovered(&rect);
        let bg = if active {
            self.colors.accent_bg
        } else if hovered {
            self.colors.control_bg_hover
        } else {
            self.colors.control_bg
        };
        let border = if active {
            col(self.colors.accent, 0.72)
        } else {
            self.colors.control_border
        };
        self.bordered(
            rect.x,
            rect.y,
            rect.w,
            rect.h,
            10.0 * s,
            bg,
            1.0 * s,
            border,
        );
        let rtl = self.layout.rtl;
        let sw_w = 9.0 * s;
        let sw_h = 24.0 * s;
        let sw_total = sw_w * 4.0;
        let sw_x = if rtl {
            rect.right() - 9.0 * s - sw_total
        } else {
            rect.x + 9.0 * s
        };
        let sw_y = rect.y + (rect.h - sw_h) * 0.5;
        let colors4 = [
            theme.background.as_str(),
            theme.accent.as_str(),
            theme
                .palette
                .get(2)
                .map(String::as_str)
                .unwrap_or("#000000"),
            theme.foreground.as_str(),
        ];
        for (i, color) in colors4.iter().enumerate() {
            let x = sw_x + i as f32 * sw_w;
            self.quad(x, sw_y, sw_w, sw_h, rgba(color, 1.0));
        }
        // Border around swatches.
        self.push_quad(
            Quad::rect(sw_x, sw_y, sw_total, sw_h, [0.0; 4])
                .rounded(5.0 * s)
                .bordered(1.0 * s, self.colors.control_border),
        );
        let text_x0 = if rtl {
            rect.x + 7.0 * s
        } else {
            sw_x + sw_total + 8.0 * s
        };
        let text_w = if rtl {
            sw_x - 7.0 * s - text_x0
        } else {
            rect.right() - 7.0 * s - text_x0
        };
        let raw_label = theme_label(self.lang, id, &theme.name);
        let label_size = 11.0 * s;
        let small_size = 9.5 * s;
        let label = self.elide(&raw_label, FontFamily::Ui, label_size, text_w);
        let clip_rect = Rect::new(text_x0, rect.y, text_w.max(0.0), rect.h);
        let align = if rtl { Align::End } else { Align::Start };
        if let Some(text_clip) = clip_rect.intersect(&clip) {
            let label_rect = Rect::new(text_x0, rect.y + 5.0 * s, text_w, 15.0 * s);
            self.text_aligned(
                label_rect,
                &label,
                label_size,
                col(self.colors.fg, 1.0),
                FontFamily::Ui,
                active,
                align,
                Some(text_clip.tuple()),
            );
            let kind = if theme.light {
                self.msg().theme_light
            } else {
                self.msg().theme_dark
            };
            let small_rect = Rect::new(text_x0, rect.y + 21.0 * s, text_w, 13.0 * s);
            self.text_aligned(
                small_rect,
                kind,
                small_size,
                self.colors.muted,
                FontFamily::Ui,
                false,
                align,
                Some(text_clip.tuple()),
            );
        }
        self.register(rect, HitAction::Theme(id.to_string()), Some(clip));
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_look_card(
        &mut self,
        rect: Rect,
        id: &str,
        look: &darky_render::theme::LookDef,
        clip: Rect,
        _inner_x: f32,
        _inner_w: f32,
        lang: Lang,
        msg: &crate::i18n::Msg,
    ) {
        let s = self.s();
        let active = self.config.preset == id;
        let hovered = self.hovered(&rect);
        let bg = if active {
            self.colors.accent_bg
        } else if hovered {
            self.colors.control_bg_hover
        } else {
            self.colors.control_bg
        };
        let border = if active {
            col(self.colors.accent, 0.72)
        } else {
            self.colors.control_border
        };
        self.bordered(rect.x, rect.y, rect.w, rect.h, 9.0 * s, bg, 1.0 * s, border);
        if let Some(text_clip) = rect.intersect(&clip) {
            let label = look_label(lang, id, msg);
            let label_rect = Rect::new(
                rect.x + 4.0 * s,
                rect.y + 7.0 * s,
                rect.w - 8.0 * s,
                14.0 * s,
            );
            self.text_aligned(
                label_rect,
                &label,
                10.5 * s,
                col(self.colors.fg, 1.0),
                FontFamily::Ui,
                active,
                Align::Center,
                Some(text_clip.tuple()),
            );
            let pct_rect = Rect::new(
                rect.x + 4.0 * s,
                rect.y + 22.0 * s,
                rect.w - 8.0 * s,
                12.0 * s,
            );
            self.text_aligned(
                pct_rect,
                &fmt_percent(lang, look.opacity),
                9.0 * s,
                self.colors.muted,
                FontFamily::Ui,
                false,
                Align::Center,
                Some(text_clip.tuple()),
            );
        }
        self.register(rect, HitAction::Look(id.to_string()), Some(clip));
    }

    #[allow(clippy::too_many_arguments)]
    fn row_label(
        &mut self,
        y: f32,
        label_x: f32,
        rtl: bool,
        text: &str,
        size: f32,
        color: [f32; 4],
        _small: f32,
        clip: Rect,
        row_h: f32,
    ) {
        let w = self.measure_w(text, FontFamily::Ui, size);
        let x = if rtl { label_x - w } else { label_x };
        let ty = y + (row_h - size * 1.35) * 0.5;
        self.text(
            x,
            ty,
            size,
            color,
            FontFamily::Ui,
            text,
            false,
            Some(clip.tuple()),
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn slider(
        &mut self,
        y: &mut f32,
        inner_x: f32,
        inner_w: f32,
        label_x: f32,
        rtl: bool,
        label: &str,
        value_text: &str,
        kind: SliderKind,
        value: f32,
        clip: Rect,
        _panel: Rect,
    ) {
        let s = self.s();
        let size = 11.5 * s;
        let label_w = self.measure_w(label, FontFamily::Ui, size);
        let val_w = self.measure_w(value_text, FontFamily::Ui, size);
        let ly = *y + 1.0 * s;
        if rtl {
            self.text(
                label_x - label_w,
                ly,
                size,
                col(self.colors.fg, 0.92),
                FontFamily::Ui,
                label,
                false,
                Some(clip.tuple()),
            );
            self.text(
                inner_x,
                ly,
                size,
                self.colors.muted,
                FontFamily::Ui,
                value_text,
                false,
                Some(clip.tuple()),
            );
        } else {
            self.text(
                label_x,
                ly,
                size,
                col(self.colors.fg, 0.92),
                FontFamily::Ui,
                label,
                false,
                Some(clip.tuple()),
            );
            self.text(
                inner_x + inner_w - val_w,
                ly,
                size,
                self.colors.muted,
                FontFamily::Ui,
                value_text,
                false,
                Some(clip.tuple()),
            );
        }
        let track_y = *y + 24.0 * s;
        let track_h = 4.0 * s;
        let track = Rect::new(inner_x, track_y, inner_w, track_h);
        let (min, max) = kind.range();
        let t = ((value - min) / (max - min)).clamp(0.0, 1.0);
        let full_track = Rect::new(inner_x, track_y - 8.0 * s, inner_w, 20.0 * s);
        self.rounded(
            track.x,
            track.y,
            track.w,
            track.h,
            2.0 * s,
            self.colors.track,
        );
        let fill_w = (track.w * t).max(track.h);
        self.rounded(
            track.x,
            track.y,
            fill_w.min(track.w),
            track.h,
            2.0 * s,
            col(self.colors.accent, 0.95),
        );
        let knob_size = 12.0 * s;
        let knob_x = (track.x + track.w * t - knob_size * 0.5).clamp(
            track.x - knob_size * 0.5 + 2.0 * s,
            track.right() - knob_size * 0.5 - 2.0 * s,
        );
        let knob_y = track.center_y() - knob_size * 0.5;
        self.rounded(
            knob_x,
            knob_y,
            knob_size,
            knob_size,
            knob_size * 0.5,
            col(self.colors.fg, 1.0),
        );
        self.register(full_track, HitAction::Slider(kind), Some(clip));
        *y += 42.0 * s;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_layout_metrics_snap_to_physical_pixels() {
        assert_eq!(snapped_layout_metrics(13.0, 1.0, 1.2), (13.0, 16.0));
        assert_eq!(snapped_layout_metrics(13.0, 1.25, 1.2), (16.0, 19.0));
        assert_eq!(snapped_layout_metrics(22.0, 1.0, 1.2), (22.0, 26.0));
        // Tiny or invalid sizes still keep a readable minimum cell height.
        assert_eq!(snapped_layout_metrics(2.0, 1.0, 1.2), (6.0, 7.0));
    }

    #[test]
    fn rtl_settings_panel_does_not_overlap_terminal() {
        let (overlay, panel, term) = panel_and_term_rects(980.0, 620.0, 1.0, true, true);
        assert!(!overlay);
        let panel = panel.expect("panel");
        assert_eq!(panel.x, 0.0);
        assert_eq!(panel.w, 340.0);
        assert_eq!(term.x, panel.right());
        assert_eq!(term.right(), 980.0);
        assert!(!term.intersects(&panel));

        let (_, ltr_panel, ltr_term) = panel_and_term_rects(980.0, 620.0, 1.0, true, false);
        let ltr_panel = ltr_panel.expect("panel");
        assert_eq!(ltr_panel.x, 640.0);
        assert_eq!(ltr_term.x, 0.0);
        assert_eq!(ltr_term.right(), ltr_panel.x);
        assert!(!ltr_term.intersects(&ltr_panel));

        // Narrow windows keep the terminal full-width under the overlay panel.
        let (overlay, panel, term) = panel_and_term_rects(640.0, 400.0, 1.0, true, true);
        assert!(overlay);
        assert_eq!(panel.expect("panel").x, 0.0);
        assert_eq!(term.x, 0.0);
        assert_eq!(term.w, 640.0);
    }
}
