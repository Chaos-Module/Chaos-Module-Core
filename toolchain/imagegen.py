#!/usr/bin/env python3
"""Design PNG -> LVGL v9 image bin encoder for Chaos (Apache-2.0).

Format facts used here were recovered from the target firmware and from image
assets that ship with it.  The encoder itself is an independent implementation.

LVGL v9 bin layout:

    offset 0   12 bytes  lv_image_header_t
                  0  magic    = 0x19 (LVGL image header magic)
                  1  cf       = colour format code (0x0A = I8)
                  2  flags    = u16, bit 0x0008 = RLE compressed
                  4  w        = u16
                  6  h        = u16
                  8  stride   = u16
                 10  reserved = u16
    offset 12  when compressed: 12 more bytes
                  12 method = u32 (1 = RLE)
                  16 csize  = u32 compressed stream length
                  20 dsize  = u32 decompressed payload length
    then       payload (or compressed stream)

I8 payload = 1024-byte palette (4 bytes per entry, B G R A) + w*h index bytes.

The design frames use fewer than 256 distinct colours, so the palette is built
from the exact colour set: the encode is lossless and the device renders the
same pixels the designer exported.
"""

from __future__ import annotations

import struct
from pathlib import Path

LVGL_MAGIC = 0x19
CF_I8 = 0x0A
FLAG_COMPRESSED = 0x0008
METHOD_RLE = 1
MAX_COLORS = 256


class ImageGenError(Exception):
    pass


def rle_encode(data: bytes) -> bytes:
    """Byte-level LVGL RLE.

    Control byte: high bit set -> literal run of (n & 0x7F) bytes follows.
    High bit clear -> single byte repeated (n & 0x7F) times.
    A repeat count below 3 costs more than it saves, so short runs stay literal.
    """
    out = bytearray()
    literal = bytearray()
    i = 0
    n = len(data)

    def flush_literal() -> None:
        while literal:
            take = literal[:127]
            del literal[:127]
            out.append(0x80 | len(take))
            out.extend(take)

    while i < n:
        j = i
        while j < n and data[j] == data[i] and j - i < 127:
            j += 1
        run = j - i
        if run >= 3:
            flush_literal()
            out.append(run)
            out.append(data[i])
            i = j
        else:
            literal.extend(data[i:j])
            i = j
            if len(literal) >= 127:
                flush_literal()
    flush_literal()
    return bytes(out)


def rle_decode(data: bytes) -> bytes:
    out = bytearray()
    pos = 0
    n = len(data)
    while pos < n:
        c = data[pos]
        pos += 1
        cnt = c & 0x7F
        if cnt == 0:
            continue
        if c & 0x80:
            if pos + cnt > n:
                raise ImageGenError(f"literal run overruns stream at {pos - 1}")
            out.extend(data[pos:pos + cnt])
            pos += cnt
        else:
            if pos >= n:
                raise ImageGenError(f"repeat run overruns stream at {pos - 1}")
            out.extend(bytes((data[pos],)) * cnt)
            pos += 1
    return bytes(out)


def load_rgba(png_path: Path) -> tuple[bytes, int, int]:
    try:
        from PIL import Image
    except ImportError as exc:  # pragma: no cover - host tooling check
        raise ImageGenError("Pillow is required: python3 -m pip install pillow") from exc
    im = Image.open(png_path).convert("RGBA")
    return im.tobytes(), im.width, im.height


