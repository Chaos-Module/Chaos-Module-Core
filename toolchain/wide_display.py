"""Reflow the 336px design exports without resampling text, icons or corners."""
from toolchain.imagegen import decode_for_verify, encode_i8


def reflow(name, raw):
    if name not in {"loader_main.bin", "loader_incompatible.bin", "loader_log.bin",
                    "loader_settings.bin", "loader_reset.bin", "home_header.bin",
                    "scrolling_header.bin"}:
        return raw
    pixels, w, h = decode_for_verify(raw)
    height = {"home_header.bin": 80, "scrolling_header.bin": 102,
              "loader_settings.bin": 433}.get(name, 480)
    if (w, h) != (336, height):
        raise ValueError(f"Unexpected design size for {name}: {w}x{h}")
    rows = []
    for y in range(h):
        row = pixels[y*w*4:(y+1)*w*4]

        def extend(x, count):
            # Duplicate only the background at a seam inside a flat area.
            return row[x*4:x*4+4] * count

        if name == "scrolling_header.bin":
            line = row + extend(0, 96)
        elif name == "home_header.bin" or (name == "loader_reset.bin" and y < 80):
            # Keep both edge controls fixed and center the heading.
            line = row[:80*4] + extend(80, 48) + row[80*4:256*4] + extend(255, 48) + row[256*4:]
        elif name == "loader_reset.bin":
            # The original reset export includes a gray matte below its content.
            black = bytes((0, 0, 0, 255))
            line = black * 48 + row + black * 48 if y < 420 else black * 432
        elif (name == "loader_settings.bin" and 89 <= y < 250
              or name in ("loader_main.bin", "loader_incompatible.bin") and 84 <= y < 317):
            # The second title ends close to the right edge. Only split after
            # its last glyph. Elsewhere use a seam clear of the corner arcs.
            x = 316 if name != "loader_settings.bin" and 218 <= y < 260 else 280
            line = row[:x*4] + extend(x, 96) + row[x*4:]
        else:
            # Centered labels stay intact. Inside the text band split near the
            # edge so the long settings caption is never stretched.
            x = 24 if name in ("loader_main.bin", "loader_incompatible.bin") and 419 <= y < 457 else 48
            line = row[:x*4] + extend(x, 48) + row[x*4:(336-x)*4] + extend(335-x, 48) + row[(336-x)*4:]
        rows.append(line)
    if name == "scrolling_header.bin":
        # The watch title sits at y=47 instead of y=35. Keep the original
        # alpha at every row relative to the lettering, including the tail.
        rows[:0] = [rows[0]] * 12
    if h >= 433:
        # Keep header tap targets at the top, add room below the final row.
        rows.extend([bytes(432*4)] * (514-h))
    result = b"".join(rows)
    encoded, _ = encode_i8(result, 432, len(rows))
    if decode_for_verify(encoded) != (result, 432, len(rows)):
        raise ValueError(f"Image round trip failed for {name}")
    return encoded
