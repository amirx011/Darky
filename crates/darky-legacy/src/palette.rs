//! Colour themes shared by every legacy terminal writer.

#[derive(Clone, Debug)]
pub struct Palette {
    pub key: &'static str,
    pub name: &'static str,
    pub scheme: &'static str,
    pub cursor_pastel: &'static str,
    pub bg: &'static str,
    pub fg: &'static str,
    pub cursor: &'static str,
    pub colors: [&'static str; 16],
    pub accent: &'static str,
    pub light: bool,
    pub ff_ramp: Vec<(i32, i32, i32)>,
    pub ff_user: (i32, i32, i32),
    pub ff_dim: (i32, i32, i32),
}

pub const THEMES: [&str; 12] = [
    "blue",
    "orange",
    "purple",
    "green",
    "teal",
    "rose",
    "blue-light",
    "orange-light",
    "purple-light",
    "green-light",
    "teal-light",
    "rose-light",
];

pub fn hex_rgb(hex: &str) -> (i32, i32, i32) {
    let h = hex.trim_start_matches('#');
    let r = i32::from_str_radix(h.get(0..2).unwrap_or("00"), 16).unwrap_or(0);
    let g = i32::from_str_radix(h.get(2..4).unwrap_or("00"), 16).unwrap_or(0);
    let b = i32::from_str_radix(h.get(4..6).unwrap_or("00"), 16).unwrap_or(0);
    (r, g, b)
}

/// Mix a towards b by `pct` percent of b, rounding to nearest channel like
/// the shell's `(a * (100 - pct) + b * pct + 50) / 100`.
pub fn hex_mix(a: &str, b: &str, pct: i32) -> (i32, i32, i32) {
    let (ar, ag, ab) = hex_rgb(a);
    let (br, bg, bb) = hex_rgb(b);
    (
        (ar * (100 - pct) + br * pct + 50) / 100,
        (ag * (100 - pct) + bg * pct + 50) / 100,
        (ab * (100 - pct) + bb * pct + 50) / 100,
    )
}

fn raw(key: &str) -> Option<Palette> {
    let key = *THEMES.iter().find(|k| **k == key)?;
    let (lname, scheme, cursor_pastel, bg, fg, cursor, colors, accent, light) = match key {
        "blue" => (
            "Darky Blue",
            "DarkyBlue",
            "94B9F8",
            "151C24",
            "F3F7FD",
            "94B9F8",
            [
                "151C24", "F08282", "8CD2A0", "E6C88C", "94B9F8", "AAA0E4", "76CADE", "D8E3F3",
                "263241", "FFA0A0", "AAE6B9", "F5DCA5", "B4D0FF", "C6BEF8", "96E1F5", "F3F7FD",
            ],
            "94B9F8",
            false,
        ),
        "orange" => (
            "Darky Orange",
            "DarkyOrange",
            "F08C5F",
            "1C1511",
            "F0E8DE",
            "F08C5F",
            [
                "1E1713", "F08282", "8CD2A0", "E6C88C", "F08C5F", "C8A5E1", "76CADE", "E2D8CC",
                "30261E", "FFA0A0", "AAE6B9", "F5DCA5", "FFAF82", "E1C3F5", "96E1F5", "F6F0E8",
            ],
            "E95420",
            false,
        ),
        "purple" => (
            "Darky Purple",
            "DarkyPurple",
            "BD93F9",
            "282a36",
            "f8f8f2",
            "bd93f9",
            [
                "21222c", "ff5555", "50fa7b", "f1fa8c", "bd93f9", "ff79c6", "8be9fd", "f8f8f2",
                "44475a", "ff7878", "6eff96", "ffffa5", "d6acff", "ff96d7", "a5f5ff", "ffffff",
            ],
            "BD93F9",
            false,
        ),
        "green" => (
            "Darky Green",
            "DarkyGreen",
            "9DD6A4",
            "151C24",
            "F3F7FD",
            "9DD6A4",
            [
                "151C24", "F08282", "8CD2A0", "E6C88C", "9DD6A4", "AAA0E4", "76CADE", "D8E3F3",
                "263241", "FFA0A0", "AAE6B9", "F5DCA5", "BEEBC4", "C6BEF8", "96E1F5", "F3F7FD",
            ],
            "9DD6A4",
            false,
        ),
        "teal" => (
            "Darky Teal",
            "DarkyTeal",
            "5FE0D0",
            "060D0C",
            "EFFAF8",
            "5FE0D0",
            [
                "060D0C", "F07178", "8CE99A", "F2D48A", "6CB6FF", "D0A9F5", "5FE0D0", "D8ECEA",
                "557079", "FF8B92", "A8F5B4", "FFE7A8", "93CBFF", "E3C4FF", "8CF2E6", "EFFAF8",
            ],
            "5FE0D0",
            false,
        ),
        "rose" => (
            "Darky Rose",
            "DarkyRose",
            "FF8FB8",
            "0F070B",
            "FBEEF4",
            "FF8FB8",
            [
                "0F070B", "FF6B81", "8FD99A", "F5D48A", "8AB4FF", "E2A8FF", "7FE0E8", "F3DCE8",
                "705262", "FF8FA0", "AFEFB8", "FFE8AC", "A9C8FF", "F0C4FF", "A4EEF3", "FFF3F8",
            ],
            "F472B6",
            false,
        ),
        "blue-light" => (
            "Darky Blue Light",
            "DarkyBlueLight",
            "5B8FE0",
            "F4F7FC",
            "1B2430",
            "2E6BD6",
            [
                "2A3441", "B3261E", "2E7D32", "8A6A00", "1E6BE1", "7C4DBE", "0B7285", "5A677A",
                "637084", "D32F2F", "327F36", "8D6B00", "296ED0", "8857C8", "117B8E", "1B2430",
            ],
            "2E6BD6",
            true,
        ),
        "orange-light" => (
            "Darky Orange Light",
            "DarkyOrangeLight",
            "E07A45",
            "FDF6F0",
            "241A14",
            "C2410C",
            [
                "2B201A", "B3261E", "2E7D32", "956800", "B45309", "7C4DBE", "0B7285", "5A677A",
                "637084", "D32F2F", "327F36", "8D6B00", "A95D05", "8957C8", "117B8F", "241A14",
            ],
            "C2410C",
            true,
        ),
        "purple-light" => (
            "Darky Purple Light",
            "DarkyPurpleLight",
            "9B7BE0",
            "F8F7FC",
            "282A36",
            "6D4AC7",
            [
                "282A36", "C7254E", "2A7F50", "916A17", "6D4AC7", "B0338C", "0E7C86", "5A677A",
                "637084", "C64054", "307F51", "8F6B16", "7959DA", "B74496", "197C86", "282A36",
            ],
            "6D4AC7",
            true,
        ),
        "green-light" => (
            "Darky Green Light",
            "DarkyGreenLight",
            "6DBB77",
            "F4FBF5",
            "15201A",
            "2E7D32",
            [
                "243029", "B3261E", "2E7D32", "8A6A00", "26814B", "7C4DBE", "0B7285", "5A677A",
                "637084", "D32F2F", "308051", "906C00", "357F51", "8A58CA", "117C90", "15201A",
            ],
            "2E7D32",
            true,
        ),
        "teal-light" => (
            "Darky Teal Light",
            "DarkyTealLight",
            "0B7F75",
            "F1FBFA",
            "102322",
            "0B7F75",
            [
                "1D3331", "B3261E", "2E7D32", "8A6A00", "0F766E", "7C4DBE", "0B7285", "5A677A",
                "637084", "D32F2F", "338036", "8F6C00", "0C7F76", "8A58CA", "117C90", "102322",
            ],
            "0B7F75",
            true,
        ),
        "rose-light" => (
            "Darky Rose Light",
            "DarkyRoseLight",
            "D02571",
            "FDF3F8",
            "2A1621",
            "D02571",
            [
                "3B2A33", "B3261E", "2E7D32", "8A6A00", "BE185D", "7C4DBE", "0B7285", "5A677A",
                "637084", "D22F2F", "327E35", "8D6A00", "D02571", "8756C6", "107A8E", "2A1621",
            ],
            "D02571",
            true,
        ),
        _ => return None,
    };
    let (ar, ag, ab) = hex_rgb(accent);
    let (ramp_target, ramp_pct, user_target, user_pct) = if light {
        ("#000000", 45, "#000000", 25)
    } else {
        ("#ffffff", 68, "#ffffff", 55)
    };
    let (sr, sg, sb) = hex_mix(accent, ramp_target, ramp_pct);
    let mut ff_ramp = Vec::with_capacity(16);
    for i in 0..16 {
        ff_ramp.push((
            sr + (ar - sr) * i / 15,
            sg + (ag - sg) * i / 15,
            sb + (ab - sb) * i / 15,
        ));
    }
    let ff_user = hex_mix(accent, user_target, user_pct);
    let ff_dim_target = if light { "#000000" } else { bg };
    let ff_dim = hex_mix(accent, ff_dim_target, 35);
    Some(Palette {
        key,
        name: lname,
        scheme,
        cursor_pastel,
        bg,
        fg,
        cursor,
        colors,
        accent,
        light,
        ff_ramp,
        ff_user,
        ff_dim,
    })
}

pub fn get(key: &str) -> Option<Palette> {
    let key = key.to_ascii_lowercase();
    raw(&key)
}
