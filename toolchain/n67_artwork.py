# SPDX-License-Identifier: Apache-2.0
"""N67 release artwork: exact native solid fills and lossless LVGL8 slices."""
from pathlib import Path

from toolchain.imagegen import compact_lvgl8, decode_for_verify, decode_lvgl8, encode_lvgl8

PAGES = ("main", "incompatible", "settings", "log", "reset")
WIDTH = 336
BLACK = b"\0\0\0\xff"
CARD, BLUE, RED = 0x262626, 0x2478F5, 0xF52427


def on_black(blob: bytes, name: str) -> bytes:
    rgba, width, height = decode_lvgl8(blob)
    if (width, height) != (WIDTH, 433 if name == "settings" else 480):
        raise ValueError("Unexpected page dimensions: " + name)
    # The only partially transparent pixels are black display corners.
    # Flatten them against make_page's opaque black background before slicing.
    result = bytearray(rgba)
    for i, a in enumerate(rgba[3::4]):
        if a != 255:
            if rgba[4*i:4*i+3] != b"\0\0\0":
                raise ValueError("Non-black translucent pixel: " + name)
            result[4*i+3] = 255
    return bytes(result)


def layout(name: str, blob: bytes, assets: dict[bytes, str]) -> list[str]:
    """Emit the measured rectangles and verify their *complete* composition."""
    source = on_black(blob, name)
    canvas = bytearray(BLACK * (len(source) // 4))
    calls = []

    def rect(x, y, w, h, color=None, *, anchor=False):
        if not (0 <= x < x+w <= WIDTH and 0 <= y < y+h <= len(source)//(4*WIDTH)):
            raise ValueError("Bad slice geometry: " + name)
        pixels = bytearray()
        for row in range(y, y+h):
            start = (row * WIDTH + x) * 4
            end = start + w*4
            if color is None:
                pixels.extend(source[start:end])
                canvas[start:end] = source[start:end]
            else:
                canvas[start:end] = (color.to_bytes(3, "big") + b"\xff") * w
        if color is None:
            body = compact_lvgl8(encode_lvgl8(bytes(pixels), w, h))
            if decode_for_verify(body) != (bytes(pixels), w, h):
                raise ValueError("Slice did not round trip: " + name)
            filename = f"ui_{name}.bin" if anchor else f"ui_{len(assets):02d}.bin"
            filename = assets.setdefault(body, filename)
            calls.append(f'    layer({x}, {y}, "{filename}")')
        else:
            calls.append(f"    layer({x}, {y}, 0x{color:06X}, {w}, {h})")

    def band(y, h, color=CARD, *, anchor=False):
        # Cover the flat center. Opaque edge strips preserve the exact curves,
        # including the asymmetric final scan line of the two home cards.
        rect(6, y, 324, h, color)
        if h <= 74:
            rect(6, y, 36, h, anchor=anchor)
            rect(294, y, 36, h)
        else:
            for x in (6, 294):
                rect(x, y, 36, 36)
                rect(x, y+h-37, 36, 37)

    # Bounds measured on the five native exports after removing the autostart
    # row. Labels, hit targets, animation and destructive consent stay in Lua.
    if name in ("main", "incompatible"):
        rect(79, 40, 185, 31)
        band(84, 113)
        rect(28, 103, 124, 31)
        band(204, 113)
        rect(27, 223, 286, 31)
        band(324, 70, BLUE if name == "main" else RED, anchor=True)
        band(402, 70)
        rect(35, 421, 266, 31)
    elif name == "settings":
        rect(109, 40, 125, 31, anchor=True)
        band(89, 74)
        rect(27, 110, 158, 31)
        band(175, 74)
        rect(27, 196, 189, 31)
        band(263, 70, RED)
        rect(105, 283, 126, 30)
        band(345, 70)
        rect(105, 364, 126, 30)
    elif name == "log":
        rect(109, 40, 125, 30, anchor=True)
        band(86, 293)
        band(399, 70)
        rect(119, 421, 99, 26)
    elif name == "reset":
        rect(0, 0, 79, 79, anchor=True)
        rect(257, 0, 79, 79)
        rect(109, 35, 118, 44)
        rect(104, 146, 128, 128)
        rect(49, 305, 223, 29)
        rect(21, 345, 294, 29)
        rect(0, 430, 50, 50)
        rect(286, 430, 50, 50)
    else:
        raise ValueError("Unknown page: " + name)
    if canvas != source:
        pos = next(i for i, (a, b) in enumerate(zip(canvas, source)) if a != b) // 4
        raise ValueError(f"{name}: composition differs at {pos % WIDTH},{pos // WIDTH}")
    return calls


def compose(pages: dict[str, bytes]) -> tuple[dict[str, str], list[tuple[str, bytes]]]:
    """Only substitute the two static image blocks. Retain all dynamic controls."""
    if set(pages) != {f"loader_{key}.bin" for key in PAGES}:
        raise ValueError("Unexpected N67 installer page set")
    layers = {}
    lines = []
    for index, key in enumerate(PAGES):
        name = f"loader_{key}.bin"
        lines.append(f'  {"elseif" if index else "if"} image_name == "{name}" then')
        lines.extend(layout(key, pages[name], layers))
    lines.extend(['  else', '    error("unknown N67 page")', '  end'])
    if len(set(layers.values())) != len(layers):
        raise ValueError("N67 slice filename collision")
    template = (Path(__file__).resolve().parents[1] / "loader/watchface/n67_slices.lua").read_text("utf-8")
    marker = "  -- @N67_LAYERS@"
    if template.count(marker) != 1:
        raise ValueError("Invalid N67 layer template")
    draw = template.replace(marker, "\n".join(lines))

    return {"PAGE": draw, "SETTINGS": '    settings = make_page(root, "loader_settings.bin", OFF_Y)\n'}, [
        (name, body) for body, name in layers.items()
    ]
