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

    def test_p67_v3_uses_the_provided_os_and_package_directory(self):
        folder = build.ROOT / "loader/watchface"
        source = (folder / "loader.lua").read_text()
        args = (source, "2.0.0", "/data/chaos/assets/" + "a"*64, PAYLOADS)
        direct = build.render_loader(*args)
        preview = build.render_presentation((folder / "preview.lua").read_text(),
                                            "2.0.0", "p67", "3.101.043")
        for script in (direct, preview):
            for token in ("_p67_recover_result", "getregistry", "resolve_package_dir",
                          "MARKET_ROOT", "native_read32", "@CHAOS_COMPAT_", "@CHAOS_DIRECT_"):
                self.assertNotIn(token, script)
        self.assertNotIn("deploy_via_cp", direct)
        self.assertNotIn('exec("cp ', direct)
        self.assertNotIn('exec("mv ', direct)
        self.assertIn('local PACKAGE_CORE = ASSETS_DIR .. "/chaos_core.bin"', direct)
        self.assertIn('exec("mkdir " .. CHAOS_DIR)', direct)
        self.assertIn('local command = "insmod " .. (direct_package and PACKAGE_CORE or CORE_KO_PATH)', direct)
        other = build.render_loader(*args, firmware_version="4.103.053")
        self.assertNotIn("无效的表盘资源目录", other)
        self.assertIn("deploy_resource", other)
        self.assertIn("package_sources", other)
        self.assertNotIn("deploy_via_cp", other)
        self.assertNotIn('exec("cp ', other)
        self.assertNotIn('exec("mv ', other)

    def test_p67_043_does_not_include_v4_compatibility_setup(self):
        source = (build.ROOT / "loader/watchface/loader.lua").read_text(encoding="utf-8")
        for version, restricted in (("3.101.043", False), ("4.103.053", True)):
            with self.subTest(version=version):
                rendered = build.render_loader(source, "2.0.0", "/data/chaos/assets/" + "a"*64,
                                               PAYLOADS, firmware_version=version)
                self.assertEqual("p67.os.recover.v4" in rendered, restricted)
                self.assertNotIn("@CHAOS_P67_V4_", rendered)
                self.assertNotIn("@CHAOS_PURGE", rendered)
                self.assertEqual("local function purge_installation(" in rendered, not restricted)
                if not restricted:
                    _, profile, _ = build.load_target_config("p67-3.101.043")
                    self.assertIn(profile["ap_sha256"], rendered)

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

    def test_retired_archives_do_not_survive_a_rebuild(self):
        import tempfile
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            assets = root / "assets"
            assets.mkdir()
            for name in ("cube-former.cube", "cube-former.bin", "cube-active.cube", "manual.bin", "cube-notes.txt"):
                (assets / name).write_bytes(b"old")
            build.prepare_target_assets("p67-3.101.043", "lvgl9", "p67", dist=root,
                                        bundled=(("cube-active.bin", b"new"),))
            self.assertEqual(sorted(f.name for f in assets.glob("cube-*")), ["cube-active.bin", "cube-notes.txt"])
            self.assertEqual((assets / "cube-active.bin").read_bytes(), b"new")
            self.assertEqual((assets / "manual.bin").read_bytes(), b"old")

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
            bundle=('cube-fixture.cube',)
            (root/bundle[0]).write_bytes(b'version-one')
            bundled=build.core_asset_directory('p67-3.101.043',root,bundled=bundle)
            self.assertNotEqual(before,bundled)
            (root/bundle[0]).write_bytes(b'version-two')
            self.assertNotEqual(bundled,build.core_asset_directory('p67-3.101.043',root,bundled=bundle))
            self.assertNotEqual(before,build.core_asset_directory('another-target',root))
            with (root/build.CORE_RESOURCES[0]).open('ab') as file:
                file.write(b'x')
            self.assertNotEqual(before,build.core_asset_directory('p67-3.101.043',root))
        for invalid in ['/data/chaos/assets','/data/chaos/assets/../../rc','"']:
            with self.assertRaises(ValueError):
                build.render_loader(source,'1.0.0',invalid,PAYLOADS)

    def test_bundled_packages_are_required_checksummed_installer_assets(self):
        source=(build.ROOT/'loader/watchface/loader.lua').read_text(encoding='utf-8')
        name='cube-fixture-module.cube'
        payloads={**PAYLOADS,name:{'size':77,'adler32':123}}
        script=build.render_loader(source,'2.0.0','/data/chaos/assets/'+'a'*64,payloads,bundled=(name,))
        self.assertIn('"'+name+'"',script.split('local CORE_ASSETS = ')[1].splitlines()[0])
        self.assertIn('["cube-fixture-module.cube"] = {size = 77, adler32 = 123}',script)
        with self.assertRaises(ValueError):
            build.render_loader(source,'2.0.0','/data/chaos/assets/'+'a'*64,PAYLOADS,bundled=(name,))
        for invalid in ('../evil.cube','home_header.bin','cube-x.cube/evil','cube-x".cube'):
            with self.subTest(name=invalid),self.assertRaises(ValueError):
                build.render_loader(source,'2.0.0','/data/chaos/assets/'+'a'*64,payloads,bundled=(invalid,))
