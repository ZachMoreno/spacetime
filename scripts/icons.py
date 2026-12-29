#!/usr/bin/env python3
"""Draw every app icon from the logo mark.

Needs rsvg-convert, ImageMagick and the Tauri CLI (npm ci in src-ui). Lines get
heavier as icons get smaller, so the rings stay visible.
"""
import subprocess
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
ICONS = ROOT / "crates/spacetime-app/icons"
RES = ROOT / "crates/spacetime-app/gen/android/app/src/main/res"
TOP, BOTTOM, INK = "#2b3a45", "#11181d", "#ffffff"

# Traced from docs/assets/spacetime-wordmark-*.png: center and radius of each
# ring, within a mark 399 across centered on (205.5, 206).
RINGS = [(205.5, 206, 195.5), (229.5, 206, 171.5), (257.1, 209.5, 144)]
MIDDLE, ACROSS, LINE = (205.5, 206), 399, 7


def rings(size, share, line):
    """Rings filling `share` of a square: (x, y, radius) each, and line width."""
    scale = size * share / ACROSS
    at = lambda v, m: size / 2 + (v - m) * scale
    # Heavier lines grow inwards, so the mark's outline stays put.
    inset = (line - LINE) / 2
    found = [(at(x, MIDDLE[0]), at(y, MIDDLE[1]), (r - inset) * scale) for x, y, r in RINGS]
    return found, line * scale


def svg(px, shape="rounded", share=None, margin=0.0):
    line, default = next(v for least, v in [(128, (11, 0.64)), (64, (15, 0.66)), (40, (20, 0.70)), (0, (26, 0.74))] if px >= least)
    body = 1024 * (1 - 2 * margin)
    circles, width = rings(1024, (share or default) * (1 - 2 * margin), line)
    radius = body / 2 if shape == "circle" else body * 0.2265
    marks = "".join(f'<circle cx="{x:.2f}" cy="{y:.2f}" r="{r:.2f}"/>' for x, y, r in circles)
    edge = 1024 * margin
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="{px}" height="{px}">'
        f'<linearGradient id="g" x1="0" y1="0" x2="0.35" y2="1"><stop stop-color="{TOP}"/><stop offset="1" stop-color="{BOTTOM}"/></linearGradient>'
        f'<rect x="{edge:g}" y="{edge:g}" width="{body:g}" height="{body:g}" rx="{radius:g}" fill="url(#g)"/>'
        f'<g fill="none" stroke="{INK}" stroke-width="{width:.2f}">{marks}</g></svg>\n'
    )


def png(path, px, **how):
    subprocess.run(["rsvg-convert", "-o", path], input=svg(px, **how).encode(), check=True)


def vector(name, dp, share, line):
    circles, width = rings(dp, share, line)
    paths = "".join(
        f'\n    <path\n        android:pathData="M{x - r:.3f},{y:.3f}a{r:.3f},{r:.3f} 0,1 0,{2 * r:.3f} 0a{r:.3f},{r:.3f} 0,1 0,{-2 * r:.3f} 0"'
        f'\n        android:strokeWidth="{width:.3f}"\n        android:strokeColor="{INK}" />'
        for x, y, r in circles
    )
    (RES / f"drawable/{name}.xml").write_text(
        '<?xml version="1.0" encoding="utf-8"?>\n<vector xmlns:android="http://schemas.android.com/apk/res/android"\n'
        f'    android:width="{dp}dp"\n    android:height="{dp}dp"\n    android:viewportWidth="{dp}"\n    android:viewportHeight="{dp}">{paths}\n</vector>\n'
    )


for name, px in [("32x32", 32), ("64x64", 64), ("128x128", 128), ("128x128@2x", 256), ("icon", 512), ("StoreLogo", 50)]:
    png(ICONS / f"{name}.png", px)
for px in [30, 44, 71, 89, 107, 142, 150, 284, 310]:
    png(ICONS / f"Square{px}x{px}Logo.png", px)
(ROOT / "docs/assets/spacetime-icon.svg").write_text(svg(1024))
(ROOT / "src-ui/public/favicon.svg").write_text(svg(32))

with tempfile.TemporaryDirectory() as tmp:
    tmp = Path(tmp)
    sizes = [16, 24, 32, 48, 64, 256]
    for px in sizes:
        png(tmp / f"{px}.png", px)
    subprocess.run(["magick", *[tmp / f"{px}.png" for px in sizes], ICONS / "icon.ico"], check=True)
    # macOS icons leave room around themselves.
    png(tmp / "mac.png", 1024, margin=0.0977)
    tauri = ROOT / "src-ui/node_modules/.bin/tauri"
    subprocess.run([tauri, "icon", tmp / "mac.png", "-o", tmp / "out"], check=True, stdout=subprocess.DEVNULL, cwd=ROOT / "crates/spacetime-app")
    (ICONS / "icon.icns").write_bytes((tmp / "out/icon.icns").read_bytes())

# Android masks the icon itself and shows the middle 72 of 108.
vector("ic_launcher_foreground", 108, 0.41, 13)
vector("ic_notification", 24, 0.92, 30)
for density, px in [("m", 48), ("h", 72), ("xh", 96), ("xxh", 144), ("xxxh", 192)]:
    png(RES / f"mipmap-{density}dpi/ic_launcher.png", px)
    png(RES / f"mipmap-{density}dpi/ic_launcher_round.png", px, shape="circle", share=0.6)
