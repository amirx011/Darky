# Darky AppImage

The AppImage is assembled by `packaging/build-packages.sh` (format `appimage`)
for `x86_64`, `aarch64` and `armv7l` (`armhf` AppImage naming). The script
creates a `Darky.AppDir` containing:

- `AppRun` — launches `usr/bin/darky`
- `darky.desktop` and `darky.png` / `.DirIcon` — launcher metadata and icon
- `usr/bin/darky` — the native Rust release binary (custom wgpu renderer)
- `usr/share/...` — icons, desktop entry, AppStream metadata, licence and README

## Tool download and hashes

When `APPIMAGETOOL` is unset and `appimagetool` is not on `PATH` for the host
architecture, the script downloads the pinned `appimagetool` 1.9.1 AppImage for
the target into `<out>/.tools`, verifies its SHA256 and extracts it before
running it with `--no-appstream` and `ARCH=<target>`:

| Target | Asset | AppImage arch | SHA256 |
| --- | --- | --- | --- |
| `x86_64` | `appimagetool-x86_64.AppImage` | `x86_64` | `ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0` |
| `aarch64` | `appimagetool-aarch64.AppImage` | `aarch64` | `f0837e7448a0c1e4e650a93bb3e85802546e60654ef287576f46c71c126a9158` |
| `armv7l` | `appimagetool-armhf.AppImage` | `armhf` | `42b61cba5495d8aaf418a5c9a015a49b85ad92efabcbd3c341f1540440e4e23d` |

URLs are
`https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-<arch>.AppImage`.
`APPIMAGETOOL_URL` and `APPIMAGETOOL_SHA256` can override the download, for
example when using an internal mirror; the checksum is still verified.

## Output names

The resulting file is
`<out>/Darky-<version>-<appimage_arch>.AppImage`:

- `Darky-<version>-x86_64.AppImage`
- `Darky-<version>-aarch64.AppImage`
- `Darky-<version>-armhf.AppImage`

## Cross-architecture builds

Building an AppImage for a non-host architecture needs qemu user-mode
emulation: `qemu-aarch64-static` or `qemu-arm-static` on x86_64 hosts (and
`qemu-x86_64-static` in the reverse direction), installed from
`qemu-user-static`. The downloaded/extracted tool and the `--appimage-extract`
step both run through qemu. If qemu is missing, the script stops with a message
naming the required binary and `qemu-user-static`.

Passing an explicit executable via `APPIMAGETOOL` skips the download/qemu path
and runs that file directly; this is how CI wrappers and local test fakes are
supplied. The builder still sets `ARCH` to the target AppImage architecture.

## Runtime expectations

The AppImage expects the system graphics and font stack (Wayland/X11 client
libraries, libxkbcommon, Vulkan or Mesa OpenGL/EGL, fontconfig/freetype and
the C runtime), matching the `.deb` and `.rpm` packages. It does not need
WebKitGTK, GTK, Node.js or npm.
