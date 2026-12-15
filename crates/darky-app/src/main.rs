//! Darky — native GPU terminal app (winit + wgpu + darky-term).

mod i18n;
mod ui;

use arboard::Clipboard;
use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use darky_core::config as app_config;
use darky_core::pty::{PtyEvent, PtyManager};
use darky_render::{
    configure_surface, hex_to_rgb, presets, rgba, Config, FontFamily, ImageDraw, PresetFile, Renderer,
    Scene, ThemeDef,
};
use darky_term::terminal::{
    KITTY_KB_ASSOCIATED_TEXT, KITTY_KB_REPORT_EVENTS, KITTY_KEY_BACKSPACE, KITTY_KEY_DELETE,
    KITTY_KEY_DOWN, KITTY_KEY_END, KITTY_KEY_ENTER, KITTY_KEY_ESCAPE, KITTY_KEY_F1,
    KITTY_KEY_HOME, KITTY_KEY_INSERT, KITTY_KEY_LEFT, KITTY_KEY_PAGE_DOWN, KITTY_KEY_PAGE_UP,
    KITTY_KEY_RIGHT, KITTY_KEY_TAB, KITTY_KEY_UP, KITTY_MOD_ALT, KITTY_MOD_CTRL, KITTY_MOD_SHIFT,
    KITTY_MOD_SUPER,
};
use darky_term::{
    Color, CursorShape, Image, KeyEventType, KeyInput, MouseEncoding, MouseMode, Rgb, Terminal,
};
use i18n::{detect_lang, fmt_num, messages, Lang};
use std::collections::VecDeque;
use std::io::Cursor;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use ui::{
    compute_layout, FrameBuilder, HitAction, HitBox, MeasureCache, Rect, SliderKind, SplashInfo,
    UiState, LOGO_BIG_ID, LOGO_SMALL_ID,
};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ButtonSource, ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::icon::{Icon, RgbaIcon};
use winit::keyboard::{Key, KeyCode, KeyLocation, ModifiersState, NamedKey, PhysicalKey};
use winit::window::{Window, WindowAttributes, WindowId};

const SCROLLBACK_LINES: usize = 10_000;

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

struct Tab {
    id: usize,
    terminal: Terminal,
    pty: Option<u32>,
    exited: bool,
    title: String,
    cwd: String,
    pending: Vec<u8>,
    selection: Option<Selection>,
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

struct SplashState {
    start: Instant,
    dismiss_at: Option<Instant>,
    alpha_at_dismiss: f32,
}

impl SplashState {
    fn new(now: Instant) -> Self {
        Self {
            start: now,
            dismiss_at: None,
            alpha_at_dismiss: 1.0,
        }
    }

