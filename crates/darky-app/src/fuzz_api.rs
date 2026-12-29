//! Minimal fuzz entrypoints exposed only when the `fuzzing` feature is enabled.
//!
//! These wrappers keep parser/decoder boundaries reachable from the standalone
//! `fuzz/` crate without widening the normal public API.

/// Decode a PNG image with the app's dimension and size limits.
pub fn decode_png(bytes: &[u8]) -> Option<(u32, u32, usize)> {
    super::decode_png_rgba(bytes).map(|(w, h, rgba)| (w, h, rgba.len()))
}

/// Decode a `file://` URI or plain path into a local filesystem path.
pub fn decode_file_uri(uri: &str) -> Option<String> {
    super::file_uri_to_path(uri)
}

/// Decode a dropped `file://` URI/path and shell-quote it for the PTY.
pub fn quote_file_uri(uri: &str) -> Option<String> {
    let path = super::file_uri_to_path(uri)?;
    Some(super::shell_quote_path(std::path::Path::new(&path)))
}

/// Percent-decode arbitrary bytes from a URI string.
pub fn percent_decode(raw: &str) -> Vec<u8> {
    super::percent_decode(raw)
}

/// Canonicalize a user-supplied keybinding shortcut string.
pub fn normalize_shortcut_input(raw: &str) -> String {
    super::normalize_shortcut(raw)
}
