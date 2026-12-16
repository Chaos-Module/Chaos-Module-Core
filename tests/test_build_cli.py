"""Build CLI boundaries, using disposable directories for cleanup checks."""
import sys
import hashlib
import tomllib
import tempfile
import unittest
from pathlib import Path
from unittest.mock import call, patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import build


class BuildCliTests(unittest.TestCase):
    def test_ui_components_are_a_required_core_dependency(self):
        manifest=tomllib.loads((build.ROOT/'core/Cargo.toml').read_text(encoding='utf-8'))
        dependency=manifest['dependencies']['chaos-ui']
        self.assertEqual(dependency['path'],'../modules/Chaos-UI-Components')
        self.assertFalse(dependency.get('optional',False))

    def test_catalog_without_helloworld_writes_ready_to_copy_plugin_tree(self):
        target="n67-3.1.190"
        with tempfile.TemporaryDirectory() as directory:
            root=Path(directory);output=root/'dist'/target;output.mkdir(parents=True)
            source=root/'dist'/target/'modules/file_management/file_management.n67b'
            source.parent.mkdir(parents=True);source.write_bytes(b'target module bytes')
            report={'source_dirty':False,'source_commit':'fixed','source_gitlink':'fixed',
                'artifact':source.name,'manifest':{'name':'Files','version':'0.1.0','sdk_abi':2},
                'sha256':hashlib.sha256(source.read_bytes()).hexdigest()}
            with patch.object(build,'BUILD_DIR',root/'build'),patch.object(build,'DIST_DIR',root/'dist'), \
                    patch('toolchain.business_module.official_module_ids',return_value=['file_management']), \
                    patch('toolchain.business_module.build_module',return_value=report):
                specs,catalog=build.prepare_p2_probe(target,{'target_id':target,'ap_sha256':'a'*64},'arm-target',output)
            self.assertEqual(catalog['plugin_directory'],'/data/chaos/plugin')
            module=catalog['modules'][0]
            self.assertEqual(module['path'],'/data/chaos/plugin/file_management/module.elf')
            self.assertEqual(module['inbox'],module['path']+'.incoming')
            self.assertEqual(module['artifact'],'plugin/file_management/module.elf')
            self.assertEqual((output/module['artifact']).read_bytes(),source.read_bytes())
            self.assertIn('module.chaos-module',specs.read_text())

    def test_legacy_approvals_require_the_explicit_probe_switch(self):
        target="n67-3.1.190"
        package=Path("reviewed.chaos-module")
        with patch.object(build,"discover_targets",return_value=[target]), \
                patch.object(build,"build_target") as compile_target, \
                patch.object(sys,"argv",["build.py","--target",target,"--approve-module",str(package)]):
            with self.assertRaises(SystemExit):
                build.main()
            compile_target.assert_not_called()
            sys.argv.append("--p2-probe")
            build.main()
        compile_target.assert_called_once_with(
            target, False, core_only=False, p2_probe=True, approved_modules=[package]
        )

    def test_target_specific_packages_cannot_be_approved_for_all_targets_or_module_only_builds(self):
        for options in (["--all"],["--target","n67-3.1.190","--module","hello_world"],
                        ["--target","n67-3.1.190","--module-path","../Example"]):
            with self.subTest(options=options), \
                    patch.object(build,"discover_targets",return_value=["n67-3.1.190"]), \
                    patch.object(build,"build_target") as compile_target, \
                    patch.object(sys,"argv",["build.py",*options,"--approve-module","package.chaos-module"]):
                with self.assertRaises(SystemExit):build.main()
                compile_target.assert_not_called()

    def test_all_builds_every_discovered_target_with_selected_options(self):
        targets = ["n67-3.1.190", "p67-3.101.043"]
        for options, regen, core in (([], False, False), (["--core"], False, True),
                                     (["--regen-assets"], True, False)):
            with self.subTest(options=options), \
                    patch.object(build, "discover_targets", return_value=targets), \
                    patch.object(build, "build_target") as compile_target, \
                    patch('toolchain.cube_modules.build_all',return_value=[Path('keyboard.cube')]) as modules, \
                    patch.object(sys, "argv", ["build.py", "--all", *options]):
                build.main()
                self.assertEqual(compile_target.call_args_list,
                                 [call(target, regen, core_only=core,approved_cubes=[Path("keyboard.cube")],bundle_cubes=True,official_hashes={}) for target in targets])
                self.assertTrue(all(item.kwargs=={"only":{"keyboard"},"approved_hashes":{}} for item in modules.call_args_list))

    def test_all_cube_selector_builds_packages_for_each_target(self):
        targets=['p67-3.101.043','n67-3.1.190']
        for args in (['--all','--approve-cube','all'],['--approve-cube','--all']):
            with self.subTest(args=args), patch.object(build,'discover_targets',return_value=targets), \
                    patch.object(build,'load_target_config',side_effect=[({}, {'target_id':target}, []) for target in targets]), \
                    patch('toolchain.cube_modules.build_all',side_effect=[[Path('p67.cube')],[Path('n67.cube')]]) as packages, \
                    patch.object(build,'build_target') as core, patch.object(sys,'argv',['build.py',*args]):
                build.main()
                self.assertEqual(packages.call_count,2)
                self.assertEqual(core.call_args_list,[call(target,False,core_only=False,approved_cubes=[Path(name)],bundle_cubes=True,official_hashes={})
                    for target,name in zip(targets,['p67.cube','n67.cube'])])

    def test_single_target_all_cube_selector_can_add_an_explicit_package(self):
        target='p67-3.101.043'
        with patch.object(build,'discover_targets',return_value=[target]), \
                patch.object(build,'load_target_config',return_value=({}, {'target_id':target}, [])), \
                patch('toolchain.cube_modules.build_all',return_value=[Path('official.cube')]), \
                patch.object(build,'build_target') as core, \
                patch.object(sys,'argv',['build.py','--target',target,'--approve-cube','all','--approve-cube','third.cube']):
            build.main()
            core.assert_called_once_with(target,False,core_only=False,approved_cubes=[Path('official.cube'),Path('third.cube')],bundle_cubes=True,official_hashes={})

    def test_cube_all_rejects_mixed_firmware_files_or_other_build_modes(self):
        for args in (['--all','--approve-cube','p67.cube'],
                     ['--all','--approve-cube','all','--approve-cube','p67.cube'],
                     ['--target','p67','--approve-cube','all','--p2-probe'],
                     ['--target','p67','--approve-cube','all','--module','sample'],
                     ['--target','p67','--approve-cube','all','--clean']):
            with self.subTest(args=args), patch.object(build,'build_target') as core, \
                    patch.object(sys,'argv',['build.py',*args]):
                with self.assertRaises(SystemExit):build.main()
                core.assert_not_called()

    def test_all_rejects_conflicting_selection_and_empty_registry(self):
        for options, targets in ((["--target", "p67-3.101.043"], ["p67-3.101.043"]),
                                 (["--list-targets"], ["p67-3.101.043"]), ([], [])):
            with self.subTest(options=options, targets=targets), \
                    patch.object(build, "discover_targets", return_value=targets), \
                    patch.object(build, "build_target") as compile_target, \
                    patch('toolchain.cube_modules.build_all',return_value=[Path('keyboard.cube')]) as modules, \
                    patch.object(sys, "argv", ["build.py", "--all", *options]):
                with self.assertRaises(SystemExit) as error:
                    build.main()
                self.assertEqual(error.exception.code, 2)
                compile_target.assert_not_called()

    def test_all_propagates_build_failure(self):
        with patch.object(build, "discover_targets", return_value=["n67-3.1.190", "p67-3.101.043"]), \
                patch.object(build, "build_target", side_effect=SystemExit(1)) as compile_target, \
                patch('toolchain.cube_modules.build_all',return_value=[Path('keyboard.cube')]), \
                patch.object(sys, "argv", ["build.py", "--all"]):
            with self.assertRaises(SystemExit) as error:
                build.main()
            self.assertEqual(error.exception.code, 1)
            compile_target.assert_called_once_with("n67-3.1.190", False, core_only=False,approved_cubes=[Path("keyboard.cube")],bundle_cubes=True,official_hashes={})

    def test_all_clean_preserves_unregistered_outputs(self):
        for core in (False, True):
            with self.subTest(core=core), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                targets = ["n67-3.1.190", "p67-3.101.043"]
                outputs = [root / kind / target for kind in ("build", "dist") for target in targets]
                for output in outputs:
                    output.mkdir(parents=True)
                keep = root / "dist" / "unregistered" / "user-file"
                keep.parent.mkdir()
                keep.write_text("preserve me")
                with patch.object(build, "BUILD_DIR", root / "build"), \
                        patch.object(build, "DIST_DIR", root / "dist"), \
                        patch.object(build, "discover_targets", return_value=targets), \
                        patch.object(build, "build_target") as compile_target, \
                        patch('toolchain.cube_modules.build_all',return_value=[Path('keyboard.cube')]), \
                        patch.object(sys, "argv", ["build.py", "--all", "--clean", *(["--core"] if core else [])]):
                    build.main()
                self.assertTrue(all(not output.exists() for output in outputs))
                self.assertEqual(keep.read_text(), "preserve me")
                self.assertEqual(compile_target.call_args_list,
                                 [call(target, False, core_only=True,approved_cubes=[Path("keyboard.cube")],bundle_cubes=True,official_hashes={}) for target in targets] if core else [])

    def test_clean_rejects_a_path_outside_the_selected_target(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            cache = root / "build"
            cache.mkdir()
            keep = root / "keep"
            keep.mkdir()
            sentinel = keep / "user-file.txt"
            sentinel.write_text("preserve me")
            with patch.object(build, "BUILD_DIR", cache), \
                    patch.object(build, "DIST_DIR", root / "dist"), \
                    patch.object(build, "discover_targets", return_value=["p67-3.101.043"]), \
                    patch.object(sys, "argv", ["build.py", "--target", "../keep", "--clean"]):
                with self.assertRaises(SystemExit):
                    build.main()
            self.assertEqual(sentinel.read_text(), "preserve me")

    def test_clean_only_removes_the_known_targets_outputs(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            target = "p67-3.101.043"
            outputs = [root / "build" / target, root / "dist" / target]
            for output in outputs:
                output.mkdir(parents=True)
                (output / "artifact").touch()
            keep = root / "build" / "other-target"
            keep.mkdir()
            with patch.object(build, "BUILD_DIR", root / "build"), \
                    patch.object(build, "DIST_DIR", root / "dist"), \
                    patch.object(build, "discover_targets", return_value=[target]), \
                    patch.object(sys, "argv", ["build.py", "--target", target, "--clean"]):
                build.main()
            self.assertTrue(keep.exists())
            self.assertTrue(all(not output.exists() for output in outputs))


if __name__ == "__main__":
    unittest.main()
