//! Quote, comment and escape aware parsing for the small config formats Darky
//! edits: TOML (Alacritty), Lua (WezTerm), and the `#`-commented INI/Hypr
//! dialects (Ghostty, Foot, Hyprland).

/// Split a `#` comment from a line, ignoring `#` inside single/double quotes.
/// Returns `(code, comment)` where `comment` starts at the `#` (or is empty).
pub fn strip_hash_comment(line: &str) -> (&str, &str) {
    let bytes = line.as_bytes();
    let mut index = 0usize;
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    while index < bytes.len() {
        let byte = bytes[index];
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if q == b'"' && byte == b'\\' {
                escaped = true;
            } else if byte == q {
                quote = None;
            }
            index += 1;
            continue;
        }
        if byte == b'"' || byte == b'\'' {
            quote = Some(byte);
            index += 1;
            continue;
        }
        if byte == b'#' && (index == 0 || bytes[index - 1].is_ascii_whitespace()) {
            return (&line[..index], &line[index..]);
        }
        index += 1;
    }
    (line, "")
}

fn unquote(value: &str) -> &str {
    let bytes = value.as_bytes();
    if bytes.len() >= 2 {
        let first = bytes[0];
        let last = bytes[bytes.len() - 1];
        if (first == b'"' && last == b'"') || (first == b'\'' && last == b'\'') {
            return &value[1..value.len() - 1];
        }
    }
    value
}

/// Final path component equals `name` (and is not a longer filename such as
/// `notdarky.conf`).
pub fn path_has_basename(value: &str, name: &str) -> bool {
    let trimmed = unquote(value.trim()).trim_end_matches('/');
    trimmed
        .rsplit('/')
        .next()
        .map(|base| base == name)
        .unwrap_or(false)
}

/// True when `line` is `config-file = ?darky.conf` (optionally another path
/// whose basename is exactly `darky.conf`), ignoring `#` comments.
pub fn ghostty_darky_include_line(line: &str) -> bool {
    let (code, _) = strip_hash_comment(line);
    let Some((key, value)) = code.split_once('=') else {
        return false;
    };
    if key.trim() != "config-file" {
        return false;
    }
    let value = unquote(value.trim());
    let value = value.strip_prefix('?').unwrap_or(value);
    path_has_basename(value, "darky.conf")
}

/// True when `line` is `include=.../darky.ini`, ignoring `#` comments.
pub fn foot_darky_include_line(line: &str) -> bool {
    let trimmed = line.trim_start();
    if trimmed.starts_with(';') {
        return false;
    }
    let (code, _) = strip_hash_comment(line);
    let Some((key, value)) = code.split_once('=') else {
        return false;
    };
    key.trim() == "include" && path_has_basename(value, "darky.ini")
}

/// True when `line` is the generated Hyprland source directive for
/// `darky.conf`, ignoring comments and rejecting longer names.
pub fn hypr_darky_source_line(line: &str) -> bool {
    let (code, _) = strip_hash_comment(line);
    let Some((key, value)) = code.split_once('=') else {
        return false;
    };
    if key.trim() != "source" {
        return false;
    }
    let value = unquote(value.trim());
    value == "~/.config/hypr/darky.conf"
        || value
            .strip_prefix("$HOME")
            .map(|rest| rest == "/.config/hypr/darky.conf")
            .unwrap_or(false)
        || value
            .strip_prefix("$XDG_CONFIG_HOME")
            .map(|rest| rest == "/hypr/darky.conf")
            .unwrap_or(false)
        || value.ends_with("/.config/hypr/darky.conf")
}

// ─── TOML ────────────────────────────────────────────────────────

/// Byte index where a TOML comment begins (quote/escape aware), or the line
/// length when there is no comment.
fn toml_comment_start(line: &str) -> usize {
    let bytes = line.as_bytes();
    let mut index = 0usize;
    while index < bytes.len() {
        match bytes[index] {
            b'#' => return index,
            b'"' => {
                index += 1;
                while index < bytes.len() {
                    match bytes[index] {
                        b'\\' => index += 2,
                        b'"' => {
                            index += 1;
                            break;
                        }
                        _ => index += 1,
                    }
                }
            }
            b'\'' => {
                index += 1;
                while index < bytes.len() && bytes[index] != b'\'' {
                    index += 1;
                }
                if index < bytes.len() {
                    index += 1;
                }
            }
            _ => index += 1,
        }
    }
    bytes.len()
}

