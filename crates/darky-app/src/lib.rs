//! Darky — native GPU terminal app (winit + wgpu + darky-term).

#![forbid(unsafe_code)]

pub mod appearance;
#[cfg(feature = "fuzzing")]
pub mod fuzz_api;
pub mod i18n;
mod icons;
pub mod integrations;
pub mod ui;

#[cfg(test)]
mod fuzz_tests;
#[cfg(test)]
mod security_tests;

use arboard::Clipboard;
use darky_core::config as app_config;
use darky_core::pty::{PtyEvent, PtyManager};
use darky_render::theme::{is_valid_mode, resolve_theme, ThemeDef, COLOR_THEMES};
use darky_render::{configure_surface, hex_to_rgb, presets, Config, PresetFile, Renderer, Scene};
use darky_term::terminal::{
    KB_REPORT_EVENTS, KEY_BACKSPACE, KEY_DELETE, KEY_DOWN, KEY_END, KEY_ENTER, KEY_ESCAPE, KEY_F1,
    KEY_HOME, KEY_INSERT, KEY_LEFT, KEY_MOD_ALT, KEY_MOD_CTRL, KEY_MOD_SHIFT, KEY_MOD_SUPER,
    KEY_PAGE_DOWN, KEY_PAGE_UP, KEY_RIGHT, KEY_TAB, KEY_UP,
};
use darky_term::{
    CursorShape, Image, KeyEventType, KeyInput, Line, MouseEncoding, MouseMode, Rgb, Terminal,
};
use i18n::{detect_lang, fmt_arg, fmt_num, messages, Lang};
use std::collections::{BTreeMap, VecDeque};
use std::io::Cursor;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};
use ui::{
    compute_layout, FrameBuilder, FrameOverlays, GridGeom, HitAction, HitBox, Insets, Layout,
    MeasureCache, PaletteOverlay, PaneView, Rect, ScrollbarUi, SearchMatch, SearchOverlay,
    SettingsTab, SliderKind, SplitHandleUi, UiState, FONT_FAMILIES,
};
use winit::application::ApplicationHandler;
use winit::cursor::{Cursor as WindowCursor, CursorIcon};
use winit::data_transfer::TypeHint;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize, Position, Size};
use winit::event::{
    ButtonSource, ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, PointerSource,
    ScrollSource, WindowEvent,
};
use winit::event_loop::{
    ActiveEventLoop, AsyncRequestSerial, ControlFlow, DndAction, EventLoop, EventLoopProxy,
};
use winit::icon::{Icon, RgbaIcon};
use winit::keyboard::{Key, KeyCode, KeyLocation, ModifiersState, NamedKey, PhysicalKey};
use winit::window::{ResizeDirection, Window, WindowAttributes, WindowId};

const SCROLLBACK_LINES: usize = 10_000;

/// Text selection. `anchor`/`head` are `(row, col)` with rows in absolute
/// `Terminal::scrolled_lines` coordinates, so they survive scrolling and
/// scrollback trimming.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub anchor: (usize, usize),
    pub head: (usize, usize),
}

impl Selection {
    pub fn normalized(self) -> ((usize, usize), (usize, usize)) {
        if self.anchor <= self.head {
            (self.anchor, self.head)
        } else {
            (self.head, self.anchor)
        }
    }
}

pub struct TabInfo<'a> {
    pub title: &'a str,
    pub cwd: &'a str,
}

type PtyQueue = Arc<Mutex<VecDeque<(usize, PtyEvent)>>>;
type ShellInstallSlot = Arc<Mutex<Option<(String, Result<std::path::PathBuf, String>)>>>;
type StarshipInstallSlot = Arc<Mutex<Option<Result<std::path::PathBuf, String>>>>;

