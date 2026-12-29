# Darky Linux Bugfix Execution Report

- **Date Started:** 2026-12-29
- **Baseline Commit:** 501009d
- **Overall Status:** DONE

## Summary Table
| Task ID | Priority | Bug / Area | Status | Regression Test Added |
| :--- | :--- | :--- | :--- | :--- |
| 1.1 | P0 | OSC 8 `prune_hyperlinks` $O(N^2)$ DoS | [DONE] | `hyperlink_pruning_caps_live_scrollback_links` |
| 1.2 | P0 | `config.json` -> `darky.conf` Injection & `#` Truncation | [DONE] | `json_newlines_cannot_inject_conf_directives`, `hash_shortcuts_survive_conf_roundtrip_and_apply_conf_rejects_controls` |
| 1.3 | P0 | Unsanitized `OSC 0/2` Titles & `OSC 8` URLs | [DONE] | `osc_titles_and_hyperlinks_strip_controls_and_cap_length`, `url_scheme_allowlist_rejects_empty_bodies_and_controls` |
| 1.4 | P0 | Truncated Escape Responses in `push_response` | [DONE] | `response_buffering_is_atomic_at_capacity` |
| 1.5 | P0 | `InlineGraphics` Chunk Buffer Leak on Error | [DONE] | `inline_chunk_errors_clear_stale_chunk_state` |
| 1.6 | P0 | Orphaned Wide Cells at `DECSLRM` Margins | [DONE] | `wide_cells_overwritten_at_decslrm_boundaries_leave_no_orphans` |
| 2.1 | P1 | Eager `[0]` Panic in `configure_surface` | [DONE] | `surface_selection_handles_empty_capabilities_without_panicking` |
| 2.2 | P1 | `proxy.wake_up()` Ordering & PTY Reader Hang | [DONE] | `pty_backpressure_wakes_before_wait_and_exits_on_shutdown` |
| 2.3 | P1 | Terminal Algorithmic Bugs (Alt-Screen Images, `saved_cursor`, `ECH`) | [DONE] | `alt_screen_placements_scroll_with_text_and_survive_ed3_rebase`, `resize_height_adjusts_saved_cursor_by_scroll_delta`, `ech_does_not_erase_outside_decslrm_margins` |
| 2.4 | P1 | Main-Thread Blocking & `gdbus` Polling Spam | [DONE] | `appearance_polling_is_gated_by_system_mode` |
| 2.5 | P1 | `integrations.rs` & `darky-legacy` Fixes | [DONE] | `remove_darky_terminal_deletes_darky_conf_and_empty_config_dir`, `apt_deb_staging_is_world_readable_and_cleanup_removes_it`, `private_staging_dir_is_private`, `starship_release_is_pinned_with_sha256_checksums`, `legacy_watcher_match_requires_exact_script_name` |
| 3.1 | P2 | KDE Icon CSS Color & Theme Path Traversal | [DONE] | `css_color_requires_property_boundary`, `rejects_theme_and_subdirectory_traversal` |
| 3.2 | P2 | Unbounded Paste in Search & Command Palette | [DONE] | `search_and_palette_paste_caps_large_multibyte_input`, `palette_display_truncates_multibyte_query_safely` |
| 3.3 | P2 | Stale Search Highlights after `CSI 3 J` | [DONE] | `scrollback_clear_recomputes_search_matches` |
| 3.4 | P2 | `file://` URL Highlighting vs. Allowlist Mismatch | [DONE] | `find_urls_ignores_file_scheme_that_cannot_be_opened` |
| 3.5 | P2 | `terminal.title` Wiring & `close_pane` on Last Tab | [DONE] | `window_title_falls_back_and_strips_controls`, `palette_close_exits_only_when_last_tab_is_gone` |
| 3.6 | P2 | `is_known_action`, `naga` Shader Test & UTF-8 Stdin | [DONE] | `known_actions_match_default_keybindings`, `all_embedded_shaders_validate_with_naga`, `stdin_line_preserves_utf8_persian_and_emoji` |

## Detailed Execution Log

