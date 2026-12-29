# گزارش اجرای امنیت و سخت‌سازی Darky Linux

- **تاریخ شروع:** ۲۰۲۶-۱۲-۲۹
- **کامیت مبنا:** `501009d`
- **وضعیت کلی:** تکمیل‌شده (COMPLETE)

## جدول خلاصه
| شناسه | حوزه | وضعیت | یادداشت |
| :--- | :--- | :--- | :--- |
| 1.1 | پاک‌سازی OSC 0/2 و امنیت توالی‌های فرار | انجام شد | پاک‌سازی در `terminal.rs` موجود بود؛ تست‌های رگرسیون اضافه شد |
| 1.2 | اعمال `#![forbid(unsafe_code)]` | انجام شد | به کریت‌های کتابخانه‌ای term/render/app/legacy اضافه شد |
| 1.3 | تست‌های مرز ورودی لایه برنامه | انجام شد | `security_tests.rs` به `lib.rs` متصل شد؛ تابع کمکی percent-decode استخراج شد |
| 2.1 | تست‌های حالت‌های مرزی الگوریتمی | انجام شد | `algorithmic.rs` لنگرهای صفحه جایگزین و نامتغیرهای حاشیه/نویسه پهن را تثبیت می‌کند |
| 2.2 | تست‌های ویژگی‌محور بازچینش (Reflow) | انجام شد | `reflow_properties.rs` با Xorshift64 و جداسازی صفحه جایگزین |
| 2.3 | فازینگ قطعی درون مجموعه تست | انجام شد | `fuzz_invariants.rs` و فازینگ پیکربندی در `darky-app` |
| 2.4 | فازینگ هدایت‌شده با پوشش (`cargo-fuzz`) و CI | انجام شد | قابلیت `fuzzing`، ۴ هدف، ورک‌فلو هفتگی `fuzz.yml` با SHA پین‌شده |
| 3.1 | تست‌های فشار عقب PTY و جمع‌آوری فرآیند | انجام شد | تابع کمکی `signal_target`؛ صف غیرمسدودکننده، بستن بدون زامبی، تست‌های محافظ PID |
| 3.2 | محدودیت‌های منابع جستجوی Regex | انجام شد | استخراج ثابت‌های سقف اندازه/تعداد؛ تست سقف و الگوی بدخیم |
| 3.3 | سنیتایزرها و اعتبارسنجی WGSL | انجام شد | افزودن `--locked` به اجراهای سنیتایزر؛ تأیید تست‌های WGSL با naga در تست‌های ورک‌اسپیس |
| 4.1 | سخت‌سازی `deny.toml` | انجام شد | افزودن `[advisories]`، `multiple-versions = "warn"` و اجرای کامل `cargo deny check` |
| 4.2 | پین‌کردن SHA اقدامات ورک‌فلو و Dependabot | انجام شد | همه اقدامات پین شدند، اعتبارنامه‌ها/زمان‌ها/مجوزها سخت‌سازی شد، Dependabot اضافه شد |
| 4.3 | ورک‌فلوهای زنجیره تأمین، CodeQL و Scorecard | انجام شد | `supply-chain.yml`، پیکربندی CodeQL + جاب actions، `scorecard.yml` |
| 4.4 | خط انتشار، SBOM، گواهی‌سازی و بررسی‌های ELF | انجام شد | گیت CI، جداسازی محیط/کش انتشار، SBOM قطعی، گواهی‌ها، بررسی‌های ELF |

## گزارش تفصیلی اجرا

### وظیفه 1.1 — پاک‌سازی OSC 0/2 و امنیت توالی‌های فرار — [انجام شد]
- **فایل‌های تغییریافته:** `crates/darky-term/tests/security_escapes.rs`.
- **یافته‌ها:** `Terminal::osc_dispatch` از قبل نویسه‌های کنترلی را با `char::is_control()` حذف و عنوان‌ها را برای OSC 0/2 در `MAX_TITLE_CHARS = 256` محدود می‌کرد (از سخت‌سازی قبلی در درخت کاری). OSC 1 عمداً نادیده گرفته می‌شود (فقط نام آیکون)، پس بار OSC 1 نمی‌تواند کنترل‌ها را به `title` تزریق کند. `CSI 20t`/`21t` در `csi_standard` نادیده گرفته می‌شوند؛ `DECRQCRA` (`intermediates == b'*'`) با بازگشت زودهنگام در `csi_dispatch` رد می‌شود. گرافیک Kitty هر `t != "d"` را با `ENOTSUP:only direct transmission` رد می‌کند.
- **تست‌های افزوده:** `osc_titles_strip_control_characters_for_0_1_and_2`، `window_reporting_and_decrqcra_do_not_emit_responses`، `inline_graphics_rejects_indirect_transmission_mediums`.
- **اعتبارسنجی:** `cargo test -p darky-term --locked` — ۹۹ تست emulator + ۱۵ تست regression_vt + ۸ تست security_escapes موفق، ۰ ناموفق.

