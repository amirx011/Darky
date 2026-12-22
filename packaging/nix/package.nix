{ lib
, rustPlatform
, pkg-config
, makeWrapper
, wayland
, libxkbcommon
, xorg
, vulkan-loader
, libGL
, libEGL
, fontconfig
, freetype
, hicolor-icon-theme
}:

let
  runtimeLibs = [
    wayland
    libxkbcommon
    xorg.libX11
    xorg.libXcursor
    xorg.libXi
    xorg.libXrandr
    xorg.libxcb
    vulkan-loader
    libGL
    libEGL
    fontconfig
    freetype
  ];
in
rustPlatform.buildRustPackage rec {
  pname = "darky";
  version = "0.4.3";

  src = ../..;

  cargoLock = {
    lockFile = ../../Cargo.lock;
  };

  nativeBuildInputs = [ pkg-config makeWrapper ];

  buildInputs = [
    wayland
    libxkbcommon
    xorg.libX11
    xorg.libXcursor
    xorg.libXi
    xorg.libXrandr
    xorg.libxcb
    vulkan-loader
    libGL
    libEGL
    fontconfig
    freetype
    hicolor-icon-theme
  ];

  cargoBuildFlags = [ "-p" "darky" ];
  cargoTestFlags = [ "--workspace" ];

  postInstall = ''
    install -Dm644 packaging/common/dev.darky.Darky.metainfo.xml \
      "$out/share/metainfo/dev.darky.Darky.metainfo.xml"
    install -Dm644 README.md "$out/share/doc/darky/README.md"
    install -Dm644 LICENSE "$out/share/licenses/darky/LICENSE"
    install -Dm644 packaging/common/darky.desktop.in \
      "$out/share/applications/darky.desktop"
    substituteInPlace "$out/share/applications/darky.desktop" \
      --replace-fail "@EXEC@" "darky"
    for size in 32 48 128 256 512; do
      install -Dm644 "assets/icons/''${size}x''${size}.png" \
        "$out/share/icons/hicolor/''${size}x''${size}/apps/darky.png"
    done
  '';

  postFixup = ''
    wrapProgram "$out/bin/darky" \
      --prefix LD_LIBRARY_PATH : "${lib.makeLibraryPath runtimeLibs}"
  '';

  meta = {
    description = "Native GPU terminal with themes, tabs and matte glass";
    homepage = "https://github.com/amirx011/Darky";
    license = lib.licenses.gpl3Plus;
    platforms = lib.platforms.linux;
    mainProgram = "darky";
  };
}
