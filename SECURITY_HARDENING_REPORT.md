# Darky Linux Security & Hardening Execution Report

- **Date Started:** 2026-12-29
- **Baseline Commit:** 501009d
- **Overall Status:** COMPLETE

## Summary Table
| Task ID | Area | Status | Notes |
| :--- | :--- | :--- | :--- |
| 1.1 | OSC 0/2 Sanitization & Escape Security | DONE | Already sanitized in `terminal.rs`; regression tests added |
| 1.2 | `#![forbid(unsafe_code)]` Enforcement | DONE | Added to term/render/app/legacy lib crates |
| 1.3 | App-Layer Input Boundary Tests | DONE | `security_tests.rs` wired into `lib.rs`; percent-decode helper extracted |
| 2.1 | Algorithmic Edge-Case Tests | DONE | `algorithmic.rs` locks alt-screen anchors and margin/wide invariants |
| 2.2 | Property-Based Reflow Tests | DONE | `reflow_properties.rs` with Xorshift64 + alt-screen isolation |
| 2.3 | Deterministic In-Suite Fuzzing | DONE | `fuzz_invariants.rs` + `darky-app` `fuzz_tests.rs` config fuzzing |
| 2.4 | Coverage-Guided `cargo-fuzz` + CI | DONE | `fuzzing` feature, 4 targets, weekly pinned `fuzz.yml` |
| 3.1 | PTY Backpressure & Reaping Tests | DONE | `signal_target` helper; nonblocking queue, zombie-free close, PID-guard tests |
| 3.2 | Regex Search Limits | DONE | Extracted size-limit/cap constants; added cap + pathological-regex tests |
| 3.3 | Sanitizers & WGSL Validation | DONE | Added `--locked` to sanitizer runs; naga WGSL tests confirmed in workspace suite |
| 4.1 | `deny.toml` Hardening | DONE | Added `[advisories]`, `multiple-versions = "warn"`, full `cargo deny check` |
| 4.2 | Workflow SHA-Pinning & Dependabot | DONE | All workflow actions pinned, credentials/timeouts/permissions tightened, Dependabot added |
| 4.3 | Supply-Chain, CodeQL & Scorecard Workflows | DONE | `supply-chain.yml`, CodeQL config + actions job, `scorecard.yml` |
| 4.4 | Release Pipeline, SBOM, Attestation & ELF Checks | DONE | CI gate, release env/cache isolation, deterministic SBOM, attestations, ELF checks |

## Detailed Execution Log
<!-- Append a section per completed task with files changed, bugs fixed, and command outputs -->

### Task 1.1 — OSC 0/2 Sanitization & Escape Security — [DONE]
- **Files modified:** `crates/darky-term/tests/security_escapes.rs`.
- **Findings:** `Terminal::osc_dispatch` already strips `char::is_control()` and caps titles at `MAX_TITLE_CHARS = 256` for OSC 0/2 (from prior hardening work in the working tree). OSC 1 is intentionally ignored (icon name only), so an OSC 1 payload cannot inject controls into `title`. `CSI 20t`/`21t` are ignored by `csi_standard`; `DECRQCRA` (`intermediates == b'*'`) is rejected by the early return in `csi_dispatch`. Kitty graphics rejects any `t != "d"` with `ENOTSUP:only direct transmission`.
- **Tests added:** `osc_titles_strip_control_characters_for_0_1_and_2`, `window_reporting_and_decrqcra_do_not_emit_responses`, `inline_graphics_rejects_indirect_transmission_mediums`.
- **Verification:** `cargo test -p darky-term --locked` — 99 emulator + 15 regression_vt + 8 security_escapes tests passed, 0 failed.