pub fn toml_strip_comment(line: &str) -> (&str, &str) {
    let end = toml_comment_start(line);
    (&line[..end], &line[end..])
}

/// Parse a single/double quoted TOML string starting at `start` (which must be
/// the opening quote byte). Returns `(end, decoded)` with `end` one past the
/// closing quote.
fn toml_parse_string(code: &str, start: usize) -> Option<(usize, String)> {
    let bytes = code.as_bytes();
    let quote = *bytes.get(start)?;
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    let mut index = start + 1;
    let mut out = String::new();
    if quote == b'\'' {
        while index < bytes.len() {
            let ch = code[index..].chars().next()?;
            if ch == '\'' {
                return Some((index + 1, out));
            }
            out.push(ch);
            index += ch.len_utf8();
        }
        return None;
    }
    while index < bytes.len() {
        let ch = code[index..].chars().next()?;
        match ch {
            '"' => return Some((index + 1, out)),
            '\\' => {
                index += 1;
                let escaped = code[index..].chars().next()?;
                index += escaped.len_utf8();
                match escaped {
                    'b' => out.push('\u{0008}'),
                    't' => out.push('\t'),
                    'n' => out.push('\n'),
                    'f' => out.push('\u{000c}'),
                    'r' => out.push('\r'),
                    '"' => out.push('"'),
                    '\\' => out.push('\\'),
                    'u' | 'U' => {
                        let digits = if escaped == 'u' { 4 } else { 8 };
                        if index + digits <= code.len() {
                            if let Ok(value) = u32::from_str_radix(&code[index..index + digits], 16)
                            {
                                if let Some(c) = char::from_u32(value) {
                                    out.push(c);
                                    index += digits;
                                    continue;
                                }
                            }
                        }
                        out.push(escaped);
                    }
                    other => out.push(other),
                }
            }
            other => {
                out.push(other);
                index += other.len_utf8();
            }
        }
    }
    None
}

/// All TOML string literals in a comment-free code fragment.
pub fn toml_strings(code: &str) -> Vec<(usize, usize, String)> {
    let bytes = code.as_bytes();
    let mut out = Vec::new();
    let mut index = 0usize;
    while index < bytes.len() {
        if bytes[index] == b'"' || bytes[index] == b'\'' {
            if let Some((end, value)) = toml_parse_string(code, index) {
                out.push((index, end, value));
                index = end;
                continue;
            }
        }
        index += 1;
    }
    out
}

/// True when a TOML import path refers to Darky's own `darky.toml` file.
pub fn toml_is_darky_path(value: &str) -> bool {
    path_has_basename(value, "darky.toml")
}

#[derive(Clone, Copy, Debug)]
pub struct TomlAssignment<'a> {
    pub key: &'a str,
    pub value: &'a str,
    pub value_start: usize,
    pub code_end: usize,
    pub comment: &'a str,
}

/// Parse `key = value` on one TOML line, ignoring comments and quoted strings.
pub fn toml_assignment(line: &str) -> Option<TomlAssignment<'_>> {
    let code = &line[..toml_comment_start(line)];
    let trimmed = code.trim_start();
    if trimmed.is_empty() || trimmed.starts_with('[') {
        return None;
    }
    let bytes = code.as_bytes();
    let indent = code.len() - trimmed.len();
    let mut index = indent;
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    let eq = loop {
        if index >= bytes.len() {
            return None;
        }
        let byte = bytes[index];
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if q == b'"' && byte == b'\\' {
                escaped = true;
            } else if byte == q {
                quote = None;
            }
        } else if byte == b'"' || byte == b'\'' {
            quote = Some(byte);
        } else if byte == b'=' {
            break index;
        }
        index += 1;
    };
    let key = code[indent..eq].trim_end();
    if key.is_empty() {
        return None;
    }
    let mut value_start = eq + 1;
    while value_start < code.len() && matches!(bytes[value_start], b' ' | b'\t') {
        value_start += 1;
    }
    let value = code[value_start..].trim_end();
    Some(TomlAssignment {
        key,
        value,
        value_start,
        code_end: code.len(),
        comment: &line[code.len()..],
    })
}

