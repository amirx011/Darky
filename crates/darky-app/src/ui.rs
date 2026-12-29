//! Scene construction for the native Darky UI and terminal viewport.

use crate::i18n::{
    fmt_arg, fmt_percent, fmt_px, fmt_ratio, look_label, messages, theme_label, Lang,
};
use crate::icons::{
    ICON_FLAG_CLOSE, ICON_FLAG_MAX, ICON_FLAG_MIN, ICON_FLAG_RESTORE, ICON_HOVER_FLAG_CLOSE,
    ICON_HOVER_FLAG_MAX, ICON_HOVER_FLAG_MIN, ICON_HOVER_FLAG_RESTORE, LOGO_SMALL_ID,
    WIN_CLOSE_HOVER_ID, WIN_CLOSE_ID, WIN_MAX_HOVER_ID, WIN_MAX_ID, WIN_MIN_HOVER_ID, WIN_MIN_ID,
    WIN_RESTORE_HOVER_ID, WIN_RESTORE_ID,
};
use crate::integrations::{palette_short, shell_display_name, shell_id_from_config};
use crate::{Selection, TabInfo};
use darky_render::theme::{theme_for_color, COLOR_THEMES, MODES, STARSHIP_THEMES};
use darky_render::{
    hex_to_rgb, rgba, Config, FontFamily, ImageDraw, PresetFile, Quad, Renderer, Scene, TextItem,
    TextSpan, ThemeDef,
};
use darky_term::{Color, CursorShape, Terminal};
use std::collections::HashMap;

