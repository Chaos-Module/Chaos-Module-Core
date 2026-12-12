"""Compare current declarations with the complete official build and installer."""
import hashlib
import json
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from toolchain.cube_modules import discover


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
    for collection in (compiled['modules'], packages):
        assert sorted(p['id'] for p in collection) == sorted(allowed)
    assets = intake / 'watchface/_Lua'
    assert {p.name for p in assets.glob('*.cube')} == {f'cube-{name}.cube' for name in allowed}
    for item in compiled['modules']:
        module = allowed[item['id']]
        assert item['source_commit'] == module['revision']
        assert target in item['supported_targets'] == module['supported_targets']
    for package in packages:
        asset = assets / ('cube-' + package['id'] + '.cube')
        assert hashlib.sha256(asset.read_bytes()).hexdigest() == package['package_sha256']
        assert package['ap_sha256'] == report['firmware_ap_sha256']
    print(f'{target}: {len(allowed)} exact-target Cubes match gitlinks, approvals and watchface assets')


if __name__ == '__main__':
    for profile in sorted((ROOT / 'firmwares').glob('*/profile.toml')):
        verify(profile.parent.name)
