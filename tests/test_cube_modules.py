"""Official Cube discovery uses pinned Git submodules and target-local recipes."""
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from toolchain import cube_modules


class OfficialCubeModules(unittest.TestCase):
    def setUp(self):
        self.temporary=tempfile.TemporaryDirectory(prefix='chaos-official-cubes-')
        self.addCleanup(self.temporary.cleanup)
        self.root=Path(self.temporary.name)
        self.command(self.root,'init','--quiet')

    def command(self,root,*args):
        return subprocess.check_output(['git','-C',str(root),*args],text=True).strip()

    def module(self,name,identifier=None,targets=('p67',),source='main.c',declared=None,blocked=False):
        repository=self.root/'modules'/name;repository.mkdir(parents=True)
        self.command(repository,'init','--quiet')
        (repository/'LICENSE').write_text('Test fixture\n')
        if identifier:
            cube=repository/'cube';cube.mkdir()
            if declared is not False:
                (repository/'module.toml').write_text('id='+json.dumps(identifier)+'\ntargets='+json.dumps(targets if declared is None else declared)+'\n')
            (cube/'manifest.json').write_text(json.dumps(dict(id=identifier,name=name,version='1.0.0',version_code=1)))
            (repository/'main.c').write_text('/* fixture */\n')
            (repository/'icon.bin').write_bytes(b'icon')
            (cube/'build.toml').write_text(('blocked="unverified"\n' if blocked else '')+'schema=1\nsource='+json.dumps(source)+'\ntargets='+json.dumps(list(targets))+'\n[icon]\nfile="icon.bin"\n')
        self.command(repository,'add','.')
        self.command(repository,'-c','user.name=Test','-c','user.email=test@example.invalid','commit','--quiet','-m','fixture')
        revision=self.command(repository,'rev-parse','HEAD')
        self.command(self.root,'update-index','--add','--cacheinfo',f'160000,{revision},modules/{name}')
        return repository,revision

    def test_mixed_language_recipe_stays_inside_pinned_repository(self):
        repo, _ = self.module('Mixed', 'mixed')
        recipe = repo/'cube/build.toml'
        original = recipe.read_text()
        (repo/'model.rs').write_text('// no_std model\n')
        for value in ('model.rs', '../model.rs', 'main.c'):
            recipe.write_text('rust_model='+json.dumps(value)+'\n'+original)
            self.command(repo,'add','.')
            self.command(repo,'-c','user.name=Test','-c','user.email=test@example.invalid',
                         'commit','--quiet','-m','recipe')
            revision=self.command(repo,'rev-parse','HEAD')
            self.command(self.root,'update-index','--add','--cacheinfo',f'160000,{revision},modules/Mixed')
            if value == 'model.rs':
                chosen, _ = cube_modules.discover(self.root, 'p67')
                self.assertEqual(chosen[0]['rust_model'], (repo/value).resolve())
            else:
                with self.assertRaises(ValueError):
                    cube_modules.discover(self.root, 'p67')

    def test_display_geometry_reaches_c_and_both_rust_entry_types(self):
        from toolchain import cube_authoring
        with patch.object(cube_authoring.subprocess, "run") as run:
            for w, h in ((336, 480), (432, 514)):
                args = {"display": (w, h)}
                cube_authoring.compile_sources(self.root / "main.c", self.root, self.root / "model.rs", **args)
                c, model = [call.args[0] for call in run.call_args_list[-2:]]
                self.assertIn(f"-DCHAOS_DISPLAY_WIDTH={w}", c)
                self.assertIn(f"-DCHAOS_DISPLAY_HEIGHT={h}", c)
                flag = f'feature="display-{w}x{h}"'
                self.assertIn(flag, model)
                cube_authoring.compile_sources(self.root / "lib.rs", self.root, **args)
                self.assertIn(flag, run.call_args.args[0])
            with self.assertRaisesRegex(ValueError, "Unsupported Cube display"):
                cube_authoring.compile_sources(self.root / "main.c", self.root, display=(432, 480))

    def test_pending_native_abi_is_rejected_before_compiling_sources(self):
        from toolchain import cube_authoring
        with patch.object(cube_authoring, "compile_sources") as compile_sources:
            for flag in (False, None, 1, "true"):
                profile = {"native_ready": flag, "cube_target": "band10pro-4.103.053"}
                with self.assertRaisesRegex(ValueError, "native ABI is not enabled"):
                    cube_authoring.native_archive(self.root / "main.c", self.root, profile, [])
            compile_sources.assert_not_called()

    def test_full_build_never_compiles_undeclared_or_blocked_targets(self):
        n67, p67 = 'n67-3.1.190', 'p67-3.101.043'
        self.module('OnlyP67', 'bluetooth_name', (p67,), declared=(p67,))
        self.module('Missing', 'missing', (n67,), declared=False)
        self.module('Empty', 'empty', (n67,), declared=())
        self.module('Widened', 'widened', (n67, p67), declared=(p67,))
        self.module('DeviceOnly', 'device_only', (n67,), declared=('n67', '*'))
        self.module('DifferentVersion', 'different', (n67,), declared=('n67-3.1.191',))
        self.module('Pending', 'pending', (n67,), blocked=True)
        self.module('NoRecipeTargets', 'no_targets', (), declared=(n67,))
        dist = self.root/'dist'
        with patch.object(cube_modules, 'native_archive') as compile_source:
            outputs = cube_modules.build_all(self.root, self.root/'build', dist, {'target_id':n67}, [])
            self.assertEqual(outputs, [])
            compile_source.assert_not_called()
            with self.assertRaisesRegex(ValueError, 'unavailable'):
                cube_modules.build_all(self.root, self.root/'build', dist, {'target_id':n67}, [], only={'bluetooth_name'})
            compile_source.assert_not_called()
        report = json.loads((dist/n67/'cube-modules/build-report.json').read_text())
        self.assertEqual(len(report['skipped']), 8)
        self.assertEqual([m['metadata']['id'] for m in cube_modules.discover(self.root, p67)[0]],
                         ['bluetooth_name', 'widened'])

    def test_sorted_target_filter_and_shared_library_report(self):
        self.module('Zed','zed');self.module('Alpha','alpha',('p67','n67'));self.module('Unsupported','other',('n67',))
        self.module('Components')
        chosen,skipped=cube_modules.discover(self.root,'p67')
        self.assertEqual([item['metadata']['id'] for item in chosen],['alpha','zed'])
        self.assertEqual(len(skipped),2)
        self.assertTrue(any(item.get('id')=='other' and 'unsupported' in item['reason'] for item in skipped))
        self.assertTrue(any('Components' in item['repository'] for item in skipped))

    def test_dirty_unpinned_and_uninitialized_submodules_fail(self):
        module,revision=self.module('Sample','sample')
        (module/'main.c').write_text('modified')
        with self.assertRaisesRegex(ValueError,'clean, pinned'):cube_modules.discover(self.root,'p67')
        (module/'main.c').write_text('/* fixture */\n')
        self.command(self.root,'update-index','--cacheinfo',f'160000,{"a"*40},modules/Sample')
        with self.assertRaisesRegex(ValueError,'clean, pinned'):cube_modules.discover(self.root,'p67')
        self.command(self.root,'update-index','--cacheinfo',f'160000,{revision},modules/Sample')
        # A normal folder must not masquerade as the initialized submodule.
        (module/'.git').rename(module/'.git-disabled')
        with self.assertRaisesRegex(ValueError,'Initialize submodule'):cube_modules.discover(self.root,'p67')

    def test_duplicate_ids_and_source_escape_are_rejected(self):
        self.module('One','same');self.module('Two','same')
        with self.assertRaisesRegex(ValueError,'duplicate'):cube_modules.discover(self.root,'p67')
        with self.assertRaises(ValueError):cube_modules.source_file(self.root,'../outside.c')
        with self.assertRaises(ValueError):cube_modules.source_file(self.root,str(self.root/'absolute.c'))

    def test_manifest_without_recipe_is_not_silently_skipped(self):
        module,_=self.module('Sample','sample')
        self.command(module,'rm','cube/build.toml')
        self.command(module,'-c','user.name=Test','-c','user.email=test@example.invalid','commit','--quiet','-m','missing recipe')
        revision=self.command(module,'rev-parse','HEAD')
        self.command(self.root,'update-index','--cacheinfo',f'160000,{revision},modules/Sample')
        with self.assertRaises(FileNotFoundError):cube_modules.discover(self.root,'p67')

    def test_mid_build_source_change_cannot_publish_a_package(self):
        module,_=self.module('Sample','sample')
        def compile_source(*args):
            (module/'main.c').write_text('changed during compilation')
            return b'ARM'
        def pack(destination,*args):destination.write_bytes(b'package')
        with patch.object(cube_modules,'native_archive',side_effect=compile_source), \
                patch.object(cube_modules,'package',side_effect=pack), \
                patch.object(cube_modules,'inspect_package',return_value={'id':'sample'}):
            with self.assertRaisesRegex(ValueError,'clean, pinned'):
                cube_modules.build_all(self.root,self.root/'build',self.root/'dist',{'target_id':'p67'},[])
        self.assertFalse((self.root/'dist/p67/cube-modules/sample/sample.cube').exists())

    def test_build_report_pins_source_and_outputs_are_outside_modules(self):
        module,revision=self.module('Sample','sample')
        def pack(destination,*args):destination.write_bytes(b'checked package')
        with patch.object(cube_modules,'native_archive',return_value=b'ARM'), \
                patch.object(cube_modules,'package',side_effect=pack), \
                patch.object(cube_modules,'inspect_package',return_value={'id':'sample','size_bytes':15}):
            outputs=cube_modules.build_all(self.root,self.root/'build',self.root/'dist',{'target_id':'p67'},[])
        self.assertEqual(len(outputs),1)
        self.assertEqual(outputs[0],self.root/'dist/p67/cube-modules/sample/sample.cube')
        report=json.loads((outputs[0].parent/'build-report.json').read_text())
        self.assertEqual(report['source_commit'],revision);self.assertFalse(report['source_dirty'])
        self.assertEqual(report['artifact'], 'cube-modules/sample/sample.cube')
        self.assertEqual(self.command(module,'status','--porcelain'),'')

    def test_required_subset_builds_only_keyboard_and_rejects_missing_target(self):
        self.module('Keyboard','keyboard',('p67',))
        self.module('Business','business',('p67','n67'))
        def pack(destination,*args):destination.write_bytes(b'checked package')
        with patch.object(cube_modules,'native_archive',return_value=b'ARM') as compile_source, \
                patch.object(cube_modules,'package',side_effect=pack), \
                patch.object(cube_modules,'inspect_package',return_value={'id':'keyboard'}):
            outputs=cube_modules.build_all(self.root,self.root/'build',self.root/'dist',{'target_id':'p67'},[],only={'keyboard'})
            self.assertEqual(len(outputs),1)
            self.assertEqual(outputs[0].name,'keyboard.cube')
            self.assertEqual(compile_source.call_count,1)
            with self.assertRaisesRegex(ValueError,'Required Core Cube modules unavailable'):
                cube_modules.build_all(self.root,self.root/'build',self.root/'dist',{'target_id':'n67'},[],only={'keyboard'})


if __name__=='__main__':unittest.main()
