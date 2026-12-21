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
    pub split_right: &'static str,
    pub split_down: &'static str,
    pub settings: &'static str,
    pub minimize: &'static str,
    pub maximize: &'static str,
    pub restore: &'static str,
    pub close: &'static str,
    pub close_settings: &'static str,
    pub close_tab: &'static str,
    pub close_pane: &'static str,
    pub settings_title: &'static str,
    pub tab_terminal: &'static str,
    pub tab_general: &'static str,
    pub appearance: &'static str,
    pub appearance_mode: &'static str,
    pub mode_light: &'static str,
    pub mode_dark: &'static str,
    pub mode_system: &'static str,
    pub mode_hint: &'static str,
    pub legacy_repo: &'static str,
    pub color_theme: &'static str,
    pub surface: &'static str,
    pub opacity: &'static str,
    pub typography: &'static str,
    pub font_family: &'static str,
    pub font_system: &'static str,
    pub font_size: &'static str,
    pub line_height: &'static str,
    pub padding: &'static str,
    pub shell: &'static str,
    pub shell_hint: &'static str,
    pub shell_system: &'static str,
    pub shell_not_installed_title: &'static str,
    pub shell_not_installed: &'static str,
    pub shell_install_question: &'static str,
    pub shell_install: &'static str,
    pub shell_cancel: &'static str,
    pub shell_installing: &'static str,
    pub shell_installed: &'static str,
    pub shell_install_failed: &'static str,
    pub shell_selected: &'static str,
    pub starship: &'static str,
    pub starship_hint: &'static str,
    pub starship_saved: &'static str,
    pub starship_failed: &'static str,
    pub starship_init_failed: &'static str,
    pub starship_installing: &'static str,
    pub starship_installed: &'static str,
    pub starship_install_failed: &'static str,
    pub show_banner: &'static str,
    pub show_banner_hint: &'static str,
    pub reset_defaults: &'static str,
    pub theme_dark: &'static str,
    pub theme_light: &'static str,
    pub look_glass: &'static str,
    pub look_matte: &'static str,
    pub look_solid: &'static str,
    pub look_custom: &'static str,
    pub default_tab: &'static str,
    pub could_not_start_shell: &'static str,
    pub process_exited: &'static str,
    pub search_placeholder: &'static str,
    pub palette_placeholder: &'static str,
    pub palette_empty: &'static str,
    pub palette_hint: &'static str,
    pub paste_title: &'static str,
    pub paste_line1: &'static str,
    pub paste_line2: &'static str,
    pub paste_confirm: &'static str,
    pub paste_cancel: &'static str,
    pub copied: &'static str,
    pub nothing_to_copy: &'static str,
    pub copy_failed: &'static str,
    pub clipboard_empty: &'static str,
}

static EN: Msg = Msg {
    new_tab: "New tab (Ctrl+Shift+T)",
    split_right: "Split right (Ctrl+Shift+D)",
    split_down: "Split down (Ctrl+Shift+E)",
    settings: "Settings (Ctrl+,)",
    minimize: "Minimize",
    maximize: "Maximize",
    restore: "Restore",
    close: "Close",
    close_settings: "Close settings",
    close_tab: "Close tab",
    close_pane: "Close pane",
    settings_title: "Settings",
    tab_terminal: "Terminal",
    tab_general: "General",
    appearance: "Appearance",
    appearance_mode: "Appearance mode",
    mode_light: "Light",
    mode_dark: "Dark",
    mode_system: "Follow system",
    mode_hint: "Follow system matches the desktop's light or dark scheme",
    legacy_repo: "Darky Legacy (older desktop app) on GitHub",
    color_theme: "Color theme",
    surface: "Surface",
    opacity: "Opacity",
    typography: "Typography",
    font_family: "Font family",
    font_system: "System monospace",
    font_size: "Font size",
    line_height: "Line height",
    padding: "Padding",
    shell: "Shell",
    shell_hint: "New tabs open with this shell",
    shell_system: "System",
    shell_not_installed_title: "Shell not installed",
    shell_not_installed: "{} is not installed.",
    shell_install_question: "Allow installing it with administrator permission?",
    shell_install: "Install",
    shell_cancel: "Cancel",
    shell_installing: "Installing {}…",
    shell_installed: "{} installed. New tabs will use it.",
    shell_install_failed: "Could not install {}: ",
    shell_selected: "New tabs will use {}.",
    starship: "Starship theme",
    starship_hint: "Applies the palette and enables Starship in your shell",
    starship_saved: "Starship theme set to {}. Open a new tab to see it.",
    starship_failed: "Could not update Starship config: ",
    starship_init_failed: "Could not enable Starship in shell rc: ",
    starship_installing: "Installing Starship prompt…",
    starship_installed: "Starship installed and enabled. Open a new tab to see it.",
    starship_install_failed: "Could not install Starship: ",
    show_banner: "Startup banner",
    show_banner_hint: "Show the bat banner in each new tab",
    reset_defaults: "Reset to defaults",
    theme_dark: "Dark",
    theme_light: "Light",
    look_glass: "Glass",
    look_matte: "Matte glass",
    look_solid: "Solid",
    look_custom: "Custom",
    default_tab: "Terminal",
    could_not_start_shell: "Could not start shell: ",
    process_exited: "process exited",
    search_placeholder: "Search scrollback...",
    palette_placeholder: "Type a command...",
    palette_empty: "No matching commands",
    palette_hint: "Enter run   Esc close",
    paste_title: "Paste unsafe text?",
    paste_line1: "The clipboard has multiple lines or sensitive commands",
    paste_line2: "while bracketed paste is off. Paste anyway?",
    paste_confirm: "Paste anyway (Enter)",
    paste_cancel: "Cancel (Esc)",
    copied: "Copied to clipboard",
    nothing_to_copy: "Nothing selected to copy",
    copy_failed: "Could not copy to clipboard",
    clipboard_empty: "Clipboard is empty",
};