### وظیفه 1.2 — اعمال `#![forbid(unsafe_code)]` — [انجام شد]
- **فایل‌های تغییریافته:** `crates/darky-term/src/lib.rs`، `crates/darky-render/src/lib.rs`، `crates/darky-app/src/lib.rs`، `crates/darky-legacy/src/lib.rs`.
- **اعتبارسنجی:** جستجو تأیید کرد تنها بلوک‌های `unsafe` در منابع ورک‌اسپیس، فراخوانی‌های اعتبارسنجی‌شده `libc::kill` در `crates/darky-core/src/pty.rs` (مرز OS/PTY) هستند. `cargo check --workspace --all-targets --locked` — موفق.

### وظیفه 1.3 — تست‌های مرز ورودی لایه برنامه — [انجام شد]
- **فایل‌های ایجاد/تغییر‌یافته:** `crates/darky-app/src/security_tests.rs` (جدید)، `crates/darky-app/src/lib.rs` (اتصال `#[cfg(test)] mod security_tests;`؛ استخراج تابع کمکی `percent_decode` از `file_uri_to_path`).
- **تست‌های افزوده:** لیست مجاز URL موارد `file:`، `javascript:`، `tel:`، `sms:`، خالی و بارهای دارای نویسه کنترلی را رد و `http`/`https`/`mailto` را می‌پذیرد؛ نرمال‌سازی paste، ESC/ETX را حذف و `is_unsafe_paste` چندخطی/CR/دستورات خطرناک را علامت‌گذاری می‌کند؛ موارد مرزی `file://` و percent-decode؛ نقل‌قول shell برای فاصله، کوتیشن، خط جدید، NUL، `;`، `$()` و بک‌تیک.
- **اعتبارسنجی:** `cargo test -p darky --lib --locked` (نام بسته `darky` است نه `darky-app`) — ۱۱۰ موفق، ۰ ناموفق، شامل ۴ تست جدید `security_tests`.

### وظیفه 2.1 — تست‌های حالت‌های مرزی الگوریتمی — [انجام شد]
- **فایل ایجادشده:** `crates/darky-term/tests/algorithmic.rs`.
- **تست‌های افزوده:** `alt_screen_image_anchors_track_scroll_resize_and_ed3` (اسکرول بالا/پایین، پنهان‌شدن خارج از ناحیه، کوچک/بزرگ‌شدن و تغییر عرض، بازپایه‌گذاری ED 3)؛ `margins_with_wide_characters_preserve_invariants_for_edit_operations` و `margins_wide_characters_stay_consistent_across_boundary_edits` برای `ICH`/`DCH`/`IL`/`DL`/`ECH`/حالت درج با CJK و اموجی، با بررسی جفت‌بودن سلول‌های پهن و دست‌نخورده‌بودن سلول‌های بیرون مستطیل فعال DECSTBM+DECSLRM.
- **اعتبارسنجی:** `cargo test -p darky-term --test algorithmic --locked` — ۳ موفق، ۰ ناموفق.

### وظیفه 2.2 — تست‌های ویژگی‌محور تغییر اندازه و بازچینش — [انجام شد]
- **فایل ایجادشده:** `crates/darky-term/tests/reflow_properties.rs`.
- **تست‌های افزوده:** Xorshift64 بدون وابستگی (بذر ثابت) ۱۸۰ تغییر اندازه تصادفی در بازه `(4..=120) x (1..=40)` روی محتوای ترکیبی ASCII/فارسی/CJK/ZWJ-emoji/ترکیبی اجرا می‌کند و پس از هر مرحله مرزهای مکان‌نما و جفت‌بودن سلول‌های پهن را در همه خطوط قابل‌مشاهده/اسکرول‌بک بررسی می‌کند (در `cfg(miri)` به ۶ تکرار محدود می‌شود). `alt_screen_resizes_do_not_corrupt_primary_scrollback` اسکرول‌بک اصلی را پر می‌کند، با `?1049h` وارد صفحه جایگزین می‌شود، شش بُعد را تغییر می‌دهد، با `?1049l` خارج می‌شود و ثابت می‌کند ترتیب/محتوای خطوط اصلی تغییر نکرده است.
- **فرض/انحراف:** تست جداسازی از محتوای کوتاه استفاده می‌کند تا کوچک‌شدن عرض که به‌طور مشروع ردیف‌های بلندتر را کوتاه می‌کند، ادعای حفظ صفحه اصلی را مخدوش نکند.
- **اعتبارسنجی:** `cargo test -p darky-term --test reflow_properties --locked` — ۲ موفق، ۰ ناموفق.

