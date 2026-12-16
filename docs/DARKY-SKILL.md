---
name: darky-terminal-engineering
description: >
  راهنمای مهندسی، معماری و کاتالوگ باگ‌های ترمینال Darky برای انسان و ایجنت.
  قبل از تغییر emulator، رندرر، پنل‌ها، نشست یا پروتکل‌ها این سند را بخوانید و
  چک‌لیست پایان کار را اجرا کنید.
metadata:
  project: Darky
  version: 0.2.1
  head_commit: 875a583
  updated: 2026-12-16
---

# Darky — مهارت مهندسی، معماری و گزارش کار

این سند سه چیز را کنار هم نگه می‌دارد:

1. **گزارش کار** سه مرحلهٔ بازبینی پس از نسخهٔ ۰.۲.۱ (باگ‌ها، پرفورمنس، قابلیت‌ها).
2. **معماری و ساختار فعلی** کد، جریان داده و اینواریانت‌هایی که نباید بشکنند.
3. **کاتالوگ باگ‌ها و گاردها** به‌شکل یک skill عملی: هر موردی که قبلاً خراب بوده،
   حالا با چه قاعده‌ای از برگشتش جلوگیری می‌کنیم.

> **قبل از هر تغییر:** بخش «قواعد غیرقابل مذاکره» و «مدل مختصات» را بخوانید.
> **بعد از هر تغییر:** چک‌لیست «تعریف انجام‌شدن» را کامل اجرا کنید.

---

## ۱. قواعد غیرقابل مذاکره

- **کپی کد ممنوع.** از هیچ ترمینال یا پروژهٔ متن‌باز دیگری کد کپی نمی‌شود؛ حتی
  پروژه‌های مجاز. فقط می‌توان ساختار و معماری (مثل kitty، alacritty، wezterm)
  را برای یادگیری مطالعه کرد. همهٔ پیاده‌سازی‌ها باید طراحی و نوشتهٔ خودمان باشد.
- **موتور مرورگر ممنوع.** هیچ کدی از Servo/WebRender/Blitz/Chromium/Firefox
  گرفته نمی‌شود.
- **مجوزها:** فقط مجوزهای permissive (MIT / Apache-2.0 / BSD / ISC / Zlib /
  BSL-1.0 / Unicode). `deny.toml` و `cargo deny` مرجع هستند.
- **قرارداد UI حفظ شود:** پیش‌فرض انگلیسی و LTR؛ RTL فقط برای localeهایی که با
  `fa` شروع می‌شوند. پنجره ۹۸۰×۶۲۰ و حداقل ۶۴۰×۴۰۰. عنوان تب = basename پوشهٔ
  جاری و tooltip = مسیر کامل. تم‌ها، فونت‌ها و شکل مکان‌نما نباید رگرس شوند.
- **خروجی ترمینال دادهٔ غیرقابل‌اعتماد است.** هر escape sequence جدید باید
  تست رگرسیون/فاز داشته باشد؛ طول، حافظه و مختصات را clamp کنید.
- **امنیت paste:** متن کلیپ‌بورد قبل از ارسال نرمال‌سازی می‌شود؛ `ESC` و
  control characterها نباید بتوانند از bracketed paste فرار کنند.
- **نوشتن فایل اتمیک:** config و session با tmp + rename ذخیره می‌شوند؛ کلیدهای
  ناشناختهٔ config حفظ می‌شوند.
- **نصب‌کنندهٔ legacy هرگز روی `$HOME` واقعی اجرا نشود.** تست‌ها باید HOME موقت
  بسازند.
- **VERSION و تگ:** نسخه فقط با `scripts/bump-version.sh` عوض می‌شود. تگ/ریلیز
  فقط وقتی `VERSION` با manifestها یکی است. ریلیز موجود بازنویسی نمی‌شود.
- **کامیت:** نویسنده `amirx011 <amirx011@users.noreply.github.com>` و مقصد
  `origin main` در `https://github.com/amirx011/Darky.git`.

---

## ۲. تصویر کلی و جریان داده

