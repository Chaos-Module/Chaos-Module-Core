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


if __name__=='__main__':generate(Path(__file__).resolve().parents[1])