### Task 1.2 — `#![forbid(unsafe_code)]` Enforcement — [DONE]
- **Files modified:** `crates/darky-term/src/lib.rs`, `crates/darky-render/src/lib.rs`, `crates/darky-app/src/lib.rs`, `crates/darky-legacy/src/lib.rs`.
- **Verification:** Grep confirmed the only `unsafe` blocks in workspace sources are the validated `libc::kill` calls in `crates/darky-core/src/pty.rs` (OS/PTY boundary). `cargo check --workspace --all-targets --locked` — passed.

### Task 1.3 — App-Layer Input Boundary Tests — [DONE]
- **Files created/modified:** `crates/darky-app/src/security_tests.rs` (new), `crates/darky-app/src/lib.rs` (wired `#[cfg(test)] mod security_tests;`; extracted `percent_decode` helper from `file_uri_to_path`).
- **Tests added:** URL allowlist rejects `file:`, `javascript:`, `tel:`, `sms:`, empty, and control-character payloads while accepting `http`, `https`, `mailto`; paste normalization strips ESC/ETX and `is_unsafe_paste` flags multiline/CR/dangerous commands; `file://` and percent-decode edge cases; shell quoting of spaces, quotes, newlines, NUL, `;`, `$()`, and backticks.
- **Verification:** `cargo test -p darky --lib --locked` (package is named `darky`, not `darky-app`) — 110 passed, 0 failed, including 4 new `security_tests`.

### Task 2.1 — Algorithmic Edge-Case Tests — [DONE]
- **Files created:** `crates/darky-term/tests/algorithmic.rs`.
- **Findings:** `terminal.rs` already tracks alternate-screen placement anchors via `shift_alt_placements` on scroll-up/down, adjusts page-relative anchors for `scrolled_lines` deltas on `resize`, and preserves alt anchors across `ED 3` rebasing while retaining `alt_screen` placements (from prior hardening work). Wide-cell edit operations already call `normalize_wide` at boundaries.
- **Tests added:** `alt_screen_image_anchors_track_scroll_resize_and_ed3` (scroll up/down, off-region hiding, shrink/grow/width resize, ED 3 rebase); `margins_with_wide_characters_preserve_invariants_for_edit_operations` and `margins_wide_characters_stay_consistent_across_boundary_edits` covering `ICH`/`DCH`/`IL`/`DL`/`ECH`/insert-mode printing with CJK and emoji, asserting paired wide cells and untouched cells outside the active DECSTBM+DECSLRM rectangle.
- **Verification:** `cargo test -p darky-term --test algorithmic --locked` — 3 passed, 0 failed.

### Task 2.2 — Property-Based Resize & Reflow Tests — [DONE]
- **Files created:** `crates/darky-term/tests/reflow_properties.rs`.
- **Tests added:** Dependency-free Xorshift64 (fixed seed) drives 180 randomized resizes in `(4..=120) x (1..=40)` over mixed ASCII/Persian/CJK/ZWJ-emoji/combining content, checking cursor bounds and wide-cell pairing on all visible/scrollback lines after every step (capped to 6 iterations under `cfg(miri)`). `alt_screen_resizes_do_not_corrupt_primary_scrollback` populates primary scrollback, enters `?1049h`, resizes through six dimensions, exits `?1049l`, and asserts primary line order/content is unchanged.
- **Assumption/deviation:** altitude-isolation test uses short line content so width shrinks that legitimately truncate longer rows do not confound the primary-preservation assertion.
- **Verification:** `cargo test -p darky-term --test reflow_properties --locked` — 2 passed, 0 failed.