### وظیفه 2.3 — فازینگ قطعی درون مجموعه تست — [انجام شد]
- **فایل‌های ایجاد/تغییر‌یافته:** `crates/darky-term/tests/fuzz_invariants.rs` (جدید)، `crates/darky-app/src/fuzz_tests.rs` (جدید)، `crates/darky-app/src/lib.rs` (اتصال `#[cfg(test)] mod fuzz_tests;`).
- **تست‌های افزوده:** `deterministic_terminal_fuzz_stream_preserves_invariants` ۴۰۰ مرحله قطعی Xorshift64 (در `cfg(miri)` ۵ مرحله) با ترکیب توالی‌های تصادفی CSI/OSC/DCS/APC، `EDGE_SEQUENCES` با پارامترهای حدی (`0`، `65535`، `999999999`)، UTF-8 نامعتبر، تغییر اندازه، اسکرول، حاشیه‌ها، متن پهن/ترکیبی/RTL اجرا می‌کند و در هر مرحله مرز مکان‌نما، سقف اسکرول‌بک، `hyperlinks <= 4096`، `placements <= 1024` برای هر صفحه، `images <= 512`، بایت‌های گرافیک درون‌خطی `<= 320 MiB` و نبود هیچ اسپیسر پهن یتیم را بررسی می‌کند. فازینگ پیکربندی ورودی‌های خصمانه `Config::from_json`/`apply_conf` (NaN/Infinity، `1e309`، منفی، انواع نادرست، keybinding نادرست، رشته‌های بزرگ) و یک فازینگ جهش قطعی را پوشش می‌دهد و محدودسازی، حفظ خواهر و برادرهای معتبر و رفت‌وبرگشت `to_json`/`to_conf` را بررسی می‌کند.
- **یافته‌ها:** اعداد غیراستاندارد/خارج از بازه JSON (`NaN`، `Infinity`، `1e309`) باعث شکست کل سند JSON شده و پیش‌فرض‌های کاملاً معتبر برمی‌گردند؛ اعداد متناهی خارج از بازه و مقادیر فایل تخت به مرزها محدود می‌شوند. تست‌ها هر دو رفتار را بررسی می‌کنند.
- **اعتبارسنجی:** `cargo test -p darky-term --test fuzz_invariants --locked` — ۱ موفق؛ `cargo test -p darky --lib --locked fuzz_tests` — ۳ موفق، ۰ ناموفق.

### وظیفه 2.4 — فازینگ هدایت‌شده با پوشش و ورک‌فلو هفتگی — [انجام شد]
- **فایل‌های ایجاد/تغییر‌یافته:** `crates/darky-app/Cargo.toml` (قابلیت اختیاری `fuzzing`)، `crates/darky-app/src/fuzz_api.rs` (جدید، پشت `fuzzing`؛ افشای رمزگشایی PNG، رمزگشایی/نقل‌قول file-URI، percent-decode، نرمال‌سازی میان‌بر)، `crates/darky-app/src/lib.rs` (ماژول `fuzz_api` پشت قابلیت)، `crates/darky-term/src/inline_graphics.rs` (عمومی‌شدن `decode_png`/`decode_raw`)، `crates/darky-term/src/terminal.rs` (عمومی‌شدن `parse_osc7_cwd`)، `Cargo.toml` ریشه (`exclude = ["fuzz"]`)، `fuzz/Cargo.toml` (بازنویسی با دقیقاً ۴ هدف)، `fuzz/fuzz_targets/{term_parser,config_parsers,png_and_graphics,uri_and_osc7}.rs` (جدید؛ ۳ هدف قبلی حذف شد)، `.github/workflows/fuzz.yml` (کران هفتگی دوشنبه + `workflow_dispatch`، ماتریس هر هدف، `-max_total_time=1800 -rss_limit_mb=2048 -timeout=10`، بارگذاری artifact کرش در خطا، SHA اقدامات پین‌شده با توضیح نسخه).
- **اعتبارسنجی:** `cargo check --workspace --all-targets --locked` — موفق؛ `cargo check --manifest-path fuzz/Cargo.toml` — موفق (هر ۴ هدف کامپایل شدند؛ `fuzz/Cargo.lock` به‌روز شد).

