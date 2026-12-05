import unittest
from pathlib import Path
import sys
sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
import build


PAYLOADS={name:{'size':1,'adler32':1} for name in build.CORE_RESOURCES+['chaos_core.bin']}

class CoreVersionTests(unittest.TestCase):
    def test_loader_version_is_derived_from_selected_cargo_package(self):
        source=(build.ROOT/'loader/watchface/loader.lua').read_text(encoding="utf-8")
        rendered=build.render_loader(source,'3.2.1-test','/data/chaos/assets/'+'a'*64,PAYLOADS)
        self.assertIn('local CORE_VERSION = "3.2.1-test"',rendered)
        self.assertNotIn('@CHAOS_CORE_VERSION@',rendered)
        self.assertNotIn('CHAOS_VERSION',rendered)
        self.assertNotIn('AUTORUN_SUPPORTED',rendered)
        for invalid in ['2.0', '"; os.execute("rm")', '', '\n']:
            with self.subTest(invalid=invalid),self.assertRaises(ValueError):
                build.render_loader(source,invalid,'/data/chaos/assets/'+'a'*64,PAYLOADS)

    def test_standard_installer_omits_business_home_image_but_probe_keeps_it(self):
        import tempfile
        source=(build.ROOT/'loader/watchface/loader.lua').read_text(encoding='utf-8')
        standard=build.render_loader(source,'2.0.0','/data/chaos/assets/'+'a'*64,PAYLOADS)
        self.assertNotIn('home_content.bin',standard)
        payloads={**PAYLOADS,'home_content.bin':{'size':1,'adler32':1}}
        probe=build.render_loader(source,'2.0.0','/data/chaos/assets/'+'a'*64,payloads,legacy_home=True)
        self.assertIn('home_content.bin',probe)
        with tempfile.TemporaryDirectory() as directory:
            output=Path(directory)
            assets=build.prepare_target_assets('p67-3.101.043','lvgl9','p67',dist=output,legacy_home=True)
            self.assertTrue((assets/'home_content.bin').exists())
            build.prepare_target_assets('p67-3.101.043','lvgl9','p67',dist=output)
            self.assertFalse((assets/'home_content.bin').exists())

    def test_resource_namespace_is_deterministic_and_content_sensitive(self):
        import tempfile
        import shutil
        source=(build.ROOT/'loader/watchface/loader.lua').read_text(encoding="utf-8")
        with tempfile.TemporaryDirectory() as directory:
            root=Path(directory)
            for name in build.CORE_RESOURCES:
                shutil.copy2(build.ASSET_SRC/name,root/name)
            before=build.core_asset_directory('p67-3.101.043',root)
            self.assertEqual(before,build.core_asset_directory('p67-3.101.043',root))
            self.assertNotEqual(before,build.core_asset_directory('another-target',root))
            with (root/build.CORE_RESOURCES[0]).open('ab') as file:
                file.write(b'x')
            self.assertNotEqual(before,build.core_asset_directory('p67-3.101.043',root))
        for invalid in ['/data/chaos/assets','/data/chaos/assets/../../rc','"']:
            with self.assertRaises(ValueError):
                build.render_loader(source,'1.0.0',invalid,PAYLOADS)
