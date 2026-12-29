//! Native terminal emulator: VT parser state, extended keyboard / inline graphics
//! protocols, scrollback, SGR, cursor and screen modes.

use crate::color::{Cell, Color, Pen, Rgb, UnderlineStyle};
use crate::grid::{Line, SavedCursor, Screen, Scrollback};
use crate::inline_graphics::InlineGraphics;
use crate::parser::Parser;
use unicode_width::UnicodeWidthChar;

const MAX_HYPERLINK_URI: usize = 8 * 1024;
const MAX_HYPERLINK_ID: usize = 256;
const MAX_HYPERLINKS: usize = 4096;
const MAX_TITLE_CHARS: usize = 256;
const MAX_REPEAT: usize = 4096;

pub const KEY_MOD_SHIFT: u8 = 0x01;
pub const KEY_MOD_ALT: u8 = 0x02;
pub const KEY_MOD_CTRL: u8 = 0x04;
pub const KEY_MOD_SUPER: u8 = 0x08;
pub const KEY_MOD_HYPER: u8 = 0x10;
pub const KEY_MOD_META: u8 = 0x20;
pub const KEY_MOD_CAPS_LOCK: u8 = 0x40;
pub const KEY_MOD_NUM_LOCK: u8 = 0x80;

pub const KB_DISAMBIGUATE: u8 = 0x01;
pub const KB_REPORT_EVENTS: u8 = 0x02;
pub const KB_ALTERNATE_KEYS: u8 = 0x04;
pub const KB_ALL_KEYS: u8 = 0x08;
pub const KB_ASSOCIATED_TEXT: u8 = 0x10;

pub const KEY_ESCAPE: u32 = 27;
pub const KEY_ENTER: u32 = 13;
pub const KEY_TAB: u32 = 9;
pub const KEY_BACKSPACE: u32 = 127;
pub const KEY_INSERT: u32 = 57348;
pub const KEY_DELETE: u32 = 57349;
pub const KEY_LEFT: u32 = 57417;
pub const KEY_RIGHT: u32 = 57418;
pub const KEY_UP: u32 = 57419;
pub const KEY_DOWN: u32 = 57420;
pub const KEY_PAGE_UP: u32 = 57421;
pub const KEY_PAGE_DOWN: u32 = 57422;
pub const KEY_HOME: u32 = 57423;
pub const KEY_END: u32 = 57424;
pub const KEY_F1: u32 = 57364;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyEventType {
    #[default]
    Press,
    Repeat,
    Release,
}