/// Compare a TOML dotted key ignoring whitespace around dots and optional
/// quotes around bare component names.
pub fn toml_key_is(key: &str, expected: &str) -> bool {
    fn parts(key: &str) -> Vec<String> {
        key.split('.')
            .map(|part| {
                let part = part.trim();
                let part = unquote(part);
                part.to_ascii_lowercase()
            })
            .collect()
    }
    parts(key) == parts(expected)
}

/// Exact table header name (`[general]` -> `Some("general")`), rejecting
/// array-of-tables headers (`[[profiles]]`) and trailing junk after `]`.
pub fn toml_table_name(line: &str) -> Option<String> {
    let (code, _) = toml_strip_comment(line);
    let trimmed = code.trim();
    if !trimmed.starts_with('[') || trimmed.starts_with("[[") {
        return None;
    }
    let bytes = trimmed.as_bytes();
    let mut index = 1usize;
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    while index < bytes.len() {
        let byte = bytes[index];
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if q == b'"' && byte == b'\\' {
                escaped = true;
            } else if byte == q {
                quote = None;
            }
        } else if byte == b'"' || byte == b'\'' {
            quote = Some(byte);
        } else if byte == b']' {
            let name = trimmed[1..index].trim();
            if name.is_empty() || !trimmed[index + 1..].trim().is_empty() {
                return None;
            }
            return Some(name.to_string());
        }
        index += 1;
    }
    None
}

/// Net TOML bracket balance ignoring brackets inside strings/comments.
pub fn toml_bracket_delta(code: &str) -> i32 {
    let bytes = code.as_bytes();
    let mut delta = 0i32;
    let mut index = 0usize;
    while index < bytes.len() {
        match bytes[index] {
            b'"' | b'\'' => {
                if let Some((end, _)) = toml_parse_string(code, index) {
                    index = end;
                    continue;
                }
            }
            b'[' => delta += 1,
            b']' => delta -= 1,
            _ => {}
        }
        index += 1;
    }
    delta
}

/// Last line of a TOML array statement starting at `start`, respecting quotes,
/// escapes, comments and brackets. Returns `start` for non-array statements or
/// unclosed arrays so callers never delete unrelated following lines.
pub fn toml_statement_end(lines: &[String], start: usize) -> usize {
    let mut depth = 0i32;
    let mut opened = false;
    for (offset, line) in lines.iter().enumerate().skip(start) {
        let (code, _) = toml_strip_comment(line);
        let bytes = code.as_bytes();
        let mut index = 0usize;
        while index < bytes.len() {
            match bytes[index] {
                b'"' | b'\'' => {
                    if let Some((end, _)) = toml_parse_string(code, index) {
                        index = end;
                        continue;
                    }
                }
                b'[' => {
                    depth += 1;
                    opened = true;
                }
                b']' => depth -= 1,
                _ => {}
            }
            index += 1;
        }
        if opened && depth <= 0 {
            return offset;
        }
    }
    start
}

/// True when a parsed TOML assignment key names Alacritty's import array.
pub fn toml_is_import_key(key: &str) -> bool {
    toml_key_is(key, "import") || toml_key_is(key, "general.import")
}

/// Encode a Rust string as a TOML basic string literal.
pub fn toml_quote(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04X}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Find the first `[` outside strings/comments on `line`.
fn toml_array_open(code: &str) -> Option<usize> {
    let bytes = code.as_bytes();
    let mut index = 0usize;
    while index < bytes.len() {
        match bytes[index] {
            b'"' | b'\'' => {
                if let Some((end, _)) = toml_parse_string(code, index) {
                    index = end;
                    continue;
                }
            }
            b'[' => return Some(index),
            _ => {}
        }
        index += 1;
    }
    None
}

