"""Cross-target third-party packages and distinct Core/module entry contracts."""
import ctypes
import json
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import tomllib
import unittest
import zlib

from toolchain.module_package import create_package, unpack_package
from toolchain.n67_loader import EntryKind, build_bundle, validate_module_bundle

ROOT=Path(__file__).resolve().parents[1]


class PluginPackages(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.temp=tempfile.TemporaryDirectory(prefix='chaos-plugin-package-')
        cls.addClassCleanup(cls.temp.cleanup)
        cls.root=Path(cls.temp.name)
        source=cls.root/'sample.c'
        source.write_text('''#include "chaos_module.h"
static int start(const struct chaos_host *h, void *c) {(void)h;(void)c;return 0;}
static int stop(void) {return 0;}
CHAOS_MODULE("sample",start,stop);
''')
        clang=shutil.which('clang');linker=shutil.which('ld.lld')
        if not clang or not linker:raise RuntimeError('clang/ld.lld are required')
        subprocess.run([clang,'--target=thumbv8m.main-none-eabi','-mcpu=cortex-m33',
            '-mthumb','-mfloat-abi=soft','-Oz','-ffreestanding','-fno-builtin',
            '-I'+str(ROOT/'sdk/include'),'-c',str(source),'-o',str(cls.root/'sample.o')],check=True)
        cls.elf=cls.root/'sample.elf'
        subprocess.run([linker,'-r','-T',str(ROOT/'toolchain/module.ld'),
            str(cls.root/'sample.o'),'-o',str(cls.elf)],check=True)
        cls.bundle,_=build_bundle(cls.elf.read_bytes(),'CHAOS_MODULE_DESCRIPTOR',entry_kind=EntryKind.LEGACY_MODULE)
        (cls.root/'sample.n67b').write_bytes(cls.bundle)
        cls.profiles={target:tomllib.loads((ROOT/'firmwares'/target/'profile.toml').read_text(encoding="utf-8"))
            for target in ('p67-3.101.043','n67-3.1.190')}
        extension = {'win32': '.dll', 'darwin': '.dylib'}.get(sys.platform, '.so')
        library = cls.root / ('bundle' + extension)
        exports = ('chaos_n67_materialize', 'chaos_n67_materialize_module')
        shared_flags = ['-fPIC']
        if sys.platform == 'win32':
            shared_flags = ['-fuse-ld=lld', *(f'-Wl,/export:{name}' for name in exports)]
        subprocess.run([clang,'-shared',*shared_flags,'-Wall','-Wextra','-Werror','-O2',
            str(ROOT/'loader/n67/bundle.c'),'-o',str(library)],check=True)
        cls.library=ctypes.CDLL(str(library))
        if sys.platform == 'win32':
            # Windows keeps the DLL file locked until its handle is released.
            from _ctypes import FreeLibrary

            cls.addClassCleanup(FreeLibrary, cls.library._handle)
        for name in exports:
            method=getattr(cls.library,name)
            method.argtypes=[ctypes.c_void_p,ctypes.c_uint32,ctypes.c_void_p,
                ctypes.c_uint32,ctypes.c_uint32,ctypes.POINTER(ctypes.c_uint32)]
            method.restype=ctypes.c_int

    def package(self,target):
        source=self.root/'source.json'
        source.write_text(json.dumps(dict(id='sample',name='Sample',version='0.1.0',target=target)))
        output=self.root/(target+'.chaos-module')
        image=self.root/('sample.n67b' if target.startswith('n67') else 'sample.elf')
        create_package(image,source,output,self.profiles[target])
        return output

    def test_both_real_arm_payloads_package_and_roundtrip(self):
        for target,firmware in self.profiles.items():
            metadata,image=unpack_package(self.package(target),firmware)
            self.assertEqual(metadata['id'],'sample')
            self.assertEqual(metadata['size_bytes'],len(image))

    def test_optional_author_roundtrip_and_invalid_strings(self):
        target='p67-3.101.043';firmware=self.profiles[target]
        source=self.root/'source-author.json';output=self.root/'author.chaos-module'
        for author in ('chaos','测试作者','', 'x'*65, 'bad\0author', 12):
            source.write_text(json.dumps(dict(id='sample',name='Sample',version='0.1.0',target=target,author=author)))
            if isinstance(author,str) and len(author.encode())<=64 and '\0' not in author:
                create_package(self.elf,source,output,firmware)
                self.assertEqual(unpack_package(output,firmware)[0]['author'],author)
            else:
                with self.assertRaises(ValueError):create_package(self.elf,source,output,firmware)

    def test_wrong_target_corruption_truncation_and_extra_bytes_are_refused(self):
        target='n67-3.1.190';path=self.package(target);original=path.read_bytes()
        with self.assertRaises(ValueError):unpack_package(path,self.profiles['p67-3.101.043'])
        for content in (original[:7],original[:-1],original+b'x',original[:-1]+bytes([original[-1]^1])):
            path.write_bytes(content)
            with self.assertRaises(ValueError):unpack_package(path,self.profiles[target])

    def test_core_entry_mode_id_and_callback_fixups_are_not_interchangeable(self):
        validate_module_bundle(self.bundle,'sample')
        with self.assertRaises(ValueError):validate_module_bundle(self.bundle,'other')
        for at,value in ((72,0),(56,1),(40,2),(44,79)):
            bad=bytearray(self.bundle);struct.pack_into('<I',bad,at,value)
            with self.assertRaises(ValueError):validate_module_bundle(bad,'sample')
        size=struct.unpack_from('<I',self.bundle,48)[0]
        bad=bytearray(self.bundle)
        struct.pack_into('<I',bad,80+40,0x11)
        struct.pack_into('<I',bad,60,zlib.adler32(bad[80:80+size]))
        with self.assertRaises(ValueError):validate_module_bundle(bad,'sample')

    def test_native_module_materializer_relocates_descriptor_and_core_rejects_it(self):
        size=struct.unpack_from('<I',self.bundle,48)[0]
        source=ctypes.create_string_buffer(self.bundle)
        for base in (0x3cf80000,0x3df00000):
            output=ctypes.create_string_buffer(b'\xa5'*(size+16),size+16)
            descriptor=ctypes.c_uint32(0xdeadbeef)
            self.assertLess(self.library.chaos_n67_materialize(source,len(self.bundle),
                output,size,base,ctypes.byref(descriptor)),0)
            self.assertEqual(output.raw,b'\xa5'*(size+16))
            self.assertEqual(descriptor.value,0xdeadbeef)
            self.assertEqual(self.library.chaos_n67_materialize_module(source,len(self.bundle),
                output,size,base,ctypes.byref(descriptor)),0)
            self.assertEqual(descriptor.value,base)
            self.assertEqual(output.raw[size:],b'\xa5'*16)
            for site in (40,44):
                relative=struct.unpack_from('<I',self.bundle,80+site)[0]
                self.assertEqual(struct.unpack_from('<I',output.raw,site)[0],base+relative)


if __name__=='__main__':unittest.main()
