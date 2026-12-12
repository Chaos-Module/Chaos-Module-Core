#!/usr/bin/env python3
"""Chaos asset pipeline: design frames -> device image bins (Apache-2.0).

Every frame is exported from the local design source at its native size, then
the rectangles that the runtime draws dynamically (clock, numeric readouts,
progress bars, switches, log body) are flattened to the surface colour they sit
on.  The result is one image per page whose static pixels are byte-identical to
the design, plus a small set of runtime labels drawn on top.

Coordinates are the measured design coordinates; each page records them so the
Rust and Lua front ends place their labels from the same table instead of
guessing.
"""

from __future__ import annotations

from pathlib import Path

from toolchain.imagegen import ImageGenError, encode_png

CARD = (38, 38, 38, 255)
BLACK = (0, 0, 0, 255)
BLUE = (36, 120, 245, 255)
RED = (245, 36, 39, 255)

# Design canvas geometry measured from the exported frames.
HEADER_H = 80
CONTENT_H = 480 - HEADER_H
SCREEN_W, SCREEN_H = 336, 480

CLOCK = {"x": 118, "y": 2, "w": 100, "h": 36, "mode": "fill"}

LUA_PAGES = {
    "loader_main": {
        "source": "Lua加载器.png",
        "crop": None,
        "clears": [
            dict(CLOCK, color=BLACK),
            {"x": 20, "y": 145, "w": 300, "h": 52, "color": CARD, "clip": {"x": 6, "y": 84, "w": 324, "h": 112, "radius": 36}},
            {"x": 20, "y": 265, "w": 300, "h": 52, "color": CARD, "clip": {"x": 6, "y": 204, "w": 324, "h": 112, "radius": 36}},
            {"x": 20, "y": 330, "w": 296, "h": 60, "color": BLUE, "clip": {"x": 12, "y": 324, "w": 312, "h": 70, "radius": 35}},
        ],
    },
    "loader_settings": {
        "source": "Lua加载器(注入设置页面).png",
        "crop": None,
        "clears": [
            dict(CLOCK, color=BLACK),
            {"x": 230, "y": 97, "w": 84, "h": 58, "color": CARD, "clip": {"x": 6, "y": 89, "w": 324, "h": 74, "radius": 36}},
            {"x": 230, "y": 183, "w": 84, "h": 58, "color": CARD, "clip": {"x": 6, "y": 175, "w": 324, "h": 74, "radius": 36}},
        ],
    },
    "loader_log": {
        "source": "Lua加载器(注入日志).png",
        "crop": None,
        "clears": [dict(CLOCK, color=BLACK)],
    },
    "loader_autostart": {
        "source": "Lua加载器(自启动).png",
        "checked_source": "loader_autostart.png",
        "crop": None,
        "clears": [
            dict(CLOCK, color=BLACK),
            {"x": 20, "y": 143, "w": 300, "h": 56, "color": CARD, "clip": {"x": 6, "y": 85, "w": 324, "h": 112, "radius": 36}},
        ],
    },
    "loader_reset": {
        "source": "Lua清除重置.png",
        "checked_source": "loader_reset.png",
        "crop": None,
        "clears": [dict(CLOCK, color=BLACK)],
    },
    # The incompatible-device frame is a full page in its own right: same
    # layout, red action button, firmware line showing what was detected.
    "loader_incompatible": {
        "source": "Lua加载器(不兼容页面).png",
        "crop": None,
        "clears": [
            dict(CLOCK, color=BLACK),
            {"x": 20, "y": 145, "w": 300, "h": 52, "color": CARD, "clip": {"x": 6, "y": 84, "w": 324, "h": 112, "radius": 36}},
            {"x": 20, "y": 265, "w": 300, "h": 52, "color": CARD, "clip": {"x": 6, "y": 204, "w": 324, "h": 112, "radius": 36}},
            {"x": 20, "y": 330, "w": 296, "h": 60, "color": RED, "clip": {"x": 12, "y": 324, "w": 312, "h": 70, "radius": 35}},
        ],
    },
}

HOME_PAGES = {
    "home_header": {
        "source": "主页.png",
        "crop": (0, 0, SCREEN_W, HEADER_H),
        "clears": [dict(CLOCK, color=BLACK)],
    },
    "home_content": {
        "source": "主页.png",
        # Statistics bitmap only; native components extend the tools list below.
        "crop": (0, HEADER_H, SCREEN_W, SCREEN_H),
        # Clears are given in the *design frame* coordinate space; the crop
        # offset is applied when the frame is cut down to the page window.
        #
        # Runtime CardReadout components now own the progress bars. Clear the
        # design's 100%-filled samples so unavailable/partial values cannot
        # leave a misleading full white rule beneath the native bar.
        "clears": [
            {"x": 20, "y": 153, "w": 150, "h": 40, "color": CARD, "clip": {"x": 6, "y": 92, "w": 324, "h": 112, "radius": 36}},
            {"x": 20, "y": 276, "w": 200, "h": 38, "color": CARD, "clip": {"x": 6, "y": 216, "w": 324, "h": 126, "radius": 36}},
            {"x": 20, "y": 413, "w": 200, "h": 38, "color": CARD, "clip": {"x": 6, "y": 353, "w": 324, "h": 126, "radius": 36}},
            {"x": 20, "y": 318, "w": 300, "h": 16, "color": CARD, "clip": {"x": 6, "y": 216, "w": 324, "h": 126, "radius": 36}},
            {"x": 20, "y": 455, "w": 300, "h": 16, "color": CARD, "clip": {"x": 6, "y": 353, "w": 324, "h": 126, "radius": 36}},
        ],
    },
}