#[derive(Clone, Debug, Default)]
pub struct KeyInput {
    pub code: u32,
    pub shifted: Option<u32>,
    pub base_layout: Option<u32>,
    pub text: Option<String>,
    pub mods: u8,
    pub event_type: KeyEventType,
    pub keypad: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseMode {
    Off,
    Click,
    Drag,
    Move,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseEncoding {
    X10,
    Utf8,
    Sgr,
    Urxvt,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorShape {
    Block,
    Bar,
    Underline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalEvent {
    Bell,
    ClipboardStore,
    Title,
    Cwd,
}

#[derive(Clone, Debug, Default)]
struct KeyboardProtocolState {
    flags: u8,
    stack: Vec<u8>,
}

pub struct Terminal {
    pub cols: usize,
    pub rows: usize,
    primary: Screen,
    alt: Screen,
    alt_active: bool,
    scrollback: Scrollback,
    pub scroll_offset: usize,
    /// Primary-screen scroll offset saved while the alternate screen is active.
    saved_scroll_offset: usize,
    /// Total lines ever pushed to the scrollback (used to pin the viewport
    /// and inline graphics placements while output keeps arriving).
    pub scrolled_lines: u64,
    /// Incremented whenever `CSI 3 J` clears saved scrollback so the UI can
    /// invalidate absolute-row state such as selections.
    pub scrollback_clears: u64,
    /// Pixel size of one cell and of the text area, set by the UI.
    pub cell_px: (u32, u32),
    pub screen_px: (u32, u32),
    parser: Parser,
    pub title: String,
    pub cwd: Option<String>,
    pub hyperlinks: std::collections::HashMap<u32, String>,
    /// Client-supplied OSC 8 `id=` strings mapped to internal hyperlink ids.
    hyperlink_ids: std::collections::HashMap<String, u32>,
    next_hyperlink: u32,
    next_hyperlink_prune: usize,
    current_hyperlink: Option<u32>,
    pub responses: Vec<u8>,
    pub clipboard_requests: Vec<Vec<u8>>,
    pub bell_pending: bool,
    pub dirty: bool,
    pub dirty_rows: Vec<bool>,
    pub synchronized_output: bool,
    pub auto_wrap: bool,
    pub insert_mode: bool,
    pub newline_mode: bool,
    pub cursor_visible: bool,
    pub cursor_blink: bool,
    pub cursor_shape: CursorShape,
    /// Shape configured by the user; `CSI 0 q` returns to this one.
    pub default_cursor_shape: CursorShape,
    /// Blink state `CSI 0 q` and resets return to (user config / `CSI ?12`).
    pub default_cursor_blink: bool,
    pub app_cursor_keys: bool,
    pub app_keypad: bool,
    pub bracketed_paste: bool,
    pub focus_reporting: bool,
    pub mouse_mode: MouseMode,
    pub mouse_encoding: MouseEncoding,
    keyboard_protocol: KeyboardProtocolState,
    pub graphics: InlineGraphics,
    pub default_fg: Rgb,
    pub default_bg: Rgb,
    pub cursor_color: Rgb,
    base_palette: [Rgb; 256],
    palette: [Rgb; 256],
    base_fg: Rgb,
    base_bg: Rgb,
    base_cursor: Rgb,
    /// OSC 10/11/12 overrides, stored separately from the swapped defaults
    /// so DECSCNM (reverse video) can be toggled without losing them.
    fg_override: Option<Rgb>,
    bg_override: Option<Rgb>,
    cursor_override: Option<Rgb>,
    reverse_video: bool,
    tab_stops: Vec<bool>,
    last_printed: Option<char>,
    pub light_theme: bool,
    /// OSC 133 markers as absolute lines (scrollback + screen).
    pub prompt_markers: Vec<u64>,
    /// All OSC 133 marks (A prompt, B command, C output, D finished) with
    /// their absolute line, used for prompt navigation and output selection.
    shell_marks: Vec<(char, u64)>,
    pub key_stack: Vec<Vec<u8>>,
    /// DECSLRM state: left margin (inclusive) and right margin (exclusive).
    slrm_enabled: bool,
    left_margin: usize,
    right_margin: usize,
}

const DEFAULT_FG: Rgb = [243, 247, 253];
const DEFAULT_BG: Rgb = [21, 28, 36];
const DEFAULT_CURSOR: Rgb = [148, 185, 248];

impl Terminal {
    pub fn new(cols: usize, rows: usize, scrollback_limit: usize) -> Self {
        let cols = cols.max(1);
        let rows = rows.max(1);
        let pen = Pen::default();
        let palette = default_palette();
        let mut screen = Screen::new(cols, rows, &pen);
        screen.pen.hyperlink = None;
        Self {
            cols,
            rows,
            primary: screen.clone(),
            alt: Screen::new(cols, rows, &pen),
            alt_active: false,
            scrollback: Scrollback::new(scrollback_limit),
            scroll_offset: 0,
            saved_scroll_offset: 0,
            scrolled_lines: 0,
            scrollback_clears: 0,
            cell_px: (0, 0),
            screen_px: (0, 0),
            parser: Parser::default(),
            title: String::new(),
            cwd: None,
            hyperlinks: Default::default(),
            hyperlink_ids: Default::default(),
            next_hyperlink: 1,
            next_hyperlink_prune: MAX_HYPERLINKS,
            current_hyperlink: None,
            responses: Vec::new(),
            clipboard_requests: Vec::new(),
            bell_pending: false,
            dirty: true,
            dirty_rows: vec![true; rows],
            synchronized_output: false,
            auto_wrap: true,
            insert_mode: false,
            newline_mode: false,
            cursor_visible: true,
            cursor_blink: true,
            cursor_shape: CursorShape::Block,
            default_cursor_shape: CursorShape::Block,
            default_cursor_blink: true,
            app_cursor_keys: false,
            app_keypad: false,
            bracketed_paste: false,
            focus_reporting: false,
            mouse_mode: MouseMode::Off,
            mouse_encoding: MouseEncoding::X10,
            keyboard_protocol: KeyboardProtocolState::default(),
            graphics: InlineGraphics::new(),
            default_fg: DEFAULT_FG,
            default_bg: DEFAULT_BG,
            cursor_color: DEFAULT_CURSOR,
            base_palette: palette,
            palette,
            base_fg: DEFAULT_FG,
            base_bg: DEFAULT_BG,
            base_cursor: DEFAULT_CURSOR,
            fg_override: None,
            bg_override: None,
            cursor_override: None,
            reverse_video: false,
            tab_stops: (0..cols).map(|i| i % 8 == 0).collect(),
            last_printed: None,
            light_theme: false,
            prompt_markers: Vec::new(),
            shell_marks: Vec::new(),
            key_stack: Vec::new(),
            slrm_enabled: false,
            left_margin: 0,
            right_margin: cols,
        }
    }

    /// Append bytes to the reply queue, capping total buffered output so
    /// query floods from untrusted output cannot grow memory without bound.
    fn push_response(&mut self, bytes: &[u8]) {
        const MAX_RESPONSES: usize = 64 * 1024;
        let remaining = MAX_RESPONSES.saturating_sub(self.responses.len());
        if bytes.len() <= remaining {
            self.responses.extend_from_slice(bytes);
        }
    }

    pub fn feed(&mut self, bytes: &[u8]) {
        let mut parser = std::mem::take(&mut self.parser);
        parser.advance(self, bytes);
        self.parser = parser;
        if !self.responses.is_empty() || !self.graphics.responses.is_empty() {
            self.dirty = true;
        }
    }

    pub fn resize(&mut self, cols: usize, rows: usize) {
        let cols = cols.max(1);
        let rows = rows.max(1);
        if cols == self.cols && rows == self.rows {
            return;
        }
        // Newly exposed cells are always blank defaults, never a copy of the
        // active pen (which would paint bold/colours/hyperlinks onto them).
        let pen = Pen::default();
        let old_rows = self.rows;
        let old_scrolled = self.scrolled_lines;
        // Keep the primary screen's rows and scrollback consistent even while
        // the alternate screen is active; otherwise resizing in an alt-screen
        // app silently loses primary lines or fails to pull history back.
        if rows < old_rows {
            let mut excess = old_rows - rows;
            // Blank lines below the cursor go first.
            while excess > 0
                && self.primary.lines.len() > self.primary.cursor_y + 1
                && self.primary.lines.last().is_some_and(line_is_blank)
            {
                self.primary.lines.pop();
                excess -= 1;
            }
            // The rest scrolls off the top into the scrollback.
            for _ in 0..excess {
                if self.primary.lines.len() <= 1 {
                    break;
                }
                let line = self.primary.lines.remove(0);
                self.scrollback.push(line);
                self.scrolled_lines += 1;
                self.primary.cursor_y = self.primary.cursor_y.saturating_sub(1);
                if let Some(saved) = &mut self.primary.saved_cursor {
                    saved.y = saved.y.saturating_sub(1);
                }
            }
        } else if rows > old_rows {
            // Pull history back so the prompt stays at the bottom.
            for _ in 0..(rows - old_rows) {
                let Some(mut line) = self.scrollback.lines.pop_back() else {
                    break;
                };
                line.resize(cols, &pen);
                self.primary.lines.insert(0, line);
                self.primary.cursor_y += 1;
                if let Some(saved) = &mut self.primary.saved_cursor {
                    saved.y = saved.y.saturating_add(1);
                }
                self.scrolled_lines = self.scrolled_lines.saturating_sub(1);
            }
        }
        self.cols = cols;
        self.rows = rows;
        self.left_margin = 0;
        self.right_margin = cols;
        for line in &mut self.scrollback.lines {
            // Keep history lines trimmed to their content: expanding every
            // scrollback row to `cols` would multiply memory by the window
            // width on every grow, and deltas far outside the terminal width
            // must not produce wide allocations. Shrinking still clamps the
            // existing content so nothing draws beyond the grid.
            if line.cells.len() > cols {
                line.resize(cols, &pen);
            }
            while line.cells.last() == Some(&Cell::default()) {
                line.cells.pop();
            }
        }
        self.primary.resize(cols, rows, &pen);
        self.alt.resize(cols, rows, &pen);
        // Alternate-screen placements use page-relative anchors expressed as
        // `scrolled_lines + row`; keep them on the same visual row when the
        // resize pushed primary lines into or pulled them out of history.
        let delta = self.scrolled_lines as i64 - old_scrolled as i64;
        if delta != 0 {
            for placement in &mut self.graphics.placements {
                if placement.alt_screen {
                    placement.abs_row = if delta > 0 {
                        placement.abs_row.saturating_add(delta as u64)
                    } else {
                        placement.abs_row.saturating_sub((-delta) as u64)
                    };
                }
            }
        }
        self.prune_history_metadata();
        self.tab_stops = (0..cols).map(|i| i % 8 == 0).collect();
        self.dirty_rows = vec![true; rows];
        self.dirty = true;
        self.scroll_offset = self.scroll_offset.min(self.scrollback.len());
    }

    /// Drop metadata anchored to history lines that have been trimmed out of
    /// the scrollback. Alternate-screen placements are page-relative and are
    /// kept until their screen is left.
    fn prune_history_metadata(&mut self) {
        let oldest = self
            .scrolled_lines
            .saturating_sub(self.scrollback.len() as u64);
        self.graphics
            .placements
            .retain(|p| p.alt_screen || p.abs_row >= oldest);
        self.prompt_markers.retain(|&m| m >= oldest);
        self.shell_marks.retain(|(_, m)| *m >= oldest);
    }

    pub fn lines(&self) -> &[Line] {
        &self.active_screen().lines
    }

    pub fn alt_active(&self) -> bool {
        self.alt_active
    }

    pub fn scrollback_len(&self) -> usize {
        self.scrollback.len()
    }

    /// All lines with their absolute numbering, oldest first.
    pub fn searchable_lines(&self) -> Vec<(u64, &Line)> {
        if self.alt_active {
            return self
                .alt
                .lines
                .iter()
                .enumerate()
                .map(|(i, line)| (self.scrolled_lines + i as u64, line))
                .collect();
        }
        let oldest = self
            .scrolled_lines
            .saturating_sub(self.scrollback.len() as u64);
        let mut out = Vec::with_capacity(self.scrollback.len() + self.primary.lines.len());
        for (i, line) in self.scrollback.lines.iter().enumerate() {
            out.push((oldest + i as u64, line));
        }
        for (i, line) in self.primary.lines.iter().enumerate() {
            out.push((self.scrolled_lines + i as u64, line));
        }
        out
    }

    /// Shell integration marks as `(kind, absolute_line)` ordered by line.
    pub fn shell_marks(&self) -> &[(char, u64)] {
        &self.shell_marks
    }

    /// Convert a viewport row (0 = top of the visible area) to an absolute
    /// history row based on `scrolled_lines` that survives scrollback trimming
    /// and new output.
    pub fn absolute_row(&self, view_row: usize) -> usize {
        let top = self
            .scrolled_lines
            .saturating_sub(self.scroll_offset as u64)
            .min(usize::MAX as u64) as usize;
        top.saturating_add(view_row)
    }

    /// Convert an absolute row back to a viewport row, if it is visible.
    pub fn viewport_row(&self, absolute: usize) -> Option<usize> {
        let top = self
            .scrolled_lines
            .saturating_sub(self.scroll_offset as u64);
        let absolute = absolute as u64;
        absolute
            .checked_sub(top)
            .filter(|row| *row < self.rows as u64)
            .map(|row| row as usize)
    }

    /// Look up a line directly by its absolute history row (scrollback +
    /// active screen), independent of the current scroll offset.
    pub fn absolute_line(&self, absolute: usize) -> Option<&Line> {
        let absolute = absolute as u64;
        if self.alt_active {
            let index = absolute.checked_sub(self.scrolled_lines)?;
            return self.alt.lines.get(index as usize);
        }
        let oldest = self
            .scrolled_lines
            .saturating_sub(self.scrollback.len() as u64);
        if absolute < oldest {
            return None;
        }
        if absolute < self.scrolled_lines {
            let index = absolute.checked_sub(oldest)? as usize;
            return self.scrollback.lines.get(index);
        }
        let index = absolute.checked_sub(self.scrolled_lines)? as usize;
        self.primary.lines.get(index)
    }

    /// Return a line from the combined scrollback + active screen. `row` is
    /// 0-based from the top of the visible viewport.
    pub fn view_line(&self, row: usize, offset: usize) -> Option<&Line> {
        if self.alt_active {
            return self.alt.lines.get(row);
        }
        let history = self.scrollback.len();
        let start = history.saturating_sub(offset);
        let index = start + row;
        if index < history {
            self.scrollback.lines.get(index)
        } else {
            self.primary.lines.get(index - history)
        }
    }

    pub fn max_scroll_offset(&self) -> usize {
        if self.alt_active {
            0
        } else {
            self.scrollback.len()
        }
    }

    pub fn cursor_position(&self) -> (usize, usize) {
        let s = self.active_screen();
        (s.cursor_x, s.cursor_y)
    }

    pub fn cursor(&self) -> (usize, usize) {
        self.cursor_position()
    }

    pub fn cursor_pen(&self) -> Pen {
        let mut p = self.active_screen().pen;
        p.hyperlink = None;
        p
    }

    pub fn active_pen(&self) -> Pen {
        self.active_screen().pen
    }

    pub fn screen_lines(&self) -> &[Line] {
        &self.active_screen().lines
    }

    pub fn is_alt_screen(&self) -> bool {
        self.alt_active
    }

    pub fn keyboard_protocol_flags(&self) -> u8 {
        self.keyboard_protocol.flags
    }

    pub fn take_responses(&mut self) -> Vec<u8> {
        let mut out = std::mem::take(&mut self.responses);
        for r in self.graphics.responses.drain(..) {
            out.extend_from_slice(&r);
        }
        out
    }

    pub fn take_clipboard_requests(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.clipboard_requests)
    }

    pub fn take_bell(&mut self) -> bool {
        std::mem::take(&mut self.bell_pending)
    }

    pub fn clear_dirty(&mut self) {
        self.dirty = false;
        self.dirty_rows.fill(false);
    }

    pub fn drain_input(&mut self) -> Vec<u8> {
        self.take_responses()
    }

    /// Install the app theme's base colours, replacing any OSC 10/11/12 or
    /// palette overrides set by running programs.
    pub fn set_theme_colors(
        &mut self,
        fg: Rgb,
        bg: Rgb,
        cursor: Rgb,
        palette16: [Rgb; 16],
        light: bool,
    ) {
        self.base_fg = fg;
        self.base_bg = bg;
        self.base_cursor = cursor;
        self.light_theme = light;
        self.fg_override = None;
        self.bg_override = None;
        self.cursor_override = None;
        self.base_palette = default_palette();
        for (i, rgb) in palette16.into_iter().enumerate() {
            self.base_palette[i] = rgb;
        }
        self.palette = self.base_palette;
        self.apply_default_colors();
    }

    /// Recompute effective default colours from base theme colours, OSC
    /// overrides and the DECSCNM reverse-video flag.
    fn apply_default_colors(&mut self) {
        let fg = self.fg_override.unwrap_or(self.base_fg);
        let bg = self.bg_override.unwrap_or(self.base_bg);
        if self.reverse_video {
            self.default_fg = bg;
            self.default_bg = fg;
        } else {
            self.default_fg = fg;
            self.default_bg = bg;
        }
        self.cursor_color = self.cursor_override.unwrap_or(self.base_cursor);
    }

    fn mark_colors_dirty(&mut self) {
        self.dirty = true;
        self.dirty_rows.fill(true);
    }

    pub fn set_appearance(
        &mut self,
        fg: Rgb,
        bg: Rgb,
        cursor: Rgb,
        palette16: [Rgb; 16],
        light: bool,
    ) {
        self.set_theme_colors(fg, bg, cursor, palette16, light);
    }

    pub fn rgb_for(&self, color: Color) -> Rgb {
        match color {
            Color::Default => self.default_fg,
            Color::Indexed(i) => self.palette[i as usize],
            Color::Rgb(r, g, b) => [r, g, b],
        }
    }

    pub fn bg_rgb_for(&self, color: Color) -> Rgb {
        match color {
            Color::Default => self.default_bg,
            other => self.rgb_for(other),
        }
    }

    pub fn palette_color(&self, index: usize) -> Rgb {
        self.palette[index % 256]
    }

    pub fn theme_default_fg(&self) -> Rgb {
        self.default_fg
    }

    pub fn theme_default_bg(&self) -> Rgb {
        self.default_bg
    }

    pub fn theme_cursor(&self) -> Rgb {
        self.cursor_color
    }

    pub fn theme_light(&self) -> bool {
        self.light_theme
    }

    fn active_screen(&self) -> &Screen {
        if self.alt_active {
            &self.alt
        } else {
            &self.primary
        }
    }

    fn active_screen_mut(&mut self) -> &mut Screen {
        if self.alt_active {
            &mut self.alt
        } else {
            &mut self.primary
        }
    }

    fn mark_row(&mut self, row: usize) {
        self.dirty = true;
        if row < self.dirty_rows.len() {
            self.dirty_rows[row] = true;
        }
    }

    pub fn print_char(&mut self, ch: char) {
        let width = ch.width().unwrap_or(0);
        if width == 0 {
            // Combining marks attach to the previously printed cell.
            if matches!(ch, '\u{200d}' | '\u{fe0f}' | '\u{fe0e}' | '\u{20e3}') {
                self.append_combining(ch);
                return;
            }
            if ch.is_control() {
                return;
            }
            self.append_combining(ch);
            return;
        }
        let mut ch = self.translate_charset(ch);
        let cols = self.cols;
        let (left_m, right_m) = self.horizontal_margins();
        let region = right_m.saturating_sub(left_m).max(1);
        // A wide glyph needs two columns inside the active horizontal margins.
        let mut width = if cols < 2 || region < 2 {
            1
        } else {
            width.min(2)
        };
        if self.wrap_pending(width) {
            self.do_wrap();
        }
        let mut x = self.active_screen().cursor_x;
        if x < left_m || x >= right_m {
            let screen = self.active_screen_mut();
            screen.cursor_x = if x < left_m {
                left_m
            } else {
                right_m.saturating_sub(1)
            };
            x = screen.cursor_x;
        }
        if width == 2 && x + 2 > right_m {
            if self.auto_wrap {
                self.do_wrap();
                x = self.active_screen().cursor_x;
                if x < left_m || x >= right_m || x + 2 > right_m {
                    x = left_m;
                    self.active_screen_mut().cursor_x = x;
                }
            } else {
                // Autowrap is off and the glyph cannot fit in the last cell:
                // blank that cell instead of walking backwards over prior text.
                ch = ' ';
                width = 1;
            }
        }
        let x = self.active_screen().cursor_x;
        let y = self.active_screen().cursor_y;
        if self.insert_mode {
            self.insert_blanks_at(x, width);
        }
        let pen = self.active_screen().pen;
        let auto_wrap = self.auto_wrap;
        {
            let screen = self.active_screen_mut();
            let line = &mut screen.lines[y];
            if x < right_m {
                let mut cell = Cell::from_pen(&pen);
                cell.ch = ch;
                cell.width = width as u8;
                line.cells[x] = cell;
            }
            if width == 2 && x + 1 < right_m {
                let mut spacer = Cell::from_pen(&pen);
                spacer.ch = ' ';
                spacer.width = 0;
                line.cells[x + 1] = spacer;
            }
            // If we overwrote half of an existing wide cell, clean its other
            // half using full-row bounds so halves outside DECSLRM margins are
            // not left orphaned.
            if x > 0 && line.cells.get(x - 1).is_some_and(|c| c.width == 2) {
                line.cells[x - 1] = Cell::blank(&pen);
            }
            if x + width < cols && line.cells.get(x + width).is_some_and(Cell::is_spacer) {
                line.cells[x + width] = Cell::blank(&pen);
            }
            screen.cursor_x += width;
            if screen.cursor_x >= right_m {
                screen.cursor_x = right_m.saturating_sub(1).min(cols.saturating_sub(1));
                screen.wrap_next = auto_wrap;
            }
            line.wrapped = false;
        }
        self.last_printed = Some(ch);
        self.scroll_offset = self.scroll_offset.min(self.scrollback.len());
        self.mark_row(y);
    }

    fn translate_charset(&self, ch: char) -> char {
        let screen = self.active_screen();
        let slot = if screen.active_charset == 1 {
            screen.charset_g1
        } else {
            screen.charset_g0
        };
        if slot == 1 {
            match ch {
                '`' => '◆',
                'a' => '▒',
                'b' => '␉',
                'c' => '␌',
                'd' => '␍',
                'e' => '␊',
                'f' => '°',
                'g' => '±',
                'h' => '␤',
                'i' => '␋',
                'j' => '┘',
                'k' => '┐',
                'l' => '┌',
                'm' => '└',
                'n' => '┼',
                'o' => '⎺',
                'p' => '⎻',
                'q' => '─',
                'r' => '⎼',
                's' => '⎽',
                't' => '├',
                'u' => '┤',
                'v' => '┴',
                'w' => '┬',
                'x' => '│',
                'y' => '≤',
                'z' => '≥',
                '{' => 'π',
                '|' => '≠',
                '}' => '£',
                '~' => '·',
                other => other,
            }
        } else {
            ch
        }
    }

    fn append_combining(&mut self, ch: char) {
        let (target_x, y) = {
            let s = self.active_screen();
            let y = s.cursor_y;
            let candidate = if s.wrap_next {
                s.cursor_x.min(self.cols.saturating_sub(1))
            } else {
                s.cursor_x.saturating_sub(1)
            };
            let tx = if s
                .lines
                .get(y)
                .and_then(|l| l.cells.get(candidate))
                .is_some_and(Cell::is_spacer)
                && candidate > 0
            {
                candidate - 1
            } else {
                candidate
            };
            (tx, y)
        };
        let changed = {
            let screen = self.active_screen_mut();
            if let Some(cell) = screen
                .lines
                .get_mut(y)
                .and_then(|line| line.cells.get_mut(target_x))
            {
                cell.append_extra(ch);
                true
            } else {
                false
            }
        };
        if changed {
            self.mark_row(y);
        }
    }

    fn wrap_pending(&self, _width: usize) -> bool {
        self.auto_wrap && self.active_screen().wrap_next
    }

    fn do_wrap(&mut self) {
        let y = self.active_screen().cursor_y;
        let left = self.horizontal_margins().0;
        {
            let screen = self.active_screen_mut();
            screen.wrap_next = false;
            screen.cursor_x = left;
            if let Some(line) = screen.lines.get_mut(y) {
                line.wrapped = true;
            }
        }
        self.line_feed_index();
        let y = self.active_screen().cursor_y;
        self.mark_row(y);
    }

    fn insert_blanks_at(&mut self, x: usize, count: usize) {
        let cols = self.cols;
        let (left, right) = self.horizontal_margins();
        let right = right.min(cols);
        let left = left.min(right);
        let y = self.active_screen().cursor_y;
        let pen = self.erase_pen();
        let screen = self.active_screen_mut();
        let line = &mut screen.lines[y];
        if x < left || x >= right {
            return;
        }
        let count = count.min(right - x);
        line.cells.truncate(cols);
        let tail: Vec<Cell> = line.cells[x..right - count].to_vec();
        for (i, cell) in tail.into_iter().enumerate() {
            line.cells[x + count + i] = cell;
        }
        for cell in &mut line.cells[x..x + count] {
            *cell = Cell::blank(&pen);
        }
        normalize_wide(line, &pen);
    }

    fn line_feed_index(&mut self) {
        let y = self.active_screen().cursor_y;
        let bottom = self.active_screen().scroll_bottom.min(self.rows - 1);
        let top = self.active_screen().scroll_top.min(bottom);
        let s = self.active_screen_mut();
        s.wrap_next = false;
        if y == bottom {
            self.scroll_up(1);
        } else if y + 1 < self.rows {
            self.active_screen_mut().cursor_y = y + 1;
        }
        // Otherwise the cursor is below the scroll region on the last row:
        // leave it there instead of jumping up to the region's bottom.
        let _ = top;
    }

    fn reverse_index(&mut self) {
        let y = self.active_screen().cursor_y;
        let top = self.active_screen().scroll_top;
        if y == top {
            self.scroll_down(1);
        } else if y > 0 {
            self.active_screen_mut().cursor_y = y - 1;
        }
    }

    fn scroll_up(&mut self, count: usize) {
        let rows = self.rows;
        let cols = self.cols;
        let alt = self.alt_active;
        let top = self.active_screen().scroll_top.min(rows - 1);
        let bottom = self.active_screen().scroll_bottom.min(rows - 1).max(top);
        let height = bottom - top + 1;
        let count = count.min(height);
        if count == 0 {
            return;
        }
        let (left, right) = self.horizontal_margins();
        let pen = self.erase_pen();
        if alt {
            scroll_region_up(&mut self.alt.lines, top, bottom, count, &pen, left, right);
            self.shift_alt_placements(top, bottom, count, true);
        } else {
            let full_width_top = top == 0
                && bottom + 1 == rows
                && left == 0
                && right == cols
                && !self.primary.lines.is_empty();
            if full_width_top {
                for _ in 0..count {
                    // Full-width scroll at the top: move the line into history
                    // and append a blank row at the bottom.
                    let line = self.primary.lines.remove(0);
                    self.scrollback.push(line);
                    self.scrolled_lines += 1;
                    self.primary.lines.insert(bottom, Line::new(cols, &pen));
                }
                self.prune_history_metadata();
            } else {
                scroll_region_up(
                    &mut self.primary.lines,
                    top,
                    bottom,
                    count,
                    &pen,
                    left,
                    right,
                );
            }
        }
        self.scroll_offset = self.scroll_offset.min(self.scrollback.len());
        self.dirty = true;
        self.dirty_rows.fill(true);
    }

    fn scroll_down(&mut self, count: usize) {
        let rows = self.rows;
        let alt = self.alt_active;
        let top = self.active_screen().scroll_top.min(rows - 1);
        let bottom = self.active_screen().scroll_bottom.min(rows - 1).max(top);
        let (left, right) = self.horizontal_margins();
        let pen = self.erase_pen();
        if alt {
            scroll_region_down(&mut self.alt.lines, top, bottom, count, &pen, left, right);
            self.shift_alt_placements(top, bottom, count, false);
        } else {
            scroll_region_down(
                &mut self.primary.lines,
                top,
                bottom,
                count,
                &pen,
                left,
                right,
            );
        }
        self.dirty = true;
        self.dirty_rows.fill(true);
    }

    /// Shift alternate-screen image anchors with the scrolling region so they
    /// stay pinned to the text they were placed over. Placements scrolled out
    /// of the region are dropped.
    fn shift_alt_placements(&mut self, top: usize, bottom: usize, count: usize, up: bool) {
        if top > bottom || count == 0 {
            return;
        }
        let height = bottom - top + 1;
        let count = count.min(height) as i64;
        let base = self.scrolled_lines as i64;
        let region_top = base + top as i64;
        let region_bottom = base + bottom as i64;
        for placement in &mut self.graphics.placements {
            if !placement.alt_screen || placement.hidden {
                continue;
            }
            let row = placement.abs_row as i64;
            if row < region_top || row > region_bottom {
                continue;
            }
            let next = if up { row - count } else { row + count };
            if next < region_top || next > region_bottom {
                // The placement scrolled out of the alternate screen. Keep the
                // entry for id-based operations, but never draw it again.
                placement.hidden = true;
            } else {
                placement.abs_row = next as u64;
            }
        }
    }

    pub(crate) fn execute_byte(&mut self, byte: u8) {
        match byte {
            0x07 => self.bell_pending = true,
            0x08 => {
                let left = self.horizontal_margins().0;
                let s = self.active_screen_mut();
                s.wrap_next = false;
                if s.cursor_x > left {
                    s.cursor_x -= 1;
                }
            }
            0x09 => self.tab_forward(1),
            0x0a..=0x0c => {
                if self.newline_mode {
                    let left = self.horizontal_margins().0;
                    self.active_screen_mut().cursor_x = left;
                }
                self.line_feed_index();
                let y = self.active_screen().cursor_y;
                self.mark_row(y);
            }
            0x0d => {
                let left = self.horizontal_margins().0;
                let s = self.active_screen_mut();
                s.cursor_x = left;
                s.wrap_next = false;
            }
            0x0e => {
                // SO: select G1 as the active GL charset.
                self.active_screen_mut().active_charset = 1;
            }
            0x0f => {
                // SI: select G0 as the active GL charset.
                self.active_screen_mut().active_charset = 0;
            }
            0x18 | 0x1a => {}
            _ => {}
        }
    }

    fn tab_forward(&mut self, count: usize) {
        let (left, right) = self.horizontal_margins();
        let last = right.saturating_sub(1).max(left);
        let mut x = self.active_screen().cursor_x.clamp(left, last);
        for _ in 0..count {
            let mut next = last;
            for i in (x + 1)..right {
                if self.tab_stops.get(i).copied().unwrap_or(false) {
                    next = i;
                    break;
                }
            }
            if next == x && x >= last {
                break;
            }
            x = next;
        }
        let s = self.active_screen_mut();
        s.cursor_x = x;
        s.wrap_next = false;
    }

    fn tab_backward(&mut self, count: usize) {
        let (left, right) = self.horizontal_margins();
        let last = right.saturating_sub(1).max(left);
        let mut x = self.active_screen().cursor_x.clamp(left, last);
        for _ in 0..count {
            let mut prev = left;
            for i in (left..x).rev() {
                if self.tab_stops.get(i).copied().unwrap_or(false) {
                    prev = i;
                    break;
                }
            }
            if prev == x {
                break;
            }
            x = prev;
        }
        let s = self.active_screen_mut();
        s.cursor_x = x;
        s.wrap_next = false;
    }

    fn set_cursor(&mut self, x: usize, y: usize) {
        let cols = self.cols;
        let rows = self.rows;
        let origin = self.active_screen().origin_mode;
        let top = self.active_screen().scroll_top;
        let bottom = self.active_screen().scroll_bottom.min(rows - 1);
        let (mut x, mut y) = (x.min(cols - 1), y.min(rows - 1));
        let (left_m, right_m) = self.horizontal_margins();
        if self.slrm_enabled && origin {
            x = x.saturating_add(left_m).min(right_m.saturating_sub(1));
        }
        if origin {
            y = (y + top).min(bottom);
            if y < top {
                y = top;
            }
        }
        let s = self.active_screen_mut();
        s.cursor_x = x;
        s.cursor_y = y;
        s.wrap_next = false;
    }

    /// Absolute cursor placement used by protocols that already computed a
    /// viewport cell (inline graphics cursor advancement).
    fn set_cursor_absolute(&mut self, x: usize, y: usize) {
        let x = x.min(self.cols - 1);
        let y = y.min(self.rows - 1);
        let s = self.active_screen_mut();
        s.cursor_x = x;
        s.cursor_y = y;
        s.wrap_next = false;
    }

    /// CHA/HPA: move to a 1-based column without changing the absolute row.
    fn set_cursor_column(&mut self, col: usize) {
        let cols = self.cols;
        let origin = self.active_screen().origin_mode;
        let (left_m, right_m) = self.horizontal_margins();
        let mut x = col.min(cols - 1);
        if self.slrm_enabled && origin {
            x = x.saturating_add(left_m).min(right_m.saturating_sub(1));
        }
        let s = self.active_screen_mut();
        s.cursor_x = x;
        s.wrap_next = false;
    }

    /// VPA: move to a 1-based row without changing the absolute column.
    fn set_cursor_row(&mut self, row: usize) {
        let rows = self.rows;
        let origin = self.active_screen().origin_mode;
        let top = self.active_screen().scroll_top;
        let bottom = self.active_screen().scroll_bottom.min(rows - 1);
        let mut y = row.min(rows - 1);
        if origin {
            y = y.saturating_add(top).min(bottom);
            if y < top {
                y = top;
            }
        }
        let s = self.active_screen_mut();
        s.cursor_y = y;
        s.wrap_next = false;
    }

    fn move_cursor_rel(&mut self, dx: i32, dy: i32) {
        let (x, y) = self.cursor_position();
        let cols = self.cols;
        let rows = self.rows;
        let top = self.active_screen().scroll_top;
        let bottom = self.active_screen().scroll_bottom.min(rows - 1);
        let (left_m, right_m) = self.horizontal_margins();
        let right = right_m.saturating_sub(1);
        let mut nx = (x as i32 + dx).clamp(0, cols.saturating_sub(1) as i32) as usize;
        if self.slrm_enabled {
            // Clamp to a margin only when the cursor moved toward that
            // margin from inside (or on) the margin region. A cursor that
            // starts outside the margins is allowed to move horizontally
            // without being snapped into the margin box.
            if dx < 0 && x >= left_m && nx < left_m {
                nx = left_m;
            }
            if dx > 0 && x < right_m && nx > right {
                nx = right;
            }
        }
        let mut ny = (y as i32 + dy).clamp(0, rows.saturating_sub(1) as i32) as usize;
        // Vertical margins have the same rule: horizontal-only movement never
        // snaps a cursor into the scroll region, and a cursor already outside
        // the region is not pulled back into it while moving away.
        if dy < 0 && y >= top && ny < top {
            ny = top;
        }
        if dy > 0 && y <= bottom && ny > bottom {
            ny = bottom;
        }
        let s = self.active_screen_mut();
        s.cursor_x = nx;
        s.cursor_y = ny;
        s.wrap_next = false;
    }

    fn save_cursor(&mut self) {
        let s = self.active_screen_mut();
        s.saved_cursor = Some(SavedCursor {
            x: s.cursor_x,
            y: s.cursor_y,
            pen: s.pen,
            wrap_next: s.wrap_next,
            origin_mode: s.origin_mode,
            charset_g0: s.charset_g0,
            charset_g1: s.charset_g1,
            active_charset: s.active_charset,
        });
    }

    fn restore_cursor(&mut self) {
        let saved = self.active_screen().saved_cursor.clone();
        let cols = self.cols;
        let rows = self.rows;
        let s = self.active_screen_mut();
        if let Some(saved) = saved {
            s.cursor_x = saved.x.min(cols - 1);
            s.cursor_y = saved.y.min(rows - 1);
            s.pen = saved.pen;
            s.wrap_next = saved.wrap_next;
            s.origin_mode = saved.origin_mode;
            s.charset_g0 = saved.charset_g0;
            s.charset_g1 = saved.charset_g1;
            s.active_charset = saved.active_charset;
        } else {
            s.cursor_x = 0;
            s.cursor_y = 0;
            s.pen = Pen::default();
            s.wrap_next = false;
            s.origin_mode = false;
            s.charset_g0 = 0;
            s.charset_g1 = 0;
            s.active_charset = 0;
        }
    }

    /// Active horizontal margins as `(left, right)` with right exclusive.
    fn horizontal_margins(&self) -> (usize, usize) {
        if self.slrm_enabled
            && self.left_margin < self.right_margin
            && self.right_margin <= self.cols
        {
            (self.left_margin, self.right_margin)
        } else {
            (0, self.cols)
        }
    }

    /// Pen used to fill erased cells: only the background colour survives (BCE).
    fn erase_pen(&self) -> Pen {
        Pen {
            bg: self.active_screen().pen.bg,
            ..Pen::default()
        }
    }

    fn erase_cells(&mut self, y: usize, start: usize, end_exclusive: usize) {
        if y >= self.rows {
            return;
        }
        let cols = self.cols;
        let start = start.min(cols);
        let end = end_exclusive.min(cols);
        if start >= end {
            return;
        }
        let pen = self.erase_pen();
        let screen = self.active_screen_mut();
        if let Some(line) = screen.lines.get_mut(y) {
            for cell in &mut line.cells[start..end] {
                *cell = Cell::blank(&pen);
            }
            if start == 0 && end >= cols {
                line.wrapped = false;
            }
            normalize_wide(line, &pen);
        }
        self.mark_row(y);
    }

    fn erase_display(&mut self, mode: u16) {
        let (x, y) = self.cursor_position();
        let cols = self.cols;
        let rows = self.rows;
        match mode {
            0 => {
                self.erase_cells(y, x, cols);
                for row in (y + 1)..rows {
                    self.erase_cells(row, 0, cols);
                }
            }
            1 => {
                for row in 0..y {
                    self.erase_cells(row, 0, cols);
                }
                self.erase_cells(y, 0, x + 1);
            }
            2 => {
                for row in 0..rows {
                    self.erase_cells(row, 0, cols);
                }
                let alt = self.alt_active;
                let oldest = self.scrolled_lines;
                self.graphics.placements.retain(|p| {
                    if p.alt_screen != alt {
                        true
                    } else if alt {
                        false
                    } else {
                        p.abs_row < oldest
                    }
                });
            }
            3 => {
                // ED 3 erases saved scrollback only; the visible screen (and
                // images pinned to it) stays. Rebase absolute line numbers so
                // the screen starts at zero again.
                let removed = self.scrolled_lines;
                self.graphics.placements.retain(|p| {
                    if p.alt_screen {
                        true
                    } else {
                        p.abs_row >= removed
                    }
                });
                for placement in &mut self.graphics.placements {
                    placement.abs_row = placement.abs_row.saturating_sub(removed);
                }
                self.prompt_markers.retain(|&m| m >= removed);
                for marker in &mut self.prompt_markers {
                    *marker -= removed;
                }
                self.shell_marks.retain(|(_, m)| *m >= removed);
                for (_, marker) in &mut self.shell_marks {
                    *marker -= removed;
                }
                self.scrollback.lines.clear();
                self.scrolled_lines = 0;
                self.scroll_offset = 0;
                self.scrollback_clears = self.scrollback_clears.wrapping_add(1);
            }
            _ => {}
        }
        self.dirty = true;
    }

    fn erase_line(&mut self, mode: u16) {
        let (x, y) = self.cursor_position();
        let (left, right) = self.horizontal_margins();
        match mode {
            0 => self.erase_cells(y, x.max(left), right),
            1 => self.erase_cells(y, left, (x + 1).min(right)),
            2 => self.erase_cells(y, left, right),
            _ => {}
        }
    }

    fn enter_alt_screen(&mut self, save_cursor: bool, clear: bool) {
        if !self.alt_active {
            if save_cursor {
                self.save_cursor();
            }
            self.saved_scroll_offset = self.scroll_offset;
            self.scroll_offset = 0;
            self.alt_active = true;
            let pen = Pen::default();
            if clear {
                for line in &mut self.alt.lines {
                    line.clear(&pen);
                }
                self.alt.cursor_x = 0;
                self.alt.cursor_y = 0;
                self.alt.scroll_top = 0;
                self.alt.scroll_bottom = self.rows - 1;
                self.alt.wrap_next = false;
                self.alt.pen = pen;
            }
        } else if clear {
            let pen = self.active_screen().pen;
            for line in &mut self.alt.lines {
                line.clear(&pen);
            }
            self.alt.cursor_x = 0;
            self.alt.cursor_y = 0;
        }
        if clear {
            self.graphics.placements.retain(|p| !p.alt_screen);
        }
        self.dirty = true;
        self.dirty_rows.fill(true);
    }

    fn leave_alt_screen(&mut self, restore_cursor: bool) {
        if self.alt_active {
            self.alt_active = false;
            if restore_cursor {
                self.restore_cursor();
            }
            self.graphics.placements.retain(|p| !p.alt_screen);
            self.scroll_offset = self.saved_scroll_offset.min(self.scrollback.len());
            self.saved_scroll_offset = 0;
            self.dirty = true;
            self.dirty_rows.fill(true);
        }
    }

    fn decaln(&mut self) {
        let cols = self.cols;
        let rows = self.rows;
        let pen = Pen::default();
        self.slrm_enabled = false;
        self.left_margin = 0;
        self.right_margin = cols;
        self.scroll_offset_clear();
        let screen = self.active_screen_mut();
        screen.scroll_top = 0;
        screen.scroll_bottom = rows.saturating_sub(1);
        screen.origin_mode = false;
        screen.cursor_x = 0;
        screen.cursor_y = 0;
        screen.wrap_next = false;
        for line in &mut screen.lines {
            for cell in &mut line.cells {
                *cell = Cell::blank(&pen);
                cell.ch = 'E';
            }
            line.wrapped = false;
        }
        self.last_printed = None;
        self.dirty = true;
        self.dirty_rows.fill(true);
    }

    fn reset(&mut self) {
        let cols = self.cols;
        let rows = self.rows;
        let pen = Pen::default();
        self.primary = Screen::new(cols, rows, &pen);
        self.alt = Screen::new(cols, rows, &pen);
        self.tab_stops = (0..cols).map(|i| i % 8 == 0).collect();
        self.synchronized_output = false;
        self.last_printed = None;
        self.alt_active = false;
        self.scroll_offset_clear();
        self.saved_scroll_offset = 0;
        self.auto_wrap = true;
        self.insert_mode = false;
        self.newline_mode = false;
        self.cursor_visible = true;
        self.cursor_blink = self.default_cursor_blink;
        self.cursor_shape = self.default_cursor_shape;
        self.app_cursor_keys = false;
        self.app_keypad = false;
        self.bracketed_paste = false;
        self.focus_reporting = false;
        self.mouse_mode = MouseMode::Off;
        self.mouse_encoding = MouseEncoding::X10;
        self.keyboard_protocol = KeyboardProtocolState::default();
        self.slrm_enabled = false;
        self.left_margin = 0;
        self.right_margin = cols;
        self.graphics.clear();
        self.hyperlinks.clear();
        self.hyperlink_ids.clear();
        self.next_hyperlink_prune = MAX_HYPERLINKS;
        self.prompt_markers.clear();
        self.shell_marks.clear();
        self.current_hyperlink = None;
        self.reverse_video = false;
        self.fg_override = None;
        self.bg_override = None;
        self.cursor_override = None;
        self.default_fg = self.base_fg;
        self.default_bg = self.base_bg;
        self.cursor_color = self.base_cursor;
        self.palette = self.base_palette;
        self.dirty = true;
        self.dirty_rows = vec![true; rows];
    }

    fn scroll_offset_clear(&mut self) {
        self.scroll_offset = 0;
    }

    fn soft_reset(&mut self) {
        self.auto_wrap = true;
        self.insert_mode = false;
        self.app_cursor_keys = false;
        self.app_keypad = false;
        self.cursor_visible = true;
        self.cursor_blink = self.default_cursor_blink;
        self.cursor_shape = self.default_cursor_shape;
        self.keyboard_protocol = KeyboardProtocolState::default();
        self.mouse_mode = MouseMode::Off;
        self.bracketed_paste = false;
        self.focus_reporting = false;
        self.synchronized_output = false;
        self.last_printed = None;
        let pen = Pen::default();
        self.primary.pen = pen;
        self.alt.pen = pen;
        self.primary.origin_mode = false;
        self.primary.charset_g0 = 0;
        self.primary.charset_g1 = 0;
        self.primary.active_charset = 0;
        self.alt.origin_mode = false;
        self.alt.charset_g0 = 0;
        self.alt.charset_g1 = 0;
        self.alt.active_charset = 0;
        self.active_screen_mut().scroll_top = 0;
        self.active_screen_mut().scroll_bottom = self.rows - 1;
        self.active_screen_mut().saved_cursor = None;
        self.slrm_enabled = false;
        self.left_margin = 0;
        self.right_margin = self.cols;
    }

    pub(crate) fn esc_dispatch(&mut self, intermediates: &[u8], final_byte: u8) {
        if !intermediates.is_empty() {
            match (intermediates[0], final_byte) {
                (b'(', b'0') => self.active_screen_mut().charset_g0 = 1,
                (b'(', b'B') | (b'(', b'U') => self.active_screen_mut().charset_g0 = 0,
                (b')', b'0') => self.active_screen_mut().charset_g1 = 1,
                (b')', b'B') | (b')', b'U') => self.active_screen_mut().charset_g1 = 0,
                (b'#', b'8') => self.decaln(),
                _ => {}
            }
            return;
        }
        match final_byte {
            b'7' => self.save_cursor(),
            b'8' => self.restore_cursor(),
            b'D' => {
                self.line_feed_index();
                let y = self.active_screen().cursor_y;
                self.mark_row(y);
            }
            b'E' => {
                let left = self.horizontal_margins().0;
                let s = self.active_screen_mut();
                s.cursor_x = left;
                self.line_feed_index();
                let y = self.active_screen().cursor_y;
                self.mark_row(y);
            }
            b'H' => {
                let x = self.active_screen().cursor_x;
                if x < self.tab_stops.len() {
                    self.tab_stops[x] = true;
                }
            }
            b'M' => {
                self.reverse_index();
                let y = self.active_screen().cursor_y;
                self.mark_row(y);
            }
            b'c' => self.reset(),
            b'=' => self.app_keypad = true,
            b'>' => self.app_keypad = false,
            b'N' | b'O' => {}
            b'Z' => {
                self.push_response(b"\x1b[?62;c");
            }
            _ => {}
        }
    }

    pub(crate) fn csi_dispatch(
        &mut self,
        prefix: &[u8],
        raw_params: &[u8],
        intermediates: &[u8],
        final_byte: u8,
    ) {
        let params = parse_params(raw_params);
        let raw_first = |idx: usize| -> u16 {
            params
                .get(idx)
                .and_then(|group| group.first().copied())
                .unwrap_or(0)
        };
        let prefix_char = prefix.first().copied();

        if intermediates == b"!" && final_byte == b'p' {
            self.soft_reset();
            return;
        }
        if intermediates == b"$" && final_byte == b'p' {
            // DECRQM
            let mode = raw_first(0);
            let private = prefix_char == Some(b'?');
            let state = self.mode_state(private, mode);
            let q = if private { "?" } else { "" };
            self.push_response(format!("\x1b[{q}{mode};{state}$y").as_bytes());
            return;
        }
        if intermediates
            .first()
            .copied()
            .map(|c| matches!(c, b'!' | b'"' | b'$' | b'\'' | b'*'))
            .unwrap_or(false)
        {
            return;
        }

        match prefix_char {
            Some(b'?') => self.csi_private(&params, final_byte),
            Some(b'>') => self.csi_gt(&params, final_byte),
            Some(b'<') => self.csi_lt(&params, final_byte),
            Some(b'=') => self.csi_eq(&params, final_byte),
            Some(b'!') => {}
            _ => self.csi_standard(&params, intermediates, final_byte, &raw_first),
        }
    }

    fn csi_standard(
        &mut self,
        params: &[Vec<u16>],
        intermediates: &[u8],
        final_byte: u8,
        raw_first: &dyn Fn(usize) -> u16,
    ) {
        let _ = raw_first;
        let p = |idx: usize, default: u16| -> usize {
            params
                .get(idx)
                .and_then(|g| g.first().copied())
                .filter(|v| *v != 0)
                .unwrap_or(default) as usize
        };
        match final_byte {
            b'@' => {
                // ICH
                let count = p(0, 1);
                let (x, y) = self.cursor_position();
                let (left, right) = self.horizontal_margins();
                let pen = self.erase_pen();
                let screen = self.active_screen_mut();
                if let Some(line) = screen.lines.get_mut(y) {
                    let len = line.cells.len();
                    let right = right.min(len);
                    let left = left.min(right);
                    let limit = right.saturating_sub(count).max(left);
                    if x >= left && x < limit {
                        let shifted = line.cells[x..limit].to_vec();
                        line.cells[x + count..limit + count].clone_from_slice(&shifted);
                    }
                    let blank_start = x.max(left);
                    let blank_end = (x.saturating_add(count)).min(right);
                    if blank_start < blank_end {
                        for cell in &mut line.cells[blank_start..blank_end] {
                            *cell = Cell::blank(&pen);
                        }
                    }
                    normalize_wide(line, &pen);
                }
                self.mark_row(y);
            }
            b'A' => {
                let n = p(0, 1);
                self.move_cursor_rel(0, -(n as i32));
            }
            b'B' => {
                let n = p(0, 1);
                self.move_cursor_rel(0, n as i32);
            }
            b'C' => {
                let n = p(0, 1);
                self.move_cursor_rel(n as i32, 0);
            }
            b'D' => {
                let n = p(0, 1);
                self.move_cursor_rel(-(n as i32), 0);
            }
            b'E' => {
                let n = p(0, 1);
                self.move_cursor_rel(0, n as i32);
                let left = self.horizontal_margins().0;
                self.active_screen_mut().cursor_x = left;
            }
            b'F' => {
                let n = p(0, 1);
                self.move_cursor_rel(0, -(n as i32));
                let left = self.horizontal_margins().0;
                self.active_screen_mut().cursor_x = left;
            }
            b'G' | b'`' => {
                let col = p(0, 1).saturating_sub(1);
                self.set_cursor_column(col);
            }
            b'H' | b'f' => {
                let row = p(0, 1).saturating_sub(1);
                let col = p(1, 1).saturating_sub(1);
                self.set_cursor(col, row);
            }
            b'I' => {
                self.tab_forward(p(0, 1));
            }
            b'J' => self.erase_display(p(0, 0) as u16),
            b'K' => self.erase_line(p(0, 0) as u16),
            b'L' => {
                // IL
                let count = p(0, 1);
                let y = self.active_screen().cursor_y;
                let top = self.active_screen().scroll_top;
                let bottom = self.active_screen().scroll_bottom.min(self.rows - 1);
                if y >= top && y <= bottom {
                    let (left, right) = self.horizontal_margins();
                    let pen = self.erase_pen();
                    let screen = self.active_screen_mut();
                    scroll_region_down(&mut screen.lines, y, bottom, count, &pen, left, right);
                    screen.cursor_x = left;
                    screen.wrap_next = false;
                    let end = bottom.min(self.dirty_rows.len().saturating_sub(1));
                    if y <= end {
                        self.dirty_rows[y..=end].fill(true);
                    }
                    self.dirty = true;
                }
            }
            b'M' => {
                // DL
                let count = p(0, 1);
                let y = self.active_screen().cursor_y;
                let top = self.active_screen().scroll_top;
                let bottom = self.active_screen().scroll_bottom.min(self.rows - 1);
                if y >= top && y <= bottom {
                    let (left, right) = self.horizontal_margins();
                    let pen = self.erase_pen();
                    let screen = self.active_screen_mut();
                    scroll_region_up(&mut screen.lines, y, bottom, count, &pen, left, right);
                    screen.cursor_x = left;
                    screen.wrap_next = false;
                    let end = bottom.min(self.dirty_rows.len().saturating_sub(1));
                    if y <= end {
                        self.dirty_rows[y..=end].fill(true);
                    }
                    self.dirty = true;
                }
            }
            b'P' => {
                // DCH
                let count = p(0, 1);
                let (x, y) = self.cursor_position();
                let (left, right) = self.horizontal_margins();
                let pen = self.erase_pen();
                let screen = self.active_screen_mut();
                if let Some(line) = screen.lines.get_mut(y) {
                    let len = line.cells.len();
                    let right = right.min(len);
                    let start = x.max(left.min(right));
                    for i in start..right {
                        line.cells[i] = if i + count < right {
                            line.cells[i + count].clone()
                        } else {
                            Cell::blank(&pen)
                        };
                    }
                    normalize_wide(line, &pen);
                }
                self.mark_row(y);
            }
            b'S' => {
                let n = p(0, 1);
                self.scroll_up(n);
            }
            b'T' => {
                let n = p(0, 1);
                self.scroll_down(n);
            }
            b'X' => {
                let count = p(0, 1);
                let (x, y) = self.cursor_position();
                let (left, right) = self.horizontal_margins();
                // Never erase outside the active horizontal margins.
                let start = x.max(left);
                let end = x.saturating_add(count).min(right);
                if start < end {
                    self.erase_cells(y, start, end);
                }
            }
            b'Z' => self.tab_backward(p(0, 1)),
            b'a' => {
                let n = p(0, 1);
                self.move_cursor_rel(n as i32, 0);
            }
            b'b' => {
                // REP repeat last printed char
                let count = p(0, 1).min(MAX_REPEAT);
                if let Some(ch) = self.last_printed {
                    for _ in 0..count {
                        self.print_char(ch);
                    }
                }
            }
            b'c' => {
                if params.is_empty() {
                    self.push_response(b"\x1b[?62;c");
                } else {
                    let arg = params.first().and_then(|g| g.first()).copied().unwrap_or(0);
                    if arg == 0 {
                        self.push_response(b"\x1b[?62;c");
                    }
                }
            }
            b'd' => {
                let row = p(0, 1).saturating_sub(1);
                self.set_cursor_row(row);
            }
            b'e' => {
                let n = p(0, 1);
                self.move_cursor_rel(0, n as i32);
            }
            b'g' => {
                let mode = p(0, 0);
                match mode {
                    0 => {
                        let x = self.active_screen().cursor_x;
                        if x < self.tab_stops.len() {
                            self.tab_stops[x] = false;
                        }
                    }
                    3 => {
                        self.tab_stops.fill(false);
                    }
                    _ => {}
                }
            }
            b'h' => {
                let modes: Vec<u16> = params.iter().filter_map(|g| g.first().copied()).collect();
                for mode in modes {
                    self.set_ansi_mode(mode, true);
                }
            }
            b'l' => {
                let modes: Vec<u16> = params.iter().filter_map(|g| g.first().copied()).collect();
                for mode in modes {
                    self.set_ansi_mode(mode, false);
                }
            }
            b'm' => self.apply_sgr(params),
            b'n' => {
                let arg = p(0, 0);
                match arg {
                    5 => self.push_response(b"\x1b[0n"),
                    6 => {
                        let (x, y) = self.cursor_position();
                        let origin = self.active_screen().origin_mode;
                        let top = self.active_screen().scroll_top;
                        let y = if origin { y.saturating_sub(top) } else { y };
                        let x = if origin && self.slrm_enabled {
                            x.saturating_sub(self.horizontal_margins().0)
                        } else {
                            x
                        };
                        self.push_response(format!("\x1b[{};{}R", y + 1, x + 1).as_bytes());
                    }
                    _ => {}
                }
            }
            b'q' => {
                if !intermediates.is_empty() && intermediates != b" " {
                    return;
                }
                // DECSCUSR
                let style = p(0, 0);
                match style {
                    0 => {
                        self.cursor_shape = self.default_cursor_shape;
                        self.cursor_blink = self.default_cursor_blink;
                    }
                    1 => {
                        self.cursor_shape = CursorShape::Block;
                        self.cursor_blink = true;
                    }
                    2 => {
                        self.cursor_shape = CursorShape::Block;
                        self.cursor_blink = false;
                    }
                    3 => {
                        self.cursor_shape = CursorShape::Underline;
                        self.cursor_blink = true;
                    }
                    4 => {
                        self.cursor_shape = CursorShape::Underline;
                        self.cursor_blink = false;
                    }
                    5 => {
                        self.cursor_shape = CursorShape::Bar;
                        self.cursor_blink = true;
                    }
                    6 => {
                        self.cursor_shape = CursorShape::Bar;
                        self.cursor_blink = false;
                    }
                    _ => {}
                }
            }
            b'r' => {
                // DECSTBM
                let top = p(0, 1).saturating_sub(1).min(self.rows - 1);
                let bottom = params
                    .get(1)
                    .and_then(|g| g.first().copied())
                    .filter(|v| *v != 0)
                    .map(|v| (v as usize).saturating_sub(1))
                    .unwrap_or(self.rows - 1)
                    .min(self.rows - 1);
                if top < bottom {
                    let left = self.horizontal_margins().0;
                    let s = self.active_screen_mut();
                    s.scroll_top = top;
                    s.scroll_bottom = bottom;
                    if s.origin_mode {
                        s.cursor_x = left;
                        s.cursor_y = top;
                    } else {
                        s.cursor_x = 0;
                        s.cursor_y = 0;
                    }
                    s.wrap_next = false;
                }
            }
            b's' => {
                if intermediates.is_empty() && self.slrm_enabled && !params.is_empty() {
                    // DECSLRM: CSI Pl ; Pr s (1-based, inclusive).
                    let left =
                        params.first().and_then(|g| g.first()).copied().unwrap_or(0) as usize;
                    let right =
                        params.get(1).and_then(|g| g.first()).copied().unwrap_or(0) as usize;
                    let left = if left == 0 { 1 } else { left };
                    let right = if right == 0 {
                        self.cols
                    } else {
                        right.min(self.cols)
                    };
                    if left < right && right <= self.cols {
                        let left0 = left - 1;
                        self.left_margin = left0;
                        self.right_margin = right;
                        let s = self.active_screen_mut();
                        s.cursor_x = left0;
                        s.cursor_y = if s.origin_mode { s.scroll_top } else { 0 };
                        s.wrap_next = false;
                    }
                } else if params.is_empty() && intermediates.is_empty() {
                    self.save_cursor();
                }
            }
            b't' => {
                // Window manipulation: report text area size for 18t.
                let arg = p(0, 0);
                match arg {
                    14 => {
                        let (w, h) = self.screen_px;
                        self.push_response(format!("\x1b[4;{h};{w}t").as_bytes());
                    }
                    18 => {
                        let rows = self.rows;
                        let cols = self.cols;
                        self.push_response(format!("\x1b[8;{rows};{cols}t").as_bytes());
                    }
                    16 => {
                        let (w, h) = self.cell_px;
                        self.push_response(format!("\x1b[6;{h};{w}t").as_bytes());
                    }
                    _ => {}
                }
            }
            b'u' if params.is_empty() && intermediates.is_empty() => {
                self.restore_cursor();
            }
            _ => {}
        }
    }

    fn csi_private(&mut self, params: &[Vec<u16>], final_byte: u8) {
        let values: Vec<u16> = params.iter().filter_map(|g| g.first().copied()).collect();
        let first = values.first().copied().unwrap_or(0);
        let arg =
            |idx: usize, def: u16| values.get(idx).copied().filter(|v| *v != 0).unwrap_or(def);
        match final_byte {
            b'h' => {
                for mode in values {
                    self.set_private_mode(mode, true);
                }
            }
            b'l' => {
                for mode in values {
                    self.set_private_mode(mode, false);
                }
            }
            b'J' => self.erase_display(arg(0, 0)),
            b'K' => self.erase_line(arg(0, 0)),
            b'n' => match first {
                6 => {
                    let (x, y) = self.cursor_position();
                    let origin = self.active_screen().origin_mode;
                    let top = self.active_screen().scroll_top;
                    let y = if origin { y.saturating_sub(top) } else { y };
                    let x = if origin && self.slrm_enabled {
                        x.saturating_sub(self.horizontal_margins().0)
                    } else {
                        x
                    };
                    self.push_response(format!("\x1b[?{};{}R", y + 1, x + 1).as_bytes());
                }
                15 => self.push_response(b"\x1b[?13n"),
                25 => self.push_response(b"\x1b[?20n"),
                996 => {
                    let code = if self.light_theme { 2 } else { 1 };
                    self.push_response(format!("\x1b[?996;{code}n").as_bytes());
                }
                _ => {}
            },
            b'c' => {
                // DA1
                self.push_response(b"\x1b[?62;4;6;22c");
            }
            b'u' => {
                // Extended keyboard protocol query
                let flags = self.keyboard_protocol.flags;
                self.push_response(format!("\x1b[?{}u", flags).as_bytes());
            }
            b'p' => {
                if first == 1 {
                    // DECRQM? ignore
                }
            }
            b's' if first == 1 => {
                // DECSLRM unsupported; ignore
            }
            _ => {}
        }
    }

    fn csi_gt(&mut self, params: &[Vec<u16>], final_byte: u8) {
        let values: Vec<u16> = params.iter().filter_map(|g| g.first().copied()).collect();
        match final_byte {
            b'u' => {
                let flags = values.first().copied().unwrap_or(0).min(31) as u8;
                const MAX_KEY_STACK: usize = 64;
                if self.keyboard_protocol.stack.len() >= MAX_KEY_STACK {
                    self.keyboard_protocol.stack.remove(0);
                }
                self.keyboard_protocol
                    .stack
                    .push(self.keyboard_protocol.flags);
                self.keyboard_protocol.flags = flags;
            }
            b'c' => {
                // DA2
                self.push_response(b"\x1b[>0;2;0c");
            }
            b'q' => {
                // XTVERSION
                self.push_response(
                    format!("\x1bP>|darky({})\x1b\\", env!("CARGO_PKG_VERSION")).as_bytes(),
                );
            }
            b'm' if values.first().copied().unwrap_or(0) == 4 => {
                // modifyOtherKeys? ignore
            }
            _ => {}
        }
    }

    fn csi_lt(&mut self, params: &[Vec<u16>], final_byte: u8) {
        let values: Vec<u16> = params.iter().filter_map(|g| g.first().copied()).collect();
        if final_byte == b'u' {
            let count = values.first().copied().unwrap_or(1).max(1) as usize;
            for _ in 0..count {
                if let Some(flags) = self.keyboard_protocol.stack.pop() {
                    self.keyboard_protocol.flags = flags;
                } else {
                    self.keyboard_protocol.flags = 0;
                    break;
                }
            }
        }
    }

    fn csi_eq(&mut self, params: &[Vec<u16>], final_byte: u8) {
        let values: Vec<u16> = params.iter().filter_map(|g| g.first().copied()).collect();
        if final_byte == b'u' {
            let flags = values.first().copied().unwrap_or(0).min(31) as u8;
            let mode = values.get(1).copied().unwrap_or(1);
            match mode {
                2 => self.keyboard_protocol.flags |= flags,
                3 => self.keyboard_protocol.flags &= !flags,
                _ => self.keyboard_protocol.flags = flags,
            }
        }
    }

    /// DECRQM answer: 0 = unknown, 1 = set, 2 = reset.
    fn mode_state(&self, private: bool, mode: u16) -> u8 {
        let on = |b: bool| if b { 1 } else { 2 };
        if !private {
            return match mode {
                4 => on(self.insert_mode),
                20 => on(self.newline_mode),
                _ => 0,
            };
        }
        match mode {
            1 => on(self.app_cursor_keys),
            6 => on(self.active_screen().origin_mode),
            69 => on(self.slrm_enabled),
            7 => on(self.auto_wrap),
            12 => on(self.cursor_blink),
            25 => on(self.cursor_visible),
            47 | 1047 | 1049 => on(self.alt_active),
            1000 => on(self.mouse_mode == MouseMode::Click),
            1002 => on(self.mouse_mode == MouseMode::Drag),
            1003 => on(self.mouse_mode == MouseMode::Move),
            1004 => on(self.focus_reporting),
            1006 => on(self.mouse_encoding == MouseEncoding::Sgr),
            2004 => on(self.bracketed_paste),
            2026 => on(self.synchronized_output),
            _ => 0,
        }
    }

    fn set_ansi_mode(&mut self, mode: u16, on: bool) {
        match mode {
            4 => self.insert_mode = on,
            20 => self.newline_mode = on,
            _ => {}
        }
    }

    fn set_private_mode(&mut self, mode: u16, on: bool) {
        match mode {
            1 => self.app_cursor_keys = on,
            5 => {
                // DECSCNM reverse video swaps the effective default fg/bg.
                self.reverse_video = on;
                self.apply_default_colors();
                self.mark_colors_dirty();
            }
            6 => {
                let left = self.horizontal_margins().0;
                let s = self.active_screen_mut();
                s.origin_mode = on;
                s.cursor_x = left;
                s.cursor_y = if on { s.scroll_top } else { 0 };
                s.wrap_next = false;
            }
            7 => {
                self.auto_wrap = on;
                if !on {
                    self.active_screen_mut().wrap_next = false;
                }
            }
            69 => {
                self.slrm_enabled = on;
                if !on {
                    self.left_margin = 0;
                    self.right_margin = self.cols;
                }
            }
            12 => {
                self.cursor_blink = on;
                self.default_cursor_blink = on;
            }
            25 => self.cursor_visible = on,
            47 => {
                if on {
                    self.enter_alt_screen(false, false);
                } else {
                    self.leave_alt_screen(false);
                }
            }
            1000 => {
                if on {
                    self.mouse_mode = MouseMode::Click;
                } else if self.mouse_mode == MouseMode::Click {
                    self.mouse_mode = MouseMode::Off;
                }
            }
            1002 => {
                if on {
                    self.mouse_mode = MouseMode::Drag;
                } else if self.mouse_mode == MouseMode::Drag {
                    self.mouse_mode = MouseMode::Off;
                }
            }
            1003 => {
                if on {
                    self.mouse_mode = MouseMode::Move;
                } else if self.mouse_mode == MouseMode::Move {
                    self.mouse_mode = MouseMode::Off;
                }
            }
            1004 => self.focus_reporting = on,
            1005 => {
                if on {
                    self.mouse_encoding = MouseEncoding::Utf8;
                } else if self.mouse_encoding == MouseEncoding::Utf8 {
                    self.mouse_encoding = MouseEncoding::X10;
                }
            }
            1006 => {
                if on {
                    self.mouse_encoding = MouseEncoding::Sgr;
                } else if self.mouse_encoding == MouseEncoding::Sgr {
                    self.mouse_encoding = MouseEncoding::X10;
                }
            }
            1015 => {
                if on {
                    self.mouse_encoding = MouseEncoding::Urxvt;
                } else if self.mouse_encoding == MouseEncoding::Urxvt {
                    self.mouse_encoding = MouseEncoding::X10;
                }
            }
            1047 => {
                if on {
                    self.enter_alt_screen(false, true);
                } else {
                    self.leave_alt_screen(false);
                }
            }
            1048 => {
                if on {
                    self.save_cursor();
                } else {
                    self.restore_cursor();
                }
            }
            1049 => {
                if on {
                    self.enter_alt_screen(true, true);
                } else {
                    self.leave_alt_screen(true);
                }
            }
            2004 => self.bracketed_paste = on,
            2026 => {
                self.synchronized_output = on;
                if !on {
                    self.dirty = true;
                    self.dirty_rows.fill(true);
                }
            }
            2027 => {}
            8452 => {}
            _ => {}
        }
    }

    fn apply_sgr(&mut self, params: &[Vec<u16>]) {
        let groups: Vec<Vec<u16>> = if params.is_empty() {
            vec![vec![0]]
        } else {
            params.to_vec()
        };
        let mut i = 0;
        while i < groups.len() {
            let group = &groups[i];
            let code = group.first().copied().unwrap_or(0);
            let mut consumed = 0usize;
            let pen = self.active_screen_mut();
            match code {
                0 => pen.pen.reset(),
                1 => pen.pen.attrs.bold = true,
                2 => pen.pen.attrs.dim = true,
                3 => pen.pen.attrs.italic = true,
                4 => {
                    let style = group.get(1).copied().unwrap_or(1);
                    pen.pen.attrs.underline = match style {
                        0 => UnderlineStyle::None,
                        1 => UnderlineStyle::Single,
                        2 => UnderlineStyle::Double,
                        3 => UnderlineStyle::Curly,
                        4 => UnderlineStyle::Dotted,
                        5 => UnderlineStyle::Dashed,
                        _ => UnderlineStyle::Single,
                    };
                }
                5 | 6 => pen.pen.attrs.blink = true,
                7 => pen.pen.attrs.reverse = true,
                8 => pen.pen.attrs.hidden = true,
                9 => pen.pen.attrs.strike = true,
                21 => pen.pen.attrs.underline = UnderlineStyle::Double,
                22 => {
                    pen.pen.attrs.bold = false;
                    pen.pen.attrs.dim = false;
                }
                23 => pen.pen.attrs.italic = false,
                24 => pen.pen.attrs.underline = UnderlineStyle::None,
                25 => pen.pen.attrs.blink = false,
                27 => pen.pen.attrs.reverse = false,
                28 => pen.pen.attrs.hidden = false,
                29 => pen.pen.attrs.strike = false,
                30..=37 => pen.pen.fg = Color::Indexed((code - 30) as u8),
                38 => {
                    if let Some((color, used)) = parse_extended_color(&groups, i, true) {
                        pen.pen.fg = color;
                        consumed = used;
                    } else {
                        consumed = malformed_color_tail(&groups, i);
                    }
                }
                39 => pen.pen.fg = Color::Default,
                40..=47 => pen.pen.bg = Color::Indexed((code - 40) as u8),
                48 => {
                    if let Some((color, used)) = parse_extended_color(&groups, i, false) {
                        pen.pen.bg = color;
                        consumed = used;
                    } else {
                        consumed = malformed_color_tail(&groups, i);
                    }
                }
                49 => pen.pen.bg = Color::Default,
                53 => pen.pen.attrs.overline = true,
                55 => pen.pen.attrs.overline = false,
                58 => {
                    if let Some((color, used)) = parse_extended_color(&groups, i, true) {
                        pen.pen.underline_color = color;
                        consumed = used;
                    } else {
                        consumed = malformed_color_tail(&groups, i);
                    }
                }
                59 => pen.pen.underline_color = Color::Default,
                90..=97 => pen.pen.fg = Color::Indexed((code - 90 + 8) as u8),
                100..=107 => pen.pen.bg = Color::Indexed((code - 100 + 8) as u8),
                _ => {}
            }
            i += 1 + consumed;
        }
    }

    /// Drop hyperlink targets no live cell references and keep the map bounded.
    /// Pruning is amortized with a dynamic watermark; when live history would
    /// exceed the hard cap, evict the oldest ids without rescanning every cell.
    fn prune_hyperlinks(&mut self) {
        if self.hyperlinks.len() >= self.next_hyperlink_prune {
            let mut used = std::collections::HashSet::new();
            let mut add_pen = |pen: &Pen| {
                if let Some(id) = pen.hyperlink {
                    used.insert(id);
                }
            };
            for screen in [&self.primary, &self.alt] {
                add_pen(&screen.pen);
                if let Some(saved) = &screen.saved_cursor {
                    add_pen(&saved.pen);
                }
            }
            if let Some(id) = self.current_hyperlink {
                used.insert(id);
            }
            let screens = [&self.primary.lines, &self.alt.lines];
            for lines in screens {
                for line in lines {
                    for cell in &line.cells {
                        if let Some(id) = cell.hyperlink {
                            used.insert(id);
                        }
                    }
                }
            }
            for line in &self.scrollback.lines {
                for cell in &line.cells {
                    if let Some(id) = cell.hyperlink {
                        used.insert(id);
                    }
                }
            }
            self.hyperlinks.retain(|id, _| used.contains(id));
            let hyperlinks = &self.hyperlinks;
            self.hyperlink_ids
                .retain(|_, id| hyperlinks.contains_key(id));
            self.next_hyperlink_prune = self.hyperlinks.len().saturating_mul(2).max(MAX_HYPERLINKS);
        }
        if self.hyperlinks.len() >= MAX_HYPERLINKS {
            // IDs are allocated monotonically, so the smallest ids are the
            // oldest. Leave room for the hyperlink about to be inserted.
            let mut ids: Vec<u32> = self.hyperlinks.keys().copied().collect();
            ids.sort_unstable();
            let excess = self.hyperlinks.len() + 1 - MAX_HYPERLINKS;
            for id in ids.into_iter().take(excess) {
                self.hyperlinks.remove(&id);
            }
            let hyperlinks = &self.hyperlinks;
            self.hyperlink_ids
                .retain(|_, id| hyperlinks.contains_key(id));
        }
    }

    pub(crate) fn osc_dispatch(&mut self, bytes: &[u8]) {
        let text = String::from_utf8_lossy(bytes);
        let mut parts = text.splitn(2, ';');
        let code = parts.next().unwrap_or("");
        let rest = parts.next().unwrap_or("");
        match code {
            "0" | "2" => {
                self.title = rest
                    .chars()
                    .filter(|c| !c.is_control())
                    .take(MAX_TITLE_CHARS)
                    .collect();
            }
            "7" => {
                if let Some(path) = parse_osc7_cwd(rest) {
                    self.cwd = Some(path);
                }
            }
            "8" => {
                let mut it = rest.splitn(2, ';');
                let params = it.next().unwrap_or("");
                let uri = it.next().unwrap_or("");
                let uri: String = uri.chars().filter(|c| !c.is_control()).collect();
                if uri.is_empty() || uri.len() > MAX_HYPERLINK_URI {
                    self.current_hyperlink = None;
                    self.active_screen_mut().pen.hyperlink = None;
                } else {
                    let client_id = params
                        .split(':')
                        .find_map(|p| p.strip_prefix("id="))
                        .filter(|v| {
                            !v.is_empty()
                                && v.len() <= MAX_HYPERLINK_ID
                                && !v.chars().any(char::is_control)
                        });
                    self.prune_hyperlinks();
                    // Client ids are arbitrary strings and must never collide
                    // with internal ids; map them to private ones.
                    let link_id = match client_id {
                        Some(cid) => {
                            if let Some(&id) = self.hyperlink_ids.get(cid) {
                                self.hyperlinks.insert(id, uri);
                                id
                            } else {
                                let id = self.next_hyperlink;
                                self.next_hyperlink = self.next_hyperlink.wrapping_add(1).max(1);
                                self.hyperlinks.insert(id, uri);
                                self.hyperlink_ids.insert(cid.to_string(), id);
                                id
                            }
                        }
                        None => {
                            let id = self.next_hyperlink;
                            self.next_hyperlink = self.next_hyperlink.wrapping_add(1).max(1);
                            self.hyperlinks.insert(id, uri);
                            id
                        }
                    };
                    self.current_hyperlink = Some(link_id);
                    self.active_screen_mut().pen.hyperlink = Some(link_id);
                }
            }
            "10" | "11" | "12" => {
                self.handle_osc_color(code, rest);
            }
            "4" => {
                self.handle_osc_palette(rest);
            }
            "52" => {
                let mut it = rest.splitn(2, ';');
                let _selection = it.next().unwrap_or("c");
                let data = it.next().unwrap_or("");
                if data != "?" {
                    use base64::engine::general_purpose::STANDARD;
                    use base64::Engine as _;
                    // Any program in the pane can reach this: cap size and queue depth.
                    if data.len() <= 1_400_000 && self.clipboard_requests.len() < 4 {
                        if let Ok(decoded) = STANDARD.decode(data) {
                            self.clipboard_requests.push(decoded);
                        }
                    }
                }
            }
            "104" => {
                if rest.is_empty() {
                    self.palette = self.base_palette;
                } else {
                    for idx in rest.split(';').filter_map(|s| s.parse::<usize>().ok()) {
                        if idx < 256 {
                            self.palette[idx] = self.base_palette[idx];
                        }
                    }
                }
                self.mark_colors_dirty();
            }
            "110" => {
                self.fg_override = None;
                self.apply_default_colors();
                self.mark_colors_dirty();
            }
            "111" => {
                self.bg_override = None;
                self.apply_default_colors();
                self.mark_colors_dirty();
            }
            "112" => {
                self.cursor_override = None;
                self.apply_default_colors();
                self.mark_colors_dirty();
            }
            "133" => {
                // Shell integration markers describe the primary shell view;
                // full-screen apps on the alternate screen must not leak
                // markers into primary history.
                if self.alt_active {
                    return;
                }
                // Shell integration markers: mark prompt rows for the UI.
                let marker = rest.chars().next().unwrap_or(' ');
                if matches!(marker, 'A'..='D') {
                    let y = self.cursor_position().1;
                    let absolute = self.scrolled_lines + y as u64;
                    let oldest = self
                        .scrolled_lines
                        .saturating_sub(self.scrollback.len() as u64);
                    if marker == 'A' {
                        self.prompt_markers.push(absolute);
                        self.prompt_markers.retain(|&m| m >= oldest);
                        while self.prompt_markers.len() > 64 {
                            self.prompt_markers.remove(0);
                        }
                    }
                    self.shell_marks.push((marker, absolute));
                    self.shell_marks.retain(|(_, m)| *m >= oldest);
                    while self.shell_marks.len() > 512 {
                        self.shell_marks.remove(0);
                    }
                }
            }
            "633" | "9" | "22" | "777" => {}
            _ => {}
        }
    }

    fn handle_osc_color(&mut self, code: &str, rest: &str) {
        match code {
            "10" => {
                if rest == "?" {
                    let rgb = self.default_fg;
                    self.push_response(format!("\x1b]10;{}\x1b\\", format_rgb_osc(rgb)).as_bytes());
                } else if let Some(rgb) = parse_osc_color(rest) {
                    self.fg_override = Some(rgb);
                    self.apply_default_colors();
                    self.mark_colors_dirty();
                }
            }
            "11" => {
                if rest == "?" {
                    let rgb = self.default_bg;
                    self.push_response(format!("\x1b]11;{}\x1b\\", format_rgb_osc(rgb)).as_bytes());
                } else if let Some(rgb) = parse_osc_color(rest) {
                    self.bg_override = Some(rgb);
                    self.apply_default_colors();
                    self.mark_colors_dirty();
                }
            }
            "12" => {
                if rest == "?" {
                    let rgb = self.cursor_color;
                    self.push_response(format!("\x1b]12;{}\x1b\\", format_rgb_osc(rgb)).as_bytes());
                } else if let Some(rgb) = parse_osc_color(rest) {
                    self.cursor_override = Some(rgb);
                    self.apply_default_colors();
                    self.mark_colors_dirty();
                }
            }
            _ => {}
        }
    }

    fn handle_osc_palette(&mut self, rest: &str) {
        let mut out = String::new();
        let mut changed = false;
        let mut parts = rest.split(';');
        while let Some(idx_str) = parts.next() {
            let Some(spec) = parts.next() else {
                break;
            };
            let Ok(idx) = idx_str.parse::<usize>() else {
                continue;
            };
            if idx >= 256 {
                continue;
            }
            if spec == "?" {
                out.push_str(&format!(
                    "\x1b]4;{};{}\x1b\\",
                    idx,
                    format_rgb_osc(self.palette[idx])
                ));
            } else if let Some(rgb) = parse_osc_color(spec) {
                self.palette[idx] = rgb;
                changed = true;
            }
        }
        if !out.is_empty() {
            self.push_response(out.as_bytes());
        }
        if changed {
            self.mark_colors_dirty();
        }
    }

    pub(crate) fn apc_dispatch(&mut self, bytes: &[u8]) {
        if bytes.first() == Some(&b'G') {
            let cursor = self.cursor_position();
            let absolute = self.scrolled_lines + cursor.1 as u64;
            let advance =
                self.graphics
                    .handle_apc(bytes, cursor, absolute, self.cell_px, self.alt_active);
            let replies = std::mem::take(&mut self.graphics.responses);
            for reply in replies {
                self.push_response(&reply);
            }
            if let Some((cols, rows, true)) = advance {
                let cols_n = self.cols.max(1) as u64;
                let rows_n = self.rows.max(1) as u64;
                let eff_cols = (cols as u64).min(cols_n);
                let eff_rows = (rows.max(1) as u64).min(rows_n);
                let total = cursor.0 as u64 + eff_cols;
                let mut y = cursor.1 as u64 + (eff_rows - 1) + total / cols_n;
                let x = (total % cols_n) as usize;
                let overflow = y.saturating_sub(rows_n - 1).min(rows_n);
                if overflow > 0 {
                    self.scroll_up(overflow as usize);
                    y = y.saturating_sub(overflow).min(rows_n - 1);
                }
                self.set_cursor_absolute(x, y as usize);
            }
            self.dirty = true;
        }
    }

    pub(crate) fn dcs_dispatch(&mut self, bytes: &[u8]) {
        if let Some(query) = bytes.strip_prefix(b"+q") {
            // XTGETTCAP: names and values are hex encoded, one reply per name.
            for name_hex in query.split(|b| *b == b';').filter(|part| !part.is_empty()) {
                let Some(name) = decode_hex(name_hex) else {
                    self.push_response(b"\x1bP0+r\x1b\\");
                    continue;
                };
                let upper = String::from_utf8_lossy(&name).to_ascii_uppercase();
                match xtgettcap_value(&upper) {
                    Some(Some(value)) => {
                        self.push_response(b"\x1bP1+r");
                        self.push_response(&encode_hex(&name));
                        self.push_response(b"=");
                        self.push_response(&encode_hex(value.as_bytes()));
                        self.push_response(b"\x1b\\");
                    }
                    Some(None) => {
                        self.push_response(b"\x1bP1+r");
                        self.push_response(&encode_hex(&name));
                        self.push_response(b"\x1b\\");
                    }
                    None => {
                        self.push_response(b"\x1bP0+r");
                        self.push_response(&encode_hex(&name));
                        self.push_response(b"\x1b\\");
                    }
                }
            }
        }
    }

    /// Encode a key event using the current extended keyboard protocol stack,
    /// falling back to legacy xterm escape sequences when flags are zero.
    pub fn encode_key(&self, input: &KeyInput) -> Vec<u8> {
        let flags = self.keyboard_protocol.flags;
        let special = is_special_key(input.code);
        let has_mods = input.mods != 0;
        if flags != 0
            && ((flags & KB_ALL_KEYS) != 0
                || has_mods
                || special
                || input.event_type != KeyEventType::Press)
        {
            // Disambiguate-only mode must keep sending plain text for shifted
            // printable keys; CSI-u is for genuinely ambiguous combinations.
            // Otherwise typing capitals or symbols breaks in shells like fish.
            if (flags & KB_DISAMBIGUATE) != 0
                && (flags & KB_ALL_KEYS) == 0
                && input.event_type == KeyEventType::Press
                && !special
                && input.mods & !(KEY_MOD_SHIFT | KEY_MOD_CAPS_LOCK | KEY_MOD_NUM_LOCK) == 0
            {
                if let Some(text) = &input.text {
                    if !text.is_empty() && text.chars().all(|ch| !ch.is_control()) {
                        return text.as_bytes().to_vec();
                    }
                }
            }
            // Under disambiguate-only mode the plain Enter, Tab and
            // Backspace keys keep their legacy encoding; only modified
            // presses or the "report all keys" flag use CSI-u. This matters
            // for full-screen shells like fish that enable disambiguation.
            if (flags & KB_ALL_KEYS) == 0 && !has_mods && input.event_type == KeyEventType::Press {
                match input.code {
                    KEY_ENTER => return b"\r".to_vec(),
                    KEY_TAB => return b"\t".to_vec(),
                    KEY_BACKSPACE => return vec![0x7f],
                    _ => {}
                }
            }
            // Functional keys (arrows, Home/End, Insert/Delete/PgUp/PgDn,
            // F1..F12) keep their legacy CSI/SS3 encodings under the inline graphics
            // protocol, with modifier/event subparameters instead of CSI-u.
            if let Some(seq) = encode_extended_special(input, flags, self.app_cursor_keys) {
                return seq;
            }
            return encode_extended_key(input, flags);
        }
        // Application keypad mode (DECKPAM) only affects unmodified keypad
        // keys in legacy mode.
        if input.keypad && self.app_keypad && input.mods == 0 {
            if let Some(seq) = app_keypad_sequence(input) {
                return seq;
            }
            if let Some(seq) = legacy_special(input.code, true, 0) {
                return seq;
            }
        }
        if let Some(text) = &input.text {
            if !text.is_empty() && !(input.mods & (KEY_MOD_CTRL | KEY_MOD_ALT) != 0) {
                return text.as_bytes().to_vec();
            }
        }
        // Legacy encoding.
        let code = input.code;
        if let Some(seq) = legacy_special(code, self.app_cursor_keys, input.mods) {
            return seq;
        }
        if let Some(ch) = input.text.as_ref().and_then(|t| t.chars().next()) {
            if input.mods & KEY_MOD_CTRL != 0 {
                if let Some(byte) = ctrl_byte(ch) {
                    return if input.mods & KEY_MOD_ALT != 0 {
                        vec![0x1b, byte]
                    } else {
                        vec![byte]
                    };
                }
            }
            let mut out = Vec::new();
            if input.mods & KEY_MOD_ALT != 0 {
                out.push(0x1b);
            }
            let mut buf = [0u8; 4];
            out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
            return out;
        }
        if code >= 32 && input.mods == 0 {
            if let Some(ch) = char::from_u32(code) {
                let mut buf = [0u8; 4];
                return ch.encode_utf8(&mut buf).as_bytes().to_vec();
            }
        }
        if input.mods & KEY_MOD_ALT != 0 {
            vec![0x1b]
        } else {
            Vec::new()
        }
    }
}

fn line_is_blank(line: &Line) -> bool {
    line.cells
        .iter()
        .all(|c| c.ch == ' ' && c.extra.is_none() && c.bg == Color::Default)
}

fn decode_hex(bytes: &[u8]) -> Option<Vec<u8>> {
    if bytes.is_empty() || !bytes.len().is_multiple_of(2) {
        return None;
    }
    let nibble = |b: u8| match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    };
    let mut out = Vec::with_capacity(bytes.len() / 2);
    let mut i = 0;
    while i < bytes.len() {
        out.push(nibble(bytes[i])? << 4 | nibble(bytes[i + 1])?);
        i += 2;
    }
    Some(out)
}

fn encode_hex(bytes: &[u8]) -> Vec<u8> {
    const DIGITS: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = Vec::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(DIGITS[(byte >> 4) as usize]);
        out.push(DIGITS[(byte & 0x0f) as usize]);
    }
    out
}

/// XTGETTCAP answers for capabilities Darky really implements. `Some(None)`
/// is a true boolean capability, `Some(Some(value))` a string/number one.
fn xtgettcap_value(name: &str) -> Option<Option<&'static str>> {
    match name {
        "TN" => Some(Some("darky")),
        "CY" => Some(None),
        "RGB" => Some(Some("8/8/8")),
        "TC" => Some(None),
        "SYNC" => Some(None),
        "SMULX" => Some(Some("\x1b[4:%p1%dm")),
        "SETULC" => Some(Some("\x1b[58:2::%p1%d:%p2%d:%p3%dm")),
        "CO" | "COLORS" => Some(Some("256")),
        _ => None,
    }
}

