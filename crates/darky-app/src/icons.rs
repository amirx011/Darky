//! Resolve window-control glyphs from the desktop's active decoration.
//!
//! On KDE the titlebar buttons belong to the window decoration: Vinyl and
//! Breeze draw their own vector buttons (matching Darky's vector fallback),
//! while Aurorae themes provide SVG/PNG button assets. On other desktops
//! (GTK/GNOME) the active icon theme is used via `kdeglobals`, `gsettings`
//! or `settings.ini`; themes inherit (`Inherits=`) and fall back to
//! `hicolor`. SVG icons are rendered with resvg, PNG icons decoded in-process.

use darky_term::Image;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub const LOGO_SMALL_ID: u32 = 0xFFFF_FFE0;
pub const WIN_MIN_ID: u32 = 0xFFFF_FFE1;
pub const WIN_MAX_ID: u32 = 0xFFFF_FFE2;
pub const WIN_RESTORE_ID: u32 = 0xFFFF_FFE3;
pub const WIN_CLOSE_ID: u32 = 0xFFFF_FFE4;
pub const WIN_MIN_HOVER_ID: u32 = 0xFFFF_FFE5;
pub const WIN_MAX_HOVER_ID: u32 = 0xFFFF_FFE6;
pub const WIN_RESTORE_HOVER_ID: u32 = 0xFFFF_FFE7;
pub const WIN_CLOSE_HOVER_ID: u32 = 0xFFFF_FFE8;

pub const ICON_FLAG_MIN: u8 = 1 << 0;
pub const ICON_FLAG_MAX: u8 = 1 << 1;
pub const ICON_FLAG_RESTORE: u8 = 1 << 2;
pub const ICON_FLAG_CLOSE: u8 = 1 << 3;

/// Bitmask of window-control hover sprites explicitly supplied by an Aurorae
/// button asset (as opposed to tinted monochrome fallback images).
pub const ICON_HOVER_FLAG_MIN: u8 = 1 << 0;
pub const ICON_HOVER_FLAG_MAX: u8 = 1 << 1;
pub const ICON_HOVER_FLAG_RESTORE: u8 = 1 << 2;
pub const ICON_HOVER_FLAG_CLOSE: u8 = 1 << 3;

const ICON_SIZE: u32 = 64;

#[derive(Clone, Debug)]
struct SourceIcon {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
    /// Optional pre-rendered hover asset (Aurorae `hover-center`).
    hover_pixels: Option<Vec<u8>>,
    monochrome: bool,
}

#[derive(Clone, Debug, Default)]
pub struct WindowIconSources {
    min: Option<SourceIcon>,
    max: Option<SourceIcon>,
    restore: Option<SourceIcon>,
    close: Option<SourceIcon>,
}

impl WindowIconSources {
    pub fn load() -> Self {
        let ctx = ThemeContext::from_env();
        Self::load_with(&ctx)
    }

    fn load_with(ctx: &ThemeContext) -> Self {
        if ctx.should_use_kde_decoration() {
            return Self::load_kde(ctx);
        }
        let dirs = ctx.base_dirs();
        let chain = theme_chain(&dirs, &ctx.active_theme());
        Self::load_from(&dirs, &chain)
    }

    /// On KDE the titlebar buttons belong to the window decoration, not the
    /// icon theme. Breeze and Vinyl paint built-in vector buttons (the UI's
    /// vector fallback matches them); Aurorae themes ship button SVGs/PNGs.
    fn load_kde(ctx: &ThemeContext) -> Self {
        if let Some(deco) = ctx.kde_decoration() {
            let aurorae =
                deco.library.is_empty() || deco.library.to_ascii_lowercase().contains("aurorae");
            if aurorae {
                if let Some(dir) = kde_aurorae_theme_dir(ctx, &deco.theme) {
                    if let Some(sources) = Self::load_aurorae(&dir) {
                        return sources;
                    }
                }
            }
        }
        Self::default()
    }

    fn load_from(base_dirs: &[PathBuf], chain: &[String]) -> Self {
        let find = |name: &str| find_icon(base_dirs, chain, name).and_then(|p| load_icon(&p));
        Self {
            min: find("window-minimize"),
            max: find("window-maximize"),
            restore: find("window-restore"),
            close: find("window-close"),
        }
    }

    fn load_aurorae(theme_dir: &Path) -> Option<Self> {
        let load = |names: &[&str]| -> Option<SourceIcon> {
            names
                .iter()
                .map(|name| theme_dir.join(name))
                .find(|path| path.is_file())
                .and_then(|path| load_aurorae_icon(&path))
        };
        let min = load(&["minimize.svg", "minimize.png"]);
        let max = load(&["maximize.svg", "maximize.png"]);
        let restore = load(&["restore.svg", "restore.png"]).or_else(|| max.clone());
        let close = load(&["close.svg", "close.png"]);
        if min.is_none() && max.is_none() && close.is_none() {
            return None;
        }
        Some(Self {
            min,
            max,
            restore,
            close,
        })
    }