```text
keyboard / IME / mouse / DnD
        │
        ▼
darky-app  (winit)  ── encode_key / mouse_report / paste ──▶ darky-core::pty ──▶ shell
        │                                                        │
        │  PTY events (Data/Exit/Error) ◀────────────────────────┘
        ▼
darky-term::Terminal::feed(bytes)
        │  grid + scrollback + marks + kitty graphics
        ▼
darky-app::draw  →  Scene (quads / texts / images / ui_quads / ui_texts / overlays)
        │
        ▼
darky-render::Renderer  →  offscreen texture  →  composite  →  swapchain
```

نکتهٔ کلیدی: **UI و ترمینال دو لایهٔ جدا** هستند. متن ترمینال در pass اول و
متن/کادر UI در pass دوم رندر می‌شود تا پالت، جستجو، مودال paste و تنظیمات
هرگز زیر متن ترمینال نروند.

---

## ۳. ساختار فعلی پروژه

```text
Darky/
├── Cargo.toml                  workspace (resolver 2)
├── Cargo.lock
├── VERSION                     "0.2.1"
├── deny.toml                   سیاست مجوز/منبع
├── README.md                   معرفی، نصب، تنظیمات، میانبرها
├── DESIGN.md                   تصمیم‌های رندرر و نقشهٔ راه
├── points.md                   نکات توسعه‌دهنده
├── docs/
│   ├── DARKY-SKILL.md          همین سند
│   └── screenshots/            تصاویر README
├── assets/
│   ├── presets.json            منبع تم‌ها، فونت‌ها، پیش‌فرض‌ها (embed)
│   ├── icon.svg / mark.svg
│   └── icons/                  آیکون‌های برنامه
├── crates/
│   ├── darky-app/              winit app
│   │   └── src/
│   │       ├── main.rs         ~4.7k خط: App، پنل‌ها، ورودی، نشست، helperها، تست‌ها
│   │       ├── ui.rs           ~3.1k خط: Layout، FrameBuilder، hit box، اورلی‌ها
│   │       └── i18n.rs         ~300 خط: EN/FA و برچسب پالت
│   ├── darky-term/             امولاتور VT
│   │   ├── src/terminal.rs     ~2.7k خط: گرید، scrollback، OSC/DCS، marks
│   │   ├── src/parser.rs       پارسر UTF-8/VT
│   │   ├── src/grid.rs         سلول‌ها، wide/combining
│   │   ├── src/kitty_graphics.rs
│   │   ├── src/color.rs
│   │   └── tests/emulator.rs   36 تست رگرسیون
│   ├── darky-render/           wgpu + glyphon
│   │   └── src/
│   │       ├── renderer.rs     ~1.2k خط: بافرها، دو رندرر متن، دو pass
│   │       ├── theme.rs        Config، presets، keybindings
│   │       ├── scene.rs        نمایش‌لیست
│   │       └── shaders.rs      WGSL
│   ├── darky-core/             PTY و فایل‌ها
│   │   └── src/{pty.rs,config.rs}
│   └── darky-legacy/           نصب‌کنندهٔ تم قدیمی (خارج از مسیر اصلی UI)
├── legacy/                     فایل‌های تم/پروفایل/شل نسخهٔ قدیمی
├── packaging/                  deb/rpm/arch/appimage/portable + out (ساخت)
├── scripts/                    bump-version / install / uninstall
├── tests/                      fixtureها و fakebinهای تست توزیع
└── target/                     خروجی ساخت (کامیت نمی‌شود)
```

---

## ۴. معماری کریت‌ها

### ۴.۱ `darky-term` — امولاتور

- `Terminal::feed(&[u8])` تنها ورودی داده است؛ خروجی جانبی از طریق
  `take_responses()` و `take_clipboard_requests()` خوانده می‌شود.
- دو صفحهٔ `primary` و `alt`؛ `scrollback` فقط برای primary.
- `Line.cells` سلول‌های styled دارد؛ سلول wide یک سلول + spacer، ترکیبی‌ها در
  `cell.extra`.