def fill_rect_clipped(rgba: bytearray, width: int, height: int,
                      x: int, y: int, rw: int, rh: int,
                      color: tuple[int, int, int, int],
                      clip: dict) -> int:
    """Fill a rectangle, but only where it falls inside a rounded card.

    Threshold-based erasing cannot separate two things that live in the same
    brightness range: the card's corner falloff (0..38 on #262626) and the
    anti-aliased edge of white text (38..78). Erase leaves the text's grey
    fringe; flat-fill without clipping squares off the corners.

    So the fill is restricted to the card's own rounded silhouette: inside the
    card it paints flat, outside the corner radius it does nothing.
    """
    cx, cy, cw, ch, radius = clip["x"], clip["y"], clip["w"], clip["h"], clip.get("radius", 0)
    x0, y0 = max(0, x), max(0, y)
    x1, y1 = min(width, x + rw), min(height, y + rh)
    r = float(radius)
    changed = 0
    for yy in range(y0, y1):
        for xx in range(x0, x1):
            # Nearest corner circle centre.
            nx = min(max(xx, cx + r), cx + cw - r)
            ny = min(max(yy, cy + r), cy + ch - r)
            dx = xx - nx
            dy = yy - ny
            if dx * dx + dy * dy > r * r:
                continue  # outside the rounded card
            i = (yy * width + xx) * 4
            rgba[i] = color[0]
            rgba[i + 1] = color[1]
            rgba[i + 2] = color[2]
            rgba[i + 3] = color[3]
            changed += 1
    return changed


def fill_rect(rgba: bytearray, width: int, height: int,
              x: int, y: int, rw: int, rh: int, color: tuple[int, int, int, int]) -> None:
    """Overwrite a rectangle with a flat colour.

    Only used where the target area is known to be entirely inside a flat
    surface. Prefer `erase_region` for text: a hard rectangle eats the rounded
    corners that the design frame has.
    """
    x0, y0 = max(0, x), max(0, y)
    x1, y1 = min(width, x + rw), min(height, y + rh)
    if x0 >= x1 or y0 >= y1:
        return
    row = bytes(color) * (x1 - x0)
    for yy in range(y0, y1):
        base = (yy * width + x0) * 4
        rgba[base:base + len(row)] = row


def erase_region(rgba: bytearray, width: int, height: int,
                 x: int, y: int, rw: int, rh: int,
                 bg: tuple[int, int, int, int],
                 threshold: int = 40, keep_below: int = 12) -> int:
    """Erase drawn text to the surface colour, leaving the surface itself alone.

    A flat rectangle is wrong here: the design's cards have rounded corners, and
    painting the full rectangle turns the corner's dark falloff into card
    colour — the "square corner" artefact. So instead:

      * pixels darker than `keep_below` are treated as page background and kept
        (that is what the corner falloff is made of);
      * pixels already close to `bg` are kept;
      * everything else inside the rect is text and gets flattened to `bg`.

    Returns the number of pixels changed.
    """
    x0, y0 = max(0, x), max(0, y)
    x1, y1 = min(width, x + rw), min(height, y + rh)
    changed = 0
    br, bgc, bb, ba = bg
    for yy in range(y0, y1):
        base = yy * width
        for xx in range(x0, x1):
            i = (base + xx) * 4
            r, g, b, a = rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]
            if r < keep_below and g < keep_below and b < keep_below and a > 200:
                continue  # page background / corner falloff
            delta = max(abs(r - br), abs(g - bgc), abs(b - bb))
            if delta <= threshold:
                continue  # already the surface colour
            rgba[i] = br
            rgba[i + 1] = bgc
            rgba[i + 2] = bb
            rgba[i + 3] = ba
            changed += 1
    return changed


def encode_i8(rgba: bytes, width: int, height: int, compress: bool = True) -> tuple[bytes, dict]:
    """RGBA -> LVGL v9 I8 bin. Raises when the frame needs more than 256 colours."""
    if len(rgba) != width * height * 4:
        raise ImageGenError(f"rgba length {len(rgba)} != {width}x{height}x4")

    palette: dict[tuple[int, int, int, int], int] = {}
    order: list[tuple[int, int, int, int]] = []
    index = bytearray(width * height)
    for i in range(width * height):
        px = rgba[i * 4:i * 4 + 4]
        key = (px[0], px[1], px[2], px[3])
        slot = palette.get(key)
        if slot is None:
            if len(order) >= MAX_COLORS:
                raise ImageGenError(
                    f"{width}x{height} frame needs more than {MAX_COLORS} colours; "
                    "reduce the palette before encoding"
                )
            slot = len(order)
            palette[key] = slot
            order.append(key)
        index[i] = slot

    pal = bytearray()
    for r, g, b, a in order:
        pal += bytes((b, g, r, a))
    pal += b"\x00" * (1024 - len(pal))

    payload = bytes(pal) + bytes(index)
    stride = width

    head = struct.pack("<BBHHHHH", LVGL_MAGIC, CF_I8,
                       FLAG_COMPRESSED if compress else 0,
                       width, height, stride, 0)
    if compress:
        stream = rle_encode(payload)
        head += struct.pack("<III", METHOD_RLE, len(stream), len(payload))
        blob = head + stream
    else:
        stream = payload
        blob = head + payload

    stats = {
        "width": width,
        "height": height,
        "colors": len(order),
        "raw_payload": len(payload),
        "stream": len(stream),
        "compressed": compress,
        "ratio": round(len(payload) / len(stream), 2) if stream else 0.0,
    }
    return blob, stats