    pub fn availability(&self) -> u8 {
        let mut flags = 0;
        if self.min.is_some() {
            flags |= ICON_FLAG_MIN;
        }
        if self.max.is_some() {
            flags |= ICON_FLAG_MAX;
        }
        if self.restore.is_some() {
            flags |= ICON_FLAG_RESTORE;
        }
        if self.close.is_some() {
            flags |= ICON_FLAG_CLOSE;
        }
        flags
    }

    /// Bitmask of icons whose hover state is a pre-rendered Aurorae sprite.
    pub fn explicit_hover_availability(&self) -> u8 {
        let mut flags = 0;
        for (flag, source) in [
            (ICON_HOVER_FLAG_MIN, &self.min),
            (ICON_HOVER_FLAG_MAX, &self.max),
            (ICON_HOVER_FLAG_RESTORE, &self.restore),
            (ICON_HOVER_FLAG_CLOSE, &self.close),
        ] {
            if source
                .as_ref()
                .is_some_and(|source| source.hover_pixels.is_some())
            {
                flags |= flag;
            }
        }
        flags
    }

    /// Build normal and hovered image textures for the active icon set.
    pub fn images(&self, fg: [u8; 3], bg: [u8; 3], generation: u64) -> Vec<Image> {
        let mut out = Vec::new();
        for (id, hover_id, source) in [
            (WIN_MIN_ID, WIN_MIN_HOVER_ID, &self.min),
            (WIN_MAX_ID, WIN_MAX_HOVER_ID, &self.max),
            (WIN_RESTORE_ID, WIN_RESTORE_HOVER_ID, &self.restore),
            (WIN_CLOSE_ID, WIN_CLOSE_HOVER_ID, &self.close),
        ] {
            let Some(source) = source else {
                continue;
            };
            out.push(source.image(id, fg, false, generation));
            out.push(source.image(hover_id, bg, true, generation));
        }
        out
    }
}

impl SourceIcon {
    fn image(&self, id: u32, tint: [u8; 3], force_tint: bool, generation: u64) -> Image {
        let pixels = if force_tint {
            if let Some(hover) = &self.hover_pixels {
                hover.clone()
            } else {
                let mut pixels = Vec::with_capacity(self.pixels.len());
                for px in self.pixels.as_chunks::<4>().0 {
                    pixels.extend_from_slice(&[tint[0], tint[1], tint[2], px[3]]);
                }
                pixels
            }
        } else if self.monochrome {
            let mut pixels = Vec::with_capacity(self.pixels.len());
            for px in self.pixels.as_chunks::<4>().0 {
                pixels.extend_from_slice(&[tint[0], tint[1], tint[2], px[3]]);
            }
            pixels
        } else {
            self.pixels.clone()
        };
        Image {
            id,
            width: self.width,
            height: self.height,
            generation,
            pixels,
        }
    }
}

struct ThemeContext {
    config_home: PathBuf,
    data_home: PathBuf,
    home: PathBuf,
    data_dirs: Vec<PathBuf>,
    override_theme: Option<String>,
    kde: bool,
}

impl ThemeContext {
    fn from_env() -> Self {
        let home = env_path("HOME").unwrap_or_default();
        let config_home = env_path("XDG_CONFIG_HOME")
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| home.join(".config"));
        let data_home = env_path("XDG_DATA_HOME")
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| home.join(".local/share"));
        let data_dirs = match std::env::var("XDG_DATA_DIRS") {
            Ok(value) if !value.trim().is_empty() => std::env::split_paths(&value).collect(),
            _ => vec![
                PathBuf::from("/usr/local/share"),
                PathBuf::from("/usr/share"),
            ],
        };
        let override_theme = std::env::var("DARKY_ICON_THEME")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| safe_theme_name(v));
        let desktop = std::env::var("XDG_CURRENT_DESKTOP")
            .unwrap_or_default()
            .to_ascii_lowercase();
        let kde = desktop.contains("kde")
            || desktop.contains("plasma")
            || std::env::var("KDE_FULL_SESSION").is_ok_and(|v| v.eq_ignore_ascii_case("true"));
        Self {
            config_home,
            data_home,
            home,
            data_dirs,
            override_theme,
            kde,
        }
    }

    fn is_kde(&self) -> bool {
        self.kde
    }

    /// Only consult `kwinrc` when KWin is actually the running desktop and the
    /// user did not request an explicit icon theme.
    fn should_use_kde_decoration(&self) -> bool {
        self.override_theme.is_none() && self.is_kde()
    }

    fn kde_decoration(&self) -> Option<KdeDecoration> {
        let text = std::fs::read_to_string(self.config_home.join("kwinrc")).ok()?;
        parse_kwin_decoration(&text)
    }

    fn base_dirs(&self) -> Vec<PathBuf> {
        let mut dirs = Vec::new();
        push_unique(&mut dirs, self.data_home.join("icons"));
        push_unique(&mut dirs, self.home.join(".icons"));
        for dir in &self.data_dirs {
            push_unique(&mut dirs, dir.join("icons"));
        }
        dirs
    }

    fn active_theme(&self) -> String {
        if let Some(theme) = &self.override_theme {
            if safe_theme_name(theme) {
                return theme.clone();
            }
        }
        if let Ok(text) = std::fs::read_to_string(self.config_home.join("kdeglobals")) {
            if let Some(theme) = parse_kde_icon_theme(&text) {
                return theme;
            }
        }
        if let Some(theme) = gsettings_icon_theme() {
            return theme;
        }
        for ini in ["gtk-3.0/settings.ini", "gtk-4.0/settings.ini"] {
            if let Ok(text) = std::fs::read_to_string(self.config_home.join(ini)) {
                if let Some(theme) = parse_gtk_icon_theme(&text) {
                    return theme;
                }
            }
        }
        "hicolor".to_string()
    }
}

