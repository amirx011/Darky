//! Screen lines and cursor state.

use crate::color::{Cell, Pen};
use std::collections::VecDeque;

#[derive(Clone, Debug)]
pub struct Line {
    pub cells: Vec<Cell>,
    pub wrapped: bool,
}

impl Line {
    pub fn new(cols: usize, pen: &Pen) -> Self {
        Self {
            cells: vec![Cell::blank(pen); cols],
            wrapped: false,
        }
    }

    pub fn resize(&mut self, cols: usize, pen: &Pen) {
        if cols == self.cells.len() {
            return;
        }
        if cols < self.cells.len() {
            // Never leave half of a wide cell behind.
            if self.cells.get(cols).map(|c| c.is_spacer()).unwrap_or(false) && cols > 0 {
                self.cells[cols - 1] = Cell::blank(pen);
            }
            self.cells.truncate(cols);
        } else {
            self.cells.resize(cols, Cell::blank(pen));
        }
    }

    pub fn clear(&mut self, pen: &Pen) {
        for cell in &mut self.cells {
            *cell = Cell::blank(pen);
        }
        self.wrapped = false;
    }
}

#[derive(Clone, Debug)]
pub struct SavedCursor {
    pub x: usize,
    pub y: usize,
    pub pen: Pen,
    pub wrap_next: bool,
    pub origin_mode: bool,
    pub charset_g0: usize,
    pub charset_g1: usize,
    pub active_charset: usize,
}

#[derive(Clone, Debug)]
pub struct Screen {
    pub lines: Vec<Line>,
    pub cursor_x: usize,
    pub cursor_y: usize,
    pub pen: Pen,
    pub wrap_next: bool,
    pub scroll_top: usize,
    pub scroll_bottom: usize,
    pub saved_cursor: Option<SavedCursor>,
    pub origin_mode: bool,
    /// G0/G1 charset slots: 0 = ASCII, 1 = DEC special graphics.
    pub charset_g0: usize,
    pub charset_g1: usize,
    /// Currently selected GL slot: 0 = G0, 1 = G1.
    pub active_charset: usize,
}

impl Screen {
    pub fn new(cols: usize, rows: usize, pen: &Pen) -> Self {
        Self {
            lines: (0..rows).map(|_| Line::new(cols, pen)).collect(),
            cursor_x: 0,
            cursor_y: 0,
            pen: *pen,
            wrap_next: false,
            scroll_top: 0,
            scroll_bottom: rows.saturating_sub(1),
            saved_cursor: None,
            origin_mode: false,
            charset_g0: 0,
            charset_g1: 0,
            active_charset: 0,
        }
    }

    pub fn cols(&self) -> usize {
        self.lines.first().map(|l| l.cells.len()).unwrap_or(0)
    }

    pub fn rows(&self) -> usize {
        self.lines.len()
    }

    pub fn resize(&mut self, cols: usize, rows: usize, pen: &Pen) {
        for line in &mut self.lines {
            line.resize(cols, pen);
        }
        if rows < self.lines.len() {
            self.lines.truncate(rows);
        } else {
            while self.lines.len() < rows {
                self.lines.push(Line::new(cols, pen));
            }
        }
        self.cursor_x = self.cursor_x.min(cols.saturating_sub(1));
        self.cursor_y = self.cursor_y.min(rows.saturating_sub(1));
        if let Some(saved) = &mut self.saved_cursor {
            saved.x = saved.x.min(cols.saturating_sub(1));
            saved.y = saved.y.min(rows.saturating_sub(1));
        }
        self.scroll_top = 0;
        self.scroll_bottom = rows.saturating_sub(1);
        self.wrap_next = false;
    }
}

pub struct Scrollback {
    pub lines: VecDeque<Line>,
    pub limit: usize,
}

impl Scrollback {
    pub fn new(limit: usize) -> Self {
        Self {
            lines: VecDeque::new(),
            limit,
        }
    }

    pub fn push(&mut self, mut line: Line) {
        if self.limit == 0 {
            return;
        }
        // Trailing default blanks carry no information; dropping them keeps
        // empty and short lines from costing a full row of cells each.
        let blank = Cell::default();
        while line.cells.last() == Some(&blank) {
            line.cells.pop();
        }
        self.lines.push_back(line);
        while self.lines.len() > self.limit {
            self.lines.pop_front();
        }
    }

    pub fn len(&self) -> usize {
        self.lines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lines.is_empty()
    }
}
