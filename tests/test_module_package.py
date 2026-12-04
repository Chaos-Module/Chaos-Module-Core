"""Cross-target third-party packages and distinct Core/module entry contracts."""
import ctypes
import json
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import tomllib
import unittest
import zlib

from toolchain.module_package import create_package, unpack_package
from toolchain.n67_loader import build_bundle, validate_module_bundle

ROOT=Path(__file__).resolve().parents[1]


class PluginPackages(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.temp=tempfile.TemporaryDirectory(prefix='chaos-plugin-package-')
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
        cls.bundle,_=build_bundle(cls.elf.read_bytes(),'CHAOS_MODULE_DESCRIPTOR',descriptor=True)
        (cls.root/'sample.n67b').write_bytes(cls.bundle)
        cls.profiles={target:tomllib.loads((ROOT/'firmwares'/target/'profile.toml').read_text())
            for target in ('p67-3.101.043','n67-3.1.190')}

    @classmethod
    def tearDownClass(cls):cls.temp.cleanup()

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


if __name__=='__main__':unittest.main()