### وظیفه 3.1 — فشار عقب PTY و جمع‌آوری فرآیند — [انجام شد]
- **فایل تغییریافته:** `crates/darky-core/src/pty.rs`.
- **یافته‌ها:** نوشتن‌های PTY از قبل از شمارنده بایت معلق محدود (`MAX_PENDING_WRITE_BYTES = 8 MiB`) با معنای صف غیرمسدودکننده استفاده می‌کردند، `close()` مالکیت نشست را رها و از طریق رشته پس‌زمینه جمع‌آوری می‌کرد، و `signal_process` PIDهای نامعتبر را درون‌خطی محافظت می‌کرد. اعتبارسنجی PID به `signal_target(pid, process_group) -> Option<i32>` استخراج شد تا مستقیماً قابل تست باشد.
- **تست‌های افزوده:** `pty_write_backpressure_is_nonblocking_and_bounded` (فرآیند متوقف‌شده، رد در سقف ۸ MiB به‌سرعت با بایت معلق محدود و رد سریع بعدی)، `pty_close_reaps_child_without_zombie` (ناپدیدشدن PID پس از `close()` و نبودن آن در نقشه نشست)، `signal_target_rejects_invalid_pids_for_sighup` (رد `0`، `1`، `i32::MAX + 1`، `u32::MAX`؛ پذیرش هدف‌های مثبت/گروه فرآیند معتبر و فراخوانی ایمن `signal_process` با PID نامعتبر).
- **اعتبارسنجی:** `cargo test -p darky-core --locked` — ۱۸ موفق، ۰ ناموفق.

### وظیفه 3.2 — محدودیت‌های منابع جستجوی Regex در اسکرول‌بک — [انجام شد]
- **فایل‌های تغییریافته:** `crates/darky-app/src/lib.rs` (استخراج `SEARCH_REGEX_SIZE_LIMIT = 256 * 1024` و `SEARCH_RESULT_CAP = 500` استفاده‌شده در `search_terminal`)، `crates/darky-app/src/security_tests.rs`.
- **یافته‌ها:** `search_terminal` از قبل `RegexBuilder::size_limit(256 * 1024)` داشت و در ۵۰۰ مورد توقف می‌کرد. ثابت‌های نام‌دار و تست‌های رگرسیون اضافه شدند.
- **تست‌های افزوده:** `terminal_search_caps_results_over_repetitive_scrollback` (۹۰۰ خط منطبق در دقیقاً ۵۰۰ مورد محدود، ترتیب صعودی، سریع)؛ `terminal_search_enforces_regex_size_limit_without_hanging` (الگوی کامپایل‌شده بزرگ به‌تمیزی رد می‌شود؛ `(a+)+$` روی ۳۰۰ خط ۲۰۰ نویسه‌ای تکراری به‌صورت خطی و در بازه زمانی معقول کامل می‌شود و نتایج را محدود می‌کند).
- **اعتبارسنجی:** `cargo test -p darky --lib --locked security_tests::terminal_search` — ۲ موفق، ۰ ناموفق.

### وظیفه 3.3 — سنیتایزرها و اعتبارسنجی WGSL — [انجام شد]
- **فایل تغییریافته:** `.github/workflows/ci.yml` (افزودن `--locked` به دستورات Miri، ASan و TSan).
- **یافته‌ها:** `darky-render` از قبل `naga` را در `[dev-dependencies]` و دو مجموعه اعتبارسنجی WGSL دارد (`shaders::tests::all_embedded_shaders_validate_with_naga` و `tests/shader_validation.rs`) که هر دو در اجرای `cargo test --workspace --locked` گیت سریع اجرا می‌شوند.
- **اعتبارسنجی:** `cargo test -p darky-render --locked` — ۳۴ تست واحد + ۵ تست یکپارچه shader_validation موفق، ۰ ناموفق.