/// A width-2 cell must be followed by its spacer and a spacer must be
/// preceded by its head; blank any orphan left at an edit boundary.
fn normalize_wide(line: &mut Line, pen: &Pen) {
    let len = line.cells.len();
    for i in 0..len {
        let orphan = match line.cells[i].width {
            2 => i + 1 >= len || !line.cells[i + 1].is_spacer(),
            0 => i == 0 || line.cells[i - 1].width != 2,
            _ => false,
        };
        if orphan {
            line.cells[i] = Cell::blank(pen);
        }
    }
}

fn copy_line_segment(
    dst: &mut Line,
    src_cells: &[Cell],
    src_wrapped: bool,
    left: usize,
    right: usize,
    pen: &Pen,
) {
    let width = dst.cells.len().min(src_cells.len());
    let full_width = left == 0 && right >= width;
    let left = left.min(width);
    let right = right.min(width);
    dst.cells[left..right].clone_from_slice(&src_cells[left..right]);
    if full_width {
        dst.wrapped = src_wrapped;
    }
    normalize_wide(dst, pen);
}

fn blank_line_segment(line: &mut Line, left: usize, right: usize, pen: &Pen) {
    let width = line.cells.len();
    let full_width = left == 0 && right >= width;
    let left = left.min(width);
    let right = right.min(width);
    for cell in &mut line.cells[left..right] {
        *cell = Cell::blank(pen);
    }
    if full_width {
        line.wrapped = false;
    }
    normalize_wide(line, pen);
}