### Task 1.1 — OSC 8 `prune_hyperlinks` O(N²) DoS — [DONE]
- **Files modified:** `crates/darky-term/src/terminal.rs`, `crates/darky-term/tests/emulator.rs`.
- **Root cause confirmed:** `prune_hyperlinks()` returned only below 4096 entries and rescanned the entire primary/alternate screens and scrollback on every subsequent `OSC 8` whenever ≥4096 live links remained in scrollback; there was no hard cap, so the map could grow without bound and every insert repeated the full scan.
- **Fix:** Added `MAX_HYPERLINKS = 4096`, a `next_hyperlink_prune` dynamic watermark (`max(len * 2, 4096)`) so stale-link scans are amortized, and hard-cap eviction of the oldest internal ids (with `hyperlink_ids` cleanup) without rescanning cells. Watermark resets on `reset()`.
- **Regression test:** `hyperlink_pruning_caps_live_scrollback_links` feeds 6000 unique live `OSC 8` links through scrollback and asserts the map stays ≤4096 within a bounded time.
- **Verification:** `cargo test -p darky-term hyperlink -- --nocapture` — 4 passed, 0 failed (including existing `hyperlink_pruning_keeps_saved_cursor_link` and `hyperlinks_are_dropped_when_their_cells_are_gone`).

### Task 1.2 — `config.json` -> `darky.conf` Injection & `#` Truncation — [DONE]
- **Files modified:** `crates/darky-render/src/theme.rs`.
- **Root cause confirmed:** `Config::from_json` copied `shell`, `fontFamily`, and keybinding shortcuts without checking for newlines/control characters, so `to_conf()` emitted attacker-controlled extra directives. Also `strip_conf_comment()` cut at the first `#` anywhere, truncating shortcuts such as `Ctrl+Shift+#`.
- **Fix:** Added control-character rejection (`char::is_control`) for `shell`, `fontFamily`, and keybinding values in `from_json` and `apply_conf`; defensive single-line filtering in `to_conf()`; rewrote `strip_conf_comment()` to treat `#` as a comment only at line start or after whitespace and outside quotes/escapes, preserving `#` inside values.
- **Regression tests:** `json_newlines_cannot_inject_conf_directives` (newline payload does not enable `allow_osc52` after JSON -> conf -> apply) and `hash_shortcuts_survive_conf_roundtrip_and_apply_conf_rejects_controls` (`Ctrl+Shift+#` round-trip plus control rejection).
- **Verification:** `cargo test -p darky-render` — 31 unit tests + 5 shader validation tests passed, 0 failed.

### Task 1.3 — Unsanitized `OSC 0/2` Titles & `OSC 8` URLs — [DONE]
- **Files modified:** `crates/darky-term/src/terminal.rs`, `crates/darky-term/tests/emulator.rs`, `crates/darky-app/src/lib.rs`.
- **Root cause confirmed:** `OSC 0/2` assigned `rest.to_string()` verbatim without filtering controls or bounding size; `OSC 8` accepted control characters in URIs/params; `url_scheme_allowed()` only prefix-matched schemes, accepting `https://` with no body and payloads containing control characters.
- **Fix:** Titles now strip `char::is_control()` and are capped at 256 characters via `MAX_TITLE_CHARS`; `OSC 8` URIs strip control characters (and still reject empty/over-8KiB values), and `id=` params reject controls. `url_scheme_allowed()` rejects any control character, requires a non-empty non-whitespace body after the scheme, and still allows only `http://`, `https://`, `mailto:`.
- **Regression tests:** `osc_titles_and_hyperlinks_strip_controls_and_cap_length` (OSC 0/2 controls + 12KB payload cap; OSC 8 control stripping) and `url_scheme_allowlist_rejects_empty_bodies_and_controls` (empty bodies, newline/ESC payloads, valid URLs).
- **Verification:** `cargo test -p darky-term osc -- --nocapture` (10 passed) and `cargo test -p darky url_scheme -- --nocapture` (1 passed; note package name is `darky`, not `darky-app`).

### Task 1.4 — Truncated Escape Responses in `push_response` — [DONE]
- **Files modified:** `crates/darky-term/src/terminal.rs`, `crates/darky-term/tests/emulator.rs`.
- **Root cause confirmed:** `push_response()` computed `take = bytes.len().min(remaining)` and appended `&bytes[..take]`, writing partial escape replies to the PTY whenever free capacity was smaller than the reply.
- **Fix:** Append `bytes` only when `bytes.len() <= remaining`; otherwise drop the entire reply atomically.
- **Regression test:** `response_buffering_is_atomic_at_capacity` repeatedly queries OSC 10 until the 64KiB buffer is full, asserting every accepted reply adds exactly one complete response and the next reply adds zero bytes.
- **Verification:** `cargo test -p darky-term response_buffering -- --nocapture` — 1 passed, 0 failed.

