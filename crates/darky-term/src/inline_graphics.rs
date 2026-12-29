//! Inline graphics protocol (APC `G`) parser and image store.

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use std::collections::HashMap;
use std::io::Cursor;

const MAX_IMAGE_DIM: u32 = 16_384;
const MAX_IMAGE_BYTES: usize = 128 * 1024 * 1024; // one RGBA image
const MAX_TOTAL_BYTES: usize = 320 * 1024 * 1024; // all images in one terminal
const MAX_PAYLOAD_B64: usize = 180 * 1024 * 1024; // chunked transfer in flight
const MAX_PLACEMENTS: usize = 1024; // per terminal, oldest evicted first
const MAX_IMAGES: usize = 512; // bounded image table (tiny 1×1 images)
const MAX_CONTROL_BYTES: usize = 4096; // APC control section before ';'
const MAX_CONTROL_ENTRIES: usize = 64;

#[derive(Clone, Debug)]
pub struct Image {
    pub id: u32,
    pub width: u32,
    pub height: u32,
    /// Bumped whenever the pixels are replaced so the GPU copy gets refreshed.
    pub generation: u64,
    /// Tightly packed RGBA8 pixels.
    pub pixels: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct Placement {
    pub image_id: u32,
    pub placement_id: u32,
    /// Anchor cell (top-left) at the time the placement was created.
    pub cell_x: usize,
    pub cell_y: usize,
    /// Absolute line (scrollback + screen) at creation time, so the image
    /// scrolls with the text and stays put while output arrives.
    pub abs_row: u64,
    /// Pixel offsets inside the anchor cell.
    pub x_offset: i32,
    pub y_offset: i32,
    /// Requested size in cells; 0 means natural pixel size.
    pub cols: u32,
    pub rows: u32,
    /// Source rectangle in image pixels.
    pub src_x: u32,
    pub src_y: u32,
    pub src_w: u32,
    pub src_h: u32,
    pub z_index: i32,
    pub cursor_moved: bool,
    /// Whether the placement belongs to the alternate screen.
    pub alt_screen: bool,
    /// Alternate-screen placements that scrolled off the screen stay in the
    /// table (so id-based deletes/eviction remain consistent) but are not drawn.
    pub hidden: bool,
}

#[derive(Default, Debug)]
struct ChunkState {
    control: Vec<(String, String)>,
    payload: String,
}

#[derive(Default, Debug)]
pub struct InlineGraphics {
    next_placement_id: u32,
    next_image_id: u32,
    next_generation: u64,
    pub images: HashMap<u32, Image>,
    /// Running sum of `pixels.len()` across `images` (avoids O(n) scans).
    total_bytes: usize,
    pub placements: Vec<Placement>,
    chunk: Option<ChunkState>,
    /// Set after a fatal chunk error; further chunks are ignored until `m=0`.
    chunk_aborted: bool,
    /// Responses to bytes written back to the PTY.
    pub responses: Vec<Vec<u8>>,
}

impl InlineGraphics {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.images.clear();
        self.total_bytes = 0;
        self.placements.clear();
        self.chunk = None;
        self.chunk_aborted = false;
    }

    fn remove_image(&mut self, id: u32) {
        if let Some(image) = self.images.remove(&id) {
            self.total_bytes = self.total_bytes.saturating_sub(image.pixels.len());
        }
    }

    fn next_image_id(&mut self) -> u32 {
        self.next_image_id = self.next_image_id.wrapping_add(1).max(1);
        while self.images.contains_key(&self.next_image_id) {
            self.next_image_id = self.next_image_id.wrapping_add(1).max(1);
        }
        self.next_image_id
    }

    fn next_placement_id(&mut self) -> u32 {
        self.next_placement_id = self.next_placement_id.wrapping_add(1).max(1);
        self.next_placement_id
    }

