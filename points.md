# Developer notes

- Workspace: `darky-core` (PTY, config), `darky-term` (VT emulator, extended keyboard and inline graphics protocols),
  `darky-render` (wgpu + glyphon), `darky-app` (winit UI), `darky-legacy` (theme installer).
- Config lives in `~/.config/darky/config.json`; unknown keys are preserved.
- Versioning: edit `VERSION` via `scripts/bump-version.sh`; CI verifies every manifest matches.
- Checks: `cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace`.
- Licence policy: `cargo deny check licenses bans sources` with `deny.toml` (permissive only).
- Renderer decisions and the P1–P5 roadmap live in `DESIGN.md`; keep it in sync with
  structural changes to `darky-render`.
- Terminal output is untrusted input: new escape-sequence handling needs a fuzz/regression test.
- Before touching the emulator, renderer, panes or protocols, read `docs/DARKY-SKILL.md`
  (architecture contract, coordinate model, bug catalog and done checklist).