/// Queue a PTY event, wake the UI immediately, then apply bounded
/// back-pressure while the queue is over capacity. `shutdown` lets a closed
/// tab or exiting app break the wait without stalling the reader thread.
fn enqueue_pty_event(
    queued: &PtyQueue,
    tab_id: usize,
    event: PtyEvent,
    wake: impl FnOnce(),
    shutdown: &AtomicBool,
) {
    if let Ok(mut queue) = queued.lock() {
        queue.push_back((tab_id, event));
    }
    wake();
    while !shutdown.load(Ordering::Acquire) {
        let over_capacity = queued.lock().map(|q| q.len() > 256).unwrap_or(false);
        if !over_capacity {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Base wheel/touchpad scrolling speed multiplier.
const SCROLL_SPEED_SCALE: f32 = 1.3;
/// Pixels scrolled per wheel notch in the settings panel.
const SETTINGS_WHEEL_STEP: f32 = 96.0 * SCROLL_SPEED_SCALE;
/// Rows per wheel notch, in the same sign convention as winit: positive
/// values mean the content moves down (revealing older scrollback).
const WHEEL_ROWS_PER_LINE: f32 = 5.0;
/// Scroll-speed multiplier from the user's own touchpad/pointer velocity.
/// Slow movements stay precise; fast swipes cover up to 4x the distance.
fn scroll_velocity_multiplier(speed_px_s: f32) -> f32 {
    if !speed_px_s.is_finite() {
        return 1.0;
    }
    let extra = ((speed_px_s - 120.0) / 280.0).clamp(0.0, 3.0);
    1.0 + extra
}

/// Scroll-speed multiplier for rapid wheel notches in one burst.
fn wheel_burst_multiplier(notches: f32) -> f32 {
    if !notches.is_finite() {
        return 1.0;
    }
    let extra = ((notches - 1.0).max(0.0) * 0.35).clamp(0.0, 3.0);
    1.0 + extra
}
/// How long copy/paste status feedback stays on screen.
const TOAST_DURATION: Duration = Duration::from_millis(1800);

/// Maximum characters accepted in the search bar and command palette queries.
/// Keeps pathological clipboard pastes from reaching the text shaper.
const SEARCH_INPUT_MAX_CHARS: usize = 512;
const PALETTE_INPUT_MAX_CHARS: usize = 256;

/// Next scroll offset for the settings panel. Kept pure so the speed and
/// clamping rules are covered by unit tests.
fn settings_scroll_target(current: f32, delta_lines: f32, scale: f32, max: f32) -> f32 {
    (current - delta_lines * SETTINGS_WHEEL_STEP * scale).clamp(0.0, max.max(0.0))
}

/// A left click outside the open settings panel dismisses it.
fn settings_outside_click(
    open: bool,
    left_button: bool,
    panel: Option<Rect>,
    x: f32,
    y: f32,
) -> bool {
    open && left_button && panel.is_some_and(|rect| !rect.contains(x, y))
}

/// Scroll the settings panel by a raw pixel drag (pointer or touchpad).
/// Positive `delta_y` moves the finger down and therefore scrolls content up.
fn settings_scroll_by_pixels(current: f32, delta_y: f32, max: f32) -> f32 {
    let max = if max.is_finite() { max.max(0.0) } else { 0.0 };
    let next = current - delta_y * SCROLL_SPEED_SCALE;
    if next.is_finite() {
        next.clamp(0.0, max)
    } else {
        current.clamp(0.0, max)
    }
}

/// Logical pixels reported per wheel notch when a platform delivers wheel
/// input as pixel deltas (for example Wayland axis events without value120).
const WHEEL_NOTCH_PIXELS: f32 = 15.0;

/// Map a winit wheel/touchpad event to a settings scroll offset. Line
/// deltas keep the DPI-aware notch step. Wheel pixel deltas are converted
/// back to notches so mice scroll at full speed even when the compositor
/// does not send discrete axis values; finger/touchpad pixel deltas track
/// the content 1:1 (with the 30% speed boost).
fn settings_scroll_from_delta(
    current: f32,
    delta: MouseScrollDelta,
    scale: f32,
    max: f32,
    source: ScrollSource,
) -> f32 {
    match delta {
        MouseScrollDelta::LineDelta(_, y) => settings_scroll_target(current, y, scale, max),
        MouseScrollDelta::PixelDelta(pos) => {
            let y = pos.y as f32;
            if source == ScrollSource::Wheel {
                let notches = y / (WHEEL_NOTCH_PIXELS * scale.max(0.01));
                settings_scroll_target(current, notches, scale, max)
            } else {
                settings_scroll_by_pixels(current, y, max)
            }
        }
        _ => current.clamp(0.0, max.max(0.0)),
    }
}

struct Tab {
    id: usize,
    /// Tab strip group this pane belongs to (split panes share a group).
    group: usize,
    terminal: Terminal,
    pty: Option<u32>,
    exited: bool,
    title: String,
    cwd: String,
    selection: Option<Selection>,
    /// Set when this pane closes so its PTY reader thread stops waiting.
    shutdown: Arc<AtomicBool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SplitAxis {
    Columns,
    Rows,
}

#[derive(Clone, Debug)]
enum SplitNode {
    Leaf {
        tab: usize,
    },
    Split {
        axis: SplitAxis,
        ratio: f32,
        first: Box<SplitNode>,
        second: Box<SplitNode>,
    },
}

impl SplitNode {
    fn contains(&self, tab: usize) -> bool {
        match self {
            SplitNode::Leaf { tab: t } => *t == tab,
            SplitNode::Split { first, second, .. } => first.contains(tab) || second.contains(tab),
        }
    }

    fn collect(
        &self,
        area: Rect,
        gap: f32,
        rects: &mut Vec<(usize, Rect)>,
        handles: &mut Vec<SplitHandleUi>,
        path: Vec<bool>,
    ) {
        match self {
            SplitNode::Leaf { tab } => rects.push((*tab, area)),
            SplitNode::Split {
                axis,
                ratio,
                first,
                second,
            } => {
                let ratio = ratio.clamp(0.1, 0.9);
                let (a, b, divider) = match axis {
                    SplitAxis::Columns => {
                        let first_w = ((area.w - gap) * ratio).max(1.0);
                        let second_w = (area.w - gap - first_w).max(1.0);
                        (
                            Rect::new(area.x, area.y, first_w, area.h),
                            Rect::new(area.x + first_w + gap, area.y, second_w, area.h),
                            Rect::new(area.x + first_w, area.y, gap, area.h),
                        )
                    }
                    SplitAxis::Rows => {
                        let first_h = ((area.h - gap) * ratio).max(1.0);
                        let second_h = (area.h - gap - first_h).max(1.0);
                        (
                            Rect::new(area.x, area.y, area.w, first_h),
                            Rect::new(area.x, area.y + first_h + gap, area.w, second_h),
                            Rect::new(area.x, area.y + first_h, area.w, gap),
                        )
                    }
                };
                handles.push(SplitHandleUi {
                    path: path.clone(),
                    columns: *axis == SplitAxis::Columns,
                    area,
                    rect: divider,
                });
                let mut first_path = path.clone();
                first_path.push(false);
                first.collect(a, gap, rects, handles, first_path);
                let mut second_path = path;
                second_path.push(true);
                second.collect(b, gap, rects, handles, second_path);
            }
        }
    }

    fn replace_leaf(&mut self, tab: usize, replacement: SplitNode) -> bool {
        match self {
            SplitNode::Leaf { tab: t } => {
                if *t == tab {
                    *self = replacement;
                    true
                } else {
                    false
                }
            }
            SplitNode::Split { first, second, .. } => {
                first.replace_leaf(tab, replacement.clone())
                    || second.replace_leaf(tab, replacement)
            }
        }
    }

    fn remove_tab(self, tab: usize) -> Option<SplitNode> {
        match self {
            SplitNode::Leaf { tab: t } => {
                if t == tab {
                    None
                } else {
                    Some(SplitNode::Leaf { tab: t })
                }
            }
            SplitNode::Split {
                axis,
                ratio,
                first,
                second,
            } => match (first.remove_tab(tab), second.remove_tab(tab)) {
                (Some(a), Some(b)) => Some(SplitNode::Split {
                    axis,
                    ratio,
                    first: Box::new(a),
                    second: Box::new(b),
                }),
                (Some(a), None) => Some(a),
                (None, Some(b)) => Some(b),
                (None, None) => None,
            },
        }
    }

    fn set_ratio(&mut self, path: &[bool], ratio: f32) {
        let Some((&head, tail)) = path.split_first() else {
            if let SplitNode::Split { ratio: r, .. } = self {
                *r = ratio.clamp(0.1, 0.9);
            }
            return;
        };
        if let SplitNode::Split { first, second, .. } = self {
            if head {
                second.set_ratio(tail, ratio);
            } else {
                first.set_ratio(tail, ratio);
            }
        }
    }
}

#[derive(Clone)]
struct SplitDrag {
    path: Vec<bool>,
    axis: SplitAxis,
    area: Rect,
}

#[derive(Clone, Copy)]
struct ScrollbarDrag {
    tab_id: usize,
    track: Rect,
    thumb_h: f32,
    grab: f32,
}

#[derive(Clone, Copy)]
struct PaletteCmd {
    id: &'static str,
    label: &'static str,
}

struct Gpu {
    _instance: wgpu::Instance,
    surface: wgpu::Surface<'static>,
    adapter: wgpu::Adapter,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    transparent: bool,
}

struct App {
    proxy: EventLoopProxy,
    presets: PresetFile,
    config: Config,
    /// Resolved theme name last synchronised to Starship and fastfetch.
    synced_theme: Option<String>,
    /// Latest desktop colour-scheme preference; `None` means unknown (dark).
    system_light: Option<bool>,
    appearance: appearance::SystemAppearance,
    lang: Lang,
    ui: UiState,
    measure: MeasureCache,
    scene: Scene,
    pty: Arc<PtyManager>,
    pty_events: PtyQueue,
    shell_install_slot: ShellInstallSlot,
    starship_install_slot: StarshipInstallSlot,
    starship_installing: bool,
    tabs: Vec<Tab>,
    active: usize,
    next_tab_id: usize,
    window: Option<Arc<dyn Window>>,
    window_id: Option<WindowId>,
    window_focused: bool,
    /// Last title applied to the platform window, to avoid redundant updates.
    window_title: String,
    /// Set by UI actions that need the event loop to exit cleanly.
    exit_requested: bool,
    gpu: Option<Gpu>,
    renderer: Option<Renderer>,
    logos: Vec<Image>,
    window_icon_sources: icons::WindowIconSources,
    window_icon_palette: Option<([u8; 3], [u8; 3])>,
    window_icon_generation: u64,
    clipboard: Option<Clipboard>,
    modifiers: ModifiersState,
    save_deadline: Option<Instant>,
    save_dirty: bool,
    sync_started: Option<Instant>,
    next_cwd_poll: Instant,
    last_input: Instant,
    last_drawn_blink_phase: bool,
    toast_until: Option<Instant>,
    selection_drag: bool,
    /// Becomes true once a drag has actually made a range or a double/triple
    /// click selected a word/line, so a single click does not become selection.
    selection_drag_keep: bool,
    mouse_button_down: Option<u8>,
    last_mouse_cell: Option<(usize, usize)>,
    last_click: Option<(Instant, (usize, usize), u8)>,
    last_topbar_click: Option<Instant>,
    last_cols: usize,
    last_rows: usize,
    last_cell_px: (u32, u32),
    /// Fractional rows left over from smooth touchpad/wheel scrolling.
    scroll_remainder: f32,
    /// Accumulated wheel notches in the current rapid-scroll burst.
    scroll_wheel_burst: f32,
    scroll_wheel_at: Option<Instant>,
    /// Smoothed touchpad/pointer scroll velocity in logical pixels per second.
    scroll_px_speed: f32,
    scroll_px_at: Option<Instant>,
    scroll_drag: Option<ScrollbarDrag>,
    config_stamp: (FileStamp, FileStamp),
    next_config_poll: Instant,
    // Stage 3 state: panes, search, palette, paste guard.
    split_trees: BTreeMap<usize, SplitNode>,
    next_group_id: usize,
    group_focus: BTreeMap<usize, usize>,
    split_drag: Option<SplitDrag>,
    last_panes: Vec<(usize, Rect)>,
    last_handles: Vec<SplitHandleUi>,
    last_term_area: Rect,
    last_pad: f32,
    search_open: bool,
    search_query: String,
    search_case: bool,
    search_regex: bool,
    search_matches: Vec<SearchMatch>,
    search_current: usize,
    palette_open: bool,
    palette_query: String,
    palette_selected: usize,
    palette_filtered: Vec<PaletteCmd>,
    pending_paste: Option<String>,
    dnd_fetch: Option<AsyncRequestSerial>,
    drop_state: DropState,
}

/// Pending drag-and-drop payload. Data prefetched on `DragEntered` stays
/// pending until `DragDropped`; a data transfer that arrives after the drop
/// is delivered immediately.
#[derive(Default)]
struct DropState {
    pending: Option<Vec<String>>,
    dropped: bool,
}

impl DropState {
    fn enter(&mut self) {
        self.pending = None;
        self.dropped = false;
    }

    fn drop_pending(&mut self) -> Option<Vec<String>> {
        self.dropped = true;
        self.pending.take()
    }

    fn leave(&mut self) {
        self.pending = None;
        self.dropped = false;
    }

    fn data(&mut self, paths: Vec<String>) -> Option<Vec<String>> {
        if self.dropped {
            Some(paths)
        } else {
            self.pending = Some(paths);
            None
        }
    }
}

fn new_tab_size(
    term_area: Rect,
    pad: f32,
    cell_px: (u32, u32),
    fallback: (usize, usize),
) -> (usize, usize) {
    if term_area.w > 1.0 && term_area.h > 1.0 && pad.is_finite() {
        let cell_w = cell_px.0.max(1) as f32;
        let cell_h = cell_px.1.max(1) as f32;
        let usable_w = (term_area.w - 2.0 * pad).max(cell_w);
        let usable_h = (term_area.h - 2.0 * pad).max(cell_h);
        let cols = (usable_w / cell_w).floor() as usize;
        let rows = (usable_h / cell_h).floor() as usize;
        return (cols.max(2), rows.max(2));
    }
    (fallback.0.max(2), fallback.1.max(2))
}

fn split_pane_size(cols: usize, rows: usize, axis: SplitAxis) -> (usize, usize) {
    let cols = cols.max(4);
    let rows = rows.max(4);
    match axis {
        SplitAxis::Columns => ((cols / 2).max(2), rows),
        SplitAxis::Rows => (cols, (rows / 2).max(2)),
    }
}

type FileStamp = Option<(SystemTime, u64)>;

fn file_stamp(path: std::path::PathBuf) -> FileStamp {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

fn config_stamp() -> (FileStamp, FileStamp) {
    (
        file_stamp(app_config::config_path()),
        file_stamp(app_config::conf_path()),
    )
}
fn config_json_needs_sync(existing: Option<&str>, config: &Config) -> bool {
    let expected = config.to_json_merged(existing);
    match existing {
        Some(raw) => match (
            serde_json::from_str::<serde_json::Value>(raw),
            serde_json::from_str::<serde_json::Value>(&expected),
        ) {
            (Ok(old), Ok(new)) => old != new,
            _ => true,
        },
        None => true,
    }
}

fn save_config_json(existing: Option<&str>, config: &Config) -> Result<(), String> {
    app_config::save_config(&config.to_json_merged(existing))
}

fn effective_mono(config: &Config) -> String {
    let name = config.font_family.trim();
    if name.is_empty() {
        "monospace".to_string()
    } else {
        name.to_string()
    }
}

fn cursor_shape_from_config(style: &str) -> CursorShape {
    match style {
        "bar" => CursorShape::Bar,
        "underline" => CursorShape::Underline,
        _ => CursorShape::Block,
    }
}

fn theme_rgb(hex: &str) -> Rgb {
    hex_to_rgb(hex)
}

fn directory_title(path: &str) -> String {
    let clean = path.trim_end_matches(['/', '\\']);
    if clean.is_empty() {
        return "/".to_string();
    }
    clean
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or("/")
        .to_string()
}

const MAX_PNG_INPUT_BYTES: usize = 32 * 1024 * 1024;
const MAX_PNG_DIMENSION: u32 = 4096;
const MAX_PNG_RGBA_BYTES: usize = 64 * 1024 * 1024;

pub(crate) fn decode_png_rgba(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    if bytes.len() > MAX_PNG_INPUT_BYTES {
        return None;
    }
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    {
        let hdr = reader.info();
        if hdr.width == 0
            || hdr.height == 0
            || hdr.width > MAX_PNG_DIMENSION
            || hdr.height > MAX_PNG_DIMENSION
        {
            return None;
        }
        let rgba_bytes = (hdr.width as usize)
            .checked_mul(hdr.height as usize)?
            .checked_mul(4)?;
        if rgba_bytes > MAX_PNG_RGBA_BYTES {
            return None;
        }
    }
    let output_size = reader.output_buffer_size()?;
    if output_size > MAX_PNG_RGBA_BYTES {
        return None;
    }
    let mut buf = vec![0u8; output_size];
    let info = reader.next_frame(&mut buf).ok()?;
    let data = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => data.to_vec(),
        png::ColorType::Rgb => data
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|px| [px[0], px[1], px[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => data
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|px| [px[0], px[0], px[0], px[1]])
            .collect(),
        png::ColorType::Grayscale => data.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return None,
    };
    let expected = (info.width as usize)
        .checked_mul(info.height as usize)?
        .checked_mul(4)?;
    if rgba.len() != expected {
        return None;
    }
    Some((info.width, info.height, rgba))
}

fn logo_image(id: u32, bytes: &[u8], tint: [u8; 3], generation: u64) -> Option<Image> {
    let (width, height, mut pixels) = decode_png_rgba(bytes)?;
    for px in pixels.as_chunks_mut::<4>().0 {
        px[0] = tint[0];
        px[1] = tint[1];
        px[2] = tint[2];
    }
    Some(Image {
        id,
        width,
        height,
        generation,
        pixels,
    })
}

fn window_icon() -> Option<Icon> {
    let (width, height, rgba) =
        decode_png_rgba(include_bytes!("../../../assets/icons/128x128.png"))?;
    let icon: Icon = RgbaIcon::new(rgba, width, height).ok()?.into();
    Some(icon)
}

impl App {
    fn new(proxy: EventLoopProxy) -> Self {
        let presets = presets();
        let raw = app_config::load_config();
        let mut config = raw
            .as_deref()
            .map(|raw| Config::from_json(raw, &presets))
            .unwrap_or_else(|| Config::defaults(&presets));
        if let Some(conf) = app_config::load_conf() {
            config.apply_conf(&conf, &presets);
            if config_json_needs_sync(raw.as_deref(), &config) {
                if let Err(err) = save_config_json(raw.as_deref(), &config) {
                    eprintln!("darky: could not sync config.json from darky.conf: {err}");
                }
            }
        } else if let Err(err) = app_config::save_conf(&config.to_conf()) {
            eprintln!("darky: could not create darky.conf: {err}");
        }
        // Let the background poller deliver the initial system preference;
        // never run gdbus/gsettings synchronously on the UI startup path.
        let system_light = None;
        let appearance = appearance::SystemAppearance::start(
            Duration::from_millis(1500),
            config.mode == "system",
        );
        let lang = detect_lang();
        let now = Instant::now();
        let config_stamp = config_stamp();

        let save_dirty = false;

        let window_icon_sources = icons::WindowIconSources::load();
        let ui = UiState {
            window_icons: window_icon_sources.availability(),
            window_icon_hover_sprites: window_icon_sources.explicit_hover_availability(),
            ..Default::default()
        };

        let mut logos = Vec::new();
        let window_icon_palette =
            resolve_theme(&presets, &config.theme, &config.mode, system_light)
                .map(|theme| (theme_rgb(&theme.foreground), theme_rgb(&theme.background)));
        let (icon_fg, icon_bg) = window_icon_palette.unwrap_or(([230, 230, 230], [13, 14, 18]));
        let window_icon_generation = 1;
        if let Some(img) = logo_image(
            icons::LOGO_SMALL_ID,
            include_bytes!("../../../assets/icons/mark.png"),
            icon_fg,
            window_icon_generation,
        ) {
            logos.push(img);
        }
        logos.extend(window_icon_sources.images(icon_fg, icon_bg, window_icon_generation));

        Self {
            proxy,
            presets,
            config,
            synced_theme: None,
            system_light,
            appearance,
            lang,
            ui,
            measure: MeasureCache::default(),
            scene: Scene::new(),
            pty: Arc::new(PtyManager::new()),
            pty_events: Arc::new(Mutex::new(VecDeque::new())),
            shell_install_slot: Arc::new(Mutex::new(None)),
            starship_install_slot: Arc::new(Mutex::new(None)),
            starship_installing: false,
            tabs: Vec::new(),
            active: 0,
            next_tab_id: 0,
            window: None,
            window_id: None,
            window_focused: true,
            window_title: String::new(),
            exit_requested: false,
            gpu: None,
            renderer: None,
            logos,
            window_icon_sources,
            window_icon_palette,
            window_icon_generation,
            clipboard: Clipboard::new().ok(),
            modifiers: ModifiersState::empty(),
            save_deadline: if save_dirty {
                Some(now + Duration::from_millis(150))
            } else {
                None
            },
            save_dirty,
            sync_started: None,
            next_cwd_poll: now + Duration::from_millis(450),
            last_input: now,
            last_drawn_blink_phase: true,
            toast_until: None,
            selection_drag: false,
            selection_drag_keep: false,
            mouse_button_down: None,
            last_mouse_cell: None,
            last_click: None,
            last_topbar_click: None,
            last_cols: 80,
            last_rows: 24,
            last_cell_px: (8, 16),
            scroll_remainder: 0.0,
            scroll_wheel_burst: 0.0,
            scroll_wheel_at: None,
            scroll_px_speed: 0.0,
            scroll_px_at: None,
            scroll_drag: None,
            config_stamp,
            next_config_poll: now + Duration::from_millis(500),
            split_trees: BTreeMap::new(),
            next_group_id: 1,
            group_focus: BTreeMap::new(),
            split_drag: None,
            last_panes: Vec::new(),
            last_handles: Vec::new(),
            last_term_area: Rect::new(0.0, 0.0, 1.0, 1.0),
            last_pad: 0.0,
            search_open: false,
            search_query: String::new(),
            search_case: false,
            search_regex: false,
            search_matches: Vec::new(),
            search_current: 0,
            palette_open: false,
            palette_query: String::new(),
            palette_selected: 0,
            palette_filtered: Vec::new(),
            pending_paste: None,
            dnd_fetch: None,
            drop_state: DropState::default(),
        }
    }

    fn request_redraw(&self) {
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    fn sync_window_title(&mut self) {
        let next = self
            .tabs
            .get(self.active)
            .map(|tab| window_title_for(&tab.terminal.title))
            .unwrap_or_else(|| "Darky".to_string());
        if next == self.window_title {
            return;
        }
        if let Some(window) = &self.window {
            window.set_title(&next);
            self.window_title = next;
        }
    }

    fn schedule_save(&mut self) {
        self.save_dirty = true;
        self.save_deadline = Some(Instant::now() + Duration::from_millis(250));
    }

    fn flush_save(&mut self) {
        if !self.save_dirty {
            return;
        }
        self.save_dirty = false;
        self.save_deadline = None;
        let existing = app_config::load_config();
        let json = self.config.to_json_merged(existing.as_deref());
        if let Err(err) = app_config::save_config(&json) {
            eprintln!("darky: could not save config: {err}");
        }
        if let Err(err) = app_config::save_conf(&self.config.to_conf()) {
            eprintln!("darky: could not save darky.conf: {err}");
        }
        self.config_stamp = config_stamp();
    }

    /// Pick up edits to `config.json` (manual or from `darky-theme`) without
    /// restarting the app.
    fn poll_config(&mut self, now: Instant) -> bool {
        if now < self.next_config_poll {
            return false;
        }
        self.next_config_poll = now + Duration::from_millis(500);
        if self.save_dirty {
            return false;
        }
        let stamp = config_stamp();
        if stamp == self.config_stamp {
            return false;
        }
        let old_stamp = self.config_stamp;
        self.config_stamp = stamp;
        let raw = app_config::load_config();
        let conf = app_config::load_conf();
        if raw.is_none() && conf.is_none() {
            return false;
        }
        let json_changed = stamp.0 != old_stamp.0;
        let conf_changed = stamp.1 != old_stamp.1;
        let json_only = json_changed && !conf_changed && raw.is_some();
        let mut config = raw
            .as_deref()
            .map(|raw| Config::from_json(raw, &self.presets))
            .unwrap_or_else(|| Config::defaults(&self.presets));
        if let Some(conf) = &conf {
            // When only config.json changed (for example `darky-theme` or a
            // manual edit), the stale darky.conf must not override the new
            // JSON values; resync it below instead.
            if !json_only {
                config.apply_conf(conf, &self.presets);
            }
        }
        if json_only {
            if let Err(err) = app_config::save_conf(&config.to_conf()) {
                eprintln!("darky: could not sync darky.conf: {err}");
            }
            self.config_stamp = config_stamp();
        } else if conf_changed && config_json_needs_sync(raw.as_deref(), &config) {
            // `darky.conf` is the file that changed: mirror the merged
            // settings back into config.json while preserving unknown keys.
            if let Err(err) = save_config_json(raw.as_deref(), &config) {
                eprintln!("darky: could not sync config.json from darky.conf: {err}");
            }
            self.config_stamp = config_stamp();
        }
        self.config = config;
        self.apply_config();
        true
    }

    fn blink_on(&self, now: Instant) -> bool {
        let term_blink = self
            .tabs
            .get(self.active)
            .map(|tab| tab.terminal.cursor_blink)
            .unwrap_or(true);
        if !self.config.cursor_blink || !term_blink {
            return true;
        }
        let elapsed = now.saturating_duration_since(self.last_input).as_millis() as u64;
        (elapsed / 530).is_multiple_of(2)
    }

    fn show_toast(&mut self, text: impl Into<String>, is_error: bool) {
        self.ui.toast = Some((text.into(), is_error));
        self.toast_until = Some(Instant::now() + TOAST_DURATION);
        self.request_redraw();
    }

    fn clipboard_store(&mut self, text: String) -> bool {
        if self.clipboard.is_none() {
            self.clipboard = Clipboard::new().ok();
        }
        match &mut self.clipboard {
            Some(clipboard) => match clipboard.set_text(text) {
                Ok(()) => true,
                Err(err) => {
                    eprintln!("darky: clipboard write failed: {err}");
                    false
                }
            },
            None => false,
        }
    }

    fn clipboard_fetch(&mut self) -> Option<String> {
        if self.clipboard.is_none() {
            self.clipboard = Clipboard::new().ok();
        }
        self.clipboard.as_mut().and_then(|cb| cb.get_text().ok())
    }

    fn apply_config(&mut self) {
        self.appearance
            .set_system_mode(self.config.mode == "system");
        let mono = effective_mono(&self.config);
        if let Some(renderer) = &mut self.renderer {
            renderer.mono_family = mono;
        }
        let theme = resolve_theme(
            &self.presets,
            &self.config.theme,
            &self.config.mode,
            self.system_light,
        )
        .cloned();
        if let Some(theme) = theme {
            if self.synced_theme.as_deref() != Some(theme.name.as_str()) {
                let config_changed = self.sync_theme_integrations(&theme);
                self.synced_theme = Some(theme.name.clone());
                if config_changed {
                    self.schedule_save();
                }
            }
            let fg = theme_rgb(&theme.foreground);
            let bg = theme_rgb(&theme.background);
            let cursor = theme_rgb(&theme.cursor);
            let mut palette = [bg; 16];
            for (i, color) in theme.palette.iter().take(16).enumerate() {
                palette[i] = theme_rgb(color);
            }
            let shape = cursor_shape_from_config(&self.config.cursor_style);
            for tab in &mut self.tabs {
                tab.terminal
                    .set_theme_colors(fg, bg, cursor, palette, theme.light);
                tab.terminal.cursor_shape = shape;
                tab.terminal.default_cursor_shape = shape;
                tab.terminal.default_cursor_blink = self.config.cursor_blink;
            }
            self.refresh_window_icons(fg, bg);
        }
        self.request_redraw();
    }

    fn sync_theme_integrations(&mut self, theme: &ThemeDef) -> bool {
        let config_base = app_config::config_base();
        integrations::apply_fastfetch_theme(theme, &config_base);
        let path = integrations::starship_config_path();
        match integrations::sync_starship_palette_for_mode(&path, theme.light) {
            Ok(Some(palette)) => {
                if self.config.starship_theme != palette {
                    self.config.starship_theme = palette;
                    return true;
                }
            }
            Ok(None) => {}
            Err(err) => eprintln!("darky: could not sync Starship palette: {err}"),
        }
        false
    }

    fn refresh_window_icons(&mut self, fg: [u8; 3], bg: [u8; 3]) {
        if self.window_icon_palette == Some((fg, bg)) {
            return;
        }
        self.window_icon_palette = Some((fg, bg));
        self.window_icon_generation = self.window_icon_generation.wrapping_add(1);
        self.logos.clear();
        if let Some(img) = logo_image(
            icons::LOGO_SMALL_ID,
            include_bytes!("../../../assets/icons/mark.png"),
            fg,
            self.window_icon_generation,
        ) {
            self.logos.push(img);
        }
        self.logos.extend(
            self.window_icon_sources
                .images(fg, bg, self.window_icon_generation),
        );
    }

    fn add_tab(&mut self) {
        let (cols, rows) = new_tab_size(
            self.last_term_area,
            self.last_pad,
            self.last_cell_px,
            (self.last_cols, self.last_rows),
        );
        let group = self.next_group_id;
        self.next_group_id += 1;
        if self.add_tab_at(None, cols, rows, group, true).is_some() {
            self.request_redraw();
        }
    }

    /// Create a pane positioned at `cwd` (or the initial directory) with its
    /// own PTY inside `group`. When `select` is false the caller decides
    /// which pane is active.
    fn add_tab_at(
        &mut self,
        cwd: Option<&str>,
        cols: usize,
        rows: usize,
        group: usize,
        select: bool,
    ) -> Option<usize> {
        let previous_active = (select && !self.tabs.is_empty()).then_some(self.active);
        self.next_tab_id += 1;
        let tab_id = self.next_tab_id;
        let initial_cwd = PtyManager::initial_cwd(cwd);
        let title = directory_title(&initial_cwd);
        let mut terminal = Terminal::new(cols, rows, SCROLLBACK_LINES);
        terminal.cwd = Some(initial_cwd.clone());
        terminal.cell_px = self.last_cell_px;
        terminal.screen_px = (
            (cols as f32 * self.last_cell_px.0 as f32).round() as u32,
            (rows as f32 * self.last_cell_px.1 as f32).round() as u32,
        );
        let (pixel_w, pixel_h) = terminal.screen_px;

        let shell = {
            let value = self.config.shell.trim();
            if value.is_empty() {
                None
            } else {
                Some(value.to_string())
            }
        };

        let light_theme = resolve_theme(
            &self.presets,
            &self.config.theme,
            &self.config.mode,
            self.system_light,
        )
        .is_some_and(|t| t.light);
        let queued = Arc::clone(&self.pty_events);
        let proxy = self.proxy.clone();
        let shutdown = Arc::new(AtomicBool::new(false));
        let reader_shutdown = Arc::clone(&shutdown);
        let pty_id = match self.pty.spawn(
            shell,
            Some(initial_cwd.clone()),
            cols as u16,
            rows as u16,
            pixel_w.min(u16::MAX as u32) as u16,
            pixel_h.min(u16::MAX as u32) as u16,
            light_theme,
            move |event| {
                enqueue_pty_event(
                    &queued,
                    tab_id,
                    event,
                    || proxy.wake_up(),
                    reader_shutdown.as_ref(),
                );
            },
        ) {
            Ok(id) => Some(id),
            Err(err) => {
                let message = format!(
                    "\r\n\x1b[31m{}{}\x1b[0m\r\n",
                    messages(self.lang).could_not_start_shell,
                    err
                );
                terminal.feed(message.as_bytes());
                None
            }
        };
        // A spawn failure is shown as an in-terminal error and keeps the tab
        // open; only a real shell exit event marks the tab exited (close-on-exit).
        let exited = false;

        let tab = Tab {
            id: tab_id,
            group,
            terminal,
            pty: pty_id,
            exited,
            title,
            cwd: initial_cwd,
            selection: None,
            shutdown,
        };
        self.tabs.push(tab);
        let index = self.tabs.len() - 1;
        if select {
            self.active = index;
        }
        self.group_focus.entry(group).or_insert(tab_id);
        if select {
            self.group_focus.insert(group, tab_id);
        }
        if select {
            self.clear_pointer_interaction();
            self.refresh_active_grid();
            self.report_focus_transition(previous_active, Some(index));
        }
        self.apply_config();
        Some(index)
    }

    fn close_tab(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        let was_active = index == self.active;
        let tab = self.tabs.remove(index);
        let tab_id = tab.id;
        let group = tab.group;
        tab.shutdown.store(true, Ordering::Release);
        if let Some(id) = tab.pty {
            let _ = self.pty.close(id);
        }
        let group_remaining: Vec<usize> = self
            .tabs
            .iter()
            .filter(|t| t.group == group)
            .map(|t| t.id)
            .collect();
        if let Some(tree) = self.split_trees.remove(&group) {
            match tree.remove_tab(tab_id) {
                Some(node @ SplitNode::Split { .. }) if group_remaining.len() > 1 => {
                    self.split_trees.insert(group, node);
                }
                _ => {}
            }
        }
        if group_remaining.is_empty() {
            self.group_focus.remove(&group);
        }
        if self.tabs.is_empty() {
            self.active = 0;
            self.clear_pointer_interaction();
            self.refresh_active_grid();
            self.sync_window_title();
            self.flush_save();
            return;
        }
        if index < self.active {
            self.active -= 1;
        } else if index == self.active {
            let remembered = self
                .group_focus
                .get(&group)
                .copied()
                .and_then(|id| self.tabs.iter().position(|t| t.id == id));
            self.active = remembered
                .or_else(|| self.tabs.iter().position(|t| t.group == group))
                .unwrap_or(index.min(self.tabs.len() - 1));
        }
        if self.active >= self.tabs.len() {
            self.active = self.tabs.len() - 1;
        }
        if let Some(tab) = self.tabs.get(self.active) {
            self.group_focus.insert(tab.group, tab.id);
        }
        self.clear_pointer_interaction();
        self.refresh_active_grid();
        if was_active {
            self.report_focus_transition(None, Some(self.active));
        }
        self.sync_window_title();
    }

    fn clear_pointer_interaction(&mut self) {
        self.selection_drag = false;
        self.selection_drag_keep = false;
        self.mouse_button_down = None;
        self.scroll_drag = None;
        self.split_drag = None;
        self.ui.drag_slider = None;
        self.last_mouse_cell = None;
    }

    /// Tell a mouse-aware program that a held button was released before a
    /// focus change or pointer leave clears our local tracking state.
    fn release_held_pointer_button(&mut self, position: Option<PhysicalPosition<f64>>) {
        let Some(button_code) = self.mouse_button_down.take() else {
            return;
        };
        let mouse_active = self
            .tabs
            .get(self.active)
            .is_some_and(|tab| tab.terminal.mouse_mode != MouseMode::Off);
        if !mouse_active {
            return;
        }
        let cell = position
            .and_then(|p| self.mouse_report_cell_clamped(p.x as f32, p.y as f32))
            .or(self.last_mouse_cell);
        if let Some((col, row)) = cell {
            self.send_mouse_report(button_code, MouseReport::Release, col, row);
        }
    }

    fn refresh_active_grid(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            self.ui.grid = None;
            self.ui.term_rect = None;
            return;
        };
        let Some(&(_, rect)) = self.last_panes.iter().find(|(id, _)| *id == tab.id) else {
            self.ui.grid = None;
            self.ui.term_rect = None;
            return;
        };
        let cell_w = self.last_cell_px.0.max(1) as f32;
        let cell_h = self.last_cell_px.1.max(1) as f32;
        let pad = self.last_pad;
        let mut clip = rect;
        if self.ui.settings_open {
            if let Some(panel) = self.ui.panel_rect {
                if panel.intersects(&rect) {
                    let cut = if i18n::is_rtl(self.lang) {
                        Rect::new(panel.right(), panel.y, clip.right() - panel.right(), clip.h)
                    } else {
                        Rect::new(clip.x, panel.y, panel.x - clip.x, clip.h)
                    };
                    if let Some(inter) = clip.intersect(&cut) {
                        clip = inter;
                    }
                }
            }
        }
        self.ui.grid = Some(GridGeom {
            origin_x: rect.x + pad,
            origin_y: rect.y + pad,
            cell_w,
            cell_h,
            cols: tab.terminal.cols,
            rows: tab.terminal.rows,
            clip,
        });
        self.ui.term_rect = Some(rect);
    }

    fn send_to_tab_id(&mut self, tab_id: usize, data: &[u8]) {
        let Some(pty_id) = self
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .and_then(|t| t.pty)
        else {
            return;
        };
        let pty = Arc::clone(&self.pty);
        if let Err(err) = pty.write_bytes(pty_id, data) {
            eprintln!("darky: write failed: {err}");
        }
    }

    /// Notify only the old/new active terminals that enable mode 1004 when
    /// keyboard focus moves between tabs, groups or split panes.
    fn report_focus_transition(&mut self, old_index: Option<usize>, new_index: Option<usize>) {
        if !self.window_focused {
            return;
        }
        let old = old_index.and_then(|i| {
            let tab = self.tabs.get(i)?;
            tab.terminal.focus_reporting.then_some(tab.id)
        });
        let new = new_index.and_then(|i| {
            let tab = self.tabs.get(i)?;
            tab.terminal.focus_reporting.then_some(tab.id)
        });
        if old == new {
            return;
        }
        if let Some(id) = old {
            self.send_to_tab_id(id, b"\x1b[O");
        }
        if let Some(id) = new {
            self.send_to_tab_id(id, b"\x1b[I");
        }
    }

    fn select_tab(&mut self, index: usize) {
        if index < self.tabs.len() {
            let group = self.tabs[index].group;
            let id = self.tabs[index].id;
            self.group_focus.insert(group, id);
            if self.active != index {
                let previous = self.active;
                self.active = index;
                self.clear_pointer_interaction();
                self.refresh_active_grid();
                self.report_focus_transition(Some(previous), Some(index));
                self.last_input = Instant::now();
                if self.search_open {
                    self.recompute_search();
                }
                self.sync_window_title();
                self.request_redraw();
            }
        }
    }

    /// Group ids in the order their first pane was opened.
    fn group_ids(&self) -> Vec<usize> {
        let mut out = Vec::new();
        for tab in &self.tabs {
            if !out.contains(&tab.group) {
                out.push(tab.group);
            }
        }
        out
    }

    fn active_group(&self) -> Option<usize> {
        self.tabs.get(self.active).map(|tab| tab.group)
    }

    fn group_rep_index(&self, groups: &[usize], group_pos: usize) -> Option<usize> {
        let group = *groups.get(group_pos)?;
        if self.active_group() == Some(group) {
            return Some(self.active);
        }
        let remembered = self.group_focus.get(&group).copied().and_then(|id| {
            self.tabs
                .iter()
                .position(|t| t.id == id && t.group == group)
        });
        remembered.or_else(|| self.tabs.iter().position(|t| t.group == group))
    }

    fn select_group(&mut self, group_pos: usize) {
        let groups = self.group_ids();
        let Some(index) = self.group_rep_index(&groups, group_pos) else {
            return;
        };
        if index != self.active {
            self.select_tab(index);
        }
    }

    fn close_group_at(&mut self, group_pos: usize) {
        let groups = self.group_ids();
        let Some(group) = groups.get(group_pos).copied() else {
            return;
        };
        let indices: Vec<usize> = self
            .tabs
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, tab)| tab.group == group)
            .map(|(index, _)| index)
            .collect();
        for index in indices {
            self.close_tab(index);
        }
    }

    fn send_active(&mut self, data: &[u8]) {
        if data.is_empty() {
            return;
        }
        let pty = Arc::clone(&self.pty);
        if let Some(tab) = self.tabs.get_mut(self.active) {
            if let Some(id) = tab.pty {
                if let Err(err) = pty.write_bytes(id, data) {
                    eprintln!("darky: write failed: {err}");
                }
            }
        }
    }

    fn process_tab_effects(&mut self, index: usize) {
        let Some(tab) = self.tabs.get_mut(index) else {
            return;
        };
        let responses = tab.terminal.take_responses();
        let clipboard_requests = tab.terminal.take_clipboard_requests();
        let _bell = tab.terminal.take_bell();
        if !responses.is_empty() {
            if let Some(pid) = tab.pty {
                let _ = self.pty.write_bytes(pid, &responses);
            }
        }
        if let Some(cwd) = tab.terminal.cwd.take() {
            if !cwd.is_empty() && cwd != tab.cwd {
                tab.cwd = cwd;
                tab.title = directory_title(&tab.cwd);
            }
        }
        for text in osc52_texts(clipboard_requests, self.config.allow_osc52) {
            let _ = self.clipboard_store(text);
        }
    }

    fn drain_pty_events(&mut self) {
        let events: Vec<(usize, PtyEvent)> = match self.pty_events.lock() {
            Ok(mut queue) => queue.drain(..).collect(),
            Err(_) => return,
        };
        if events.is_empty() {
            return;
        }
        let now = Instant::now();
        let lang = self.lang;
        for (tab_id, event) in events {
            let Some(index) = self.tabs.iter().position(|tab| tab.id == tab_id) else {
                continue;
            };
            match event {
                PtyEvent::Data { data } => {
                    let tab = &mut self.tabs[index];
                    let clears_before = tab.terminal.scrollback_clears;
                    let (offset_before, pushed_before) =
                        (tab.terminal.scroll_offset, tab.terminal.scrolled_lines);
                    tab.terminal.feed(&data);
                    restore_scroll_after_feed(&mut tab.terminal, offset_before, pushed_before);
                    clear_selection_on_scrollback_clear(
                        &tab.terminal,
                        clears_before,
                        &mut tab.selection,
                    );
                    self.process_tab_effects(index);
                    if index == self.active {
                        refresh_search_after_scrollback_clear(
                            &self.tabs[index].terminal,
                            clears_before,
                            &self.search_query,
                            self.search_case,
                            self.search_regex,
                            &mut self.search_matches,
                            &mut self.search_current,
                        );
                    }
                }
                PtyEvent::Exit { code } => {
                    let code =
                        code.or_else(|| self.tabs[index].pty.and_then(|id| self.pty.exit_code(id)));
                    let suffix = match code {
                        Some(code) => format!(" ({})", fmt_num(lang, &code.to_string())),
                        None => String::new(),
                    };
                    let message = format!(
                        "\r\n\x1b[2m[{}{}]\x1b[0m\r\n",
                        messages(lang).process_exited,
                        suffix
                    );
                    let pty_id = {
                        let tab = &mut self.tabs[index];
                        tab.exited = true;
                        tab.terminal.feed(message.as_bytes());
                        tab.pty.take()
                    };
                    if let Some(id) = pty_id {
                        let _ = self.pty.close(id);
                    }
                    self.process_tab_effects(index);
                }
                PtyEvent::Error { message } => {
                    let text = format!("\r\n\x1b[31m{}\x1b[0m\r\n", message);
                    self.tabs[index].terminal.feed(text.as_bytes());
                    self.process_tab_effects(index);
                }
            }
        }
        if self.config.close_on_exit {
            let mut closed = false;
            for index in (0..self.tabs.len()).rev() {
                if self.tabs[index].exited {
                    self.close_tab(index);
                    closed = true;
                }
            }
            if closed {
                self.request_redraw();
                return;
            }
        }
        self.last_input = now;
        let holding = self
            .tabs
            .get(self.active)
            .is_some_and(|t| t.terminal.synchronized_output);
        if holding {
            let started = *self.sync_started.get_or_insert(now);
            if now.saturating_duration_since(started) > Duration::from_millis(150) {
                self.request_redraw();
            }
        } else {
            self.sync_started = None;
            self.request_redraw();
        }
    }

    fn poll_cwds(&mut self) -> bool {
        let mut changed = false;
        for tab in &mut self.tabs {
            if let Some(pty_id) = tab.pty {
                if let Ok(cwd) = self.pty.cwd(pty_id) {
                    if !cwd.is_empty() && cwd != tab.cwd {
                        tab.cwd = cwd;
                        tab.title = directory_title(&tab.cwd);
                        changed = true;
                    }
                }
            }
            if let Some(cwd) = tab.terminal.cwd.take() {
                if !cwd.is_empty() && cwd != tab.cwd {
                    tab.cwd = cwd;
                    tab.title = directory_title(&tab.cwd);
                    changed = true;
                }
            }
        }
        changed
    }

    fn compute_pane_rects(&mut self, term_area: Rect, scale: f32) -> Vec<(usize, Rect)> {
        let gap = 2.0 * scale;
        if let Some(active_tab) = self.tabs.get(self.active) {
            if let Some(tree) = self.split_trees.get(&active_tab.group) {
                if tree.contains(active_tab.id) {
                    let mut rects = Vec::new();
                    let mut handles = Vec::new();
                    tree.collect(term_area, gap, &mut rects, &mut handles, Vec::new());
                    self.last_handles = handles;
                    return rects;
                }
            }
        }
        self.last_handles.clear();
        self.tabs
            .get(self.active)
            .map(|tab| vec![(tab.id, term_area)])
            .unwrap_or_default()
    }

    fn resize_panes(
        &mut self,
        panes: &[(usize, Rect)],
        layout: &Layout,
    ) -> Option<(Rect, usize, usize)> {
        let cell_w = layout.cell_w.max(1.0);
        let cell_h = layout.cell_h.max(1.0);
        let pad = layout.pad;
        let cell_px = (
            layout.cell_w.round().max(1.0) as u32,
            layout.cell_h.round().max(1.0) as u32,
        );
        let mut active_geom = None;
        for &(tab_id, rect) in panes {
            let cols = (((rect.w - 2.0 * pad).max(cell_w)) / cell_w)
                .floor()
                .max(1.0) as usize;
            let rows = (((rect.h - 2.0 * pad).max(cell_h)) / cell_h)
                .floor()
                .max(1.0) as usize;
            let screen_px = (
                (cols as f32 * cell_w).round() as u32,
                (rows as f32 * cell_h).round() as u32,
            );
            let Some(index) = self.tabs.iter().position(|tab| tab.id == tab_id) else {
                continue;
            };
            let tab = &mut self.tabs[index];
            let dims_changed = tab.terminal.cols != cols || tab.terminal.rows != rows;
            let px_changed = tab.terminal.screen_px != screen_px || tab.terminal.cell_px != cell_px;
            tab.terminal.cell_px = cell_px;
            tab.terminal.screen_px = screen_px;
            if dims_changed {
                tab.terminal.resize(cols, rows);
            }
            let pty_id = if dims_changed || px_changed {
                tab.pty
            } else {
                None
            };
            if let Some(pty_id) = pty_id {
                let _ = self.pty.resize(
                    pty_id,
                    cols as u16,
                    rows as u16,
                    screen_px.0.min(u16::MAX as u32) as u16,
                    screen_px.1.min(u16::MAX as u32) as u16,
                );
            }
            if index == self.active {
                active_geom = Some((rect, cols, rows));
            }
        }
        active_geom
    }

    fn selection_text(&self, tab: &Tab) -> Option<String> {
        selection_text_for(&tab.terminal, tab.selection)
    }

    fn copy_selection(&mut self) {
        let msg = messages(self.lang);
        let text = self
            .tabs
            .get(self.active)
            .and_then(|tab| self.selection_text(tab));
        if let Some(text) = text {
            if self.clipboard_store(text) {
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    tab.selection = None;
                }
                self.show_toast(msg.copied, false);
                self.request_redraw();
            } else {
                self.show_toast(msg.copy_failed, true);
            }
        } else {
            self.show_toast(msg.nothing_to_copy, true);
        }
    }

    fn select_all(&mut self) {
        let range = self
            .tabs
            .get(self.active)
            .and_then(|tab| select_all_range(&tab.terminal));
        if let Some(selection) = range {
            if let Some(tab) = self.tabs.get_mut(self.active) {
                tab.selection = Some(selection);
            }
            self.request_redraw();
        }
    }

    fn paste_into_terminal(&mut self) {
        let msg = messages(self.lang);
        let Some(text) = self.clipboard_fetch() else {
            self.show_toast(msg.clipboard_empty, true);
            return;
        };
        if text.is_empty() {
            self.show_toast(msg.clipboard_empty, true);
            return;
        }
        let bracketed = self
            .tabs
            .get(self.active)
            .is_some_and(|tab| tab.terminal.bracketed_paste);
        if self.config.confirm_paste && is_unsafe_paste(&text, bracketed) {
            self.ui.close_dropdowns();
            self.pending_paste = Some(text);
            self.request_redraw();
            return;
        }
        self.paste_text(&text);
    }

    fn paste_text(&mut self, text: &str) {
        let normalized = normalize_paste(text);
        let bracketed = self
            .tabs
            .get(self.active)
            .is_some_and(|tab| tab.terminal.bracketed_paste);
        let mut bytes = Vec::new();
        if bracketed {
            bytes.extend_from_slice(b"\x1b[200~");
        }
        bytes.extend_from_slice(normalized.as_bytes());
        if bracketed {
            bytes.extend_from_slice(b"\x1b[201~");
        }
        self.send_active(&bytes);
        self.last_input = Instant::now();
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.selection = None;
        }
        self.request_redraw();
    }

    fn confirm_paste(&mut self) {
        if let Some(text) = self.pending_paste.take() {
            self.paste_text(&text);
        }
        self.request_redraw();
    }

    fn cancel_paste(&mut self) {
        self.pending_paste = None;
        self.request_redraw();
    }

    fn action_pressed(&self, action: &str, binding: &str) -> bool {
        if binding.is_empty() {
            return false;
        }
        let Some(value) = self.config.keybindings.get(action) else {
            return false;
        };
        let configured = normalize_shortcut(value);
        if configured == binding {
            return true;
        }
        // Ctrl++ is typed as Ctrl+Shift+= on most layouts; treat it as the
        // same zoom shortcut as Ctrl+=.
        action == "zoom_in" && canonical_plus(&configured) == canonical_plus(binding)
    }

    fn set_font_size(&mut self, size: f32) {
        let next = size.round().clamp(10.0, 22.0);
        if (self.config.font_size - next).abs() > f32::EPSILON {
            self.config.font_size = next;
            self.apply_config();
            self.schedule_save();
        }
    }

    fn zoom_font(&mut self, delta: f32) {
        self.set_font_size(self.config.font_size + delta);
    }

    fn drop_paths(&mut self, paths: Vec<String>) {
        let paths: Vec<String> = paths
            .into_iter()
            .filter(|path| !path.is_empty() && !path.contains('\0'))
            .collect();
        if paths.is_empty() {
            return;
        }
        let mut text = String::new();
        for path in paths {
            text.push_str(&shell_quote_path(std::path::Path::new(&path)));
            text.push(' ');
        }
        self.paste_text(&text);
    }

    fn clear_scrollback(&mut self) {
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.terminal.feed(b"\x1b[3J");
            tab.terminal.scroll_offset = 0;
            tab.selection = None;
        }
        if self.search_open {
            self.recompute_search();
        }
        self.request_redraw();
    }

    fn recompute_search(&mut self) {
        self.search_matches.clear();
        if self.search_query.is_empty() {
            self.search_current = 0;
            return;
        }
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        self.search_matches = search_terminal(
            &tab.terminal,
            &self.search_query,
            self.search_case,
            self.search_regex,
        );
        // Start at the most recent match (closest to the prompt).
        self.search_current = self.search_matches.len().saturating_sub(1);
        if !self.search_matches.is_empty() {
            self.jump_to_search_match();
        }
    }

    fn jump_to_search_match(&mut self) {
        let Some(m) = self
            .search_matches
            .get(self.search_current)
            .copied()
            .or_else(|| self.search_matches.first().copied())
        else {
            return;
        };
        if let Some(tab) = self.tabs.get_mut(self.active) {
            let term = &mut tab.terminal;
            if term.alt_active() {
                term.scroll_offset = 0;
            } else {
                let rows = term.rows.max(1) as u64;
                let want_top = m.abs_row.saturating_sub(rows / 2);
                let offset = term.scrolled_lines.saturating_sub(want_top);
                let offset = (offset as usize).min(term.max_scroll_offset());
                term.scroll_offset = offset;
            }
        }
        self.request_redraw();
    }

    fn step_search(&mut self, forward: bool) {
        if self.search_matches.is_empty() {
            return;
        }
        let n = self.search_matches.len();
        self.search_current = if forward {
            (self.search_current + 1) % n
        } else {
            (self.search_current + n - 1) % n
        };
        self.jump_to_search_match();
    }

    fn toggle_search(&mut self) {
        self.search_open = !self.search_open;
        self.palette_open = false;
        self.pending_paste = None;
        if !self.search_open {
            self.search_query.clear();
            self.search_matches.clear();
            self.search_current = 0;
        }
        self.request_redraw();
    }

    fn handle_search_key(&mut self, event: &KeyEvent) {
        let pk = match event.physical_key {
            PhysicalKey::Code(code) => Some(code),
            PhysicalKey::Unidentified(_) => None,
        };
        let mods = self.modifiers;
        let binding = shortcut_name(event, mods);
        if self.action_pressed("search", &binding) {
            self.toggle_search();
            return;
        }
        if self.action_pressed("palette", &binding) {
            self.search_open = false;
            self.open_palette();
            return;
        }
        if mods.control_key() && pk == Some(KeyCode::KeyV) {
            if let Some(text) = self.clipboard_fetch() {
                if append_input_limited(&mut self.search_query, &text, SEARCH_INPUT_MAX_CHARS) {
                    self.recompute_search();
                    self.request_redraw();
                }
            }
            return;
        }
        match &event.logical_key {
            Key::Named(NamedKey::Escape) => {
                self.toggle_search();
                return;
            }
            Key::Named(NamedKey::Enter) => {
                self.step_search(!mods.shift_key());
                return;
            }
            Key::Named(NamedKey::Backspace) => {
                if self.search_query.pop().is_some() {
                    self.recompute_search();
                }
                self.request_redraw();
                return;
            }
            _ => {}
        }
        if mods.control_key() && pk == Some(KeyCode::KeyF) {
            self.search_case = !self.search_case;
            self.recompute_search();
            self.request_redraw();
            return;
        }
        if mods.alt_key() && pk == Some(KeyCode::KeyR) {
            self.search_regex = !self.search_regex;
            self.recompute_search();
            self.request_redraw();
            return;
        }
        let Some(text) = &event.text else {
            return;
        };
        if append_input_limited(&mut self.search_query, text, SEARCH_INPUT_MAX_CHARS) {
            self.recompute_search();
            self.request_redraw();
        }
    }

    const PALETTE_COMMANDS: [PaletteCmd; 23] = [
        PaletteCmd {
            id: "new_tab",
            label: "New tab",
        },
        PaletteCmd {
            id: "close_pane",
            label: "Close tab or pane",
        },
        PaletteCmd {
            id: "split_right",
            label: "Split pane right",
        },
        PaletteCmd {
            id: "split_down",
            label: "Split pane down",
        },
        PaletteCmd {
            id: "search",
            label: "Search scrollback",
        },
        PaletteCmd {
            id: "palette",
            label: "Open command palette",
        },
        PaletteCmd {
            id: "settings",
            label: "Open settings",
        },
        PaletteCmd {
            id: "clear",
            label: "Clear scrollback",
        },
        PaletteCmd {
            id: "theme_next",
            label: "Next theme",
        },
        PaletteCmd {
            id: "theme_prev",
            label: "Previous theme",
        },
        PaletteCmd {
            id: "zoom_in",
            label: "Increase font size",
        },
        PaletteCmd {
            id: "zoom_out",
            label: "Decrease font size",
        },
        PaletteCmd {
            id: "zoom_reset",
            label: "Reset font size",
        },
        PaletteCmd {
            id: "font_next",
            label: "Next font family",
        },
        PaletteCmd {
            id: "paste",
            label: "Paste clipboard",
        },
        PaletteCmd {
            id: "copy",
            label: "Copy selection",
        },
        PaletteCmd {
            id: "select_all",
            label: "Select all",
        },
        PaletteCmd {
            id: "focus_left",
            label: "Focus pane left",
        },
        PaletteCmd {
            id: "focus_right",
            label: "Focus pane right",
        },
        PaletteCmd {
            id: "focus_up",
            label: "Focus pane up",
        },
        PaletteCmd {
            id: "focus_down",
            label: "Focus pane down",
        },
        PaletteCmd {
            id: "prompt_prev",
            label: "Jump to previous prompt",
        },
        PaletteCmd {
            id: "prompt_next",
            label: "Jump to next prompt",
        },
    ];

    fn refresh_palette(&mut self) {
        let needle = self.palette_query.to_lowercase();
        let lang = self.lang;
        self.palette_filtered = Self::PALETTE_COMMANDS
            .iter()
            .copied()
            .map(|mut cmd| {
                if let Some(label) = i18n::palette_label(lang, cmd.id) {
                    cmd.label = label;
                }
                cmd
            })
            .filter(|cmd| {
                needle.is_empty()
                    || cmd.label.to_lowercase().contains(&needle)
                    || cmd.id.contains(&needle)
            })
            .collect();
        if self.palette_filtered.is_empty() {
            self.palette_selected = 0;
        } else {
            self.palette_selected = self.palette_selected.min(self.palette_filtered.len() - 1);
        }
    }

    fn open_palette(&mut self) {
        self.ui.close_dropdowns();
        self.palette_open = true;
        self.search_open = false;
        self.pending_paste = None;
        self.palette_query.clear();
        self.palette_selected = 0;
        self.refresh_palette();
        self.request_redraw();
    }

    fn close_palette(&mut self) {
        self.palette_open = false;
        self.palette_query.clear();
        self.request_redraw();
    }

    fn handle_palette_key(&mut self, event: &KeyEvent) {
        let pk = match event.physical_key {
            PhysicalKey::Code(code) => Some(code),
            PhysicalKey::Unidentified(_) => None,
        };
        let binding = shortcut_name(event, self.modifiers);
        if self.action_pressed("palette", &binding) {
            self.close_palette();
            return;
        }
        if self.action_pressed("search", &binding) {
            self.close_palette();
            self.toggle_search();
            return;
        }
        if self.modifiers.control_key() && pk == Some(KeyCode::KeyV) {
            if let Some(text) = self.clipboard_fetch() {
                if append_input_limited(&mut self.palette_query, &text, PALETTE_INPUT_MAX_CHARS) {
                    self.palette_selected = 0;
                    self.refresh_palette();
                    self.request_redraw();
                }
            }
            return;
        }
        match &event.logical_key {
            Key::Named(NamedKey::Escape) => {
                self.close_palette();
                return;
            }
            Key::Named(NamedKey::Enter) => {
                if let Some(cmd) = self.palette_filtered.get(self.palette_selected).copied() {
                    self.close_palette();
                    self.execute_palette(cmd.id);
                }
                return;
            }
            Key::Named(NamedKey::Backspace) => {
                if self.palette_query.pop().is_some() {
                    self.palette_selected = 0;
                    self.refresh_palette();
                }
                self.request_redraw();
                return;
            }
            Key::Named(NamedKey::ArrowUp) => {
                let n = self.palette_filtered.len();
                if n > 0 {
                    self.palette_selected = (self.palette_selected + n - 1) % n;
                }
                self.request_redraw();
                return;
            }
            Key::Named(NamedKey::ArrowDown) => {
                let n = self.palette_filtered.len();
                if n > 0 {
                    self.palette_selected = (self.palette_selected + 1) % n;
                }
                self.request_redraw();
                return;
            }
            _ => {}
        }
        if pk == Some(KeyCode::KeyN) && self.modifiers.control_key() {
            let n = self.palette_filtered.len();
            if n > 0 {
                self.palette_selected = (self.palette_selected + 1) % n;
                self.request_redraw();
            }
            return;
        }
        if pk == Some(KeyCode::KeyP) && self.modifiers.control_key() {
            let n = self.palette_filtered.len();
            if n > 0 {
                self.palette_selected = (self.palette_selected + n - 1) % n;
                self.request_redraw();
            }
            return;
        }
        let Some(text) = &event.text else {
            return;
        };
        if append_input_limited(&mut self.palette_query, text, PALETTE_INPUT_MAX_CHARS) {
            self.palette_selected = 0;
            self.refresh_palette();
            self.request_redraw();
        }
    }

    fn execute_palette(&mut self, id: &str) {
        match id {
            "new_tab" => self.add_tab(),
            "close_pane" => {
                self.close_tab(self.active);
                if palette_close_closes_window(self.tabs.len()) {
                    self.exit_requested = true;
                }
            }
            "split_right" => self.split_pane(SplitAxis::Columns),
            "split_down" => self.split_pane(SplitAxis::Rows),
            "search" => self.toggle_search(),
            "palette" => self.open_palette(),
            "settings" => self.toggle_settings(),
            "clear" => self.clear_scrollback(),
            "theme_next" => self.cycle_theme(1),
            "theme_prev" => self.cycle_theme(-1),
            "zoom_in" => self.zoom_font(1.0),
            "zoom_out" => self.zoom_font(-1.0),
            "zoom_reset" => self.set_font_size(self.presets.defaults.font_size),
            "font_next" => {
                let current = self.config.font_family.as_str();
                let next = match FONT_FAMILIES.iter().position(|f| *f == current) {
                    Some(i) => FONT_FAMILIES[(i + 1) % FONT_FAMILIES.len()],
                    None => FONT_FAMILIES[0],
                };
                self.config.font_family = next.to_string();
                self.apply_config();
                self.schedule_save();
            }
            "paste" => self.paste_into_terminal(),
            "copy" => self.copy_selection(),
            "select_all" => self.select_all(),
            "focus_left" => self.focus_pane_dir(-1, 0),
            "focus_right" => self.focus_pane_dir(1, 0),
            "focus_up" => self.focus_pane_dir(0, -1),
            "focus_down" => self.focus_pane_dir(0, 1),
            "prompt_prev" => self.jump_prompt(-1),
            "prompt_next" => self.jump_prompt(1),
            _ => {}
        }
        self.request_redraw();
    }

    fn cycle_theme(&mut self, dir: i32) {
        if COLOR_THEMES.is_empty() {
            return;
        }
        let current = COLOR_THEMES
            .iter()
            .position(|t| *t == self.config.theme)
            .unwrap_or(0) as i32;
        let next = (current + dir).rem_euclid(COLOR_THEMES.len() as i32) as usize;
        self.config.theme = COLOR_THEMES[next].to_string();
        self.apply_config();
        self.schedule_save();
    }

    fn split_pane(&mut self, axis: SplitAxis) {
        let Some(active_tab) = self.tabs.get(self.active) else {
            return;
        };
        let active_id = active_tab.id;
        let group = active_tab.group;
        let cwd = active_tab.cwd.clone();
        let (cols, rows) =
            split_pane_size(active_tab.terminal.cols, active_tab.terminal.rows, axis);
        let cwd_opt = if darky_core::pty::cwd_exists(&cwd) {
            Some(cwd)
        } else {
            None
        };
        // Create a new pane in the same tab group with the same directory.
        let Some(new_index) =
            self.add_tab_at(cwd_opt.as_deref(), cols.max(2), rows.max(2), group, false)
        else {
            return;
        };
        let new_id = self.tabs[new_index].id;
        let replacement = SplitNode::Split {
            axis,
            ratio: 0.5,
            first: Box::new(SplitNode::Leaf { tab: active_id }),
            second: Box::new(SplitNode::Leaf { tab: new_id }),
        };
        match self.split_trees.get_mut(&group) {
            Some(tree) if tree.contains(active_id) => {
                tree.replace_leaf(active_id, replacement);
            }
            _ => {
                self.split_trees.insert(group, replacement);
            }
        }
        let previous = self.active;
        self.active = new_index;
        self.group_focus.insert(group, new_id);
        self.clear_pointer_interaction();
        self.refresh_active_grid();
        self.report_focus_transition(Some(previous), Some(new_index));
        self.request_redraw();
    }

    fn focus_pane_dir(&mut self, dx: i32, dy: i32) {
        if self.last_panes.len() < 2 {
            return;
        }
        let Some(&(active_id, active_rect)) = self
            .tabs
            .get(self.active)
            .and_then(|tab| self.last_panes.iter().find(|(id, _)| *id == tab.id))
        else {
            return;
        };
        let (acx, acy) = (active_rect.center_x(), active_rect.center_y());
        let mut best: Option<(usize, f32)> = None;
        for &(tab_id, rect) in &self.last_panes {
            if tab_id == active_id {
                continue;
            }
            let (cx, cy) = (rect.center_x(), rect.center_y());
            let ok = match (dx, dy) {
                (1, 0) => cx > acx + 4.0 && (cy - acy).abs() < rect.h * 0.75,
                (-1, 0) => cx < acx - 4.0 && (cy - acy).abs() < rect.h * 0.75,
                (0, 1) => cy > acy + 4.0 && (cx - acx).abs() < rect.w * 0.75,
                (0, -1) => cy < acy - 4.0 && (cx - acx).abs() < rect.w * 0.75,
                _ => false,
            };
            if ok {
                let dist = (cx - acx).abs() + (cy - acy).abs();
                if best.is_none_or(|(_, d)| dist < d) {
                    best = Some((tab_id, dist));
                }
            }
        }
        if let Some((tab_id, _)) = best {
            if let Some(index) = self.tabs.iter().position(|t| t.id == tab_id) {
                self.select_tab(index);
            }
        }
    }

    fn jump_prompt(&mut self, dir: i32) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        let term = &mut tab.terminal;
        if term.alt_active() {
            return;
        }
        let top_abs = term
            .scrolled_lines
            .saturating_sub(term.scroll_offset as u64);
        let markers = &term.prompt_markers;
        let target = if dir < 0 {
            markers.iter().copied().filter(|&m| m < top_abs).max()
        } else {
            markers.iter().copied().filter(|&m| m > top_abs).min()
        };
        let Some(target) = target else {
            return;
        };
        let offset = term.scrolled_lines.saturating_sub(target) as usize;
        term.scroll_offset = offset.min(term.max_scroll_offset());
        self.request_redraw();
    }

    fn select_command_output_at(&mut self, x: f32, y: f32) -> bool {
        let Some((view_row, col)) = self.grid_cell(x, y) else {
            return false;
        };
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return false;
        };
        let clicked = tab.terminal.absolute_row(view_row) as i64;
        let Some((start, end)) = command_output_range(tab.terminal.shell_marks(), clicked) else {
            return false;
        };
        let max_col = tab.terminal.cols.saturating_sub(1);
        tab.selection = Some(Selection {
            anchor: (start as usize, 0),
            head: (end.saturating_sub(1) as usize, max_col),
        });
        let _ = col;
        self.request_redraw();
        true
    }

    fn toggle_settings(&mut self) {
        self.ui.settings_open = !self.ui.settings_open;
        if self.ui.settings_open {
            self.ui.settings_tab = SettingsTab::Appearance;
        }
        self.ui.theme_menu_open = false;
        self.ui.starship_menu_open = false;
        self.ui.font_menu_open = false;
        self.ui.shell_pending = None;
        self.ui.settings_scroll = 0.0;
        self.ui.settings_notice = None;
        self.ui.drag_slider = None;
        self.request_redraw();
    }

    fn close_settings(&mut self) {
        self.ui.settings_open = false;
        self.ui.theme_menu_open = false;
        self.ui.starship_menu_open = false;
        self.ui.font_menu_open = false;
        self.ui.shell_pending = None;
        self.ui.settings_scroll = 0.0;
        self.ui.settings_notice = None;
        self.ui.drag_slider = None;
        self.request_redraw();
    }

    fn select_shell(&mut self, id: &str) {
        let msg = messages(self.lang);
        if id == "system" {
            self.config.shell.clear();
            self.ui.shell_pending = None;
            self.ui.settings_notice = Some((fmt_arg(msg.shell_selected, msg.shell_system), false));
            self.schedule_save();
            self.request_redraw();
            return;
        }
        match integrations::find_shell(id) {
            Some(path) => {
                self.config.shell = path.to_string_lossy().into_owned();
                self.ui.shell_pending = None;
                self.ui.settings_notice = Some((
                    fmt_arg(msg.shell_selected, integrations::shell_display_name(id)),
                    false,
                ));
                if integrations::find_starship().is_some() {
                    let _ = integrations::enable_starship_prompt(&self.config.shell);
                }
                self.schedule_save();
            }
            None => {
                // Never install without explicit permission: show the prompt.
                self.ui.shell_pending = Some(id.to_string());
            }
        }
        self.request_redraw();
    }

    fn confirm_shell_install(&mut self) {
        let Some(shell) = self.ui.shell_pending.take() else {
            return;
        };
        self.ui.shell_installing = Some(shell.clone());
        self.ui.settings_notice = None;
        let slot = Arc::clone(&self.shell_install_slot);
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let outcome = integrations::install_shell(&shell);
            if let Ok(mut guard) = slot.lock() {
                *guard = Some((shell, outcome));
            }
            proxy.wake_up();
        });
        self.request_redraw();
    }

    fn poll_shell_install(&mut self) {
        let result = self
            .shell_install_slot
            .lock()
            .ok()
            .and_then(|mut guard| guard.take());
        let Some((shell, outcome)) = result else {
            return;
        };
        self.ui.shell_installing = None;
        let msg = messages(self.lang);
        let display = integrations::shell_display_name(&shell);
        match outcome {
            Ok(path) => {
                self.config.shell = path.to_string_lossy().into_owned();
                self.ui.settings_notice = Some((fmt_arg(msg.shell_installed, display), false));
                if integrations::find_starship().is_some() {
                    let _ = integrations::enable_starship_prompt(&self.config.shell);
                }
                self.schedule_save();
            }
            Err(err) => {
                let prefix = fmt_arg(msg.shell_install_failed, display);
                self.ui.settings_notice = Some((format!("{prefix}{err}"), true));
            }
        }
        self.request_redraw();
    }

    fn pick_starship_theme(&mut self, palette: &str) {
        let msg = messages(self.lang);
        let path = integrations::starship_config_path();
        match integrations::apply_starship_palette(&path, palette) {
            Ok(()) => {
                self.config.starship_theme = palette.to_string();
                let short = integrations::palette_short(palette);
                let label = self
                    .presets
                    .themes
                    .get(short)
                    .map(|theme| i18n::theme_label(self.lang, short, &theme.name))
                    .unwrap_or_else(|| palette.to_string());
                if integrations::find_starship().is_some() {
                    match integrations::enable_starship_prompt(&self.config.shell) {
                        Ok(_) => {
                            self.ui.settings_notice =
                                Some((fmt_arg(msg.starship_saved, &label), false));
                        }
                        Err(err) => {
                            self.ui.settings_notice =
                                Some((format!("{}{err}", msg.starship_init_failed), true));
                        }
                    }
                } else {
                    self.start_starship_install();
                }
                self.schedule_save();
            }
            Err(err) => {
                self.ui.settings_notice = Some((format!("{}{err}", msg.starship_failed), true));
            }
        }
        self.request_redraw();
    }

    fn start_starship_install(&mut self) {
        if self.starship_installing {
            return;
        }
        self.starship_installing = true;
        self.ui.settings_notice =
            Some((messages(self.lang).starship_installing.to_string(), false));
        let slot = Arc::clone(&self.starship_install_slot);
        let proxy = self.proxy.clone();
        std::thread::spawn(move || {
            let outcome = integrations::install_starship_local();
            if let Ok(mut guard) = slot.lock() {
                *guard = Some(outcome);
            }
            proxy.wake_up();
        });
        self.request_redraw();
    }

    fn poll_starship_install(&mut self) {
        let result = self
            .starship_install_slot
            .lock()
            .ok()
            .and_then(|mut guard| guard.take());
        let Some(outcome) = result else {
            return;
        };
        self.starship_installing = false;
        let msg = messages(self.lang);
        match outcome {
            Ok(_) => match integrations::enable_starship_prompt(&self.config.shell) {
                Ok(_) => {
                    self.ui.settings_notice = Some((msg.starship_installed.to_string(), false));
                }
                Err(err) => {
                    self.ui.settings_notice =
                        Some((format!("{}{err}", msg.starship_init_failed), true));
                }
            },
            Err(err) => {
                self.ui.settings_notice =
                    Some((format!("{}{err}", msg.starship_install_failed), true));
            }
        }
        self.request_redraw();
    }

    fn update_slider(&mut self, kind: SliderKind, rect: Rect, x: f32) {
        let t = if rect.w > 0.0 {
            ((x - rect.x) / rect.w).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (min, max) = kind.range();
        let raw = min + (max - min) * t;
        match kind {
            SliderKind::Opacity => {
                let value = ((raw * 100.0).round() / 100.0).clamp(0.6, 1.0);
                self.config.opacity = value;
                self.config.preset = self
                    .presets
                    .looks
                    .iter()
                    .find(|(_, look)| (look.opacity - value).abs() < 0.005)
                    .map(|(id, _)| id.clone())
                    .unwrap_or_else(|| "custom".to_string());
            }
            SliderKind::FontSize => {
                self.config.font_size = raw.round().clamp(10.0, 22.0);
            }
            SliderKind::LineHeight => {
                self.config.line_height = ((raw * 100.0).round() / 100.0).clamp(1.0, 1.6);
            }
            SliderKind::Padding => {
                self.config.padding = raw.round().clamp(0.0, 28.0);
            }
        }
        self.apply_config();
        self.schedule_save();
    }

    fn handle_hit(&mut self, hit: HitBox, _x: f32, _y: f32, event_loop: &dyn ActiveEventLoop) {
        let keep_menu = matches!(
            hit.action,
            HitAction::ThemeMenuToggle
                | HitAction::Theme(_)
                | HitAction::StarshipMenuToggle
                | HitAction::StarshipPick(_)
                | HitAction::FontMenuToggle
                | HitAction::FontPick(_)
                | HitAction::SettingsTab(_)
        );
        if !keep_menu {
            self.ui.theme_menu_open = false;
            self.ui.starship_menu_open = false;
            self.ui.font_menu_open = false;
        }
        match hit.action {
            HitAction::PaletteItem(index) => {
                if self.palette_open {
                    if let Some(cmd) = self.palette_filtered.get(index).copied() {
                        self.close_palette();
                        self.execute_palette(cmd.id);
                    }
                }
            }
            HitAction::PasteConfirm => self.confirm_paste(),
            HitAction::PasteCancel => self.cancel_paste(),
            HitAction::SearchBar => {}
            HitAction::SearchCase => {
                self.search_case = !self.search_case;
                self.recompute_search();
                self.request_redraw();
            }
            HitAction::SearchRegex => {
                self.search_regex = !self.search_regex;
                self.recompute_search();
                self.request_redraw();
            }
            HitAction::NewTab => {
                self.add_tab();
                self.request_redraw();
            }
            HitAction::SplitRight => self.split_pane(SplitAxis::Columns),
            HitAction::SplitDown => self.split_pane(SplitAxis::Rows),
            HitAction::CloseTab(index) => {
                self.close_group_at(index);
                if self.tabs.is_empty() {
                    event_loop.exit();
                }
            }
            HitAction::ClosePane(tab_id) => {
                if let Some(index) = self.tabs.iter().position(|tab| tab.id == tab_id) {
                    self.close_tab(index);
                }
                if self.tabs.is_empty() {
                    event_loop.exit();
                }
            }
            HitAction::SelectTab(index) => self.select_group(index),
            HitAction::SettingsToggle => self.toggle_settings(),
            HitAction::SettingsClose => self.close_settings(),
            HitAction::WinMin => {
                if let Some(window) = &self.window {
                    window.set_minimized(true);
                }
            }
            HitAction::WinMax => {
                if let Some(window) = &self.window {
                    window.set_maximized(!window.is_maximized());
                }
            }
            HitAction::WinClose => {
                self.flush_save();
                event_loop.exit();
            }
            HitAction::SettingsTab(tab) => {
                self.ui.close_dropdowns();
                if self.ui.settings_tab != tab {
                    self.ui.settings_tab = tab;
                    self.ui.settings_scroll = 0.0;
                }
                self.request_redraw();
            }
            HitAction::ThemeMenuToggle => {
                let open = !self.ui.theme_menu_open;
                self.ui.close_dropdowns();
                self.ui.theme_menu_open = open;
                self.request_redraw();
            }
            HitAction::StarshipMenuToggle => {
                let open = !self.ui.starship_menu_open;
                self.ui.close_dropdowns();
                self.ui.starship_menu_open = open;
                self.request_redraw();
            }
            HitAction::FontMenuToggle => {
                let open = !self.ui.font_menu_open;
                self.ui.close_dropdowns();
                self.ui.font_menu_open = open;
                self.request_redraw();
            }
            HitAction::FontPick(id) => {
                if FONT_FAMILIES.contains(&id.as_str()) {
                    self.config.font_family = id;
                    self.ui.font_menu_open = false;
                    self.apply_config();
                    self.schedule_save();
                }
            }
            HitAction::Theme(id) => {
                if COLOR_THEMES.contains(&id.as_str()) {
                    self.config.theme = id;
                    self.ui.theme_menu_open = false;
                    self.ui.starship_menu_open = false;
                    self.ui.font_menu_open = false;
                    self.apply_config();
                    self.schedule_save();
                }
            }
            HitAction::Mode(id) => {
                if is_valid_mode(&id) {
                    self.config.mode = id;
                    self.ui.theme_menu_open = false;
                    self.ui.starship_menu_open = false;
                    self.ui.font_menu_open = false;
                    self.apply_config();
                    self.schedule_save();
                }
            }
            HitAction::StarshipPick(palette) => {
                self.ui.starship_menu_open = false;
                self.pick_starship_theme(&palette);
            }
            HitAction::Look(id) => {
                if let Some(look) = self.presets.looks.get(&id) {
                    self.config.preset = id;
                    self.config.opacity = look.opacity;
                    self.apply_config();
                    self.schedule_save();
                }
            }
            HitAction::Slider(kind) => {
                self.ui.drag_slider = Some(kind);
                self.update_slider(kind, hit.rect, _x);
            }
            HitAction::ShellSelect(id) => self.select_shell(&id),
            HitAction::ShellInstallConfirm => self.confirm_shell_install(),
            HitAction::ShellInstallCancel => {
                self.ui.shell_pending = None;
                self.request_redraw();
            }
            HitAction::Noop => {}
            HitAction::Reset => {
                let defaults = Config::defaults(&self.presets);
                self.config = defaults;
                // Reset also restores the active Starship palette on disk.
                let _ = integrations::apply_starship_palette(
                    &integrations::starship_config_path(),
                    &self.config.starship_theme,
                );
                self.ui.theme_menu_open = false;
                self.ui.starship_menu_open = false;
                self.ui.font_menu_open = false;
                self.ui.settings_notice = None;
                self.ui.settings_scroll = 0.0;
                self.apply_config();
                self.schedule_save();
            }
        }
    }

    fn handle_shortcut(&mut self, event: &KeyEvent, event_loop: &dyn ActiveEventLoop) -> bool {
        let mods = self.modifiers;
        let ctrl = mods.control_key();
        let shift = mods.shift_key();
        let alt = mods.alt_key();
        let pk = match event.physical_key {
            PhysicalKey::Code(code) => Some(code),
            PhysicalKey::Unidentified(_) => None,
        };

        if ctrl && !alt && !mods.meta_key() && pk == Some(KeyCode::Tab) && !self.tabs.is_empty() {
            let groups = self.group_ids();
            let n = groups.len();
            let current = self
                .active_group()
                .and_then(|g| groups.iter().position(|x| *x == g))
                .unwrap_or(0);
            let next = if shift {
                (current + n - 1) % n
            } else {
                (current + 1) % n
            };
            self.select_group(next);
            return true;
        }

        if shift && !ctrl && !alt && !mods.meta_key() {
            let dir: isize = match pk {
                Some(KeyCode::PageUp) => 1,
                Some(KeyCode::PageDown) => -1,
                _ => 0,
            };
            if dir != 0 {
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    if !tab.terminal.alt_active() {
                        let page = tab.terminal.rows.saturating_sub(1).max(1) as isize;
                        let max = tab.terminal.max_scroll_offset() as isize;
                        let next = (tab.terminal.scroll_offset as isize + dir * page).clamp(0, max);
                        tab.terminal.scroll_offset = next as usize;
                    }
                }
                self.request_redraw();
                return true;
            }
        }

        let binding = shortcut_name(event, mods);
        if binding.is_empty() {
            return false;
        }

        if self.action_pressed("new_tab", &binding) {
            self.add_tab();
            return true;
        }
        if self.action_pressed("close_tab", &binding) {
            self.close_tab(self.active);
            if self.tabs.is_empty() {
                event_loop.exit();
            }
            return true;
        }
        if self.action_pressed("copy", &binding) {
            self.copy_selection();
            return true;
        }
        if self.action_pressed("paste", &binding) {
            self.paste_into_terminal();
            return true;
        }
        if self.action_pressed("search", &binding) {
            self.toggle_search();
            return true;
        }
        if self.action_pressed("palette", &binding) {
            self.open_palette();
            return true;
        }
        if self.action_pressed("split_right", &binding) {
            self.split_pane(SplitAxis::Columns);
            return true;
        }
        if self.action_pressed("split_down", &binding) {
            self.split_pane(SplitAxis::Rows);
            return true;
        }
        if self.action_pressed("settings", &binding) {
            self.toggle_settings();
            return true;
        }
        if self.action_pressed("clear_scrollback", &binding) {
            self.clear_scrollback();
            return true;
        }
        if self.action_pressed("zoom_in", &binding) {
            self.zoom_font(1.0);
            return true;
        }
        if self.action_pressed("zoom_out", &binding) {
            self.zoom_font(-1.0);
            return true;
        }
        if self.action_pressed("zoom_reset", &binding) {
            self.set_font_size(self.presets.defaults.font_size);
            return true;
        }
        if self.action_pressed("focus_left", &binding) {
            self.focus_pane_dir(-1, 0);
            return true;
        }
        if self.action_pressed("focus_right", &binding) {
            self.focus_pane_dir(1, 0);
            return true;
        }
        if self.action_pressed("focus_up", &binding) {
            self.focus_pane_dir(0, -1);
            return true;
        }
        if self.action_pressed("focus_down", &binding) {
            self.focus_pane_dir(0, 1);
            return true;
        }
        if self.action_pressed("prompt_prev", &binding) {
            self.jump_prompt(-1);
            return true;
        }
        if self.action_pressed("prompt_next", &binding) {
            self.jump_prompt(1);
            return true;
        }
        false
    }

    fn handle_key(&mut self, event: KeyEvent, event_loop: &dyn ActiveEventLoop) {
        // Modifier keys never produce terminal input on their own. Encoding
        // them while the extended keyboard protocol is active would emit a bogus
        // CSI-u key event and, worse, clear the selection before Ctrl+Shift+C
        // or Ctrl+Shift+V is handled.
        if is_modifier_key(&event.logical_key) {
            return;
        }
        if self.ui.shell_pending.is_some() {
            if event.state == ElementState::Pressed
                && matches!(event.logical_key, Key::Named(NamedKey::Escape))
            {
                self.ui.shell_pending = None;
                self.request_redraw();
            }
            return;
        }
        if self.ui.shell_installing.is_some() {
            return;
        }
        if self.ui.dropdown_open() {
            if event.state == ElementState::Pressed
                && matches!(event.logical_key, Key::Named(NamedKey::Escape))
            {
                self.ui.escape();
                self.request_redraw();
            }
            return;
        }
        if self.pending_paste.is_some() {
            if event.state == ElementState::Pressed {
                match &event.logical_key {
                    Key::Named(NamedKey::Enter) => self.confirm_paste(),
                    Key::Named(NamedKey::Escape) => self.cancel_paste(),
                    _ => {}
                }
            }
            return;
        }
        if self.palette_open {
            if event.state == ElementState::Pressed {
                self.handle_palette_key(&event);
            }
            return;
        }
        if self.search_open {
            if event.state == ElementState::Pressed {
                self.handle_search_key(&event);
            }
            return;
        }
        if event.state == ElementState::Pressed
            && matches!(event.logical_key, Key::Named(NamedKey::Escape))
            && self.ui.settings_open
        {
            self.ui.escape();
            self.request_redraw();
            return;
        }
        if event.state == ElementState::Pressed && self.handle_shortcut(&event, event_loop) {
            return;
        }
        let keyboard_flags = match self.tabs.get(self.active) {
            Some(tab) => tab.terminal.keyboard_protocol_flags(),
            None => return,
        };
        let keyboard_active = keyboard_flags != 0;
        if event.state == ElementState::Released && (keyboard_flags & KB_REPORT_EVENTS) == 0 {
            return;
        }
        let input = build_key_input(&event, self.modifiers, keyboard_active);
        let bytes = {
            let Some(tab) = self.tabs.get(self.active) else {
                return;
            };
            if !keyboard_active
                && input.code == KEY_TAB
                && self.modifiers.shift_key()
                && !self.modifiers.control_key()
                && !self.modifiers.alt_key()
            {
                vec![0x1b, b'[', b'Z']
            } else {
                tab.terminal.encode_key(&input)
            }
        };
        if bytes.is_empty() {
            return;
        }
        if event.state.is_pressed() {
            self.last_input = Instant::now();
            if let Some(tab) = self.tabs.get_mut(self.active) {
                tab.selection = None;
            }
        }
        self.send_active(&bytes);
        self.request_redraw();
    }

    fn handle_ime_commit(&mut self, text: &str) {
        self.ui.preedit.clear();
        if self.ui.shell_pending.is_some()
            || self.ui.shell_installing.is_some()
            || self.ui.theme_menu_open
            || self.ui.starship_menu_open
            || self.ui.font_menu_open
            || self.pending_paste.is_some()
        {
            return;
        }
        if self.palette_open {
            if append_input_limited(&mut self.palette_query, text, PALETTE_INPUT_MAX_CHARS) {
                self.palette_selected = 0;
                self.refresh_palette();
                self.request_redraw();
            }
            return;
        }
        if self.search_open {
            if append_input_limited(&mut self.search_query, text, SEARCH_INPUT_MAX_CHARS) {
                self.recompute_search();
                self.request_redraw();
            }
            return;
        }
        if text.is_empty() {
            return;
        }
        self.last_input = Instant::now();
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.selection = None;
        }
        self.send_active(text.as_bytes());
        self.request_redraw();
    }

    fn grid_cell(&self, x: f32, y: f32) -> Option<(usize, usize)> {
        let grid = self.ui.grid?;
        if !grid.clip.contains(x, y) {
            return None;
        }
        let col = ((x - grid.origin_x) / grid.cell_w)
            .floor()
            .clamp(0.0, grid.cols.saturating_sub(1) as f32) as usize;
        let row = ((y - grid.origin_y) / grid.cell_h)
            .floor()
            .clamp(0.0, grid.rows.saturating_sub(1) as f32) as usize;
        Some((row, col))
    }

    /// Like `grid_cell`, but clamps to the nearest visible cell when the
    /// finger or mouse leaves the grid while extending a selection.
    fn grid_cell_clamped(&self, x: f32, y: f32) -> Option<(usize, usize)> {
        let grid = self.ui.grid?;
        if grid.cols == 0 || grid.rows == 0 {
            return None;
        }
        let col = ((x - grid.origin_x) / grid.cell_w)
            .floor()
            .clamp(0.0, grid.cols.saturating_sub(1) as f32) as usize;
        let row = ((y - grid.origin_y) / grid.cell_h)
            .floor()
            .clamp(0.0, grid.rows.saturating_sub(1) as f32) as usize;
        Some((row, col))
    }

    fn mouse_report_cell(&self, x: f32, y: f32) -> Option<(usize, usize)> {
        let grid = self.ui.grid?;
        if !grid.clip.contains(x, y) {
            return None;
        }
        let col = ((x - grid.origin_x) / grid.cell_w)
            .floor()
            .clamp(0.0, grid.cols.saturating_sub(1) as f32) as usize;
        let row = ((y - grid.origin_y) / grid.cell_h)
            .floor()
            .clamp(0.0, grid.rows.saturating_sub(1) as f32) as usize;
        Some((col, row))
    }

    fn mouse_report_cell_clamped(&self, x: f32, y: f32) -> Option<(usize, usize)> {
        let grid = self.ui.grid?;
        let col = ((x - grid.origin_x) / grid.cell_w)
            .floor()
            .clamp(0.0, grid.cols.saturating_sub(1) as f32) as usize;
        let row = ((y - grid.origin_y) / grid.cell_h)
            .floor()
            .clamp(0.0, grid.rows.saturating_sub(1) as f32) as usize;
        Some((col, row))
    }

    fn send_mouse_report(&mut self, button: u8, kind: MouseReport, col: usize, row: usize) {
        let bytes = {
            let Some(tab) = self.tabs.get(self.active) else {
                return;
            };
            encode_mouse(&tab.terminal, button, kind, col, row, self.modifiers)
        };
        if let Some(bytes) = bytes {
            self.send_active(&bytes);
            self.last_input = Instant::now();
        }
    }

    fn pointer_in_terminal(&self, x: f32, y: f32) -> bool {
        self.ui.term_rect.is_some_and(|rect| rect.contains(x, y))
            && self.ui.grid.is_some_and(|grid| grid.clip.contains(x, y))
    }

    fn resize_direction(&self, x: f32, y: f32) -> Option<ResizeDirection> {
        let window = self.window.as_ref()?;
        if window.is_maximized() {
            return None;
        }
        let size = window.surface_size();
        let (w, h) = (size.width as f32, size.height as f32);
        let e = 6.0 * window.scale_factor() as f32;
        let (l, r, t, b) = (x < e, x > w - e, y < e, y > h - e);
        Some(match (l, r, t, b) {
            (true, _, true, _) => ResizeDirection::NorthWest,
            (_, true, true, _) => ResizeDirection::NorthEast,
            (true, _, _, true) => ResizeDirection::SouthWest,
            (_, true, _, true) => ResizeDirection::SouthEast,
            (true, ..) => ResizeDirection::West,
            (_, true, ..) => ResizeDirection::East,
            (_, _, true, _) => ResizeDirection::North,
            (_, _, _, true) => ResizeDirection::South,
            _ => return None,
        })
    }

    fn handle_pointer_button(
        &mut self,
        state: ElementState,
        position: PhysicalPosition<f64>,
        button: Option<MouseButton>,
        event_loop: &dyn ActiveEventLoop,
    ) {
        let x = position.x as f32;
        let y = position.y as f32;
        let now = Instant::now();

        match state {
            ElementState::Pressed => {
                if self.pending_paste.is_some() {
                    if let Some(hit) = self.ui.hit_at(x, y).cloned() {
                        match hit.action {
                            HitAction::PasteConfirm => self.confirm_paste(),
                            HitAction::PasteCancel => self.cancel_paste(),
                            _ => {}
                        }
                    }
                    return;
                }
                if self.palette_open {
                    if let Some(hit) = self.ui.hit_at(x, y).cloned() {
                        if matches!(hit.action, HitAction::PaletteItem(_)) {
                            self.handle_hit(hit, x, y, event_loop);
                        } else {
                            self.close_palette();
                        }
                    } else {
                        self.close_palette();
                    }
                    return;
                }
                if button == Some(MouseButton::Left) {
                    if let Some(dir) = self.resize_direction(x, y) {
                        if let Some(window) = &self.window {
                            let _ = window.drag_resize_window(dir);
                        }
                        return;
                    }
                }
                if let Some(hit) = self.ui.hit_at(x, y).cloned() {
                    match (button, &hit.action) {
                        (Some(MouseButton::Left), _) => self.handle_hit(hit, x, y, event_loop),
                        (Some(MouseButton::Middle), HitAction::SelectTab(i)) => {
                            let i = *i;
                            self.close_group_at(i);
                            if self.tabs.is_empty() {
                                event_loop.exit();
                            }
                        }
                        _ => {}
                    }
                    return;
                }
                if settings_outside_click(
                    self.ui.settings_open,
                    button == Some(MouseButton::Left),
                    self.ui.panel_rect,
                    x,
                    y,
                ) {
                    self.close_settings();
                    return;
                }
                self.ui.theme_menu_open = false;
                self.ui.starship_menu_open = false;
                self.ui.font_menu_open = false;
                if button == Some(MouseButton::Left) {
                    if let Some(bar) = self.scrollbar_at(x, y) {
                        if let Some(index) = self.tabs.iter().position(|tab| tab.id == bar.tab_id) {
                            if index != self.active {
                                self.select_tab(index);
                            }
                        }
                        let on_thumb = bar.thumb.contains(x, y);
                        let grab = if on_thumb {
                            y - bar.thumb.y
                        } else {
                            bar.thumb.h * 0.5
                        };
                        self.scroll_drag = Some(ScrollbarDrag {
                            tab_id: bar.tab_id,
                            track: bar.track,
                            thumb_h: bar.thumb.h,
                            grab,
                        });
                        if !on_thumb {
                            self.apply_scroll_drag(y);
                        }
                        self.request_redraw();
                        return;
                    }
                }
                if button == Some(MouseButton::Left)
                    && self.ui.topbar_rect.is_some_and(|rect| rect.contains(x, y))
                {
                    let double = self.last_topbar_click.is_some_and(|t| {
                        now.saturating_duration_since(t) < Duration::from_millis(400)
                    });
                    if double {
                        if let Some(window) = &self.window {
                            window.set_maximized(!window.is_maximized());
                        }
                        self.last_topbar_click = None;
                    } else {
                        self.last_topbar_click = Some(now);
                        if let Some(window) = &self.window {
                            let _ = window.drag_window();
                        }
                    }
                    return;
                }
                if button == Some(MouseButton::Left) {
                    if let Some(handle) = self.split_handle_at(x, y) {
                        self.split_drag = Some(SplitDrag {
                            path: handle.path,
                            axis: if handle.columns {
                                SplitAxis::Columns
                            } else {
                                SplitAxis::Rows
                            },
                            area: handle.area,
                        });
                        self.apply_split_drag(x, y);
                        return;
                    }
                }
                let _ = self.focus_pane_at(x, y);
                if self.pointer_in_terminal(x, y) {
                    self.last_input = now;
                    if button == Some(MouseButton::Left) && self.modifiers.control_key() {
                        if self.modifiers.shift_key() {
                            if self.select_command_output_at(x, y) {
                                return;
                            }
                        } else if let Some(url) = self.link_at(x, y) {
                            open_url(&url);
                            return;
                        }
                    }
                    let mouse_mode = self
                        .tabs
                        .get(self.active)
                        .map(|tab| tab.terminal.mouse_mode);
                    let bypass = self.modifiers.shift_key();
                    if let (Some(mode), Some((col, row))) =
                        (mouse_mode, self.mouse_report_cell(x, y))
                    {
                        if mode != MouseMode::Off && !bypass {
                            if let Some(button_code) = mouse_button_code(button) {
                                self.mouse_button_down = Some(button_code);
                                self.send_mouse_report(button_code, MouseReport::Press, col, row);
                            }
                            let _ = &mode;
                            return;
                        }
                    }
                    if gesture_starts_selection(button) {
                        if let Some((row, col)) = self.grid_cell(x, y) {
                            let count = match self.last_click {
                                Some((at, cell, n))
                                    if now.saturating_duration_since(at)
                                        < Duration::from_millis(400)
                                        && cell == (row, col) =>
                                {
                                    n.saturating_add(1).min(3)
                                }
                                _ => 1,
                            };
                            self.last_click = Some((now, (row, col), count));
                            if let Some(tab) = self.tabs.get_mut(self.active) {
                                let abs = tab.terminal.absolute_row(row);
                                let (anchor, head) = if self.modifiers.shift_key() {
                                    (
                                        tab.selection.map(|sel| sel.anchor).unwrap_or((abs, col)),
                                        (abs, col),
                                    )
                                } else if count >= 2 {
                                    let line = tab
                                        .terminal
                                        .view_line(row, tab.terminal.scroll_offset)
                                        .cloned();
                                    let Some(line) = line else {
                                        return;
                                    };
                                    let selection = if count >= 3 {
                                        Selection {
                                            anchor: (abs, 0),
                                            head: (abs, line.cells.len().saturating_sub(1)),
                                        }
                                    } else {
                                        word_selection_in_line(&line, abs, col)
                                    };
                                    (selection.anchor, selection.head)
                                } else {
                                    ((abs, col), (abs, col))
                                };
                                tab.selection = Some(Selection { anchor, head });
                            }
                            self.selection_drag = true;
                            self.selection_drag_keep = count >= 2;
                            self.request_redraw();
                        }
                    }
                }
            }
            ElementState::Released => {
                if self.scroll_drag.take().is_some() {
                    self.request_redraw();
                    return;
                }
                if self.split_drag.take().is_some() {
                    self.request_redraw();
                    return;
                }
                if self.ui.drag_slider.take().is_some() {
                    self.request_redraw();
                }
                if self.selection_drag && button == Some(MouseButton::Left) {
                    self.selection_drag = false;
                    let keep = std::mem::take(&mut self.selection_drag_keep);
                    let empty = !keep
                        && self.tabs.get(self.active).is_some_and(|tab| {
                            tab.selection.is_some_and(|sel| sel.anchor == sel.head)
                        });
                    if empty {
                        if let Some(tab) = self.tabs.get_mut(self.active) {
                            tab.selection = None;
                        }
                    }
                    self.request_redraw();
                }
                if let Some(button_code) = self.mouse_button_down.take() {
                    if button == mouse_button_from_code(button_code) {
                        if let Some((col, row)) = self.mouse_report_cell_clamped(x, y) {
                            self.send_mouse_report(button_code, MouseReport::Release, col, row);
                        }
                    }
                }
            }
        }
    }

    fn link_at(&self, x: f32, y: f32) -> Option<String> {
        let (row, col) = self.grid_cell(x, y)?;
        let tab = self.tabs.get(self.active)?;
        if let Some(url) = url_at_view_cell(&tab.terminal, row, col) {
            return Some(url);
        }
        let cell = tab
            .terminal
            .view_line(row, tab.terminal.scroll_offset)?
            .cells
            .get(col)?;
        let id = cell.hyperlink?;
        tab.terminal.hyperlinks.get(&id).cloned()
    }

    fn split_handle_at(&self, x: f32, y: f32) -> Option<SplitHandleUi> {
        let tol = 4.0 * self.ui_scale();
        self.last_handles.iter().find_map(|handle| {
            let r = handle.rect;
            let inside = if handle.columns {
                x >= r.x - tol && x <= r.right() + tol && y >= r.y && y <= r.bottom()
            } else {
                y >= r.y - tol && y <= r.bottom() + tol && x >= r.x && x <= r.right()
            };
            inside.then(|| handle.clone())
        })
    }

    fn apply_split_drag(&mut self, x: f32, y: f32) {
        let Some(drag) = self.split_drag.clone() else {
            return;
        };
        let gap = 2.0 * self.ui_scale();
        let ratio = match drag.axis {
            SplitAxis::Columns => (x - drag.area.x - gap * 0.5) / (drag.area.w - gap).max(1.0),
            SplitAxis::Rows => (y - drag.area.y - gap * 0.5) / (drag.area.h - gap).max(1.0),
        };
        if let Some(group) = self.active_group() {
            if let Some(tree) = self.split_trees.get_mut(&group) {
                tree.set_ratio(&drag.path, ratio);
                self.request_redraw();
            }
        }
    }

    fn focus_pane_at(&mut self, x: f32, y: f32) -> bool {
        if self.last_panes.len() < 2 {
            return false;
        }
        let Some((tab_id, _)) = self
            .last_panes
            .iter()
            .find(|(_, rect)| rect.contains(x, y))
            .copied()
        else {
            return false;
        };
        let Some(index) = self.tabs.iter().position(|tab| tab.id == tab_id) else {
            return false;
        };
        if index == self.active {
            return false;
        }
        self.select_tab(index);
        true
    }

    fn handle_pointer_moved(&mut self, x: f32, y: f32) {
        if self.split_drag.is_some() {
            self.apply_split_drag(x, y);
        }
        if let Some(window) = &self.window {
            let over_scrollbar = self.scroll_drag.is_some() || self.scrollbar_at(x, y).is_some();
            let over_link = self.modifiers.control_key() && self.link_at(x, y).is_some();
            let over_handle = self.split_handle_at(x, y).map(|handle| {
                if handle.columns {
                    CursorIcon::ColResize
                } else {
                    CursorIcon::RowResize
                }
            });
            let icon = if over_scrollbar || over_link {
                CursorIcon::Pointer
            } else if let Some(icon) = over_handle {
                icon
            } else {
                self.resize_direction(x, y)
                    .map(CursorIcon::from)
                    .unwrap_or(CursorIcon::Default)
            };
            window.set_cursor(WindowCursor::Icon(icon));
        }
        let old_hover = self.ui.hover;
        self.ui.hover = Some((x, y));
        let mut redraw = old_hover != Some((x, y));

        if self.scroll_drag.is_some() {
            self.apply_scroll_drag(y);
            if redraw {
                self.request_redraw();
            }
            return;
        }

        if self.split_drag.is_some() {
            return;
        }

        if let Some(kind) = self.ui.drag_slider {
            let rect = self.ui.hits.iter().rev().find_map(|hit| match &hit.action {
                HitAction::Slider(k) if *k == kind => Some(hit.rect),
                _ => None,
            });
            if let Some(rect) = rect {
                self.update_slider(kind, rect, x);
            }
            return;
        }

        if self.selection_drag {
            if let Some((row, col)) = self.grid_cell_clamped(x, y) {
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    let abs = tab.terminal.absolute_row(row);
                    if let Some(selection) = &mut tab.selection {
                        if selection.head != (abs, col) {
                            selection.head = (abs, col);
                            self.selection_drag_keep = true;
                            redraw = true;
                        }
                    }
                }
            }
        }

        let mouse_mode = self
            .tabs
            .get(self.active)
            .map(|tab| tab.terminal.mouse_mode);
        let bypass = self.modifiers.shift_key();
        if let (Some(mode), Some((col, row))) = (mouse_mode, self.mouse_report_cell(x, y)) {
            if mode != MouseMode::Off
                && !bypass
                && self.last_mouse_cell != Some((col, row))
                && (self.mouse_button_down.is_some() || mode == MouseMode::Move)
            {
                self.last_mouse_cell = Some((col, row));
                if let Some(button_code) = self.mouse_button_down {
                    if matches!(mode, MouseMode::Drag | MouseMode::Move) {
                        self.send_mouse_report(button_code, MouseReport::Motion, col, row);
                    }
                } else if mode == MouseMode::Move {
                    self.send_mouse_report(3, MouseReport::Motion, col, row);
                }
            }
        }

        if redraw {
            self.request_redraw();
        }
    }

    fn handle_wheel(&mut self, delta: MouseScrollDelta, source: ScrollSource, x: f32, y: f32) {
        if self.pending_paste.is_some()
            || self.palette_open
            || self.ui.shell_pending.is_some()
            || self.ui.shell_installing.is_some()
        {
            return;
        }
        if self.modifiers.control_key() {
            let lines = wheel_lines(delta);
            if lines > 0.0 {
                self.zoom_font(1.0);
            } else if lines < 0.0 {
                self.zoom_font(-1.0);
            }
            return;
        }
        if self.ui.settings_open && self.ui.dropdown_open() {
            let next = settings_scroll_from_delta(
                self.ui.dropdown_scroll,
                delta,
                self.ui_scale(),
                self.ui.max_dropdown_scroll,
                source,
            );
            if (next - self.ui.dropdown_scroll).abs() > 0.01 {
                self.ui.dropdown_scroll = next;
                self.request_redraw();
            }
            return;
        }
        if self.ui.settings_open {
            if let Some(panel) = self.ui.panel_rect {
                if panel.contains(x, y) {
                    let next = settings_scroll_from_delta(
                        self.ui.settings_scroll,
                        delta,
                        self.ui_scale(),
                        self.ui.max_settings_scroll,
                        source,
                    );
                    if (next - self.ui.settings_scroll).abs() > 0.01 {
                        self.ui.settings_scroll = next;
                        self.request_redraw();
                    }
                    return;
                }
            }
        }
        let in_any_pane = self.last_panes.iter().any(|(_, rect)| rect.contains(x, y));
        if !in_any_pane && !self.pointer_in_terminal(x, y) {
            return;
        }
        if self.focus_pane_at(x, y) {
            // Focus follows the wheel; the next frame refreshes the active grid.
        }
        let lines = wheel_lines(delta);
        let base_rows =
            wheel_scroll_rows(delta, self.last_cell_px.1 as f32, source, self.ui_scale());
        if lines == 0.0 && base_rows == 0.0 {
            return;
        }
        let rows = base_rows * self.scroll_acceleration(delta, source, self.ui_scale());
        let mouse_mode = self
            .tabs
            .get(self.active)
            .map(|tab| tab.terminal.mouse_mode);
        if mouse_mode.is_some_and(|mode| mode != MouseMode::Off) && !self.modifiers.shift_key() {
            if let Some((col, row)) = self.mouse_report_cell(x, y) {
                let button = if rows > 0.0 { 64 } else { 65 };
                self.send_mouse_report(button, MouseReport::Press, col, row);
            }
            return;
        }
        if let Some((true, app_keys)) = self
            .tabs
            .get(self.active)
            .map(|t| (t.terminal.alt_active(), t.terminal.app_cursor_keys))
        {
            // No scrollback on the alternate screen: let the app see arrow keys.
            let key: &[u8] = match (rows > 0.0, app_keys) {
                (true, true) => b"\x1bOA",
                (true, false) => b"\x1b[A",
                (false, true) => b"\x1bOB",
                (false, false) => b"\x1b[B",
            };
            let count = rows.abs().ceil().clamp(1.0, 5.0) as usize;
            let data: Vec<u8> = key
                .iter()
                .copied()
                .cycle()
                .take(key.len() * count)
                .collect();
            self.send_active(&data);
            return;
        }
        if let Some(tab) = self.tabs.get_mut(self.active) {
            let max_scroll = tab.terminal.max_scroll_offset();
            let (next, remainder) = apply_scroll_rows(
                tab.terminal.scroll_offset,
                max_scroll,
                self.scroll_remainder,
                rows,
            );
            self.scroll_remainder = remainder;
            if next != tab.terminal.scroll_offset {
                tab.terminal.scroll_offset = next;
                self.last_input = Instant::now();
                self.request_redraw();
            }
        }
    }

    /// Scale a wheel/touchpad event by the user's own scrolling speed.
    /// Discrete wheel notches accelerate during a rapid burst; touchpad and
    /// pointer deltas accelerate with their measured velocity.
    fn scroll_acceleration(
        &mut self,
        delta: MouseScrollDelta,
        source: ScrollSource,
        scale: f32,
    ) -> f32 {
        let now = Instant::now();
        let scale = scale.max(0.01);
        match delta {
            MouseScrollDelta::LineDelta(_, y) => {
                let notches = y.abs();
                if notches == 0.0 {
                    return 1.0;
                }
                let gap = self
                    .scroll_wheel_at
                    .map(|at| now.saturating_duration_since(at));
                if gap.is_none_or(|gap| gap > Duration::from_millis(160)) {
                    self.scroll_wheel_burst = 0.0;
                }
                self.scroll_wheel_at = Some(now);
                self.scroll_wheel_burst += notches;
                wheel_burst_multiplier(self.scroll_wheel_burst)
            }
            MouseScrollDelta::PixelDelta(pos) => {
                let y = pos.y as f32;
                if source == ScrollSource::Wheel {
                    let notches = (y / (WHEEL_NOTCH_PIXELS * scale)).abs();
                    if notches == 0.0 {
                        return 1.0;
                    }
                    let gap = self
                        .scroll_wheel_at
                        .map(|at| now.saturating_duration_since(at));
                    if gap.is_none_or(|gap| gap > Duration::from_millis(160)) {
                        self.scroll_wheel_burst = 0.0;
                    }
                    self.scroll_wheel_at = Some(now);
                    self.scroll_wheel_burst += notches;
                    wheel_burst_multiplier(self.scroll_wheel_burst)
                } else {
                    let gap = self
                        .scroll_px_at
                        .map(|at| now.saturating_duration_since(at));
                    self.scroll_px_at = Some(now);
                    let Some(gap) = gap.filter(|gap| *gap <= Duration::from_millis(200)) else {
                        self.scroll_px_speed = 0.0;
                        return 1.0;
                    };
                    let dt = gap.as_secs_f32().clamp(0.004, 0.2);
                    let logical = y.abs() / scale;
                    let instant = (logical / dt).min(6000.0);
                    self.scroll_px_speed = self.scroll_px_speed * 0.6 + instant * 0.4;
                    scroll_velocity_multiplier(self.scroll_px_speed)
                }
            }
            _ => 1.0,
        }
    }

    fn scrollbar_at(&self, x: f32, y: f32) -> Option<ScrollbarUi> {
        if self.ui.settings_open {
            if let Some(panel) = self.ui.panel_rect {
                if panel.contains(x, y) {
                    return None;
                }
            }
        }
        let s = self.ui_scale();
        self.ui.scrollbars.iter().rev().find_map(|bar| {
            let hit = Rect::new(
                bar.track.x - 4.0 * s,
                bar.track.y,
                bar.track.w + 8.0 * s,
                bar.track.h,
            );
            hit.contains(x, y).then_some(*bar)
        })
    }

    fn apply_scroll_drag(&mut self, y: f32) {
        let Some(drag) = self.scroll_drag else {
            return;
        };
        let travel = (drag.track.h - drag.thumb_h).max(1.0);
        let thumb_y = (y - drag.grab).clamp(drag.track.y, drag.track.y + travel);
        let progress = ((thumb_y - drag.track.y) / travel).clamp(0.0, 1.0);
        let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == drag.tab_id) else {
            return;
        };
        let max = tab.terminal.max_scroll_offset();
        let offset = ((1.0 - progress) * max as f32).round() as usize;
        let offset = offset.min(max);
        if tab.terminal.scroll_offset != offset {
            tab.terminal.scroll_offset = offset;
            self.scroll_remainder = 0.0;
            self.last_input = Instant::now();
            self.request_redraw();
        }
    }

    fn ui_scale(&self) -> f32 {
        self.window
            .as_ref()
            .map(|window| window.scale_factor() as f32)
            .unwrap_or(1.0)
    }

    fn draw(&mut self) {
        let Some(window) = self.window.clone() else {
            return;
        };
        self.sync_window_title();
        let size = window.surface_size();
        if size.width == 0 || size.height == 0 || self.gpu.is_none() || self.renderer.is_none() {
            return;
        }
        {
            let gpu = self.gpu.as_mut().unwrap();
            if gpu.config.width != size.width || gpu.config.height != size.height {
                let Some((cfg, transparent)) = configure_surface(
                    &gpu.surface,
                    &gpu.adapter,
                    &gpu.device,
                    size.width,
                    size.height,
                ) else {
                    return;
                };
                gpu.config = cfg;
                gpu.transparent = transparent;
            }
        }
        let scale = window.scale_factor() as f32;
        let now = Instant::now();
        let rtl = i18n::is_rtl(self.lang);
        let mut layout = {
            let renderer = self.renderer.as_mut().unwrap();
            compute_layout(
                renderer,
                size.width as f32,
                size.height as f32,
                scale,
                &self.config,
                self.ui.settings_open,
                rtl,
                Insets::default(),
            )
        };
        layout.corner_radius = if window.is_maximized() {
            0.0
        } else {
            12.0 * scale
        };
        layout.bg_alpha = if self.gpu.as_ref().is_some_and(|g| g.transparent) {
            self.config.opacity.clamp(0.6, 1.0)
        } else {
            1.0
        };
        let term_area = layout.term;
        let pane_rects = self.compute_pane_rects(term_area, scale);
        self.last_panes = pane_rects.clone();
        self.last_term_area = term_area;
        self.last_pad = layout.pad;
        let active_geom = self.resize_panes(&pane_rects, &layout);
        if let Some((rect, cols, rows)) = active_geom {
            self.last_cols = cols;
            self.last_rows = rows;
            if let Some(tab) = self.tabs.get(self.active) {
                let (cx, cy) = tab.terminal.cursor_position();
                let pad = layout.pad;
                let x = rect.x + pad + cx as f32 * layout.cell_w;
                let y = rect.y + pad + cy as f32 * layout.cell_h;
                #[allow(deprecated)]
                window.set_ime_cursor_area(
                    Position::Physical(PhysicalPosition::new(x.round() as i32, y.round() as i32)),
                    Size::Physical(PhysicalSize::new(
                        layout.cell_w.round().max(1.0) as u32,
                        layout.cell_h.round().max(1.0) as u32,
                    )),
                );
            }
        }
        let corner_radius = layout.corner_radius;
        let new_cell_px = (
            layout.cell_w.round().max(1.0) as u32,
            layout.cell_h.round().max(1.0) as u32,
        );
        self.last_cell_px = new_cell_px;

        let blink_on = self.blink_on(now);
        self.last_drawn_blink_phase = blink_on;

        self.scene.clear();
        let groups = self.group_ids();
        let rep_indices: Vec<usize> = (0..groups.len())
            .filter_map(|group_pos| self.group_rep_index(&groups, group_pos))
            .collect();
        let active_entry = self
            .active_group()
            .and_then(|group| groups.iter().position(|g| *g == group))
            .unwrap_or(0);
        self.ui.maximized = self
            .window
            .as_ref()
            .is_some_and(|window| window.is_maximized());
        let tabs_info: Vec<TabInfo> = rep_indices
            .iter()
            .filter_map(|&index| {
                let tab = self.tabs.get(index)?;
                Some(TabInfo {
                    title: tab.title.as_str(),
                    cwd: tab.cwd.as_str(),
                })
            })
            .collect();
        let theme_ref = resolve_theme(
            &self.presets,
            &self.config.theme,
            &self.config.mode,
            self.system_light,
        );
        let Some(theme_ref) = theme_ref else {
            return;
        };
        let search_overlay = if self.search_open {
            Some(SearchOverlay {
                query: self.search_query.clone(),
                case_sensitive: self.search_case,
                regex: self.search_regex,
                count: self.search_matches.len(),
                current: self.search_current,
            })
        } else {
            None
        };
        let palette_overlay = if self.palette_open {
            Some(PaletteOverlay {
                query: self.palette_query.clone(),
                items: self
                    .palette_filtered
                    .iter()
                    .map(|cmd| cmd.label.to_string())
                    .collect(),
                selected: self.palette_selected,
            })
        } else {
            None
        };
        let overlays = FrameOverlays {
            search: search_overlay,
            palette: palette_overlay,
            paste_confirm: self.pending_paste.is_some(),
            search_matches: &self.search_matches,
            search_current: if self.search_matches.is_empty() {
                None
            } else {
                Some(self.search_current)
            },
            split_handles: &self.last_handles,
        };
        let panes: Vec<PaneView> = self
            .last_panes
            .iter()
            .filter_map(|&(tab_id, rect)| {
                let index = self.tabs.iter().position(|tab| tab.id == tab_id)?;
                let tab = &self.tabs[index];
                Some(PaneView {
                    tab_id,
                    group: tab.group,
                    cwd: &tab.cwd,
                    term: &tab.terminal,
                    rect,
                    selection: view_selection(&tab.terminal, tab.selection),
                    focused: index == self.active,
                })
            })
            .collect();
        {
            let builder = FrameBuilder::new(
                self.renderer.as_mut().unwrap(),
                &mut self.scene,
                &mut self.measure,
                layout,
                self.lang,
                &self.config,
                &self.presets,
                theme_ref,
                &mut self.ui,
                &tabs_info,
                active_entry,
                &panes,
                blink_on,
                overlays,
            );
            builder.build();
        }

        let mut images: Vec<(u64, &Image)> =
            self.logos.iter().map(|img| (img.id as u64, img)).collect();
        for &(tab_id, _) in &self.last_panes {
            if let Some(tab) = self.tabs.iter().find(|tab| tab.id == tab_id) {
                for (id, img) in &tab.terminal.graphics.images {
                    let key = ((tab_id as u64) << 32) | (*id as u64);
                    images.push((key, img));
                }
            }
        }
        let bg = theme_rgb(&theme_ref.background);
        let background = [
            bg[0] as f32 / 255.0,
            bg[1] as f32 / 255.0,
            bg[2] as f32 / 255.0,
        ];
        let opacity = self.config.opacity;

        let gpu = self.gpu.as_mut().unwrap();
        let renderer = self.renderer.as_mut().unwrap();
        let frame = match gpu.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                if let Some((cfg, transparent)) = configure_surface(
                    &gpu.surface,
                    &gpu.adapter,
                    &gpu.device,
                    gpu.config.width.max(1),
                    gpu.config.height.max(1),
                ) {
                    gpu.config = cfg;
                    gpu.transparent = transparent;
                }
                window.request_redraw();
                return;
            }
            wgpu::CurrentSurfaceTexture::Timeout | wgpu::CurrentSurfaceTexture::Occluded => return,
            wgpu::CurrentSurfaceTexture::Validation => {
                eprintln!("darky: surface texture validation error");
                return;
            }
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        window.pre_present_notify();
        renderer.draw(
            &gpu.device,
            &gpu.queue,
            &view,
            gpu.config.width,
            gpu.config.height,
            &self.scene,
            &images,
            background,
            opacity,
            corner_radius,
            gpu.transparent,
        );
        gpu.queue.present(frame);
    }
}