    fn reply(&mut self, id: Option<u32>, quiet: u8, ok: bool, message: &str) {
        if (ok && quiet >= 1) || (!ok && quiet >= 2) {
            return;
        }
        let mut out = Vec::new();
        out.extend_from_slice(b"\x1b_G");
        if let Some(id) = id {
            out.extend_from_slice(format!("i={id};").as_bytes());
        }
        out.extend_from_slice(message.as_bytes());
        out.extend_from_slice(b"\x1b\\");
        self.responses.push(out);
    }

    /// Parse an APC payload (without the leading `ESC _` or trailing `ESC \`).
    /// `cursor` is the current cursor cell, used to anchor placements.
    /// Returns `(cols, rows, move_cursor)` when this command created a
    /// placement; `cols`/`rows` are the effective cell size (a request of 0
    /// means the natural pixel size converted with `cell_px`).
    pub fn handle_apc(
        &mut self,
        payload: &[u8],
        cursor: (usize, usize),
        abs_row: u64,
        cell_px: (u32, u32),
        alt_screen: bool,
    ) -> Option<(u32, u32, bool)> {
        if payload.first() != Some(&b'G') {
            return None;
        }
        let body = &payload[1..];
        let (control_bytes, data_bytes) = match body.iter().position(|&b| b == b';') {
            Some(idx) => (&body[..idx], &body[idx + 1..]),
            None => (body, &[][..]),
        };
        if control_bytes.len() > MAX_CONTROL_BYTES {
            self.chunk = None;
            let quiet = control_text_quiet(control_bytes);
            let more = control_text_more(control_bytes);
            if more {
                self.chunk_aborted = true;
            }
            self.reply(None, quiet, false, "EFBIG:control too large");
            return None;
        }
        let control_text = String::from_utf8_lossy(control_bytes);
        let mut control: Vec<(String, String)> = Vec::new();
        for part in control_text.split(',').filter(|part| !part.is_empty()) {
            let Some((k, v)) = part.split_once('=') else {
                continue;
            };
            if control.len() >= MAX_CONTROL_ENTRIES {
                self.chunk = None;
                let quiet = control_value(&control, "q")
                    .and_then(|v| v.parse::<u8>().ok())
                    .unwrap_or(0);
                let more = control_value(&control, "m")
                    .and_then(|v| v.parse::<u8>().ok())
                    .is_some_and(|v| v == 1);
                if more {
                    self.chunk_aborted = true;
                }
                self.reply(None, quiet, false, "EINVAL:too many control keys");
                return None;
            }
            control.push((k.trim().to_string(), v.trim().to_string()));
        }
        let mut quiet = control
            .iter()
            .find(|(k, _)| k == "q")
            .and_then(|(_, v)| v.parse::<u8>().ok())
            .unwrap_or(0);
        let more = control
            .iter()
            .find(|(k, _)| k == "m")
            .and_then(|(_, v)| v.parse::<u8>().ok())
            .map(|v| v == 1)
            .unwrap_or(false);

        if self.chunk_aborted {
            if !more {
                self.chunk_aborted = false;
            }
            return None;
        }

        // A new command abandons any unfinished chunked transfer, but a
        // continuation chunk repeating the same control values (such as
        // `a=T` alongside `m=1`) keeps the active transfer alive.
        if self.chunk.is_some() {
            let action_conflict = control
                .iter()
                .find(|(k, _)| k == "a")
                .is_some_and(|(_, v)| {
                    let existing = self
                        .chunk
                        .as_ref()
                        .and_then(|c| c.control.iter().find(|(ck, _)| ck == "a"))
                        .map(|(_, old)| old.as_str())
                        .unwrap_or("t");
                    v != existing
                });
            let control_conflict = control.iter().any(|(k, v)| {
                k != "m"
                    && self
                        .chunk
                        .as_ref()
                        .and_then(|c| c.control.iter().find(|(ck, _)| ck == k))
                        .is_some_and(|(_, old)| old != v)
            });
            if action_conflict || control_conflict {
                self.chunk = None;
            }
        }

        let data = String::from_utf8_lossy(data_bytes);
        let state = self.chunk.get_or_insert_with(ChunkState::default);
        if state.control.is_empty() {
            state.control = control.clone();
        }
        state.payload.push_str(&data);
        if state.payload.len() > MAX_PAYLOAD_B64 {
            self.chunk = None;
            self.chunk_aborted = true;
            self.reply(None, quiet, false, "EFBIG:payload too large");
            return None;
        }
        if more {
            return None;
        }
        let state = self.chunk.take().unwrap_or_default();
        let control = if control.is_empty() {
            state.control
        } else {
            // Later chunks may carry extra keys (e.g. m only).
            let mut merged = state.control;
            for (k, v) in control {
                if k != "m" {
                    merged.retain(|(existing, _)| existing != &k);
                    merged.push((k, v));
                }
            }
            merged
        };
        let payload = state.payload;

        let get = |key: &str| -> Option<&str> { control_value(&control, key) };
        // The quiet flag may only have been given on the first chunk, so read
        // it from the merged control block before replying.
        quiet = get("q").and_then(|v| v.parse::<u8>().ok()).unwrap_or(quiet);
        let action = get("a").unwrap_or("t");
        let format = get("f").and_then(|v| v.parse::<u32>().ok()).unwrap_or(32);
        let transmit = get("t").unwrap_or("d");
        let image_id = get("i").and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
        let placement_id = get("p").and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
        let requested_cols = get("c").and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
        let requested_rows = get("r").and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
        let x_offset = get("x").and_then(|v| v.parse::<i32>().ok()).unwrap_or(0);
        let y_offset = get("y").and_then(|v| v.parse::<i32>().ok()).unwrap_or(0);
        let z_index = get("z").and_then(|v| v.parse::<i32>().ok()).unwrap_or(0);
        let src_x = get("X").and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
        let src_y = get("Y").and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
        let src_w = get("w").and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
        let src_h = get("h").and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
        // `C=1` keeps the cursor where it is; the default (0) moves it
        // to the cell after the image.
        let cursor_moved = get("C").and_then(|v| v.parse::<u8>().ok()).unwrap_or(0) != 1;
        let mut created = None;

        match action {
            "q" => {
                let id = if image_id == 0 { None } else { Some(image_id) };
                self.reply(id, quiet, true, "OK");
            }
            "t" | "T" => {
                if transmit != "d" {
                    let id = if image_id == 0 { None } else { Some(image_id) };
                    self.reply(id, quiet, false, "ENOTSUP:only direct transmission");
                    return None;
                }
                let bytes = match STANDARD.decode(payload.as_bytes()) {
                    Ok(bytes) => bytes,
                    Err(_) => {
                        let id = if image_id == 0 { None } else { Some(image_id) };
                        self.reply(id, quiet, false, "EBADB64:invalid base64 payload");
                        return None;
                    }
                };
                let decoded = match format {
                    24 | 32 => decode_raw(&bytes, format, get("s"), get("v")),
                    100 => decode_png(&bytes),
                    _ => None,
                };
                let Some((width, height, pixels)) = decoded else {
                    let id = if image_id == 0 { None } else { Some(image_id) };
                    self.reply(id, quiet, false, "EDECODE:could not decode image");
                    return None;
                };
                let id = if image_id != 0 {
                    image_id
                } else {
                    self.next_image_id()
                };
                let existing = self
                    .images
                    .get(&id)
                    .map(|img| img.pixels.len())
                    .unwrap_or(0);
                let used = self.total_bytes.saturating_sub(existing);
                if self.images.len() >= MAX_IMAGES && !self.images.contains_key(&id) {
                    self.reply(Some(id), quiet, false, "ENOSPC:too many images");
                    return None;
                }
                if used.saturating_add(pixels.len()) > MAX_TOTAL_BYTES {
                    self.reply(Some(id), quiet, false, "ENOSPC:image quota exceeded");
                    return None;
                }
                self.next_generation += 1;
                self.total_bytes = used.saturating_add(pixels.len());
                self.images.insert(
                    id,
                    Image {
                        id,
                        width,
                        height,
                        generation: self.next_generation,
                        pixels,
                    },
                );
                if action == "T" {
                    let size = self.put_placement(
                        id,
                        placement_id,
                        cursor,
                        abs_row,
                        x_offset,
                        y_offset,
                        requested_cols,
                        requested_rows,
                        src_x,
                        src_y,
                        src_w,
                        src_h,
                        z_index,
                        cursor_moved,
                        cell_px,
                        alt_screen,
                    );
                    created = Some((size, cursor_moved));
                }
                // Always report the id, including the one assigned here, so
                // the client can place the image later with `a=p`.
                self.reply(Some(id), quiet, true, "OK");
            }
            "p" => {
                if image_id == 0 {
                    self.reply(None, quiet, false, "EINVAL:image id required");
                    return None;
                }
                let id = image_id;
                if !self.images.contains_key(&id) {
                    self.reply(Some(id), quiet, false, "ENOENT:unknown image");
                    return None;
                }
                let size = self.put_placement(
                    id,
                    placement_id,
                    cursor,
                    abs_row,
                    x_offset,
                    y_offset,
                    requested_cols,
                    requested_rows,
                    src_x,
                    src_y,
                    src_w,
                    src_h,
                    z_index,
                    cursor_moved,
                    cell_px,
                    alt_screen,
                );
                created = Some((size, cursor_moved));
                self.reply(Some(id), quiet, true, "OK");
            }
            "d" => {
                // Any delete command aborts an unfinished chunked upload.
                self.chunk = None;
                self.chunk_aborted = false;
                let what = get("d").unwrap_or("a");
                match what {
                    "a" | "A" => {
                        // Delete placements visible on the current screen only;
                        // the other screen's placements stay isolated.
                        self.placements.retain(|p| p.alt_screen != alt_screen);
                        if what == "A" {
                            let referenced: std::collections::HashSet<u32> =
                                self.placements.iter().map(|p| p.image_id).collect();
                            self.images.retain(|id, _| referenced.contains(id));
                            self.total_bytes =
                                self.images.values().map(|img| img.pixels.len()).sum();
                        }
                    }
                    "i" => {
                        self.placements
                            .retain(|p| p.alt_screen != alt_screen || p.image_id != image_id);
                    }
                    "I" => {
                        self.placements
                            .retain(|p| p.alt_screen != alt_screen || p.image_id != image_id);
                        if !self.placements.iter().any(|p| p.image_id == image_id) {
                            self.remove_image(image_id);
                        }
                    }
                    "p" | "P" => {
                        self.placements.retain(|p| {
                            if p.alt_screen != alt_screen {
                                return true;
                            }
                            if placement_id != 0 && image_id != 0 {
                                !(p.placement_id == placement_id && p.image_id == image_id)
                            } else if placement_id != 0 {
                                p.placement_id != placement_id
                            } else if image_id != 0 {
                                p.image_id != image_id
                            } else {
                                true
                            }
                        });
                        if what == "P"
                            && image_id != 0
                            && !self.placements.iter().any(|p| p.image_id == image_id)
                        {
                            self.remove_image(image_id);
                        }
                    }
                    "c" | "C" => {
                        // Delete any placement whose bounding box contains the
                        // cursor cell. Placements live on absolute lines so
                        // scrolling between placement and deletion does not
                        // change which cell is hit.
                        let cw = cell_px.0.max(1) as u64;
                        let ch = cell_px.1.max(1) as u64;
                        self.placements.retain(|p| {
                            if p.alt_screen != alt_screen {
                                return true;
                            }
                            let (w, h) = self
                                .images
                                .get(&p.image_id)
                                .map(|img| (img.width as u64, img.height as u64))
                                .unwrap_or((0, 0));
                            let cols = if p.cols > 0 {
                                p.cols as u64
                            } else {
                                w.div_ceil(cw).max(1)
                            };
                            let rows = if p.rows > 0 {
                                p.rows as u64
                            } else {
                                h.div_ceil(ch).max(1)
                            };
                            let col = cursor.0 as u64;
                            let row = abs_row;
                            let inside = col >= p.cell_x as u64
                                && col < p.cell_x as u64 + cols
                                && row >= p.abs_row
                                && row < p.abs_row.saturating_add(rows);
                            !inside
                        });
                        if what == "C" {
                            let referenced: std::collections::HashSet<u32> =
                                self.placements.iter().map(|p| p.image_id).collect();
                            let mut removed = 0usize;
                            self.images.retain(|id, img| {
                                if referenced.contains(id) {
                                    true
                                } else {
                                    removed += img.pixels.len();
                                    false
                                }
                            });
                            self.total_bytes = self.total_bytes.saturating_sub(removed);
                        }
                    }
                    _ => {}
                }
                self.reply(
                    if image_id == 0 { None } else { Some(image_id) },
                    quiet,
                    true,
                    "OK",
                );
            }
            _ => {
                let id = if image_id == 0 { None } else { Some(image_id) };
                self.reply(id, quiet, false, "ENOTSUP:unsupported action");
            }
        }
        created.map(|((cols, rows), moved)| (cols, rows, moved))
    }