### Task 1.5 — `InlineGraphics` Chunk Buffer Leak on Error — [DONE]
- **Files modified:** `crates/darky-term/src/inline_graphics.rs`, `crates/darky-term/tests/emulator.rs`.
- **Root cause confirmed:** The `MAX_CONTROL_BYTES` and `MAX_CONTROL_ENTRIES` early-return branches in `handle_apc()` set `chunk_aborted` only when `m=1` but never cleared `self.chunk`, so a staged chunk stayed alive and could be concatenated with a later command.
- **Fix:** Set `self.chunk = None` in both error branches before replying/returning.
- **Regression test:** `inline_chunk_errors_clear_stale_chunk_state` starts an `m=1` chunk, sends an overlong control section and separately a 65-entry control section, then verifies a clean `m=0` image decodes with exactly its own pixels.
- **Verification:** `cargo test -p darky-term inline_chunk_errors -- --nocapture` — 1 passed, 0 failed.

### Task 1.6 — Orphaned Wide Cells at `DECSLRM` Margins — [DONE]
- **Files modified:** `crates/darky-term/src/terminal.rs`, `crates/darky-term/tests/emulator.rs`.
- **Root cause confirmed:** `print_char()` checked `x > left_m` and `x + width < right_m` when clearing the other half of an overwritten wide cell, so halves falling outside active horizontal margins were left as orphan width-2 heads or width-0 spacers.
- **Fix:** Use full-row bounds (`x > 0` and `x + width < cols`) with checked `line.cells.get(...)` lookups when blanking the partner half.
- **Regression test:** `wide_cells_overwritten_at_decslrm_boundaries_leave_no_orphans` writes wide CJK across a row, enables margins splitting glyphs at both boundaries, overwrites at `left_m` and `right_m - 1`, and asserts the full row has no orphan spacers/heads.
- **Verification:** `cargo test -p darky-term wide_cells_overwritten -- --nocapture` — 1 passed, 0 failed.

### Task 2.1 — Eager `[0]` Panic in `configure_surface` — [DONE]
- **Files modified:** `crates/darky-render/src/renderer.rs`, `crates/darky-app/src/lib.rs`.
- **Root cause confirmed:** `caps.formats.iter()...unwrap_or(caps.formats[0])` and `caps.present_modes...unwrap_or(caps.present_modes[0])` eagerly indexed index 0, panicking when the compositor returned empty capability lists.
- **Fix:** Extracted pure `pick_surface_format()` and `pick_present_mode()` helpers using lazy `.or_else(|| slice.first().copied())`, made `configure_surface()` return `Option<(SurfaceConfiguration, bool)>`, and updated app call sites to handle `None` gracefully (resize skips frame; surface lost retries; startup exits cleanly).
- **Regression test:** `surface_selection_handles_empty_capabilities_without_panicking` exercises empty slices and preferred/fallback selection for both helpers.
- **Verification:** `cargo test -p darky-render surface_selection -- --nocapture` — 1 passed, 0 failed.

### Task 2.2 — `proxy.wake_up()` Ordering & PTY Reader Hang — [DONE]
- **Files modified:** `crates/darky-app/src/lib.rs`.
- **Root cause confirmed:** The PTY reader closure called `proxy.wake_up()` only after the `while queue.len() > 256` spin-sleep loop, and that loop had no cancellation path, so a full queue could stall/wake too late and keep the reader alive after tab/app close.
- **Fix:** Added `enqueue_pty_event()` helper that pushes the event, wakes the UI first, then waits while over capacity, breaking on an `AtomicBool` shutdown flag. Each `Tab` owns its shutdown flag; `close_tab()` and `App::drop()` set it before closing PTYs.
- **Regression test:** `pty_backpressure_wakes_before_wait_and_exits_on_shutdown` pre-fills the queue over 256, verifies wake fires immediately while the helper is still waiting, then sets shutdown and verifies the worker exits promptly.
- **Verification:** `cargo test -p darky pty_backpressure -- --nocapture` — 1 passed, 0 failed.

