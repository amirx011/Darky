#!/usr/bin/env python3
"""Rasterize assets/icon.svg into the packaged hicolor PNG icon sizes and
assets/mark-glyph.svg into the transparent titlebar logo.

Requires PySide6 (QtSvg). Run from anywhere:

    python3 scripts/gen-icons.py
"""

from pathlib import Path
import os
import shutil
import sys

os.environ.setdefault("QT_QPA_PLATFORM", "offscreen")

from PySide6.QtCore import QRectF, Qt  # noqa: E402
from PySide6.QtGui import QGuiApplication, QImage, QPainter  # noqa: E402
from PySide6.QtSvg import QSvgRenderer  # noqa: E402

ROOT = Path(__file__).resolve().parent.parent
SIZES = (16, 32, 48, 64, 128, 256, 512)
MARK_SIZE = 128


def rasterize(renderer, size: int, target: Path) -> bool:
    image = QImage(size, size, QImage.Format_ARGB32)
    image.fill(Qt.transparent)
    painter = QPainter(image)
    painter.setRenderHint(QPainter.Antialiasing, True)
    renderer.render(painter, QRectF(0, 0, size, size))
    painter.end()
    if not image.save(str(target), "PNG"):
        print(f"could not write {target}", file=sys.stderr)
        return False
    print(f"wrote {target.relative_to(ROOT)}")
    return True


def main() -> int:
    source = ROOT / "assets" / "icon.svg"
    if not source.is_file():
        print(f"missing {source}", file=sys.stderr)
        return 1
    out_dir = ROOT / "assets" / "icons"
    out_dir.mkdir(parents=True, exist_ok=True)
    _app = QGuiApplication.instance() or QGuiApplication(sys.argv[:1])
    renderer = QSvgRenderer(str(source))
    if not renderer.isValid():
        print(f"could not parse {source}", file=sys.stderr)
        return 1
    for size in SIZES:
        if not rasterize(renderer, size, out_dir / f"{size}x{size}.png"):
            return 1
    shutil.copyfile(out_dir / "512x512.png", out_dir / "icon-512.png")
    print("wrote assets/icons/icon-512.png")
    mark_source = ROOT / "assets" / "mark-glyph.svg"
    if not mark_source.is_file():
        print(f"missing {mark_source}", file=sys.stderr)
        return 1
    mark_renderer = QSvgRenderer(str(mark_source))
    if not mark_renderer.isValid():
        print(f"could not parse {mark_source}", file=sys.stderr)
        return 1
    if not rasterize(mark_renderer, MARK_SIZE, out_dir / "mark.png"):
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
