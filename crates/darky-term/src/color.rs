//! Colours, attributes and cells used by the native terminal grid.

pub type Rgb = [u8; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Color {
    Default,
    Indexed(u8),
    Rgb(u8, u8, u8),
}

impl Color {
    pub fn rgb(rgb: Rgb) -> Self {
        Self::Rgb(rgb[0], rgb[1], rgb[2])
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UnderlineStyle {
    #[default]
    None,
    Single,
    Double,
    Curly,
    Dotted,
    Dashed,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Attrs {
    pub bold: bool,
    pub dim: bool,
    pub italic: bool,
    pub underline: UnderlineStyle,
    pub blink: bool,
    pub reverse: bool,
    pub hidden: bool,
    pub strike: bool,
    pub overline: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pen {
    pub fg: Color,
    pub bg: Color,
    pub underline_color: Color,
    pub attrs: Attrs,
    pub hyperlink: Option<u32>,
}

impl Default for Pen {
    fn default() -> Self {
        Self {
            fg: Color::Default,
            bg: Color::Default,
            underline_color: Color::Default,
            attrs: Attrs::default(),
            hyperlink: None,
        }
    }
}

impl Pen {
    pub fn reset(&mut self) {
        let link = self.hyperlink;
        *self = Self::default();
        self.hyperlink = link;
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    /// Extra zero-width codepoints (combining marks, ZWJ sequences, emoji
    /// variation selectors) attached to the base glyph.
    pub extra: Option<Box<str>>,
    /// 1 for normal cells, 2 for the head of a wide cell, 0 for its spacer.
    pub width: u8,
    pub fg: Color,
    pub bg: Color,
    pub underline_color: Color,
    pub attrs: Attrs,
    pub hyperlink: Option<u32>,
}

impl Default for Cell {
    fn default() -> Self {
        Self::blank(&Pen::default())
    }
}

impl Cell {
    pub fn blank(pen: &Pen) -> Self {
        Self {
            ch: ' ',
            extra: None,
            width: 1,
            fg: pen.fg,
            bg: pen.bg,
            underline_color: pen.underline_color,
            attrs: pen.attrs,
            hyperlink: pen.hyperlink,
        }
    }

    pub fn from_pen(pen: &Pen) -> Self {
        Self::blank(pen)
    }

    pub fn text(&self) -> String {
        let mut out = String::new();
        if self.width != 0 {
            out.push(self.ch);
            if let Some(extra) = &self.extra {
                out.push_str(extra);
            }
        }
        out
    }

    pub fn append_extra(&mut self, ch: char) {
        const MAX_EXTRA_BYTES: usize = 64;
        let current_len = self.extra.as_deref().map_or(0, str::len);
        if current_len + ch.len_utf8() > MAX_EXTRA_BYTES {
            return;
        }
        let mut text = self
            .extra
            .take()
            .map(|s| s.into_string())
            .unwrap_or_default();
        text.push(ch);
        self.extra = Some(text.into_boxed_str());
    }

    pub fn is_spacer(&self) -> bool {
        self.width == 0
    }
}