### Task 2.3 — Deterministic In-Suite Fuzzing — [DONE]
- **Files created/modified:** `crates/darky-term/tests/fuzz_invariants.rs` (new), `crates/darky-app/src/fuzz_tests.rs` (new), `crates/darky-app/src/lib.rs` (wired `#[cfg(test)] mod fuzz_tests;`).
- **Tests added:** `deterministic_terminal_fuzz_stream_preserves_invariants` runs 400 deterministic Xorshift64 steps (5 under `cfg(miri)`) mixing random CSI/OSC/DCS/APC sequences, `EDGE_SEQUENCES` with extreme parameters (`0`, `65535`, `999999999`), malformed UTF-8, resizes, scrolls, margins, wide/combining/RTL text, and asserts cursor bounds, scrollback cap, `hyperlinks <= 4096`, `placements <= 1024` per screen, `images <= 512`, inline graphics bytes `<= 320 MiB`, and zero orphaned wide spacers at every step. Config fuzzing covers hostile `Config::from_json`/`apply_conf` inputs (NaN/Infinity, `1e309`, negatives, wrong types, malformed keybindings, huge strings) plus a deterministic mutation fuzzer, checking clamping, valid sibling preservation, and `to_json`/`to_conf` round-trips.
- **Findings:** Non-standard/out-of-range JSON numbers (`NaN`, `Infinity`, `1e309`) cause the whole JSON document to fail parsing and return valid defaults; finite out-of-range numbers and flat-file values clamp to bounds. Tests assert both behaviors.
- **Verification:** `cargo test -p darky-term --test fuzz_invariants --locked` — 1 passed; `cargo test -p darky --lib --locked fuzz_tests` — 3 passed, 0 failed.

### Task 2.4 — Coverage-Guided `cargo-fuzz` + Weekly Workflow — [DONE]
- **Files created/modified:** `crates/darky-app/Cargo.toml` (optional `fuzzing` feature), `crates/darky-app/src/fuzz_api.rs` (new, gated on `fuzzing`; exposes PNG decode, file-URI decode/quote, percent decode, shortcut normalization), `crates/darky-app/src/lib.rs` (feature-gated `fuzz_api` module), `crates/darky-term/src/inline_graphics.rs` (`decode_png`/`decode_raw` made `pub`), `crates/darky-term/src/terminal.rs` (`parse_osc7_cwd` made `pub`), root `Cargo.toml` (`exclude = ["fuzz"]`), `fuzz/Cargo.toml` (rewritten with exactly 4 targets), `fuzz/fuzz_targets/{term_parser,config_parsers,png_and_graphics,uri_and_osc7}.rs` (new; old 3 targets removed), `.github/workflows/fuzz.yml` (weekly Monday cron + `workflow_dispatch`, per-target matrix, `-max_total_time=1800 -rss_limit_mb=2048 -timeout=10`, crash artifact upload on failure, pinned action SHAs with version comments).
- **Verification:** `cargo check --workspace --all-targets --locked` — passed; `cargo check --manifest-path fuzz/Cargo.toml` — passed (all 4 targets compile; `fuzz/Cargo.lock` refreshed).

### Task 3.1 — PTY Backpressure & Process Reaping — [DONE]
- **Files modified:** `crates/darky-core/src/pty.rs`.
- **Findings:** PTY writes already use a bounded pending-byte counter (`MAX_PENDING_WRITE_BYTES = 8 MiB`) with nonblocking queue semantics, `close()` drops session ownership and reaps via a background thread, and `signal_process` guarded invalid PIDs inline. Extracted the PID validation into `signal_target(pid, process_group) -> Option<i32>` so the guard is directly testable.
- **Tests added:** `pty_write_backpressure_is_nonblocking_and_bounded` (stalled child, rejects at the 8 MiB cap quickly with bounded pending bytes and fast subsequent rejection), `pty_close_reaps_child_without_zombie` (PID disappears after `close()` and session map no longer holds it), `signal_target_rejects_invalid_pids_for_sighup` (rejects `0`, `1`, `i32::MAX + 1`, `u32::MAX`; accepts valid positive/process-group targets and calls `signal_process` safely with invalid PIDs).
- **Verification:** `cargo test -p darky-core --locked` — 18 passed, 0 failed.