/// Reject theme names that could escape the icon search roots. Theme names are
/// single directory components, so separators are rejected as well.
fn safe_theme_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('/')
        && !name.contains('\0')
        && !name.contains("..")
        && !name.contains('/')
        && !name.contains('\\')
}

/// Reject absolute or parent-traversing relative subdirectories from
/// `index.theme` (`Directories=`/`ScaledDirectories=`). Normal nested paths
/// such as `22x22/actions` remain valid.
fn safe_theme_subdir(path: &str) -> bool {
    !path.is_empty() && !path.starts_with('/') && !path.contains('\0') && !path.contains("..")
}

fn env_path(key: &str) -> Option<PathBuf> {
    std::env::var_os(key)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn push_unique(list: &mut Vec<PathBuf>, dir: PathBuf) {
    if !list.iter().any(|existing| existing == &dir) {
        list.push(dir);
    }
}

/// Active KWin window decoration (`kwinrc` `[org.kde.kdecoration2]` or `3`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KdeDecoration {
    pub library: String,
    pub theme: String,
}

/// Read the KWin decoration library and theme from `kwinrc` text.
pub fn parse_kwin_decoration(text: &str) -> Option<KdeDecoration> {
    let mut library = String::new();
    let mut theme = String::new();
    let mut in_group = false;
    let mut found = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') && line.ends_with(']') {
            in_group = line == "[org.kde.kdecoration2]" || line == "[org.kde.kdecoration3]";
            continue;
        }
        if !in_group {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim().trim_matches('"');
        if value.is_empty() {
            continue;
        }
        match key.trim() {
            "library" => {
                library = value.to_string();
                found = true;
            }
            "theme" if safe_theme_name(value) => {
                theme = value.to_string();
                found = true;
            }
            _ => {}
        }
    }
    found.then_some(KdeDecoration { library, theme })
}

fn kde_aurorae_theme_dir(ctx: &ThemeContext, theme: &str) -> Option<PathBuf> {
    if !safe_theme_name(theme) {
        return None;
    }
    let mut dirs = Vec::new();
    push_unique(&mut dirs, ctx.data_home.join("aurorae/themes").join(theme));
    push_unique(
        &mut dirs,
        ctx.home.join(".local/share/aurorae/themes").join(theme),
    );
    for data in &ctx.data_dirs {
        push_unique(&mut dirs, data.join("aurorae/themes").join(theme));
    }
    dirs.into_iter().find(|dir| {
        dir.is_dir()
            && ["minimize.svg", "maximize.svg", "close.svg"]
                .iter()
                .any(|file| dir.join(file).is_file())
    })
}

fn gsettings_icon_theme() -> Option<String> {
    let output = Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "icon-theme"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let value = String::from_utf8_lossy(&output.stdout);
    let value = value.trim().trim_matches('\'').trim_matches('"');
    if safe_theme_name(value) {
        Some(value.to_string())
    } else {
        None
    }
}

/// Read `[Icons] Theme` from the text of `kdeglobals`.
pub fn parse_kde_icon_theme(text: &str) -> Option<String> {
    let mut in_icons = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') && line.ends_with(']') {
            in_icons = line == "[Icons]";
            continue;
        }
        if !in_icons {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim() == "Theme" {
            let value = value.trim();
            if safe_theme_name(value) {
                return Some(value.to_string());
            }
        }
    }
    None
}

/// Read `gtk-icon-theme-name` from a GTK `settings.ini` file.
pub fn parse_gtk_icon_theme(text: &str) -> Option<String> {
    for line in text.lines() {
        let line = line.trim();
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim() == "gtk-icon-theme-name" {
            let value = value.trim().trim_matches('"').trim_matches('\'');
            if safe_theme_name(value) {
                return Some(value.to_string());
            }
        }
    }
    None
}

