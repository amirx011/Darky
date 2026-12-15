# Darky AppImage

The AppImage is assembled by `packaging/build-packages.sh` (format `appimage`).
The script creates a `Darky.AppDir` containing:

- `AppRun` — launches `usr/bin/darky`
- `darky.desktop` and `darky.png` / `.DirIcon` — launcher metadata and icon
- `usr/bin/darky` — the native Rust release binary (custom wgpu renderer)
- `usr/share/...` — icons, desktop entry, AppStream metadata, licence and README

When `appimagetool` is not on `PATH` (or `$APPIMAGETOOL` is unset), the script
downloads the continuous `appimagetool-x86_64.AppImage` once into
`packaging/out/.tools`, extracts it and runs it with `--no-appstream` and
`ARCH=x86_64`. The resulting file is `packaging/out/Darky-<version>-x86_64.AppImage`.

The AppImage expects the system graphics and font stack (Wayland/X11 client
libraries, libxkbcommon, Vulkan or Mesa OpenGL/EGL, fontconfig/freetype and
the C runtime), matching the `.deb` and `.rpm` packages. It does not need
WebKitGTK, GTK, Node.js or npm.