### Task 2.3 — Terminal Algorithmic Bugs (Alt-Screen Images, `saved_cursor`, `ECH`) — [DONE]
- **Files modified:** `crates/darky-term/src/terminal.rs`, `crates/darky-term/src/inline_graphics.rs`, `crates/darky-app/src/ui.rs`, `crates/darky-term/tests/emulator.rs`.
- **Root causes confirmed:**
  1. `scroll_up`/`scroll_down` never shifted alt-screen `placement.abs_row`, so images stayed fixed while alt-screen text scrolled; `ED 3` did not explicitly keep alt anchors while rebasing page-relative rows.
  2. `resize()` adjusted `primary.cursor_y` when rows moved to/from scrollback but left `primary.saved_cursor.y` untouched, so a later restore could jump to the wrong row even while still in bounds.
  3. `ECH` (`CSI Ps X`) used `(x + count).min(right)` without clamping the start to `left_margin`, erasing cells outside the active `DECSLRM` margin when the cursor was left of it.
- **Fixes:** Added `shift_alt_placements()` to move alt-screen anchors with the scroll region; anchors scrolled off the alternate screen are marked `hidden` (rather than removed) so id-based delete/eviction and the placement cap stay consistent, and the renderer skips hidden placements. Made `ED 3` retain alt placements and rebase both screens via saturating subtraction; adjusted `primary.saved_cursor.y` by `-1`/`+1` for every primary top-line removal/insertion in `resize()`; clamped `ECH` start to the left margin and kept the end at the right margin (no-op when outside).
- **Regression tests:** `alt_screen_placements_scroll_with_text_and_survive_ed3_rebase`, `alt_screen_placement_eviction_and_delete_do_not_touch_primary`, `resize_height_adjusts_saved_cursor_by_scroll_delta`, `ech_does_not_erase_outside_decslrm_margins`.
- **Verification:** each targeted emulator test passed (1 passed, 0 failed each).

### Task 2.4 — Main-Thread Blocking & `gdbus` Polling Spam — [DONE]
- **Files modified:** `crates/darky-app/src/appearance.rs`, `crates/darky-app/src/lib.rs`.
- **Root cause confirmed:** `App::new()` synchronously called `appearance::detect_system_light()` on the UI thread and then `SystemAppearance::start()` ran the same detection again in the worker. The worker then unconditionally ran `gdbus`/`gsettings` every 1.5 s regardless of `config.mode`.
- **Fix:** Removed the synchronous startup detection (`system_light` starts `None`); the background thread now delivers an initial preference on its first poll. Added a shared `Arc<AtomicBool>` mode flag with `SystemAppearance::set_system_mode()`, exported through `apply_config()`, so the worker skips `gdbus`/`gsettings` entirely and resets its cached state while `mode != "system"`.
- **Regression test:** `appearance_polling_is_gated_by_system_mode` verifies the mode-gating helper toggles and that a non-system `SystemAppearance` delivers no initial detection.
- **Verification:** `cargo test -p darky appearance_polling_is_gated -- --nocapture` — 1 passed, 0 failed.

### Task 2.5 — `integrations.rs` & `darky-legacy` Fixes — [DONE]
- **Files modified:** `crates/darky-legacy/src/uninstall.rs`, `crates/darky-legacy/src/extras.rs`, `crates/darky-legacy/src/distro.rs`, `crates/darky-app/src/integrations.rs`.
- **Root causes confirmed:**
  1. `remove_darky_terminal()` removed only `config.json`; a sibling `darky.conf` kept `~/.config/darky` non-empty so `fs::remove_dir()` failed.
  2. Both Starship installers used `releases/latest` URLs and ran `tar --no-same-owner --no-same-permissions`, options BusyBox tar does not support. The Fastfetch `.deb` was staged under a private `0700` directory with restrictive permissions, so apt's `_apt` sandbox user could not read it.
  3. `distro::clone_repo()` created a predictable checkout under public `/tmp`, and uninstall used broad `pkill -f darky-lightdark.sh`.
- **Fixes:**
  1. `remove_darky_terminal()` now detects and removes both `config.json` and `darky.conf` (still restoring a `.darky-backup` if present), and is split into a path-parameterized helper for tests.
  2. Pinned Starship to `v1.28.1` with per-architecture SHA-256 constants in both crates, removed runtime `.sha256` fetching, and switched extraction to portable `tar -xzf <archive> -C <dir> <entry>` after archive/checksum validation (with post-extraction regular-file checks and explicit 0755 install).
  3. Added `prepare_apt_deb()` staging verified `.deb` files in a fresh `0755` `/tmp` directory with a `0644` copy before `sudo apt install -y`, always cleaning up the apt directory afterward.
  4. `clone_repo()` now uses `extras::private_staging_dir("clone")` (`0700`) and cleans up on failure; uninstall replaces `pkill -f` with exact `/proc/*/cmdline` argument matching (`darky-lightdark.sh`) plus the existing PID-file Rust watcher stop.