fn parse_index_theme(text: &str) -> (Vec<String>, Vec<String>) {
    let mut dirs = Vec::new();
    let mut inherits = Vec::new();
    let mut in_theme = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') && line.ends_with(']') {
            in_theme = line == "[Icon Theme]";
            continue;
        }
        if !in_theme {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        match key.trim() {
            "Directories" | "ScaledDirectories" => {
                for entry in value
                    .split(',')
                    .map(str::trim)
                    .filter(|s| safe_theme_subdir(s))
                {
                    if !dirs.iter().any(|existing| existing == entry) {
                        dirs.push(entry.to_string());
                    }
                }
            }
            "Inherits" => {
                for entry in value
                    .split(',')
                    .map(str::trim)
                    .filter(|s| safe_theme_name(s))
                {
                    if !inherits.iter().any(|existing| existing == entry) {
                        inherits.push(entry.to_string());
                    }
                }
            }
            _ => {}
        }
    }
    (dirs, inherits)
}

fn theme_chain(base_dirs: &[PathBuf], theme: &str) -> Vec<String> {
    let mut chain = Vec::new();
    let mut queue = VecDeque::new();
    queue.push_back(theme.to_string());
    while let Some(name) = queue.pop_front() {
        if !safe_theme_name(&name) || chain.iter().any(|existing| existing == &name) {
            continue;
        }
        let mut inherits = Vec::new();
        for base in base_dirs {
            let index = base.join(&name).join("index.theme");
            let Ok(text) = std::fs::read_to_string(index) else {
                continue;
            };
            let (_, parents) = parse_index_theme(&text);
            for parent in parents {
                if !inherits.iter().any(|existing| existing == &parent) {
                    inherits.push(parent);
                }
            }
        }
        chain.push(name);
        for parent in inherits {
            if safe_theme_name(&parent) && !chain.iter().any(|existing| existing == &parent) {
                queue.push_back(parent);
            }
        }
    }
    if !chain.iter().any(|name| name == "hicolor") {
        chain.push("hicolor".to_string());
    }
    chain
}

fn theme_dirs(base: &Path, theme: &str) -> Vec<PathBuf> {
    if !safe_theme_name(theme) {
        return Vec::new();
    }
    let theme_dir = base.join(theme);
    let mut dirs = Vec::new();
    if let Ok(text) = std::fs::read_to_string(theme_dir.join("index.theme")) {
        let (entries, _) = parse_index_theme(&text);
        for entry in entries {
            if !safe_theme_subdir(&entry) {
                continue;
            }
            let dir = theme_dir.join(entry);
            if !dirs.iter().any(|existing| existing == &dir) {
                dirs.push(dir);
            }
        }
    }
    for entry in [
        "22x22/actions",
        "24x24/actions",
        "32x32/actions",
        "scalable/actions",
        "symbolic/actions",
        "symbolic/ui",
        "actions/22",
        "actions/24",
        "actions/32",
        "ui",
    ] {
        let dir = theme_dir.join(entry);
        if dir.is_dir() && !dirs.iter().any(|existing| existing == &dir) {
            dirs.push(dir);
        }
    }
    dirs
}

fn dir_size_hint(dir: &str) -> f32 {
    if dir.contains("scalable") {
        return 22.0;
    }
    let mut digits = String::new();
    for ch in dir.chars() {
        if ch.is_ascii_digit() {
            digits.push(ch);
        } else if !digits.is_empty() {
            break;
        }
    }
    digits.parse::<f32>().unwrap_or(22.0)
}

struct Candidate {
    path: PathBuf,
    score: f32,
}

fn find_icon(base_dirs: &[PathBuf], chain: &[String], name: &str) -> Option<PathBuf> {
    let names = [name.to_string(), format!("{name}-symbolic")];
    for theme in chain {
        if !safe_theme_name(theme) {
            continue;
        }
        for base in base_dirs {
            let theme_dir = base.join(theme);
            if !theme_dir.is_dir() {
                continue;
            }
            let mut best: Option<Candidate> = None;
            for dir in theme_dirs(base, theme) {
                let dir_text = dir.to_string_lossy();
                let size_score = (dir_size_hint(&dir_text) - 22.0).abs();
                let dir_symbolic = dir_text.contains("symbolic");
                for (index, icon_name) in names.iter().enumerate() {
                    let symbolic = index == 1 || dir_symbolic;
                    for (ext_index, ext) in ["svg", "png"].iter().enumerate() {
                        let path = dir.join(format!("{icon_name}.{ext}"));
                        if !path.is_file() {
                            continue;
                        }
                        let score =
                            size_score + if symbolic { 4.0 } else { 0.0 } + ext_index as f32 * 0.5;
                        if best.as_ref().is_none_or(|current| score < current.score) {
                            best = Some(Candidate {
                                path: path.clone(),
                                score,
                            });
                        }
                    }
                }
            }
            if let Some(best) = best {
                return Some(best.path);
            }
        }
    }
    None
}