fn scroll_region_up(
    lines: &mut [Line],
    top: usize,
    bottom: usize,
    count: usize,
    pen: &Pen,
    left: usize,
    right: usize,
) {
    let rows = lines.len();
    if rows == 0 || top >= rows || bottom >= rows || top > bottom || left >= right {
        return;
    }
    let height = bottom - top + 1;
    let count = count.min(height);
    if count == 0 {
        return;
    }
    if count >= height {
        for line in &mut lines[top..=bottom] {
            blank_line_segment(line, left, right, pen);
        }
        return;
    }
    // Snapshot the source rows so overlapping shifts cannot clobber them.
    let sources: Vec<(Vec<Cell>, bool)> = lines[top + count..=bottom]
        .iter()
        .map(|line| (line.cells.clone(), line.wrapped))
        .collect();
    for (dst, (src_cells, src_wrapped)) in
        lines[top..=bottom - count].iter_mut().zip(sources.iter())
    {
        copy_line_segment(dst, src_cells, *src_wrapped, left, right, pen);
    }
    for line in &mut lines[bottom + 1 - count..=bottom] {
        blank_line_segment(line, left, right, pen);
    }
}

fn scroll_region_down(
    lines: &mut [Line],
    top: usize,
    bottom: usize,
    count: usize,
    pen: &Pen,
    left: usize,
    right: usize,
) {
    let rows = lines.len();
    if rows == 0 || top >= rows || bottom >= rows || top > bottom || left >= right {
        return;
    }
    let height = bottom - top + 1;
    let count = count.min(height);
    if count == 0 {
        return;
    }
    if count >= height {
        for line in &mut lines[top..=bottom] {
            blank_line_segment(line, left, right, pen);
        }
        return;
    }
    let sources: Vec<(Vec<Cell>, bool)> = lines[top..=bottom - count]
        .iter()
        .map(|line| (line.cells.clone(), line.wrapped))
        .collect();
    for (dst, (src_cells, src_wrapped)) in
        lines[top + count..=bottom].iter_mut().zip(sources.iter())
    {
        copy_line_segment(dst, src_cells, *src_wrapped, left, right, pen);
    }
    for line in &mut lines[top..top + count] {
        blank_line_segment(line, left, right, pen);
    }
}

