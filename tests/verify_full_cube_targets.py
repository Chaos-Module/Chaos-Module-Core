"""Compare current declarations with the complete official build and installer."""
import hashlib
import json
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from toolchain.cube_modules import discover
from toolchain.detached_cube import RESERVED


def verify_separate_delivery(target, intake, catalog):
    """Validate a full public build using only the public approval."""
    assert not RESERVED.intersection(p['id'] for p in catalog['packages'])
    detached = catalog['detached']
    if target not in ('p67-3.101.043', 'p65-3.100.031'):
        assert not detached, (target, 'unexpected external approval')
        return
    item, = detached
    pin = json.loads((ROOT / 'firmwares' / target / 'feature-pack.json').read_text())
    assert {key: item[key] for key in pin} == pin and pin['id'] == 'feature_pack'
    assert item['bundled_asset'] is None and item['default_enabled'] is False
    assert 'artifact' not in item and not item['resources']
    assert not any((intake / (identifier + '.cube')).exists() for identifier in RESERVED)


def verify(target):
    dist = ROOT / 'dist' / target
    chosen, skipped = discover(ROOT, target)
    allowed = {item['metadata']['id']: item for item in chosen}
    compiled = json.loads((dist / 'cube-modules/build-report.json').read_text())
    intake = dist / 'cube-intake'
    report = json.loads((intake / 'build-report.json').read_text())
    assert compiled['target_id'] == report['target_id'] == target
    assert compiled['skipped'] == skipped
    packages = report['cube_intake']['packages']
    verify_separate_delivery(target, intake, report['cube_intake'])
    for collection in (compiled['modules'], packages):
        assert sorted(p['id'] for p in collection) == sorted(allowed)
    # An older build can leave separately installable, retired Cubes next
    # to a correct embedded watchface. Check each published copy and its hash.
    for directory, prefix in ((intake, ''), (intake / 'assets', 'cube-'),
                              (intake / 'watchface/_Lua', 'cube-'),
                              (intake / 'watchface/resources/_lua/_Lua', 'cube-')):
        expected = {prefix + p['id'] + ('.bin' if prefix else '.cube'): p['package_sha256']
                    for p in packages}
        actual = {p.name: hashlib.sha256(p.read_bytes()).hexdigest()
                  for pattern in ('*.cube', 'cube-*.bin') for p in directory.glob(pattern)}
        wrong = {name for name in expected.keys() | actual.keys()
                 if expected.get(name) != actual.get(name)}
        assert not wrong, (directory, 'missing, stale or changed packages', sorted(wrong))
    compiled_files = {path.relative_to(dist).as_posix()
                      for path in (dist / 'cube-modules').rglob('*.cube')}
    assert compiled_files == {item['artifact'] for item in compiled['modules']}, compiled_files
    for item in compiled['modules']:
        module = allowed[item['id']]
        assert item['source_commit'] == module['revision']
        assert target in item['supported_targets'] == module['supported_targets']
    for package in packages:
        assert package['ap_sha256'] == report['firmware_ap_sha256']
        folder = '/data/cube/' + package['id'] + '/'
        for key in ('stage', 'published', 'module_stage', 'module_path', 'status', 'status_stage',
                    'load_result', 'load_result_stage', 'enabled_path', 'enabled_stage'):
            assert package[key].startswith(folder), (key, package[key])
        for key, suffix in [('inbox', '.incoming'), ('load_request', '.load'), ('disable_request', '.stop')]:
            assert package[key] == '/data/chaos/cube-' + package['id'] + suffix
        native = package.get('deployment')
        digest = native['sha256'] if native else package['module_sha256']
        assert package['module_path'] == folder + digest + ('.n67b' if native else '.ko')
    print(f'{target}: {len(allowed)} exact-target Cubes match gitlinks, approvals and watchface assets')


if __name__ == '__main__':
    from build import discover_targets
    for target in discover_targets():
        verify(target)
