%global debug_package %{nil}

Name:           darky
Version:        @VERSION@
Release:        1
Summary:        A focused terminal with themes, tabs and matte glass
License:        MIT
URL:            https://github.com/amirx011/Darky
Source0:        %{name}-%{version}.tar.gz

BuildArch:      x86_64

%if 0%{?suse_version}
Requires:       libwebkit2gtk-4_1-0
Requires:       libgtk-3-0
Requires:       libsoup-3_0-0
Requires:       librsvg-2-2
%else
Requires:       webkit2gtk4.1
Requires:       gtk3
Requires:       libsoup3
Requires:       librsvg2
%endif
Recommends:     jetbrains-mono-fonts
%if 0%{?suse_version}
Recommends:     jetbrains-mono-fonts
%endif

%description
Darky is a native Linux terminal built with Tauri, Rust and xterm.js.
It ships eight hand-tuned colour themes, three surface presets, tabs that
follow the shell's working directory, configurable typography and a clean
interface that is English by default and becomes right-to-left Persian when
the system locale is Persian.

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
