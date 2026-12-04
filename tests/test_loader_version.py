import unittest
from pathlib import Path
import sys
sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
import build


class CoreVersionTests(unittest.TestCase):
    def test_loader_version_is_derived_from_selected_cargo_package(self):
        source=(build.ROOT/'loader/watchface/loader.lua').read_text()
        rendered=build.render_loader(source,'3.2.1-test')
        self.assertIn('local CORE_VERSION = "3.2.1-test"',rendered)
        self.assertNotIn('@CHAOS_CORE_VERSION@',rendered)
        self.assertNotIn('CHAOS_VERSION',rendered)
        for invalid in ['2.0', '"; os.execute("rm")', '', '\n']:
            with self.subTest(invalid=invalid),self.assertRaises(ValueError):
                build.render_loader(source,invalid)
