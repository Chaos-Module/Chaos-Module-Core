"""Rasterize committed Figma keyboard sources; normal builds use committed bins."""
from pathlib import Path
import io
import xml.etree.ElementTree as ET
from PIL import Image, ImageDraw
from toolchain.imagegen import encode_i8, decode_for_verify


def generate(root: Path):
    import resvg_py
    source=root/'modules/Chaos-UI-Components/assets/keyboard'
    out=root/'loader/watchface/assets'
    for name in ('hide','shift','backspace','space','caps'):
        svg=(source/('shift.svg' if name=='caps' else name+'.svg')).read_bytes()
        if name=='caps':
            # Same exported closed vector, with the selected state's gray fill.
            # Never replace/reconstruct the path from a screenshot.
            tree=ET.fromstring(svg)
            for path in tree.iter('{http://www.w3.org/2000/svg}path'):path.set('fill','#666666')
            svg=ET.tostring(tree)
        png=resvg_py.svg_to_bytes(svg_string=svg.decode(),width=28,height=28)
        img=Image.open(io.BytesIO(png)).convert('RGBA')
        (out/('keyboard_'+name+'.bin')).write_bytes(encode_i8(img.tobytes(),28,28)[0])
    # Reuse the project's exported white left-chevron, resized to 28x28.
    data,w,h=decode_for_verify((out/'nav_back.bin').read_bytes())
    image=Image.frombytes('RGBA',(w,h),data)
    # nav_back is a complete 72px hit artwork; trim to its actual alpha glyph.
    # Remove the dark circular button, retaining only exported white-chevron
    # pixels and their antialias coverage. No glyph geometry is synthesized.
    mask=Image.new('L',(w,h))
    mask.putdata([max(0,min(255,(min(r,g,b)-64)*255//191)) for r,g,b,a in image.getdata()])
    image=Image.new('RGBA',(w,h),'white');image.putalpha(mask)
    image=image.crop(mask.getbbox());image.thumbnail((18,28),Image.Resampling.LANCZOS)
    canvas=Image.new('RGBA',(28,28));canvas.alpha_composite(image,((28-image.width)//2,(28-image.height)//2))
    (out/'keyboard_english.bin').write_bytes(encode_i8(canvas.tobytes(),28,28)[0])
    generate_review_assets(out)


def generate_review_assets(out: Path):
    from toolchain.assets import transparent_home_header

    # The original More artwork is shared with the homepage. Crop the exact
    # 72×72 header slot, preserving its colours, scale, and visible geometry.
    raw, width, height = decode_for_verify((out / "home_header.bin").read_bytes())
    rgba = transparent_home_header(raw, width, height)
    more = Image.frombytes("RGBA", (width, height), rgba).crop((258, 6, 330, 78))
    (out / "keyboard_more.bin").write_bytes(encode_i8(more.tobytes(), 72, 72)[0])

    # Simple glyphs from the approved Chaos review draft. Rasterize at four
    # times device size so sloping strokes keep their rounded ends on-band.
    for name, size, fill, strokes, weight in [
        ("collapse", 72, "#262626", [[(25, 33), (36, 43), (47, 33)]], 6),
        ("confirm", 72, "#1768e7", [[(21, 36), (31, 46), (50, 26)]], 6),
        ("send", 36, None, [[(18, 32), (18, 5), (6, 17)], [(18, 5), (30, 17)]], 5),
        ("candidates", 28, None, [[(9, 8), (16, 14), (9, 20)]], 3),
    ]:
        scale = 4
        image = Image.new("RGBA", (size * scale, size * scale))
        draw = ImageDraw.Draw(image)
        if fill:
            draw.ellipse((0, 0, size * scale - 1, size * scale - 1), fill=fill,
                         outline="#343434" if name == "collapse" else "#235fb4", width=2 * scale)
        for stroke in strokes:
            points = [(x * scale, y * scale) for x, y in stroke]
            draw.line(points, fill="#f6f6f6", width=weight * scale, joint="curve")
            radius = weight * scale // 2
            for x, y in points:
                draw.ellipse((x - radius, y - radius, x + radius, y + radius), fill="#f6f6f6")
        image = image.resize((size, size), Image.Resampling.LANCZOS)
        image = image.quantize(colors=256, method=Image.Quantize.FASTOCTREE).convert("RGBA")
        (out / f"keyboard_{name}.bin").write_bytes(encode_i8(image.tobytes(), size, size)[0])


if __name__=='__main__':generate(Path(__file__).resolve().parents[1])