- stateهای مهم: `scroll_offset` (از پایین)، `scrolled_lines` (تعداد کل خطوطی
  که از صفحه رد شده‌اند)، `prompt_markers` و `shell_marks` (absolute)،
  `graphics.placements/images`، `key_stack` (Kitty keyboard)،
  `slrm_enabled/left_margin/right_margin`.
- `searchable_lines()` برای جستجو، `shell_marks()` برای ناوبری OSC 133.
- `resize` باید `scrolled_lines` را هنگام pullback اصلاح کند و سلول‌های wide
  را نرمال کند.

### ۴.۲ `darky-render` — رندرر

- صحنه (`Scene`) شامل: `quads`, `texts`, `images`, `images_below`,
  `ui_quads`, `ui_texts`, `overlays`.
- رندر به یک texture آفسکرین `Rgba8UnormSrgb`؛ دو pass:
  1. `Clear`: کوادها → تصاویر negative-z → متن ترمینال → تصاویر عادی.
  2. `Load`: کوادهای UI → متن UI → overlayها (کادر گرد پنجره).
  3. composite با opacity و گوشهٔ گرد.
- دو نمونهٔ `glyphon::TextRenderer` (یکی ترمینال، یکی UI) با atlas مشترک؛
  استفاده از یک نمونه برای هر دو باعث overwrite شدن vertex buffer می‌شود.
- بافرهای GPU پایدار و رشدپذیر (`GrowBuffer`) با `queue.write_buffer`؛
  `len` باید نگه داشته شود تا `slice()` هرگز بازهٔ خالی ندهد.
- کش shaping بر اساس `ShapedKey` (متن + رنگ + وزن + ایتالیک + کلاس اسکریپت +
  فونت)؛ sweep دوره‌ای برای ورودی‌های کهنه.
- رنگ تم sRGB است؛ کواد/تصویر در shader به linear تبدیل می‌شوند و
  `ColorMode::Accurate` گلیف‌ها ورودی sRGB می‌خواهد.

### ۴.۳ `darky-app` — اپلیکیشن

- **تب = گروه پنل.** هر گروه یک `SplitNode` (Leaf/Split{axis, ratio}) دارد و
  می‌تواند چند پنل با PTY مستقل داشته باشد. تب‌بار یک ردیف برای هر گروه است.
- `Tab { id, group, terminal, pty, exited, title, cwd, selection }`؛
  `group_focus` آخرین پنل فعال هر گروه را نگه می‌دارد.
- `compute_pane_rects` درخت را به مستطیل‌ها و handleها تبدیل می‌کند؛
  `resize_panes` برای هر پنل cols/rows/cell_px/screen_px را حساب و
  `TIOCSWINSZ` را به‌روز می‌کند.
- **ترتیب modal ورودی:**
  splash → مودال paste → پالت → جستجو → فیلد shell تنظیمات →
  میانبرهای config → encode کلید برای ترمینال.
- IME commit هم از همین ترتیب پیروی می‌کند.
- **ترتیب کلیک:** hit boxهای UI (آخری ثبت‌شده اولویت دارد) → handle تقسیم →
  فوکوس پنل → Ctrl+click لینک → انتخاب/گزارش ماوس.
- جستجو: `search_terminal` با regex (escape برای plain)، سقف ۵۰۰ نتیجه،
  نمایش highlight در مختصات absolute.
- پالت: ۲۲ دستور، فیلتر case-insensitive، برچسب EN/FA.
- پنل‌ها: `Ctrl+Shift+D/E`، فوکوس `Ctrl+Alt+Arrow`، drag مرز، collapse هنگام
  بستن پنل.
- نشست: `save_session` روی تغییر/خروج، `restore_session` فقط اگر تب خالی و
  `restoreSession=true` باشد.

### ۴.۴ `darky-core`

- `pty.rs`: spawn با ابعاد کاراکتری و پیکسلی، resize، write، cwd از
  `/proc/<pid>/cwd`، بستن مؤدبانه با `SIGHUP` به process group و reaper
  پس‌زمینه تا zombie نماند.