static FA: Msg = Msg {
    new_tab: "تب جدید (Ctrl+Shift+T)",
    split_right: "تقسیم به راست (Ctrl+Shift+D)",
    split_down: "تقسیم به پایین (Ctrl+Shift+E)",
    settings: "تنظیمات (Ctrl+,)",
    minimize: "کوچک کردن",
    maximize: "بزرگ کردن",
    restore: "بازگردانی",
    close: "بستن",
    close_settings: "بستن تنظیمات",
    close_tab: "بستن تب",
    close_pane: "بستن پنل",
    settings_title: "تنظیمات",
    tab_terminal: "ترمینال",
    tab_general: "عمومی",
    appearance: "ظاهر",
    appearance_mode: "حالت ظاهر",
    mode_light: "روشن",
    mode_dark: "تیره",
    mode_system: "همگام با سیستم",
    mode_hint: "همگام با سیستم از روشن یا تیره بودن میزکار پیروی می‌کند",
    legacy_repo: "نسخهٔ قدیمی دسکتاپ (Darky Legacy) در گیت‌هاب",
    color_theme: "تم رنگی",
    surface: "پس‌زمینه",
    opacity: "شفافیت",
    typography: "فونت",
    font_family: "خانوادهٔ فونت",
    font_system: "مونواسپیس سیستم",
    font_size: "اندازهٔ فونت",
    line_height: "ارتفاع خط",
    padding: "حاشیهٔ داخلی",
    shell: "شل",
    shell_hint: "تب‌های جدید با این شل باز می‌شوند",
    shell_system: "سیستم",
    shell_not_installed_title: "شل نصب نیست",
    shell_not_installed: "{} نصب نیست.",
    shell_install_question: "اجازه می‌دهید با دسترسی مدیر نصب شود؟",
    shell_install: "نصب",
    shell_cancel: "لغو",
    shell_installing: "در حال نصب {}…",
    shell_installed: "{} نصب شد. تب‌های جدید از آن استفاده می‌کنند.",
    shell_install_failed: "نصب {} ممکن نشد: ",
    shell_selected: "تب‌های جدید از {} استفاده می‌کنند.",
    starship: "تم Starship",
    starship_hint: "پالت اعمال و Starship در شل فعال می‌شود",
    starship_saved: "تم Starship روی {} تنظیم شد. برای دیدن آن تب جدید باز کنید.",
    starship_failed: "به‌روزرسانی کانفیگ Starship ممکن نشد: ",
    starship_init_failed: "فعال‌سازی Starship در فایل راه‌انداز شل ممکن نشد: ",
    starship_installing: "در حال نصب پرامپت Starship…",
    starship_installed: "Starship نصب و فعال شد. برای دیدن آن تب جدید باز کنید.",
    starship_install_failed: "نصب Starship ممکن نشد: ",
    show_banner: "بنر شروع",
    show_banner_hint: "نمایش بنر خفاش در هر تب جدید",
    reset_defaults: "بازگشت به پیش‌فرض‌ها",
    theme_dark: "تیره",
    theme_light: "روشن",
    look_glass: "شیشه‌ای",
    look_matte: "شیشه‌ای مات",
    look_solid: "مات",
    look_custom: "سفارشی",
    default_tab: "ترمینال",
    could_not_start_shell: "اجرای شل ممکن نشد: ",
    process_exited: "فرایند خارج شد",
    search_placeholder: "جستجو در خروجی...",
    palette_placeholder: "یک دستور را تایپ کنید...",
    palette_empty: "دستوری پیدا نشد",
    palette_hint: "Enter اجرا   Esc بستن",
    paste_title: "چسباندن متن ناامن؟",
    paste_line1: "متن کلیپ‌بورد چندخطی است یا دستور حساسی دارد",
    paste_line2: "و حالت چسباندن براکتی خاموش است. باز هم بچسبانم؟",
    paste_confirm: "بچسبان (Enter)",
    paste_cancel: "لغو (Esc)",
    copied: "در کلیپ‌بورد کپی شد",
    nothing_to_copy: "متنی برای کپی انتخاب نشده",
    copy_failed: "کپی در کلیپ‌بورد ممکن نشد",
    clipboard_empty: "کلیپ‌بورد خالی است",
};

