# Darky 0.4.0 — Debian Android userland

Darky's Android port now boots a bundled **Debian 13 (trixie)** minimal root
filesystem through proot. The APK carries a pinned proot/libtalloc runtime
and a static native `darky` guest helper. `apt` installs shells and packages
from official Debian repositories, Starship comes from its pinned official
release, tabs track working directories with injected OSC 7 integration for
bash, zsh and fish, and guest paths follow the Debian filesystem layout.

The previous Android userland and its packaging, scripts, environment
variables, paths and assets have been removed. The Linux desktop application,
its behaviour and all 20 Linux release packages for `x86_64` and `aarch64`
are unchanged.

## Release assets

- **Android APKs:** `darky-android-0.4.0-arm64-v8a.apk` and
  `darky-android-0.4.0-x86_64.apk`
- **Linux packages:** `x86_64` and `aarch64` builds for deb, rpm, Arch,
  Alpine, Void, Gentoo, Solus, Nix, AppImage and portable tarball
- `SHA256SUMS` for every asset

## Migration and repository rewrite

The repository history was rewritten for this release to remove the previous
Android userland's commits. Existing clones and forks must re-clone or reset
to the rewritten `main` before pulling; for example:

```bash
git fetch origin
git reset --hard origin/main
```

Old `v0.3.0`, `v0.3.1` and `v0.3.2` tags and releases are retired; update
pinned checkouts and automation to `v0.4.0`. Replacing an installed older
Android build with the published APK may require uninstalling it first if the
signing key changed.
