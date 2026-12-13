# SPDX-License-Identifier: Apache-2.0
# Original Chaos authors. Reused by permission, WenHuaYiYang/Chaos-Module
# b2dcd6b9315552d5becce52a2181cc322f8f9a51 tools/build_gif_icon.py and gen_chaos_icon.py
import hashlib
import struct
from pathlib import Path

from PIL import Image, ImageDraw

SIZE = 96
SS = 4
HEADER = struct.Struct("<4s4H4I32s")


def render_icon(img, size=SIZE):
    """Use the same size, circular mask and alpha for static and GIF frames."""
    img = img.convert("RGBA")
    big = size * SS
    center = big // 2
    radius = (round(size * 100 / 112) // 2) * SS

    img_big = img.resize((big, big), Image.LANCZOS)

    mask_big = Image.new("L", (big, big), 0)
    ImageDraw.Draw(mask_big).ellipse(
        [center - radius, center - radius, center + radius, center + radius],
        fill=255,
    )

    r, g, b, a = img_big.split()
    a = Image.composite(a, mask_big, mask_big)
    img_big = Image.merge("RGBA", (r, g, b, a))

    return img_big.resize((size, size), Image.LANCZOS)


def encode_icon(image):
    width, height = image.size
    return (
        bytes((0x19, 0x10, 0, 0))
        + struct.pack("<HHI", width, height, width * 4)
        + image.tobytes("raw", "BGRA")
    )


def pack(indices: bytes) -> bytes:
    """PackBits: high bit = repeat, otherwise literal; length = low bits + 1."""
    result = bytearray()
    at = 0
    while at < len(indices):
        run = 1
        while (
            run < 128 and at + run < len(indices) and indices[at + run] == indices[at]
        ):
            run += 1
        if run >= 3:
            result.extend((0x80 | (run - 1), indices[at]))
            at += run
            continue
        start = at
        at += run
        while at < len(indices) and at - start < 128:
            if (
                at + 2 < len(indices)
                and indices[at] == indices[at + 1] == indices[at + 2]
            ):
                break
            at += 1
        result.append(at - start - 1)
        result.extend(indices[start:at])
    return bytes(result)


def load(source: Path):
    frames, durations = [], []
    with Image.open(source) as gif:
        if gif.format != "GIF" or not 1 <= gif.n_frames <= 256:
            raise ValueError("expected a GIF with 1..256 frames")
        repeat = gif.info.get("loop")
        plays = 0 if repeat == 0 else (repeat + 1 if repeat is not None else 1)
        for index in range(gif.n_frames):
            gif.seek(index)
            delay = gif.info.get("duration", 0)
            if not 1 <= delay <= 60_000:
                raise ValueError(f"frame {index}: unsupported GIF duration {delay}ms")
            # Pillow applies disposal, transparency and partial-frame compositing.
            frames.append(render_icon(gif.convert("RGBA"), SIZE))
            durations.append(delay)
    return frames, durations, plays


def quantize(frames):
    atlas = Image.new("RGBA", (SIZE, SIZE * len(frames)))
    for index, frame in enumerate(frames):
        atlas.paste(frame, (0, index * SIZE))
    # One RGBA palette for the whole sequence prevents frame-to-frame palette
    # changes and retains transparency in native indexed-alpha format 0x0A.
    indexed = atlas.quantize(
        colors=256, method=Image.Quantize.FASTOCTREE, dither=Image.Dither.NONE
    )
    rgba = bytes(indexed.getpalette("RGBA"))
    entries = [rgba[at : at + 4] for at in range(0, len(rgba), 4)]
    pixels = [
        indexed.crop((0, n * SIZE, SIZE, (n + 1) * SIZE)).tobytes()
        for n in range(len(frames))
    ]
    return canonicalize(entries, pixels)


def canonicalize(entries, pixels):
    """Rewrite the octree palette into a platform-independent one.

    Pillow's octree quantiser returns the same colours everywhere, but which slot
    each colour lands in (and how the 214 unused slots are duplicated) depends on
    the platform's container/hash ordering, so byte-comparing the committed asset
    from a Windows checkout with a Linux rebuild never matched. Collapsing the
    duplicates and sorting the survivors by colour makes the encoding a pure
    function of the source animation; unused slots are padded with transparent
    black. Pixel indices are remapped so every pixel keeps its exact colour.
    """
    unique = sorted(
        {bytes(entry) for entry in entries},
        key=lambda colour: (colour[0], colour[1], colour[2], colour[3]),
    )
    slot = {colour: index for index, colour in enumerate(unique)}
    remap = bytearray(slot[bytes(entry)] for entry in entries)
    palette = bytearray()
    for r, g, b, a in unique:
        # Native format is indexed BGRA, matching the on-device 0x0A decoder.
        palette.extend((b, g, r, a))
    palette.extend(bytes(4 * (256 - len(unique))))
    assert len(palette) == 1024
    remapped = [bytes(remap[value] for value in frame) for frame in pixels]
    return bytes(palette), remapped


def convert(source: Path) -> bytes:
    frames, durations, plays = load(source)
    palette, pixels = quantize(frames)
    assert len(palette) == 1024
    blocks = [pack(frame) for frame in pixels]
    table = HEADER.size + len(palette)
    payload = table + len(frames) * 12
    header = HEADER.pack(
        b"DGF1",
        SIZE,
        SIZE,
        len(frames),
        0,
        sum(durations),
        plays,
        table,
        payload,
        hashlib.sha256(source.read_bytes()).digest(),
    )
    records = bytearray()
    offset = payload
    for delay, block in zip(durations, blocks):
        records.extend(struct.pack("<III", delay, offset, len(block)))
        offset += len(block)
    return header + palette + bytes(records) + b"".join(blocks)
