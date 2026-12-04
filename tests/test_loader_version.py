import unittest
from pathlib import Path
import sys
sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
import build


PAYLOADS={name:{'size':1,'adler32':1} for name in build.CORE_RESOURCES+['chaos_core.bin']}

class CoreVersionTests(unittest.TestCase):
    def test_loader_version_is_derived_from_selected_cargo_package(self):
        source=(build.ROOT/'loader/watchface/loader.lua').read_text(encoding="utf-8")
        rendered=build.render_loader(source,'3.2.1-test','/data/chaos/assets/'+'a'*64,'TEST_BUILD',PAYLOADS)
        self.assertIn('local CORE_VERSION = "3.2.1-test"',rendered)
        self.assertNotIn('@CHAOS_CORE_VERSION@',rendered)
        self.assertNotIn('CHAOS_VERSION',rendered)
        self.assertNotIn('AUTORUN_SUPPORTED',rendered)
        for invalid in ['2.0', '"; os.execute("rm")', '', '\n']:
            with self.subTest(invalid=invalid),self.assertRaises(ValueError):
                build.render_loader(source,invalid,'/data/chaos/assets/'+'a'*64,'TEST_BUILD',PAYLOADS)

    def test_resource_namespace_is_deterministic_and_content_sensitive(self):
        import tempfile
        import shutil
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
                build.render_loader((build.ROOT/'loader/watchface/loader.lua').read_text(encoding="utf-8"),'1.0.0',invalid,'TEST_BUILD',PAYLOADS)