fn load_icon(path: &Path) -> Option<SourceIcon> {
    let ext = path.extension()?.to_string_lossy().to_ascii_lowercase();
    let (width, height, pixels) = match ext.as_str() {
        "svg" => {
            let text = std::fs::read_to_string(path).ok()?;
            let text = resolve_current_color(&text);
            rasterize_svg(&text, path.parent(), ICON_SIZE)?
        }
        "png" => {
            let bytes = std::fs::read(path).ok()?;
            crate::decode_png_rgba(&bytes)?
        }
        _ => return None,
    };
    if width == 0 || height == 0 || pixels.len() != (width * height * 4) as usize {
        return None;
    }
    let symbolic = path
        .to_string_lossy()
        .split('/')
        .any(|part| part == "symbolic" || part.ends_with("-symbolic.svg"))
        || path
            .file_stem()
            .is_some_and(|stem| stem.to_string_lossy().ends_with("-symbolic"));
    let monochrome = symbolic || detect_monochrome(&pixels);
    Some(SourceIcon {
        width,
        height,
        pixels,
        hover_pixels: None,
        monochrome,
    })
}

const AURORAE_SPRITE_IDS: &[&str] = &[
    "active-center",
    "hover-center",
    "pressed-center",
    "inactive-center",
    "deactivated-center",
];

fn load_aurorae_icon(path: &Path) -> Option<SourceIcon> {
    let ext = path.extension()?.to_string_lossy().to_ascii_lowercase();
    if ext != "svg" {
        return load_icon(path);
    }
    let text = std::fs::read_to_string(path).ok()?;
    let text = resolve_current_color(&text);
    let options = resvg::usvg::Options {
        resources_dir: path.parent().map(Path::to_path_buf),
        ..Default::default()
    };
    let resolvers = resvg::usvg::Resolvers::default();
    let tree = resvg::usvg::Tree::from_str(&text, &options, &resolvers).ok()?;
    let is_sprite = AURORAE_SPRITE_IDS
        .iter()
        .any(|id| tree.node_by_id(id).is_some());
    if !is_sprite {
        // Plain single-icon SVG (not an Aurorae sprite sheet).
        return load_icon(path);
    }
    // Sprite sheets contain all button states side by side. Render only the
    // active and hover nodes instead of squashing the whole sheet.
    let active = tree.node_by_id("active-center")?;
    let (width, height, pixels) = rasterize_svg_node(active, ICON_SIZE)?;
    let hover_pixels = tree
        .node_by_id("hover-center")
        .and_then(|node| rasterize_svg_node(node, ICON_SIZE))
        .map(|(_, _, pixels)| pixels);
    if width == 0 || height == 0 || pixels.len() != (width * height * 4) as usize {
        return None;
    }
    let monochrome = detect_monochrome(&pixels);
    Some(SourceIcon {
        width,
        height,
        pixels,
        hover_pixels,
        monochrome,
    })
}

fn find_css_color(svg: &str, start: usize) -> Option<String> {
    let mut search_from = start.min(svg.len());
    while let Some(offset) = svg[search_from..].find("color") {
        let idx = search_from + offset;
        search_from = idx + 5;
        // Match the `color` property itself, not a suffix such as
        // `background-color` / `border-color` or an identifier fragment.
        if let Some(prev) = svg[..idx].chars().next_back() {
            if prev.is_ascii_alphanumeric() || prev == '-' || prev == '_' {
                continue;
            }
        }
        let rest = svg[search_from..].trim_start();
        let Some(rest) = rest.strip_prefix(':') else {
            continue;
        };
        let rest = rest.trim_start();
        let Some(hex) = rest.strip_prefix('#') else {
            continue;
        };
        let digits: String = hex
            .chars()
            .take_while(|ch| ch.is_ascii_hexdigit())
            .collect();
        if digits.len() >= 6 {
            return Some(format!("#{}", &digits[..6]));
        }
        if digits.len() >= 3 {
            return Some(format!("#{}", &digits[..3]));
        }
    }
    None
}

fn resolve_current_color(svg: &str) -> String {
    let color = svg
        .find(".ColorScheme-Text")
        .and_then(|idx| find_css_color(svg, idx))
        .or_else(|| find_css_color(svg, 0));
    let fallback = color.as_deref().unwrap_or("#000000");
    svg.replace("currentColor", fallback)
}