    #[allow(clippy::too_many_arguments)]
    fn put_placement(
        &mut self,
        image_id: u32,
        placement_id: u32,
        cursor: (usize, usize),
        abs_row: u64,
        x_offset: i32,
        y_offset: i32,
        cols: u32,
        rows: u32,
        src_x: u32,
        src_y: u32,
        src_w: u32,
        src_h: u32,
        z_index: i32,
        cursor_moved: bool,
        cell_px: (u32, u32),
        alt_screen: bool,
    ) -> (u32, u32) {
        let pid = if placement_id != 0 {
            placement_id
        } else {
            self.next_placement_id()
        };
        let image = self.images.get(&image_id);
        let (w, h) = image.map(|img| (img.width, img.height)).unwrap_or((0, 0));
        let (cw, ch) = (cell_px.0.max(1), cell_px.1.max(1));
        let effective_cols = if cols > 0 {
            cols
        } else {
            w.div_ceil(cw).max(1)
        };
        let effective_rows = if rows > 0 {
            rows
        } else {
            h.div_ceil(ch).max(1)
        };
        let src_w = if src_w == 0 {
            w.saturating_sub(src_x)
        } else {
            src_w.min(w.saturating_sub(src_x))
        };
        let src_h = if src_h == 0 {
            h.saturating_sub(src_y)
        } else {
            src_h.min(h.saturating_sub(src_y))
        };
        if placement_id != 0 {
            self.placements.retain(|p| {
                !(p.alt_screen == alt_screen && p.image_id == image_id && p.placement_id == pid)
            });
        }
        if self
            .placements
            .iter()
            .filter(|p| p.alt_screen == alt_screen)
            .count()
            >= MAX_PLACEMENTS
        {
            if let Some(pos) = self
                .placements
                .iter()
                .position(|p| p.alt_screen == alt_screen)
            {
                self.placements.remove(pos);
            }
        }
        self.placements.push(Placement {
            image_id,
            placement_id: pid,
            cell_x: cursor.0,
            cell_y: cursor.1,
            abs_row,
            x_offset,
            y_offset,
            cols,
            rows,
            src_x,
            src_y,
            src_w,
            src_h,
            z_index,
            cursor_moved,
            alt_screen,
            hidden: false,
        });
        (effective_cols, effective_rows)
    }
}