/// Font families offered in Settings -> Terminal.
pub const FONT_FAMILIES: [&str; 3] = ["monospace", "JetBrainsMono Nerd Font", "JetBrains Mono"];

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SettingsTab {
    #[default]
    Appearance,
    Terminal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DropdownKind {
    Theme,
    Starship,
    Font,
}

#[derive(Clone, Debug)]
pub enum HitAction {
    NewTab,
    SplitRight,
    SplitDown,
    CloseTab(usize),
    ClosePane(usize),
    SelectTab(usize),
    SettingsToggle,
    SettingsClose,
    WinMin,
    WinMax,
    WinClose,
    Theme(String),
    ThemeMenuToggle,
    Mode(String),
    StarshipPick(String),
    StarshipMenuToggle,
    Look(String),
    Slider(SliderKind),
    SettingsTab(SettingsTab),
    FontMenuToggle,
    FontPick(String),
    ShellSelect(String),
    ShellInstallConfirm,
    ShellInstallCancel,
    Noop,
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
pub struct ScrollbarUi {
    pub tab_id: usize,
    pub track: Rect,
    pub thumb: Rect,
}

/// Thumb geometry for a vertical scrollbar. Offset 0 is the bottom (newest
/// output); `max_scroll` is the top (oldest scrollback).
fn scrollbar_thumb(
    track: Rect,
    rows: usize,
    max_scroll: usize,
    offset: usize,
    min_thumb: f32,
) -> Rect {
    let rows = rows.max(1) as f32;
    let max_scroll = max_scroll.max(1) as f32;
    let min_thumb = min_thumb.min(track.h);
    let fraction = rows / (rows + max_scroll);
    let thumb_h = (track.h * fraction).clamp(min_thumb, track.h);
    let progress = 1.0 - (offset as f32 / max_scroll).clamp(0.0, 1.0);
    let thumb_y = track.y + (track.h - thumb_h) * progress;
    Rect::new(track.x, thumb_y, track.w, thumb_h)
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
    pub settings_tab: SettingsTab,
    pub theme_menu_open: bool,
    pub starship_menu_open: bool,
    pub font_menu_open: bool,
    /// Scroll offset and maximum scroll for the currently open dropdown.
    pub dropdown_scroll: f32,
    pub max_dropdown_scroll: f32,
    /// Shell waiting for the user's install permission.
    pub shell_pending: Option<String>,
    /// Shell currently being installed in the background.
    pub shell_installing: Option<String>,
    /// Small status line at the bottom of the settings body: (text, is_error).
    pub settings_notice: Option<(String, bool)>,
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
    pub scrollbars: Vec<ScrollbarUi>,
    pub preedit: String,
    /// Whether the window is currently maximized (swaps maximize for restore).
    pub maximized: bool,
    /// Bitmask of window-control glyphs loaded from the system icon theme.
    pub window_icons: u8,
    /// Bitmask of window-control hover states with explicit sprite art.
    pub window_icon_hover_sprites: u8,
    /// Short-lived status message: `(text, is_error)`.
    pub toast: Option<(String, bool)>,
}

impl UiState {
    pub fn dropdown_open(&self) -> bool {
        self.theme_menu_open || self.starship_menu_open || self.font_menu_open
    }

    pub fn close_dropdowns(&mut self) {
        self.theme_menu_open = false;
        self.starship_menu_open = false;
        self.font_menu_open = false;
        self.dropdown_scroll = 0.0;
        self.max_dropdown_scroll = 0.0;
    }

    /// Dismiss the top-most Escape-closable surface. An open settings
    /// dropdown takes priority over the settings panel itself.
    pub fn escape(&mut self) -> bool {
        if self.dropdown_open() {
            self.close_dropdowns();
            return true;
        }
        if self.settings_open {
            self.settings_open = false;
            return true;
        }
        false
    }

    pub fn hit_at(&self, x: f32, y: f32) -> Option<&HitBox> {
        self.hits
            .iter()
            .rev()
            .find(|hit| hit.rect.contains(x, y) && hit.clip.is_none_or(|clip| clip.contains(x, y)))
    }
}

/// Minimal text-measurement interface used by layout and scene building.
/// `Renderer` implements it with the real glyph shaper; tests can supply a
/// deterministic headless measurer without creating a GPU device.
pub trait TextMeasure {
    fn family_name(&self, family: FontFamily) -> String;
    fn measure_text(&mut self, text: &str, family: FontFamily, font_size: f32) -> f32;
}

impl TextMeasure for Renderer {
    fn family_name(&self, family: FontFamily) -> String {
        match family {
            FontFamily::Mono => self.mono_family.clone(),
            FontFamily::Ui => self.ui_family.clone(),
        }
    }

    fn measure_text(&mut self, text: &str, family: FontFamily, font_size: f32) -> f32 {
        Renderer::measure_text(self, text, family, font_size)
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
        renderer: &mut dyn TextMeasure,
        text: &str,
        family: FontFamily,
        size: f32,
    ) -> f32 {
        let (fam, font_name) = match family {
            FontFamily::Mono => (1u8, renderer.family_name(family)),
            FontFamily::Ui => (0u8, renderer.family_name(family)),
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

/// Space reserved for system bars / display cutouts around the surface.
#[derive(Clone, Copy, Debug, Default)]
pub struct Insets {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

pub struct Layout {
    pub scale: f32,
    pub width: f32,
    pub height: f32,
    pub insets: Insets,
    /// Total height of the title bar plus the toolbar.
    pub topbar_h: f32,
    pub titlebar_h: f32,
    pub toolbar_h: f32,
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

impl Layout {
    pub fn content_x(&self) -> f32 {
        self.insets.left
    }

    pub fn content_w(&self) -> f32 {
        (self.width - self.insets.left - self.insets.right).max(1.0)
    }
}

pub const TITLEBAR_BASE_H: f32 = 34.0;
pub const TOOLBAR_BASE_H: f32 = 40.0;

/// Heights of the two top bars: the window title bar (same colour as the page)
/// and the slightly lighter toolbar carrying tabs, new-tab and settings.
pub fn topbar_heights(scale: f32) -> (f32, f32) {
    (TITLEBAR_BASE_H * scale, TOOLBAR_BASE_H * scale)
}

fn titlebar_logo_rect(
    content_x: f32,
    content_w: f32,
    top: f32,
    title_h: f32,
    margin: f32,
    scale: f32,
    rtl: bool,
) -> Rect {
    let logo_sz = (title_h - 6.0 * scale).clamp(22.0 * scale, 30.0 * scale);
    let x = content_x
        + if rtl {
            content_w - margin - logo_sz
        } else {
            margin
        };
    let y = top + (title_h - logo_sz) * 0.5;
    Rect::new(x, y, logo_sz, logo_sz)
}

fn panel_and_term_rects(
    width: f32,
    height: f32,
    scale: f32,
    settings_open: bool,
    rtl: bool,
    insets: Insets,
) -> (bool, Option<Rect>, Rect) {
    let (title_h, tool_h) = topbar_heights(scale);
    let topbar_h = title_h + tool_h;
    let content_x = insets.left;
    let content_w = (width - insets.left - insets.right).max(1.0);
    let top = insets.top + topbar_h;
    let body_h = (height - top - insets.bottom).max(1.0);
    let settings_w = (340.0 * scale).min(content_w * 0.92);
    let settings_overlay = content_w < 760.0 * scale;
    let panel = if settings_open {
        let x = content_x + if rtl { 0.0 } else { content_w - settings_w };
        Some(Rect::new(x, top, settings_w, body_h))
    } else {
        None
    };
    let term_w = if settings_open && !settings_overlay {
        content_w - settings_w
    } else {
        content_w
    };
    let term_x = if rtl && settings_open && !settings_overlay {
        content_x + settings_w
    } else {
        content_x
    };
    let term = Rect::new(term_x, top, term_w, body_h);
    (settings_overlay, panel, term)
}

/// Snap the layout font size and cell height to physical pixels so glyphs
/// and cell backgrounds share one crisp grid at every DPI scale.
fn snapped_layout_metrics(font_size: f32, scale: f32, line_height: f32) -> (f32, f32) {
    let font_px = (font_size * scale).round().max(6.0);
    let cell_h = (font_px * line_height).round().max(font_px);
    (font_px, cell_h)
}

/// Snap the measured monospace advance to the same integer pixel advance
/// that hinted shaping uses. `ceil()` would leave a one pixel gap per glyph
/// whenever the fractional advance is below .5 (for example 14px -> 8.4),
/// making ASCII runs drift out of their cells.
fn snapped_cell_width(probe: f32, font_px: f32) -> f32 {
    if probe.is_finite() && probe > 0.0 {
        probe.round().max(1.0)
    } else {
        (font_px * 0.6).round().max(1.0)
    }
}

#[allow(clippy::too_many_arguments)]
pub fn compute_layout(
    renderer: &mut dyn TextMeasure,
    width: f32,
    height: f32,
    scale: f32,
    config: &Config,
    settings_open: bool,
    rtl: bool,
    insets: Insets,
) -> Layout {
    let (titlebar_h, toolbar_h) = topbar_heights(scale);
    let topbar_h = titlebar_h + toolbar_h;
    let (font_px, cell_h) = snapped_layout_metrics(config.font_size, scale, config.line_height);
    let probe = renderer.measure_text("M", FontFamily::Mono, font_px);
    let cell_w = snapped_cell_width(probe, font_px);
    let pad = config.padding * scale;
    let (settings_overlay, panel, term) =
        panel_and_term_rects(width, height, scale, settings_open, rtl, insets);
    Layout {
        scale,
        width,
        height,
        insets,
        topbar_h,
        titlebar_h,
        toolbar_h,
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

fn display_cwd(path: &str) -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    if !home.is_empty() {
        if path == home {
            return "~".to_string();
        }
        let prefix = format!("{home}/");
        if let Some(rest) = path.strip_prefix(&prefix) {
            return format!("~/{rest}");
        }
    }
    path.to_string()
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

/// Foreground colour that stays readable on a solid accent button.
fn accent_foreground_rgb(accent: [u8; 3]) -> [u8; 3] {
    let sum: u32 = accent.iter().map(|v| *v as u32).sum();
    if sum > 3 * 165 {
        [12, 18, 26]
    } else {
        [255, 255, 255]
    }
}

fn accent_foreground(accent: [u8; 3]) -> [f32; 4] {
    col(accent_foreground_rgb(accent), 1.0)
}

/// Width of the four-swatch theme chip at a given chip height.
fn swatch_chip_width(h: f32) -> f32 {
    h * 1.6
}

fn selection_colors(theme: &ThemeDef) -> ([u8; 3], [u8; 3]) {
    (
        hex_to_rgb(&theme.selection_background),
        hex_to_rgb(&theme.selection_foreground),
    )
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
            mix_rgb(bg, [0, 0, 0], 0.22)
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

/// How a terminal run is shaped. ASCII cells are monospace and can share one
/// buffer; other glyphs are pinned to the cells they own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RunKind {
    Ascii,
    Cell,
    Rtl,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RunStyle {
    fg: [u8; 3],
    bg: [u8; 3],
    bold: bool,
    italic: bool,
    reverse: bool,
    dim: bool,
    selected: bool,
}

struct TermRun {
    start: usize,
    end: usize,
    kind: RunKind,
    text: String,
    style: RunStyle,
}

/// Clip rectangle for a shaped terminal run.
///
/// ASCII runs shape across their cells and only clip to the viewport. RTL runs
/// stay inside their own cells. Single-cell glyphs (fallback fonts, emoji,
/// Nerd Icons) clip to the row band but may overflow horizontally inside the
/// viewport, because icon glyphs are wider than one monospace cell.
fn run_clip_rect(
    kind: RunKind,
    clip: Rect,
    x: f32,
    w: f32,
    row_y: f32,
    cell_h: f32,
) -> Option<Rect> {
    match kind {
        RunKind::Ascii => Some(clip),
        RunKind::Cell => clip.intersect(&Rect::new(clip.x, row_y, clip.w, cell_h)),
        RunKind::Rtl => clip.intersect(&Rect::new(x, row_y, w, cell_h)),
    }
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

/// Pick a contiguous window of tabs around `active` that fits in `region_w`.
fn visible_tab_window(widths: &[f32], gap: f32, region_w: f32, active: usize) -> (usize, usize) {
    let n = widths.len();
    if n == 0 {
        return (0, 0);
    }
    let active = active.min(n - 1);
    let total: f32 = widths.iter().sum::<f32>() + gap * n.saturating_sub(1) as f32;
    if total <= region_w + 0.5 {
        return (0, n);
    }
    let mut start = active;
    let mut end = active + 1;
    let mut used = widths[active].min(region_w);
    loop {
        let mut added = false;
        if end < n {
            let w = widths[end].min(region_w);
            if used + gap + w <= region_w + 0.5 {
                used += gap + w;
                end += 1;
                added = true;
            }
        }
        if start > 0 {
            let w = widths[start - 1].min(region_w);
            if used + gap + w <= region_w + 0.5 {
                used += gap + w;
                start -= 1;
                added = true;
            }
        }
        if !added {
            break;
        }
    }
    (start, end)
}

/// Lay visible tabs out inside `region`, left-to-right or right-to-left.
fn layout_tab_rects(
    widths: &[f32],
    gap: f32,
    region: Rect,
    ty: f32,
    tab_h: f32,
    rtl: bool,
    active: usize,
) -> Vec<(usize, Rect)> {
    let widths: Vec<f32> = widths.iter().map(|w| w.min(region.w).max(0.0)).collect();
    let (first, last) = visible_tab_window(&widths, gap, region.w, active);
    let mut out = Vec::with_capacity(last.saturating_sub(first));
    let mut pos = if rtl { region.right() } else { region.x };
    for (i, w) in widths.iter().enumerate().take(last).skip(first) {
        let x = if rtl {
            pos -= *w;
            pos
        } else {
            let x = pos;
            pos += *w + gap;
            x
        };
        if rtl {
            pos -= gap;
        }
        out.push((i, Rect::new(x, ty, *w, tab_h)));
    }
    out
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
    pub group: usize,
    pub cwd: &'a str,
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

fn palette_total_height(item_count: usize, row_h: f32, s: f32) -> f32 {
    let max_rows = item_count.clamp(1, 8);
    let footer = if item_count > 8 { 26.0 * s } else { 0.0 };
    52.0 * s + max_rows as f32 * row_h + 10.0 * s + footer
}

#[derive(Clone, Debug)]
struct DropdownItem {
    id: String,
    label: String,
    sub: String,
    swatches: Option<[String; 4]>,
}

#[derive(Default)]
struct SettingsAnchors {
    theme: Option<Rect>,
    starship: Option<Rect>,
    font: Option<Rect>,
}

fn dropdown_full_height(item_count: usize, s: f32) -> f32 {
    let pad = 4.0 * s;
    let item_h = 30.0 * s;
    item_count as f32 * item_h + pad * 2.0
}

/// Place a dropdown menu below its button, flipping above when the body is
/// too short, and clamp its height to the scrollable body rect so it can
/// scroll internally instead of being clipped with unreachable items.
fn dropdown_menu_rect(button: Rect, item_count: usize, body: Rect, s: f32) -> Rect {
    let menu_h = dropdown_full_height(item_count, s);
    let gap = 4.0 * s;
    let bounds = body.inset(0.0, 4.0 * s);
    let menu_h = menu_h.min(bounds.h.max(1.0));
    let below = button.bottom() + gap;
    let above = button.y - gap - menu_h;
    let top = if below + menu_h <= bounds.bottom() {
        below
    } else if above >= bounds.y && above + menu_h <= bounds.bottom() {
        above
    } else {
        (bounds.bottom() - menu_h).max(bounds.y)
    };
    Rect::new(button.x, top, button.w, menu_h)
}

fn dropdown_item_rect(menu: Rect, index: usize, scroll: f32, s: f32) -> Rect {
    let pad = 4.0 * s;
    let item_h = 30.0 * s;
    Rect::new(
        menu.x + pad,
        menu.y + pad + index as f32 * item_h - scroll,
        (menu.w - pad * 2.0).max(1.0),
        item_h,
    )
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
    pub renderer: &'a mut dyn TextMeasure,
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
    pub overlays: FrameOverlays<'a>,
    colors: Colors,
    new_hits: Vec<HitBox>,
    quad_clip: Option<Rect>,
    ui_layer: bool,
    /// When true, quads/text go to the top-most overlay pass so dropdowns and
    /// modals cover the UI text painted underneath them.
    overlay_layer: bool,
    /// Tooltip and toast pass rendered after all other overlay text.
    top_layer: bool,
    modal_open: bool,
    hover_suppressed: bool,
}

fn pane_scrollbar_track(rect: Rect, pad: f32, s: f32) -> Rect {
    let bar_w = 6.0 * s;
    let x = rect.right() - bar_w - (pad * 0.5).max(2.0 * s);
    Rect::new(x, rect.y, bar_w, rect.h)
}

fn pane_close_button_rect(rect: Rect, pad: f32, s: f32, rtl: bool) -> Rect {
    let size = 20.0 * s;
    let track = pane_scrollbar_track(rect, pad, s);
    let x = if rtl {
        rect.x + 6.0 * s
    } else {
        // Keep the button clear of the scrollbar lane even at small padding.
        (track.x - 4.0 * s - size).max(rect.x + 6.0 * s)
    };
    let y = rect.y + 6.0 * s;
    Rect::new(x, y, size, size)
}

impl<'a> FrameBuilder<'a> {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        renderer: &'a mut dyn TextMeasure,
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
            overlays,
            colors,
            new_hits: Vec::new(),
            quad_clip: None,
            ui_layer: false,
            overlay_layer: false,
            top_layer: false,
            modal_open: false,
            hover_suppressed: false,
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

    /// Keep the end of a long single-line input visible, marking the hidden
    /// prefix with a leading ellipsis.
    fn fit_input_tail(&mut self, text: &str, family: FontFamily, size: f32, max_w: f32) -> String {
        if max_w <= 0.0 {
            return String::new();
        }
        if self.measure_w(text, family, size) <= max_w {
            return text.to_string();
        }
        let chars: Vec<char> = text.chars().collect();
        let mut start = chars.len();
        while start > 0 {
            let candidate = format!("…{}", chars[start - 1..].iter().collect::<String>());
            if self.measure_w(&candidate, family, size) > max_w {
                break;
            }
            start -= 1;
        }
        if start == chars.len() {
            "…".to_string()
        } else {
            format!("…{}", chars[start..].iter().collect::<String>())
        }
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
        !self.hover_suppressed && self.ui.hover.is_some_and(|(x, y)| rect.contains(x, y))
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
        if self.top_layer {
            self.scene.top_overlay(quad);
        } else if self.overlay_layer {
            self.scene.overlay(quad);
        } else if self.ui_layer {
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

    fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, width: f32, color: [f32; 4]) {
        let dx = x2 - x1;
        let dy = y2 - y1;
        let len = dx.hypot(dy);
        if len <= f32::EPSILON || width <= 0.0 {
            return;
        }
        let cx = (x1 + x2) * 0.5;
        let cy = (y1 + y2) * 0.5;
        self.push_quad(
            Quad::rect(cx - len * 0.5, cy - width * 0.5, len, width, color)
                .rounded(width * 0.5)
                .rotated(dy.atan2(dx)),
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
        if self.top_layer {
            self.scene.top_overlay_text(item);
        } else if self.overlay_layer {
            self.scene.overlay_text(item);
        } else if self.ui_layer {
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
        self.ui.scrollbars.clear();
        self.ui.panel_rect = None;
        self.ui.term_rect = None;
        self.ui.tooltip_rect = None;
        self.ui.tooltip_text = None;
        self.ui.grid = None;

        self.modal_open = self.overlays.palette.is_some()
            || self.overlays.paste_confirm
            || self.ui.shell_pending.is_some()
            || self.ui.shell_installing.is_some();
        self.hover_suppressed = self.modal_open;
        self.ui_layer = false;
        self.overlay_layer = false;
        self.top_layer = false;
        self.draw_topbar();
        let term_rect = self.layout.term;
        let c_bg = self.colors.bg;
        let panes = self.panes;
        if panes.is_empty() {
            self.quad(
                term_rect.x,
                term_rect.y,
                term_rect.w,
                term_rect.h,
                col(c_bg, self.layout.bg_alpha),
            );
        }
        for pane in panes.iter().filter(|pane| !pane.focused) {
            self.draw_terminal(pane.tab_id, pane.rect, pane.term, pane.selection, false);
        }
        for pane in panes.iter().filter(|pane| pane.focused) {
            self.draw_terminal(pane.tab_id, pane.rect, pane.term, pane.selection, true);
        }
        self.ui_layer = true;
        self.draw_scrollbars();
        self.draw_split_handles();
        self.draw_pane_close_buttons();
        if let Some(panel) = self.layout.panel {
            self.draw_settings(panel);
        }
        if self.overlays.search.is_some() {
            self.draw_search_bar();
        }
        // Modals and the command palette live above the UI layer, while
        // tooltips and toasts get a final pass so lower overlay text can never
        // bleed over their backgrounds.
        self.hover_suppressed = false;
        self.overlay_layer = true;
        if self.overlays.palette.is_some() {
            self.draw_palette();
        }
        if self.overlays.paste_confirm {
            self.draw_paste_modal();
        }
        if self.ui.shell_pending.is_some() || self.ui.shell_installing.is_some() {
            self.draw_shell_modal(full);
        }
        self.overlay_layer = false;
        self.top_layer = true;
        self.draw_tooltip();
        self.draw_toast();
        self.top_layer = false;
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

    fn draw_topbar(&mut self) {
        let s = self.s();
        let ox = self.layout.content_x();
        let w = self.layout.content_w();
        let title_h = self.layout.titlebar_h;
        let top = self.layout.insets.top;
        let tool_y = top + title_h;
        let tool_h = self.layout.toolbar_h;
        let h = self.layout.topbar_h;
        let c = self.colors;
        let rtl = self.layout.rtl;

        self.ui.topbar_rect = Some(Rect::new(ox, top, w, h));
        // First bar: the window title bar shares the terminal page colour.
        self.quad(ox, top, w, title_h, col(c.bg, self.layout.bg_alpha));
        // Second bar: tools, settings and tabs sit on a slightly lighter strip.
        let tool_bg = if c.light {
            mix_rgb(c.bg, [255, 255, 255], 0.35)
        } else {
            mix_rgb(c.bg, [255, 255, 255], 0.075)
        };
        self.quad(ox, tool_y, w, tool_h, col(tool_bg, self.layout.bg_alpha));
        self.quad(ox, top + h - 1.0 * s, w, 1.0 * s, c.control_border);

        let margin = 10.0 * s;

        // ── Title bar: icon mark + window controls ──────
        {
            let logo = titlebar_logo_rect(ox, w, top, title_h, margin, s, rtl);
            self.scene.images.push(ImageDraw {
                image_id: LOGO_SMALL_ID as u64,
                x: logo.x,
                y: logo.y,
                w: logo.w,
                h: logo.h,
                uv: [0.0, 0.0, 1.0, 1.0],
                alpha: 1.0,
                clip: [0.0, 0.0, self.layout.width, self.layout.height],
            });

            // Window controls match the desktop: KDE decorations paint their
            // own Breeze/Vinyl vector buttons (Aurorae assets load as images),
            // while GTK/GNOME desktops use the active icon theme. The 20-unit
            // button, 4-unit gap and 4-unit edge margin match the Breeze/Vinyl
            // titlebar metrics; hover paints the themed circle (red for close)
            // and swaps in the knocked-out glyph.
            let ctrl_sz = 20.0 * s;
            let ctrl_gap = 4.0 * s;
            let controls_w = ctrl_sz * 3.0 + ctrl_gap * 2.0;
            let controls_x = ox
                + if rtl {
                    4.0 * s
                } else {
                    w - 4.0 * s - controls_w
                };
            let ctrl_y = top + (title_h - ctrl_sz) * 0.5;
            let unit = ctrl_sz / 20.0;
            let stroke = 1.01 * unit;
            let maximized = self.ui.maximized;
            let icon_flags = self.ui.window_icons;
            let hover_flags = self.ui.window_icon_hover_sprites;
            let msg = self.msg();
            let actions = [HitAction::WinMin, HitAction::WinMax, HitAction::WinClose];
            for (i, action) in actions.iter().enumerate() {
                let bx = controls_x + i as f32 * (ctrl_sz + ctrl_gap);
                let rect = Rect::new(bx, ctrl_y, ctrl_sz, ctrl_sz);
                let is_close = i == 2;
                let hovered = self.hovered(&rect);
                let label = match i {
                    0 => msg.minimize,
                    1 if maximized => msg.restore,
                    1 => msg.maximize,
                    _ => msg.close,
                };
                if hovered {
                    self.tooltip_under(rect, label);
                }
                let (img_id, hover_id, has_icon, has_hover_sprite) = match (i, maximized) {
                    (0, _) => (
                        WIN_MIN_ID,
                        WIN_MIN_HOVER_ID,
                        icon_flags & ICON_FLAG_MIN != 0,
                        hover_flags & ICON_HOVER_FLAG_MIN != 0,
                    ),
                    (1, true) => (
                        WIN_RESTORE_ID,
                        WIN_RESTORE_HOVER_ID,
                        icon_flags & ICON_FLAG_RESTORE != 0,
                        hover_flags & ICON_HOVER_FLAG_RESTORE != 0,
                    ),
                    (1, false) => (
                        WIN_MAX_ID,
                        WIN_MAX_HOVER_ID,
                        icon_flags & ICON_FLAG_MAX != 0,
                        hover_flags & ICON_HOVER_FLAG_MAX != 0,
                    ),
                    _ => (
                        WIN_CLOSE_ID,
                        WIN_CLOSE_HOVER_ID,
                        icon_flags & ICON_FLAG_CLOSE != 0,
                        hover_flags & ICON_HOVER_FLAG_CLOSE != 0,
                    ),
                };
                let (glyph, fill) = if hovered {
                    let fill = if is_close {
                        [218.0 / 255.0, 68.0 / 255.0, 83.0 / 255.0, 1.0]
                    } else {
                        col(self.colors.fg, 1.0)
                    };
                    (col(self.colors.bg, 1.0), Some(fill))
                } else {
                    (col(self.colors.fg, 0.9), None)
                };
                let explicit_hover_sprite = has_icon && has_hover_sprite;
                let cx = rect.center_x();
                let cy = rect.center_y();
                let radius = 9.0 * unit;
                if let Some(fill) = fill {
                    // Aurorae hover sprites already carry their own state
                    // artwork; skip the generic circle so it cannot obscure it.
                    if !explicit_hover_sprite {
                        self.rounded(
                            cx - radius,
                            cy - radius,
                            radius * 2.0,
                            radius * 2.0,
                            radius,
                            fill,
                        );
                    }
                }
                if has_icon {
                    self.scene.images.push(ImageDraw {
                        image_id: if hovered { hover_id } else { img_id } as u64,
                        x: rect.x,
                        y: rect.y,
                        w: rect.w,
                        h: rect.h,
                        uv: [0.0, 0.0, 1.0, 1.0],
                        alpha: 1.0,
                        clip: [0.0, 0.0, self.layout.width, self.layout.height],
                    });
                } else {
                    // Breeze's 0..18 symbol coordinates map onto the centre.
                    let pt = |px: f32, py: f32| (cx + (px - 9.0) * unit, cy + (py - 9.0) * unit);
                    let mut seg = |a: (f32, f32), b: (f32, f32)| {
                        let (x1, y1) = pt(a.0, a.1);
                        let (x2, y2) = pt(b.0, b.1);
                        self.line(x1, y1, x2, y2, stroke, glyph);
                    };
                    match i {
                        0 => {
                            seg((4.0, 7.0), (9.0, 12.0));
                            seg((9.0, 12.0), (14.0, 7.0));
                        }
                        1 if maximized => {
                            for (a, b) in [
                                ((4.0, 9.0), (9.0, 4.0)),
                                ((9.0, 4.0), (14.0, 9.0)),
                                ((14.0, 9.0), (9.0, 14.0)),
                                ((9.0, 14.0), (4.0, 9.0)),
                            ] {
                                seg(a, b);
                            }
                        }
                        1 => {
                            seg((4.0, 11.0), (9.0, 6.0));
                            seg((9.0, 6.0), (14.0, 11.0));
                        }
                        _ => {
                            seg((5.0, 5.0), (13.0, 13.0));
                            seg((13.0, 5.0), (5.0, 13.0));
                        }
                    }
                }
                self.register(rect, action.clone(), None);
            }

            // Current working directory in the title bar.
            let cwd = self
                .panes
                .iter()
                .find(|pane| pane.focused)
                .map(|pane| pane.cwd)
                .or_else(|| self.tabs.get(self.active).map(|tab| tab.cwd))
                .unwrap_or("");
            if !cwd.is_empty() {
                let ctrl_edge = if rtl {
                    controls_x + controls_w
                } else {
                    controls_x
                };
                let (area_x, area_w) = if rtl {
                    let x = ctrl_edge + 12.0 * s;
                    (x, (logo.x - 12.0 * s - x).max(0.0))
                } else {
                    let x = logo.right() + 12.0 * s;
                    (x, (ctrl_edge - 12.0 * s - x).max(0.0))
                };
                if area_w > 24.0 * s {
                    let label = display_cwd(cwd);
                    let size = 12.0 * s;
                    let text = self.elide(&label, FontFamily::Ui, size, area_w);
                    let rect = Rect::new(area_x, top, area_w, title_h);
                    self.text_aligned(
                        rect,
                        &text,
                        size,
                        col(c.fg, 0.72),
                        FontFamily::Ui,
                        false,
                        Align::Center,
                        Some(rect.tuple()),
                    );
                }
            }
        }

        // ── Toolbar: settings, new tab and tabs ─────
        let icon_btn = (tool_h - 6.0 * s).clamp(22.0 * s, 30.0 * s);
        let btn_y = tool_y + (tool_h - icon_btn) * 0.5;

        // Settings toggle.
        let settings_x = ox + if rtl { margin } else { w - margin - icon_btn };
        let settings_rect = Rect::new(settings_x, btn_y, icon_btn, icon_btn);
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
        let step = icon_btn + 4.0 * s;
        let slot_x = |offset: usize| -> f32 {
            if rtl {
                settings_x + offset as f32 * step
            } else {
                settings_x - offset as f32 * step
            }
        };
        let new_x = slot_x(1);
        let new_rect = Rect::new(new_x, btn_y, icon_btn, icon_btn);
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

        // Split buttons sit right next to the new-tab button.
        for (offset, columns) in [(2usize, true), (3usize, false)] {
            let rect = Rect::new(slot_x(offset), btn_y, icon_btn, icon_btn);
            let hover = self.hovered(&rect);
            if hover {
                self.rounded(
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    8.0 * s,
                    self.colors.control_bg_hover,
                );
            }
            let color = if hover {
                col(self.colors.fg, 1.0)
            } else {
                self.colors.muted
            };
            let fw = 14.0 * s;
            let fh = 12.0 * s;
            let fx = rect.center_x() - fw * 0.5;
            let fy = rect.center_y() - fh * 0.5;
            let stroke = 1.5 * s;
            self.line(fx, fy, fx + fw, fy, stroke, color);
            self.line(fx, fy + fh, fx + fw, fy + fh, stroke, color);
            self.line(fx, fy, fx, fy + fh, stroke, color);
            self.line(fx + fw, fy, fx + fw, fy + fh, stroke, color);
            if columns {
                self.line(fx + fw * 0.5, fy, fx + fw * 0.5, fy + fh, stroke, color);
            } else {
                self.line(fx, fy + fh * 0.5, fx + fw, fy + fh * 0.5, stroke, color);
            }
            if hover {
                let label = if columns {
                    self.msg().split_right
                } else {
                    self.msg().split_down
                };
                self.tooltip_under(rect, label);
            }
            let action = if columns {
                HitAction::SplitRight
            } else {
                HitAction::SplitDown
            };
            self.register(rect, action, None);
        }

        let last_icon_x = slot_x(3);

        // Tabs.
        let tabs_left = if rtl {
            last_icon_x + icon_btn + 8.0 * s
        } else {
            ox + margin
        };
        let tabs_right = if rtl {
            ox + w - margin
        } else {
            last_icon_x - 8.0 * s
        };
        let tabs_region = Rect::new(tabs_left, tool_y, (tabs_right - tabs_left).max(0.0), tool_h);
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
        let ty = region.y + (region.h - tab_h) * 0.5;
        let widths: Vec<f32> = (0..n)
            .map(|i| tab_w.unwrap_or(natural[i]).min(max_w))
            .collect();
        let rtl = self.layout.rtl;
        let displayed = layout_tab_rects(&widths, gap, region, ty, tab_h, rtl, self.active);
        let mut hover_tab = None;
        for (i, rect) in &displayed {
            let i = *i;
            let rect = *rect;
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
            let folder_w = 13.0 * s;
            let fx = if rtl {
                rect.right() - pad_l - folder_w
            } else {
                rect.x + pad_l
            };
            let fy = rect.center_y() - 5.0 * s;
            let folder = if active {
                col(self.colors.accent, 0.95)
            } else {
                col(self.colors.fg, 0.62)
            };
            self.rounded(fx + 5.0 * s, fy, 6.0 * s, 3.0 * s, 1.0 * s, folder);
            self.rounded(fx, fy + 2.0 * s, folder_w, 8.0 * s, 2.0 * s, folder);
            // Close button.
            let close_rect = if rtl {
                Rect::new(
                    rect.x + pad_r,
                    rect.center_y() - close_w * 0.5,
                    close_w,
                    close_w,
                )
            } else {
                Rect::new(
                    rect.right() - pad_r - close_w,
                    rect.center_y() - close_w * 0.5,
                    close_w,
                    close_w,
                )
            };
            // Title between the close button and the folder icon.
            let (tx, title_right) = if rtl {
                let left = close_rect.right() + 4.0 * s;
                let right = fx - icon_gap;
                (left, right)
            } else {
                let left = fx + icon_w + icon_gap;
                let right = close_rect.x - 2.0 * s;
                (left, right)
            };
            let title_avail = (title_right - tx).max(0.0);
            let fallback = self.msg().default_tab;
            let title = if self.tabs[i].title.is_empty() {
                fallback
            } else {
                self.tabs[i].title
            };
            if title_avail > 1.0 || title.is_empty() {
                let clip = Rect::new(tx - 1.0, rect.y, title_avail + 2.0, rect.h);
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
            }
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
                    let tx = displayed
                        .iter()
                        .find(|(idx, _)| *idx == i)
                        .map(|(_, rect)| rect.x)
                        .unwrap_or(region.x);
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
                    let tip = Rect::new(
                        tip_x,
                        self.layout.insets.top + self.layout.topbar_h + 6.0 * s,
                        tip_w,
                        tip_h,
                    );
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
        if self.hover_suppressed || self.modal_open {
            return;
        }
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
        let (sel_bg, sel_fg) = selection_colors(self.theme);

        // Inline graphics placements (current screen only).
        let on_alt = term.is_alt_screen();
        let oldest = term
            .scrolled_lines
            .saturating_sub(term.scrollback_len() as u64);
        let mut placements: Vec<_> = term
            .graphics
            .placements
            .iter()
            .filter(|p| {
                !p.hidden && p.alt_screen == on_alt && (p.alt_screen || p.abs_row >= oldest)
            })
            .collect();
        placements.sort_by_key(|p| p.z_index);
        for placement in placements {
            let Some(image) = term.graphics.images.get(&placement.image_id) else {
                continue;
            };
            if image.width == 0 || image.height == 0 {
                continue;
            }
            let px = ox + placement.cell_x as f32 * cell_w + placement.x_offset as f32;
            let top = term.scrolled_lines as i64 - term.scroll_offset as i64;
            let row = placement.abs_row as i64 - top;
            let py = oy + row as f32 * cell_h + placement.y_offset as f32;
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
                (image.width as f32, image.height as f32)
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
            // not have a monospace advance equal to `cell_w`. Each glyph is
            // still pinned to its own cell so it cannot shift the rest of the
            // row, but a Nerd Font icon can be wider than one cell and must be
            // allowed to overflow horizontally into the viewport.
            let clip_rect = run_clip_rect(run.kind, clip, x, w, row_y, cell_h);
            let Some(clip_rect) = clip_rect else { return };
            scene.text(TextItem {
                x,
                y: row_y,
                font_size: font_px,
                line_height: cell_h,
                family: FontFamily::Mono,
                spans: vec![TextSpan {
                    text: run.text,
                    color: col(run.style.fg, 1.0),
                    bold: run.style.bold,
                    italic: run.style.italic,
                }],
                width: None,
                clip: Some(clip_rect.tuple()),
            });
        };

        let blink_on = self.blink_on;
        let cursor_visible = term.cursor_visible;
        let cursor_shape = term.cursor_shape;
        let style_of = |row: usize, col_i: usize, cell: &darky_term::Cell| -> RunStyle {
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
            if block_cursor_cell(
                focused,
                scroll,
                cursor_visible,
                row,
                col_i,
                cursor,
                cursor_shape,
            ) && blink_on
            {
                fg_rgb = c_bg;
            }
            RunStyle {
                fg: fg_rgb,
                bg: bg_rgb,
                bold: attrs.bold,
                italic: attrs.italic,
                reverse: attrs.reverse,
                dim: attrs.dim,
                selected,
            }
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
                    self.quad(x, row_y, cw, cell_h, col(sel_bg, 1.0));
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
                // Block cursor inversion is part of the visual style, so it
                // participates in run merging and glyph colouring.
                let style = style_of(row, col_i, cell);
                if is_blank {
                    // Keep spaces inside a short contiguous RTL phrase in the
                    // same text run so cosmic-text applies BiDi shaping across
                    // the whole phrase instead of reversing each word
                    // separately. Wide gaps (tabular output) and style changes
                    // must split the run so columns stay at their own cells.
                    let joins_rtl_phrase = run.as_ref().is_some_and(|prev| {
                        prev.kind == RunKind::Rtl && prev.style == style && {
                            let mut spaces = 1usize;
                            let mut next = None;
                            for (offset, candidate) in line.cells.iter().enumerate().skip(col_i + 1)
                            {
                                if candidate.is_spacer() {
                                    next = Some((offset, candidate));
                                    break;
                                }
                                if candidate.ch == ' ' && candidate.extra.is_none() {
                                    spaces += 1;
                                    if spaces > 2 {
                                        break;
                                    }
                                } else {
                                    next = Some((offset, candidate));
                                    break;
                                }
                            }
                            spaces <= 2
                                && next.is_some_and(|(offset, candidate)| {
                                    !candidate.is_spacer()
                                        && is_rtl_char(candidate.ch)
                                        && style_of(row, offset, candidate) == prev.style
                                })
                        }
                    });
                    if joins_rtl_phrase {
                        if let Some(prev) = &mut run {
                            prev.text.push(' ');
                            prev.end = col_i + span;
                        }
                        continue;
                    }
                    flush_run(
                        self.scene, &mut run, row_y, ox, cell_w, font_px, cell_h, var_clip,
                    );
                    continue;
                }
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
                    Some(prev) => kind != RunKind::Cell && prev.kind == kind && prev.style == style,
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
                        style,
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
        // IME preedit sits on top of the cursor cell until committed. It is
        // only meaningful at the live viewport (not when scrolled back) and is
        // drawn on the UI layer so it cannot collide with terminal glyphs.
        if scroll == 0 && !self.ui.preedit.is_empty() {
            let cx = ox + cursor.0 as f32 * cell_w;
            let cy = oy + cursor.1 as f32 * cell_h;
            let w = (self.ui.preedit.chars().count() as f32 * cell_w)
                .max(cell_w)
                .min((cols as f32 - cursor.0 as f32).max(1.0) * cell_w);
            let preedit_rect = Rect::new(cx, cy, w, cell_h);
            let hidden_by_panel = self.layout.settings_overlay
                && self
                    .layout
                    .panel
                    .is_some_and(|panel| preedit_rect.intersects(&panel));
            if !hidden_by_panel {
                let previous_ui_layer = self.ui_layer;
                let previous_overlay_layer = self.overlay_layer;
                let previous_top_layer = self.top_layer;
                self.ui_layer = true;
                self.overlay_layer = false;
                self.top_layer = false;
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
                self.ui_layer = previous_ui_layer;
                self.overlay_layer = previous_overlay_layer;
                self.top_layer = previous_top_layer;
            }
        }

        // Cursor.
        if scroll == 0 && term.cursor_visible && self.blink_on {
            let cx = ox + cursor.0 as f32 * cell_w;
            let cy = oy + cursor.1 as f32 * cell_h;
            let cursor_span = term
                .view_line(cursor.1, scroll)
                .and_then(|line| line.cells.get(cursor.0))
                .map(|c| if c.width >= 2 { 2.0 } else { 1.0 })
                .unwrap_or(1.0);
            let cursor_w = cell_w * cursor_span;
            let rect = Rect::new(cx, cy, cursor_w, cell_h);
            let visible = rect.intersects(&var_clip);
            if visible && cursor.0 < cols && cursor.1 < rows {
                let cursor_col = col(cursor_color, 0.9);
                match term.cursor_shape {
                    CursorShape::Block => {
                        // Quads are drawn before glyphs, so the cell text is
                        // rendered in the background color on top of this block.
                        self.quad(cx, cy, cursor_w, cell_h, col(cursor_color, 1.0));
                    }
                    CursorShape::Bar => {
                        let w = 2.0 * self.s();
                        self.quad(cx, cy, w, cell_h, cursor_col);
                    }
                    CursorShape::Underline => {
                        let h = (2.0 * self.s()).max(2.0);
                        self.quad(cx, cy + cell_h - h, cursor_w, h, cursor_col);
                    }
                }
            }
        }
    }

    fn draw_toast(&mut self) {
        let Some((text, is_error)) = self.ui.toast.clone() else {
            return;
        };
        let s = self.s();
        let font = 12.5 * s;
        let max_w = (self.layout.width - 32.0 * s).max(80.0);
        let shown = self.elide(&text, FontFamily::Ui, font, max_w);
        let tw = self.measure_w(&shown, FontFamily::Ui, font);
        let pad_x = 16.0 * s;
        let h = 36.0 * s;
        let w = (tw + 2.0 * pad_x)
            .min(self.layout.width - 16.0 * s)
            .max(48.0 * s);
        let x = (self.layout.width - w) * 0.5;
        let y = (self.layout.height - h - 14.0 * s).max(self.layout.insets.top + 8.0 * s);
        let border = if is_error {
            [0.95, 0.45, 0.45, 0.85]
        } else {
            self.colors.control_border
        };
        self.bordered(
            x,
            y,
            w,
            h,
            10.0 * s,
            col(self.colors.panel_bg, 0.98),
            1.0 * s,
            border,
        );
        let color = if is_error {
            [1.0, 0.68, 0.68, 1.0]
        } else {
            col(self.colors.fg, 0.96)
        };
        let line_h = font * 1.35;
        self.text(
            x + (w - tw) * 0.5,
            y + (h - line_h) * 0.5,
            font,
            color,
            FontFamily::Ui,
            &shown,
            false,
            Some((x + 8.0 * s, y, x + w - 8.0 * s, y + h)),
        );
    }

    fn draw_pane_close_buttons(&mut self) {
        let s = self.s();
        let panes = self.panes;
        let mut counts: std::collections::BTreeMap<usize, usize> =
            std::collections::BTreeMap::new();
        for pane in panes {
            *counts.entry(pane.group).or_insert(0) += 1;
        }
        let buttons: Vec<(usize, Rect)> = panes
            .iter()
            .filter(|pane| counts.get(&pane.group).copied().unwrap_or(0) > 1)
            .map(|pane| {
                let rect = pane_close_button_rect(pane.rect, self.layout.pad, s, self.layout.rtl);
                (pane.tab_id, rect)
            })
            .collect();
        for (tab_id, rect) in buttons {
            let hover = self.hovered(&rect);
            let bg = if hover {
                col(self.colors.accent, 0.28)
            } else {
                self.colors.control_bg
            };
            self.rounded(rect.x, rect.y, rect.w, rect.h, 6.0 * s, bg);
            let color = if hover {
                col(self.colors.fg, 1.0)
            } else {
                self.colors.muted
            };
            let pad = 6.0 * s;
            let stroke = 1.4 * s;
            self.line(
                rect.x + pad,
                rect.y + pad,
                rect.right() - pad,
                rect.bottom() - pad,
                stroke,
                color,
            );
            self.line(
                rect.right() - pad,
                rect.y + pad,
                rect.x + pad,
                rect.bottom() - pad,
                stroke,
                color,
            );
            if hover {
                let label = self.msg().close_pane;
                self.tooltip_under(rect, label);
            }
            self.register(rect, HitAction::ClosePane(tab_id), None);
        }
    }

    fn draw_scrollbars(&mut self) {
        let s = self.s();
        let pad = self.layout.pad;
        let bar_w = 6.0 * s;
        let panes = self.panes;
        let mut bars = Vec::new();
        for pane in panes {
            let max_scroll = pane.term.max_scroll_offset();
            if max_scroll == 0 {
                continue;
            }
            let rows = pane.term.rows;
            let offset = pane.term.scroll_offset.min(max_scroll);
            let rect = pane.rect;
            let margin = pad.max(4.0 * s);
            let lane = pane_scrollbar_track(rect, pad, s);
            let y = rect.y + margin;
            let h = (rect.h - 2.0 * margin).max(1.0);
            let track = Rect::new(lane.x, y, lane.w, h);
            let thumb = scrollbar_thumb(track, rows, max_scroll, offset, 22.0 * s);
            let hover_area = Rect::new(track.x - 4.0 * s, track.y, track.w + 8.0 * s, track.h);
            let hovered = self.hovered(&hover_area);
            self.rounded(
                track.x,
                track.y,
                track.w,
                track.h,
                bar_w * 0.5,
                col(self.colors.fg, 0.05),
            );
            let alpha = if hovered { 0.45 } else { 0.26 };
            self.rounded(
                thumb.x,
                thumb.y,
                thumb.w,
                thumb.h,
                bar_w * 0.5,
                col(self.colors.fg, alpha),
            );
            bars.push(ScrollbarUi {
                tab_id: pane.tab_id,
                track,
                thumb,
            });
        }
        self.ui.scrollbars = bars;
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
        let region = if self.layout.settings_overlay {
            if let Some(panel) = self.layout.panel {
                if self.layout.rtl {
                    Rect::new(
                        panel.right(),
                        area.y,
                        (area.right() - panel.right()).max(1.0),
                        area.h,
                    )
                } else {
                    Rect::new(area.x, area.y, (panel.x - area.x).max(1.0), area.h)
                }
            } else {
                area
            }
        } else {
            area
        };
        let margin = 12.0 * s;
        let avail_w = (region.w - 2.0 * margin).max(1.0);
        let w = (430.0 * s).min(avail_w);
        let h = 40.0 * s;
        let x = region.right() - margin - w;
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
        let raw_shown = if query.is_empty() {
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
        let input_left = x + pad;
        let input_right = (case_rect.x - 6.0 * s).max(input_left);
        let input_max_w = (input_right - input_left).max(0.0);
        let shown = self.fit_input_tail(&raw_shown, FontFamily::Ui, font, input_max_w);
        let shown_w = self.measure_w(&shown, FontFamily::Ui, font);
        let text_x = if self.layout.rtl {
            (input_right - shown_w).max(input_left)
        } else {
            input_left
        };
        let input_clip = Some((input_left, y, input_right, y + h));
        self.text(
            text_x,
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
        let h = palette_total_height(items.len(), row_h, s);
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
            crate::truncate_chars(&query, crate::PALETTE_INPUT_MAX_CHARS).to_string()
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
        let rtl = self.layout.rtl;
        let align = if rtl { Align::End } else { Align::Start };
        let msg = self.msg();
        let title_size = 15.0 * s;
        self.text_aligned(
            Rect::new(x + pad, y + 16.0 * s, w - 2.0 * pad, title_size * 1.35),
            msg.paste_title,
            title_size,
            col(self.colors.fg, 0.98),
            FontFamily::Ui,
            true,
            align,
            clip,
        );
        let body_size = 12.5 * s;
        self.text_aligned(
            Rect::new(x + pad, y + 44.0 * s, w - 2.0 * pad, body_size * 1.35),
            msg.paste_line1,
            body_size,
            self.colors.muted,
            FontFamily::Ui,
            false,
            align,
            clip,
        );
        self.text_aligned(
            Rect::new(x + pad, y + 62.0 * s, w - 2.0 * pad, body_size * 1.35),
            msg.paste_line2,
            body_size,
            self.colors.muted,
            FontFamily::Ui,
            false,
            align,
            clip,
        );
        let gap = 10.0 * s;
        let btn_w = (w - 2.0 * pad - gap) * 0.5;
        let btn_h = 34.0 * s;
        let btn_y = y + h - btn_h - 16.0 * s;
        let (paste_x, cancel_x) = if rtl {
            (x + pad + btn_w + gap, x + pad)
        } else {
            (x + pad, x + pad + btn_w + gap)
        };
        let paste_rect = Rect::new(paste_x, btn_y, btn_w, btn_h);
        let cancel_rect = Rect::new(cancel_x, btn_y, btn_w, btn_h);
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
        let label_size = 13.0 * s;
        let label_inset = 4.0 * s;
        let paste_clip = Some((
            paste_rect.x + label_inset,
            paste_rect.y,
            paste_rect.right() - label_inset,
            paste_rect.bottom(),
        ));
        self.text_aligned(
            paste_rect,
            msg.paste_confirm,
            label_size,
            col(self.colors.fg, 0.98),
            FontFamily::Ui,
            false,
            Align::Center,
            paste_clip,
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
        let cancel_clip = Some((
            cancel_rect.x + label_inset,
            cancel_rect.y,
            cancel_rect.right() - label_inset,
            cancel_rect.bottom(),
        ));
        self.text_aligned(
            cancel_rect,
            msg.paste_cancel,
            label_size,
            col(self.colors.fg, 0.96),
            FontFamily::Ui,
            false,
            Align::Center,
            cancel_clip,
        );
        self.register(cancel_rect, HitAction::PasteCancel, None);
    }

    fn settings_card(&mut self, x: f32, y: f32, w: f32, h: f32) -> (Rect, Rect) {
        let s = self.s();
        let outer = Rect::new(x, y, w, h);
        self.push_quad(
            Quad::rect(x, y, w, h, self.colors.control_bg)
                .rounded(12.0 * s)
                .bordered(1.0 * s, self.colors.control_border),
        );
        let px = 12.0 * s;
        let py = 12.0 * s;
        let inner = Rect::new(
            x + px,
            y + py,
            (w - 2.0 * px).max(10.0),
            (h - 2.0 * py).max(1.0),
        );
        (inner, outer)
    }

    /// Draw a small line chevron (`up` flips it for an open dropdown).
    fn chevron_icon(&mut self, cx: f32, cy: f32, size: f32, up: bool, color: [f32; 4], width: f32) {
        let half = size * 0.5;
        let rise = size * 0.58;
        let sign = if up { -1.0 } else { 1.0 };
        let wing_y = cy - sign * rise * 0.5;
        let tip_y = cy + sign * rise * 0.5;
        self.line(cx - half, wing_y, cx, tip_y, width, color);
        self.line(cx, tip_y, cx + half, wing_y, width, color);
    }

    /// Small check mark used by selected look cards.
    fn check_icon(&mut self, cx: f32, cy: f32, size: f32, color: [f32; 4], width: f32) {
        let h = size * 0.5;
        self.line(cx - h * 0.9, cy, cx - h * 0.2, cy + h * 0.65, width, color);
        self.line(
            cx - h * 0.2,
            cy + h * 0.65,
            cx + h,
            cy - h * 0.55,
            width,
            color,
        );
    }

    /// Circular reset arrow drawn from line quads.
    fn reset_icon(&mut self, cx: f32, cy: f32, radius: f32, color: [f32; 4], width: f32) {
        use std::f32::consts::PI;
        let start = -0.18 * PI;
        let end = 1.34 * PI;
        let steps = 10;
        let point = |t: f32| (cx + radius * t.cos(), cy + radius * t.sin());
        let mut prev = point(start);
        for i in 1..=steps {
            let t = start + (end - start) * (i as f32 / steps as f32);
            let next = point(t);
            self.line(prev.0, prev.1, next.0, next.1, width, color);
            prev = next;
        }
        // Arrowhead at the top-left end pointing along the arc.
        let tip = point(end);
        let tangent = (-end.sin(), end.cos());
        let radial = (end.cos(), end.sin());
        let back = radius * 0.75;
        let spread = radius * 0.58;
        let b1 = (
            tip.0 - tangent.0 * back + radial.0 * spread,
            tip.1 - tangent.1 * back + radial.1 * spread,
        );
        let b2 = (
            tip.0 - tangent.0 * back - radial.0 * spread,
            tip.1 - tangent.1 * back - radial.1 * spread,
        );
        self.line(tip.0, tip.1, b1.0, b1.1, width, color);
        self.line(tip.0, tip.1, b2.0, b2.1, width, color);
    }

    /// Four-stripe theme preview chip; `x` is the left edge and `cy` the
    /// vertical centre.
    fn swatch_chip(&mut self, x: f32, cy: f32, h: f32, swatches: &[String; 4]) {
        let total_w = swatch_chip_width(h);
        let pad = h * 0.125;
        let gap = h * 0.05;
        let stripe_w = (total_w - 2.0 * pad - 3.0 * gap) / 4.0;
        let y = cy - h * 0.5;
        let frame_bg = col([0, 0, 0], if self.colors.light { 0.12 } else { 0.32 });
        self.bordered(
            x,
            y,
            total_w,
            h,
            5.0 * self.s(),
            frame_bg,
            1.0 * self.s(),
            self.colors.control_border,
        );
        for (i, color) in swatches.iter().enumerate() {
            let sx = x + pad + i as f32 * (stripe_w + gap);
            self.rounded(
                sx,
                y + pad,
                stripe_w,
                (h - 2.0 * pad).max(1.0),
                1.5 * self.s(),
                rgba(color, 1.0),
            );
        }
    }

    fn card_heading(&mut self, x: f32, y: f32, rtl: bool, text: &str, size: f32, clip: Rect) {
        let s = self.s();
        let w = self.measure_w(text, FontFamily::Ui, size);
        let tx = if rtl { x - w } else { x };
        let bar_w = 3.0 * s;
        let bar_h = 12.0 * s;
        let bar_x = if rtl { x + 5.0 * s } else { x - 9.0 * s };
        let bar_y = y + (size * 1.35 - bar_h).max(0.0) * 0.5;
        self.rounded(
            bar_x,
            bar_y,
            bar_w,
            bar_h,
            bar_w * 0.5,
            col(self.colors.accent, 0.9),
        );
        self.text(
            tx,
            y,
            size,
            col(self.colors.fg, 0.96),
            FontFamily::Ui,
            text,
            true,
            Some(clip.tuple()),
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn card_hint(&mut self, x: f32, y: f32, w: f32, rtl: bool, text: &str, size: f32, clip: Rect) {
        let shown = self.elide(text, FontFamily::Ui, size, w);
        let tw = self.measure_w(&shown, FontFamily::Ui, size);
        let tx = if rtl { x - tw } else { x };
        self.text(
            tx,
            y,
            size,
            self.colors.muted,
            FontFamily::Ui,
            &shown,
            false,
            Some(clip.tuple()),
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn segmented(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        rtl: bool,
        options: &[(&str, bool, HitAction)],
        clip: Rect,
    ) {
        let s = self.s();
        let n = options.len();
        if n == 0 {
            return;
        }
        let pad = 3.0 * s;
        let gap = 3.0 * s;
        let item_h = (h - 2.0 * pad).max(1.0);
        let item_w = (w - 2.0 * pad - gap * (n as f32 - 1.0)) / n as f32;
        let accent = self.colors.accent;
        let accent_fg = accent_foreground(accent);
        let track_bg = col([0, 0, 0], if self.colors.light { 0.045 } else { 0.24 });
        self.bordered(
            x,
            y,
            w,
            h,
            11.0 * s,
            track_bg,
            1.0 * s,
            self.colors.control_border,
        );
        for (idx, (label, active, action)) in options.iter().enumerate() {
            let bx = if rtl {
                x + w - pad - (idx as f32 + 1.0) * item_w - idx as f32 * gap
            } else {
                x + pad + idx as f32 * (item_w + gap)
            };
            let rect = Rect::new(bx, y + pad, item_w, item_h);
            let hovered = self.hovered(&rect);
            let bg = if *active {
                col(accent, 1.0)
            } else if hovered {
                self.colors.control_bg_hover
            } else {
                [0.0, 0.0, 0.0, 0.0]
            };
            let border = if *active {
                col(accent, 0.95)
            } else if hovered {
                col(self.colors.fg, 0.10)
            } else {
                [0.0, 0.0, 0.0, 0.0]
            };
            self.bordered(rect.x, rect.y, rect.w, rect.h, 8.0 * s, bg, 1.0 * s, border);
            let shown = self.elide(
                label,
                FontFamily::Ui,
                10.5 * s,
                (item_w - 10.0 * s).max(10.0),
            );
            self.text_aligned(
                rect,
                &shown,
                10.5 * s,
                if *active {
                    accent_fg
                } else {
                    col(self.colors.fg, if hovered { 1.0 } else { 0.84 })
                },
                FontFamily::Ui,
                *active,
                Align::Center,
                Some((x, clip.y, x + w, clip.bottom())),
            );
            self.register(rect, action.clone(), Some(clip));
        }
    }

    fn draw_settings(&mut self, panel: Rect) {
        let s = self.s();
        let c_bg = self.colors.panel_bg;
        let panel_alpha = if self.colors.light { 0.94 } else { 0.92 };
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
        let fg = col(self.colors.fg, 1.0);
        let muted = self.colors.muted;
        let accent = self.colors.accent;

        let pad = 16.0 * s;
        let inner_x = panel.x + pad;
        let inner_w = (panel.w - 2.0 * pad - 4.0 * s).max(10.0);
        let label_x = if rtl { inner_x + inner_w } else { inner_x };

        // Build dropdown data before mutating the frame builder. Colour
        // families are separate from the appearance mode: each swatch shows
        // that family's table for the currently resolved light/dark mode.
        let light = self.theme.light;
        let theme_items: Vec<DropdownItem> = COLOR_THEMES
            .iter()
            .filter_map(|id| {
                let theme = theme_for_color(self.presets, id, light)?;
                Some(DropdownItem {
                    id: (*id).to_string(),
                    label: theme_label(lang, id, &theme.name),
                    sub: if theme.light {
                        msg.theme_light.to_string()
                    } else {
                        msg.theme_dark.to_string()
                    },
                    swatches: Some([
                        theme.background.clone(),
                        theme.accent.clone(),
                        theme
                            .palette
                            .get(2)
                            .cloned()
                            .unwrap_or_else(|| theme.foreground.clone()),
                        theme.foreground.clone(),
                    ]),
                })
            })
            .collect();
        let starship_items: Vec<DropdownItem> = STARSHIP_THEMES
            .iter()
            .filter_map(|palette_id| {
                let short = palette_short(palette_id);
                let theme = self.presets.themes.get(short)?;
                Some(DropdownItem {
                    id: (*palette_id).to_string(),
                    label: theme_label(lang, short, &theme.name),
                    sub: if theme.light {
                        msg.theme_light.to_string()
                    } else {
                        msg.theme_dark.to_string()
                    },
                    swatches: Some([
                        theme.background.clone(),
                        theme.accent.clone(),
                        theme
                            .palette
                            .get(2)
                            .cloned()
                            .unwrap_or_else(|| theme.foreground.clone()),
                        theme.foreground.clone(),
                    ]),
                })
            })
            .collect();
        let font_items: Vec<DropdownItem> = FONT_FAMILIES
            .iter()
            .map(|id| DropdownItem {
                id: (*id).to_string(),
                label: if *id == "monospace" {
                    msg.font_system.to_string()
                } else {
                    (*id).to_string()
                },
                sub: String::new(),
                swatches: None,
            })
            .collect();
        let starship_current = starship_items
            .iter()
            .find(|item| item.id == self.config.starship_theme)
            .or_else(|| starship_items.first());
        let (starship_label, starship_sub, starship_swatches) = match starship_current {
            Some(item) => (
                item.label.clone(),
                item.sub.clone(),
                item.swatches.clone().unwrap_or([
                    "#090B0F".to_string(),
                    "#94B9F8".to_string(),
                    "#8CD2A0".to_string(),
                    "#F3F7FD".to_string(),
                ]),
            ),
            None => (
                "Darky Blue".to_string(),
                msg.theme_dark.to_string(),
                [
                    "#090B0F".to_string(),
                    "#94B9F8".to_string(),
                    "#8CD2A0".to_string(),
                    "#F3F7FD".to_string(),
                ],
            ),
        };
        let active_shell = shell_id_from_config(&self.config.shell);

        // Fixed header and tab bar; only the tab body below scrolls.
        let header_h = 48.0 * s;
        let tabs_h = 34.0 * s;
        let body_y = panel.y + header_h + tabs_h + 12.0 * s;
        let header_clip = Rect::new(panel.x, panel.y, panel.w, header_h);
        let body = Rect::new(panel.x, body_y, panel.w, (panel.bottom() - body_y).max(1.0));
        let clip = body;
        self.quad_clip = Some(body);

        let mut anchors = SettingsAnchors::default();
        let mut y = body.y + 14.0 * s - self.ui.settings_scroll;
        match self.ui.settings_tab {
            SettingsTab::Appearance => {
                self.draw_settings_appearance(&mut y, inner_x, inner_w, clip, &mut anchors)
            }
            SettingsTab::Terminal => self.draw_settings_terminal(
                &mut y,
                inner_x,
                inner_w,
                clip,
                &mut anchors,
                active_shell,
                &starship_label,
                &starship_sub,
                &starship_swatches,
            ),
        }
        y += 8.0 * s;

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
            let bar_h = (body.h - 12.0 * s).max(1.0);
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

        // Fixed header: title and close button.
        let title_size = 15.0 * s;
        let title = msg.settings_title;
        let title_w = self.measure_w(title, FontFamily::Ui, title_size);
        let title_x = if rtl { label_x - title_w } else { label_x };
        self.text(
            title_x,
            panel.y + 14.0 * s,
            title_size,
            fg,
            FontFamily::Ui,
            title,
            true,
            Some(header_clip.tuple()),
        );
        let close_sz = 28.0 * s;
        let close_rect = Rect::new(
            if rtl {
                inner_x
            } else {
                inner_x + inner_w - close_sz
            },
            panel.y + 14.0 * s + title_size * 1.35 * 0.5 - close_sz * 0.5,
            close_sz,
            close_sz,
        );
        let close_hover = self.hovered(&close_rect);
        self.bordered(
            close_rect.x,
            close_rect.y,
            close_rect.w,
            close_rect.h,
            8.0 * s,
            if close_hover {
                self.colors.control_bg_hover
            } else {
                self.colors.control_bg
            },
            1.0 * s,
            if close_hover {
                col(accent, 0.4)
            } else {
                self.colors.control_border
            },
        );
        // Draw the X from centered strokes so it stays optically balanced.
        let close_half = 5.0 * s;
        let close_cx = close_rect.center_x();
        let close_cy = close_rect.center_y();
        let close_color = if close_hover { fg } else { muted };
        let close_width = 1.7 * s;
        self.line(
            close_cx - close_half,
            close_cy - close_half,
            close_cx + close_half,
            close_cy + close_half,
            close_width,
            close_color,
        );
        self.line(
            close_cx - close_half,
            close_cy + close_half,
            close_cx + close_half,
            close_cy - close_half,
            close_width,
            close_color,
        );
        if close_hover {
            let label = msg.close_settings;
            self.tooltip_under(close_rect, label);
        }
        self.register(close_rect, HitAction::SettingsClose, Some(header_clip));

        // Tab bar: segmented pill switcher.
        let track = Rect::new(inner_x, panel.y + header_h, inner_w, tabs_h);
        let track_bg = col([0, 0, 0], if self.colors.light { 0.045 } else { 0.24 });
        self.bordered(
            track.x,
            track.y,
            track.w,
            track.h,
            11.0 * s,
            track_bg,
            1.0 * s,
            self.colors.control_border,
        );
        let tab_pad = 3.0 * s;
        let tab_gap = 3.0 * s;
        let tab_w = (track.w - tab_pad * 2.0 - tab_gap) / 2.0;
        let tab_h = (track.h - tab_pad * 2.0).max(1.0);
        let tab_accent = col(accent, 1.0);
        let tab_accent_fg = accent_foreground(accent);
        let tabs = [
            (SettingsTab::Appearance, msg.appearance),
            (SettingsTab::Terminal, msg.tab_terminal),
        ];
        for (idx, (tab, label)) in tabs.iter().enumerate() {
            let tx = if rtl {
                track.right() - tab_pad - (idx as f32 + 1.0) * tab_w - idx as f32 * tab_gap
            } else {
                track.x + tab_pad + idx as f32 * (tab_w + tab_gap)
            };
            let rect = Rect::new(tx, track.y + tab_pad, tab_w, tab_h);
            let active = self.ui.settings_tab == *tab;
            let hovered = self.hovered(&rect);
            if active {
                self.bordered(
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    8.0 * s,
                    tab_accent,
                    1.0 * s,
                    col(accent, 0.95),
                );
            } else if hovered {
                self.bordered(
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    8.0 * s,
                    self.colors.control_bg_hover,
                    1.0 * s,
                    col(self.colors.fg, 0.10),
                );
            }
            let shown = self.elide(
                label,
                FontFamily::Ui,
                10.5 * s,
                (tab_w - 10.0 * s).max(10.0),
            );
            self.text_aligned(
                rect,
                &shown,
                10.5 * s,
                if active {
                    tab_accent_fg
                } else {
                    col(self.colors.fg, if hovered { 1.0 } else { 0.84 })
                },
                FontFamily::Ui,
                active,
                Align::Center,
                Some(track.tuple()),
            );
            self.register(rect, HitAction::SettingsTab(*tab), None);
        }

        // Open dropdown menus are painted last so they cover the body and
        // their hit boxes win over the controls underneath.
        self.overlay_layer = true;
        if self.ui.theme_menu_open {
            if let Some(btn) = anchors.theme {
                let selected = self.config.theme.clone();
                self.draw_dropdown_menu(btn, &theme_items, &selected, body, DropdownKind::Theme);
            }
        }
        if self.ui.starship_menu_open {
            if let Some(btn) = anchors.starship {
                let selected = self.config.starship_theme.clone();
                self.draw_dropdown_menu(
                    btn,
                    &starship_items,
                    &selected,
                    body,
                    DropdownKind::Starship,
                );
            }
        }
        if self.ui.font_menu_open {
            if let Some(btn) = anchors.font {
                let selected = self.config.font_family.clone();
                self.draw_dropdown_menu(btn, &font_items, &selected, body, DropdownKind::Font);
            }
        }
        self.overlay_layer = false;
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_settings_appearance(
        &mut self,
        y: &mut f32,
        inner_x: f32,
        inner_w: f32,
        clip: Rect,
        anchors: &mut SettingsAnchors,
    ) {
        let s = self.s();
        let rtl = self.layout.rtl;
        let lang = self.lang;
        let msg = self.msg();
        let title_size = 11.5 * s;
        let small_size = 9.5 * s;
        let title_h = 16.0 * s;
        let hint_h = small_size * 1.35;
        let seg_h = 34.0 * s;
        let select_h = 40.0 * s;
        let look_h = 66.0 * s;
        let slider_h = 44.0 * s;
        let pad_y = 12.0 * s;
        let gap = 12.0 * s;

        // ── Appearance mode ──────────────────────────
        let card_h = pad_y * 2.0 + title_h + 10.0 * s + seg_h + 8.0 * s + hint_h;
        let (card, _outer) = self.settings_card(inner_x, *y, inner_w, card_h);
        let tx = if rtl { card.x + card.w } else { card.x };
        let mut cy = card.y;
        self.card_heading(tx, cy, rtl, msg.appearance_mode, title_size, clip);
        cy += title_h + 10.0 * s;
        let mode_options: Vec<(&str, bool, HitAction)> = MODES
            .iter()
            .map(|id| {
                let label = match *id {
                    "light" => msg.mode_light,
                    "dark" => msg.mode_dark,
                    _ => msg.mode_system,
                };
                (
                    label,
                    self.config.mode == *id,
                    HitAction::Mode((*id).to_string()),
                )
            })
            .collect();
        self.segmented(card.x, cy, card.w, seg_h, rtl, &mode_options, clip);
        cy += seg_h + 8.0 * s;
        self.card_hint(tx, cy, card.w, rtl, msg.mode_hint, small_size, clip);
        *y += card_h + gap;

        // ── Color theme ──────────────────────────────
        let card_h = pad_y * 2.0 + title_h + 10.0 * s + select_h;
        let (card, _outer) = self.settings_card(inner_x, *y, inner_w, card_h);
        let tx = if rtl { card.x + card.w } else { card.x };
        self.card_heading(tx, card.y, rtl, msg.color_theme, title_size, clip);
        let btn_rect = Rect::new(card.x, card.y + title_h + 10.0 * s, card.w, select_h);
        let current_theme_label = theme_label(lang, &self.config.theme, &self.theme.name);
        let current_theme_sub = if self.theme.light {
            msg.theme_light
        } else {
            msg.theme_dark
        };
        let current_theme_swatches = [
            self.theme.background.clone(),
            self.theme.accent.clone(),
            self.theme
                .palette
                .get(2)
                .cloned()
                .unwrap_or_else(|| self.theme.foreground.clone()),
            self.theme.foreground.clone(),
        ];
        self.draw_select_button(
            btn_rect,
            &current_theme_label,
            current_theme_sub,
            Some(&current_theme_swatches),
            self.ui.theme_menu_open,
            clip,
            HitAction::ThemeMenuToggle,
        );
        anchors.theme = Some(btn_rect);
        *y += card_h + gap;

        // ── Surface + opacity ────────────────────────
        let card_h = pad_y * 2.0 + title_h + 10.0 * s + look_h + 14.0 * s + slider_h;
        let (card, _outer) = self.settings_card(inner_x, *y, inner_w, card_h);
        let tx = if rtl { card.x + card.w } else { card.x };
        let mut cy = card.y;
        self.card_heading(tx, cy, rtl, msg.surface, title_size, clip);
        cy += title_h + 10.0 * s;
        let look_ids = ["glass", "matte", "solid"];
        let look_gap = 6.0 * s;
        let look_w = (card.w - 2.0 * look_gap) / 3.0;
        for (idx, id) in look_ids.iter().enumerate() {
            let Some(look) = self.presets.looks.get(*id) else {
                continue;
            };
            let lx = if rtl {
                card.x + card.w - (idx as f32 + 1.0) * look_w - idx as f32 * look_gap
            } else {
                card.x + idx as f32 * (look_w + look_gap)
            };
            let rect = Rect::new(lx, cy, look_w, look_h);
            self.draw_look_card(rect, id, look, clip, card.x, card.w, lang, msg);
        }
        cy += look_h + 14.0 * s;
        let opacity = self.config.opacity;
        self.slider(
            &mut cy,
            card.x,
            card.w,
            if rtl { card.x + card.w } else { card.x },
            rtl,
            msg.opacity,
            &fmt_percent(lang, opacity),
            SliderKind::Opacity,
            opacity,
            clip,
            card,
        );
        *y += card_h + gap;
        self.draw_settings_reset(y, inner_x, inner_w, clip);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_settings_terminal(
        &mut self,
        y: &mut f32,
        inner_x: f32,
        inner_w: f32,
        clip: Rect,
        anchors: &mut SettingsAnchors,
        active_shell: Option<&str>,
        starship_label: &str,
        starship_sub: &str,
        starship_swatches: &[String; 4],
    ) {
        let s = self.s();
        let rtl = self.layout.rtl;
        let lang = self.lang;
        let msg = self.msg();
        let title_size = 11.5 * s;
        let small_size = 9.5 * s;
        let title_h = 16.0 * s;
        let hint_h = small_size * 1.35;
        let select_h = 40.0 * s;
        let slider_h = 44.0 * s;
        let pad_y = 12.0 * s;
        let gap = 12.0 * s;

        // ── Typography ───────────────────────────────
        let label_h = 14.0 * s;
        let card_h = pad_y * 2.0
            + title_h
            + 10.0 * s
            + label_h
            + 4.0 * s
            + select_h
            + 10.0 * s
            + slider_h * 3.0;
        let (card, _outer) = self.settings_card(inner_x, *y, inner_w, card_h);
        let tx = if rtl { card.x + card.w } else { card.x };
        let mut cy = card.y;
        self.card_heading(tx, cy, rtl, msg.typography, title_size, clip);
        cy += title_h + 10.0 * s;
        self.card_hint(tx, cy, card.w, rtl, msg.font_family, 10.0 * s, clip);
        cy += label_h + 4.0 * s;
        let ff_raw = if self.config.font_family == "monospace" {
            msg.font_system.to_string()
        } else {
            self.config.font_family.clone()
        };
        let ff_rect = Rect::new(card.x, cy, card.w, select_h);
        self.draw_select_button(
            ff_rect,
            &ff_raw,
            "",
            None,
            self.ui.font_menu_open,
            clip,
            HitAction::FontMenuToggle,
        );
        anchors.font = Some(ff_rect);
        cy += select_h + 10.0 * s;
        self.slider(
            &mut cy,
            card.x,
            card.w,
            tx,
            rtl,
            msg.font_size,
            &fmt_px(lang, self.config.font_size),
            SliderKind::FontSize,
            self.config.font_size,
            clip,
            card,
        );
        self.slider(
            &mut cy,
            card.x,
            card.w,
            tx,
            rtl,
            msg.line_height,
            &fmt_ratio(lang, self.config.line_height),
            SliderKind::LineHeight,
            self.config.line_height,
            clip,
            card,
        );
        self.slider(
            &mut cy,
            card.x,
            card.w,
            tx,
            rtl,
            msg.padding,
            &fmt_px(lang, self.config.padding),
            SliderKind::Padding,
            self.config.padding,
            clip,
            card,
        );
        *y += card_h + gap;

        // ── Shell ────────────────────────────────────
        let seg_h = 32.0 * s;
        let notice = self.ui.settings_notice.clone();
        let notice_h = if notice.is_some() {
            small_size * 1.35 + 6.0 * s
        } else {
            0.0
        };
        let card_h = pad_y * 2.0 + title_h + 10.0 * s + seg_h + 8.0 * s + hint_h + notice_h;
        let (card, _outer) = self.settings_card(inner_x, *y, inner_w, card_h);
        let tx = if rtl { card.x + card.w } else { card.x };
        let mut cy = card.y;
        self.card_heading(tx, cy, rtl, msg.shell, title_size, clip);
        cy += title_h + 10.0 * s;
        let shell_options: [(&str, bool, HitAction); 4] = [
            (
                msg.shell_system,
                active_shell == Some("system"),
                HitAction::ShellSelect("system".to_string()),
            ),
            (
                shell_display_name("bash"),
                active_shell == Some("bash"),
                HitAction::ShellSelect("bash".to_string()),
            ),
            (
                shell_display_name("zsh"),
                active_shell == Some("zsh"),
                HitAction::ShellSelect("zsh".to_string()),
            ),
            (
                shell_display_name("fish"),
                active_shell == Some("fish"),
                HitAction::ShellSelect("fish".to_string()),
            ),
        ];
        self.segmented(card.x, cy, card.w, seg_h, rtl, &shell_options, clip);
        cy += seg_h + 8.0 * s;
        self.card_hint(tx, cy, card.w, rtl, msg.shell_hint, small_size, clip);
        cy += hint_h;
        if let Some((text, is_error)) = notice {
            cy += 6.0 * s;
            let color = if is_error {
                [0.95, 0.5, 0.5, 1.0]
            } else {
                col(self.colors.accent, 1.0)
            };
            let shown = self.elide(&text, FontFamily::Ui, small_size, card.w);
            let tw = self.measure_w(&shown, FontFamily::Ui, small_size);
            let nx = if rtl { card.x + card.w - tw } else { card.x };
            self.text(
                nx,
                cy,
                small_size,
                color,
                FontFamily::Ui,
                &shown,
                false,
                Some(clip.tuple()),
            );
        }
        *y += card_h + gap;

        // ── Starship theme ───────────────────────────
        let card_h = pad_y * 2.0 + title_h + 10.0 * s + select_h + 8.0 * s + hint_h;
        let (card, _outer) = self.settings_card(inner_x, *y, inner_w, card_h);
        let tx = if rtl { card.x + card.w } else { card.x };
        let mut cy = card.y;
        self.card_heading(tx, cy, rtl, msg.starship, title_size, clip);
        cy += title_h + 10.0 * s;
        let starship_btn = Rect::new(card.x, cy, card.w, select_h);
        self.draw_select_button(
            starship_btn,
            starship_label,
            starship_sub,
            Some(starship_swatches),
            self.ui.starship_menu_open,
            clip,
            HitAction::StarshipMenuToggle,
        );
        anchors.starship = Some(starship_btn);
        cy += select_h + 8.0 * s;
        self.card_hint(tx, cy, card.w, rtl, msg.starship_hint, small_size, clip);
        *y += card_h + gap;
    }

    fn draw_settings_reset(&mut self, y: &mut f32, inner_x: f32, inner_w: f32, clip: Rect) {
        let s = self.s();
        let rtl = self.layout.rtl;
        let msg = self.msg();
        let accent = self.colors.accent;
        let btn_h = 40.0 * s;
        let gap = 10.0 * s;

        // Reset to defaults.
        let reset_rect = Rect::new(inner_x, *y, inner_w, btn_h);
        let reset_hover = self.hovered(&reset_rect);
        self.bordered(
            reset_rect.x,
            reset_rect.y,
            reset_rect.w,
            reset_rect.h,
            10.0 * s,
            if reset_hover {
                self.colors.accent_bg
            } else {
                self.colors.control_bg
            },
            1.0 * s,
            if reset_hover {
                col(accent, 0.55)
            } else {
                self.colors.control_border
            },
        );
        let label_size = 11.5 * s;
        let label_color = if reset_hover {
            col(accent, 1.0)
        } else {
            col(self.colors.fg, 0.95)
        };
        let text_w = self.measure_w(msg.reset_defaults, FontFamily::Ui, label_size);
        let icon_r = 5.5 * s;
        let icon_gap = 8.0 * s;
        let content_w = icon_r * 2.0 + icon_gap + text_w;
        let group_x = reset_rect.x + (reset_rect.w - content_w) * 0.5;
        let (icon_cx, text_x) = if rtl {
            (group_x + content_w - icon_r, group_x)
        } else {
            (group_x + icon_r, group_x + icon_r * 2.0 + icon_gap)
        };
        let cy = reset_rect.center_y();
        self.reset_icon(icon_cx, cy, icon_r, label_color, 1.6 * s);
        let ty = reset_rect.y + (reset_rect.h - label_size * 1.35) * 0.5;
        self.text(
            text_x,
            ty,
            label_size,
            label_color,
            FontFamily::Ui,
            msg.reset_defaults,
            false,
            Some(clip.tuple()),
        );
        self.register(reset_rect, HitAction::Reset, Some(clip));
        *y += btn_h + gap;
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_select_button(
        &mut self,
        rect: Rect,
        label: &str,
        sub: &str,
        swatches: Option<&[String; 4]>,
        open: bool,
        clip: Rect,
        action: HitAction,
    ) {
        let s = self.s();
        let rtl = self.layout.rtl;
        let hovered = self.hovered(&rect);
        let accent = self.colors.accent;
        let bg = if open {
            self.colors.accent_bg
        } else if hovered {
            self.colors.control_bg_hover
        } else {
            self.colors.control_bg
        };
        let border = if open {
            col(accent, 0.65)
        } else if hovered {
            col(accent, 0.35)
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

        let chev_size = 13.0 * s;
        let chev_cx = if rtl {
            rect.x + 16.0 * s
        } else {
            rect.right() - 16.0 * s
        };
        let chev_cy = rect.center_y();
        self.chevron_icon(
            chev_cx,
            chev_cy,
            chev_size,
            open,
            if open {
                col(accent, 1.0)
            } else {
                self.colors.muted
            },
            1.8 * s,
        );

        let (mut text_left, mut text_right) = if rtl {
            (
                chev_cx + chev_size * 0.5 + 10.0 * s,
                rect.right() - 12.0 * s,
            )
        } else {
            (rect.x + 12.0 * s, chev_cx - chev_size * 0.5 - 10.0 * s)
        };
        if let Some(swatches) = swatches {
            let chip_h = 20.0 * s;
            let chip_w = swatch_chip_width(chip_h);
            let chip_x = if rtl {
                rect.right() - 10.0 * s - chip_w
            } else {
                rect.x + 10.0 * s
            };
            self.swatch_chip(chip_x, rect.center_y(), chip_h, swatches);
            if rtl {
                text_right = chip_x - 10.0 * s;
            } else {
                text_left = chip_x + chip_w + 10.0 * s;
            }
        }
        let max_w = (text_right - text_left).max(0.0);
        let text_clip = Rect::new(text_left, rect.y, max_w, rect.h)
            .intersect(&clip)
            .map(|r| r.tuple())
            .or(Some(clip.tuple()));
        let label_size = 11.5 * s;
        let sub_size = 10.0 * s;
        let ty = rect.y + (rect.h - label_size * 1.35) * 0.5;
        let sub_ty = rect.y + (rect.h - sub_size * 1.35) * 0.5;
        let label_w = self.measure_w(label, FontFamily::Ui, label_size);
        let sep = 8.0 * s;
        if !sub.is_empty() {
            let remaining = max_w - label_w - sep;
            if remaining > 18.0 * s {
                let shown_sub = self.elide(sub, FontFamily::Ui, sub_size, remaining);
                let w = self.measure_w(&shown_sub, FontFamily::Ui, sub_size);
                if rtl {
                    self.text(
                        text_right - label_w - sep - w,
                        sub_ty,
                        sub_size,
                        self.colors.muted,
                        FontFamily::Ui,
                        &shown_sub,
                        false,
                        text_clip,
                    );
                } else {
                    self.text(
                        text_left + label_w + sep,
                        sub_ty,
                        sub_size,
                        self.colors.muted,
                        FontFamily::Ui,
                        &shown_sub,
                        false,
                        text_clip,
                    );
                }
            }
        }
        if label_w <= max_w {
            let lx = if rtl { text_right - label_w } else { text_left };
            self.text(
                lx,
                ty,
                label_size,
                col(self.colors.fg, 1.0),
                FontFamily::Ui,
                label,
                false,
                text_clip,
            );
        } else {
            let shown = self.elide(label, FontFamily::Ui, label_size, max_w);
            let sw = self.measure_w(&shown, FontFamily::Ui, label_size);
            let lx = if rtl { text_right - sw } else { text_left };
            self.text(
                lx,
                ty,
                label_size,
                col(self.colors.fg, 1.0),
                FontFamily::Ui,
                &shown,
                false,
                text_clip,
            );
        }
        self.register(rect, action, Some(clip));
    }

    fn draw_dropdown_menu(
        &mut self,
        button: Rect,
        items: &[DropdownItem],
        selected: &str,
        body: Rect,
        kind: DropdownKind,
    ) {
        if items.is_empty() {
            return;
        }
        let s = self.s();
        let rtl = self.layout.rtl;
        let menu = dropdown_menu_rect(button, items.len(), body, s);
        let full_h = dropdown_full_height(items.len(), s);
        let max_scroll = (full_h - menu.h).max(0.0);
        self.ui.max_dropdown_scroll = max_scroll;
        self.ui.dropdown_scroll = self.ui.dropdown_scroll.clamp(0.0, max_scroll);
        let scroll = self.ui.dropdown_scroll;
        self.quad_clip = Some(menu);
        let menu_bg = mix_rgb(self.colors.panel_bg, [0, 0, 0], 0.18);
        self.push_quad(
            Quad::rect(menu.x, menu.y, menu.w, menu.h, col(menu_bg, 1.0))
                .rounded(12.0 * s)
                .bordered(1.0 * s, self.colors.control_border),
        );
        // Swallow clicks on the menu padding so they cannot reach the
        // controls painted underneath the dropdown.
        self.register(menu, HitAction::Noop, Some(menu));
        let clip_tuple = menu.tuple();
        for (idx, item) in items.iter().enumerate() {
            let rect = dropdown_item_rect(menu, idx, scroll, s);
            if rect.bottom() <= menu.y || rect.y >= menu.bottom() {
                continue;
            }
            let selected_item = item.id == selected;
            let hovered = !self.hover_suppressed
                && self
                    .ui
                    .hover
                    .is_some_and(|(x, y)| menu.contains(x, y) && rect.contains(x, y));
            if selected_item {
                self.bordered(
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    8.0 * s,
                    self.colors.accent_bg,
                    1.0 * s,
                    col(self.colors.accent, 0.28),
                );
            } else if hovered {
                self.rounded(
                    rect.x,
                    rect.y,
                    rect.w,
                    rect.h,
                    8.0 * s,
                    self.colors.control_bg_hover,
                );
            }
            let check_w = 18.0 * s;
            let check_rect = Rect::new(
                if rtl {
                    rect.x + 4.0 * s
                } else {
                    rect.right() - 4.0 * s - check_w
                },
                rect.y,
                check_w,
                rect.h,
            );
            let (mut text_left, mut text_right) = if rtl {
                (check_rect.right() + 4.0 * s, rect.right() - 8.0 * s)
            } else {
                (rect.x + 8.0 * s, check_rect.x - 4.0 * s)
            };
            if let Some(swatches) = &item.swatches {
                let chip_h = 18.0 * s;
                let chip_w = swatch_chip_width(chip_h);
                let chip_x = if rtl {
                    rect.right() - 8.0 * s - chip_w
                } else {
                    rect.x + 8.0 * s
                };
                self.swatch_chip(chip_x, rect.center_y(), chip_h, swatches);
                if rtl {
                    text_right = chip_x - 8.0 * s;
                } else {
                    text_left = chip_x + chip_w + 8.0 * s;
                }
            }
            let text_w = (text_right - text_left).max(0.0);
            let display = if item.sub.is_empty() {
                item.label.clone()
            } else {
                format!("{}  ·  {}", item.label, item.sub)
            };
            let shown = self.elide(&display, FontFamily::Ui, 11.0 * s, text_w);
            self.text_aligned(
                Rect::new(text_left, rect.y, text_w, rect.h),
                &shown,
                11.0 * s,
                if selected_item {
                    col(self.colors.accent, 1.0)
                } else {
                    col(self.colors.fg, 1.0)
                },
                FontFamily::Ui,
                selected_item,
                if rtl { Align::End } else { Align::Start },
                Some(clip_tuple),
            );
            if selected_item {
                self.check_icon(
                    check_rect.center_x(),
                    check_rect.center_y(),
                    10.0 * s,
                    col(self.colors.accent, 1.0),
                    1.6 * s,
                );
            }
            let action = match kind {
                DropdownKind::Theme => HitAction::Theme(item.id.clone()),
                DropdownKind::Starship => HitAction::StarshipPick(item.id.clone()),
                DropdownKind::Font => HitAction::FontPick(item.id.clone()),
            };
            self.register(rect, action, Some(menu));
        }
        self.quad_clip = None;
    }

    fn draw_shell_modal(&mut self, full: Rect) {
        let pending = self.ui.shell_pending.clone();
        let installing_id = self.ui.shell_installing.clone();
        let Some(shell_id) = pending.clone().or_else(|| installing_id.clone()) else {
            return;
        };
        let installing = installing_id.is_some();
        let s = self.s();
        let c = self.colors;
        let msg = self.msg();
        let rtl = self.layout.rtl;
        let accent_fg = accent_foreground(c.accent);
        self.quad_clip = None;
        self.quad(full.x, full.y, full.w, full.h, [0.0, 0.0, 0.0, 0.42]);
        self.register(
            full,
            if installing {
                HitAction::Noop
            } else {
                HitAction::ShellInstallCancel
            },
            None,
        );
        let card_w = (420.0 * s).min((full.w - 28.0 * s).max(120.0));
        let card_h = (if installing { 158.0 } else { 196.0 }) * s;
        let card = Rect::new(
            full.center_x() - card_w * 0.5,
            full.center_y() - card_h * 0.5,
            card_w,
            card_h,
        );
        let card_bg = mix_rgb(c.panel_bg, [0, 0, 0], 0.12);
        self.bordered(
            card.x,
            card.y,
            card.w,
            card.h,
            14.0 * s,
            col(card_bg, 1.0),
            1.0 * s,
            col(c.fg, 0.14),
        );
        self.register(card, HitAction::Noop, None);
        let pad = 20.0 * s;
        let content_x = card.x + pad;
        let content_w = (card.w - 2.0 * pad).max(10.0);
        let align = if rtl { Align::End } else { Align::Start };
        self.text_aligned(
            Rect::new(content_x, card.y + 18.0 * s, content_w, 22.0 * s),
            msg.shell_not_installed_title,
            14.0 * s,
            col(c.fg, 1.0),
            FontFamily::Ui,
            true,
            align,
            Some(card.tuple()),
        );
        let name = shell_display_name(&shell_id);
        if installing {
            self.ui.shell_pending = None;
            let line = fmt_arg(msg.shell_installing, name);
            let shown = self.elide(&line, FontFamily::Ui, 12.0 * s, content_w);
            self.text_aligned(
                Rect::new(content_x, card.y + 64.0 * s, content_w, 22.0 * s),
                &shown,
                12.0 * s,
                col(c.fg, 0.88),
                FontFamily::Ui,
                false,
                align,
                Some(card.tuple()),
            );
            return;
        }
        let line1 = fmt_arg(msg.shell_not_installed, name);
        self.text_aligned(
            Rect::new(content_x, card.y + 58.0 * s, content_w, 20.0 * s),
            &line1,
            12.5 * s,
            col(c.fg, 0.95),
            FontFamily::Ui,
            false,
            align,
            Some(card.tuple()),
        );
        let line2 = self.elide(
            msg.shell_install_question,
            FontFamily::Ui,
            11.5 * s,
            content_w,
        );
        self.text_aligned(
            Rect::new(content_x, card.y + 84.0 * s, content_w, 18.0 * s),
            &line2,
            11.5 * s,
            self.colors.muted,
            FontFamily::Ui,
            false,
            align,
            Some(card.tuple()),
        );
        let btn_h = 34.0 * s;
        let btn_w = (116.0 * s).min((content_w - 10.0 * s) * 0.5).max(60.0 * s);
        let by = card.bottom() - pad - btn_h;
        let (install_x, cancel_x) = if rtl {
            (content_x, content_x + btn_w + 10.0 * s)
        } else {
            (
                content_x + content_w - btn_w,
                content_x + content_w - 2.0 * btn_w - 10.0 * s,
            )
        };
        let install_rect = Rect::new(install_x, by, btn_w, btn_h);
        let install_hover = self.hovered(&install_rect);
        self.rounded(
            install_rect.x,
            install_rect.y,
            install_rect.w,
            install_rect.h,
            9.0 * s,
            col(c.accent, if install_hover { 1.0 } else { 0.88 }),
        );
        self.text_aligned(
            install_rect,
            msg.shell_install,
            11.5 * s,
            accent_fg,
            FontFamily::Ui,
            true,
            Align::Center,
            None,
        );
        self.register(install_rect, HitAction::ShellInstallConfirm, None);
        let cancel_rect = Rect::new(cancel_x, by, btn_w, btn_h);
        let cancel_hover = self.hovered(&cancel_rect);
        self.bordered(
            cancel_rect.x,
            cancel_rect.y,
            cancel_rect.w,
            cancel_rect.h,
            9.0 * s,
            if cancel_hover {
                self.colors.control_bg_hover
            } else {
                self.colors.control_bg
            },
            1.0 * s,
            self.colors.control_border,
        );
        self.text_aligned(
            cancel_rect,
            msg.shell_cancel,
            11.5 * s,
            col(c.fg, 0.95),
            FontFamily::Ui,
            false,
            Align::Center,
            None,
        );
        self.register(cancel_rect, HitAction::ShellInstallCancel, None);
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
        let accent = self.colors.accent;
        let bg = if active {
            self.colors.accent_bg
        } else if hovered {
            self.colors.control_bg_hover
        } else {
            self.colors.control_bg
        };
        let border = if active {
            col(accent, 0.75)
        } else if hovered {
            col(accent, 0.30)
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

        // Mini surface preview: transparent glass, frosted matte or solid.
        let preview = Rect::new(
            rect.x + 10.0 * s,
            rect.y + 8.0 * s,
            (rect.w - 20.0 * s).max(1.0),
            20.0 * s,
        );
        let (fill_a, border_a) = match id {
            "glass" => (0.10, 0.34),
            "matte" => (0.30, 0.42),
            _ => (0.86, 0.86),
        };
        self.bordered(
            preview.x,
            preview.y,
            preview.w,
            preview.h,
            5.0 * s,
            col(accent, fill_a),
            1.0 * s,
            col(accent, border_a),
        );
        if id == "glass" {
            let sheen_w = (preview.w * 0.32).max(4.0 * s);
            self.rounded(
                preview.x + 5.0 * s,
                preview.y + 4.0 * s,
                sheen_w,
                2.0 * s,
                1.0 * s,
                col(self.colors.fg, 0.42),
            );
        }
        if active {
            let badge_r = 6.5 * s;
            let bx = rect.x + rect.w - 10.0 * s - badge_r;
            let by = rect.y + 8.0 * s + badge_r;
            self.rounded(
                bx,
                by,
                badge_r * 2.0,
                badge_r * 2.0,
                badge_r,
                col(accent, 1.0),
            );
            self.check_icon(
                bx + badge_r,
                by + badge_r,
                badge_r * 1.05,
                accent_foreground(accent),
                1.6 * s,
            );
        }
        if let Some(text_clip) = rect.intersect(&clip) {
            let label = look_label(lang, id, msg);
            let label_rect = Rect::new(
                rect.x + 4.0 * s,
                rect.y + 30.0 * s,
                rect.w - 8.0 * s,
                14.0 * s,
            );
            self.text_aligned(
                label_rect,
                &label,
                10.5 * s,
                if active {
                    col(accent, 1.0)
                } else {
                    col(self.colors.fg, 1.0)
                },
                FontFamily::Ui,
                active,
                Align::Center,
                Some(text_clip.tuple()),
            );
            let pct_rect = Rect::new(
                rect.x + 4.0 * s,
                rect.y + 45.0 * s,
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
        let pill_h = size * 1.35 + 6.0 * s;
        let pill_w = val_w + 14.0 * s;
        let pill_y = ly - 3.0 * s;
        let pill_x = if rtl {
            inner_x
        } else {
            inner_x + inner_w - pill_w
        };
        self.rounded(
            pill_x,
            pill_y,
            pill_w,
            pill_h,
            7.0 * s,
            self.colors.control_bg,
        );
        let val_x = if rtl {
            inner_x + 7.0 * s
        } else {
            inner_x + inner_w - val_w - 7.0 * s
        };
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
                val_x,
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
                val_x,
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
        let hovered = self.hovered(&full_track);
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
            col(self.colors.accent, if hovered { 1.0 } else { 0.92 }),
        );
        let knob_size = 12.0 * s;
        let knob_x = (track.x + track.w * t - knob_size * 0.5).clamp(
            track.x - knob_size * 0.5 + 2.0 * s,
            track.right() - knob_size * 0.5 - 2.0 * s,
        );
        let knob_y = track.center_y() - knob_size * 0.5;
        if hovered {
            let halo = 4.0 * s;
            self.rounded(
                knob_x - halo,
                knob_y - halo,
                knob_size + halo * 2.0,
                knob_size + halo * 2.0,
                knob_size * 0.5 + halo,
                col(self.colors.accent, 0.22),
            );
        }
        self.rounded(
            knob_x,
            knob_y,
            knob_size,
            knob_size,
            knob_size * 0.5,
            col(self.colors.fg, 1.0),
        );
        self.register(full_track, HitAction::Slider(kind), Some(clip));
        *y += 44.0 * s;
    }
}

fn block_cursor_cell(
    focused: bool,
    scroll: usize,
    cursor_visible: bool,
    row: usize,
    col: usize,
    cursor: (usize, usize),
    shape: CursorShape,
) -> bool {
    focused
        && scroll == 0
        && cursor_visible
        && row == cursor.1
        && col == cursor.0
        && matches!(shape, CursorShape::Block)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_layout_metrics_snap_to_physical_pixels() {
        // Terminal cell width follows the integer hinted advance used by
        // shaping, not the unrounded float probe.
        assert_eq!(snapped_cell_width(7.8, 13.0), 8.0);
        assert_eq!(snapped_cell_width(8.4, 14.0), 8.0);
        assert_eq!(snapped_cell_width(7.2, 12.0), 7.0);
        assert_eq!(snapped_cell_width(9.6, 16.0), 10.0);
        assert_eq!(snapped_cell_width(0.0, 13.0), 8.0);
        assert_eq!(snapped_cell_width(f32::NAN, 10.0), 6.0);
        assert_eq!(snapped_layout_metrics(13.0, 1.0, 1.2), (13.0, 16.0));
        assert_eq!(snapped_layout_metrics(13.0, 1.25, 1.2), (16.0, 19.0));
        assert_eq!(snapped_layout_metrics(22.0, 1.0, 1.2), (22.0, 26.0));
        // Tiny or invalid sizes still keep a readable minimum cell height.
        assert_eq!(snapped_layout_metrics(2.0, 1.0, 1.2), (6.0, 7.0));
    }

    #[test]
    fn rtl_settings_panel_does_not_overlap_terminal() {
        let (overlay, panel, term) =
            panel_and_term_rects(980.0, 620.0, 1.0, true, true, Insets::default());
        assert!(!overlay);
        let panel = panel.expect("panel");
        assert_eq!(panel.x, 0.0);
        assert_eq!(panel.w, 340.0);
        assert_eq!(term.x, panel.right());
        assert_eq!(term.right(), 980.0);
        assert!(!term.intersects(&panel));

        let (_, ltr_panel, ltr_term) =
            panel_and_term_rects(980.0, 620.0, 1.0, true, false, Insets::default());
        let ltr_panel = ltr_panel.expect("panel");
        assert_eq!(ltr_panel.x, 640.0);
        assert_eq!(ltr_term.x, 0.0);
        assert_eq!(ltr_term.right(), ltr_panel.x);
        assert!(!ltr_term.intersects(&ltr_panel));

        // Narrow windows keep the terminal full-width under the overlay panel.
        let (overlay, panel, term) =
            panel_and_term_rects(640.0, 400.0, 1.0, true, true, Insets::default());
        assert!(overlay);
        assert_eq!(panel.expect("panel").x, 0.0);
        assert_eq!(term.x, 0.0);
        assert_eq!(term.w, 640.0);
    }

    #[test]
    fn titlebar_logo_is_large_and_wordmark_free() {
        let logo = titlebar_logo_rect(0.0, 980.0, 0.0, 34.0, 10.0, 1.0, false);
        assert_eq!(logo.w, 28.0);
        assert_eq!(logo.h, 28.0);
        assert_eq!(logo.x, 10.0);
        assert_eq!(logo.y, 3.0);
        let rtl = titlebar_logo_rect(0.0, 980.0, 0.0, 34.0, 10.0, 1.0, true);
        assert_eq!(rtl.x + rtl.w, 970.0);
    }

    #[test]
    fn topbar_splits_into_titlebar_and_toolbar() {
        let (title_h, tool_h) = topbar_heights(1.0);
        assert_eq!((title_h, tool_h), (34.0, 40.0));
        assert_eq!(title_h + tool_h, 74.0);
        let (title_h, tool_h) = topbar_heights(1.25);
        assert_eq!((title_h, tool_h), (42.5, 50.0));
        // The terminal and settings panel start below both bars.
        let (_, panel, term) =
            panel_and_term_rects(980.0, 620.0, 1.0, true, false, Insets::default());
        assert_eq!(panel.expect("panel").y, 74.0);
        assert_eq!(term.y, 74.0);
        assert_eq!(term.h, 620.0 - 74.0);
    }

    #[test]
    fn dropdown_menu_fits_inside_body() {
        use super::{dropdown_full_height, dropdown_menu_rect};
        let body = Rect::new(0.0, 100.0, 340.0, 400.0);
        let button = Rect::new(20.0, 130.0, 300.0, 34.0);
        let menu = dropdown_menu_rect(button, 8, body, 1.0);
        assert_eq!(menu.x, button.x);
        assert_eq!(menu.w, button.w);
        assert_eq!(menu.h, 8.0 * 30.0 + 8.0);
        assert_eq!(menu.h, dropdown_full_height(8, 1.0));
        assert!(menu.y >= body.y && menu.bottom() <= body.bottom());
        assert!(menu.y >= button.bottom());
        // Near the bottom edge the menu flips above the button.
        let low_button = Rect::new(20.0, 420.0, 300.0, 34.0);
        let flipped = dropdown_menu_rect(low_button, 4, body, 1.0);
        assert!(flipped.bottom() <= low_button.y);
        assert!(flipped.y >= body.y);
        // A tiny body clamps the menu height so it stays inside its bounds.
        let tiny = Rect::new(0.0, 100.0, 340.0, 120.0);
        let clamped = dropdown_menu_rect(button, 8, tiny, 1.0);
        assert_eq!(clamped.y, tiny.y + 4.0);
        assert_eq!(clamped.x, button.x);
        assert_eq!(clamped.h, 112.0);
        assert!(clamped.bottom() <= tiny.bottom());
    }

    #[test]
    fn dropdown_scroll_reveals_last_item_in_small_viewport() {
        use super::{dropdown_full_height, dropdown_item_rect, dropdown_menu_rect};
        // 400px window leaves a roughly 230px settings body.
        let body = Rect::new(20.0, 130.0, 310.0, 230.0);
        let button = Rect::new(40.0, 180.0, 270.0, 40.0);
        let menu = dropdown_menu_rect(button, 12, body, 1.0);
        let full = dropdown_full_height(12, 1.0);
        let max_scroll = (full - menu.h).max(0.0);
        assert!(menu.bottom() <= body.bottom());
        assert!(max_scroll > 0.0);
        // At max scroll the 12th (index 11) item is fully inside the menu.
        let last = dropdown_item_rect(menu, 11, max_scroll, 1.0);
        assert!(last.y >= menu.y, "{last:?} vs {menu:?}");
        assert!(
            last.bottom() <= menu.bottom() + 0.01,
            "{last:?} vs {menu:?}"
        );
        // At the top the first item is visible instead.
        let first = dropdown_item_rect(menu, 0, 0.0, 1.0);
        assert!(first.y >= menu.y);
        assert!(first.bottom() <= menu.bottom());
    }

    #[test]
    fn palette_footer_clears_eighth_item() {
        use super::palette_total_height;
        let s = 1.0;
        let row_h = 32.0 * s;
        let h = palette_total_height(12, row_h, s);
        let footer_y = h - 20.0 * s;
        // Row 8 (0-based index 7) starts after the divider and 6s padding.
        let row_7_bottom = 50.0 * s + 6.0 * s + 8.0 * row_h;
        assert!(row_7_bottom <= footer_y, "{row_7_bottom} > {footer_y}");
        // Also stays clear at other UI scales.
        let s = 1.5;
        let row_h = 32.0 * s;
        let h = palette_total_height(10, row_h, s);
        let footer_y = h - 20.0 * s;
        let row_7_bottom = 56.0 * s + 8.0 * row_h;
        assert!(row_7_bottom <= footer_y);
    }

    #[test]
    fn accent_foreground_picks_contrasting_text() {
        // Bright accents use dark ink, deep accents use white.
        assert_eq!(accent_foreground_rgb([0x94, 0xb9, 0xf8]), [12, 18, 26]);
        assert_eq!(accent_foreground_rgb([0xff, 0xdc, 0x78]), [12, 18, 26]);
        assert_eq!(accent_foreground_rgb([0x5a, 0x3c, 0xa0]), [255, 255, 255]);
        assert_eq!(accent_foreground_rgb([0x00, 0x00, 0x00]), [255, 255, 255]);
        // The swatch chip keeps its 1.6:1 aspect at any scale while staying
        // wide enough for four stripes and their gaps.
        assert!((swatch_chip_width(20.0) - 32.0).abs() < 1e-4);
        assert!(swatch_chip_width(40.0) > swatch_chip_width(20.0));
    }

    #[test]
    fn selection_uses_theme_selection_palette() {
        let presets = darky_render::presets();
        for id in ["blue", "blue-light", "purple"] {
            let theme = presets.themes.get(id).expect("theme");
            let (bg, fg) = selection_colors(theme);
            assert_eq!(bg, hex_to_rgb(&theme.selection_background));
            assert_eq!(fg, hex_to_rgb(&theme.selection_foreground));
            assert_ne!(bg, hex_to_rgb(&theme.cursor));
        }
    }

    #[test]
    fn pane_close_button_avoids_scrollbar_at_small_padding() {
        let pane = Rect::new(100.0, 80.0, 420.0, 300.0);
        for step in 0..=8 {
            let pad = step as f32;
            let track = pane_scrollbar_track(pane, pad, 1.0);
            let button = pane_close_button_rect(pane, pad, 1.0, false);
            assert!(
                !button.intersects(&track),
                "close button {button:?} overlaps scrollbar {track:?} at padding {pad}"
            );
            assert!(button.x >= pane.x && button.right() <= pane.right());
        }
        let rtl = pane_close_button_rect(pane, 0.0, 1.0, true);
        assert!(rtl.x >= pane.x && !rtl.intersects(&pane_scrollbar_track(pane, 0.0, 1.0)));
    }

    #[test]
    fn scrollbar_thumb_tracks_scroll_offset() {
        use super::scrollbar_thumb;
        let track = Rect::new(100.0, 50.0, 6.0, 300.0);
        // At the bottom (offset 0) the thumb sits at the bottom of the track.
        let bottom = scrollbar_thumb(track, 24, 100, 0, 22.0);
        assert!((bottom.bottom() - track.bottom()).abs() < 1e-4);
        assert!(bottom.h >= 22.0 && bottom.h <= track.h);
        // At the top (offset == max) the thumb sits at the top.
        let top = scrollbar_thumb(track, 24, 100, 100, 22.0);
        assert!((top.y - track.y).abs() < 1e-4);
        // Mid-scroll puts the thumb halfway along the travel.
        let mid = scrollbar_thumb(track, 24, 100, 50, 22.0);
        let expected = track.y + (track.h - mid.h) * 0.5;
        assert!((mid.y - expected).abs() < 1e-4);
        // Short scrollback still yields a grabbable minimum thumb.
        let small = scrollbar_thumb(track, 1, 100, 0, 22.0);
        assert!((small.h - 22.0).abs() < 1e-4);
        // Out-of-range offsets are clamped to the track.
        let clamped = scrollbar_thumb(track, 24, 10, 999, 22.0);
        assert!((clamped.y - track.y).abs() < 1e-4);
    }

    #[test]
    fn cell_glyphs_can_overflow_horizontally_but_rtl_stays_in_cell() {
        let viewport = Rect::new(10.0, 20.0, 800.0, 400.0);
        let row_y = 120.0;
        // A Nerd Font icon pinned in one 8px cell may draw past its cell into
        // the viewport instead of being clipped at the cell edge.
        let cell =
            run_clip_rect(RunKind::Cell, viewport, 82.0, 8.0, row_y, 16.0).expect("cell clip");
        assert_eq!(cell.x, viewport.x);
        assert_eq!(cell.w, viewport.w);
        assert_eq!(cell.y, row_y);
        assert_eq!(cell.h, 16.0);
        // RTL runs stay clipped to the run's own cells.
        let rtl = run_clip_rect(RunKind::Rtl, viewport, 82.0, 16.0, row_y, 16.0).expect("rtl clip");
        assert_eq!(rtl.x, 82.0);
        assert_eq!(rtl.w, 16.0);
        // Everything still clips to the viewport vertically.
        let top_row =
            run_clip_rect(RunKind::Cell, viewport, 82.0, 8.0, 12.0, 16.0).expect("top clip");
        assert_eq!(top_row.y, viewport.y);
        assert_eq!(top_row.bottom(), 28.0);
    }

    #[test]
    fn unfocused_pane_cursor_cell_does_not_invert_text() {
        assert!(!block_cursor_cell(
            false,
            0,
            true,
            1,
            2,
            (2, 1),
            CursorShape::Block
        ));
        assert!(block_cursor_cell(
            true,
            0,
            true,
            1,
            2,
            (2, 1),
            CursorShape::Block
        ));
    }
    #[test]
    fn aurorae_hover_sprite_skips_fallback_hover_circle() {
        let presets = darky_render::presets();
        let config = Config::defaults(&presets);
        let theme = darky_render::theme::resolve_theme(&presets, &config.theme, "dark", None)
            .expect("theme");
        let mut ui = UiState {
            window_icons: ICON_FLAG_MIN,
            ..Default::default()
        };
        let overlays = || FrameOverlays {
            search: None,
            palette: None,
            paste_confirm: false,
            search_matches: &[],
            search_current: None,
            split_handles: &[],
        };
        let _ = build_test_scene(
            800.0,
            600.0,
            Lang::En,
            &config,
            &presets,
            theme,
            &mut ui,
            overlays(),
        );
        let rect = ui
            .hits
            .iter()
            .find(|hit| matches!(hit.action, HitAction::WinMin))
            .map(|hit| hit.rect)
            .expect("minimize button");
        ui.hover = Some((rect.center_x(), rect.center_y()));
        let hover_circle = |scene: &Scene| {
            scene.quads.iter().any(|quad| {
                (quad.w - 18.0).abs() < 0.01
                    && (quad.h - 18.0).abs() < 0.01
                    && (quad.radius - 9.0).abs() < 0.01
                    && (quad.x + quad.w * 0.5 - rect.center_x()).abs() < 0.01
                    && (quad.y + quad.h * 0.5 - rect.center_y()).abs() < 0.01
            })
        };
        let fallback = build_test_scene(
            800.0,
            600.0,
            Lang::En,
            &config,
            &presets,
            theme,
            &mut ui,
            overlays(),
        );
        assert!(hover_circle(&fallback));
        assert!(fallback
            .images
            .iter()
            .any(|image| image.image_id == WIN_MIN_HOVER_ID as u64));

        ui.window_icon_hover_sprites = ICON_HOVER_FLAG_MIN;
        let with_sprite = build_test_scene(
            800.0,
            600.0,
            Lang::En,
            &config,
            &presets,
            theme,
            &mut ui,
            overlays(),
        );
        assert!(
            !hover_circle(&with_sprite),
            "pre-styled Aurorae hover sprite must not get an obscuring circle"
        );
        assert!(with_sprite
            .images
            .iter()
            .any(|image| image.image_id == WIN_MIN_HOVER_ID as u64));
    }

    struct HeadlessMeasure;

    impl TextMeasure for HeadlessMeasure {
        fn family_name(&self, family: FontFamily) -> String {
            match family {
                FontFamily::Mono => "monospace".to_string(),
                FontFamily::Ui => "ui".to_string(),
            }
        }

        fn measure_text(&mut self, text: &str, _family: FontFamily, font_size: f32) -> f32 {
            text.chars().count() as f32 * font_size * 0.55
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn build_test_scene(
        width: f32,
        height: f32,
        lang: Lang,
        config: &Config,
        presets: &PresetFile,
        theme: &ThemeDef,
        ui: &mut UiState,
        overlays: FrameOverlays<'_>,
    ) -> Scene {
        let mut renderer = HeadlessMeasure;
        let mut scene = Scene::new();
        let mut cache = MeasureCache::default();
        let layout = compute_layout(
            &mut renderer,
            width,
            height,
            1.0,
            config,
            ui.settings_open,
            matches!(lang, Lang::Fa),
            Insets::default(),
        );
        let titles: [&str; 1] = ["shell"];
        let tabs = [TabInfo {
            title: titles[0],
            cwd: "/",
        }];
        let builder = FrameBuilder::new(
            &mut renderer,
            &mut scene,
            &mut cache,
            layout,
            lang,
            config,
            presets,
            theme,
            ui,
            &tabs,
            0,
            &[],
            false,
            overlays,
        );
        builder.build();
        scene
    }

    #[test]
    fn palette_and_toast_render_on_overlay_layer() {
        let presets = darky_render::presets();
        let config = Config::defaults(&presets);
        let theme = darky_render::theme::resolve_theme(&presets, &config.theme, "dark", None)
            .expect("theme");
        let mut ui = UiState {
            settings_open: true,
            toast: Some(("toast-message".to_string(), false)),
            ..Default::default()
        };
        let palette_items = vec!["needle-command".to_string()];
        let overlays = FrameOverlays {
            search: None,
            palette: Some(PaletteOverlay {
                query: "needle".to_string(),
                items: palette_items,
                selected: 0,
            }),
            paste_confirm: false,
            search_matches: &[],
            search_current: None,
            split_handles: &[],
        };
        let scene = build_test_scene(
            800.0,
            600.0,
            Lang::En,
            &config,
            &presets,
            theme,
            &mut ui,
            overlays,
        );
        let has_text = |items: &[TextItem], needle: &str| {
            items
                .iter()
                .any(|item| item.spans.iter().any(|span| span.text.contains(needle)))
        };
        assert!(
            has_text(&scene.overlay_texts, "needle"),
            "palette query must be on the overlay text layer"
        );
        assert!(
            !has_text(&scene.ui_texts, "needle"),
            "palette query must not leak into ui_texts"
        );
        assert!(
            !has_text(&scene.top_overlay_texts, "needle"),
            "palette query must stay below the top overlay pass"
        );
        assert!(
            has_text(&scene.top_overlay_texts, "toast-message"),
            "toast must be on the top-most overlay text layer"
        );
        assert!(
            !has_text(&scene.overlay_texts, "toast-message"),
            "toast must not leak into lower overlay texts"
        );
        assert!(
            !has_text(&scene.ui_texts, "toast-message"),
            "toast must not leak into ui_texts"
        );
    }

    #[test]
    fn palette_display_truncates_multibyte_query_safely() {
        let presets = darky_render::presets();
        let config = Config::defaults(&presets);
        let theme = darky_render::theme::resolve_theme(&presets, &config.theme, "dark", None)
            .expect("theme");
        let mut ui = UiState::default();
        let long: String = "🦀سلام".repeat(100);
        let overlays = FrameOverlays {
            search: None,
            palette: Some(PaletteOverlay {
                query: long.clone(),
                items: vec!["needle-command".to_string()],
                selected: 0,
            }),
            paste_confirm: false,
            search_matches: &[],
            search_current: None,
            split_handles: &[],
        };
        let scene = build_test_scene(
            800.0,
            600.0,
            Lang::En,
            &config,
            &presets,
            theme,
            &mut ui,
            overlays,
        );
        let item = scene
            .overlay_texts
            .iter()
            .find(|item| item.spans.iter().any(|span| span.text.starts_with("🦀سلام")))
            .expect("palette query text");
        let shown = &item.spans[0].text;
        assert_eq!(shown.chars().count(), crate::PALETTE_INPUT_MAX_CHARS);
        assert!(long.starts_with(shown.as_str()));
        assert_eq!(
            shown,
            crate::truncate_chars(&long, crate::PALETTE_INPUT_MAX_CHARS)
        );
    }

    #[test]
    fn close_dropdowns_clears_all_open_menus() {
        let mut ui = UiState {
            theme_menu_open: true,
            starship_menu_open: true,
            font_menu_open: true,
            ..Default::default()
        };
        assert!(ui.dropdown_open());
        ui.close_dropdowns();
        assert!(!ui.dropdown_open());
        assert!(!ui.theme_menu_open && !ui.starship_menu_open && !ui.font_menu_open);
    }
    #[test]
    fn overflowing_tabs_keep_active_tab_visible_in_ltr_and_rtl() {
        use super::layout_tab_rects;
        let widths = vec![100.0f32; 12];
        let region = Rect::new(10.0, 0.0, 400.0, 36.0);
        for active in [0usize, 5, 11] {
            let ltr = layout_tab_rects(&widths, 4.0, region, 3.0, 30.0, false, active);
            assert!(
                ltr.iter().any(|(i, _)| *i == active),
                "active {active} hidden in LTR"
            );
            assert!(ltr.len() < widths.len(), "overflow should window tabs");
            for (_, rect) in &ltr {
                assert!(rect.x >= region.x - 0.01 && rect.right() <= region.right() + 0.01);
            }
            let rtl = layout_tab_rects(&widths, 4.0, region, 3.0, 30.0, true, active);
            assert!(
                rtl.iter().any(|(i, _)| *i == active),
                "active {active} hidden in RTL"
            );
            assert!(
                rtl.len() < widths.len(),
                "overflow should window tabs in RTL"
            );
            for (_, rect) in &rtl {
                assert!(rect.x >= region.x - 0.01 && rect.right() <= region.right() + 0.01);
            }
            // Logical tab order flows right-to-left in RTL.
            for pair in rtl.windows(2) {
                assert!(
                    pair[0].1.x > pair[1].1.x,
                    "RTL order should descend in x: {rtl:?}"
                );
            }
        }
        // When all tabs fit, RTL places tab 0 at the right edge.
        let fits = layout_tab_rects(&[90.0, 90.0], 4.0, region, 3.0, 30.0, true, 0);
        assert_eq!(fits[0].0, 0);
        assert_eq!(fits[0].1.right(), region.right());
        assert_eq!(fits[1].1.right(), fits[0].1.x - 4.0);
    }
    fn build_terminal_scene(term: &Terminal) -> Scene {
        let mut ui = UiState::default();
        build_terminal_scene_with(term, &mut ui, false)
    }

    fn build_terminal_scene_with(term: &Terminal, ui: &mut UiState, blink_on: bool) -> Scene {
        let presets = darky_render::presets();
        let config = Config::defaults(&presets);
        let theme = darky_render::theme::resolve_theme(&presets, &config.theme, "dark", None)
            .expect("theme");
        let mut renderer = HeadlessMeasure;
        let mut scene = Scene::new();
        let mut cache = MeasureCache::default();
        let layout = compute_layout(
            &mut renderer,
            800.0,
            600.0,
            1.0,
            &config,
            false,
            false,
            Insets::default(),
        );
        let tabs = [TabInfo {
            title: "shell",
            cwd: "/",
        }];
        let panes = [PaneView {
            tab_id: 0,
            group: 0,
            cwd: "/",
            term,
            rect: layout.term,
            selection: None,
            focused: true,
        }];
        let overlays = FrameOverlays {
            search: None,
            palette: None,
            paste_confirm: false,
            search_matches: &[],
            search_current: None,
            split_handles: &[],
        };
        let builder = FrameBuilder::new(
            &mut renderer,
            &mut scene,
            &mut cache,
            layout,
            Lang::En,
            &config,
            &presets,
            theme,
            ui,
            &tabs,
            0,
            &panes,
            blink_on,
            overlays,
        );
        builder.build();
        scene
    }

    fn scene_has_text(items: &[darky_render::TextItem], needle: &str) -> bool {
        items.iter().any(|item| {
            item.spans
                .iter()
                .map(|span| span.text.as_str())
                .collect::<String>()
                == needle
        })
    }

    #[test]
    fn rtl_phrase_with_spaces_stays_in_single_text_run() {
        let mut term = Terminal::new(40, 4, 100);
        term.feed("سلام دنیا".as_bytes());
        let scene = build_terminal_scene(&term);
        let rtl_items: Vec<String> = scene
            .texts
            .iter()
            .filter_map(|item| {
                let text: String = item
                    .spans
                    .iter()
                    .map(|span| span.text.as_str())
                    .collect::<Vec<_>>()
                    .concat();
                text.chars().any(is_rtl_char).then_some(text)
            })
            .collect();
        assert!(
            rtl_items.iter().any(|text| text.contains("سلام دنیا")),
            "Persian phrase split across runs: {rtl_items:?}"
        );
        assert_eq!(
            rtl_items.len(),
            1,
            "expected one RTL run, got {rtl_items:?}"
        );
    }
    #[test]
    fn ime_preedit_uses_ui_layer_and_hides_when_scrolled() {
        let term = Terminal::new(30, 4, 100);
        let mut ui = UiState::default();
        let baseline = build_terminal_scene_with(&term, &mut ui, false);
        ui.preedit = "PREEDIT".to_string();
        let with_preedit = build_terminal_scene_with(&term, &mut ui, false);
        assert!(scene_has_text(&with_preedit.ui_texts, "PREEDIT"));
        assert!(!scene_has_text(&with_preedit.texts, "PREEDIT"));
        assert_eq!(with_preedit.quads.len(), baseline.quads.len());
        assert_eq!(with_preedit.ui_quads.len(), baseline.ui_quads.len() + 2);
        assert_eq!(with_preedit.ui_texts.len(), baseline.ui_texts.len() + 1);

        let mut scrolled = Terminal::new(20, 2, 100);
        scrolled.feed(b"one\r\ntwo\r\nthree\r\nfour");
        assert!(scrolled.scrollback_len() > 0);
        scrolled.scroll_offset = 1;
        let mut ui = UiState::default();
        let baseline = build_terminal_scene_with(&scrolled, &mut ui, false);
        ui.preedit = "HIDDEN".to_string();
        let with_preedit = build_terminal_scene_with(&scrolled, &mut ui, false);
        assert!(!scene_has_text(&with_preedit.ui_texts, "HIDDEN"));
        assert!(!scene_has_text(&with_preedit.texts, "HIDDEN"));
        assert_eq!(with_preedit.ui_quads.len(), baseline.ui_quads.len());
        assert_eq!(with_preedit.ui_texts.len(), baseline.ui_texts.len());
    }

    #[test]
    fn underline_cursor_spans_wide_cells() {
        fn underline_width(term: &Terminal) -> f32 {
            let mut ui = UiState::default();
            let scene = build_terminal_scene_with(term, &mut ui, true);
            let matches: Vec<&Quad> = scene
                .quads
                .iter()
                .filter(|q| (q.h - 2.0).abs() < 0.01 && (q.color[3] - 0.9).abs() < 0.01)
                .collect();
            assert_eq!(
                matches.len(),
                1,
                "expected one underline cursor quad: {matches:?}"
            );
            matches[0].w
        }
        let mut narrow = Terminal::new(10, 3, 100);
        narrow.feed(b"A\x1b[1D");
        narrow.cursor_shape = CursorShape::Underline;
        let wide_narrow = underline_width(&narrow);

        let mut wide = Terminal::new(10, 3, 100);
        wide.feed("界".as_bytes());
        wide.feed(b"\x1b[2D");
        wide.cursor_shape = CursorShape::Underline;
        assert_eq!(wide.cursor_position(), (0, 0));
        let wide_wide = underline_width(&wide);
        assert!(
            (wide_wide - wide_narrow * 2.0).abs() < 0.01,
            "wide underline {wide_wide} should be twice narrow {wide_narrow}"
        );
    }
    #[test]
    fn escape_closes_dropdown_before_settings_panel() {
        let mut ui = UiState {
            settings_open: true,
            theme_menu_open: true,
            ..Default::default()
        };
        assert!(ui.escape());
        assert!(!ui.dropdown_open());
        assert!(ui.settings_open, "first Escape only closes the dropdown");

        assert!(ui.escape());
        assert!(!ui.settings_open);
        assert!(!ui.escape(), "nothing left to dismiss");
    }
    #[test]
    fn search_bar_right_aligns_rtl_and_scrolls_overflowing_query() {
        let presets = darky_render::presets();
        let config = Config::defaults(&presets);
        let theme = darky_render::theme::resolve_theme(&presets, &config.theme, "dark", None)
            .expect("theme");
        let long = "0123456789abcdefghijklmnopqrstuvwxyz0123456789";
        let mut ui = UiState::default();
        let overlays = FrameOverlays {
            search: Some(SearchOverlay {
                query: long.to_string(),
                case_sensitive: false,
                regex: false,
                count: 0,
                current: 0,
            }),
            palette: None,
            paste_confirm: false,
            search_matches: &[],
            search_current: None,
            split_handles: &[],
        };
        let scene = build_test_scene(
            400.0,
            400.0,
            Lang::En,
            &config,
            &presets,
            theme,
            &mut ui,
            overlays,
        );
        let query_item = scene
            .ui_texts
            .iter()
            .find(|item| item.spans.iter().any(|span| span.text.starts_with('…')))
            .expect("overflowing query should be truncated with a leading ellipsis");
        let shown = &query_item.spans[0].text;
        assert!(long.ends_with(shown.trim_start_matches('…')), "{shown}");
        assert!(shown.chars().count() < long.chars().count());
        let width = shown.chars().count() as f32 * query_item.font_size * 0.55;
        assert!(query_item.x + width <= 400.0);

        let rtl_query = "جستجو";
        let mut ui = UiState::default();
        let overlays = FrameOverlays {
            search: Some(SearchOverlay {
                query: rtl_query.to_string(),
                case_sensitive: false,
                regex: false,
                count: 0,
                current: 0,
            }),
            palette: None,
            paste_confirm: false,
            search_matches: &[],
            search_current: None,
            split_handles: &[],
        };
        let scene = build_test_scene(
            800.0,
            600.0,
            Lang::Fa,
            &config,
            &presets,
            theme,
            &mut ui,
            overlays,
        );
        let item = scene
            .ui_texts
            .iter()
            .find(|item| item.spans.iter().any(|span| span.text == rtl_query))
            .expect("RTL query text");
        let width = rtl_query.chars().count() as f32 * item.font_size * 0.55;
        // The text ends at the input area's right edge, left of the toggles.
        assert!(item.x > 0.0);
        let right = item.x + width;
        let toggle_left = scene
            .ui_texts
            .iter()
            .find(|item| item.spans.iter().any(|span| span.text == "Aa"))
            .map(|item| item.x)
            .expect("case toggle");
        assert!(
            right <= toggle_left,
            "right {right} vs toggles {toggle_left}"
        );
        assert!(
            (toggle_left - right).abs() <= 20.0,
            "query should hug the input's right edge"
        );
    }
    #[test]
    fn paste_modal_mirrors_in_rtl_and_clips_centered_button_labels() {
        let presets = darky_render::presets();
        let config = Config::defaults(&presets);
        let theme = darky_render::theme::resolve_theme(&presets, &config.theme, "dark", None)
            .expect("theme");
        for (lang, rtl) in [(Lang::En, false), (Lang::Fa, true)] {
            let mut ui = UiState::default();
            let overlays = FrameOverlays {
                search: None,
                palette: None,
                paste_confirm: true,
                search_matches: &[],
                search_current: None,
                split_handles: &[],
            };
            let scene = build_test_scene(
                800.0, 600.0, lang, &config, &presets, theme, &mut ui, overlays,
            );
            let confirm_rect = ui
                .hits
                .iter()
                .find(|hit| matches!(hit.action, HitAction::PasteConfirm))
                .map(|hit| hit.rect)
                .expect("paste button");
            let cancel_rect = ui
                .hits
                .iter()
                .find(|hit| matches!(hit.action, HitAction::PasteCancel))
                .map(|hit| hit.rect)
                .expect("cancel button");
            if rtl {
                assert!(confirm_rect.x > cancel_rect.x, "RTL pastes on the right");
            } else {
                assert!(confirm_rect.x < cancel_rect.x, "LTR pastes on the left");
            }
            let msg = messages(lang);
            for (label, rect) in [
                (msg.paste_confirm, confirm_rect),
                (msg.paste_cancel, cancel_rect),
            ] {
                let item = scene
                    .overlay_texts
                    .iter()
                    .find(|item| item.spans.iter().any(|span| span.text == label))
                    .expect("button label");
                let width = label.chars().count() as f32 * item.font_size * 0.55;
                let center = item.x + width * 0.5;
                assert!(
                    (center - rect.center_x()).abs() < 0.5,
                    "label {label:?} centered: {center} vs {}",
                    rect.center_x()
                );
                let clip = item
                    .clip
                    .expect("button label must be clipped to its button");
                assert!(clip.0 >= rect.x && clip.2 <= rect.right());
                assert!(clip.1 >= rect.y && clip.3 <= rect.bottom());
            }
            let title = scene
                .overlay_texts
                .iter()
                .find(|item| item.spans.iter().any(|span| span.text == msg.paste_title))
                .expect("title");
            let title_w = msg.paste_title.chars().count() as f32 * title.font_size * 0.55;
            if rtl {
                assert!(title.x > 400.0, "RTL title should sit on the right side");
                assert!(title.x + title_w <= 700.0);
            } else {
                assert!(title.x < 300.0, "LTR title should sit on the left side");
            }
        }
    }
}