- **Regression tests:** `remove_darky_terminal_deletes_darky_conf_and_empty_config_dir`, `remove_darky_terminal_restores_config_backup_but_drops_darky_conf`, `apt_deb_staging_is_world_readable_and_cleanup_removes_it`, `private_staging_dir_is_private`, `starship_download_is_pinned_with_sha256_for_supported_arches`, `legacy_watcher_match_requires_exact_script_name`, `starship_release_is_pinned_with_sha256_checksums`, and updated `starship_release_url_maps_supported_arches`.
- **Verification:** `cargo test -p darky-legacy` — 26 passed, 0 failed; `cargo test -p darky --lib integrations` — 19 passed, 0 failed; `cargo test -p darky --test security_archive` — 4 passed, 0 failed.

### Task 3.1 — KDE Icon CSS Color & Theme Path Traversal — [DONE]
- **Files modified:** `crates/darky-app/src/icons.rs`.
- **Root cause confirmed:** `find_css_color()` searched for `"color"` anywhere, so `background-color:#000000;` was accepted before a real `color:` property. Theme names from `kwinrc`, `kdeglobals`, `settings.ini`, `DARKY_ICON_THEME`, `gsettings`, and `index.theme` `Inherits=`, plus `Directories=`/`ScaledDirectories=` subpaths, were joined without rejecting `..`, NUL bytes, or absolute paths.
- **Fix:** `find_css_color()` now requires a CSS property boundary (rejecting alphanumeric/`-`/`_` prefixes); added `safe_theme_name()` and `safe_theme_subdir()` validation and applied it across all theme/parser/chain/icon lookup and Aurorae theme directory paths, falling back to `hicolor`.
- **Regression tests:** `css_color_requires_property_boundary` verifies `background-color:#000000; color:#ffffff;` resolves to `#ffffff`; `rejects_theme_and_subdirectory_traversal` verifies unsafe names/subdirs are rejected from parsers, inheritance chains, and resolved icon directories.
- **Verification:** `cargo test -p darky --lib icons` — 11 passed, 0 failed.

### Task 3.2 — Cap Paste Length in Search & Command Palette — [DONE]
- **Files modified:** `crates/darky-app/src/lib.rs`, `crates/darky-app/src/ui.rs`.
- **Root cause confirmed:** All Search and Command Palette clipboard/IME/key input paths appended unbounded text into the query strings, which were then passed to the text shaper and `draw_palette` cloned the full query for display.
- **Fix:** Added `SEARCH_INPUT_MAX_CHARS = 512` and `PALETTE_INPUT_MAX_CHARS = 256` plus `append_input_limited()` (control-character filtering, Unicode-scalar-bounded cap) and routed every Search/Palette paste, IME, and key input path through it. Added UTF-8-safe `truncate_chars()` and used it for the palette display string.
- **Regression tests:** `search_and_palette_paste_caps_large_multibyte_input` exercises >100KB multi-byte input, exact cap boundaries, no split scalars, and control filtering; `palette_display_truncates_multibyte_query_safely` verifies the rendered overlay text is truncated at exactly 256 chars.
- **Verification:** `cargo test -p darky` — all 106 unit tests plus 4 archive, 10 layout, 10 doc-matching integration checks passed; targeted `ui::tests::palette_display_truncates_multibyte_query_safely` passed.

### Task 3.3 — Clear/Recompute Search Highlights on `CSI 3 J` — [DONE]
- **Files modified:** `crates/darky-app/src/lib.rs`.
- **Root cause confirmed:** `drain_pty_events()` detected `scrollback_clears` changes only to invalidate the selection; `search_matches`/`search_current` were never cleared or recomputed, leaving highlights pinned to discarded absolute rows.
- **Fix:** Added `refresh_search_after_scrollback_clear()` and called it after `terminal.feed()` for the active tab whenever `scrollback_clears` changes; it clears matches/current and recomputes matches from the new terminal state when a query is active.
- **Regression test:** `scrollback_clear_recomputes_search_matches` searches a terminal with scrollback, feeds `CSI 3 J`, asserts scrollback is gone, matches equal freshly computed results with no stale rows, and verifies no-op when the clear counter is unchanged.
- **Verification:** `cargo test -p darky scrollback_clear_recomputes_search_matches` — 1 passed, 0 failed.