fn control_value<'a>(control: &'a [(String, String)], key: &str) -> Option<&'a str> {
    control
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

fn control_text_quiet(bytes: &[u8]) -> u8 {
    let text = String::from_utf8_lossy(bytes);
    text.split(',')
        .filter_map(|part| part.split_once('='))
        .find(|(k, _)| k.trim() == "q")
        .and_then(|(_, v)| v.trim().parse::<u8>().ok())
        .unwrap_or(0)
}

fn control_text_more(bytes: &[u8]) -> bool {
    let text = String::from_utf8_lossy(bytes);
    text.split(',')
        .filter_map(|part| part.split_once('='))
        .find(|(k, _)| k.trim() == "m")
        .and_then(|(_, v)| v.trim().parse::<u8>().ok())
        .is_some_and(|v| v == 1)
}

/// Decode direct RGB/RGBA transmission payloads with dimension/size caps.
pub fn decode_raw(
    bytes: &[u8],
    format: u32,
    width: Option<&str>,
    height: Option<&str>,
) -> Option<(u32, u32, Vec<u8>)> {
    let w: u32 = width?.parse().ok()?;
    let h: u32 = height?.parse().ok()?;
    if w == 0 || h == 0 || w > MAX_IMAGE_DIM || h > MAX_IMAGE_DIM {
        return None;
    }
    let pixels = (w as usize).checked_mul(h as usize)?;
    let rgba_bytes = pixels.checked_mul(4)?;
    let expected = pixels.checked_mul(if format == 24 { 3 } else { 4 })?;
    if rgba_bytes > MAX_IMAGE_BYTES || bytes.len() != expected {
        return None;
    }
    let mut rgba = Vec::with_capacity(rgba_bytes);
    if format == 24 {
        for chunk in bytes.as_chunks::<3>().0 {
            rgba.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
        }
    } else {
        rgba.extend_from_slice(bytes);
    }
    Some((w, h, rgba))
}