/// Replace the single `{}` placeholder in a localized template.
pub fn fmt_arg(template: &str, arg: &str) -> String {
    template.replacen("{}", arg, 1)
}

/// Localized command palette labels keyed by action id.
pub fn palette_label(lang: Lang, id: &str) -> Option<&'static str> {
    let label = match (lang, id) {
        (Lang::En, "new_tab") => "New tab",
        (Lang::En, "close_pane") => "Close tab or pane",
        (Lang::En, "split_right") => "Split pane right",
        (Lang::En, "split_down") => "Split pane down",
        (Lang::En, "search") => "Search scrollback",
        (Lang::En, "palette") => "Open command palette",
        (Lang::En, "settings") => "Open settings",
        (Lang::En, "clear") => "Clear scrollback",
        (Lang::En, "theme_next") => "Next theme",
        (Lang::En, "theme_prev") => "Previous theme",
        (Lang::En, "zoom_in") => "Increase font size",
        (Lang::En, "zoom_out") => "Decrease font size",
        (Lang::En, "zoom_reset") => "Reset font size",
        (Lang::En, "font_next") => "Next font family",
        (Lang::En, "paste") => "Paste clipboard",
        (Lang::En, "copy") => "Copy selection",
        (Lang::En, "select_all") => "Select all",
        (Lang::En, "focus_left") => "Focus pane left",
        (Lang::En, "focus_right") => "Focus pane right",
        (Lang::En, "focus_up") => "Focus pane up",
        (Lang::En, "focus_down") => "Focus pane down",
        (Lang::En, "prompt_prev") => "Jump to previous prompt",
        (Lang::En, "prompt_next") => "Jump to next prompt",
        (Lang::Fa, "new_tab") => "تب جدید",
        (Lang::Fa, "close_pane") => "بستن تب یا پنل",
        (Lang::Fa, "split_right") => "تقسیم پنل به راست",
        (Lang::Fa, "split_down") => "تقسیم پنل به پایین",
        (Lang::Fa, "search") => "جستجو در خروجی",
        (Lang::Fa, "palette") => "باز کردن پالت دستورات",
        (Lang::Fa, "settings") => "باز کردن تنظیمات",
        (Lang::Fa, "clear") => "پاک کردن حافظهٔ خروجی",
        (Lang::Fa, "theme_next") => "تم بعدی",
        (Lang::Fa, "theme_prev") => "تم قبلی",
        (Lang::Fa, "zoom_in") => "افزایش اندازهٔ فونت",
        (Lang::Fa, "zoom_out") => "کاهش اندازهٔ فونت",
        (Lang::Fa, "zoom_reset") => "بازنشانی اندازهٔ فونت",
        (Lang::Fa, "font_next") => "فونت بعدی",
        (Lang::Fa, "paste") => "چسباندن از کلیپ‌بورد",
        (Lang::Fa, "copy") => "کپی انتخاب",
        (Lang::Fa, "select_all") => "انتخاب همه",
        (Lang::Fa, "focus_left") => "تمرکز روی پنل چپ",
        (Lang::Fa, "focus_right") => "تمرکز روی پنل راست",
        (Lang::Fa, "focus_up") => "تمرکز روی پنل بالا",
        (Lang::Fa, "focus_down") => "تمرکز روی پنل پایین",
        (Lang::Fa, "prompt_prev") => "پرش به پرامپت قبلی",
        (Lang::Fa, "prompt_next") => "پرش به پرامپت بعدی",
        _ => return None,
    };
    Some(label)
}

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
        (Lang::Fa, "teal") => "فیروزه‌ای",
        (Lang::Fa, "rose") => "رز",
        (Lang::Fa, "blue-light") => "آبی روشن",
        (Lang::Fa, "orange-light") => "نارنجی روشن",
        (Lang::Fa, "purple-light") => "بنفش روشن",
        (Lang::Fa, "green-light") => "سبز روشن",
        (Lang::Fa, "teal-light") => "فیروزه‌ای روشن",
        (Lang::Fa, "rose-light") => "رز روشن",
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