### Task 3.2 — Scrollback Regex Search Resource Limits — [DONE]
- **Files modified:** `crates/darky-app/src/lib.rs` (extracted `SEARCH_REGEX_SIZE_LIMIT = 256 * 1024` and `SEARCH_RESULT_CAP = 500` constants used by `search_terminal`), `crates/darky-app/src/security_tests.rs`.
- **Findings:** `search_terminal` already used `RegexBuilder::size_limit(256 * 1024)` and stopped at 500 matches. Added named constants and regression tests.
- **Tests added:** `terminal_search_caps_results_over_repetitive_scrollback` (900 matching lines capped at exactly 500, ascending order, fast); `terminal_search_enforces_regex_size_limit_without_hanging` (oversized compiled pattern rejected cleanly; `(a+)+$` over 300 x 200-char repetitive lines completes linearly within bounds and caps results).
- **Verification:** `cargo test -p darky --lib --locked security_tests::terminal_search` — 2 passed, 0 failed.

### Task 3.3 — Sanitizers & WGSL Validation — [DONE]
- **Files modified:** `.github/workflows/ci.yml` (added `--locked` to Miri, ASan, and TSan commands).
- **Findings:** `darky-render` already has `naga` in `[dev-dependencies]` and two WGSL validation suites (`shaders::tests::all_embedded_shaders_validate_with_naga` unit test and `tests/shader_validation.rs` integration tests), both executed by the fast-gate `cargo test --workspace --locked` run.
- **Verification:** `cargo test -p darky-render --locked` — 34 unit tests + 5 shader_validation integration tests passed, 0 failed.

### Task 4.1 — Harden `deny.toml` — [DONE]
- **Files modified:** `deny.toml` (added `[advisories]` with `version = 2`, `yanked = "deny"`, `db-urls = ["https://github.com/rustsec/advisory-db"]`; set `[bans] multiple-versions = "warn"`), `.github/workflows/tests.yml` (cargo-deny action now runs full `cargo deny check` instead of `check licenses bans sources`).
- **Verification:** TOML parsed locally with Python `tomllib` (advisories/bans values confirmed). `cargo deny` is not installed locally (`command -v cargo-deny` empty), so full `cargo deny check` will run in CI.

### Task 4.2 — Pin All Workflow Actions & Add Dependabot — [DONE]
- **Files modified:** `.github/workflows/{ci,tests,codeql,release,fuzz}.yml`, `.github/dependabot.yml` (new).
- **Changes:** Every `uses:` pinned to a full 40-char commit SHA with a version comment (`actions/checkout` v4.3.1, `dtolnay/rust-toolchain` stable/nightly, `Swatinem/rust-cache` v2.8.0, `EmbarkStudios/cargo-deny-action` v2.0.15, `actions/upload-artifact` v4.6.2, `actions/download-artifact` v4.3.0, `github/codeql-action/*` v4). Every checkout step sets `persist-credentials: false`; every job has explicit `timeout-minutes`; workflow/job permissions are least-privilege (`contents: read`, CodeQL `security-events: write`, release publish `contents: write`). Dependabot covers weekly grouped Cargo updates (root and `fuzz/`) and GitHub Actions updates.
- **Deviation/order note:** The new `fuzz.yml` from Task 2.4 already used pinned SHAs with `persist-credentials: false` and a job timeout.

### Task 4.3 — Supply-Chain, Scorecard & Upgraded CodeQL Workflows — [DONE]
- **Files created/modified:** `.github/workflows/supply-chain.yml` (new), `.github/codeql/codeql-config.yml` (new), `.github/workflows/codeql.yml` (updated), `.github/workflows/scorecard.yml` (new).
- **Details:** `supply-chain.yml` runs on PRs, weekly schedule and dispatch with three jobs: checksum-verified `actionlint` v1.7.12 install + run, `zizmor==1.33.1 --offline --min-severity medium .`, PR-only `actions/dependency-review-action` v4.8.0 with `fail-on-severity: high`, and `cargo audit --file Cargo.lock` + `cargo deny check`. CodeQL config sets `queries: [security-extended]` and ignores `tests/**`, `target/**`, `legacy/**`; `codeql.yml` analyzes Rust with `build-mode: none` and adds an `actions` language job. `scorecard.yml` runs weekly `ossf/scorecard-action` v2.4.3 with SARIF artifact + Code Scanning upload. All actions/checkouts pinned/timeouts/least-privilege permissions applied.
- **Verification:** All workflow YAML + dependabot YAML parsed with PyYAML; local `actionlint 1.7.12` on all workflow files passed; local `zizmor 1.33.1 --offline --min-severity medium .` passed with "No findings to report." (Added Dependabot `cooldown.default-days: 7` to resolve its medium cooldown warnings.)