- `config.rs`: مسیر config/session، خواندن/نوشتن اتمیک، fallback مسیر قدیمی
  `~/.config/darky-terminal/config.json`، پشتیبانی `DARKY_CONFIG`.

### ۴.۵ `darky-legacy`

نصب‌کنندهٔ تم/پروفایل نسخهٔ قدیمی؛ مستقل از UI اصلی. تست‌هایش نباید به HOME
واقعی دست بزنند. تغییرات ترمینال معمولاً به این کریت مربوط نیست.

---

## ۵. مدل مختصات (منبع بیشترین باگ)

سه دستگاه مختصات داریم و قاطی‌کردنشان تقریباً همیشه باگ است:

| دستگاه | مبنا | مثال استفاده |
| --- | --- | --- |
| viewport row | بالای ناحیهٔ دیده‌شده، ۰..rows-1 | کلیک ماوس، رسم |
| scrollback row | ۰ = قدیمی‌ترین خط scrollback | `selection.anchor/head` |
| absolute/mark row | ۰ = ابتدای تاریخچهٔ `scrolled_lines` | OSC 133، Kitty placement، search match |

تبدیل‌ها:

```text
absolute_row(view_row) = scrollback.len() - scroll_offset + view_row
viewport_top_absolute  = scrolled_lines - scroll_offset
mark_row - (scrolled_lines - scrollback.len()) = scrollback_row
```

قواعد:

- **هر چیز مرتبط با OSC 133، Kitty placement و search** در absolute ذخیره شود؛
  هنگام ED3 یا trim شدن scrollback، rebase/prune شود.
- **selection** در scrollback row ذخیره می‌شود تا با اسکرول جابه‌جا نشود.
- جستجو در scrollback کهنه هم باید کار کند؛ پس offset را clamp کنید
  (`max_scroll_offset`) و نگذارید منفی شود.
- هنگام resize به‌خصوص کوچک‌شدن، `scrolled_lines` ممکن است pullback شود؛
  markerها و placementها باید هم‌زمان اصلاح شوند.

---

## ۶. کاتالوگ باگ‌ها و گاردها

### مرحلهٔ ۱ — اصلاح باگ‌های بازبینی ۰.۲.۱ (`259ce88`)

| # | باگ | اصلاح / گارد فعلی |
| --- | --- | --- |
| 1 | پیشروی مکان‌نما در Kitty graphics با `C=1` هم انجام می‌شد | `C=0` پیشروی می‌کند، `C=1` می‌ماند؛ فقط actionهای نمایشی و با cell واقعی |
| 2 | chunk ناتمام Kitty بین transferها باقی می‌ماند | reset صریح chunk در شروع/پایان ناموفق |
| 3 | `a=p i=0` به‌جای خطا پذیرفته می‌شد | پاسخ `EINVAL` |
| 4 | `a=t`/`a=T` شناسهٔ تخصیص‌یافته را گزارش نمی‌کرد | گزارش `id` واقعی |
| 5 | `d=c` با `cell_x`/`abs_row` اشتباه تطبیق می‌داد | تطبیق هر دو مختصات |
| 6 | `scrolled_lines` هنگام resize pullback اصلاح نمی‌شد | کاهش/بازتنظیم و rebase نشانه‌ها |
| 7 | ED3 placementهای روی صفحه را پاک می‌کرد | نگه‌داشتن placementهای screen و rebase نشانه‌ها |
| 8 | بعد از erase/ICH/DCH/insert-blank سلول wide ناسالم می‌ماند | `normalize_wide` بعد از هر ویرایش گرید |
| 9 | شناسهٔ رشته‌ای OSC 8 با نقشهٔ عددی قاطی می‌شد | `hyperlink_ids: HashMap<String,u32>` |
| 10 | نشانه‌های OSC 133 مطلق نبودند و prune نمی‌شدند | ذخیرهٔ absolute + prune/rebase |
| 11 | ابعاد texture آفسکرین از سقف GPU رد می‌شد | clamp به `max_texture_dimension_2d` |
| 12 | shader composite یک `globals.opacity` اضافه داشت | حذف و استفاده از `[w,h,radius,0]` |
| 13 | PTY ابعاد پیکسلی نمی‌گرفت؛ بستن، zombie می‌گذاشت | پاس دادن screen_px؛ `SIGHUP` به `-pid` + reaper |
| 14 | کنتراست تم تیره در چند رنگ کم بود | روشن‌تر کردن `palette[8]` (آبی/سبز/نارنجی/بنفش) |