/// Locate the `]` that closes the array opened on or before `start`, ignoring
/// brackets inside strings/comments. Returns `(line_index, byte_index)`.
pub fn toml_find_array_close(lines: &[String], start: usize, end: usize) -> Option<(usize, usize)> {
    let mut depth = 0i32;
    let mut opened = false;
    for (offset, line) in lines
        .iter()
        .enumerate()
        .skip(start)
        .take(end.saturating_sub(start) + 1)
    {
        let (code, _) = toml_strip_comment(line);
        let bytes = code.as_bytes();
        let mut index = 0usize;
        while index < bytes.len() {
            match bytes[index] {
                b'"' | b'\'' => {
                    if let Some((next, _)) = toml_parse_string(code, index) {
                        index = next;
                        continue;
                    }
                }
                b'[' => {
                    depth += 1;
                    opened = true;
                }
                b']' if opened => {
                    depth -= 1;
                    if depth == 0 {
                        return Some((offset, index));
                    }
                }
                _ => {}
            }
            index += 1;
        }
    }
    None
}

/// Append `item` to the TOML array statement beginning at `start`, preserving
/// indentation, surrounding strings, comments and closing-bracket placement.
pub fn toml_append_array_item(
    lines: &mut Vec<String>,
    start: usize,
    end: usize,
    item: &str,
) -> bool {
    let Some((close_line, close_col)) = toml_find_array_close(lines, start, end) else {
        return false;
    };
    let encoded = toml_quote(item);
    if close_line == start {
        let line = lines[start].clone();
        let (code, comment) = toml_strip_comment(&line);
        let before = &code[..close_col];
        let after = &code[close_col..];
        let trim_len = before.trim_end_matches([' ', '\t']).len();
        let prefix = &before[..trim_len];
        let ws = &before[trim_len..];
        let insertion = match prefix.as_bytes().last() {
            Some(b'[') => encoded,
            Some(b',') => format!(" {encoded}"),
            _ => format!(", {encoded}"),
        };
        lines[start] = format!("{prefix}{insertion}{ws}{after}{comment}");
        return true;
    }

    let (open_code, _) = toml_strip_comment(&lines[start]);
    let open_index = toml_array_open(open_code).unwrap_or(0);
    let mut prev_content: Option<usize> = None;
    for index in (start..close_line).rev() {
        let (code, _) = toml_strip_comment(&lines[index]);
        if !code.trim().is_empty() {
            prev_content = Some(index);
            break;
        }
    }

    let mut indent = String::new();
    if let Some(index) = prev_content {
        let line = lines[index].clone();
        let (code, comment) = toml_strip_comment(&line);
        let content = if index == start {
            &code[(open_index + 1).min(code.len())..]
        } else {
            code
        };
        let trimmed = content.trim_end_matches([' ', '\t']);
        let last = trimmed.as_bytes().last().copied();
        if last.is_some() && last != Some(b',') && last != Some(b'[') {
            let code_trim_len = code.trim_end_matches([' ', '\t']).len();
            lines[index] = format!(
                "{},{}{}",
                &code[..code_trim_len],
                &code[code_trim_len..],
                comment
            );
        }
        if index == start || content.trim().is_empty() {
            let open_prefix = &line[..line.len() - line.trim_start().len()];
            indent.push_str(open_prefix);
            indent.push_str("  ");
        } else {
            indent.extend(line.chars().take_while(|c| *c == ' ' || *c == '\t'));
        }
    } else {
        let close_prefix: String = lines[close_line]
            .chars()
            .take_while(|c| *c == ' ' || *c == '\t')
            .collect();
        indent = format!("{close_prefix}  ");
    }
    lines.insert(close_line, format!("{indent}{encoded},"));
    true
}

pub fn toml_statement_strings(lines: &[String], start: usize, end: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut started = false;
    let mut depth = 0i32;
    'lines: for line in lines.iter().take(end + 1).skip(start) {
        let (code, _) = toml_strip_comment(line);
        let bytes = code.as_bytes();
        let mut index = 0usize;
        while index < bytes.len() {
            match bytes[index] {
                b'"' | b'\'' => {
                    if let Some((end, value)) = toml_parse_string(code, index) {
                        if started && depth > 0 {
                            out.push(value);
                        }
                        index = end;
                        continue;
                    }
                }
                b'[' => {
                    depth += 1;
                    started = true;
                }
                b']' => {
                    depth -= 1;
                    if started && depth <= 0 {
                        break 'lines;
                    }
                }
                _ => {}
            }
            index += 1;
        }
    }
    out
}

