// UI strings for Darky Terminal. English is the default; Persian is used only
// when the system/browser locale is Persian (fa / fa-IR / fa_IR...).

export type Lang = "en" | "fa";

const EN = {
  appTitle: "Darky Terminal",
  brandHomeTitle: "Settings (Ctrl+,)",
  newTab: "New tab (Ctrl+Shift+T)",
  newTabLabel: "New tab",
  settings: "Settings (Ctrl+,)",
  settingsLabel: "Settings",
  minimize: "Minimize",
  maximize: "Maximize",
  close: "Close",
  closeSettings: "Close settings",
  closeTab: "Close tab",
  appearance: "Appearance",
  appearanceSubtitle: "Theme, transparency and terminal settings",
  colorTheme: "Color theme",
  surface: "Surface",
  opacity: "Opacity",
  typography: "Typography",
  fontFamily: "Font family",
  fontSystem: "System monospace",
  fontSize: "Font size",
  lineHeight: "Line height",
  padding: "Padding",
  terminal: "Terminal",
  cursor: "Cursor",
  cursorBlock: "Block",
  cursorBar: "Bar",
  cursorUnderline: "Underline",
  cursorBlink: "Blinking cursor",
  shellOverride: "Shell override",
  shellOverrideHint: "(blank = $SHELL)",
  resetDefaults: "Reset to defaults",
  themeDark: "Dark",
  themeLight: "Light",
  lookGlass: "Glass",
  lookMatte: "Matte glass",
  lookSolid: "Solid",
  lookCustom: "Custom",
  statusHint:
    "Ctrl+Shift+T new tab · Ctrl+Shift+W close · Ctrl+Shift+C/V copy/paste · Ctrl+, settings",
  darky: "Darky",
  defaultTab: "Terminal",
  couldNotStartShell: "Could not start shell: ",
  processExited: "process exited",
} as const;

export type MessageKey = keyof typeof EN;

const FA: Record<MessageKey, string> = {
  appTitle: "ترمینال دارکی",
  brandHomeTitle: "تنظیمات (Ctrl+,)",
  newTab: "تب جدید (Ctrl+Shift+T)",
  newTabLabel: "تب جدید",
  settings: "تنظیمات (Ctrl+,)",
  settingsLabel: "تنظیمات",
  minimize: "کوچک کردن",
  maximize: "بزرگ کردن",
  close: "بستن",
  closeSettings: "بستن تنظیمات",
  closeTab: "بستن تب",
  appearance: "ظاهر",
  appearanceSubtitle: "تم، شفافیت و تنظیمات ترمینال",
  colorTheme: "تم رنگی",
  surface: "پس‌زمینه",
  opacity: "شفافیت",
  typography: "فونت",
  fontFamily: "خانوادهٔ فونت",
  fontSystem: "مونواسپیس سیستم",
  fontSize: "اندازهٔ فونت",
  lineHeight: "ارتفاع خط",
  padding: "حاشیهٔ داخلی",
  terminal: "ترمینال",
  cursor: "نشانگر",
  cursorBlock: "بلوکی",
  cursorBar: "خطی",
  cursorUnderline: "زیرخط",
  cursorBlink: "چشمک‌زدن نشانگر",
  shellOverride: "شل سفارشی",
  shellOverrideHint: "(خالی = ‎$SHELL)",
  resetDefaults: "بازگشت به پیش‌فرض‌ها",
  themeDark: "تیره",
  themeLight: "روشن",
  lookGlass: "شیشه‌ای",
  lookMatte: "شیشه‌ای مات",
  lookSolid: "مات",
  lookCustom: "سفارشی",
  statusHint:
    "Ctrl+Shift+T تب جدید · Ctrl+Shift+W بستن تب · Ctrl+Shift+C/V کپی/جای‌گذاری · Ctrl+, تنظیمات",
  darky: "Darky",
  defaultTab: "ترمینال",
  couldNotStartShell: "اجرای شل ممکن نشد: ",
  processExited: "فرایند خارج شد",
};

const THEME_LABELS: Record<Lang, Record<string, string>> = {
  en: {
    blue: "Blue",
    orange: "Orange",
    purple: "Purple",
    green: "Green",
    "blue-light": "Blue Light",
    "orange-light": "Orange Light",
    "purple-light": "Purple Light",
    "green-light": "Green Light",
  },
  fa: {
    blue: "آبی",
    orange: "نارنجی",
    purple: "بنفش",
    green: "سبز",
    "blue-light": "آبی روشن",
    "orange-light": "نارنجی روشن",
    "purple-light": "بنفش روشن",
    "green-light": "سبز روشن",
  },
};

const LOOK_LABELS: Record<Lang, Record<string, string>> = {
  en: {
    glass: "Glass",
    matte: "Matte glass",
    solid: "Solid",
    custom: "Custom",
  },
  fa: {
    glass: "شیشه‌ای",
    matte: "شیشه‌ای مات",
    solid: "مات",
    custom: "سفارشی",
  },
};

function detectSystemLang(): Lang {
  const candidates: string[] = [];
  if (Array.isArray(navigator.languages)) {
    candidates.push(...navigator.languages);
  }
  if (navigator.language) candidates.push(navigator.language);
  try {
    candidates.push(Intl.DateTimeFormat().resolvedOptions().locale);
  } catch {
    // Intl can be unavailable in unusual webviews; English remains default.
  }
  for (const candidate of candidates) {
    if (String(candidate).toLowerCase().startsWith("fa")) return "fa";
  }
  return "en";
}

export const lang: Lang = detectSystemLang();
export const isFa = lang === "fa";
export const isRtl = isFa;

const MESSAGES: Record<MessageKey, string> = isFa ? FA : EN;
const PERSIAN_DIGITS = "۰۱۲۳۴۵۶۷۸۹";

export function t(key: MessageKey): string {
  return MESSAGES[key];
}

export function themeLabel(id: string, fallback?: string): string {
  return THEME_LABELS[lang][id] ?? fallback ?? id;
}

export function lookLabel(id: string, fallback?: string): string {
  return LOOK_LABELS[lang][id] ?? fallback ?? id;
}

export function formatNumber(value: string | number): string {
  const text = String(value);
  if (!isFa) return text;
  return text.replace(/[0-9]/g, (digit) => PERSIAN_DIGITS[Number(digit)]);
}

export function formatPercent(opacity: number): string {
  const value = formatNumber(Math.round(opacity * 100));
  return isFa ? `${value}٪` : `${value}%`;
}
