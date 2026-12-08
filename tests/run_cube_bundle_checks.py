#!/usr/bin/env python3
"""Verify installer-bundled Cube packages deploy and start without a delivery.

The approved archive ships in the installer asset directory, so a fresh install
must reach `active` for every module the user left enabled, and a module whose
`cube-<id>.enabled` preference is `0` must stay off and undeployed.
"""
import argparse
import hashlib
import json
from pathlib import Path

from run_official_cube_checks import MultiCubeProbe
from run_n67_cube_checks import IntakeMachine


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('ap', type=Path)
    parser.add_argument('build', type=Path)
    args = parser.parse_args()
    report = json.loads((args.build / 'build-report.json').read_text())
    ap = args.ap.read_bytes()
    assert hashlib.sha256(ap).hexdigest() == report['firmware_ap_sha256']
    packages = report['cube_intake']['packages']
    assets = {item['id']: (args.build / 'assets' / item['bundled_asset']).read_bytes()
              for item in packages}
    for item in packages:
        assert item['bundled_asset'] and item['default_enabled'] is True, item['id']
        assert hashlib.sha256(assets[item['id']]).hexdigest() == item['package_sha256']
    n67 = report['device_id'] == 'n67'
    key = (lambda text: text) if n67 else (lambda text: text.encode())
    asset_dir = report['core_asset_directory']
    off = next(item for item in packages if item['id'] == 'resource_monitor')

    if n67:
        probe = IntakeMachine(ap, packages[0]['module_path'])
        probe.cpu.mem_write(0x200B5EF8, b'\x01')  # firmware default: palm on
    else:
        probe = MultiCubeProbe(ap, packages)
        probe.cpu.mem_write(0x2013F43A, b'\x01')
    for item in packages:
        probe.files[key(asset_dir + '/' + item['bundled_asset'])] = assets[item['id']]
    probe.files[key(off['enabled_path'])] = b'0'
    probe.worker_instruction_budget = 120_000_000
    if n67:
        assert probe.stage({'n67-stage1.bin': (args.build / 'assets/n67-stage1.bin').read_bytes()},
                           (args.build / 'assets/chaos_core.n67b').read_bytes())[0] == 0
        probe.phase = 'ui'
        probe.owner(True)
        probe.cpu.mem_write(0x20003000, b'R')
        assert probe.call(probe.words(probe.driver + 12)[0], 0, 0x20003000, 1) == 1
        assert probe.advance() == 1_000_000
    else:
        probe.boot((args.build / 'chaos_core.ko').read_bytes())
    for _ in range(8):
        probe.tick(150)
        assert probe.advance() == 1_000_000

    status = probe.files[key('/data/chaos/cube.status')]
    for item in packages:
        if item['id'] == off['id']:
            # A stored `0` preference keeps the module off; nothing is deployed.
            assert item['id'].encode() + b' disabled' in status, status
            assert key(off['published']) not in probe.files
        else:
            assert item['id'].encode() + b' active' in status, status
    # The deployment came from the installer asset, never from a phone delivery.
    files = next(item for item in packages if item['id'] == 'file_management')
    assert key(files['published']) in probe.files
    assert key(files['module_path']) in probe.files
    assert key(files['inbox']) not in probe.files
    assert probe.files[key(files['published'])] == assets['file_management']
    names = {node['text'] for node in probe.nodes.values() if node['text']}
    assert 'CPU占用' not in names
    print(f"{report['target_id']}: bundled Cube deployment, default enable and stored preference passed")


if __name__ == '__main__':
    main()