/// Decode PNG transmission payloads with dimension/size caps.
pub fn decode_png(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut decoder = png::Decoder::new_with_limits(
        Cursor::new(bytes),
        png::Limits {
            bytes: MAX_IMAGE_BYTES,
        },
    );
    decoder.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = decoder.read_info().ok()?;
    {
        let hdr = reader.info();
        if hdr.width == 0
            || hdr.height == 0
            || hdr.width > MAX_IMAGE_DIM
            || hdr.height > MAX_IMAGE_DIM
        {
            return None;
        }
        let est_rgba = (hdr.width as usize)
            .checked_mul(hdr.height as usize)?
            .checked_mul(4)?;
        if est_rgba > MAX_IMAGE_BYTES {
            return None;
        }
    }
    let output_size = reader.output_buffer_size()?;
    if output_size > MAX_IMAGE_BYTES {
        return None;
    }
    let mut buf = vec![0; output_size];
    let info = reader.next_frame(&mut buf).ok()?;
    let data = &buf[..info.buffer_size()];
    let pixels = (info.width as usize).checked_mul(info.height as usize)?;
    let rgba_bytes = pixels.checked_mul(4)?;
    if rgba_bytes > MAX_IMAGE_BYTES {
        return None;
    }
    let mut rgba = Vec::with_capacity(rgba_bytes);
    match info.color_type {
        png::ColorType::Rgba => rgba.extend_from_slice(data),
        png::ColorType::Rgb => {
            for chunk in data.as_chunks::<3>().0 {
                rgba.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
            }
        }
        png::ColorType::GrayscaleAlpha => {
            for chunk in data.as_chunks::<2>().0 {
                rgba.extend_from_slice(&[chunk[0], chunk[0], chunk[0], chunk[1]]);
            }
        }
        png::ColorType::Grayscale => {
            for &g in data {
                rgba.extend_from_slice(&[g, g, g, 255]);
            }
        }
        png::ColorType::Indexed => return None,
    }
    if rgba.len() != rgba_bytes {
        return None;
    }
    Some((info.width, info.height, rgba))
}