fn trim_ws_before(bytes: &[u8], mut end: usize) -> usize {
    while end > 0 && matches!(bytes[end - 1], b' ' | b'\t') {
        end -= 1;
    }
    end
}

fn trim_ws_after(bytes: &[u8], mut start: usize) -> usize {
    while start < bytes.len() && matches!(bytes[start], b' ' | b'\t') {
        start += 1;
    }
    start
}

/// Remove Darky string entries from a comment-free TOML fragment. Returns
/// `(updated, changed)`. Commas are adjusted so the surrounding array remains
/// valid TOML.
fn remove_darky_toml_strings(code: &str) -> (String, bool) {
    let mut out = code.to_string();
    let mut removed_any = false;
    loop {
        let strings = toml_strings(&out);
        let Some((start, end, _)) = strings
            .into_iter()
            .find(|(_, _, value)| toml_is_darky_path(value))
        else {
            break;
        };
        removed_any = true;
        let bytes = out.as_bytes();
        let after = trim_ws_after(bytes, end);
        if after < bytes.len() && bytes[after] == b',' {
            let after_comma = trim_ws_after(bytes, after + 1);
            out.replace_range(start..after_comma, "");
        } else {
            let before = trim_ws_before(bytes, start);
            if before > 0 && bytes[before - 1] == b',' {
                let before_comma = trim_ws_before(bytes, before - 1);
                out.replace_range(before_comma..end, "");
            } else {
                out.replace_range(start..end, "");
            }
        }
    }
    (out, removed_any)
}

/// Remove Darky entries from an Alacritty `alacritty.toml` import array.
pub fn strip_darky_toml_entries(line: &str) -> String {
    let is_import = toml_assignment(line)
        .map(|a| toml_key_is(a.key, "import") || toml_key_is(a.key, "general.import"))
        .unwrap_or(false);
    let trimmed = line.trim_start();
    let looks_like_array_line =
        trimmed.starts_with('"') || trimmed.starts_with('\'') || trimmed.starts_with('[');
    if !is_import && !is_darky_toml_import_line(line) && !looks_like_array_line {
        return line.to_string();
    }
    let (code, comment) = toml_strip_comment(line);
    let (new_code, changed) = remove_darky_toml_strings(code);
    if changed {
        format!("{new_code}{comment}")
    } else {
        line.to_string()
    }
}

/// A standalone array element line containing only Darky's `darky.toml`
/// import (with an optional trailing comma and comment).
pub fn is_darky_toml_import_line(line: &str) -> bool {
    let (code, _) = toml_strip_comment(line);
    let trimmed = code.trim();
    let strings = toml_strings(trimmed);
    if strings.len() != 1 {
        return false;
    }
    let (start, end, value) = &strings[0];
    if *start != 0 || !toml_is_darky_path(value) {
        return false;
    }
    let tail = trimmed[*end..].trim();
    tail.is_empty() || tail == ","
}

/// `import = []` / `general.import = []`, ignoring comments and inner spaces.
pub fn is_empty_import_line(line: &str) -> bool {
    let Some(assignment) = toml_assignment(line) else {
        return false;
    };
    if !toml_key_is(assignment.key, "import") && !toml_key_is(assignment.key, "general.import") {
        return false;
    }
    let compact: String = assignment
        .value
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .collect();
    compact == "[]"
}

fn toml_is_empty_import_code(code: &str) -> bool {
    let Some(assignment) = toml_assignment(code) else {
        return false;
    };
    if !toml_key_is(assignment.key, "import") && !toml_key_is(assignment.key, "general.import") {
        return false;
    }
    assignment
        .value
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .collect::<String>()
        == "[]"
}

