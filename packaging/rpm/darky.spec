%global debug_package %{nil}

Name:           darky
Version:        @VERSION@
Release:        1
Summary:        Native GPU terminal with themes, tabs and matte glass
License:        MIT
URL:            https://github.com/amirx011/Darky
Source0:        %{name}-%{version}.tar.gz

%if 0%{?suse_version}
Requires:       libwayland-client0
Requires:       libwayland-egl1
Requires:       libxkbcommon0
Requires:       libxkbcommon-x11-0
Requires:       libxcb1
Requires:       libX11-6
Requires:       libXcursor1
Requires:       libXi6
Requires:       libXrandr2
Requires:       libvulkan1
Requires:       libEGL1
Requires:       libGL1
Requires:       fontconfig
Requires:       freetype2
%else
Requires:       (wayland or libwayland-client)
Requires:       libxkbcommon
Requires:       libxkbcommon-x11
Requires:       libxcb
Requires:       libX11
Requires:       libXcursor
Requires:       libXi
Requires:       libXrandr
Requires:       vulkan-loader
Requires:       mesa-libEGL
Requires:       mesa-libGL
Requires:       fontconfig
Requires:       freetype
%endif
Recommends:     jetbrains-mono-fonts
%if 0%{?suse_version}
Recommends:     jetbrains-mono-fonts
Recommends:     wl-clipboard
%else
Recommends:     wl-clipboard
%endif

%description
Darky is a native Linux terminal emulator written in Rust with a custom
wgpu/winit GPU text renderer, a Kitty-parity VT emulator and no WebKit or
browser dependency. It ships twelve hand-tuned colour palettes across six
colour families with Light, Dark and Follow system appearance modes, three
surface presets, tabs that follow the shell's working directory, configurable
typography and a clean interface that is English by default and becomes
right-to-left Persian when the system locale is Persian.

%prep
%setup -q

%build
# The release archive already contains the compiled binary and desktop assets.

%install
rm -rf %{buildroot}
mkdir -p %{buildroot}
cp -a usr %{buildroot}/

%files
%defattr(-,root,root,-)
/usr/bin/darky
/usr/share/applications/darky.desktop
/usr/share/icons/hicolor/32x32/apps/darky.png
/usr/share/icons/hicolor/48x48/apps/darky.png
/usr/share/icons/hicolor/128x128/apps/darky.png
/usr/share/icons/hicolor/256x256/apps/darky.png
/usr/share/icons/hicolor/512x512/apps/darky.png
/usr/share/metainfo/dev.darky.Darky.metainfo.xml
%license /usr/share/licenses/darky/LICENSE
%doc /usr/share/doc/darky/README.md

%changelog
* Tue Dec 15 2026 amirx011 <amirx011@users.noreply.github.com> - @VERSION@-1
- Darky @VERSION@