### مرحلهٔ ۲ — پرفورمنس و پروتکل (`ccad845` + `8bbea86`)

| # | مشکل | اصلاح / گارد فعلی |
| --- | --- | --- |
| 15 | هر فریم بافر GPU جدید می‌ساخت | `GrowBuffer` پایدار + `write_buffer` برای quad/overlay/image/UI |
| 16 | هر فریم همهٔ متن‌ها دوباره shape می‌شد | کش `ShapedKey` + sweep دوره‌ای + آپدیت viewport فقط با تغییر اندازه |
| 17 | XTGETTCAP همیشه پاسخ منفی می‌داد | پاسخ hex چندقابلیتی: `TN`, `CY`, `RGB`, `TC`, `SYNC`, `SMULX`, `SETULC`, `CO`/`COLORS` |
| 18 | DECSLRM ناقص بود | فیلدهای margin، فعال‌سازی `?69`، `DECRQM ?69`، عملیات margin-aware، reset در resize/reset |
| 19 | تصاویر z منفی روی متن می‌افتادند | `Scene.images_below` و pass قبل از متن |
| 20 | تغییر config نیاز به restart داشت | poll هر ۵۰۰ms بر اساس `(mtime,len)`؛ هنگام `save_dirty` رد می‌شود |

### مرحلهٔ ۳ — قابلیت‌ها و باگ‌های حین پیاده‌سازی (`875a583`)

| # | مشکل | اصلاح / گارد فعلی |
| --- | --- | --- |
| 21 | پنیک `wgpu buffer slice can not be empty` در startup | `GrowBuffer.len` و `slice() -> ..len` |
| 22 | متن UI زیر متن ترمینال گم می‌شد | لایهٔ `ui_quads`/`ui_texts` + رندرر دوم متن + pass دوم |
| 23 | `Alt+Arrow` با readline تداخل داشت | پیش‌فرض فوکوس پنل `Ctrl+Alt+Arrow` |
| 24 | نتایج جستجو بعد از `clear_scrollback` کهنه می‌ماند | بازمحاسبه در صورت باز بودن نوار جستجو |
| 25 | تشخیص paste ناامن، `sudo` تنها یا با tab را نمی‌گرفت | نرمال‌سازی whitespace + تطبیق توکنی الگوها |
| 26 | هر متن plaintext که با `/` شروع می‌شد به shell می‌رفت | فقط مسیرهای موجود روی دیسک + کوتیشن امن |
| 27 | IME commit در اورلی‌ها به ترمینال می‌رفت | مسیردهی commit به پالت/جستجو/مودال |
| 28 | نشست خراب می‌توانست نیمه‌بازیابی شود | اعتبارسنجی کامل قبل از ساخت + نوشتن اتمیک + سقف ۳۲ پنل |
| 29 | مفهوم تب و پنل قاطی می‌شد | تب = گروه پنل؛ `group_focus` و `split_trees` جدا |
| 30 | اولین wheel/click روی پنل غیرفعال مختصات پنل قبلی را می‌گرفت | فوکوس اول انجام می‌شود؛ برای wheel در mouse-mode اولین رویداد ممکن است از دست برود (محدودیت شناخته‌شده) |

### گاردهای کوچک اما مهم

- `normalize_paste`: `\r\n`/`\n` → `\r`، حذف `ESC` و controlها؛ `ESC[201~`
  نمی‌تواند bracketed paste را ببندد.
- `file_uri_to_path`: پشتیبانی `file://localhost`، percent-decode، رد کردن
  URI غیرمحلی.