/// Remove Darky imports from `alacritty.toml` lines while preserving user
/// imports, comments, settings and unrelated lines. Returns `(lines, changed)`.
pub fn clean_alacritty_import_lines(lines: &[String]) -> (Vec<String>, bool) {
    let mut out = Vec::with_capacity(lines.len());
    let mut changed = false;
    let mut in_import = false;
    let mut depth = 0i32;

    for line in lines {
        let (code, comment) = toml_strip_comment(line);
        if toml_table_name(line).is_some() {
            in_import = false;
            depth = 0;
            out.push(line.clone());
            continue;
        }

        let import_assignment = toml_assignment(line)
            .filter(|a| toml_key_is(a.key, "import") || toml_key_is(a.key, "general.import"));
        if !in_import && import_assignment.is_none() {
            out.push(line.clone());
            continue;
        }

        let (new_code, line_changed) = remove_darky_toml_strings(code);
        let starts_new = !in_import;
        if line_changed {
            changed = true;
        }
        let delta = toml_bracket_delta(&new_code);
        if in_import {
            depth += delta;
        } else if delta > 0 {
            in_import = true;
            depth = delta;
        }
        if depth <= 0 {
            in_import = false;
            depth = 0;
        }
        let empty_import = starts_new && toml_is_empty_import_code(&new_code);

        if line_changed && (empty_import || new_code.trim().is_empty()) {
            if !comment.is_empty() {
                let indent_len = line.len() - line.trim_start().len();
                out.push(format!("{}{}", &line[..indent_len], comment));
            }
            continue;
        }
        if line_changed {
            out.push(format!("{new_code}{comment}"));
        } else {
            out.push(line.clone());
        }
    }
    (out, changed)
}

// ─── Lua (WezTerm) ───────────────────────────────────────────────

/// Code portion of a Lua line before a `--` comment, respecting quoted strings.
pub fn lua_code(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut index = 0usize;
    let mut quote: Option<u8> = None;
    let mut escaped = false;
    while index < bytes.len() {
        let byte = bytes[index];
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == q {
                quote = None;
            }
            index += 1;
            continue;
        }
        if byte == b'"' || byte == b'\'' {
            quote = Some(byte);
            index += 1;
            continue;
        }
        if byte == b'-' && bytes.get(index + 1) == Some(&b'-') {
            return &line[..index];
        }
        index += 1;
    }
    line
}

/// Parse a quoted Lua string starting at `start` (opening quote). Returns
/// `(end, decoded)` with `end` one past the closing quote.
fn lua_parse_string(code: &str, start: usize) -> Option<(usize, String)> {
    let bytes = code.as_bytes();
    let quote = *bytes.get(start)?;
    if quote != b'"' && quote != b'\'' {
        return None;
    }
    let mut index = start + 1;
    let mut out = String::new();
    while index < bytes.len() {
        let ch = code[index..].chars().next()?;
        if ch == quote as char {
            return Some((index + 1, out));
        }
        if ch == '\\' {
            index += 1;
            let escaped = code[index..].chars().next()?;
            index += escaped.len_utf8();
            match escaped {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                '\\' => out.push('\\'),
                '\'' => out.push('\''),
                '"' => out.push('"'),
                other => out.push(other),
            }
            continue;
        }
        out.push(ch);
        index += ch.len_utf8();
    }
    None
}

fn lua_strings(code: &str) -> Vec<(usize, usize, String)> {
    let bytes = code.as_bytes();
    let mut out = Vec::new();
    let mut index = 0usize;
    while index < bytes.len() {
        if bytes[index] == b'"' || bytes[index] == b'\'' {
            if let Some((end, value)) = lua_parse_string(code, index) {
                out.push((index, end, value));
                index = end;
                continue;
            }
        }
        index += 1;
    }
    out
}

fn lua_identifier_before(code: &str, at: usize, ident: &str) -> bool {
    let bytes = code.as_bytes();
    let end = at + ident.len();
    if end > bytes.len() || &code[at..end] != ident {
        return false;
    }
    let is_ident = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    if at > 0 && is_ident(bytes[at - 1]) {
        return false;
    }
    if end < bytes.len() && is_ident(bytes[end]) {
        return false;
    }
    true
}

