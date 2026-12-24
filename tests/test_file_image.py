"""Execute the production image decoder with a tracked host allocator."""
import ctypes
import os
import sys
from io import BytesIO
from pathlib import Path
import subprocess
import tempfile
import unittest
from PIL import Image

ROOT=Path(__file__).resolve().parents[1]

class FileImageTests(unittest.TestCase):
    wide = False
    @classmethod
    def setUpClass(cls):
        cls.directory=tempfile.TemporaryDirectory(prefix='chaos-image-')
        cls.addClassCleanup(cls.directory.cleanup)
        output=Path(cls.directory.name)/('decode.dll' if os.name=='nt' else 'decode.dylib')
        flags=['-Wl,/EXPORT:chaos_decode_image'] if os.name=='nt' else ['-fPIC']
        subprocess.run(['clang','-shared',*flags,'-O1',*(['-DCHAOS_DISPLAY_432X514'] if cls.wide else []),str(ROOT/'core/native/image_decode.c'),'-o',str(output)],check=True)
        cls.library=ctypes.CDLL(str(output))
        if os.name=='nt':
            from _ctypes import FreeLibrary
            cls.addClassCleanup(FreeLibrary,cls.library._handle)
        cls.allocate_type=ctypes.CFUNCTYPE(ctypes.c_void_p,ctypes.c_uint32)
        cls.release_type=ctypes.CFUNCTYPE(None,ctypes.c_void_p)
        cls.decode=cls.library.chaos_decode_image
        cls.decode.restype=ctypes.c_void_p
        cls.decode.argtypes=[ctypes.c_void_p,ctypes.c_uint32,ctypes.POINTER(ctypes.c_uint32),ctypes.POINTER(ctypes.c_uint32),cls.allocate_type,cls.release_type,ctypes.POINTER(ctypes.c_int32)]
        cls.libc=ctypes.CDLL('ucrtbase.dll' if os.name=='nt' else None)
        cls.libc.malloc.argtypes=[ctypes.c_size_t];cls.libc.malloc.restype=ctypes.c_void_p
        cls.libc.free.argtypes=[ctypes.c_void_p]

    def run_decoder(self,data,fail=None):
        owned={};attempts=0;peak=0
        def allocate(length):
            nonlocal attempts,peak
            attempts+=1
            if attempts==fail:return None
            pointer=self.libc.malloc(length)
            if pointer:owned[pointer]=length
            peak=max(peak,sum(owned.values()))
            return pointer
        def release(pointer):
            self.assertIn(pointer,owned)
            del owned[pointer];self.libc.free(pointer)
        alloc=self.allocate_type(allocate);free=self.release_type(release)
        source=ctypes.create_string_buffer(data);w=ctypes.c_uint32();h=ctypes.c_uint32()
        error=ctypes.c_int32()
        pixels=self.decode(source,len(data),ctypes.byref(w),ctypes.byref(h),alloc,free,ctypes.byref(error))
        self.assertEqual(error.value==0,bool(pixels))
        if fail and not pixels:self.assertEqual(error.value,-12)
        result=ctypes.string_at(pixels,w.value*h.value*4) if pixels else None
        if pixels:release(pixels)
        self.assertFalse(owned,'decoder leaked memory')
        self.assertLess(peak,3*1024*1024)
        return result,w.value,h.value,attempts

    @staticmethod
    def fixture(image,kind,**kwargs):
        output=BytesIO();image.save(output,kind,**kwargs);return output.getvalue()

    def test_formats_pixels_alpha_fit_and_release(self):
        for kind in ('PNG','JPEG','BMP'):
            with self.subTest(kind=kind):
                image=Image.new('RGB',(8,6),(240,12,40))
                pixels,w,h,_=self.run_decoder(self.fixture(image,kind))
                self.assertEqual((w,h),(8,6));self.assertIsNotNone(pixels)
                self.assertLessEqual(abs(pixels[0]-40),3);self.assertLessEqual(abs(pixels[2]-240),3)
        rgba=Image.new('RGBA',(3,2),(1,2,3,50))
        self.assertEqual(self.run_decoder(self.fixture(rgba,'PNG'))[0],bytes((3,2,1,50))*6)
        for size,expected in [((512,256),(363,181) if self.wide else (284,142)),((200,1000),(88,440)),((1,1024),(1,440))]:
            _,w,h,_=self.run_decoder(self.fixture(Image.new('RGB',size),'PNG'))
            self.assertEqual((w,h),expected)

    def test_capture_stream_round_trip(self):
        module = ROOT / "modules/Chaos-Module-ScreenCapture"
        exe = Path(self.directory.name) / ("capture.exe" if os.name == "nt" else "capture")
        model = exe.with_suffix(".lib" if os.name == "nt" else ".a")
        subprocess.run(["rustc", "--edition=2021", "--crate-type=staticlib", "-C", "panic=abort",
                        "-C", "opt-level=2", *(["--cfg", 'feature="display-432x514"'] if self.wide else []),
                        str(module / "src/bridge.rs"), "-o", str(model)], check=True)
        subprocess.run(["clang", "-O1", "-D_CRT_SECURE_NO_WARNINGS", "-I", str(ROOT / "sdk/include"),
                        *(["-DCHAOS_DISPLAY_WIDTH=432", "-DCHAOS_DISPLAY_HEIGHT=514"] if self.wide else []),
                        str(module / "stream_test.c"), str(model),
                            *(["-Wl,-dead_strip"] if sys.platform == "darwin" else []),
                            *(["-Wl,--gc-sections"] if sys.platform.startswith("linux") else []),
                            "-o", str(exe)], check=True)
        for kind, ext in enumerate(("bmp", "png", "apng", "gif")):
            path = exe.with_suffix("." + ext)
            subprocess.run([str(exe), str(kind), str(path)], check=True)
            with Image.open(path) as image:
                self.assertEqual(image.size, (432, 514) if self.wide else (336, 480))
                self.assertEqual(image.n_frames if hasattr(image, "n_frames") else 1,
                                 1 if kind < 2 else 2)
                if kind >= 2:
                    if kind == 3:
                        # Two identical samples followed by a changed pixel.
                        self.assertEqual(image.info["duration"], 190)
                        self.assertLess(path.stat().st_size, 4096)
                    image.seek(1)
                    self.assertGreater(image.convert("RGB").getpixel((0, 0))[0], 220)
                    continue
            body = path.read_bytes()
            self.assertGreater(len(body), 256 * 1024)
            pixels, w, h, _ = self.run_decoder(body)
            self.assertEqual((w, h), (363, 431) if self.wide else (284, 405))
            self.assertEqual(pixels[:4], bytes((0, 0, 0, 255)))
            self.assertIsNone(self.run_decoder(body.ljust((672 if self.wide else 512) * 1024 + 1, b"\0"))[0])

    def test_invalid_limits_and_every_allocation_failure(self):
        for body in (b'',b'not an image',b'\x89PNG\r\n\x1a\n',b'x'*(256*1024+1),
                     self.fixture(Image.new('RGB',(1025,1)),'PNG'),self.fixture(Image.new('RGB',(600,600)),'PNG')):
            self.assertIsNone(self.run_decoder(body)[0])
        for kind in ('PNG','JPEG','BMP'):
            body=self.fixture(Image.new('RGB',(50,60)),kind)
            baseline,w,h,attempts=self.run_decoder(body)
            for failure in range(1,attempts+1):
                with self.subTest(kind=kind,failure=failure):
                    result,rw,rh,_=self.run_decoder(body,fail=failure)
                    # Format detection may recover from an optional failed
                    # probe. Every allocation path must still be leak-free.
                    if result is not None:self.assertEqual((result,rw,rh),(baseline,w,h))
            self.assertIsNone(self.run_decoder(body,fail=attempts)[0])

class WatchFileImageTests(FileImageTests):
    wide = True

if __name__=='__main__':unittest.main()