- `shell_quote_path`: همیشه single-quote و escape کردن `'`.
- `is_unsafe_paste`: فقط وقتی bracketed paste خاموش است؛ multi-line یا
  `sudo`/`rm -rf`/`mkfs`/`dd if=`/fork bomb.
- `search_terminal`: سقف ۵۰۰ نتیجه و `size_limit` برای regex.
- `url_at_view_cell`: پیمایش خطوط wrapped و نقشهٔ char→cell.
- `restore_session`: فقط پوشه‌های موجود، حداکثر ۳۲ پنل، split tree باید
  دقیقاً همهٔ leafها را پوشش دهد وگرنه fallback زنجیره‌ای.
- `close_tab`: اصلاح `active` وقتی index کوچک‌تر از active است؛ انتخاب پنل
  جایگزین از همان گروه؛ collapse درخت.
- `process_tab_effects`: پاسخ‌های emulator و درخواست‌های clipboard را مصرف
  می‌کند؛ تغییر cwd/title را هم اعمال می‌کند.

---

## ۷. گزارش کار

| مرحله | کامیت | دامنه | تست |
| --- | --- | --- | --- |
| بازبینی پایه | `04aab33` | نسخهٔ ۰.۲.۱ و اصلاحات قبلی | سبز |
| Stage 1 | `259ce88` | ۱۴ باگ پروتکل/امولاتور/PTY/رندر | ۳۲ تست emulator |
| Stage 2 | `ccad845`, `8bbea86` | بافر پایدار، کش متن، XTGETTCAP، DECSLRM، z منفی، hot reload | ۳۵ تست emulator |
| Stage 3 | `875a583` | جستجو، پنل، لینک، پالت، زوم، OSC 133، DnD، paste guard، keybindings، session | ۳۶ تست emulator |

اعتبارسنجی نهایی (HEAD = `875a583`):

```text
cargo fmt --all --check                                     ✅
cargo clippy --workspace --all-targets --offline -D warnings ✅
cargo test --workspace --offline                            ✅ 59 tests
  darky-app 12 · darky-core 6 · darky-render 5 · darky-term 36
smoke test روی Wayland (session split + palette + search + paste modal) ✅
```

نکتهٔ انتشار: این سه مرحله بعد از نسخهٔ ۰.۲.۱ روی `main` هستند ولی `VERSION`
هنوز `0.2.1` است. قبل از ریلیز بعدی باید نسخه bump و تگ جدید ساخته شود؛ ریلیز
موجود دست‌نخورده بماند.

---

## ۸. دستورات ساخت، تست و اسموک

عمومی:

```bash
cargo fmt --all
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build -p darky
```

روی این ماشین (آفلاین، بدون شبکه):

```bash
export RUSTUP_HOME=/tmp/opencode/rustup
export CARGO_HOME=/home/RooTx/.cargo
export PATH=/tmp/opencode/cargo/bin:$PATH

cargo fmt --all --check
cargo clippy --workspace --all-targets --offline -- -D warnings
cargo test --workspace --offline
```

اسموک بدون دست‌زدن به config واقعی:

```bash
rm -rf /tmp/opencode/darky-test
mkdir -p /tmp/opencode/darky-test
timeout 5s env XDG_CONFIG_HOME=/tmp/opencode/darky-test ./target/debug/darky
# exit 124 = timeout، بدون panic
```

برای تست چیدمان/نشست، یک `session.json` با split در
`$XDG_CONFIG_HOME/darky/session.json` بگذارید و با `spectacle` اسکرین‌شات بگیرید.

---

## ۹. چک‌لیست «تعریف انجام‌شدن»

- [ ] رفتار جدید با اینواریانت‌های مختصات/رندر سازگار است.
- [ ] برای هر باگ یک تست رگرسیون در نزدیک‌ترین کریت اضافه شده.
- [ ] `cargo fmt --all --check` سبز است.
- [ ] `cargo clippy --workspace --all-targets -- -D warnings` بدون warning است.
- [ ] `cargo test --workspace` سبز است (حداقل ۵۹ تست فعلی حفظ شود).
- [ ] اسموک واقعی با `XDG_CONFIG_HOME` موقت اجرا شده و panic/log نبوده.
- [ ] حالت‌های خطا: ورودی خالی، مسیر ناموجود، snapshot خراب، Unicode/wide،
      paste چندخطی و resize کوچک بررسی شده‌اند.