fn parse_params(raw: &[u8]) -> Vec<Vec<u16>> {
    if raw.is_empty() {
        return Vec::new();
    }
    let s = String::from_utf8_lossy(raw);
    let mut out = Vec::new();
    for group in s.split(';') {
        let mut vals = Vec::new();
        for part in group.split(':') {
            let v = if part.is_empty() {
                0
            } else {
                part.parse::<u64>()
                    .map(|value| value.min(u16::MAX as u64) as u16)
                    .unwrap_or(0)
            };
            vals.push(v);
        }
        out.push(vals);
    }
    out
}

/// How many following semicolon groups belong to a malformed/incomplete
/// extended colour (`38;5`, `38;2;r;g`, out-of-range channels). Without this
/// the leftover numbers would be reinterpreted as unrelated SGR attributes.
fn malformed_color_tail(groups: &[Vec<u16>], index: usize) -> usize {
    let Some(group) = groups.get(index) else {
        return 0;
    };
    if group.len() != 1 {
        return 0;
    }
    let remaining = groups.len().saturating_sub(index + 1);
    match groups.get(index + 1).and_then(|g| g.first()).copied() {
        Some(2) => remaining.min(4),
        Some(5) => remaining.min(2),
        _ => remaining.min(1),
    }
}

fn parse_extended_color(groups: &[Vec<u16>], index: usize, _fg: bool) -> Option<(Color, usize)> {
    let channel = |value: u16| (value <= 255).then_some(value as u8);
    let group = groups.get(index)?;
    let mode = group.get(1).copied();
    if let Some(mode) = mode {
        match mode {
            2 => {
                if group.len() >= 6 {
                    return Some((
                        Color::Rgb(channel(group[3])?, channel(group[4])?, channel(group[5])?),
                        0,
                    ));
                }
                if group.len() >= 5 {
                    return Some((
                        Color::Rgb(channel(group[2])?, channel(group[3])?, channel(group[4])?),
                        0,
                    ));
                }
            }
            5 => {
                if let Some(v) = group.get(2) {
                    return Some((Color::Indexed(channel(*v)?), 0));
                }
            }
            _ => {}
        }
        // A colon-separated colour group is complete in itself; malformed
        // subparameters must not fall through and reinterpret following
        // semicolon groups as its arguments.
        return None;
    }
    // Semicolon form: 38;5;n or 38;2;r;g;b
    let mode = groups.get(index + 1)?.first().copied()?;
    match mode {
        5 => {
            let idx = channel(groups.get(index + 2)?.first().copied()?)?;
            Some((Color::Indexed(idx), 2))
        }
        2 => {
            let r = channel(groups.get(index + 2)?.first().copied()?)?;
            let g = channel(groups.get(index + 3)?.first().copied()?)?;
            let b = channel(groups.get(index + 4)?.first().copied()?)?;
            Some((Color::Rgb(r, g, b), 4))
        }
        _ => None,
    }
}

