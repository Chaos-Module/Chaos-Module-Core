"""Exercise actual compiler-generated ET_REL and the native relocator."""
import ctypes
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest
import zlib
from pathlib import Path

from toolchain.n67_loader import HEADER, FIXUP, build_bundle, build_runtime, stage_bytes

ROOT = Path(__file__).resolve().parents[1]


class N67BundleTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.temp = tempfile.TemporaryDirectory(prefix="chaos-n67-check-")
        cls.directory = Path(cls.temp.name)
        source = cls.directory / "sample.c"
        source.write_text("""
volatile unsigned datum = 0x12345678;
unsigned *pointer = (unsigned *)&datum;
unsigned bss[9];
__attribute__((noinline)) unsigned helper(void) { return datum; }
int chaos_n67_load(void) { bss[0] = helper(); return (int)*pointer; }
""")
        clang = shutil.which("clang")
        linker = shutil.which("ld.lld")
        if not clang or not linker:
            raise RuntimeError("native clang and ld.lld required for loader verification")
        subprocess.run([clang, "--target=thumbv8m.main-none-eabi", "-mcpu=cortex-m33", "-mthumb",
                        "-mfloat-abi=soft", "-ffreestanding", "-fno-builtin", "-O1", "-c", str(source),
                        "-o", str(cls.directory / "sample.o")], check=True)
        subprocess.run([linker, "-r", "-T", str(ROOT / "toolchain/module.ld"),
                        str(cls.directory / "sample.o"), "-o", str(cls.directory / "sample.elf")], check=True)
        cls.elf = (cls.directory / "sample.elf").read_bytes()
        cls.bundle, cls.report = build_bundle(cls.elf, "chaos_n67_load")
        if sys.platform == "win32":
            lib = cls.directory / "bundle.dll"
            flags = ["-fuse-ld=lld", "-Xlinker", "/export:chaos_n67_materialize"]
        else:
            lib = cls.directory / ("bundle.dylib" if sys.platform == "darwin" else "bundle.so")
            flags = ["-fPIC"]
        subprocess.run([clang, "-shared", *flags, "-Wall", "-Wextra", "-Werror", "-O2",
                        str(ROOT / "loader/n67/bundle.c"), "-o", str(lib)], check=True)
        cls.library = ctypes.CDLL(str(lib))
        cls.native = cls.library.chaos_n67_materialize
        cls.native.argtypes = [ctypes.c_void_p, ctypes.c_uint32, ctypes.c_void_p,
                              ctypes.c_uint32, ctypes.c_uint32, ctypes.POINTER(ctypes.c_uint32)]
        cls.native.restype = ctypes.c_int

    @classmethod
    def tearDownClass(cls):
        if sys.platform == "win32":
            # Windows keeps DLLs locked until the loader releases the handle.
            release = ctypes.WinDLL("kernel32", use_last_error=True).FreeLibrary
            release.argtypes = [ctypes.c_void_p]
            release.restype = ctypes.c_int
            if not release(cls.library._handle):
                raise ctypes.WinError(ctypes.get_last_error())
        cls.temp.cleanup()

    def materialize(self, bundle=None, base=0x3C010000, capacity=None):
        bundle = self.bundle if bundle is None else bundle
        size = HEADER.unpack_from(self.bundle)[4]
        output = ctypes.create_string_buffer(b"\xA5" * (size + 16), size + 16)
        source = ctypes.create_string_buffer(bytes(bundle))
        entry = ctypes.c_uint32(0xDEADBEEF)
        rc = self.native(source, len(bundle), output, size if capacity is None else capacity,
                         base, ctypes.byref(entry))
        return rc, output.raw, entry.value

    def test_actual_arm_image_relocates_at_two_bases(self):
        self.assertGreater(self.report["relocations"].get(47, 0), 0)
        self.assertGreater(self.report["relocations"].get(48, 0), 0)
        self.assertGreater(self.report["relocations"].get(10, 0), 0)
        self.assertEqual(self.report["relocations"].get(2), 1)
        header = HEADER.unpack_from(self.bundle)
        size, count, entry = header[4:7]
        for base in (0x3C010000, 0x3D200000):
            rc, output, actual_entry = self.materialize(base=base)
            self.assertEqual(rc, 0)
            self.assertEqual(actual_entry, base + entry)
            self.assertEqual(output[size:], b"\xA5" * 16)
            for index in range(count):
                site, value, kind = FIXUP.unpack_from(self.bundle, 80 + size + index * 12)
                if kind == 2:
                    self.assertEqual(struct.unpack_from("<I", output, site)[0], base + value)
                else:
                    h1, h2 = struct.unpack_from("<HH", output, site)
                    immediate = ((h1 & 15) << 12) | (((h1 >> 10) & 1) << 11) | (((h2 >> 12) & 7) << 8) | (h2 & 255)
                    expected = base + value
                    self.assertEqual(immediate, expected & 65535 if kind == 47 else expected >> 16)

    def test_execute_compiler_generated_thumb_at_two_bases(self):
        try:
            from unicorn import Uc, UC_ARCH_ARM, UC_MODE_THUMB, UC_MODE_MCLASS
            from unicorn.arm_const import UC_ARM_REG_SP, UC_ARM_REG_LR, UC_ARM_REG_R0, UC_ARM_REG_XPSR, UC_ARM_REG_PC
        except ImportError:
            self.skipTest("optional ARM instruction audit requires unicorn==2.1.4")
        for base in (0x3C010000, 0x3D200000):
            rc, output, entry = self.materialize(base=base)
            self.assertEqual(rc, 0)
            cpu = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
            cpu.mem_map(base, 0x10000)
            cpu.mem_write(base, output)
            cpu.mem_map(0x20000000, 0x20000)
            stop = 0x20001000
            cpu.reg_write(UC_ARM_REG_SP, 0x2001F000)
            cpu.reg_write(UC_ARM_REG_LR, stop | 1)
            cpu.reg_write(UC_ARM_REG_XPSR, 0x1000000)
            cpu.emu_start(entry, stop, count=10000)
            self.assertEqual(cpu.reg_read(UC_ARM_REG_PC), stop)
            self.assertEqual(cpu.reg_read(UC_ARM_REG_R0), 0x12345678)

    def test_rejects_bad_identity_size_checksum_before_any_write(self):
        for offset in (0, 9, 40, 44, 48, 52, 56, 60, 64, 68, 72, 76, 80):
            damaged = bytearray(self.bundle)
            damaged[offset] ^= 0x80
            rc, output, entry = self.materialize(damaged)
            self.assertLess(rc, 0, offset)
            self.assertEqual(set(output), {0xA5}, offset)
            self.assertEqual(entry, 0xDEADBEEF)
        for base, capacity in ((0x3C010001, None), (0xFFFFFFE0, None), (0x3C010000, 1)):
            rc, output, _ = self.materialize(base=base, capacity=capacity)
            self.assertLess(rc, 0)
            self.assertEqual(set(output), {0xA5})

    def test_rejects_malformed_plan_even_with_valid_checksum(self):
        image_size = HEADER.unpack_from(self.bundle)[4]
        plan_start = 80 + image_size
        for field, value in ((0, image_size), (1, 0xFFFFFFFF), (2, 99)):
            damaged = bytearray(self.bundle)
            struct.pack_into("<I", damaged, plan_start + field * 4, value)
            struct.pack_into("<I", damaged, 64, zlib.adler32(damaged[plan_start:]))
            rc, output, _ = self.materialize(damaged)
            self.assertLess(rc, 0)
            self.assertEqual(set(output), {0xA5})

    def test_rejects_truncation_overlap_and_missing_entry(self):
        for length in (0, 79, len(self.bundle) - 1):
            self.assertLess(self.materialize(self.bundle[:length])[0], 0)
        with self.assertRaises(ValueError):
            build_bundle(self.elf, "not_present")
        for data in (self.elf[:51], self.elf[:-1]):
            with self.assertRaises(ValueError):
                build_bundle(data, "chaos_n67_load")
        shared = ctypes.create_string_buffer(self.bundle)
        entry = ctypes.c_uint32()
        self.assertLess(self.native(shared, len(self.bundle), shared, len(self.bundle),
                                    0x3C010000, ctypes.byref(entry)), 0)

    def test_actual_stages_allow_linked_strings_but_reject_writable_or_relocated_code(self):
        directory = self.directory / "runtime"
        build_runtime(directory)
        for number in (0, 1):
            executable = (directory / f"stage{number}.elf").read_bytes()
            self.assertEqual(stage_bytes(executable), (directory / f"stage{number}.bin").read_bytes())
            shoff, = struct.unpack_from("<I", executable, 32)
            # .text is section 1; preserve valid code while mutating its contract.
            for offset, value in ((24, 0), (shoff + 40 + 8, 7),
                                  (shoff + 40 + 4, 8), (shoff + 40 + 12, 32),
                                  (shoff + 80 + 4, 9)):
                damaged = bytearray(executable)
                struct.pack_into("<I", damaged, offset, value)
                with self.assertRaises(ValueError, msg=(number, offset)):
                    stage_bytes(damaged)
            with self.assertRaises(ValueError):
                stage_bytes(executable[:-1])


if __name__ == "__main__":
    unittest.main()