### Task 4.4 — Harden `.github/workflows/release.yml` — [DONE]
- **Files created/modified:** `scripts/generate-sbom.py` (new), `.github/workflows/release.yml`, `.github/workflows/ci.yml` (added `workflow_call` trigger so it is reusable).
- **Details:** Added `verify` gate job calling `./.github/workflows/ci.yml` and made `build` depend on it (removed the old x86_64-only workspace test step); added `environment: release` to build and publish; set `Swatinem/rust-cache` `lookup-only: true`; added `readelf` ELF hardening verification before packaging (PIE `Type: DYN`, non-executable `GNU_STACK`, `GNU_RELRO`, no `RPATH`/`RUNPATH`, no `.symtab`). Added deterministic CycloneDX 1.5 SBOM generation (`sbom-rust.cdx.json`, count updated to 21 release assets), `actions/attest-build-provenance` + `actions/attest` for CycloneDX SBOM with `id-token: write`/`attestations: write`, and `gh attestation verify` instructions appended to generated release notes.
- **Verification:** `python3 -m py_compile scripts/generate-sbom.py` passed; SBOM generated twice with `diff` confirming byte-identical deterministic output (325 components, CycloneDX 1.5); validated against official CycloneDX 1.5 JSON schema with `jsonschema` (valid); ELF `readelf` checks verified manually against `target/release/darky` (PIE DYN, `GNU_STACK RW`, `GNU_RELRO`, no RPATH/RUNPATH, stripped/no `.symtab`); all workflow YAML parsed successfully.

## Final Verification
- `cargo fmt --all -- --check` — **passed** (`FMT_OK`; formatted after adding test suites).
- `cargo clippy --workspace --all-targets --locked -- -D warnings` — **passed** (fixed `clippy::byte_char_slices` in `fuzz_invariants.rs`).
- `cargo test --workspace --locked` — **all suites passed, 0 failed**:
  - `darky` (app): 115 unit + 4 `security_archive` + 10 `ui_layout_regression` = 129 passed.
  - `darky-core`: 18 unit passed.
  - `darky-legacy`: 27 unit passed.
  - `darky-render`: 34 unit + 5 `shader_validation` (naga) = 39 passed.
  - `darky-term`: 99 emulator + 15 `regression_vt` + 8 `security_escapes` + 3 `algorithmic` + 2 `reflow_properties` + 1 `fuzz_invariants` = 128 passed.
- `cargo check --workspace --all-targets --locked` and `cargo check --manifest-path fuzz/Cargo.toml` — **passed** (4 fuzz targets compile).
- Tooling/workflow validation: all workflow + dependabot YAML parsed with PyYAML; local `actionlint 1.7.12` passed on all workflows; local `zizmor 1.33.1 --offline --min-severity medium .` reported **no findings**; `scripts/generate-sbom.py` compiled and produced deterministic CycloneDX 1.5 SBOM validated against the official JSON schema; ELF hardening checks verified against `target/release/darky`.
- **Not run locally (CI-only):** `cargo deny check` / `cargo audit` (`cargo-deny` not installed locally; run by CI workflows), Miri/ASan/TSan sanitizer jobs, GitHub Actions execution (CodeQL/Scorecard/Dependabot/attestations). No GPU/Wayland/X11 manual checks were affected since changes were confined to tests, Rust-side helper refactors, and CI/supply-chain config.


