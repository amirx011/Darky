//! Native terminal emulation core used by the Darky GPU renderer.
//!
//! This crate contains no windowing or GPU dependencies so it can be tested
//! headlessly and reused by the native app and CLI tools.

#![forbid(unsafe_code)]

pub mod color;
pub mod grid;
pub mod inline_graphics;
pub mod parser;
pub mod terminal;

pub use color::{Attrs, Cell, Color, Pen, Rgb, UnderlineStyle};
pub use grid::{Line, SavedCursor, Screen, Scrollback};
pub use inline_graphics::{Image, InlineGraphics, Placement};
pub use parser::Parser;
pub use terminal::{
    CursorShape, KeyEventType, KeyInput, MouseEncoding, MouseMode, Terminal, TerminalEvent,
};