fn is_special_key(code: u32) -> bool {
    matches!(
        code,
        KEY_ESCAPE
            | KEY_ENTER
            | KEY_TAB
            | KEY_BACKSPACE
            | KEY_INSERT
            | KEY_DELETE
            | KEY_LEFT
            | KEY_RIGHT
            | KEY_UP
            | KEY_DOWN
            | KEY_PAGE_UP
            | KEY_PAGE_DOWN
            | KEY_HOME
            | KEY_END
    ) || (57364..=57375).contains(&code)
}

/// Legacy-compatible encoding for functional keys under the extended keyboard
/// protocol: CSI/SS3 sequences with `;modifier:event` subparameters.
fn encode_extended_special(input: &KeyInput, flags: u8, app_cursor: bool) -> Option<Vec<u8>> {
    let code = input.code;
    let tilde = match code {
        KEY_INSERT => Some(2),
        KEY_DELETE => Some(3),
        KEY_PAGE_UP => Some(5),
        KEY_PAGE_DOWN => Some(6),
        57368 => Some(15),
        57369 => Some(17),
        57370 => Some(18),
        57371 => Some(19),
        57372 => Some(20),
        57373 => Some(21),
        57374 => Some(23),
        57375 => Some(24),
        _ => None,
    };
    let final_byte = match code {
        57364 => Some(b'P'),
        57365 => Some(b'Q'),
        57366 => Some(b'R'),
        57367 => Some(b'S'),
        KEY_UP => Some(b'A'),
        KEY_DOWN => Some(b'B'),
        KEY_RIGHT => Some(b'C'),
        KEY_LEFT => Some(b'D'),
        KEY_HOME => Some(b'H'),
        KEY_END => Some(b'F'),
        _ => None,
    };
    if tilde.is_none() && final_byte.is_none() {
        return None;
    }
    let modifier = 1 + input.mods as u16;
    let report_events = flags & KB_REPORT_EVENTS != 0;
    let event = match input.event_type {
        KeyEventType::Press => 1,
        KeyEventType::Repeat => 2,
        KeyEventType::Release => 3,
    };
    let mut suffix = String::new();
    if input.mods != 0 || report_events {
        suffix.push(';');
        suffix.push_str(&modifier.to_string());
        if report_events {
            suffix.push(':');
            suffix.push_str(&event.to_string());
        }
    }
    if let Some(number) = tilde {
        return Some(format!("\x1b[{number}{suffix}~").into_bytes());
    }
    let final_byte = final_byte?;
    let is_function_key = (57364..=57367).contains(&code);
    if !suffix.is_empty() {
        let mut out = format!("\x1b[1{suffix}").into_bytes();
        out.push(final_byte);
        Some(out)
    } else if app_cursor || is_function_key {
        Some(vec![0x1b, b'O', final_byte])
    } else {
        Some(vec![0x1b, b'[', final_byte])
    }
}