def protect_header_controls(rgba: bytes, width: int, height: int) -> bytes:
    """Fit the original fade below the clock, title and header controls.

    Use the exported gradient's rows, keeping the same 336x102 viewport.
    The 72px controls end at y=78. Full-height lists can pass behind them.
    """
    if (width, height) != (SCREEN_W, 102) or len(rgba) != width * height * 4:
        raise ValueError("unexpected scrolling header geometry")
    stride = width * 4
    start = HEADER_H - 16
    return b"".join(rgba[row * stride:(row + 1) * stride] for row in (
        max(0, y - start) * (height - 1) // (height - 1 - start) for y in range(height)
    ))


def transparent_home_header(rgba: bytes, width: int, height: int) -> bytes:
    """Let the fixed fade replace the black matte of the original Figma export."""
    if (width, height) != (SCREEN_W, HEADER_H) or len(rgba) != width * height * 4:
        raise ValueError("unexpected homepage header geometry")
    chrome = bytearray(rgba)
    for offset in range(0, len(chrome), 4):
        if rgba[offset:offset + 3] == b"\0\0\0":
            chrome[offset + 3] = 0
    return bytes(chrome)


def without_autostart_row(rgba: bytes, width: int, height: int) -> tuple[bytes, int, int]:
    """Remove the settings page's autostart row plus its 14px inter-row gap."""
    if (width, height) != (336, 517) or len(rgba) != width * height * 4:
        raise ValueError("unexpected loader settings geometry")
    stride = width * 4
    return rgba[:259 * stride] + rgba[343 * stride:], width, height - 84


def generate_app_icon(out: Path, size: int = 112) -> Path:
    """Draw the Chaos launcher icon.

    The launcher registry requires a non-null icon resource, and the design set
    has no icon frame yet, so this is a generated mark in the same accent blue
    the loader's primary button uses. Replace it when the design ships one.
    """
    from PIL import Image, ImageDraw

    img = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)
    d.rounded_rectangle([0, 0, size - 1, size - 1], radius=int(size * 0.23),
                        fill=(36, 120, 245, 255))
    m = int(size * 0.28)
    d.arc([m, m, size - 1 - m, size - 1 - m], start=50, end=310,
          fill=(255, 255, 255, 255), width=max(2, int(size * 0.115)))
    out.parent.mkdir(parents=True, exist_ok=True)
    img.save(out)
    return out


def _crop_copy(src: Path, crop, out: Path) -> Path:
    """Crop a design frame to its page window, keeping exact pixels."""
    from PIL import Image

    im = Image.open(src)
    if crop is not None:
        x0, y0, x1, y1 = crop
        im = im.crop((x0, y0, x1, y1))
    im.save(out)
    return out


def build_all(design_dir: Path, out_dir: Path, work_dir: Path, pages: dict) -> list[dict]:
    out_dir.mkdir(parents=True, exist_ok=True)
    work_dir.mkdir(parents=True, exist_ok=True)
    results = []
    for name, spec in pages.items():
        src = (out_dir / spec["checked_source"]) if "checked_source" in spec else design_dir / spec["source"]
        if not src.exists():
            raise ImageGenError(f"missing design frame: {src}")
        page_png = _crop_copy(src, spec["crop"], work_dir / f"{name}.png")
        # Crop offsets shift the clear rectangles with the frame.
        dx = -(spec["crop"][0]) if spec["crop"] else 0
        dy = -(spec["crop"][1]) if spec["crop"] else 0
        # Crop offsets shift the clear rectangles with the frame. Everything
        # else (colour, mode, the clip silhouette) has to survive this rebuild —
        # dropping `mode` silently downgrades a flat fill to threshold erasing,
        # and an un-shifted `clip` fills the wrong area entirely.
        clears = []
        for r in spec["clears"]:
            entry = {**r, "x": r["x"] + dx, "y": r["y"] + dy}
            if "clip" in r:
                c = r["clip"]
                entry["clip"] = {**c, "x": c["x"] + dx, "y": c["y"] + dy}
            clears.append(entry)
        stats = encode_png(page_png, out_dir / f"{name}.bin", clears=clears)
        stats["name"] = name
        results.append(stats)
    return results