### Task 3.4 — Align `file://` URL Detection with `url_scheme_allowed` — [DONE]
- **Files modified:** `crates/darky-app/src/lib.rs`.
- **Root cause confirmed:** `find_urls()` included `"file://"` in its prefixes, so those spans were highlighted and clickable even though `url_scheme_allowed()` rejects `file:`.
- **Fix:** Removed `"file://"` from `find_urls()` prefixes while preserving `file_uri_to_path()` for DND/OSC file-path handling.
- **Regression test:** `find_urls_ignores_file_scheme_that_cannot_be_opened` asserts `find_urls("see file:///etc/passwd and https://example.com")` returns only `https://example.com`.
- **Verification:** `cargo test -p darky find_urls_ignores_file_scheme_that_cannot_be_opened` — 1 passed, 0 failed.

### Task 3.5 — Wire `terminal.title` to `window.set_title()` & Fix `close_pane` on Last Tab — [DONE]
- **Files modified:** `crates/darky-app/src/lib.rs`.
- **Root cause confirmed:** The app never propagated the active terminal's OSC title to the platform window, and the Command Palette `close_pane` action only called `close_tab` when more than one tab/pane existed, making it a no-op on the last pane instead of closing the window.
- **Fix:** Added `window_title_for()` (control stripping, blank fallback to `"Darky"`), cached `window_title` state, and `sync_window_title()` using `window.set_title()` from initial surface creation, draw, tab selection/close, and terminal title updates. Changed palette `close_pane` to always close the active tab and set `exit_requested` when no tabs remain; `about_to_wait()` consumes that flag, flushes config, and calls `event_loop.exit()`.
- **Regression tests:** `window_title_falls_back_and_strips_controls` verifies empty/whitespace/control-only fallback, trimming, and control removal; `palette_close_exits_only_when_last_tab_is_gone` verifies exit condition for 0 vs remaining tabs.
- **Verification:** `cargo test -p darky` — `window_title_falls_back_and_strips_controls` and `palette_close_exits_only_when_last_tab_is_gone` passed (full suite 106 unit tests passed).

### Task 3.6 — `is_known_action`, `naga` Shader Test & UTF-8 Stdin — [DONE]
- **Files modified:** `crates/darky-render/src/theme.rs`, `crates/darky-render/src/shaders.rs`, `crates/darky-legacy/src/install.rs`.
- **Root cause confirmed:** `is_known_action()` built a fresh `default_keybindings()` `BTreeMap` on every call; `shaders.rs` had no unit-level `naga` validation for embedded WGSL; `read_line_from_stdin()` decoded each byte via `buf[0] as char`, corrupting multi-byte UTF-8 input.
- **Fix:** `is_known_action()` now uses `KEYBINDING_ACTIONS.contains(&action)`; added a `#[cfg(test)]` `all_embedded_shaders_validate_with_naga` test parsing and validating `QUAD_WGSL`, `IMAGE_WGSL`, and `COMPOSITE_WGSL`; refactored stdin reading over a generic `Read` helper that buffers `Vec<u8>` and decodes the full line with `String::from_utf8_lossy`.
- **Regression tests:** `known_actions_match_default_keybindings`, `all_embedded_shaders_validate_with_naga`, `stdin_line_preserves_utf8_persian_and_emoji`.
- **Verification:** `cargo test -p darky-render -p darky-legacy` — `darky-render` 34 unit tests + 5 shader validation tests passed; `darky-legacy` 27 unit tests passed; 0 failed.

## Final Verification & Sign-Off

- **Status:** DONE — all P0/P1/P2 tasks completed with regression tests and report updated.
- **Date completed:** 2026-12-29
- **Baseline commit:** 501009d (all changes remain uncommitted in the working tree).
- **Final command results:**
  - `cargo fmt --all -- --check` — passed (exit 0).
  - `cargo clippy --workspace --all-targets -- -D warnings` — passed (exit 0, no warnings).
  - `cargo test --workspace --locked` — passed (exit 0): `darky` 106 unit + 4 security archive + 10 UI layout tests; `darky-core` 15; `darky-legacy` 27; `darky-render` 34 unit + 5 shader validation; `darky-term` 99 emulator + 15 regression VT + 5 security escapes; all doc-tests passed. 0 failures.
- **Manual checks:** No interactive GPU/Wayland/X11 window sessions were exercised in this headless environment; unit/state tests cover the surface-selection, title, close, paste, and search fixes, and naga validates the embedded shaders. A quick manual smoke on a real desktop session is still advisable for window-title updates and palette close behavior.