def encode_lvgl8(rgba: bytes, width: int, height: int) -> bytes:
    """N67 native file image: cf5/11-bit dimensions and BGRA8888 pixels."""
    if not 0 < width < 2048 or not 0 < height < 2048 or len(rgba) != width * height * 4:
        raise ImageGenError("invalid LVGL8 image dimensions or pixels")
    bgra = bytearray(rgba)
    bgra[0::4], bgra[2::4] = rgba[2::4], rgba[0::4]
    return struct.pack("<I", 5 | width << 10 | height << 21) + bgra


def decode_lvgl8(blob: bytes) -> tuple[bytes, int, int]:
    if blob and blob[0] in (7, 8, 9, 10):
        return decode_indexed_lvgl8(blob)
    if len(blob) < 4:
        raise ImageGenError("LVGL8 image too short")
    word, = struct.unpack_from("<I", blob)
    width, height = word >> 10 & 2047, word >> 21 & 2047
    if word & 1023 != 5 or not width or not height or len(blob) != 4 + width * height * 4:
        raise ImageGenError("invalid native LVGL8 cf5 image")
    rgba = bytearray(blob[4:])
    rgba[0::4], rgba[2::4] = blob[6::4], blob[4::4]
    return bytes(rgba), width, height


def compact_lvgl8(blob: bytes) -> bytes:
    """Choose the smallest lossless N67 file format; never quantize colours."""
    if not blob or blob[0] != 5:
        raise ImageGenError("expected native CF5 input")
    _, width, height = decode_lvgl8(blob)
    palette = {}
    indices = bytearray()
    for pos in range(4, len(blob), 4):
        slot = palette.setdefault(blob[pos:pos+4], len(palette))
        if slot >= 256:
            return blob
        indices.append(slot)
    bits = next(b for b in (1, 2, 4, 8) if len(palette) <= 1 << b)
    stride = (width * bits + 7) // 8
    if 4 + (4 << bits) + stride * height >= len(blob):
        return blob
    # BGRA entries; rows start on byte boundaries, most significant pixel first.
    cf = {1: 7, 2: 8, 4: 9, 8: 10}[bits]
    header = struct.pack("<I", cf | width << 10 | height << 21)
    table = b"".join(palette).ljust(4 << bits, b"\0")
    if bits == 8:
        return header + table + indices
    packed = bytearray(stride * height)
    for n, slot in enumerate(indices):
        y, x = divmod(n, width)
        offset, bit = divmod(x * bits, 8)
        packed[y * stride + offset] |= slot << (8 - bits - bit)
    return header + table + packed