fn rasterize_svg(
    svg: &str,
    resources_dir: Option<&Path>,
    size: u32,
) -> Option<(u32, u32, Vec<u8>)> {
    let options = resvg::usvg::Options {
        resources_dir: resources_dir.map(Path::to_path_buf),
        ..Default::default()
    };
    let resolvers = resvg::usvg::Resolvers::default();
    let tree = resvg::usvg::Tree::from_str(svg, &options, &resolvers).ok()?;
    let original = tree.size();
    let w = original.width();
    let h = original.height();
    if !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 {
        return None;
    }
    let scale = (size as f32 / w.max(h)).max(0.0001);
    let tx = (size as f32 - w * scale) * 0.5;
    let ty = (size as f32 - h * scale) * 0.5;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size)?;
    let transform = resvg::tiny_skia::Transform::from_row(scale, 0.0, 0.0, scale, tx, ty);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    Some((size, size, pixmap_to_rgba(&pixmap)))
}

fn rasterize_svg_node(node: &resvg::usvg::Node, size: u32) -> Option<(u32, u32, Vec<u8>)> {
    let bbox = node.abs_layer_bounding_box()?;
    let w = bbox.width();
    let h = bbox.height();
    if !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 {
        return None;
    }
    let scale = (size as f32 / w.max(h)).max(0.0001);
    let tx = (size as f32 - w * scale) * 0.5;
    let ty = (size as f32 - h * scale) * 0.5;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size)?;
    let transform = resvg::tiny_skia::Transform::from_row(scale, 0.0, 0.0, scale, tx, ty);
    resvg::render_node(node, transform, &mut pixmap.as_mut())?;
    Some((size, size, pixmap_to_rgba(&pixmap)))
}

fn pixmap_to_rgba(pixmap: &resvg::tiny_skia::Pixmap) -> Vec<u8> {
    let mut pixels = Vec::with_capacity(pixmap.pixels().len() * 4);
    for pixel in pixmap.pixels() {
        let color = pixel.demultiply();
        pixels.extend_from_slice(&[color.red(), color.green(), color.blue(), color.alpha()]);
    }
    pixels
}

