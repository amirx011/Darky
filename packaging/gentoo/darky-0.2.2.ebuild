# shellcheck shell=bash
# Copyright 2026 Gentoo Authors
# Distributed under the terms of the GNU General Public License v2

EAPI=8

inherit cargo

DESCRIPTION="Native GPU terminal with themes, tabs and matte glass"
HOMEPAGE="https://github.com/amirx011/Darky"
SRC_URI="https://github.com/amirx011/Darky/archive/refs/tags/v${PV}.tar.gz -> ${P}.tar.gz"
S="${WORKDIR}/Darky-${PV}"

LICENSE="MIT"
SLOT="0"
KEYWORDS="amd64 arm64 arm"
IUSE=""

RDEPEND="
	gui-libs/wayland
	x11-libs/libxkbcommon
	x11-libs/libxcb
	x11-libs/libX11
	x11-libs/libXcursor
	x11-libs/libXi
	x11-libs/libXrandr
	media-libs/vulkan-loader
	media-libs/mesa
	media-libs/fontconfig
	media-libs/freetype
	x11-themes/hicolor-icon-theme
"
DEPEND="${RDEPEND}"
BDEPEND="virtual/pkgconfig"

src_compile() {
	cargo_src_compile -p darky
}

src_install() {
	dobin "$(cargo_target_dir)/darky"
	dodoc README.md
	insinto "/usr/share/licenses/${PN}"
	doins LICENSE
	insinto /usr/share/metainfo
	doins packaging/common/dev.darky.Darky.metainfo.xml
	insinto /usr/share/applications
	sed 's|@EXEC@|/usr/bin/darky|g' packaging/common/darky.desktop.in > darky.desktop
	doins darky.desktop
	local size
	for size in 32 48 128 256 512; do
		insinto "/usr/share/icons/hicolor/${size}x${size}/apps"
		newins "assets/icons/${size}x${size}.png" darky.png
	done
}