/// SS3 sequences for numeric/operator keypad keys in application keypad mode.
fn app_keypad_sequence(input: &KeyInput) -> Option<Vec<u8>> {
    if input.code == KEY_ENTER {
        return Some(b"\x1bOM".to_vec());
    }
    let ch = match input.code {
        48..=57 => char::from_u32(input.code)?,
        _ => input.text.as_deref()?.chars().next()?,
    };
    let byte = match ch {
        '0'..='9' => b'p' + (ch as u8 - b'0'),
        '.' => b'n',
        '/' => b'o',
        '*' => b'j',
        '-' => b'm',
        '+' => b'k',
        '\r' | '\n' => b'M',
        _ => return None,
    };
    Some(vec![0x1b, b'O', byte])
}

fn encode_extended_key(input: &KeyInput, flags: u8) -> Vec<u8> {
    let mut seq = String::from("\x1b[");
    seq.push_str(&input.code.to_string());
    if flags & KB_ALTERNATE_KEYS != 0 && (input.shifted.is_some() || input.base_layout.is_some()) {
        seq.push(':');
        if let Some(shifted) = input.shifted {
            seq.push_str(&shifted.to_string());
        }
        if let Some(base) = input.base_layout {
            seq.push(':');
            seq.push_str(&base.to_string());
        }
    }
    let modifiers = 1u16 + input.mods as u16;
    let event_type = match input.event_type {
        KeyEventType::Press => 1,
        KeyEventType::Repeat => 2,
        KeyEventType::Release => 3,
    };
    let mut wrote_modifiers = false;
    if flags & KB_REPORT_EVENTS != 0 || input.mods != 0 || input.event_type != KeyEventType::Press {
        seq.push(';');
        seq.push_str(&modifiers.to_string());
        if flags & KB_REPORT_EVENTS != 0 {
            seq.push(':');
            seq.push_str(&event_type.to_string());
        }
        wrote_modifiers = true;
    }
    if flags & KB_ASSOCIATED_TEXT != 0 && input.event_type != KeyEventType::Release {
        if let Some(text) = &input.text {
            if !text.is_empty() {
                if !wrote_modifiers {
                    seq.push_str(if flags & KB_REPORT_EVENTS != 0 {
                        ";1:1"
                    } else {
                        ";1"
                    });
                }
                seq.push(';');
                for (i, ch) in text.chars().enumerate() {
                    if i > 0 {
                        seq.push(':');
                    }
                    seq.push_str(&(ch as u32).to_string());
                }
            }
        }
    }
    seq.push('u');
    seq.into_bytes()
}

