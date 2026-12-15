//! Native terminal emulation core used by the Darky GPU renderer.
//!
//! This crate contains no windowing or GPU dependencies so it can be tested
//! headlessly and reused by the native app and CLI tools.

pub mod color;
pub mod grid;
pub mod kitty_graphics;
pub mod parser;
pub mod terminal;

pub use color::{Attrs, Cell, Color, Pen, Rgb, UnderlineStyle};
pub use grid::{Line, SavedCursor, Screen, Scrollback};
pub use kitty_graphics::{Image, KittyGraphics, Placement};
pub use parser::Parser;
pub use terminal::{
    CursorShape, KeyEventType, KeyInput, MouseEncoding, MouseMode, Terminal, TerminalEvent,
};