### وظیفه 4.1 — سخت‌سازی `deny.toml` — [انجام شد]
- **فایل‌های تغییریافته:** `deny.toml` (افزودن `[advisories]` با `version = 2`، `yanked = "deny"`، `db-urls = ["https://github.com/rustsec/advisory-db"]`؛ تنظیم `[bans] multiple-versions = "warn"`)، `.github/workflows/tests.yml` (اقدام cargo-deny اکنون اجرای کامل `cargo deny check` به‌جای `check licenses bans sources` دارد).
- **اعتبارسنجی:** TOML به‌صورت محلی با `tomllib` پایتون تجزیه شد (مقادیر advisories/bans تأیید شد). `cargo deny` محلی نصب نیست (`command -v cargo-deny` خالی)، پس اجرای کامل در CI انجام می‌شود.

### وظیفه 4.2 — پین‌کردن همه اقدامات ورک‌فلو و افزودن Dependabot — [انجام شد]
- **فایل‌های تغییریافته:** `.github/workflows/{ci,tests,codeql,release,fuzz}.yml`، `.github/dependabot.yml` (جدید).
- **تغییرات:** هر `uses:` به SHA کامل ۴۰ نویسه‌ای با توضیح نسخه پین شد (`actions/checkout` v4.3.1، `dtolnay/rust-toolchain` stable/nightly، `Swatinem/rust-cache` v2.8.0، `EmbarkStudios/cargo-deny-action` v2.0.15، `actions/upload-artifact` v4.6.2، `actions/download-artifact` v4.3.0، `github/codeql-action/*` v4). هر گام checkout مقدار `persist-credentials: false` دارد؛ هر جاب `timeout-minutes` صریح دارد؛ مجوزهای ورک‌فلو/جاب کمینه هستند (`contents: read`، CodeQL `security-events: write`، انتشار `contents: write`). Dependabot به‌روزرسانی‌های هفتگی گروهی Cargo (ریشه و `fuzz/`) و GitHub Actions را پوشش می‌دهد.
- **یادداشت ترتیب/انحراف:** ورک‌فلو جدید `fuzz.yml` از وظیفه 2.4 از قبل SHA پین‌شده با `persist-credentials: false` و timeout جاب داشت.

### وظیفه 4.3 — ورک‌فلوهای زنجیره تأمین، Scorecard و CodeQL ارتقایافته — [انجام شد]
- **فایل‌های ایجاد/تغییر‌یافته:** `.github/workflows/supply-chain.yml` (جدید)، `.github/codeql/codeql-config.yml` (جدید)، `.github/workflows/codeql.yml` (به‌روزرسانی)، `.github/workflows/scorecard.yml` (جدید).
- **جزئیات:** `supply-chain.yml` روی PRها، زمان‌بندی هفتگی و dispatch با سه جاب اجرا می‌شود: نصب و اجرای `actionlint` v1.7.12 با تأیید checksum، `zizmor==1.33.1 --offline --min-severity medium .`، اقدام `actions/dependency-review-action` v4.8.0 فقط روی PR با `fail-on-severity: high`، و `cargo audit --file Cargo.lock` + `cargo deny check`. پیکربندی CodeQL مقدار `queries: [security-extended]` را تنظیم و `tests/**`، `target/**`، `legacy/**` را نادیده می‌گیرد؛ `codeql.yml` زبان Rust را با `build-mode: none` تحلیل می‌کند و جاب زبان `actions` اضافه شده است. `scorecard.yml` هر هفته `ossf/scorecard-action` v2.4.3 را با artifact SARIF و بارگذاری در Code Scanning اجرا می‌کند. همه اقدامات/checkoutها پین، زمان‌بندی و مجوزهای کمینه دارند.
- **اعتبارسنجی:** همه YAMLهای ورک‌فلو و dependabot با PyYAML تجزیه شدند؛ `actionlint 1.7.12` محلی روی همه فایل‌ها موفق بود؛ `zizmor 1.33.1 --offline --min-severity medium .` محلی با «No findings to report.» موفق بود (افزودن `cooldown.default-days: 7` به Dependabot هشدارهای medium هم‌زمان‌بندی را رفع کرد).