impl Drop for App {
    fn drop(&mut self) {
        for tab in &self.tabs {
            tab.shutdown.store(true, Ordering::Release);
        }
        self.flush_save();
        self.pty.close_all();
    }
}

impl ApplicationHandler for App {
    fn can_create_surfaces(&mut self, event_loop: &dyn ActiveEventLoop) {
        let mut attributes = WindowAttributes::default()
            .with_title("Darky")
            .with_surface_size(LogicalSize::new(980.0, 620.0))
            .with_min_surface_size(LogicalSize::new(640.0, 400.0))
            .with_decorations(false)
            .with_resizable(true)
            .with_transparent(true);
        if let Some(icon) = window_icon() {
            attributes = attributes.with_window_icon(Some(icon));
        }
        let window = match event_loop.create_window(attributes) {
            Ok(window) => window,
            Err(err) => {
                eprintln!("darky: could not create window: {err}");
                event_loop.exit();
                return;
            }
        };
        let window: Arc<dyn Window> = Arc::from(window);
        let window_id = window.id();
        let display_handle = event_loop.owned_display_handle();
        let instance_descriptor =
            wgpu::InstanceDescriptor::new_with_display_handle(Box::new(display_handle));
        let instance = wgpu::Instance::new(instance_descriptor);
        let surface = match instance.create_surface(Arc::clone(&window)) {
            Ok(surface) => surface,
            Err(err) => {
                eprintln!("darky: could not create surface: {err}");
                event_loop.exit();
                return;
            }
        };
        let adapter =
            match pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            })) {
                Ok(adapter) => adapter,
                Err(err) => {
                    eprintln!("darky: no compatible GPU adapter: {err}");
                    event_loop.exit();
                    return;
                }
            };
        let required_limits = wgpu::Limits::default();
        let (device, queue) =
            match pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
                label: Some("darky device"),
                required_features: wgpu::Features::empty(),
                required_limits,
                ..Default::default()
            })) {
                Ok(pair) => pair,
                Err(err) => {
                    eprintln!("darky: could not create GPU device: {err}");
                    event_loop.exit();
                    return;
                }
            };
        let size = window.surface_size();
        let Some((config, transparent)) = configure_surface(
            &surface,
            &adapter,
            &device,
            size.width.max(1),
            size.height.max(1),
        ) else {
            eprintln!("darky: surface has no usable format or present mode");
            event_loop.exit();
            return;
        };
        let mut renderer = Renderer::new(&device, &queue, config.format, config.alpha_mode);
        renderer.mono_family = effective_mono(&self.config);

        self.window_id = Some(window_id);
        self.window = Some(window);
        self.sync_window_title();
        self.renderer = Some(renderer);
        self.gpu = Some(Gpu {
            _instance: instance,
            surface,
            adapter,
            device,
            queue,
            config,
            transparent,
        });

        // Ask the platform IME to deliver composed text (Persian, CJK, dead keys).
        #[allow(deprecated)]
        if let Some(window) = &self.window {
            window.set_ime_allowed(true);
        }

        self.apply_config();
        // Size the first terminal to the real surface before spawning a shell
        // so the child never sees a startup SIGWINCH/clear-prompt race.
        if let Some(window) = self.window.as_ref() {
            let size = window.surface_size();
            if size.width > 0 && size.height > 0 {
                let scale = window.scale_factor() as f32;
                let rtl = i18n::is_rtl(self.lang);
                let layout = {
                    let renderer = self.renderer.as_mut().unwrap();
                    compute_layout(
                        renderer,
                        size.width as f32,
                        size.height as f32,
                        scale,
                        &self.config,
                        self.ui.settings_open,
                        rtl,
                        Insets::default(),
                    )
                };
                let cell_w = layout.cell_w.max(1.0);
                let cell_h = layout.cell_h.max(1.0);
                let pad = layout.pad;
                let term = layout.term;
                self.last_cols = (((term.w - 2.0 * pad).max(cell_w)) / cell_w)
                    .floor()
                    .max(1.0) as usize;
                self.last_rows = (((term.h - 2.0 * pad).max(cell_h)) / cell_h)
                    .floor()
                    .max(1.0) as usize;
                self.last_term_area = term;
                self.last_cell_px = (
                    layout.cell_w.round().max(1.0) as u32,
                    layout.cell_h.round().max(1.0) as u32,
                );
                self.last_pad = layout.pad;
            }
        }
        if self.tabs.is_empty() {
            self.add_tab();
        }
        self.next_cwd_poll = Instant::now() + Duration::from_millis(450);
        self.request_redraw();
    }

    fn proxy_wake_up(&mut self, event_loop: &dyn ActiveEventLoop) {
        self.drain_pty_events();
        self.poll_shell_install();
        self.poll_starship_install();
        if self.config.close_on_exit && self.tabs.is_empty() {
            event_loop.exit();
        }
    }

    fn window_event(
        &mut self,
        event_loop: &dyn ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        if self.window_id != Some(window_id) {
            return;
        }
        match event {
            WindowEvent::CloseRequested => {
                self.flush_save();
                event_loop.exit();
            }
            WindowEvent::RedrawRequested => self.draw(),
            WindowEvent::SurfaceResized(_) => self.request_redraw(),
            WindowEvent::ScaleFactorChanged { .. } => self.request_redraw(),
            WindowEvent::Focused(focused) => {
                self.window_focused = focused;
                if focused {
                    if self.poll_cwds() {
                        self.request_redraw();
                    }
                    let report = self
                        .tabs
                        .get(self.active)
                        .is_some_and(|tab| tab.terminal.focus_reporting);
                    if report {
                        self.send_active(b"\x1b[I");
                    }
                } else {
                    self.release_held_pointer_button(None);
                    self.clear_pointer_interaction();
                    if self
                        .tabs
                        .get(self.active)
                        .is_some_and(|tab| tab.terminal.focus_reporting)
                    {
                        self.send_active(b"\x1b[O");
                    }
                }
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers.state();
                if let Some((x, y)) = self.ui.hover {
                    self.handle_pointer_moved(x, y);
                }
            }
            WindowEvent::KeyboardInput { event, .. } => self.handle_key(event, event_loop),
            WindowEvent::Ime(Ime::Commit(text)) => {
                self.ui.preedit.clear();
                self.handle_ime_commit(&text);
                self.request_redraw();
            }
            WindowEvent::Ime(Ime::Preedit(text, _)) => {
                if self.ui.preedit != text {
                    self.ui.preedit = text;
                    self.request_redraw();
                }
            }
            WindowEvent::Ime(_) => {}
            WindowEvent::PointerMoved {
                position, source, ..
            } => {
                if matches!(source, PointerSource::Mouse) {
                    self.handle_pointer_moved(position.x as f32, position.y as f32);
                }
            }
            WindowEvent::PointerEntered { position, kind, .. } => {
                if matches!(kind, winit::event::PointerKind::Mouse) {
                    self.handle_pointer_moved(position.x as f32, position.y as f32);
                }
            }
            WindowEvent::PointerLeft { position, .. } => {
                self.release_held_pointer_button(position);
                self.clear_pointer_interaction();
                if self.ui.hover.take().is_some() {
                    self.request_redraw();
                }
            }
            WindowEvent::PointerButton {
                state,
                position,
                button,
                ..
            } => {
                let button = match button {
                    ButtonSource::Mouse(button) => Some(button),
                    _ => None,
                };
                self.handle_pointer_button(state, position, button, event_loop);
            }
            WindowEvent::MouseWheel { delta, source, .. } => {
                let (x, y) = self.ui.hover.unwrap_or((0.0, 0.0));
                self.handle_wheel(delta, source, x, y);
            }
            WindowEvent::DragEntered { id, .. } => {
                self.drop_state.enter();
                let Ok(transfer) = event_loop.data_transfer(id) else {
                    return;
                };
                let wanted = if transfer.has_type(&TypeHint::UriList) {
                    Some(TypeHint::UriList)
                } else if transfer.has_type(&TypeHint::Plaintext) {
                    Some(TypeHint::Plaintext)
                } else {
                    None
                };
                if let Some(type_) = wanted {
                    let _ = event_loop.set_valid_dnd_actions(id, &[DndAction::Copy]);
                    self.dnd_fetch = event_loop.fetch_data_transfer(id, &type_).ok();
                } else {
                    let _ = event_loop.set_valid_dnd_actions(id, &[]);
                    self.dnd_fetch = None;
                }
            }
            WindowEvent::DragDropped { .. } => {
                if let Some(paths) = self.drop_state.drop_pending() {
                    self.drop_paths(paths);
                }
            }
            WindowEvent::DragLeft { .. } => {
                self.dnd_fetch = None;
                self.drop_state.leave();
            }
            WindowEvent::DataTransferReceived { serial, value, .. } => {
                if self.dnd_fetch != Some(serial) {
                    return;
                }
                self.dnd_fetch = None;
                let paths = match value.type_().hint() {
                    Some(TypeHint::UriList) => match value.try_as_uris() {
                        Ok(uris) => uris
                            .iter()
                            .filter_map(|uri| file_uri_to_path(uri))
                            .collect(),
                        Err(_) => Vec::new(),
                    },
                    Some(TypeHint::Plaintext) => match value.try_as_string() {
                        Ok(text) => text
                            .lines()
                            .map(str::trim)
                            .filter(|line| looks_like_drop_path(line))
                            .map(str::to_string)
                            .collect(),
                        Err(_) => Vec::new(),
                    },
                    _ => Vec::new(),
                };
                if let Some(paths) = self.drop_state.data(paths) {
                    self.drop_paths(paths);
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &dyn ActiveEventLoop) {
        if self.exit_requested {
            self.exit_requested = false;
            self.flush_save();
            event_loop.exit();
            return;
        }
        self.poll_shell_install();
        self.poll_starship_install();
        if let Some(system_light) = self.appearance.poll() {
            if system_light != self.system_light {
                self.system_light = system_light;
                if self.config.mode == "system" {
                    self.apply_config();
                } else {
                    self.request_redraw();
                }
            }
        }
        let now = Instant::now();
        let mut wake = now + Duration::from_secs(2);

        if let Some(until) = self.toast_until {
            if now >= until {
                self.toast_until = None;
                self.ui.toast = None;
                self.request_redraw();
            } else {
                wake = wake.min(until);
            }
        }

        if !self.tabs.is_empty() && now >= self.next_cwd_poll {
            if self.poll_cwds() {
                self.request_redraw();
            }
            self.next_cwd_poll = now + Duration::from_millis(450);
        }
        if !self.tabs.is_empty() {
            wake = wake.min(self.next_cwd_poll);
        }

        if let Some(deadline) = self.save_deadline {
            if now >= deadline {
                self.flush_save();
            } else {
                wake = wake.min(deadline);
            }
        }

        if self.save_deadline.is_none() && now >= self.next_config_poll && self.poll_config(now) {
            self.request_redraw();
        }
        wake = wake.min(self.next_config_poll);

        if let Some(started) = self.sync_started {
            let deadline = started + Duration::from_millis(150);
            if now >= deadline {
                self.sync_started = None;
                self.request_redraw();
            } else {
                wake = wake.min(deadline);
            }
        }

        if self.config.cursor_blink && !self.tabs.is_empty() {
            let phase = self.blink_on(now);
            if phase != self.last_drawn_blink_phase {
                self.request_redraw();
            }
            let term_blink = self
                .tabs
                .get(self.active)
                .map(|tab| tab.terminal.cursor_blink)
                .unwrap_or(true);
            if term_blink {
                let elapsed = now.saturating_duration_since(self.last_input).as_millis() as u64;
                let next_ms = (elapsed / 530 + 1) * 530;
                wake = wake.min(self.last_input + Duration::from_millis(next_ms));
            }
        }

        event_loop.set_control_flow(ControlFlow::WaitUntil(wake));
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MouseReport {
    Press,
    Release,
    Motion,
}

fn mouse_button_code(button: Option<MouseButton>) -> Option<u8> {
    match button {
        Some(MouseButton::Left) => Some(0),
        Some(MouseButton::Middle) => Some(1),
        Some(MouseButton::Right) => Some(2),
        _ => None,
    }
}

/// Text selection and top-bar dragging are strictly left-button gestures;
/// right- and middle-clicks must never arm `selection_drag`.
fn gesture_starts_selection(button: Option<MouseButton>) -> bool {
    button == Some(MouseButton::Left)
}

fn mouse_button_from_code(code: u8) -> Option<MouseButton> {
    match code {
        0 => Some(MouseButton::Left),
        1 => Some(MouseButton::Middle),
        2 => Some(MouseButton::Right),
        _ => None,
    }
}

fn encode_mouse(
    term: &Terminal,
    button: u8,
    kind: MouseReport,
    col: usize,
    row: usize,
    mods: ModifiersState,
) -> Option<Vec<u8>> {
    let mut cb = button;
    let mut release_legacy = false;
    match kind {
        MouseReport::Motion => cb += 32,
        MouseReport::Release => {
            if term.mouse_encoding != MouseEncoding::Sgr {
                release_legacy = true;
            }
        }
        MouseReport::Press => {}
    }
    if release_legacy {
        cb = 3;
    }
    if mods.shift_key() {
        cb += 4;
    }
    if mods.alt_key() {
        cb += 8;
    }
    if mods.control_key() {
        cb += 16;
    }
    let x = (col as u32 + 1).min(2047) as usize;
    let y = (row as u32 + 1).min(2047) as usize;
    match term.mouse_encoding {
        MouseEncoding::Sgr => {
            let suffix = if kind == MouseReport::Release {
                'm'
            } else {
                'M'
            };
            Some(format!("\x1b[<{cb};{x};{y}{suffix}").into_bytes())
        }
        MouseEncoding::Urxvt => {
            let value = 32 + cb as u32;
            Some(format!("\x1b[{value};{x};{y}M").into_bytes())
        }
        MouseEncoding::X10 => {
            let mut out = vec![0x1b, b'[', b'M'];
            out.push(32u8.saturating_add(cb));
            out.push((32 + x).min(255) as u8);
            out.push((32 + y).min(255) as u8);
            Some(out)
        }
        MouseEncoding::Utf8 => {
            let mut out = vec![0x1b, b'[', b'M'];
            for value in [32 + cb as u32, 32 + x as u32, 32 + y as u32] {
                if let Some(ch) = char::from_u32(value.min(0x10FFFF)) {
                    let mut buf = [0u8; 4];
                    out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                }
            }
            Some(out)
        }
    }
}

fn wheel_lines(delta: MouseScrollDelta) -> f32 {
    match delta {
        MouseScrollDelta::LineDelta(_, y) => y,
        MouseScrollDelta::PixelDelta(pos) => {
            let y = pos.y as f32;
            if y.abs() < 1.0 {
                0.0
            } else {
                y / 48.0
            }
        }
        _ => 0.0,
    }
}

/// Convert a wheel/touchpad scroll delta into fractional scrollback rows.
/// Wheel pixel deltas are converted from notch-sized pixel deltas; touchpad
/// deltas track physical finger movement in cell heights.
fn wheel_scroll_rows(
    delta: MouseScrollDelta,
    cell_h: f32,
    source: ScrollSource,
    scale: f32,
) -> f32 {
    match delta {
        MouseScrollDelta::LineDelta(_, y) => y * WHEEL_ROWS_PER_LINE,
        MouseScrollDelta::PixelDelta(pos) => {
            let y = pos.y as f32;
            if source == ScrollSource::Wheel {
                let notches = y / (WHEEL_NOTCH_PIXELS * scale.max(0.01));
                notches * WHEEL_ROWS_PER_LINE
            } else {
                let h = if cell_h.is_finite() && cell_h > 0.0 {
                    cell_h
                } else {
                    16.0
                };
                y * SCROLL_SPEED_SCALE / h
            }
        }
        _ => 0.0,
    }
}

/// Apply a fractional row delta to the integer scroll offset, carrying the
/// remainder into the next event so touchpad scrolling never gets rounded
/// away to zero.
fn apply_scroll_rows(current: usize, max: usize, remainder: f32, delta_rows: f32) -> (usize, f32) {
    if !delta_rows.is_finite() {
        return (current, 0.0);
    }
    let remainder = if remainder.is_finite() {
        remainder
    } else {
        0.0
    };
    let total = remainder + delta_rows;
    let whole = total.trunc();
    let target = current as f32 + whole;
    if target < 0.0 {
        (0, 0.0)
    } else if target > max as f32 {
        (max, 0.0)
    } else {
        (target as usize, total - whole)
    }
}

fn physical_base_char(code: KeyCode) -> Option<char> {
    use KeyCode::*;
    Some(match code {
        KeyA => 'a',
        KeyB => 'b',
        KeyC => 'c',
        KeyD => 'd',
        KeyE => 'e',
        KeyF => 'f',
        KeyG => 'g',
        KeyH => 'h',
        KeyI => 'i',
        KeyJ => 'j',
        KeyK => 'k',
        KeyL => 'l',
        KeyM => 'm',
        KeyN => 'n',
        KeyO => 'o',
        KeyP => 'p',
        KeyQ => 'q',
        KeyR => 'r',
        KeyS => 's',
        KeyT => 't',
        KeyU => 'u',
        KeyV => 'v',
        KeyW => 'w',
        KeyX => 'x',
        KeyY => 'y',
        KeyZ => 'z',
        Digit0 => '0',
        Digit1 => '1',
        Digit2 => '2',
        Digit3 => '3',
        Digit4 => '4',
        Digit5 => '5',
        Digit6 => '6',
        Digit7 => '7',
        Digit8 => '8',
        Digit9 => '9',
        Backquote => '`',
        Minus => '-',
        Equal => '=',
        BracketLeft => '[',
        BracketRight => ']',
        Backslash => '\\',
        Semicolon => ';',
        Quote => '\'',
        Comma => ',',
        Period => '.',
        Slash => '/',
        IntlBackslash => '\\',
        Space => ' ',
        _ => return None,
    })
}

fn numpad_key_code(code: KeyCode) -> Option<u32> {
    use KeyCode::*;
    Some(match code {
        Numpad0 => 57399,
        Numpad1 => 57400,
        Numpad2 => 57401,
        Numpad3 => 57402,
        Numpad4 => 57403,
        Numpad5 => 57404,
        Numpad6 => 57405,
        Numpad7 => 57406,
        Numpad8 => 57407,
        Numpad9 => 57408,
        NumpadDecimal => 57409,
        NumpadDivide => 57410,
        NumpadMultiply => 57411,
        NumpadSubtract => 57412,
        NumpadAdd => 57413,
        NumpadEnter => 57414,
        NumpadEqual => 57415,
        NumpadComma => 57416,
        _ => return None,
    })
}

fn named_to_key_code(key: NamedKey) -> Option<u32> {
    Some(match key {
        NamedKey::Escape => KEY_ESCAPE,
        NamedKey::Enter => KEY_ENTER,
        NamedKey::Tab => KEY_TAB,
        NamedKey::Backspace => KEY_BACKSPACE,
        NamedKey::Insert => KEY_INSERT,
        NamedKey::Delete => KEY_DELETE,
        NamedKey::ArrowLeft => KEY_LEFT,
        NamedKey::ArrowRight => KEY_RIGHT,
        NamedKey::ArrowUp => KEY_UP,
        NamedKey::ArrowDown => KEY_DOWN,
        NamedKey::PageUp => KEY_PAGE_UP,
        NamedKey::PageDown => KEY_PAGE_DOWN,
        NamedKey::Home => KEY_HOME,
        NamedKey::End => KEY_END,
        NamedKey::F1 => KEY_F1,
        NamedKey::F2 => KEY_F1 + 1,
        NamedKey::F3 => KEY_F1 + 2,
        NamedKey::F4 => KEY_F1 + 3,
        NamedKey::F5 => KEY_F1 + 4,
        NamedKey::F6 => KEY_F1 + 5,
        NamedKey::F7 => KEY_F1 + 6,
        NamedKey::F8 => KEY_F1 + 7,
        NamedKey::F9 => KEY_F1 + 8,
        NamedKey::F10 => KEY_F1 + 9,
        NamedKey::F11 => KEY_F1 + 10,
        NamedKey::F12 => KEY_F1 + 11,
        NamedKey::F13 => KEY_F1 + 12,
        NamedKey::F14 => KEY_F1 + 13,
        NamedKey::F15 => KEY_F1 + 14,
        NamedKey::F16 => KEY_F1 + 15,
        NamedKey::F17 => KEY_F1 + 16,
        NamedKey::F18 => KEY_F1 + 17,
        NamedKey::F19 => KEY_F1 + 18,
        NamedKey::F20 => KEY_F1 + 19,
        NamedKey::F21 => KEY_F1 + 20,
        NamedKey::F22 => KEY_F1 + 21,
        NamedKey::F23 => KEY_F1 + 22,
        NamedKey::F24 => KEY_F1 + 23,
        NamedKey::F25 => KEY_F1 + 24,
        NamedKey::F26 => KEY_F1 + 25,
        NamedKey::F27 => KEY_F1 + 26,
        NamedKey::F28 => KEY_F1 + 27,
        NamedKey::F29 => KEY_F1 + 28,
        NamedKey::F30 => KEY_F1 + 29,
        NamedKey::F31 => KEY_F1 + 30,
        NamedKey::F32 => KEY_F1 + 31,
        NamedKey::F33 => KEY_F1 + 32,
        NamedKey::F34 => KEY_F1 + 33,
        NamedKey::F35 => KEY_F1 + 34,
        _ => return None,
    })
}

pub fn build_key_input(event: &KeyEvent, mods: ModifiersState, keyboard_active: bool) -> KeyInput {
    let shift = mods.shift_key();
    let ctrl = mods.control_key();
    let alt = mods.alt_key();
    let meta = mods.meta_key();
    let mut key_mods = 0u8;
    if shift {
        key_mods |= KEY_MOD_SHIFT;
    }
    if alt {
        key_mods |= KEY_MOD_ALT;
    }
    if ctrl {
        key_mods |= KEY_MOD_CTRL;
    }
    if meta {
        key_mods |= KEY_MOD_SUPER;
    }

    let pk = match event.physical_key {
        PhysicalKey::Code(code) => Some(code),
        PhysicalKey::Unidentified(_) => None,
    };
    let keypad = event.location == KeyLocation::Numpad;
    let unmod_char = match &event.key_without_modifiers {
        Key::Character(s) => s.chars().next(),
        _ => None,
    };
    let logical_named = match &event.logical_key {
        Key::Named(named) => Some(*named),
        // Some platform key maps report Enter/Tab/Escape/Backspace as control
        // characters, so winit surfaces them as `Character("\n")` instead of
        // named keys. Recover the named key from the physical code.
        Key::Character(s) if s.chars().all(|c| c.is_control()) => match pk {
            Some(KeyCode::Enter) | Some(KeyCode::NumpadEnter) => Some(NamedKey::Enter),
            Some(KeyCode::Tab) => Some(NamedKey::Tab),
            Some(KeyCode::Backspace) => Some(NamedKey::Backspace),
            Some(KeyCode::Escape) => Some(NamedKey::Escape),
            Some(KeyCode::Delete) => Some(NamedKey::Delete),
            _ => None,
        },
        _ => None,
    };
    let event_text = event.text.as_ref().map(|s| s.to_string());
    // On non-Latin layouts (for example Persian) Ctrl/Alt combinations still
    // have to emit the conventional ASCII control byte. Fall back to the
    // physical key for those modifier combinations when the layout character
    // is not ASCII.
    let ctrl_alt_fallback = if (ctrl || alt) && unmod_char.is_some_and(|ch| !ch.is_ascii()) {
        pk.and_then(physical_base_char)
    } else {
        None
    };

    let mut code = None;
    let mut shifted = None;
    let mut base_layout = None;

    if keyboard_active && keypad {
        if let Some(kp) = pk.and_then(numpad_key_code) {
            code = Some(kp);
        }
    }
    if code.is_none() {
        // Control characters in key_without_modifiers must not shadow the
        // named-key recovery above, so extended keyboard encoding uses the real functional
        // key code (e.g. 13 for Enter, not 10).
        if let Some(ch) = ctrl_alt_fallback.or_else(|| unmod_char.filter(|ch| !ch.is_control())) {
            let lower = ch.to_lowercase().next().unwrap_or(ch);
            code = Some(lower as u32);
            if shift {
                if let Some(text_char) = event_text.as_ref().and_then(|t| t.chars().next()) {
                    if text_char as u32 != lower as u32 && !text_char.is_control() {
                        shifted = Some(text_char as u32);
                    }
                }
            }
            if let Some(base_char) = pk.and_then(physical_base_char) {
                if base_char as u32 != lower as u32 {
                    base_layout = Some(base_char as u32);
                }
            }
        } else if let Some(named_code) = logical_named.and_then(named_to_key_code) {
            code = Some(named_code);
        } else if let Some(ch) = event_text.as_ref().and_then(|t| t.chars().next()) {
            if !ch.is_control() {
                code = Some(ch as u32);
            }
        }
    }
    let code = code.unwrap_or(0);

    let text = if keyboard_active {
        if !ctrl
            && !meta
            && !matches!(
                logical_named,
                Some(NamedKey::Enter)
                    | Some(NamedKey::Tab)
                    | Some(NamedKey::Escape)
                    | Some(NamedKey::Backspace)
            )
        {
            let printable = event_text
                .as_ref()
                .map(|t| t.chars().filter(|c| !c.is_control()).collect::<String>())
                .filter(|t| !t.is_empty())
                .or_else(|| {
                    unmod_char
                        .filter(|ch| !ch.is_control())
                        .map(|ch| ch.to_string())
                });
            printable
        } else {
            None
        }
    } else {
        let mut legacy_text: Option<String> = None;
        match logical_named {
            Some(NamedKey::Escape) => legacy_text = Some("\x1b".to_string()),
            Some(NamedKey::Enter) => legacy_text = Some("\r".to_string()),
            Some(NamedKey::Tab) => legacy_text = Some("\t".to_string()),
            Some(NamedKey::Backspace) => legacy_text = Some("\x7f".to_string()),
            _ => {}
        }
        if legacy_text.is_none() {
            legacy_text = event_text
                .as_ref()
                .map(|t| t.chars().filter(|c| !c.is_control()).collect::<String>())
                .filter(|t| !t.is_empty());
        }
        if legacy_text.is_none() {
            if let Some(ch) = unmod_char {
                if !ch.is_control() {
                    legacy_text = Some(ch.to_string());
                }
            }
        }
        if let Some(ch) = ctrl_alt_fallback {
            legacy_text = Some(ch.to_string());
        } else if ctrl {
            if let Some(ch) = unmod_char {
                if ch.is_ascii_alphabetic() {
                    legacy_text = Some(ch.to_ascii_lowercase().to_string());
                }
            }
        }
        legacy_text
    };

    let event_type = if event.state == ElementState::Released {
        KeyEventType::Release
    } else if event.repeat {
        KeyEventType::Repeat
    } else {
        KeyEventType::Press
    };

    KeyInput {
        code,
        shifted,
        base_layout,
        text,
        mods: key_mods,
        event_type,
        keypad,
    }
}

fn osc52_texts(requests: Vec<Vec<u8>>, allow: bool) -> Vec<String> {
    if !allow {
        return Vec::new();
    }
    requests
        .into_iter()
        .filter_map(|data| String::from_utf8(data).ok())
        .collect()
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '/' | '\\' | ':' | '@' | '~')
}

fn word_selection_in_line(line: &Line, abs: usize, col: usize) -> Selection {
    let mut col = col.min(line.cells.len().saturating_sub(1));
    if col > 0 && line.cells.get(col).is_some_and(|c| c.is_spacer()) {
        col -= 1;
    }
    let clicked = line.cells.get(col).map(|c| c.ch).unwrap_or(' ');
    if !is_word_char(clicked) {
        return Selection {
            anchor: (abs, col),
            head: (abs, col),
        };
    }
    let is_word_head = |index: usize| {
        line.cells
            .get(index)
            .is_some_and(|c| !c.is_spacer() && is_word_char(c.ch))
    };
    let mut start = col;
    while start > 0 {
        let mut previous = start - 1;
        if line
            .cells
            .get(previous)
            .is_some_and(darky_term::Cell::is_spacer)
        {
            if previous == 0 {
                break;
            }
            previous -= 1;
        }
        if !is_word_head(previous) {
            break;
        }
        start = previous;
    }
    let mut end = col;
    loop {
        let next = end + 1;
        let Some(cell) = line.cells.get(next) else {
            break;
        };
        if cell.is_spacer() {
            let after = next + 1;
            if !is_word_head(after) {
                break;
            }
            end = after;
        } else if is_word_head(next) {
            end = next;
        } else {
            break;
        }
    }
    Selection {
        anchor: (abs, start),
        head: (abs, end),
    }
}

#[cfg(test)]
fn word_selection_at(term: &Terminal, row: usize, col: usize) -> Option<Selection> {
    let line = term.view_line(row, term.scroll_offset)?;
    Some(word_selection_in_line(line, term.absolute_row(row), col))
}

#[cfg(test)]
fn line_selection_at(term: &Terminal, row: usize) -> Option<Selection> {
    let line = term.view_line(row, term.scroll_offset)?;
    let abs = term.absolute_row(row);
    Some(Selection {
        anchor: (abs, 0),
        head: (abs, line.cells.len().saturating_sub(1)),
    })
}

fn line_has_text(line: &Line) -> bool {
    line.cells
        .iter()
        .any(|c| !c.is_spacer() && !c.ch.is_whitespace())
}

fn select_all_range(term: &Terminal) -> Option<Selection> {
    let lines = term.searchable_lines();
    let first = lines.iter().position(|(_, line)| line_has_text(line))?;
    let last = lines.iter().rposition(|(_, line)| line_has_text(line))?;
    let (first_row, _) = lines[first];
    let (last_row, last_line) = lines[last];
    let end_col = last_line.cells.len().saturating_sub(1);
    Some(Selection {
        anchor: (first_row as usize, 0),
        head: (last_row as usize, end_col),
    })
}

fn selection_text_for(term: &Terminal, selection: Option<Selection>) -> Option<String> {
    let selection = selection?.normalized();
    let ((r0, c0), (r1, c1)) = selection;
    let mut out = String::new();
    for abs_row in r0..=r1 {
        let Some(line) = term.absolute_line(abs_row) else {
            continue;
        };
        let mut start_col = if abs_row == r0 { c0 } else { 0 };
        if start_col > 0
            && line
                .cells
                .get(start_col)
                .is_some_and(darky_term::Cell::is_spacer)
        {
            start_col -= 1;
        }
        if line.cells.is_empty() {
            if abs_row < r1 && !line.wrapped {
                out.push('\n');
            }
            continue;
        }
        let end = if abs_row == r1 {
            c1.min(line.cells.len().saturating_sub(1))
        } else {
            line.cells.len().saturating_sub(1)
        };
        let mut row_text = String::new();
        for col in start_col..=end {
            if let Some(cell) = line.cells.get(col) {
                if cell.is_spacer() {
                    continue;
                }
                row_text.push_str(&cell.text());
            }
        }
        let trimmed = row_text.trim_end_matches(' ');
        out.push_str(trimmed);
        if abs_row < r1 && !line.wrapped {
            out.push('\n');
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

fn clear_selection_on_scrollback_clear(
    term: &Terminal,
    clears_before: u64,
    selection: &mut Option<Selection>,
) {
    if term.scrollback_clears != clears_before {
        *selection = None;
    }
}

fn restore_scroll_after_feed(term: &mut Terminal, offset_before: usize, pushed_before: u64) {
    if offset_before == 0 {
        return;
    }
    if term.scrolled_lines < pushed_before || term.scroll_offset == 0 {
        term.scroll_offset = 0;
    } else {
        let pushed = (term.scrolled_lines - pushed_before) as usize;
        term.scroll_offset = (offset_before + pushed).min(term.max_scroll_offset());
    }
}

fn view_selection(term: &Terminal, selection: Option<Selection>) -> Option<Selection> {
    let sel = selection?.normalized();
    let rows = term.rows;
    let top = term
        .scrolled_lines
        .saturating_sub(term.scroll_offset as u64);
    let bottom = top.saturating_add(rows.saturating_sub(1) as u64);
    let start = sel.0 .0 as u64;
    let end = sel.1 .0 as u64;
    if end < top || start > bottom {
        return None;
    }
    let (anchor_row, anchor_col) = if start < top {
        (0, 0)
    } else {
        (term.viewport_row(sel.0 .0)?, sel.0 .1)
    };
    let (head_row, head_col) = if end > bottom {
        (rows.saturating_sub(1), term.cols.saturating_sub(1))
    } else {
        (term.viewport_row(sel.1 .0)?, sel.1 .1)
    };
    Some(Selection {
        anchor: (anchor_row, anchor_col),
        head: (head_row, head_col),
    })
}

fn canonical_plus(binding: &str) -> String {
    if binding.ends_with("+=") && binding.contains("shift+") {
        binding.replace("shift+", "")
    } else {
        binding.to_string()
    }
}

/// Given OSC 133 marks and a clicked absolute line, return the half-open
/// line range of the output belonging to the command under the cursor.
fn command_output_range(marks: &[(char, u64)], clicked: i64) -> Option<(u64, u64)> {
    let mut blocks: Vec<(u64, u64)> = Vec::new();
    let mut open: Option<u64> = None;
    for &(kind, line) in marks {
        if kind == 'C' {
            open = Some(line);
        } else if kind == 'D' {
            if let Some(start) = open.take() {
                if line > start {
                    blocks.push((start, line));
                }
            }
        }
    }
    // Clicking inside a command's output selects exactly that block.
    if let Some(&(start, end)) = blocks
        .iter()
        .find(|(start, end)| clicked >= *start as i64 && clicked < *end as i64)
    {
        return Some((start, end));
    }
    // Clicking on a prompt line selects the output of the command that follows
    // that prompt, never the previous command's output as well.
    let on_prompt = marks
        .iter()
        .any(|&(kind, line)| matches!(kind, 'A' | 'B') && line as i64 == clicked);
    if on_prompt {
        return blocks
            .into_iter()
            .find(|(start, _)| *start as i64 >= clicked);
    }
    None
}

const SEARCH_REGEX_SIZE_LIMIT: usize = 256 * 1024;
const SEARCH_RESULT_CAP: usize = 500;

fn search_terminal(
    term: &Terminal,
    query: &str,
    case_sensitive: bool,
    use_regex: bool,
) -> Vec<SearchMatch> {
    let mut matches = Vec::new();
    if query.is_empty() {
        return matches;
    }
    let pattern = if use_regex {
        query.to_string()
    } else {
        regex::escape(query)
    };
    let Ok(re) = regex::RegexBuilder::new(&pattern)
        .case_insensitive(!case_sensitive)
        .size_limit(SEARCH_REGEX_SIZE_LIMIT)
        .build()
    else {
        return matches;
    };
    for (abs_row, line) in term.searchable_lines().into_iter().rev() {
        let mut text = String::new();
        let mut owners: Vec<usize> = Vec::new();
        for (col, cell) in line.cells.iter().enumerate() {
            if cell.is_spacer() {
                continue;
            }
            let before = text.len();
            text.push(cell.ch);
            if let Some(extra) = &cell.extra {
                text.push_str(extra);
            }
            let added = text[before..].chars().count();
            for _ in 0..added {
                owners.push(col);
            }
        }
        let line_matches: Vec<_> = re.find_iter(&text).collect();
        for m in line_matches.into_iter().rev() {
            if m.end() <= m.start() || m.start() >= text.len() {
                continue;
            }
            let start_char = text[..m.start()].chars().count();
            let end_char = text[..m.end()].chars().count();
            let Some(&start) = owners.get(start_char) else {
                continue;
            };
            let end = owners
                .get(end_char.saturating_sub(1))
                .map(|col| col + 1)
                .unwrap_or(start + 1);
            matches.push(SearchMatch {
                abs_row,
                start,
                end: end.max(start + 1),
            });
            if matches.len() >= SEARCH_RESULT_CAP {
                matches.reverse();
                return matches;
            }
        }
    }
    matches.reverse();
    matches
}

/// Find a plain URL touching the given viewport cell, including URLs that
/// were soft-wrapped over several rows.
fn url_at_view_cell(term: &Terminal, view_row: usize, view_col: usize) -> Option<String> {
    if view_row >= term.rows || view_col >= term.cols {
        return None;
    }
    let scroll = term.scroll_offset;
    let mut first = view_row;
    while first > 0 {
        let prev = term.view_line(first - 1, scroll)?;
        if !prev.wrapped {
            break;
        }
        first -= 1;
    }
    let mut text = String::new();
    let mut cells: Vec<(usize, usize)> = Vec::new();
    let mut row = first;
    loop {
        let line = term.view_line(row, scroll)?;
        for (col, cell) in line.cells.iter().enumerate() {
            if cell.is_spacer() {
                continue;
            }
            let before = text.len();
            text.push(cell.ch);
            if let Some(extra) = &cell.extra {
                text.push_str(extra);
            }
            let added = text[before..].chars().count();
            for _ in 0..added {
                cells.push((row, col));
            }
        }
        if !line.wrapped || row + 1 >= term.rows {
            break;
        }
        row += 1;
    }
    for (start, end, url) in find_urls(&text) {
        let start_char = text[..start].chars().count();
        let end_char = text[..end].chars().count();
        let hit = cells
            .get(start_char..end_char)
            .is_some_and(|slice| slice.contains(&(view_row, view_col)));
        if hit {
            return Some(url);
        }
    }
    None
}

fn normalize_shortcut(raw: &str) -> String {
    let replaced = raw.trim().replace("++", "+plus");
    let mut modifiers: Vec<&str> = Vec::new();
    let mut key = String::new();
    for part in replaced.split('+') {
        let token = part.trim();
        if token.is_empty() {
            continue;
        }
        match token.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => modifiers.push("ctrl"),
            "alt" | "option" => modifiers.push("alt"),
            "shift" => modifiers.push("shift"),
            "super" | "meta" | "win" | "cmd" => modifiers.push("super"),
            _ => {
                key = match token.to_ascii_lowercase().as_str() {
                    "plus" => "=".to_string(),
                    "minus" => "-".to_string(),
                    "esc" => "escape".to_string(),
                    "return" => "enter".to_string(),
                    "del" => "delete".to_string(),
                    "spacebar" => "space".to_string(),
                    other => other.to_string(),
                };
            }
        }
    }
    modifiers.sort_by_key(|m| match *m {
        "ctrl" => 0,
        "alt" => 1,
        "shift" => 2,
        _ => 3,
    });
    modifiers.dedup();
    if key.is_empty() {
        return String::new();
    }
    if modifiers.is_empty() {
        key
    } else {
        format!("{}+{}", modifiers.join("+"), key)
    }
}

fn event_key_label(event: &KeyEvent) -> String {
    match event.physical_key {
        PhysicalKey::Code(code) => {
            let label = match code {
                KeyCode::KeyA => "a",
                KeyCode::KeyB => "b",
                KeyCode::KeyC => "c",
                KeyCode::KeyD => "d",
                KeyCode::KeyE => "e",
                KeyCode::KeyF => "f",
                KeyCode::KeyG => "g",
                KeyCode::KeyH => "h",
                KeyCode::KeyI => "i",
                KeyCode::KeyJ => "j",
                KeyCode::KeyK => "k",
                KeyCode::KeyL => "l",
                KeyCode::KeyM => "m",
                KeyCode::KeyN => "n",
                KeyCode::KeyO => "o",
                KeyCode::KeyP => "p",
                KeyCode::KeyQ => "q",
                KeyCode::KeyR => "r",
                KeyCode::KeyS => "s",
                KeyCode::KeyT => "t",
                KeyCode::KeyU => "u",
                KeyCode::KeyV => "v",
                KeyCode::KeyW => "w",
                KeyCode::KeyX => "x",
                KeyCode::KeyY => "y",
                KeyCode::KeyZ => "z",
                KeyCode::Digit0 => "0",
                KeyCode::Digit1 => "1",
                KeyCode::Digit2 => "2",
                KeyCode::Digit3 => "3",
                KeyCode::Digit4 => "4",
                KeyCode::Digit5 => "5",
                KeyCode::Digit6 => "6",
                KeyCode::Digit7 => "7",
                KeyCode::Digit8 => "8",
                KeyCode::Digit9 => "9",
                KeyCode::Comma => ",",
                KeyCode::Period => ".",
                KeyCode::Minus => "-",
                KeyCode::Equal => "=",
                KeyCode::Slash => "/",
                KeyCode::Backslash => "\\",
                KeyCode::Space => "space",
                KeyCode::Tab => "tab",
                KeyCode::Enter => "enter",
                KeyCode::Escape => "escape",
                KeyCode::ArrowLeft => "left",
                KeyCode::ArrowRight => "right",
                KeyCode::ArrowUp => "up",
                KeyCode::ArrowDown => "down",
                KeyCode::PageUp => "pageup",
                KeyCode::PageDown => "pagedown",
                KeyCode::Home => "home",
                KeyCode::End => "end",
                KeyCode::Delete => "delete",
                KeyCode::Backspace => "backspace",
                KeyCode::NumpadAdd => "=",
                KeyCode::NumpadSubtract => "-",
                KeyCode::Numpad0 => "0",
                other => return format!("{other:?}").to_ascii_lowercase(),
            };
            label.to_string()
        }
        PhysicalKey::Unidentified(_) => String::new(),
    }
}

fn is_modifier_key(key: &Key) -> bool {
    matches!(
        key,
        Key::Named(
            NamedKey::Alt
                | NamedKey::AltGraph
                | NamedKey::Control
                | NamedKey::Meta
                | NamedKey::Shift
        )
    )
}

fn shortcut_name(event: &KeyEvent, mods: ModifiersState) -> String {
    let key = event_key_label(event);
    if key.is_empty() {
        return String::new();
    }
    let mut parts: Vec<&str> = Vec::new();
    if mods.control_key() {
        parts.push("ctrl");
    }
    if mods.alt_key() {
        parts.push("alt");
    }
    if mods.shift_key() {
        parts.push("shift");
    }
    if mods.meta_key() {
        parts.push("super");
    }
    if parts.is_empty() {
        key
    } else {
        format!("{}+{}", parts.join("+"), key)
    }
}

/// Quote a dropped path for the shell, using ANSI-C `$'...'` quoting when
/// control characters are present so raw Ctrl/ESC/CR bytes can never reach
/// the PTY.
fn shell_quote_path(path: &std::path::Path) -> String {
    let text = path.to_string_lossy();
    if text.chars().any(|c| c.is_control()) {
        let mut out = String::from("$'");
        for ch in text.chars() {
            match ch {
                '\'' => out.push_str("\\'"),
                '\\' => out.push_str("\\\\"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                c if c.is_control() => {
                    let mut buf = [0u8; 4];
                    for b in c.encode_utf8(&mut buf).as_bytes() {
                        out.push_str(&format!("\\x{b:02x}"));
                    }
                }
                c => out.push(c),
            }
        }
        out.push('\'');
        return out;
    }
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// Decode a `file://` URI (or a plain filesystem path) into a local path.
fn file_uri_to_path(uri: &str) -> Option<String> {
    let uri = uri.trim();
    if uri.is_empty() {
        return None;
    }
    let raw = if let Some(rest) = uri.strip_prefix("file://") {
        let rest = rest.strip_prefix("localhost").unwrap_or(rest);
        if !rest.starts_with('/') {
            return None;
        }
        rest
    } else if uri.starts_with('/') || uri.starts_with("./") || uri.starts_with("../") {
        uri
    } else {
        return None;
    };
    let path = String::from_utf8(percent_decode(raw)).ok()?;
    (!path.is_empty()).then_some(path)
}

/// Decode `%XX` percent-escapes to raw bytes. Malformed or incomplete escapes
/// are preserved literally so a hostile URI cannot panic or drop bytes.
fn percent_decode(raw: &str) -> Vec<u8> {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
            if let Some(value) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(value);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

fn looks_like_drop_path(line: &str) -> bool {
    let line = line.trim();
    if line.is_empty() || line.contains('\0') {
        return false;
    }
    (line.starts_with('/') || line.starts_with("./") || line.starts_with("../"))
        && std::path::Path::new(line).exists()
}

/// Multi-line or destructive text pasted while bracketed paste is off needs
/// explicit confirmation before it is sent to the shell.
fn is_unsafe_paste(text: &str, bracketed: bool) -> bool {
    if bracketed {
        return false;
    }
    if text.contains('\n') || text.contains('\r') {
        return true;
    }
    let lower = text.to_ascii_lowercase();
    // Split shell separators into their own tokens so `;sudo` and `x|sh`
    // cannot hide dangerous commands from the token checks below.
    let mut tokens: Vec<String> = Vec::new();
    let mut current = String::new();
    for ch in lower.chars() {
        if ch.is_whitespace() {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
        } else if matches!(ch, ';' | '|' | '&' | '(' | ')' | '`' | '<' | '>') {
            if !current.is_empty() {
                tokens.push(std::mem::take(&mut current));
            }
            tokens.push(ch.to_string());
        } else {
            current.push(ch);
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    let normalized: Vec<&str> = tokens
        .iter()
        .map(|token| token.rsplit('/').next().unwrap_or(token))
        .collect();
    let padded = format!(" {} ", normalized.join(" "));
    const DANGEROUS: &[&str] = &[
        " sudo ",
        " doas ",
        " pkexec ",
        " rm -rf ",
        " rm -fr ",
        " rm -r -f ",
        " shutdown ",
        " reboot ",
        " mkfs",
        " dd if=",
        " chmod -r 777 ",
        ":(){",
    ];
    let compact = lower.split_whitespace().collect::<Vec<_>>().join(" ");
    if DANGEROUS
        .iter()
        .any(|pattern| padded.contains(pattern) || compact.contains(pattern))
    {
        return true;
    }
    // Piping downloaded or generated content straight into a shell.
    tokens.windows(2).any(|pair| {
        pair[0] == "|"
            && matches!(
                pair[1].rsplit('/').next().unwrap_or(""),
                "sh" | "bash" | "zsh" | "dash" | "ksh" | "fish"
            )
    })
}

/// Find plain URLs in a logical line and return byte ranges.
fn find_urls(text: &str) -> Vec<(usize, usize, String)> {
    const PREFIXES: [&str; 4] = ["https://", "http://", "mailto:", "www."];
    let mut out = Vec::new();
    let mut index = 0usize;
    while index < text.len() {
        let Some((start, prefix)) = PREFIXES
            .iter()
            .filter_map(|prefix| text[index..].find(prefix).map(|rel| (index + rel, *prefix)))
            .min_by_key(|(start, _)| *start)
        else {
            break;
        };
        let mut end = text.len();
        for (offset, ch) in text[start..].char_indices() {
            if offset == 0 {
                continue;
            }
            if ch.is_whitespace() || ch.is_control() || matches!(ch, '<' | '>' | '"' | '\'' | '`') {
                end = start + offset;
                break;
            }
        }
        loop {
            let candidate = &text[start..end];
            let last = candidate.chars().next_back().unwrap_or(' ');
            let unbalanced = match last {
                ')' => candidate.matches(')').count() > candidate.matches('(').count(),
                ']' => candidate.matches(']').count() > candidate.matches('[').count(),
                '}' => candidate.matches('}').count() > candidate.matches('{').count(),
                _ => false,
            };
            if matches!(last, '.' | ',' | ';' | ':' | '!' | '?') || unbalanced {
                end -= last.len_utf8();
            } else {
                break;
            }
        }
        let candidate = &text[start..end];
        let valid = match prefix {
            "www." => candidate.len() > 4,
            "mailto:" => candidate.len() > 7,
            _ => candidate.len() > prefix.len() + 1,
        };
        if valid {
            let url = if prefix == "www." {
                format!("https://{candidate}")
            } else {
                candidate.to_string()
            };
            out.push((start, end, url));
        }
        index = end.max(start + 1);
    }
    out
}

/// Append filtered user input up to a character limit. Control characters are
/// dropped; truncation always happens on a Unicode scalar boundary.
fn append_input_limited(target: &mut String, text: &str, max_chars: usize) -> bool {
    let remaining = max_chars.saturating_sub(target.chars().count());
    if remaining == 0 {
        return false;
    }
    let before = target.len();
    target.extend(text.chars().filter(|c| !c.is_control()).take(remaining));
    target.len() != before
}

/// Truncate a display string to at most `max_chars` without splitting UTF-8.
fn truncate_chars(text: &str, max_chars: usize) -> &str {
    match text.char_indices().nth(max_chars) {
        Some((idx, _)) => &text[..idx],
        None => text,
    }
}

/// Format the active terminal title for the platform window. Terminal titles
/// are already sanitized by the VT parser; this guards tests/direct callers
/// and trims blank titles back to the application name.
fn window_title_for(terminal_title: &str) -> String {
    let clean: String = terminal_title.chars().filter(|c| !c.is_control()).collect();
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        "Darky".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Closing the last remaining tab/pane should also exit the event loop.
fn palette_close_closes_window(remaining_tabs: usize) -> bool {
    remaining_tabs == 0
}

/// Recompute search matches after the terminal discards its scrollback so
/// stale absolute-row highlights cannot linger.
fn refresh_search_after_scrollback_clear(
    term: &Terminal,
    clears_before: u64,
    query: &str,
    case_sensitive: bool,
    regex: bool,
    matches: &mut Vec<SearchMatch>,
    current: &mut usize,
) -> bool {
    if term.scrollback_clears == clears_before {
        return false;
    }
    matches.clear();
    *current = 0;
    if !query.is_empty() {
        *matches = search_terminal(term, query, case_sensitive, regex);
        *current = matches.len().saturating_sub(1);
    }
    true
}

/// Normalize clipboard text before sending it to the shell. Control characters
/// other than CR/TAB are dropped so an embedded `ESC[201~` cannot terminate
/// bracketed paste and turn the remainder into typed input.
fn normalize_paste(text: &str) -> String {
    text.replace("\r\n", "\r")
        .replace('\n', "\r")
        .chars()
        .filter(|&c| c == '\r' || c == '\t' || !c.is_control())
        .collect()
}

fn url_scheme_allowed(url: &str) -> bool {
    if url.chars().any(char::is_control) {
        return false;
    }
    let allowed = ["http://", "https://", "mailto:"];
    allowed.iter().any(|scheme| {
        url.get(..scheme.len())
            .is_some_and(|p| p.eq_ignore_ascii_case(scheme))
            && url
                .get(scheme.len()..)
                .is_some_and(|body| !body.trim().is_empty())
    })
}

fn open_url(url: &str) {
    if !url_scheme_allowed(url) {
        return;
    }
    let url = url.to_string();
    let _ = std::thread::Builder::new()
        .name("darky-open-url".into())
        .spawn(move || {
            let _ = std::process::Command::new("xdg-open")
                .arg(&url)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        });
}

pub fn run_desktop() {
    let event_loop = match EventLoop::new() {
        Ok(event_loop) => event_loop,
        Err(err) => {
            eprintln!("darky: could not start event loop: {err}");
            std::process::exit(1);
        }
    };
    event_loop.set_control_flow(ControlFlow::Wait);
    let proxy = event_loop.create_proxy();
    let app = App::new(proxy);
    if let Err(err) = event_loop.run_app(Box::new(app)) {
        eprintln!("darky: event loop error: {err}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pty_backpressure_wakes_before_wait_and_exits_on_shutdown() {
        let queued: PtyQueue = Arc::new(Mutex::new(VecDeque::new()));
        for i in 0..257usize {
            queued.lock().unwrap().push_back((
                i,
                PtyEvent::Error {
                    message: String::new(),
                },
            ));
        }
        let shutdown = Arc::new(AtomicBool::new(false));
        let worker_queue = Arc::clone(&queued);
        let worker_shutdown = Arc::clone(&shutdown);
        let (wake_tx, wake_rx) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            enqueue_pty_event(
                &worker_queue,
                99,
                PtyEvent::Exit { code: Some(0) },
                || {
                    let _ = wake_tx.send(());
                },
                worker_shutdown.as_ref(),
            );
        });
        // The UI is woken even though the queue is still over capacity and the
        // helper remains in its back-pressure wait.
        wake_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("reader must wake UI before back-pressure wait");
        assert_eq!(queued.lock().unwrap().len(), 258);
        assert!(!worker.is_finished(), "reader should still be waiting");

        shutdown.store(true, Ordering::Release);
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = worker.join();
            let _ = done_tx.send(());
        });
        done_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("back-pressure wait must exit once shutdown is set");
    }

    #[test]
    fn titlebar_logo_has_transparent_background_and_tints_to_foreground() {
        let bytes = include_bytes!("../../../assets/icons/mark.png");
        let (width, height, pixels) = decode_png_rgba(bytes).expect("mark.png decodes");
        assert_eq!((width, height), (128, 128));
        assert_eq!(pixels[3], 0, "corner must be transparent");
        assert!(pixels.as_chunks::<4>().0.iter().any(|px| px[3] == 255));
        let img = logo_image(icons::LOGO_SMALL_ID, bytes, [10, 20, 30], 7).expect("logo image");
        assert_eq!(img.generation, 7);
        assert!(img
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|px| px[0] == 10 && px[1] == 20 && px[2] == 30));
    }

    #[test]
    fn drop_paths_wait_for_real_drop() {
        let mut state = DropState::default();
        state.enter();
        // Data arriving during hover is only prefetched, never sent.
        assert_eq!(state.data(vec!["/tmp/a".into()]), None);
        assert_eq!(state.drop_pending(), Some(vec!["/tmp/a".into()]));
        // Data that arrives late (after DragDropped) is delivered directly.
        assert_eq!(
            state.data(vec!["/tmp/b".into()]),
            Some(vec!["/tmp/b".into()])
        );
        // Leaving or re-entering discards stale pending data and drop state.
        state.enter();
        assert_eq!(state.data(vec!["/tmp/stale".into()]), None);
        state.leave();
        assert_eq!(state.data(vec!["/tmp/c".into()]), None);
        assert_eq!(state.drop_pending(), Some(vec!["/tmp/c".into()]));
        state.enter();
        // A fresh drag drops exactly once and never replays the payload.
        assert_eq!(state.data(vec!["/tmp/d".into()]), None);
        assert_eq!(state.drop_pending(), Some(vec!["/tmp/d".into()]));
        assert_eq!(state.drop_pending(), None);
    }

    #[test]
    fn paste_cannot_escape_bracketed_mode() {
        let hostile = "safe\x1b[201~\rrm -rf ~\x03\nnext\tline";
        let clean = normalize_paste(hostile);
        assert!(!clean.contains('\x1b'));
        assert!(!clean.contains('\x03'));
        assert!(clean.contains("safe[201~"));
        assert!(clean.contains('\r'));
        assert!(clean.contains('\t'));
    }

    #[test]
    fn modifier_keys_are_ignored_for_terminal_input() {
        for key in [
            NamedKey::Alt,
            NamedKey::AltGraph,
            NamedKey::Control,
            NamedKey::Meta,
            NamedKey::Shift,
        ] {
            assert!(is_modifier_key(&Key::Named(key)));
        }
        assert!(!is_modifier_key(&Key::Named(NamedKey::Enter)));
        assert!(!is_modifier_key(&Key::Character("c".into())));
    }

    #[test]
    fn shortcut_names_normalize_modifiers_and_aliases() {
        assert_eq!(normalize_shortcut("Ctrl+Shift+C"), "ctrl+shift+c");
        assert_eq!(normalize_shortcut("Shift+Ctrl+C"), "ctrl+shift+c");
        assert_eq!(normalize_shortcut("Ctrl++"), "ctrl+=");
        assert_eq!(normalize_shortcut("Ctrl+="), "ctrl+=");
        assert_eq!(normalize_shortcut("Ctrl+Plus"), "ctrl+=");
        assert_eq!(normalize_shortcut(" Option + Meta + X "), "alt+super+x");
        assert_eq!(normalize_shortcut("Ctrl+Escape"), "ctrl+escape");
        assert_eq!(normalize_shortcut("Ctrl+Esc"), "ctrl+escape");
        assert_eq!(normalize_shortcut(""), "");
    }

    #[test]
    fn shell_quote_handles_spaces_and_apostrophes() {
        assert_eq!(
            shell_quote_path(std::path::Path::new("/tmp/a b")),
            "'/tmp/a b'"
        );
        assert_eq!(
            shell_quote_path(std::path::Path::new("/tmp/a'b")),
            r"'/tmp/a'\''b'"
        );
    }

    #[test]
    fn unsafe_paste_guard_only_when_unbracketed() {
        assert!(!is_unsafe_paste("line one\nline two", true));
        assert!(is_unsafe_paste("line one\nline two", false));
        assert!(is_unsafe_paste("sudo rm -rf /", false));
        assert!(is_unsafe_paste("echo rm -rf /", false));
        assert!(is_unsafe_paste("sudo", false));
        assert!(is_unsafe_paste("echo ok\t&&\tsudo ls", false));
        assert!(is_unsafe_paste("mkfs.ext4 /dev/sda", false));
        assert!(!is_unsafe_paste("cargo test --workspace", false));
        assert!(!is_unsafe_paste("sudoers file", false));
        assert!(is_unsafe_paste(":(){ :|:& };:", false));
    }

    #[test]
    fn plaintext_drops_must_be_existing_paths() {
        assert!(looks_like_drop_path("/"));
        assert!(looks_like_drop_path("./Cargo.toml"));
        assert!(!looks_like_drop_path("/definitely/not/a/real/path"));
        assert!(!looks_like_drop_path("https://example.com/x"));
        assert!(!looks_like_drop_path("just some text"));
    }

    #[test]
    fn file_uris_decode_to_paths() {
        assert_eq!(
            file_uri_to_path("file:///tmp/a%20b.txt").as_deref(),
            Some("/tmp/a b.txt")
        );
        assert_eq!(
            file_uri_to_path("file://localhost/home/user/x").as_deref(),
            Some("/home/user/x")
        );
        assert_eq!(
            file_uri_to_path("/plain/path").as_deref(),
            Some("/plain/path")
        );
        assert_eq!(file_uri_to_path("https://example.com"), None);
        assert_eq!(file_uri_to_path("file://remote/path"), None);
    }

    #[test]
    fn plain_urls_scan_common_punctuation() {
        let found = find_urls("see (https://example.com/a). and www.test.org, ok");
        let urls: Vec<&str> = found.iter().map(|(_, _, url)| url.as_str()).collect();
        assert_eq!(urls, vec!["https://example.com/a", "https://www.test.org"]);
    }

    #[test]
    fn url_scheme_allowlist_rejects_empty_bodies_and_controls() {
        assert!(url_scheme_allowed("https://example.com"));
        assert!(url_scheme_allowed("HTTP://example.com/path"));
        assert!(url_scheme_allowed("mailto:user@example.com"));
        assert!(!url_scheme_allowed("https://"));
        assert!(!url_scheme_allowed("https://   "));
        assert!(!url_scheme_allowed("mailto:"));
        assert!(!url_scheme_allowed("https://example.com\n--flag"));
        assert!(!url_scheme_allowed("https://example.com\x1b]0;x"));
        assert!(!url_scheme_allowed("file:///etc/passwd"));
    }

    #[test]
    fn detects_wrapped_url_across_terminal_rows() {
        let mut term = Terminal::new(10, 4, 100);
        term.feed(b"go http://example.com");
        assert_eq!(
            url_at_view_cell(&term, 0, 3).as_deref(),
            Some("http://example.com")
        );
        assert_eq!(
            url_at_view_cell(&term, 2, 0).as_deref(),
            Some("http://example.com")
        );
        assert_eq!(url_at_view_cell(&term, 0, 0), None);
    }

    #[test]
    fn terminal_search_finds_plain_and_regex_matches() {
        let mut term = Terminal::new(20, 3, 100);
        term.feed(b"hello world\r\nfoo Hello bar");
        let insensitive = search_terminal(&term, "hello", false, false);
        assert_eq!(insensitive.len(), 2);
        assert_eq!((insensitive[0].abs_row, insensitive[0].start), (0, 0));
        assert_eq!((insensitive[1].abs_row, insensitive[1].start), (1, 4));
        let sensitive = search_terminal(&term, "hello", true, false);
        assert_eq!(sensitive.len(), 1);
        let regex = search_terminal(&term, "h[ae]llo", false, true);
        assert_eq!(regex.len(), 2);
        assert!(search_terminal(&term, "(", false, true).is_empty());
        assert!(search_terminal(&term, "", false, false).is_empty());
    }

    #[test]
    fn command_output_range_tracks_latest_output_block() {
        let marks = [
            ('A', 2),
            ('B', 2),
            ('C', 3),
            ('D', 5),
            ('A', 6),
            ('B', 6),
            ('C', 7),
            ('D', 9),
        ];
        assert_eq!(command_output_range(&marks, 3), Some((3, 5)));
        assert_eq!(command_output_range(&marks, 4), Some((3, 5)));
        assert_eq!(command_output_range(&marks, 8), Some((7, 9)));
        assert_eq!(command_output_range(&marks, 1), None);
        assert_eq!(command_output_range(&marks, 12), None);
    }

    #[test]
    fn split_tree_layout_focus_and_collapse() {
        let node = SplitNode::Split {
            axis: SplitAxis::Columns,
            ratio: 0.5,
            first: Box::new(SplitNode::Leaf { tab: 1 }),
            second: Box::new(SplitNode::Leaf { tab: 2 }),
        };
        let mut rects = Vec::new();
        let mut handles = Vec::new();
        node.collect(
            Rect::new(0.0, 0.0, 100.0, 50.0),
            2.0,
            &mut rects,
            &mut handles,
            Vec::new(),
        );
        assert_eq!(rects.len(), 2);
        assert_eq!(handles.len(), 1);
        assert!((rects[0].1.w - 49.0).abs() < 0.01);
        assert!((rects[1].1.x - 51.0).abs() < 0.01);
        assert!(node.contains(1) && node.contains(2));
        let remaining = node.remove_tab(2).unwrap();
        assert!(matches!(remaining, SplitNode::Leaf { tab: 1 }));
        assert!(remaining.remove_tab(1).is_none());
    }

    #[test]
    fn restore_scroll_handles_csi3j_and_new_output() {
        let mut term = Terminal::new(10, 3, 10);
        term.feed(b"a\r\nb\r\nc\r\nd\r\ne\r\nf");
        assert!(term.scrolled_lines > 0);
        let pushed_before = term.scrolled_lines;
        term.scroll_offset = 2;
        term.feed(b"\x1b[3J");
        // Scrollback is cleared and scrolled_lines resets; the old subtraction
        // `scrolled_lines - pushed_before` underflowed here.
        restore_scroll_after_feed(&mut term, 2, pushed_before);
        assert_eq!(term.scroll_offset, 0);

        let mut term = Terminal::new(10, 3, 10);
        term.feed(b"1\r\n2\r\n3\r\n4\r\n5\r\n6");
        let pushed_before = term.scrolled_lines;
        term.scroll_offset = 1;
        term.feed(b"\r\n7");
        assert_eq!(term.scrolled_lines, pushed_before + 1);
        restore_scroll_after_feed(&mut term, 1, pushed_before);
        assert_eq!(term.scroll_offset, 2);
    }

    #[test]
    fn selection_uses_absolute_rows_and_survives_scrolling() {
        let mut term = Terminal::new(10, 3, 100);
        term.feed(b"line0\r\nline1\r\nline2\r\nline3\r\nline4\r\nline5");
        assert_eq!(term.scrolled_lines, 3);
        let full = Some(Selection {
            anchor: (0, 0),
            head: (5, 9),
        });
        // Even scrolled away from the start, the full buffer text is copied.
        term.scroll_offset = 2;
        assert_eq!(
            selection_text_for(&term, full).as_deref(),
            Some("line0\nline1\nline2\nline3\nline4\nline5")
        );
        let view = view_selection(&term, full).expect("partially visible");
        assert_eq!(view.anchor, (0, 0));
        assert_eq!(view.head, (2, 9));

        // Entirely above or below the viewport: nothing is highlighted.
        assert_eq!(
            view_selection(
                &term,
                Some(Selection {
                    anchor: (0, 0),
                    head: (0, 4)
                })
            ),
            None
        );
        assert_eq!(
            view_selection(
                &term,
                Some(Selection {
                    anchor: (5, 0),
                    head: (5, 4)
                })
            ),
            None
        );

        // Selection starting above the viewport clamps to column 0 on row 0.
        term.scroll_offset = 0;
        let partial = view_selection(
            &term,
            Some(Selection {
                anchor: (1, 5),
                head: (4, 2),
            }),
        )
        .expect("partial");
        assert_eq!(partial.anchor, (0, 0));
        assert_eq!(partial.head, (1, 2));
        let text = selection_text_for(
            &term,
            Some(Selection {
                anchor: (1, 5),
                head: (4, 2),
            }),
        )
        .unwrap();
        assert_eq!(text, "\nline2\nline3\nlin");
    }

    #[test]
    fn word_line_and_select_all_helpers_cover_terminal_text() {
        let mut term = Terminal::new(24, 3, 100);
        term.feed(b"alpha_beta gamma!\r\nsecond line\r\nthird line");
        let word = word_selection_at(&term, 0, 8).expect("word");
        assert_eq!(word.anchor, (0, 0));
        assert_eq!(word.head, (0, 9));
        assert_eq!(
            selection_text_for(&term, Some(word)).as_deref(),
            Some("alpha_beta")
        );

        let punct = word_selection_at(&term, 0, 16).expect("punct");
        assert_eq!(punct.anchor, (0, 16));
        assert_eq!(punct.head, (0, 16));
        assert_eq!(selection_text_for(&term, Some(punct)).as_deref(), Some("!"));

        let line = line_selection_at(&term, 1).expect("line");
        assert_eq!(
            selection_text_for(&term, Some(line)).as_deref(),
            Some("second line")
        );

        let all = select_all_range(&term).expect("select all");
        assert_eq!(
            selection_text_for(&term, Some(all)).as_deref(),
            Some("alpha_beta gamma!\nsecond line\nthird line")
        );

        let mut scrolled = Terminal::new(10, 2, 100);
        scrolled.feed(b"one\r\ntwo\r\nthree\r\nfour");
        let all = select_all_range(&scrolled).expect("select all scrolled");
        assert_eq!(
            selection_text_for(&scrolled, Some(all)).as_deref(),
            Some("one\ntwo\nthree\nfour")
        );

        // Trailing blank rows on a mostly empty screen are not copied.
        let mut sparse = Terminal::new(20, 3, 100);
        sparse.feed(b"hi");
        let all = select_all_range(&sparse).expect("select all sparse");
        assert_eq!(
            selection_text_for(&sparse, Some(all)).as_deref(),
            Some("hi")
        );

        // Paths and URLs select as one word.
        let mut url_term = Terminal::new(40, 3, 100);
        url_term.feed(b"https://example.com/a_b");
        let url = word_selection_at(&url_term, 0, 12).expect("url");
        assert_eq!(
            selection_text_for(&url_term, Some(url)).as_deref(),
            Some("https://example.com/a_b")
        );
    }

    #[test]
    fn search_keeps_the_500_newest_matches_in_order() {
        let mut term = Terminal::new(8, 2, 2000);
        for i in 0..600 {
            term.feed(format!("hit{i}\r\n").as_bytes());
        }
        let found = search_terminal(&term, "hit", false, false);
        assert_eq!(found.len(), 500);
        let rows: Vec<u64> = term
            .searchable_lines()
            .into_iter()
            .filter(|(_, line)| {
                line.cells
                    .iter()
                    .filter(|cell| !cell.is_spacer())
                    .map(|cell| cell.ch)
                    .collect::<String>()
                    .starts_with("hit")
            })
            .map(|(row, _)| row)
            .collect();
        assert_eq!(rows.len(), 600);
        let expected: Vec<u64> = rows[100..].to_vec();
        let got: Vec<u64> = found.iter().map(|m| m.abs_row).collect();
        assert_eq!(got, expected);
        assert!(got.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn command_output_range_prompt_click_selects_following_output() {
        let marks = [
            ('A', 2),
            ('B', 2),
            ('C', 3),
            ('D', 5),
            ('A', 6),
            ('B', 6),
            ('C', 7),
            ('D', 9),
        ];
        assert_eq!(command_output_range(&marks, 2), Some((3, 5)));
        assert_eq!(command_output_range(&marks, 6), Some((7, 9)));
        assert_eq!(command_output_range(&marks, 5), None);
    }

    #[test]
    fn unsafe_paste_guard_catches_composite_commands() {
        assert!(is_unsafe_paste("echo hi;sudo id", false));
        assert!(is_unsafe_paste("curl https://x | sh", false));
        assert!(is_unsafe_paste("curl -s x|/bin/bash", false));
        assert!(is_unsafe_paste("echo ok && sudo reboot", false));
        assert!(!is_unsafe_paste("echo shell | grep sh", false));
        assert!(!is_unsafe_paste("echo hi;sudo id", true));
    }

    #[test]
    fn urls_keep_balanced_parentheses_only() {
        let wiki = "https://en.wikipedia.org/wiki/Rust_(programming_language)";
        let found = find_urls(&format!("see {wiki}."));
        let urls: Vec<&str> = found.iter().map(|(_, _, u)| u.as_str()).collect();
        assert_eq!(urls, vec![wiki]);
        let found = find_urls("(https://example.com/a_(b))");
        let urls: Vec<&str> = found.iter().map(|(_, _, u)| u.as_str()).collect();
        assert_eq!(urls, vec!["https://example.com/a_(b)"]);
        let found = find_urls("[https://example.com/x]");
        let urls: Vec<&str> = found.iter().map(|(_, _, u)| u.as_str()).collect();
        assert_eq!(urls, vec!["https://example.com/x"]);
    }

    #[test]
    fn osc52_is_opt_in() {
        let requests = vec![b"clip".to_vec(), vec![0xff, 0xfe]];
        assert!(osc52_texts(requests.clone(), false).is_empty());
        assert_eq!(osc52_texts(requests, true), vec!["clip".to_string()]);
    }

    #[test]
    fn settings_wheel_is_faster_and_clamps() {
        // A single notch scrolls noticeably more than the old 34 px step.
        assert!((settings_scroll_target(0.0, -1.0, 1.0, 500.0) - 124.8).abs() < 1e-4);
        assert!(settings_scroll_target(0.0, -1.0, 1.0, 500.0) > 34.0);
        // DPI scaling scales the step too.
        assert_eq!(settings_scroll_target(0.0, 1.0, 1.25, 500.0), 0.0);
        assert!((settings_scroll_target(200.0, 1.0, 1.25, 500.0) - 44.0).abs() < 1e-4);
        // Never overscrolls past either end.
        assert_eq!(settings_scroll_target(10.0, -5.0, 1.0, 120.0), 120.0);
        assert_eq!(settings_scroll_target(10.0, 5.0, 1.0, 120.0), 0.0);
        assert_eq!(settings_scroll_target(10.0, 1.0, 1.0, -5.0), 0.0);
    }

    #[test]
    fn click_outside_settings_panel_dismisses_only_left_clicks() {
        let panel = Some(Rect::new(640.0, 74.0, 340.0, 546.0));
        assert!(settings_outside_click(true, true, panel, 10.0, 10.0));
        assert!(!settings_outside_click(true, true, panel, 700.0, 200.0));
        assert!(!settings_outside_click(true, false, panel, 10.0, 10.0));
        assert!(!settings_outside_click(false, true, panel, 10.0, 10.0));
        assert!(!settings_outside_click(true, true, None, 10.0, 10.0));
    }

    #[test]
    fn settings_pixel_scroll_is_scaled_and_clamped() {
        // Pointer/touchpad pixel deltas get the same 30% speed boost,
        // independent of DPI scale.
        let drag = MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, -120.0));
        assert!(
            (settings_scroll_from_delta(0.0, drag, 2.75, 500.0, ScrollSource::Finger) - 156.0)
                .abs()
                < 1e-4
        );
        assert!((settings_scroll_by_pixels(156.0, 120.0, 500.0)).abs() < 1e-4);
        // Small deltas are not rounded away or ignored.
        let fine = MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, -3.0));
        assert!(
            (settings_scroll_from_delta(10.0, fine, 3.0, 500.0, ScrollSource::Finger) - 13.9).abs()
                < 1e-4
        );
        // Line deltas keep the DPI-aware notch step.
        let notch = MouseScrollDelta::LineDelta(0.0, -1.0);
        assert!(
            (settings_scroll_from_delta(0.0, notch, 2.0, 500.0, ScrollSource::Wheel) - 249.6).abs()
                < 1e-4
        );
        // Wheel pixel deltas (Wayland without value120) are converted from
        // notch-sized logical pixels, so a notch still moves a full step.
        let wheel_px = MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, -30.0));
        assert!(
            (settings_scroll_from_delta(0.0, wheel_px, 2.0, 500.0, ScrollSource::Wheel) - 249.6)
                .abs()
                < 1e-4
        );
        // Pixel and drag scrolling clamp at both ends.
        assert_eq!(settings_scroll_by_pixels(0.0, 50.0, 200.0), 0.0);
        assert_eq!(settings_scroll_by_pixels(180.0, -50.0, 200.0), 200.0);
        assert_eq!(settings_scroll_by_pixels(10.0, -50.0, -1.0), 0.0);
    }

    #[test]
    fn touchpad_scroll_accumulates_fractional_rows() {
        let pixel = MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, 4.0));
        let rows = wheel_scroll_rows(pixel, 16.0, ScrollSource::Finger, 1.0);
        assert!((rows - 0.325).abs() < 1e-6);

        // A 4px touchpad event is a fractional row (with the 30% boost): it
        // must not be rounded away.
        let (offset, rem) = apply_scroll_rows(0, 100, 0.0, rows);
        assert_eq!(offset, 0);
        assert!((rem - 0.325).abs() < 1e-6);
        let (offset, rem) = apply_scroll_rows(offset, 100, rem, rows);
        assert_eq!(offset, 0);
        assert!((rem - 0.65).abs() < 1e-6);
        let (offset, rem) = apply_scroll_rows(offset, 100, rem, rows);
        assert_eq!(offset, 0);
        assert!((rem - 0.975).abs() < 1e-6);
        let (offset, rem) = apply_scroll_rows(offset, 100, rem, rows);
        assert_eq!(offset, 1);
        assert!((rem - 0.3).abs() < 1e-6);

        // Discrete wheel notches use the 5-row step and direction.
        let line = MouseScrollDelta::LineDelta(0.0, 1.0);
        assert!((wheel_scroll_rows(line, 16.0, ScrollSource::Wheel, 1.0) - 5.0).abs() < 1e-6);

        // Wheel pixel deltas (Wayland without value120): one ~15 logical px
        // notch maps to the full 5-row step at any DPI scale.
        let wheel_px = MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, 15.0));
        assert!((wheel_scroll_rows(wheel_px, 16.0, ScrollSource::Wheel, 1.0) - 5.0).abs() < 1e-6);
        let wheel_px_2x = MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, 30.0));
        assert!(
            (wheel_scroll_rows(wheel_px_2x, 32.0, ScrollSource::Wheel, 2.0) - 5.0).abs() < 1e-6
        );
        let (offset, rem) = apply_scroll_rows(0, 100, 0.0, 5.0);
        assert_eq!(offset, 5);
        assert!(rem.abs() < 1e-6);
        let (offset, rem) = apply_scroll_rows(3, 100, 0.0, -5.0);
        assert_eq!(offset, 0);
        assert!(rem.abs() < 1e-6);

        // Clamping at either edge drops the stale remainder.
        assert_eq!(apply_scroll_rows(99, 100, 0.5, 5.0), (100, 0.0));
        assert_eq!(apply_scroll_rows(1, 100, 0.5, -5.0), (0, 0.0));
    }

    #[test]
    fn scroll_speed_follows_user_velocity() {
        // Slow movement stays precise; fast swipes accelerate up to 4x.
        assert!((scroll_velocity_multiplier(0.0) - 1.0).abs() < 1e-6);
        assert!((scroll_velocity_multiplier(120.0) - 1.0).abs() < 1e-6);
        assert!((scroll_velocity_multiplier(400.0) - 2.0).abs() < 1e-6);
        assert!((scroll_velocity_multiplier(5000.0) - 4.0).abs() < 1e-6);
        assert_eq!(scroll_velocity_multiplier(f32::NAN), 1.0);

        // Rapid wheel notches in one burst speed up, then cap at 4x.
        assert!((wheel_burst_multiplier(1.0) - 1.0).abs() < 1e-6);
        assert!((wheel_burst_multiplier(2.0) - 1.35).abs() < 1e-6);
        assert!((wheel_burst_multiplier(100.0) - 4.0).abs() < 1e-6);
        assert_eq!(wheel_burst_multiplier(f32::NAN), 1.0);
    }

    #[test]
    fn split_and_new_tab_sizes_use_full_terminal_area() {
        assert_eq!(split_pane_size(80, 24, SplitAxis::Columns), (40, 24));
        assert_eq!(split_pane_size(80, 24, SplitAxis::Rows), (80, 12));
        // A new tab ignores the active split pane (30x10) and sizes itself to
        // the full terminal viewport instead.
        let area = Rect::new(0.0, 74.0, 800.0, 526.0);
        assert_eq!(new_tab_size(area, 8.0, (10, 20), (30, 10)), (78, 25));
        // Missing layout information falls back to the last known grid size.
        assert_eq!(
            new_tab_size(Rect::new(0.0, 0.0, 1.0, 1.0), 0.0, (8, 16), (100, 50)),
            (100, 50)
        );
        assert_eq!(
            new_tab_size(Rect::new(0.0, 0.0, 5.0, 5.0), 0.0, (8, 16), (1, 0)),
            (2, 2)
        );
    }

    #[test]
    fn find_urls_returns_earliest_url_across_prefixes() {
        let found = find_urls("see http://a.example and https://b.example");
        let urls: Vec<&str> = found.iter().map(|(_, _, u)| u.as_str()).collect();
        assert_eq!(urls, vec!["http://a.example", "https://b.example"]);
    }

    #[test]
    fn find_urls_ignores_file_scheme_that_cannot_be_opened() {
        let found = find_urls("see file:///etc/passwd and https://example.com");
        let urls: Vec<&str> = found.iter().map(|(_, _, u)| u.as_str()).collect();
        assert_eq!(urls, vec!["https://example.com"]);
    }

    #[test]
    fn search_and_palette_paste_caps_large_multibyte_input() {
        let huge = "🦀سلامé".repeat(10_000);
        assert!(huge.len() > 100_000);
        let mut search = String::new();
        assert!(append_input_limited(
            &mut search,
            &huge,
            SEARCH_INPUT_MAX_CHARS
        ));
        assert_eq!(search.chars().count(), SEARCH_INPUT_MAX_CHARS);
        assert!(search.starts_with("🦀سلام"));
        assert!(!append_input_limited(
            &mut search,
            "more",
            SEARCH_INPUT_MAX_CHARS
        ));
        let mut palette = String::new();
        assert!(append_input_limited(
            &mut palette,
            &huge,
            PALETTE_INPUT_MAX_CHARS
        ));
        assert_eq!(palette.chars().count(), PALETTE_INPUT_MAX_CHARS);

        // Partial fills stop exactly at the cap without splitting a scalar.
        let mut partial = String::new();
        assert!(append_input_limited(
            &mut partial,
            &"é".repeat(240),
            PALETTE_INPUT_MAX_CHARS
        ));
        assert!(append_input_limited(
            &mut partial,
            &"🦀".repeat(40),
            PALETTE_INPUT_MAX_CHARS
        ));
        assert_eq!(partial.chars().count(), PALETTE_INPUT_MAX_CHARS);
        assert!(partial.ends_with('🦀'));
        assert_eq!(truncate_chars("é🦀a", 2), "é🦀");
        assert_eq!(truncate_chars("abc", 8), "abc");

        let mut clean = String::new();
        assert!(append_input_limited(
            &mut clean,
            "a\nb\x1bc",
            SEARCH_INPUT_MAX_CHARS
        ));
        assert_eq!(clean, "abc");
    }

    #[test]
    fn scrollback_clear_recomputes_search_matches() {
        let mut term = Terminal::new(20, 3, 50);
        term.feed(b"needle one\r\nneedle two\r\nneedle three\r\nneedle four");
        let clears_before = term.scrollback_clears;
        let mut matches = search_terminal(&term, "needle", false, false);
        let mut current = matches.len().saturating_sub(1);
        assert!(term.scrollback_len() > 0);
        assert_eq!(matches.len(), 4);
        term.feed(b"\x1b[3J");
        assert!(refresh_search_after_scrollback_clear(
            &term,
            clears_before,
            "needle",
            false,
            false,
            &mut matches,
            &mut current,
        ));
        assert_eq!(term.scrollback_len(), 0);
        let expected = search_terminal(&term, "needle", false, false);
        assert_eq!(matches.len(), expected.len());
        assert!(matches.len() < 4);
        for (got, want) in matches.iter().zip(expected.iter()) {
            assert_eq!(
                (got.abs_row, got.start, got.end),
                (want.abs_row, want.start, want.end)
            );
        }
        assert_eq!(current, expected.len().saturating_sub(1));
        assert!(!refresh_search_after_scrollback_clear(
            &term,
            term.scrollback_clears,
            "needle",
            false,
            false,
            &mut matches,
            &mut current,
        ));
    }

    #[test]
    fn window_title_falls_back_and_strips_controls() {
        assert_eq!(window_title_for(""), "Darky");
        assert_eq!(window_title_for("   "), "Darky");
        assert_eq!(window_title_for("\x1b\x07"), "Darky");
        assert_eq!(window_title_for("  ~/project  "), "~/project");
        assert_eq!(window_title_for("bad\x1b[31m"), "bad[31m");
    }

    #[test]
    fn palette_close_exits_only_when_last_tab_is_gone() {
        assert!(palette_close_closes_window(0));
        assert!(!palette_close_closes_window(1));
        assert!(!palette_close_closes_window(3));
    }

    #[test]
    fn shell_quote_path_escapes_control_chars() {
        let quoted = shell_quote_path(std::path::Path::new("a\x03\r\n\x1b'"));
        assert!(quoted.starts_with("$'"), "{quoted:?}");
        assert!(quoted.ends_with('\''));
        assert!(!quoted.chars().any(|c| c.is_control()), "{quoted:?}");
        assert!(quoted.contains("\\x03"));
        assert!(quoted.contains("\\r"));
        assert!(quoted.contains("\\n"));
        assert!(quoted.contains("\\x1b"));
    }

    #[test]
    fn is_unsafe_paste_catches_full_paths_and_doas() {
        assert!(is_unsafe_paste("/usr/bin/sudo id", false));
        assert!(is_unsafe_paste("/bin/rm -rf /", false));
        assert!(is_unsafe_paste("curl x | /usr/bin/bash", false));
        assert!(is_unsafe_paste("doas reboot", false));
        assert!(is_unsafe_paste("pkexec id", false));
    }

    #[test]
    fn selection_text_handles_trimmed_rows_and_wide_spacer_start() {
        let mut term = Terminal::new(10, 2, 10);
        term.feed("中x\r\ny".as_bytes());
        let text = selection_text_for(
            &term,
            Some(Selection {
                anchor: (0, 1),
                head: (0, 3),
            }),
        )
        .unwrap();
        assert_eq!(text, "中x");

        let mut trimmed = Terminal::new(10, 3, 10);
        trimmed.feed(b"a   \r\nb");
        let text = selection_text_for(
            &trimmed,
            Some(Selection {
                anchor: (0, 0),
                head: (1, 1),
            }),
        )
        .unwrap();
        assert_eq!(text, "a\nb");
    }

    #[test]
    fn right_click_does_not_start_or_stick_selection_drag() {
        assert!(!gesture_starts_selection(Some(MouseButton::Right)));
        assert!(!gesture_starts_selection(Some(MouseButton::Middle)));
        assert!(!gesture_starts_selection(None));
        assert!(gesture_starts_selection(Some(MouseButton::Left)));
    }

    #[test]
    fn ctrl_and_alt_use_physical_key_on_persian_layout() {
        use winit::keyboard::{Key, KeyCode, KeyLocation, ModifiersState, PhysicalKey};

        let ev = |code: KeyCode, ch: &str| KeyEvent {
            physical_key: PhysicalKey::Code(code),
            logical_key: Key::Character(ch.into()),
            text: Some(ch.into()),
            location: KeyLocation::Standard,
            state: ElementState::Pressed,
            repeat: false,
            text_with_all_modifiers: None,
            key_without_modifiers: Key::Character(ch.into()),
        };
        let ctrl = ModifiersState::CONTROL;
        let alt = ModifiersState::ALT;

        let input = build_key_input(&ev(KeyCode::KeyC, "ز"), ctrl, false);
        let mut term = Terminal::new(20, 4, 10);
        assert_eq!(term.encode_key(&input), b"\x03");

        let input = build_key_input(&ev(KeyCode::KeyD, "ی"), ctrl, false);
        assert_eq!(term.encode_key(&input), b"\x04");

        let input = build_key_input(&ev(KeyCode::KeyZ, "ظ"), ctrl, false);
        assert_eq!(term.encode_key(&input), b"\x1a");

        let input = build_key_input(&ev(KeyCode::KeyB, "ب"), alt, false);
        assert_eq!(term.encode_key(&input), b"\x1bb");

        // Kitty disambiguate mode must encode the physical ASCII key, not the
        // Persian code point.
        term.feed(b"\x1b[>1u");
        let input = build_key_input(&ev(KeyCode::KeyC, "ز"), ctrl, true);
        assert_eq!(input.code, 'c' as u32);
        assert_eq!(term.encode_key(&input), b"\x1b[99;5u");
    }

    #[test]
    fn open_url_allows_only_web_and_mail_schemes() {
        assert!(url_scheme_allowed("http://example.com"));
        assert!(url_scheme_allowed("https://example.com/path?q=1"));
        assert!(url_scheme_allowed("HTTPS://example.com"));
        assert!(url_scheme_allowed("mailto:user@example.com"));
        assert!(!url_scheme_allowed("file:///etc/passwd"));
        assert!(!url_scheme_allowed("javascript:alert(1)"));
        assert!(!url_scheme_allowed("https:/"));
        assert!(!url_scheme_allowed(""));
    }
    #[test]
    fn word_selection_traverses_wide_character_spacers() {
        let mut term = Terminal::new(12, 2, 10);
        term.feed("前中,x".as_bytes());
        // Clicking the spacer of a wide character selects the surrounding word
        // and crosses the spacer of the following wide character.
        let word = word_selection_at(&term, 0, 3).expect("word");
        assert_eq!(word.anchor, (0, 0));
        assert_eq!(word.head, (0, 2));
        assert_eq!(
            selection_text_for(&term, Some(word)).as_deref(),
            Some("前中")
        );
        // Punctuation still terminates the word.
        let punct = word_selection_at(&term, 0, 4).expect("punct");
        assert_eq!(punct.anchor, (0, 4));
        assert_eq!(punct.head, (0, 4));
        assert_eq!(selection_text_for(&term, Some(punct)).as_deref(), Some(","));
        let tail = word_selection_at(&term, 0, 5).expect("tail");
        assert_eq!(selection_text_for(&term, Some(tail)).as_deref(), Some("x"));
    }
    #[test]
    fn csi3j_scrollback_clear_invalidates_selection() {
        let mut term = Terminal::new(10, 3, 20);
        term.feed(b"a\r\nb\r\nc\r\nd\r\ne");
        assert!(term.scrolled_lines > 0);
        let mut selection = Some(Selection {
            anchor: (0, 1),
            head: (2, 4),
        });
        let before = term.scrollback_clears;
        term.feed(b"more");
        assert_eq!(term.scrollback_clears, before);
        assert!(selection.is_some());
        term.feed(b"\x1b[3J");
        assert_ne!(term.scrollback_clears, before);
        clear_selection_on_scrollback_clear(&term, before, &mut selection);
        assert!(selection.is_none());
        assert_eq!(term.scrollback_len(), 0);
    }

    #[test]
    fn conf_edit_syncs_into_json_preserving_unknown_keys() {
        let presets = presets();
        let existing = r#"{
            "theme": "rose",
            "mode": "dark",
            "opacity": 0.9,
            "futureKey": {"nested": true}
        }"#;
        let mut config = Config::from_json(existing, &presets);
        // Simulate the user editing darky.conf while Darky is running.
        config.apply_conf(
            "theme teal-light # legacy shorthand\nopacity 0.71\nmode dark\n",
            &presets,
        );
        assert!(config_json_needs_sync(Some(existing), &config));
        let merged = config.to_json_merged(Some(existing));
        let value: serde_json::Value = serde_json::from_str(&merged).expect("merged JSON");
        assert_eq!(value["theme"], "teal");
        assert_eq!(value["mode"], "dark");
        assert!((value["opacity"].as_f64().unwrap() - 0.71).abs() < 1e-6);
        assert_eq!(value["futureKey"]["nested"], true);
        // Writing the merged JSON makes the next poll a no-op.
        assert!(!config_json_needs_sync(Some(&merged), &config));
    }
}