def decode_indexed_lvgl8(blob: bytes) -> tuple[bytes, int, int]:
    """Reference decoder for N67 CF7..10, including odd-width row padding."""
    if len(blob) < 4:
        raise ImageGenError("truncated indexed LVGL8 header")
    word, = struct.unpack_from("<I", blob)
    width, height = (word >> 10) & 2047, word >> 21
    cf = word & 1023
    if cf not in (7, 8, 9, 10) or not width or not height:
        raise ImageGenError("invalid indexed LVGL8 header")
    bits = 1 << (cf - 7)
    stride = (width * bits + 7) // 8
    start = 4 + (4 << bits)
    if len(blob) != start + stride * height:
        raise ImageGenError("invalid indexed LVGL8 size")
    colors = [bytes((blob[i+2], blob[i+1], blob[i], blob[i+3]))
              for i in range(4, start, 4)]
    pixels = bytearray()
    for i in range(start, len(blob), stride):
        for x in range(width):
            v = blob[i + x * bits // 8] >> (8 - bits - x * bits % 8)
            pixels.extend(colors[v & ((1 << bits) - 1)])
    return bytes(pixels), width, height


def decode_for_verify(blob: bytes) -> tuple[bytes, int, int]:
    """Decode an encoded bin back to RGBA so the builder can prove round-trip equality."""
    if blob and blob[0] in (5, 7, 8, 9, 10):
        return decode_lvgl8(blob)
    if len(blob) < 12:
        raise ImageGenError("bin too short")
    magic, cf, flags, w, h, stride, _resv = struct.unpack_from("<BBHHHHH", blob, 0)
    if magic == LVGL_MAGIC and cf == 0x10 and flags == 0:
        payload=blob[12:]
        if not w or not h or stride != w * 4 or len(payload) < stride * h:
            raise ImageGenError("invalid ARGB8888 source image")
        rgba=bytearray(payload[:stride*h])
        rgba[0::4],rgba[2::4]=payload[2:stride*h:4],payload[0:stride*h:4]
        return bytes(rgba),w,h
    if magic != LVGL_MAGIC or cf != CF_I8:
        raise ImageGenError(f"unexpected header magic=0x{magic:02X} cf=0x{cf:02X}")
    if flags & FLAG_COMPRESSED:
        method, csize, dsize = struct.unpack_from("<III", blob, 12)
        if method != METHOD_RLE:
            raise ImageGenError(f"unsupported method {method}")
        payload = rle_decode(blob[24:24 + csize])
        if len(payload) != dsize:
            raise ImageGenError(f"decompressed {len(payload)} != dsize {dsize}")
    else:
        payload = blob[12:]
    pal = payload[:1024]
    idx = payload[1024:1024 + w * h]
    if len(idx) != w * h:
        raise ImageGenError("index plane short")

    rgba = bytearray(w * h * 4)
    for i, s in enumerate(idx):
        b, g, r, a = pal[s * 4:s * 4 + 4]
        rgba[i * 4:i * 4 + 4] = bytes((r, g, b, a))
    return bytes(rgba), w, h


def encode_png(png_path: Path, out_path: Path, *, clears: list[dict] | None = None,
               compress: bool = True, verify: bool = True) -> dict:
    """Convert one design PNG into a device image bin.

    clears: text regions to flatten before encoding, each
            {"x":..,"y":..,"w":..,"h":..,"color":[r,g,b,a]}
            Flattening keeps the surface colour and page background, so rounded
            corners survive (see erase_region).
    """
    rgba, w, h = load_rgba(png_path)
    buf = bytearray(rgba)
    erased = 0
    for rect in clears or ():
        color = tuple(rect.get("color", (0, 0, 0, 255)))
        if rect.get("clip"):
            erased += fill_rect_clipped(buf, w, h, rect["x"], rect["y"],
                                        rect["w"], rect["h"], color, rect["clip"])
        elif rect.get("mode") == "fill":
            # No rounded edge inside this rect, so a flat fill is both simpler
            # and cleaner: threshold-based erasing leaves the faintest
            # anti-aliasing on a pure-black background.
            fill_rect(buf, w, h, rect["x"], rect["y"], rect["w"], rect["h"], color)
            erased += rect["w"] * rect["h"]
        else:
            erased += erase_region(buf, w, h, rect["x"], rect["y"],
                                   rect["w"], rect["h"], color)
    blob, stats = encode_i8(bytes(buf), w, h, compress=compress)

    if verify:
        back, bw, bh = decode_for_verify(blob)
        if (bw, bh) != (w, h) or back != bytes(buf):
            raise ImageGenError(f"round-trip mismatch for {png_path.name}")

    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_bytes(blob)
    stats["png"] = str(png_path)
    stats["out"] = str(out_path)
    stats["bytes"] = len(blob)
    stats["erased_px"] = erased
    return stats