    fn alpha(&self, now: Instant) -> Option<f32> {
        if let Some(dismiss) = self.dismiss_at {
            let t = now.saturating_duration_since(dismiss).as_secs_f32();
            let alpha = self.alpha_at_dismiss * (1.0 - t / 0.28);
            if alpha <= 0.0 {
                None
            } else {
                Some(alpha.clamp(0.0, 1.0))
            }
        } else {
            let t = now.saturating_duration_since(self.start).as_secs_f32();
            if t >= 2.2 {
                return None;
            }
            let enter = (t / 0.22).clamp(0.0, 1.0);
            let exit = ((2.2 - t) / 0.30).clamp(0.0, 1.0);
            Some(enter.min(exit))
        }
    }
}

struct App {
    proxy: EventLoopProxy,
    presets: PresetFile,
    config: Config,
    lang: Lang,
    ui: UiState,
    measure: MeasureCache,
    scene: Scene,
    pty: Arc<PtyManager>,
    pty_events: PtyQueue,
    tabs: Vec<Tab>,
    active: usize,
    next_tab_id: usize,
    window: Option<Arc<dyn Window>>,
    window_id: Option<WindowId>,
    gpu: Option<Gpu>,
    renderer: Option<Renderer>,
    logos: Vec<Image>,
    splash: Option<SplashState>,
    clipboard: Option<Clipboard>,
    modifiers: ModifiersState,
    save_deadline: Option<Instant>,
    save_dirty: bool,
    next_cwd_poll: Instant,
    last_input: Instant,
    last_drawn_blink_phase: bool,
    selection_drag: bool,
    mouse_button_down: Option<u8>,
    last_topbar_click: Option<Instant>,
    last_cols: usize,
    last_rows: usize,
}

fn effective_mono(config: &Config) -> String {
    let name = config.font_family.trim();
    if name.is_empty() || name == "monospace" {
        "JetBrainsMono Nerd Font".to_string()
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

fn decode_png_rgba(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).ok()?;
    let data = &buf[..info.buffer_size()];
    let rgba = match info.color_type {
        png::ColorType::Rgba => data.to_vec(),
        png::ColorType::Rgb => data
            .chunks_exact(3)
            .flat_map(|px| [px[0], px[1], px[2], 255])
            .collect(),
        png::ColorType::GrayscaleAlpha => data
            .chunks_exact(2)
            .flat_map(|px| [px[0], px[0], px[0], px[1]])
            .collect(),
        png::ColorType::Grayscale => data.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return None,
    };
    Some((info.width, info.height, rgba))
}

fn logo_image(id: u32, bytes: &[u8]) -> Option<Image> {
    let (width, height, pixels) = decode_png_rgba(bytes)?;
    Some(Image {
        id,
        width,
        height,
        pixels,
    })
}

fn window_icon() -> Option<Icon> {
    let (width, height, rgba) = decode_png_rgba(include_bytes!("../../../assets/icons/128x128.png"))?;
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
        let lang = detect_lang();
        let now = Instant::now();

        let mut splash = None;
        let mut save_dirty = false;
        if !config.splash_seen {
            config.splash_seen = true;
            splash = Some(SplashState::new(now));
            save_dirty = true;
        }

        let ui = UiState {
            ctrl_down: false,
            ..Default::default()
        };

        let mut logos = Vec::new();
        if let Some(img) = logo_image(LOGO_SMALL_ID, include_bytes!("../../../assets/icons/128x128.png")) {
            logos.push(img);
        }
        if let Some(img) = logo_image(LOGO_BIG_ID, include_bytes!("../../../assets/icons/512x512.png")) {
            logos.push(img);
        }

        Self {
            proxy,
            presets,
            config,
            lang,
            ui,
            measure: MeasureCache::default(),
            scene: Scene::new(),
            pty: Arc::new(PtyManager::new()),
            pty_events: Arc::new(Mutex::new(VecDeque::new())),
            tabs: Vec::new(),
            active: 0,
            next_tab_id: 0,
            window: None,
            window_id: None,
            gpu: None,
            renderer: None,
            logos,
            splash,
            clipboard: Clipboard::new().ok(),
            modifiers: ModifiersState::empty(),
            save_deadline: if save_dirty {
                Some(now + Duration::from_millis(150))
            } else {
                None
            },
            save_dirty,
            next_cwd_poll: now + Duration::from_millis(450),
            last_input: now,
            last_drawn_blink_phase: true,
            selection_drag: false,
            mouse_button_down: None,
            last_topbar_click: None,
            last_cols: 80,
            last_rows: 24,
        }
    }

    fn request_redraw(&self) {
        if let Some(window) = &self.window {
            window.request_redraw();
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
        if let Err(err) = app_config::save_config(&self.config.to_json()) {
            eprintln!("darky: could not save config: {err}");
        }
    }

    fn blink_on(&self, now: Instant) -> bool {
        if !self.config.cursor_blink {
            return true;
        }
        let elapsed = now.saturating_duration_since(self.last_input).as_millis() as u64;
        (elapsed / 530) % 2 == 0
    }

    fn clipboard_store(&mut self, text: String) {
        if self.clipboard.is_none() {
            self.clipboard = Clipboard::new().ok();
        }
        if let Some(clipboard) = &mut self.clipboard {
            if let Err(err) = clipboard.set_text(text) {
                eprintln!("darky: clipboard write failed: {err}");
            }
        }
    }

    fn clipboard_fetch(&mut self) -> Option<String> {
        if self.clipboard.is_none() {
            self.clipboard = Clipboard::new().ok();
        }
        self.clipboard.as_mut().and_then(|cb| cb.get_text().ok())
    }

    fn apply_config(&mut self) {
        let mono = effective_mono(&self.config);
        if let Some(renderer) = &mut self.renderer {
            renderer.mono_family = mono;
        }
        let theme = self
            .presets
            .themes
            .get(&self.config.theme)
            .or_else(|| self.presets.themes.get(&self.presets.defaults.theme))
            .cloned();
        if let Some(theme) = theme {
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
            }
        }
        self.request_redraw();
    }

    fn add_tab(&mut self) {
        let cols = self.last_cols.max(2);
        let rows = self.last_rows.max(2);
        self.next_tab_id += 1;
        let tab_id = self.next_tab_id;
        let initial_cwd = PtyManager::initial_cwd(None);
        let title = directory_title(&initial_cwd);
        let mut terminal = Terminal::new(cols, rows, SCROLLBACK_LINES);
        terminal.cwd = Some(initial_cwd.clone());

        let shell = {
            let value = self.config.shell.trim();
            if value.is_empty() {
                None
            } else {
                Some(value.to_string())
            }
        };

        let queued = Arc::clone(&self.pty_events);
        let proxy = self.proxy.clone();
        let pty_id = match self.pty.spawn(
            shell,
            None,
            cols as u16,
            rows as u16,
            move |event| {
                if let Ok(mut queue) = queued.lock() {
                    queue.push_back((tab_id, event));
                }
                proxy.wake_up();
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
        let exited = pty_id.is_none();

        let tab = Tab {
            id: tab_id,
            terminal,
            pty: pty_id,
            exited,
            title,
            cwd: initial_cwd,
            pending: Vec::new(),
            selection: None,
        };
        self.tabs.push(tab);
        self.active = self.tabs.len() - 1;
        self.ui.shell_focus = false;
        self.apply_config();
    }

    fn close_tab(&mut self, index: usize) {
        if index >= self.tabs.len() {
            return;
        }
        let tab = self.tabs.remove(index);
        if let Some(id) = tab.pty {
            let _ = self.pty.close(id);
        }
        if self.tabs.is_empty() {
            self.active = 0;
            self.flush_save();
            return;
        }
        if self.active >= self.tabs.len() {
            self.active = self.tabs.len() - 1;
        } else if index < self.active {
            self.active -= 1;
        }
        self.selection_drag = false;
        self.ui.shell_focus = false;
        self.request_redraw();
    }

    fn select_tab(&mut self, index: usize) {
        if index < self.tabs.len() && self.active != index {
            self.active = index;
            self.selection_drag = false;
            self.mouse_button_down = None;
            self.ui.shell_focus = false;
            self.last_input = Instant::now();
            self.request_redraw();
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
            } else if !tab.exited {
                tab.pending.extend_from_slice(data);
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
        for data in clipboard_requests {
            if let Ok(text) = String::from_utf8(data) {
                self.clipboard_store(text);
            }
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
                    if let Ok(bytes) = STANDARD.decode(&data) {
                        let scroll_before = self.tabs[index].terminal.scroll_offset;
                        self.tabs[index].terminal.feed(&bytes);
                        if scroll_before > 0 {
                            self.tabs[index].terminal.scroll_offset =
                                scroll_before.min(self.tabs[index].terminal.max_scroll_offset());
                        }
                    }
                    self.process_tab_effects(index);
                }
                PtyEvent::Exit { code } => {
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
        self.last_input = now;
        self.request_redraw();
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

    fn sync_terminal_size(&mut self, cols: usize, rows: usize) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        if tab.terminal.cols == cols && tab.terminal.rows == rows {
            return;
        }
        tab.terminal.resize(cols, rows);
        if let Some(pty_id) = tab.pty {
            let _ = self
                .pty
                .resize(pty_id, cols as u16, rows as u16);
        }
    }

    fn selection_text(&self, tab: &Tab) -> Option<String> {
        let selection = tab.selection?.normalized();
        let ((r0, c0), (r1, c1)) = selection;
        let scroll = tab.terminal.scroll_offset;
        let mut out = String::new();
        for row in r0..=r1 {
            let line = tab.terminal.view_line(row, scroll)?;
            let start = if row == r0 { c0 } else { 0 };
            let end = if row == r1 {
                c1.min(line.cells.len().saturating_sub(1))
            } else {
                line.cells.len().saturating_sub(1)
            };
            let mut row_text = String::new();
            for col in start..=end {
                if let Some(cell) = line.cells.get(col) {
                    if cell.is_spacer() {
                        continue;
                    }
                    row_text.push_str(&cell.text());
                }
            }
            let trimmed = row_text.trim_end_matches(' ');
            out.push_str(trimmed);
            if row < r1 && !line.wrapped {
                out.push('\n');
            }
        }
        if out.is_empty() {
            None
        } else {
            Some(out)
        }
    }

    fn copy_selection(&mut self) {
        let text = self.tabs.get(self.active).and_then(|tab| self.selection_text(tab));
        if let Some(text) = text {
            self.clipboard_store(text);
            if let Some(tab) = self.tabs.get_mut(self.active) {
                tab.selection = None;
            }
            self.request_redraw();
        }
    }

    fn paste_into_terminal(&mut self) {
        let Some(text) = self.clipboard_fetch() else {
            return;
        };
        if text.is_empty() {
            return;
        }
        let normalized = text.replace("\r\n", "\r").replace('\n', "\r");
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

    fn toggle_settings(&mut self) {
        self.ui.settings_open = !self.ui.settings_open;
        self.ui.shell_focus = false;
        self.ui.shell_buf = self.config.shell.trim().to_string();
        self.ui.settings_scroll = 0.0;
        self.ui.drag_slider = None;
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
                let value = ((raw * 100.0).round() / 100.0).clamp(0.5, 1.0);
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

    fn handle_hit(&mut self, hit: HitBox, _x: f32, y: f32, event_loop: &dyn ActiveEventLoop) {
        if !matches!(hit.action, HitAction::ShellInput) {
            if self.ui.shell_focus {
                self.ui.shell_focus = false;
                self.config.shell = self.ui.shell_buf.trim().to_string();
                self.ui.shell_buf = self.config.shell.clone();
            }
        }
        match hit.action {
            HitAction::NewTab => {
                self.add_tab();
                self.request_redraw();
            }
            HitAction::CloseTab(index) => {
                self.close_tab(index);
                if self.tabs.is_empty() {
                    event_loop.exit();
                }
            }
            HitAction::SelectTab(index) => self.select_tab(index),
            HitAction::SettingsToggle => self.toggle_settings(),
            HitAction::SettingsClose => {
                self.ui.settings_open = false;
                self.ui.settings_scroll = 0.0;
                if self.ui.shell_focus {
                    self.ui.shell_focus = false;
                    self.config.shell = self.ui.shell_buf.trim().to_string();
                    self.ui.shell_buf = self.config.shell.clone();
                }
                self.request_redraw();
            }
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
            HitAction::Theme(id) => {
                if self.presets.themes.contains_key(&id) {
                    self.config.theme = id;
                    self.apply_config();
                    self.schedule_save();
                }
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
            HitAction::CursorStyle(style) => {
                self.config.cursor_style = style;
                self.apply_config();
                self.schedule_save();
            }
            HitAction::CursorBlink => {
                self.config.cursor_blink = !self.config.cursor_blink;
                self.last_input = Instant::now();
                self.schedule_save();
                self.request_redraw();
            }
            HitAction::FontFamily => {
                const FONTS: [&str; 3] = [
                    "JetBrainsMono Nerd Font",
                    "JetBrains Mono",
                    "monospace",
                ];
                let current = self.config.font_family.as_str();
                let next = match FONTS.iter().position(|f| *f == current) {
                    Some(i) => FONTS[(i + 1) % FONTS.len()],
                    None => "JetBrainsMono Nerd Font",
                };
                self.config.font_family = next.to_string();
                self.apply_config();
                self.schedule_save();
            }
            HitAction::ShellInput => {
                if !self.ui.shell_focus {
                    self.ui.shell_buf = self.config.shell.trim().to_string();
                }
                self.ui.shell_focus = true;
                self.request_redraw();
            }
            HitAction::Reset => {
                let mut defaults = Config::defaults(&self.presets);
                defaults.splash_seen = true;
                self.config = defaults;
                self.ui.shell_buf = self.config.shell.clone();
                self.ui.settings_scroll = 0.0;
                self.apply_config();
                self.schedule_save();
            }
        }
        let _ = y;
    }

    fn dismiss_splash(&mut self, now: Instant) {
        if let Some(splash) = &mut self.splash {
            if splash.dismiss_at.is_none() {
                if let Some(alpha) = splash.alpha(now) {
                    splash.dismiss_at = Some(now);
                    splash.alpha_at_dismiss = alpha;
                }
            }
        }
    }

    fn handle_shortcut(&mut self, event: &KeyEvent, event_loop: &dyn ActiveEventLoop) -> bool {
        let mods = self.modifiers;
        let ctrl = mods.control_key();
        let shift = mods.shift_key();
        let alt = mods.alt_key();
        let meta = mods.meta_key();
        let pk = match event.physical_key {
            PhysicalKey::Code(code) => Some(code),
            PhysicalKey::Unidentified(_) => None,
        };

        if ctrl && shift {
            match pk {
                Some(KeyCode::KeyT) => {
                    self.add_tab();
                    self.request_redraw();
                    return true;
                }
                Some(KeyCode::KeyW) => {
                    self.close_tab(self.active);
                    if self.tabs.is_empty() {
                        event_loop.exit();
                    }
                    return true;
                }
                Some(KeyCode::KeyC) => {
                    self.copy_selection();
                    return true;
                }
                Some(KeyCode::KeyV) => {
                    self.paste_into_terminal();
                    return true;
                }
                Some(KeyCode::Equal) | Some(KeyCode::NumpadAdd) => {
                    self.config.font_size = (self.config.font_size + 1.0).clamp(10.0, 22.0).round();
                    self.apply_config();
                    self.schedule_save();
                    return true;
                }
                Some(KeyCode::Minus) | Some(KeyCode::NumpadSubtract) => {
                    self.config.font_size = (self.config.font_size - 1.0).clamp(10.0, 22.0).round();
                    self.apply_config();
                    self.schedule_save();
                    return true;
                }
                _ => {}
            }
        }
        if (ctrl || meta) && !shift && !alt {
            if pk == Some(KeyCode::Comma) {
                self.toggle_settings();
                return true;
            }
        }
        false
    }

    fn commit_shell_buffer(&mut self) {
        self.config.shell = self.ui.shell_buf.trim().to_string();
        self.schedule_save();
    }

    fn handle_shell_key(&mut self, event: &KeyEvent) {
        let mods = self.modifiers;
        match &event.logical_key {
            Key::Named(NamedKey::Escape) | Key::Named(NamedKey::Enter) | Key::Named(NamedKey::Tab) => {
                self.ui.shell_focus = false;
                self.ui.shell_buf = self.config.shell.trim().to_string();
                self.request_redraw();
                return;
            }
            Key::Named(NamedKey::Backspace) => {
                if self.ui.shell_buf.pop().is_some() {
                    self.commit_shell_buffer();
                    self.request_redraw();
                }
                return;
            }
            Key::Named(NamedKey::Delete) => {
                if !self.ui.shell_buf.is_empty() {
                    self.ui.shell_buf.clear();
                    self.commit_shell_buffer();
                    self.request_redraw();
                }
                return;
            }
            _ => {}
        }
        let pk = match event.physical_key {
            PhysicalKey::Code(code) => Some(code),
            PhysicalKey::Unidentified(_) => None,
        };
        if mods.control_key() || mods.meta_key() {
            if mods.control_key() && pk == Some(KeyCode::KeyV) {
                if let Some(text) = self.clipboard_fetch() {
                    let filtered: String = text.chars().filter(|c| !c.is_control()).collect();
                    if !filtered.is_empty() {
                        self.ui.shell_buf.push_str(&filtered);
                        self.commit_shell_buffer();
                        self.request_redraw();
                    }
                }
            } else if mods.control_key() && pk == Some(KeyCode::KeyU) {
                if !self.ui.shell_buf.is_empty() {
                    self.ui.shell_buf.clear();
                    self.commit_shell_buffer();
                    self.request_redraw();
                }
            }
            return;
        }
        let Some(text) = &event.text else {
            return;
        };
        let filtered: String = text.chars().filter(|c| !c.is_control()).collect();
        if !filtered.is_empty() {
            self.ui.shell_buf.push_str(&filtered);
            self.commit_shell_buffer();
            self.request_redraw();
        }
    }

    fn handle_key(&mut self, event: KeyEvent, event_loop: &dyn ActiveEventLoop) {
        if event.state == ElementState::Pressed && self.splash.is_some() {
            self.dismiss_splash(Instant::now());
            return;
        }
        if self.ui.shell_focus {
            if event.state == ElementState::Pressed {
                self.handle_shell_key(&event);
            }
            return;
        }
        if event.state == ElementState::Pressed && self.handle_shortcut(&event, event_loop) {
            return;
        }
        let kitty_flags = match self.tabs.get(self.active) {
            Some(tab) => tab.terminal.kitty_keyboard_flags(),
            None => return,
        };
        let kitty_active = kitty_flags != 0;
        if event.state == ElementState::Released && (kitty_flags & KITTY_KB_REPORT_EVENTS) == 0 {
            return;
        }
        let input = build_key_input(&event, self.modifiers, kitty_active);
        let bytes = {
            let Some(tab) = self.tabs.get(self.active) else {
                return;
            };
            if !kitty_active
                && input.code == KITTY_KEY_TAB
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
        if self.splash.is_some() {
            self.dismiss_splash(Instant::now());
            return;
        }
        if self.ui.shell_focus {
            let filtered: String = text.chars().filter(|c| !c.is_control()).collect();
            if !filtered.is_empty() {
                self.ui.shell_buf.push_str(&filtered);
                self.commit_shell_buffer();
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
        self.ui
            .term_rect
            .is_some_and(|rect| rect.contains(x, y))
            && self.ui.grid.is_some_and(|grid| grid.clip.contains(x, y))
    }

    fn handle_pointer_button(
        &mut self,
        state: ElementState,
        position: PhysicalPosition<f64>,
        source: ButtonSource,
        event_loop: &dyn ActiveEventLoop,
    ) {
        let x = position.x as f32;
        let y = position.y as f32;
        let now = Instant::now();
        let button = source.mouse_button();

        if state == ElementState::Pressed && self.splash.is_some() {
            self.dismiss_splash(now);
            return;
        }

        match state {
            ElementState::Pressed => {
                if let Some(hit) = self.ui.hit_at(x, y).cloned() {
                    self.handle_hit(hit, x, y, event_loop);
                    return;
                }
                if self.ui.settings_open && self.ui.shell_focus {
                    self.ui.shell_focus = false;
                }
                if self.ui.topbar_rect.is_some_and(|rect| rect.contains(x, y)) {
                    self.ui.shell_focus = false;
                    let double = self
                        .last_topbar_click
                        .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_millis(400));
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
                if self.pointer_in_terminal(x, y) {
                    self.last_input = now;
                    self.ui.shell_focus = false;
                    let mouse_mode = self.tabs.get(self.active).map(|tab| tab.terminal.mouse_mode);
                    let bypass = self.modifiers.shift_key();
                    if let (Some(mode), Some((col, row))) = (mouse_mode, self.mouse_report_cell(x, y)) {
                        if mode != MouseMode::Off && !bypass {
                            if let Some(button_code) = mouse_button_code(button) {
                                self.mouse_button_down = Some(button_code);
                                self.send_mouse_report(button_code, MouseReport::Press, col, row);
                            }
                            let _ = &mode;
                            return;
                        }
                    }
                    if let Some((row, col)) = self.grid_cell(x, y) {
                        if let Some(tab) = self.tabs.get_mut(self.active) {
                            tab.selection = Some(Selection {
                                anchor: (row, col),
                                head: (row, col),
                            });
                        }
                        self.selection_drag = true;
                        self.request_redraw();
                    }
                }
            }
            ElementState::Released => {
                if self.ui.drag_slider.take().is_some() {
                    self.request_redraw();
                }
                if self.selection_drag && button == Some(MouseButton::Left) {
                    self.selection_drag = false;
                    let empty = self.tabs.get(self.active).is_some_and(|tab| {
                        tab.selection
                            .is_some_and(|sel| sel.anchor == sel.head)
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
                        if let Some((col, row)) = self.mouse_report_cell(x, y) {
                            self.send_mouse_report(button_code, MouseReport::Release, col, row);
                        }
                    }
                }
            }
        }
    }

    fn handle_pointer_moved(&mut self, x: f32, y: f32) {
        let old_hover = self.ui.hover;
        self.ui.hover = Some((x, y));
        let mut redraw = old_hover != Some((x, y));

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
            if let Some((row, col)) = self.grid_cell(x, y) {
                if let Some(tab) = self.tabs.get_mut(self.active) {
                    if let Some(selection) = &mut tab.selection {
                        if selection.head != (row, col) {
                            selection.head = (row, col);
                            redraw = true;
                        }
                    }
                }
            }
        }

        let mouse_mode = self.tabs.get(self.active).map(|tab| tab.terminal.mouse_mode);
        let bypass = self.modifiers.shift_key();
        if let (Some(mode), Some((col, row))) = (mouse_mode, self.mouse_report_cell(x, y)) {
            if mode != MouseMode::Off && !bypass {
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

    fn handle_wheel(&mut self, delta: MouseScrollDelta, x: f32, y: f32) {
        if self.splash.is_some() {
            return;
        }
        if self.ui.settings_open {
            if let Some(panel) = self.ui.panel_rect {
                if panel.contains(x, y) {
                    let dy = wheel_lines(delta);
                    if dy != 0.0 {
                        let next = (self.ui.settings_scroll - dy * 34.0 * self.ui_scale())
                            .clamp(0.0, self.ui.max_settings_scroll);
                        if (next - self.ui.settings_scroll).abs() > 0.01 {
                            self.ui.settings_scroll = next;
                            self.request_redraw();
                        }
                    }
                    return;
                }
            }
        }
        if !self.pointer_in_terminal(x, y) {
            return;
        }
        let lines = wheel_lines(delta);
        if lines == 0.0 {
            return;
        }
        let mouse_mode = self.tabs.get(self.active).map(|tab| tab.terminal.mouse_mode);
        if mouse_mode.is_some_and(|mode| mode != MouseMode::Off) && !self.modifiers.shift_key() {
            if let Some((col, row)) = self.mouse_report_cell(x, y) {
                let button = if lines > 0.0 { 64 } else { 65 };
                self.send_mouse_report(button, MouseReport::Press, col, row);
            }
            return;
        }
        let scale = self.ui_scale();
        if let Some(tab) = self.tabs.get_mut(self.active) {
            if tab.terminal.alt_active() {
                return;
            }
            let max_scroll = tab.terminal.max_scroll_offset();
            let delta_px = lines * 3.0 * scale;
            let current = tab.terminal.scroll_offset as f32;
            let next = (current + delta_px).round().clamp(0.0, max_scroll as f32) as usize;
            if next != tab.terminal.scroll_offset {
                tab.terminal.scroll_offset = next;
                self.last_input = Instant::now();
                self.request_redraw();
            }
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
        let size = window.surface_size();
        if size.width == 0 || size.height == 0 || self.gpu.is_none() || self.renderer.is_none() {
            return;
        }
        {
            let gpu = self.gpu.as_mut().unwrap();
            if gpu.config.width != size.width || gpu.config.height != size.height {
                let (cfg, transparent) = configure_surface(
                    &gpu.surface,
                    &gpu.adapter,
                    &gpu.device,
                    size.width,
                    size.height,
                );
                gpu.config = cfg;
                gpu.transparent = transparent;
            }
        }
        let scale = window.scale_factor() as f32;
        let now = Instant::now();
        if self.splash.is_some() && self.splash.as_ref().unwrap().alpha(now).is_none() {
            self.splash = None;
        }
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
            )
        };
        self.last_cols = layout.cols;
        self.last_rows = layout.rows;
        self.sync_terminal_size(layout.cols, layout.rows);

        let blink_on = self.blink_on(now);
        self.last_drawn_blink_phase = blink_on;

        let splash_info = self.splash.as_ref().and_then(|splash| {
            splash.alpha(now).map(|alpha| {
                let size = 112.0 * scale;
                let cx = layout.width * 0.5;
                let cy = layout.height * 0.5 - 56.0 * scale;
                SplashInfo {
                    logo: Rect::new(cx - size * 0.5, cy - size * 0.5, size, size),
                    alpha,
                }
            })
        });

        self.scene.clear();
        let tabs_info: Vec<TabInfo> = self
            .tabs
            .iter()
            .map(|tab| TabInfo {
                title: tab.title.as_str(),
                cwd: tab.cwd.as_str(),
            })
            .collect();
        let theme_ref = self
            .presets
            .themes
            .get(&self.config.theme)
            .or_else(|| self.presets.themes.get(&self.presets.defaults.theme));
        let Some(theme_ref) = theme_ref else {
            return;
        };
        let active_term = self.tabs.get(self.active).map(|tab| &tab.terminal);
        let selection = self.tabs.get(self.active).and_then(|tab| tab.selection);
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
                self.active,
                active_term,
                selection,
                blink_on,
                splash_info,
            );
            builder.build();
        }

        let mut images: Vec<(u32, &Image)> = self.logos.iter().map(|img| (img.id, img)).collect();
        if let Some(tab) = self.tabs.get(self.active) {
            for (id, img) in &tab.terminal.graphics.images {
                images.push((*id, img));
            }
        }
        let bg = theme_rgb(&theme_ref.background);
        let background = [
            bg[0] as f32 / 255.0,
            bg[1] as f32 / 255.0,
            bg[2] as f32 / 255.0,
        ];
        let opacity = self.config.opacity;
        let corner_radius = 12.0 * scale;

        let gpu = self.gpu.as_mut().unwrap();
        let renderer = self.renderer.as_mut().unwrap();
        let frame = match gpu.surface.get_current_texture() {
            wgpu::CurrentSurfaceTexture::Success(frame)
            | wgpu::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => {
                let (cfg, transparent) = configure_surface(
                    &gpu.surface,
                    &gpu.adapter,
                    &gpu.device,
                    gpu.config.width.max(1),
                    gpu.config.height.max(1),
                );
                gpu.config = cfg;
                gpu.transparent = transparent;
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
        self.flush_save();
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
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_with_display_handle(Box::new(
            display_handle,
        )));
        let surface = match instance.create_surface(Arc::clone(&window)) {
            Ok(surface) => surface,
            Err(err) => {
                eprintln!("darky: could not create surface: {err}");
                event_loop.exit();
                return;
            }
        };
        let adapter = match pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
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
        let (device, queue) = match pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("darky device"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default(),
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
        let (config, transparent) =
            configure_surface(&surface, &adapter, &device, size.width.max(1), size.height.max(1));
        let mut renderer = Renderer::new(&device, &queue, config.format);
        renderer.mono_family = effective_mono(&self.config);
        renderer.ui_family = "DejaVu Sans".to_string();

        self.window_id = Some(window_id);
        self.window = Some(window);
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
        if self.tabs.is_empty() {
            self.add_tab();
        }
        self.next_cwd_poll = Instant::now() + Duration::from_millis(450);
        self.request_redraw();
    }

    fn proxy_wake_up(&mut self, _event_loop: &dyn ActiveEventLoop) {
        self.drain_pty_events();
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
                } else if self
                    .tabs
                    .get(self.active)
                    .is_some_and(|tab| tab.terminal.focus_reporting)
                {
                    self.send_active(b"\x1b[O");
                }
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.modifiers = modifiers.state();
                self.ui.ctrl_down = self.modifiers.control_key();
            }
            WindowEvent::KeyboardInput { event, .. } => self.handle_key(event, event_loop),
            WindowEvent::Ime(Ime::Commit(text)) => self.handle_ime_commit(&text),
            WindowEvent::Ime(_) => {}
            WindowEvent::PointerMoved { position, .. } => {
                self.handle_pointer_moved(position.x as f32, position.y as f32);
            }
            WindowEvent::PointerEntered { position, .. } => {
                self.handle_pointer_moved(position.x as f32, position.y as f32);
            }
            WindowEvent::PointerLeft { .. } => {
                if self.ui.hover.take().is_some() {
                    self.request_redraw();
                }
                self.selection_drag = false;
            }
            WindowEvent::PointerButton {
                state,
                position,
                button,
                ..
            } => self.handle_pointer_button(state, position, button, event_loop),
            WindowEvent::MouseWheel { delta, .. } => {
                let (x, y) = self.ui.hover.unwrap_or((0.0, 0.0));
                self.handle_wheel(delta, x, y);
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &dyn ActiveEventLoop) {
        let now = Instant::now();
        let mut wake = now + Duration::from_secs(2);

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

        if self.splash.is_some() {
            if self.splash.as_ref().unwrap().alpha(now).is_none() {
                self.splash = None;
                self.request_redraw();
            } else {
                self.request_redraw();
                wake = wake.min(now + Duration::from_millis(16));
            }
        }

        if self.config.cursor_blink && !self.tabs.is_empty() {
            let phase = self.blink_on(now);
            if phase != self.last_drawn_blink_phase {
                self.request_redraw();
            }
            let elapsed = now.saturating_duration_since(self.last_input).as_millis() as u64;
            let next_ms = (elapsed / 530 + 1) * 530;
            wake = wake.min(self.last_input + Duration::from_millis(next_ms));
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
            let suffix = if kind == MouseReport::Release { 'm' } else { 'M' };
            Some(format!("\x1b[<{cb};{x};{y}{suffix}").into_bytes())
        }
        MouseEncoding::Urxvt => {
            let value = 32 + cb as u32;
            Some(format!("\x1b[{value};{x};{y}M").into_bytes())
        }
        MouseEncoding::X10 => {
            let mut out = vec![0x1b, b'[', b'M'];
            out.push(32u8.saturating_add(cb).min(255));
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

fn numpad_kitty_code(code: KeyCode) -> Option<u32> {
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

fn named_to_kitty(key: NamedKey) -> Option<u32> {
    Some(match key {
        NamedKey::Escape => KITTY_KEY_ESCAPE,
        NamedKey::Enter => KITTY_KEY_ENTER,
        NamedKey::Tab => KITTY_KEY_TAB,
        NamedKey::Backspace => KITTY_KEY_BACKSPACE,
        NamedKey::Insert => KITTY_KEY_INSERT,
        NamedKey::Delete => KITTY_KEY_DELETE,
        NamedKey::ArrowLeft => KITTY_KEY_LEFT,
        NamedKey::ArrowRight => KITTY_KEY_RIGHT,
        NamedKey::ArrowUp => KITTY_KEY_UP,
        NamedKey::ArrowDown => KITTY_KEY_DOWN,
        NamedKey::PageUp => KITTY_KEY_PAGE_UP,
        NamedKey::PageDown => KITTY_KEY_PAGE_DOWN,
        NamedKey::Home => KITTY_KEY_HOME,
        NamedKey::End => KITTY_KEY_END,
        NamedKey::F1 => KITTY_KEY_F1,
        NamedKey::F2 => KITTY_KEY_F1 + 1,
        NamedKey::F3 => KITTY_KEY_F1 + 2,
        NamedKey::F4 => KITTY_KEY_F1 + 3,
        NamedKey::F5 => KITTY_KEY_F1 + 4,
        NamedKey::F6 => KITTY_KEY_F1 + 5,
        NamedKey::F7 => KITTY_KEY_F1 + 6,
        NamedKey::F8 => KITTY_KEY_F1 + 7,
        NamedKey::F9 => KITTY_KEY_F1 + 8,
        NamedKey::F10 => KITTY_KEY_F1 + 9,
        NamedKey::F11 => KITTY_KEY_F1 + 10,
        NamedKey::F12 => KITTY_KEY_F1 + 11,
        NamedKey::F13 => KITTY_KEY_F1 + 12,
        NamedKey::F14 => KITTY_KEY_F1 + 13,
        NamedKey::F15 => KITTY_KEY_F1 + 14,
        NamedKey::F16 => KITTY_KEY_F1 + 15,
        NamedKey::F17 => KITTY_KEY_F1 + 16,
        NamedKey::F18 => KITTY_KEY_F1 + 17,
        NamedKey::F19 => KITTY_KEY_F1 + 18,
        NamedKey::F20 => KITTY_KEY_F1 + 19,
        NamedKey::F21 => KITTY_KEY_F1 + 20,
        NamedKey::F22 => KITTY_KEY_F1 + 21,
        NamedKey::F23 => KITTY_KEY_F1 + 22,
        NamedKey::F24 => KITTY_KEY_F1 + 23,
        NamedKey::F25 => KITTY_KEY_F1 + 24,
        NamedKey::F26 => KITTY_KEY_F1 + 25,
        NamedKey::F27 => KITTY_KEY_F1 + 26,
        NamedKey::F28 => KITTY_KEY_F1 + 27,
        NamedKey::F29 => KITTY_KEY_F1 + 28,
        NamedKey::F30 => KITTY_KEY_F1 + 29,
        NamedKey::F31 => KITTY_KEY_F1 + 30,
        NamedKey::F32 => KITTY_KEY_F1 + 31,
        NamedKey::F33 => KITTY_KEY_F1 + 32,
        NamedKey::F34 => KITTY_KEY_F1 + 33,
        NamedKey::F35 => KITTY_KEY_F1 + 34,
        _ => return None,
    })
}

fn build_key_input(event: &KeyEvent, mods: ModifiersState, kitty_active: bool) -> KeyInput {
    let shift = mods.shift_key();
    let ctrl = mods.control_key();
    let alt = mods.alt_key();
    let meta = mods.meta_key();
    let mut kitty_mods = 0u8;
    if shift {
        kitty_mods |= KITTY_MOD_SHIFT;
    }
    if alt {
        kitty_mods |= KITTY_MOD_ALT;
    }
    if ctrl {
        kitty_mods |= KITTY_MOD_CTRL;
    }
    if meta {
        kitty_mods |= KITTY_MOD_SUPER;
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
        _ => None,
    };
    let event_text = event.text.as_ref().map(|s| s.to_string());

    let mut code = None;
    let mut shifted = None;
    let mut base_layout = None;

    if kitty_active && keypad {
        if let Some(kp) = pk.and_then(numpad_kitty_code) {
            code = Some(kp);
        }
    }
    if code.is_none() {
        if let Some(ch) = unmod_char {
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
        } else if let Some(named_code) = logical_named.and_then(named_to_kitty) {
            code = Some(named_code);
        } else if let Some(ch) = event_text.as_ref().and_then(|t| t.chars().next()) {
            if !ch.is_control() {
                code = Some(ch as u32);
            }
        }
    }
    let code = code.unwrap_or(0);

    let text = if kitty_active {
        if !ctrl && !meta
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
        if ctrl {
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

    let _ = KITTY_KB_ASSOCIATED_TEXT;
    KeyInput {
        code,
        shifted,
        base_layout,
        text,
        mods: kitty_mods,
        event_type,
        keypad,
    }
}

fn main() {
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

// Keep imports used by the drawing layer available to this module's helpers.
#[allow(dead_code)]
fn unused_markers() {
    let _ = (FontFamily::Mono, ImageDraw {
        image_id: 0,
        x: 0.0,
        y: 0.0,
        w: 0.0,
        h: 0.0,
        uv: [0.0; 4],
        alpha: 0.0,
    }, rgba("#000000", 0.0), Color::Default, ThemeDef {
        name: String::new(),
        light: false,
        background: String::new(),
        foreground: String::new(),
        cursor: String::new(),
        selection_background: String::new(),
        selection_foreground: String::new(),
        accent: String::new(),
        secondary: String::new(),
        palette: Vec::new(),
    });
}
