"""Rasterize committed Figma keyboard sources; normal builds use committed bins."""
from pathlib import Path
import io
import xml.etree.ElementTree as ET
from PIL import Image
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
    (out / 'keyboard_numeric_delete.bin').write_bytes((out / 'keyboard_backspace.bin').read_bytes())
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
    generate_more_asset(out)


def generate_more_asset(out: Path):
    from toolchain.assets import transparent_home_header

    # The original More artwork is shared with the homepage. Crop the exact
    # 72×72 header slot, preserving its colours, scale, and visible geometry.
    raw, width, height = decode_for_verify((out / "home_header.bin").read_bytes())
    rgba = transparent_home_header(raw, width, height)
    more = Image.frombytes("RGBA", (width, height), rgba).crop((258, 6, 330, 78))
    (out / "keyboard_more.bin").write_bytes(encode_i8(more.tobytes(), 72, 72)[0])


def keyboard_exports(source: Path) -> dict[str, bytes]:
    """Render only the original icon layers of the 336x480 JS Design exports.

    Keep the SVGs out of the source tree. The existing More_B file belongs to
    Chaos and must never be overridden by the reference board.
    """
    import resvg_py

    ns = "{http://www.w3.org/2000/svg}"
    boards = {}
    for name in ("对话输入", "混合输入", "数字输入"):
        path = source / f"{name}.svg"
        root = ET.parse(path).getroot()
        if root.tag != ns + "svg" or root.get("viewBox") != "0 0 336 480":
            raise ValueError(f"Unexpected keyboard export size in {path.name}")
        body = root[0] if root[0].tag == ns + "g" else root
        defs = {item.get("id"): item for item in root.findall(ns + "defs/*")}
        boards[name] = body, defs

    def render(board, start, tags, x, y, size):
        body, defs = boards[board]
        nodes = body[start:start + len(tags)]
        if [el.tag for el in nodes] != [ns + tag for tag in tags]:
            raise ValueError(f"Unexpected layer order in {board} at {start}")
        svg = ET.Element(ns + "svg", width=str(size), height=str(size),
                         viewBox=f"{x} {y} {size} {size}")
        paints = ET.SubElement(svg, ns + "defs")
        for element in nodes:
            fill = element.get("fill", "")
            if fill.startswith("url(#"):
                paint = defs[fill[5:-1]]
                if paint.tag != ns + "radialGradient":
                    raise ValueError("Unsupported keyboard paint")
                paints.append(paint)
            if fill.startswith("rgba("):
                r, g, b, alpha = fill[5:-1].split(",")
                element.set("fill", "#%02x%02x%02x" % (int(r), int(g), int(b)))
                element.set("fill-opacity", alpha.strip())
            svg.append(element)
        png = resvg_py.svg_to_bytes(svg_string=ET.tostring(svg, encoding="unicode"))
        image = Image.open(io.BytesIO(png)).convert("RGBA")
        if image.size != (size, size) or not image.getbbox():
            raise ValueError(f"Missing keyboard artwork in {board} at {start}")
        if not image.getcolors(256):
            image = image.quantize(colors=256, method=Image.Quantize.FASTOCTREE).convert("RGBA")
        return encode_i8(image.tobytes(), size, size)[0]

    circle = ("circle", "path", "path")
    return {
        "keyboard_collapse.bin": render("对话输入", 10, circle, 6, 6, 72),
        "keyboard_send.bin": render("对话输入", 118, circle, 270, 166, 60),
        "keyboard_confirm.bin": render("混合输入", 2, circle, 258, 6, 72),
        "keyboard_candidates.bin": render("混合输入", 101, ("path",), 227, 247, 28),
        "keyboard_backspace.bin": render("混合输入", 93, ("path", "path"), 281, 242, 38),
        "keyboard_numeric_delete.bin": render("数字输入", 17, ("path",) * 3, 258, 423, 38),
    }


if __name__=='__main__':generate(Path(__file__).resolve().parents[1])