/// True when a Lua line calls `require('darky')` / `require("darky")` outside
/// comments and strings (and not a longer module name).
pub fn is_wezterm_require_darky_line(line: &str) -> bool {
    let code = lua_code(line);
    let bytes = code.as_bytes();
    let mut index = 0usize;
    while index < bytes.len() {
        if bytes[index] == b'"' || bytes[index] == b'\'' {
            if let Some((end, _)) = lua_parse_string(code, index) {
                index = end;
                continue;
            }
            index += 1;
            continue;
        }
        if bytes[index] == b'r' && lua_identifier_before(code, index, "require") {
            let mut cursor = index + "require".len();
            while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
                cursor += 1;
            }
            if cursor < bytes.len() && bytes[cursor] == b'(' {
                cursor += 1;
                while cursor < bytes.len() && bytes[cursor].is_ascii_whitespace() {
                    cursor += 1;
                }
            }
            if cursor < bytes.len() && (bytes[cursor] == b'\'' || bytes[cursor] == b'"') {
                if let Some((end, value)) = lua_parse_string(code, cursor) {
                    if value == "darky" {
                        return true;
                    }
                    index = end;
                    continue;
                }
            }
        }
        index += 1;
    }
    false
}

/// True when a Lua line references the generated `darky-hook.lua` file outside
/// comments (path basename must be exactly `darky-hook.lua`).
pub fn is_wezterm_hook_line(line: &str) -> bool {
    let code = lua_code(line);
    lua_strings(code)
        .into_iter()
        .any(|(_, _, value)| path_has_basename(&value, "darky-hook.lua"))
}

/// True when a Lua line uses `config_builder` as an identifier outside
/// comments and string literals.
pub fn wezterm_uses_config_builder(line: &str) -> bool {
    let code = lua_code(line);
    let bytes = code.as_bytes();
    let mut index = 0usize;
    while index < bytes.len() {
        if bytes[index] == b'"' || bytes[index] == b'\'' {
            if let Some((end, _)) = lua_parse_string(code, index) {
                index = end;
                continue;
            }
        }
        if bytes[index] == b'c' && lua_identifier_before(code, index, "config_builder") {
            return true;
        }
        index += 1;
    }
    false
}

pub fn is_wezterm_darky_line(line: &str) -> bool {
    is_wezterm_require_darky_line(line) || is_wezterm_hook_line(line)
}

pub fn is_wezterm_stub_line(line: &str) -> bool {
    let compact: String = lua_code(line)
        .chars()
        .filter(|ch| !ch.is_whitespace())
        .collect();
    matches!(
        compact.as_str(),
        "localwezterm=require('wezterm')"
            | "localwezterm=require(\"wezterm\")"
            | "localwezterm=require(.wezterm.)"
    )
}

/// Remove Darky require/hook lines from `wezterm.lua`, preserving comments and
/// unrelated user code. Returns `(lines, changed)`.
pub fn clean_wezterm_lines(lines: &[String]) -> (Vec<String>, bool) {
    let mut out = Vec::with_capacity(lines.len());
    let mut changed = false;
    let mut block_comment = false;
    for line in lines {
        let trimmed = line.trim_start();
        if block_comment {
            out.push(line.clone());
            if trimmed.contains("]]") {
                block_comment = false;
            }
            continue;
        }
        if trimmed.starts_with("--[[") {
            if !trimmed.contains("]]") {
                block_comment = true;
            }
            out.push(line.clone());
            continue;
        }
        if is_wezterm_darky_line(line) {
            changed = true;
            continue;
        }
        out.push(line.clone());
    }
    (out, changed)
}

/// True when any line wires WezTerm to Darky outside comments.
pub fn wezterm_wires_darky(lines: &[String]) -> bool {
    let mut block_comment = false;
    for line in lines {
        let trimmed = line.trim_start();
        if block_comment {
            if trimmed.contains("]]") {
                block_comment = false;
            }
            continue;
        }
        if trimmed.starts_with("--[[") {
            if !trimmed.contains("]]") {
                block_comment = true;
            }
            continue;
        }
        if is_wezterm_darky_line(line) {
            return true;
        }
    }
    false
}