fn ctrl_byte(ch: char) -> Option<u8> {
    match ch {
        'a'..='z' => Some(ch as u8 - b'a' + 1),
        'A'..='Z' => Some(ch as u8 - b'A' + 1),
        '@' | ' ' | '2' => Some(0x00),
        '[' | '3' => Some(0x1b),
        '\\' | '4' => Some(0x1c),
        ']' | '5' => Some(0x1d),
        '^' | '6' => Some(0x1e),
        '_' | '/' | '7' => Some(0x1f),
        '8' | '?' => Some(0x7f),
        _ => None,
    }
}

fn legacy_special(code: u32, app_cursor: bool, mods: u8) -> Option<Vec<u8>> {
    let modifier = 1 + mods as u16;
    // Tilde-style keys (Insert/Delete/PageUp/PageDown/F5..F12).
    let tilde = match code {
        KEY_INSERT => Some(2),
        KEY_DELETE => Some(3),
        KEY_PAGE_UP => Some(5),
        KEY_PAGE_DOWN => Some(6),
        57368 => Some(15),
        57369 => Some(17),
        57370 => Some(18),
        57371 => Some(19),
        57372 => Some(20),
        57373 => Some(21),
        57374 => Some(23),
        57375 => Some(24),
        _ => None,
    };
    if let Some(number) = tilde {
        return Some(if mods == 0 {
            format!("\x1b[{number}~").into_bytes()
        } else {
            format!("\x1b[{number};{modifier}~").into_bytes()
        });
    }
    // SS3-style keys: F1..F4 and cursor/home/end in application mode.
    let final_byte = match code {
        57364 => b'P',
        57365 => b'Q',
        57366 => b'R',
        57367 => b'S',
        KEY_UP => b'A',
        KEY_DOWN => b'B',
        KEY_RIGHT => b'C',
        KEY_LEFT => b'D',
        KEY_HOME => b'H',
        KEY_END => b'F',
        _ => return None,
    };
    let is_function_key = (57364..=57367).contains(&code);
    if mods != 0 {
        let mut out = format!("\x1b[1;{modifier}").into_bytes();
        out.push(final_byte);
        Some(out)
    } else if app_cursor || is_function_key {
        Some(vec![0x1b, b'O', final_byte])
    } else {
        Some(vec![0x1b, b'[', final_byte])
    }
}

fn parse_osc_color(spec: &str) -> Option<Rgb> {
    let spec = spec.trim();
    if let Some(hex) = spec.strip_prefix('#') {
        if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            return Some([r, g, b]);
        }
        if spec == "#?" {
            return None;
        }
    }
    if let Some(rest) = spec.strip_prefix("rgb:") {
        let parts: Vec<&str> = rest.split('/').collect();
        if parts.len() == 3 {
            let scale = |s: &str| -> Option<u8> {
                if s.is_empty() || s.len() > 4 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return None;
                }
                let value = u32::from_str_radix(s, 16).ok()?;
                let max = (1u32 << (4 * s.len())) - 1;
                Some(((value * 255 + max / 2) / max) as u8)
            };
            return Some([scale(parts[0])?, scale(parts[1])?, scale(parts[2])?]);
        }
    }
    None
}

fn format_rgb_osc(rgb: Rgb) -> String {
    format!(
        "rgb:{:04x}/{:04x}/{:04x}",
        rgb[0] as u16 * 257,
        rgb[1] as u16 * 257,
        rgb[2] as u16 * 257
    )
}

/// Parse an OSC 7 working-directory payload, rejecting control bytes.
pub fn parse_osc7_cwd(rest: &str) -> Option<String> {
    if rest.is_empty() {
        return None;
    }
    let path = if let Some(after_scheme) = rest.strip_prefix("file://") {
        let slash = after_scheme.find('/')?;
        &after_scheme[slash..]
    } else {
        rest
    };
    if !path.starts_with('/') {
        return None;
    }
    let decoded = percent_decode(path);
    if !decoded.starts_with('/') || decoded.chars().any(|c| c == '\0' || c.is_control()) {
        return None;
    }
    Some(decoded)
}

fn percent_decode(s: &str) -> String {
    fn hex(b: u8) -> Option<u8> {
        match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        }
    }
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push(h << 4 | l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn default_palette() -> [Rgb; 256] {
    let mut pal = [[0u8; 3]; 256];
    let ansi16: [Rgb; 16] = [
        [0, 0, 0],
        [205, 49, 49],
        [13, 188, 121],
        [229, 229, 16],
        [36, 114, 200],
        [188, 63, 188],
        [17, 168, 205],
        [229, 229, 229],
        [102, 102, 102],
        [241, 76, 76],
        [35, 209, 139],
        [245, 245, 67],
        [59, 142, 234],
        [214, 112, 214],
        [41, 184, 219],
        [255, 255, 255],
    ];
    for (slot, rgb) in pal.iter_mut().zip(ansi16) {
        *slot = rgb;
    }
    let levels: [u8; 6] = [0, 95, 135, 175, 215, 255];
    for (i, slot) in pal.iter_mut().enumerate().take(232).skip(16) {
        let idx = i - 16;
        let r = levels[idx / 36];
        let g = levels[(idx / 6) % 6];
        let b = levels[idx % 6];
        *slot = [r, g, b];
    }
    for (i, slot) in pal.iter_mut().enumerate().skip(232) {
        let v = (8 + (i - 232) * 10) as u8;
        *slot = [v, v, v];
    }
    pal
}