- [ ] `README.md` / `DESIGN.md` / همین سند در صورت تغییر رفتار به‌روز شده‌اند.
- [ ] config ناشناخته‌ها را حفظ می‌کند و session اتمیک نوشته می‌شود.
- [ ] کامیت با نویسندهٔ درست و push به `origin main`.

---

## ۱۰. نقشهٔ سریع تغییرات

| اگر می‌خواهید … | سراغ … بروید |
| --- | --- |
| escape sequence یا رفتار VT | `crates/darky-term/src/terminal.rs` + تست در `tests/emulator.rs` |
| پارس/UTF-8/گرید | `darky-term/src/{parser.rs,grid.rs}` |
| Kitty graphics | `darky-term/src/kitty_graphics.rs` |
| لایه‌ها، بافر GPU، متن | `darky-render/src/{renderer.rs,scene.rs,shaders.rs}` |
| تم/پیش‌فرض/میانبرها | `darky-render/src/theme.rs`, `assets/presets.json` |
| چیدمان، hit box، اورلی | `crates/darky-app/src/ui.rs` |
| ورودی، پنل‌ها، جستجو، پالت، نشست | `crates/darky-app/src/main.rs` |
| رشته‌های EN/FA | `crates/darky-app/src/i18n.rs` |
| PTY، config، session | `crates/darky-core/src/{pty.rs,config.rs}` |
| بسته‌بندی/نسخه | `packaging/`, `scripts/bump-version.sh`, `VERSION` |

---

## ۱۱. محدودیت‌های شناخته‌شده و گام بعدی

- جستجو خط‌به‌خط است؛ تطبیق روی خطوط soft-wrapped انجام نمی‌شود (لینک‌ها این
  کار را می‌کنند). در صورت نیاز، ابتدا خطوط logical را به هم بچسبانید.
- پالت فیلتر substring دارد، نه fuzzy ranking؛ تعداد دستورها ثابت و ۲۲ است.
- DnD متنی فقط مسیرهای موجود را می‌پذیرد و `~` را expand نمی‌کند.
- اولین wheel روی پنل غیرفعال در حالت mouse-report ممکن است از دست برود چون
  گرید پنل جدید تا فریم بعد آماده نیست.
- نشست فقط روی تغییر ساختار/خروج ذخیره می‌شود؛ تغییر صرفاً فوکوس بین تب‌ها
  ممکن است در crash آخرین وضعیت را ذخیره نکند.
- resize مرز پنل فقط با ماوس است (بدون میانبر کیبورد) و gap ثابت ۲px دارد.
- هنوز damage-region rendering و layout engine عمومی (P3) پیاده نشده؛ لایه‌ها
  دستی‌اند.
- search حین باز بودن با خروجی زندهٔ PTY بازمحاسبه نمی‌شود (فقط با تایپ،
  clear یا تغییر پنل).
- دسترس‌پذیری (screen reader / high contrast) خارج از scope فعلی است.

---

## ۱۲. واژه‌نامهٔ کوتاه

- **pane**: یک ترمینال مستقل با PTY خودش داخل یک تب.
- **group**: همان تب؛ مجموعه‌ای از پنل‌ها با درخت تقسیم.
- **scrolled_lines**: تعداد کل خطوطی که از بالای صفحه عبور کرده‌اند.
- **absolute row**: شمارهٔ خط بر مبنای تاریخچهٔ کامل (نه viewport).
- **marks**: نشانه‌های OSC 133 برای prompt/command/output/finished.
- **Scene**: نمایش‌لیست فریم شامل کواد، متن، تصویر و لایه‌های UI.
- **GrowBuffer**: بافر GPU پایدار با ظرفیت رشدپذیر و طول معتبر.
- **ShapedKey**: کلید کش shaping متن بر اساس محتوا و استایل.