/// True when any line uses `config_builder` outside comments/strings.
pub fn wezterm_has_config_builder(lines: &[String]) -> bool {
    let mut block_comment = false;
    for line in lines {
        let trimmed = line.trim_start();
        if block_comment {
            if trimmed.contains("]]") {
                block_comment = false;
            }
            continue;
        }
        if trimmed.starts_with("--[[") {
            if !trimmed.contains("]]") {
                block_comment = true;
            }
            continue;
        }
        if wezterm_uses_config_builder(line) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_comments_respect_quotes_and_exact_names() {
        assert!(ghostty_darky_include_line("config-file = ?darky.conf"));
        assert!(ghostty_darky_include_line(
            "config-file = ~/.config/ghostty/darky.conf # x"
        ));
        assert!(!ghostty_darky_include_line("# config-file = ?darky.conf"));
        assert!(!ghostty_darky_include_line("config-file = ?notdarky.conf"));
        assert!(!ghostty_darky_include_line("config-file = ?darky.conf.bak"));
        assert!(foot_darky_include_line("include=~/.config/foot/darky.ini"));
        assert!(!foot_darky_include_line(
            "# include=~/.config/foot/darky.ini"
        ));
        assert!(!foot_darky_include_line(
            "include=~/.config/foot/notdarky.ini"
        ));
        assert!(hypr_darky_source_line("source = ~/.config/hypr/darky.conf"));
        assert!(hypr_darky_source_line(
            "source = /home/a/.config/hypr/darky.conf # x"
        ));
        assert!(!hypr_darky_source_line(
            "# source = ~/.config/hypr/darky.conf"
        ));
        assert!(!hypr_darky_source_line(
            "source = ~/.config/hypr/darky.conf.bak"
        ));
    }

    #[test]
    fn toml_handles_quotes_comments_escapes_and_brackets() {
        assert!(toml_is_darky_path("~/.config/alacritty/darky.toml"));
        assert!(!toml_is_darky_path("~/.config/alacritty/notdarky.toml"));
        let line = r#"import = ["~/a]b.toml", '~/.config/alacritty/darky.toml'] # ]"#;
        assert_eq!(
            strip_darky_toml_entries(line),
            r#"import = ["~/a]b.toml"] # ]"#
        );
        let comment = r#"opacity = 0.9 # "~/.config/alacritty/darky.toml""#;
        assert_eq!(strip_darky_toml_entries(comment), comment);
        let other = r#"path = "~/.config/alacritty/darky.toml""#;
        assert_eq!(strip_darky_toml_entries(other), other);
        assert!(!is_darky_toml_import_line(
            r#""~/.config/alacritty/notdarky.toml","#
        ));
        assert!(is_darky_toml_import_line(
            r#"  '~/.config/alacritty/darky.toml', # x"#
        ));
        assert!(is_empty_import_line("import = [ ] # gone"));
        let lines = vec![
            r#"import = [ "~/.config/alacritty/darky.toml", # a ] comment"#.to_string(),
            r#"  "~/my-theme.toml","#.to_string(),
            r#"]"#.to_string(),
        ];
        assert_eq!(toml_statement_end(&lines, 0), 2);
        let (out, changed) = clean_alacritty_import_lines(&[
            r#"import = [ "~/.config/alacritty/darky.toml", "~/my-theme.toml" ]"#.to_string(),
            r#"opacity = 0.9 # "~/.config/alacritty/darky.toml""#.to_string(),
        ]);
        assert!(changed);
        assert_eq!(
            out,
            vec![
                r#"import = [ "~/my-theme.toml" ]"#.to_string(),
                r#"opacity = 0.9 # "~/.config/alacritty/darky.toml""#.to_string(),
            ]
        );
    }

    #[test]
    fn lua_detection_ignores_comments_and_longer_names() {
        assert!(is_wezterm_require_darky_line(
            "local darky = require('darky')"
        ));
        assert!(is_wezterm_require_darky_line("return require( \"darky\" )"));
        assert!(!is_wezterm_require_darky_line("-- require('darky')"));
        assert!(!is_wezterm_require_darky_line("require('darky-theme')"));
        assert!(!is_wezterm_require_darky_line(
            "local note = \"require('darky')\""
        ));
        assert!(is_wezterm_hook_line(
            "dofile(os.getenv('HOME') .. '/.config/wezterm/darky-hook.lua')"
        ));
        assert!(!is_wezterm_hook_line("-- darky-hook.lua"));
        assert!(wezterm_uses_config_builder(
            "local cfg = wezterm.config_builder()"
        ));
        assert!(!wezterm_uses_config_builder("-- config_builder"));
        assert!(!wezterm_uses_config_builder("local config_builder_x = 1"));
        assert!(is_wezterm_stub_line(
            "local wezterm = require('wezterm') -- hi"
        ));
    }
}