### وظیفه 4.4 — سخت‌سازی `.github/workflows/release.yml` — [انجام شد]
- **فایل‌های ایجاد/تغییر‌یافته:** `scripts/generate-sbom.py` (جدید)، `.github/workflows/release.yml`، `.github/workflows/ci.yml` (افزودن تریگر `workflow_call` برای استفاده مجدد).
- **جزئیات:** جاب گیت `verify` با فراخوانی `./.github/workflows/ci.yml` اضافه و `build` به آن وابسته شد (گام تست ورک‌اسپیس قدیمی فقط x86_64 حذف شد)؛ `environment: release` به build و publish اضافه شد؛ `Swatinem/rust-cache` با `lookup-only: true` تنظیم شد؛ بررسی سخت‌سازی ELF با `readelf` پیش از بسته‌بندی اضافه شد (PIE `Type: DYN`، `GNU_STACK` غیرقابل‌اجرا، `GNU_RELRO`، نبود `RPATH`/`RUNPATH`، نبود `.symtab`). تولید SBOM قطعی CycloneDX 1.5 (`sbom-rust.cdx.json`، شمارش assets انتشار به ۲۱ به‌روز شد)، `actions/attest-build-provenance` + `actions/attest` برای SBOM با `id-token: write`/`attestations: write`، و دستورالعمل‌های `gh attestation verify` به یادداشت‌های انتشار اضافه شد.
- **اعتبارسنجی:** `python3 -m py_compile scripts/generate-sbom.py` موفق؛ تولید دوباره SBOM با `diff` خروجی بایت‌به‌بایت یکسان (۳۲۵ کامپوننت، CycloneDX 1.5) را تأیید کرد؛ اعتبارسنجی با اسکیمای رسمی JSON CycloneDX 1.5 با `jsonschema` (معتبر)؛ بررسی‌های ELF `readelf` به‌صورت دستی روی `target/release/darky` تأیید شد (PIE DYN، `GNU_STACK RW`، `GNU_RELRO`، نبود RPATH/RUNPATH، بدون `.symtab`)؛ همه YAMLهای ورک‌فلو با موفقیت تجزیه شدند.

## اعتبارسنجی نهایی
- `cargo fmt --all -- --check` — **موفق** (`FMT_OK`؛ پس از افزودن مجموعه‌های تست فرمت شد).
- `cargo clippy --workspace --all-targets --locked -- -D warnings` — **موفق** (رفع `clippy::byte_char_slices` در `fuzz_invariants.rs`).
- `cargo test --workspace --locked` — **همه مجموعه‌ها موفق، ۰ ناموفق**:
  - `darky` (برنامه): ۱۱۵ تست واحد + ۴ `security_archive` + ۱۰ `ui_layout_regression` = ۱۲۹ موفق.
  - `darky-core`: ۱۸ تست واحد موفق.
  - `darky-legacy`: ۲۷ تست واحد موفق.
  - `darky-render`: ۳۴ تست واحد + ۵ `shader_validation` (naga) = ۳۹ موفق.
  - `darky-term`: ۹۹ emulator + ۱۵ `regression_vt` + ۸ `security_escapes` + ۳ `algorithmic` + ۲ `reflow_properties` + ۱ `fuzz_invariants` = ۱۲۸ موفق.
- `cargo check --workspace --all-targets --locked` و `cargo check --manifest-path fuzz/Cargo.toml` — **موفق** (۴ هدف فاز کامپایل می‌شوند).
- اعتبارسنجی ابزارها/ورک‌فلو: همه YAMLهای ورک‌فلو + dependabot با PyYAML تجزیه شدند؛ `actionlint 1.7.12` محلی روی همه ورک‌فلوها موفق بود؛ `zizmor 1.33.1 --offline --min-severity medium .` محلی **هیچ یافته‌ای** گزارش نکرد؛ `scripts/generate-sbom.py` کامپایل و SBOM قطعی CycloneDX 1.5 معتبر با اسکیمای رسمی تولید کرد؛ بررسی‌های سخت‌سازی ELF روی `target/release/darky` تأیید شدند.
- **اجرانشده به‌صورت محلی (فقط CI):** `cargo deny check` / `cargo audit` (`cargo-deny` محلی نصب نیست؛ توسط ورک‌فلوهای CI اجرا می‌شود)، جاب‌های سنیتایزر Miri/ASan/TSan، اجرای GitHub Actions (CodeQL/Scorecard/Dependabot/گواهی‌ها). هیچ بررسی دستی GPU/Wayland/X11 تحت تأثیر قرار نگرفت زیرا تغییرات محدود به تست‌ها، بازآرایی کمک‌تابع‌های سمت Rust و پیکربندی CI/زنجیره تأمین بودند.
