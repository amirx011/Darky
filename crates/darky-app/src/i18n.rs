//! UI strings. English is the default; Persian is used only when the system
//! locale is Persian (fa / fa-IR / fa_IR...). Persian UI is right-to-left.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    Fa,
}

pub fn detect_lang() -> Lang {
    for key in ["LC_ALL", "LC_MESSAGES", "LANG", "LANGUAGE"] {
        if let Ok(value) = std::env::var(key) {
            let value = value.trim();
            if value.is_empty() {
                continue;
            }
            let lower = value.to_ascii_lowercase();
            if lower.starts_with("fa") {
                return Lang::Fa;
            }
            return Lang::En;
        }
    }
    Lang::En
}

pub struct Msg {
    pub new_tab: &'static str,
    pub settings: &'static str,
    pub minimize: &'static str,
    pub maximize: &'static str,
    pub close: &'static str,
    pub close_settings: &'static str,
    pub close_tab: &'static str,
    pub appearance: &'static str,
    pub appearance_subtitle: &'static str,
    pub color_theme: &'static str,
    pub surface: &'static str,
    pub opacity: &'static str,
    pub typography: &'static str,
    pub font_family: &'static str,
    pub font_system: &'static str,
    pub font_size: &'static str,
    pub line_height: &'static str,
    pub padding: &'static str,
    pub terminal: &'static str,
    pub cursor: &'static str,
    pub cursor_block: &'static str,
    pub cursor_bar: &'static str,
    pub cursor_underline: &'static str,
    pub cursor_blink: &'static str,
    pub close_on_exit: &'static str,
    pub shell_override: &'static str,
    pub shell_override_hint: &'static str,
    pub reset_defaults: &'static str,
    pub theme_dark: &'static str,
    pub theme_light: &'static str,
    pub look_glass: &'static str,
    pub look_matte: &'static str,
    pub look_solid: &'static str,
    pub look_custom: &'static str,
    pub splash_tagline: &'static str,
    pub default_tab: &'static str,
    pub could_not_start_shell: &'static str,
    pub process_exited: &'static str,
}

static EN: Msg = Msg {
    new_tab: "New tab (Ctrl+Shift+T)",
    settings: "Settings (Ctrl+,)",
    minimize: "Minimize",
    maximize: "Maximize",
    close: "Close",
    close_settings: "Close settings",
    close_tab: "Close tab",
    appearance: "Appearance",
    appearance_subtitle: "Theme, transparency and terminal settings",
    color_theme: "Color theme",
    surface: "Surface",
    opacity: "Opacity",
    typography: "Typography",
    font_family: "Font family",
    font_system: "System monospace",
    font_size: "Font size",
    line_height: "Line height",
    padding: "Padding",
    terminal: "Terminal",
    cursor: "Cursor",
    cursor_block: "Block",
    cursor_bar: "Bar",
    cursor_underline: "Underline",
    cursor_blink: "Blinking cursor",
    close_on_exit: "Close tab when the shell exits",
    shell_override: "Shell override",
    shell_override_hint: "(blank = $SHELL)",
    reset_defaults: "Reset to defaults",
    theme_dark: "Dark",
    theme_light: "Light",
    look_glass: "Glass",
    look_matte: "Matte glass",
    look_solid: "Solid",
    look_custom: "Custom",
    splash_tagline: "A calmer, sharper place to type.",
    default_tab: "Terminal",
    could_not_start_shell: "Could not start shell: ",
    process_exited: "process exited",
};

static FA: Msg = Msg {
    new_tab: "تب جدید (Ctrl+Shift+T)",
    settings: "تنظیمات (Ctrl+,)",
    minimize: "کوچک کردن",
    maximize: "بزرگ کردن",
    close: "بستن",
    close_settings: "بستن تنظیمات",
    close_tab: "بستن تب",
    appearance: "ظاهر",
    appearance_subtitle: "تم، شفافیت و تنظیمات ترمینال",
    color_theme: "تم رنگی",
    surface: "پس‌زمینه",
    opacity: "شفافیت",
    typography: "فونت",
    font_family: "خانوادهٔ فونت",
    font_system: "مونواسپیس سیستم",
    font_size: "اندازهٔ فونت",
    line_height: "ارتفاع خط",
    padding: "حاشیهٔ داخلی",
    terminal: "ترمینال",
    cursor: "نشانگر",
    cursor_block: "بلوکی",
    cursor_bar: "خطی",
    cursor_underline: "زیرخط",
    cursor_blink: "چشمک‌زدن نشانگر",
    close_on_exit: "بستن تب وقتی شل خارج می‌شود",
    shell_override: "شل سفارشی",
    shell_override_hint: "(خالی = ‎$SHELL)",
    reset_defaults: "بازگشت به پیش‌فرض‌ها",
    theme_dark: "تیره",
    theme_light: "روشن",
    look_glass: "شیشه‌ای",
    look_matte: "شیشه‌ای مات",
    look_solid: "مات",
    look_custom: "سفارشی",
    splash_tagline: "جایی آرام‌تر و دقیق‌تر برای تایپ.",
    default_tab: "ترمینال",
    could_not_start_shell: "اجرای شل ممکن نشد: ",
    process_exited: "فرایند خارج شد",
};

pub fn messages(lang: Lang) -> &'static Msg {
    match lang {
        Lang::En => &EN,
        Lang::Fa => &FA,
    }
}

pub fn is_rtl(lang: Lang) -> bool {
    lang == Lang::Fa
}

pub fn theme_label(lang: Lang, id: &str, fallback: &str) -> String {
    let label = match (lang, id) {
        (Lang::Fa, "blue") => "آبی",
        (Lang::Fa, "orange") => "نارنجی",
        (Lang::Fa, "purple") => "بنفش",
        (Lang::Fa, "green") => "سبز",
        (Lang::Fa, "blue-light") => "آبی روشن",
        (Lang::Fa, "orange-light") => "نارنجی روشن",
        (Lang::Fa, "purple-light") => "بنفش روشن",
        (Lang::Fa, "green-light") => "سبز روشن",
        _ => return fallback.to_string(),
    };
    label.to_string()
}

pub fn look_label(lang: Lang, id: &str, msg: &Msg) -> String {
    match (lang, id) {
        (_, "glass") => msg.look_glass.to_string(),
        (_, "matte") => msg.look_matte.to_string(),
        (_, "solid") => msg.look_solid.to_string(),
        (Lang::En, "custom") => "Custom".to_string(),
        (Lang::Fa, "custom") => msg.look_custom.to_string(),
        _ => msg.look_custom.to_string(),
    }
}

const PERSIAN_DIGITS: [char; 10] = ['۰', '۱', '۲', '۳', '۴', '۵', '۶', '۷', '۸', '۹'];

pub fn fmt_num(lang: Lang, value: &str) -> String {
    if lang != Lang::Fa {
        return value.to_string();
    }
    value
        .chars()
        .map(|c| {
            if c.is_ascii_digit() {
                PERSIAN_DIGITS[(c as u8 - b'0') as usize]
            } else {
                c
            }
        })
        .collect()
}

pub fn fmt_percent(lang: Lang, opacity: f32) -> String {
    let n = fmt_num(lang, &format!("{}", (opacity * 100.0).round() as i32));
    if lang == Lang::Fa {
        format!("{n}٪")
    } else {
        format!("{n}%")
    }
}

pub fn fmt_px(lang: Lang, value: f32) -> String {
    format!("{}px", fmt_num(lang, &format!("{}", value.round() as i32)))
}

pub fn fmt_ratio(lang: Lang, value: f32) -> String {
    fmt_num(lang, &format!("{:.2}", value))
}