fn detect_monochrome(pixels: &[u8]) -> bool {
    for px in pixels.as_chunks::<4>().0 {
        if px[3] < 32 {
            continue;
        }
        let max = px[0].max(px[1]).max(px[2]);
        let min = px[0].min(px[1]).min(px[2]);
        if max - min > 32 {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "darky-icons-{}-{tag}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn parses_kde_and_gtk_theme_settings() {
        let kde = "[General]\nColorScheme=BreezeDark\n\n[Icons]\nTheme=Papirus-Dark\n";
        assert_eq!(parse_kde_icon_theme(kde).as_deref(), Some("Papirus-Dark"));
        assert_eq!(parse_kde_icon_theme("[General]\nTheme=Nope\n"), None);
        let gtk = "[Settings]\ngtk-icon-theme-name=Adwaita\n";
        assert_eq!(parse_gtk_icon_theme(gtk).as_deref(), Some("Adwaita"));
    }

    #[test]
    fn follows_theme_inheritance_and_prefers_svg_actions() {
        let root = temp_dir("inherit");
        let data_home = root.join("data");
        let base = data_home.join("icons");
        let child = base.join("custom");
        let parent = base.join("parent");
        std::fs::create_dir_all(child.join("22x22/actions")).unwrap();
        std::fs::create_dir_all(parent.join("22x22/actions")).unwrap();
        std::fs::write(
            child.join("index.theme"),
            "[Icon Theme]\nName=Custom\nInherits=parent,hicolor\nDirectories=22x22/actions\n",
        )
        .unwrap();
        std::fs::write(parent.join("index.theme"), "[Icon Theme]\nName=Parent\n").unwrap();
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="22" height="22" viewBox="0 0 22 22"><g transform="translate(3,3)"><path style="fill:currentColor" d="M 5,10 L 5,12 L 11,12 L 11,10 Z"/></g></svg>"##;
        std::fs::write(child.join("22x22/actions/window-minimize.svg"), svg).unwrap();
        std::fs::write(parent.join("22x22/actions/window-close.svg"), svg).unwrap();
        let dirs = vec![base];
        let chain = theme_chain(&dirs, "custom");
        assert_eq!(chain, vec!["custom", "parent", "hicolor"]);
        assert_eq!(
            find_icon(&dirs, &chain, "window-minimize"),
            Some(child.join("22x22/actions/window-minimize.svg"))
        );
        assert_eq!(
            find_icon(&dirs, &chain, "window-close"),
            Some(parent.join("22x22/actions/window-close.svg"))
        );
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn renders_monochrome_svg_and_tints_hover_variants() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="22" height="22" viewBox="0 0 22 22"><defs><style>.ColorScheme-Text { color:#dfdfdf; }</style></defs><path style="fill:currentColor" d="M 5,10 L 5,12 L 11,12 L 11,10 Z"/></svg>"##;
        let resolved = resolve_current_color(svg);
        assert!(resolved.contains("#dfdfdf"));
        assert!(!resolved.contains("currentColor"));
        let (w, h, pixels) = rasterize_svg(&resolved, None, 32).unwrap();
        assert_eq!((w, h), (32, 32));
        assert!(detect_monochrome(&pixels));
        let source = SourceIcon {
            width: w,
            height: h,
            pixels,
            hover_pixels: None,
            monochrome: true,
        };
        let normal = source.image(WIN_MIN_ID, [10, 20, 30], false, 1);
        let hover = source.image(WIN_MIN_HOVER_ID, [200, 210, 220], true, 1);
        let opaque = normal
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .find(|px| px[3] > 200)
            .expect("opaque pixel");
        assert_eq!(&opaque[..3], &[10, 20, 30]);
        let hover_px = hover
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .find(|px| px[3] > 200)
            .expect("opaque hover pixel");
        assert_eq!(&hover_px[..3], &[200, 210, 220]);
    }

    #[test]
    fn parses_kwin_decoration_settings() {
        let rc = "[org.kde.kdecoration2]\nlibrary=org.kde.vinyl\ntheme=Vinyl\n";
        assert_eq!(
            parse_kwin_decoration(rc),
            Some(KdeDecoration {
                library: "org.kde.vinyl".to_string(),
                theme: "Vinyl".to_string(),
            })
        );
        let rc3 = "[org.kde.kdecoration3]\nlibrary=org.kde.aurorae\ntheme=Materia\n";
        assert_eq!(
            parse_kwin_decoration(rc3),
            Some(KdeDecoration {
                library: "org.kde.aurorae".to_string(),
                theme: "Materia".to_string(),
            })
        );
        assert_eq!(parse_kwin_decoration("[Other]\nlibrary=x\n"), None);
    }

    #[test]
    fn loads_aurorae_button_assets() {
        let root = temp_dir("aurorae");
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="22" height="22" viewBox="0 0 22 22"><path fill="#ffffff" d="M 5,10 L 5,12 L 11,12 L 11,10 Z"/></svg>"##;
        std::fs::write(root.join("minimize.svg"), svg).unwrap();
        std::fs::write(root.join("maximize.svg"), svg).unwrap();
        std::fs::write(root.join("close.svg"), svg).unwrap();
        let sources = WindowIconSources::load_aurorae(&root).expect("aurorae assets");
        assert_eq!(
            sources.availability(),
            ICON_FLAG_MIN | ICON_FLAG_MAX | ICON_FLAG_RESTORE | ICON_FLAG_CLOSE
        );
        let empty = temp_dir("aurorae-empty");
        assert!(WindowIconSources::load_aurorae(&empty).is_none());
        let _ = std::fs::remove_dir_all(root);
        let _ = std::fs::remove_dir_all(empty);
    }

    #[test]
    fn does_not_tint_multicolour_icons() {
        let pixels = vec![
            255, 0, 0, 255, // red
            0, 0, 255, 255, // blue
        ];
        assert!(!detect_monochrome(&pixels));
        let source = SourceIcon {
            width: 2,
            height: 1,
            pixels,
            hover_pixels: None,
            monochrome: false,
        };
        let image = source.image(WIN_CLOSE_ID, [1, 2, 3], false, 1);
        assert_eq!(&image.pixels[..4], &[255, 0, 0, 255]);
    }
    #[test]
    fn renders_only_active_and_hover_aurorae_sprite_nodes() {
        let root = temp_dir("aurorae-sprite");
        let sprite = r##"<svg xmlns="http://www.w3.org/2000/svg" width="48" height="24" viewBox="0 0 48 24">
  <g id="active-center" transform="translate(0,0)"><rect x="2" y="2" width="20" height="20" fill="#ff0000"/></g>
  <g id="hover-center" transform="translate(24,0)"><rect x="2" y="2" width="20" height="20" fill="#0000ff"/></g>
  <g id="inactive-center" transform="translate(0,0)"><rect x="2" y="2" width="20" height="20" fill="#00ff00"/></g>
</svg>"##;
        std::fs::write(root.join("minimize.svg"), sprite).unwrap();
        let sources = WindowIconSources::load_aurorae(&root).expect("aurorae sprite");
        assert_eq!(
            sources.explicit_hover_availability() & ICON_HOVER_FLAG_MIN,
            ICON_HOVER_FLAG_MIN
        );
        let min = sources.min.expect("minimize");
        assert!(!min.monochrome);
        assert_eq!((min.width, min.height), (ICON_SIZE, ICON_SIZE));
        assert!(min.hover_pixels.is_some());
        let normal = min.image(WIN_MIN_ID, [0, 0, 0], false, 1);
        let hover = min.image(WIN_MIN_HOVER_ID, [0, 0, 0], true, 1);
        let opaque: Vec<&[u8]> = normal
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[3] > 200)
            .map(|px| &px[..])
            .collect();
        assert!(!opaque.is_empty());
        assert!(opaque
            .iter()
            .all(|px| px[0] > 200 && px[1] < 50 && px[2] < 50));
        let hover_opaque: Vec<&[u8]> = hover
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|px| px[3] > 200)
            .map(|px| &px[..])
            .collect();
        assert!(!hover_opaque.is_empty());
        assert!(hover_opaque
            .iter()
            .all(|px| px[2] > 200 && px[0] < 50 && px[1] < 50));
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn detects_monochrome_per_pixel_chroma() {
        // Each channel globally stays within 20 levels, but every pixel is
        // strongly coloured (orange-ish), so the icon is not monochrome.
        let colored = vec![
            120, 80, 0, 255, //
            100, 100, 0, 255,
        ];
        assert!(!detect_monochrome(&colored));
        let gray = vec![
            40, 40, 40, 255, //
            50, 48, 46, 255,
        ];
        assert!(detect_monochrome(&gray));
        let transparent = vec![255, 0, 0, 0, 0, 0, 0, 0];
        assert!(detect_monochrome(&transparent));
    }

    #[test]
    fn css_color_requires_property_boundary() {
        let svg = "background-color:#000000; color:#ffffff;";
        assert_eq!(find_css_color(svg, 0).as_deref(), Some("#ffffff"));
        let style = ".ColorScheme-Text { background-color: #111111; color: #abcdef; }";
        let start = style.find(".ColorScheme-Text").unwrap();
        assert_eq!(find_css_color(style, start).as_deref(), Some("#abcdef"));
        assert_eq!(find_css_color("mycolor:#123456;", 0), None);
    }

    #[test]
    fn rejects_theme_and_subdirectory_traversal() {
        assert!(safe_theme_name("Papirus-Dark"));
        for bad in [
            "",
            "/etc/passwd",
            "../escape",
            "foo/bar",
            "foo\0bar",
            "a\\b",
        ] {
            assert!(!safe_theme_name(bad), "accepted unsafe theme {bad:?}");
        }
        assert!(safe_theme_subdir("22x22/actions"));
        for bad in ["", "/etc/passwd", "../escape", "22x22/../../etc", "a\0b"] {
            assert!(!safe_theme_subdir(bad), "accepted unsafe subdir {bad:?}");
        }
        assert_eq!(parse_kde_icon_theme("[Icons]\nTheme=../../etc\n"), None);
        assert_eq!(
            parse_gtk_icon_theme("[Settings]\ngtk-icon-theme-name=/tmp/evil\n"),
            None
        );
        let rc = "[org.kde.kdecoration2]\nlibrary=org.kde.aurorae\ntheme=../evil\n";
        let deco = parse_kwin_decoration(rc).expect("library still parsed");
        assert_eq!(deco.theme, "");

        let root = temp_dir("traversal");
        let base = root.join("icons");
        let child = base.join("child");
        let escape = root.join("escape");
        std::fs::create_dir_all(child.join("22x22/actions")).unwrap();
        std::fs::create_dir_all(&escape).unwrap();
        std::fs::write(
            child.join("index.theme"),
            "[Icon Theme]\nInherits=../escape,/etc,parent\nDirectories=../../escape,22x22/actions\n",
        )
        .unwrap();
        std::fs::write(
            escape.join("window-close.svg"),
            "<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
        )
        .unwrap();
        let dirs = vec![base];
        let chain = theme_chain(&dirs, "../child");
        assert_eq!(chain, vec!["hicolor"]);
        let chain = theme_chain(&dirs, "child");
        assert_eq!(chain, vec!["child", "parent", "hicolor"]);
        let resolved = theme_dirs(&dirs[0], "child");
        assert_eq!(resolved, vec![child.join("22x22/actions")]);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn ignores_kwinrc_outside_kde() {
        let root = temp_dir("non-kde");
        let config = root.join("config");
        let data = root.join("data");
        std::fs::create_dir_all(&config).unwrap();
        let theme_dir = data.join("aurorae/themes/Materia");
        std::fs::create_dir_all(&theme_dir).unwrap();
        std::fs::write(
            config.join("kwinrc"),
            "[org.kde.kdecoration3]\nlibrary=org.kde.aurorae\ntheme=Materia\n",
        )
        .unwrap();
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><g id="active-center"><path fill="#ffffff" d="M 5,10 L 5,12 L 11,12 L 11,10 Z"/></g></svg>"##;
        std::fs::write(theme_dir.join("minimize.svg"), svg).unwrap();
        let mut ctx = ThemeContext {
            config_home: config,
            data_home: data,
            home: root.clone(),
            data_dirs: Vec::new(),
            override_theme: None,
            kde: false,
        };
        assert!(ctx.kde_decoration().is_some());
        assert!(!ctx.should_use_kde_decoration());
        ctx.kde = true;
        assert!(ctx.should_use_kde_decoration());
        let _ = std::fs::remove_dir_all(root);
    }
}
