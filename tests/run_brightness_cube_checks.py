#!/usr/bin/env python3
"""Run the built brightness Cube and Core on ARM; model hardware callbacks.

The independent run_brightness_firmware_checks.py exercises actual AP entries.
This probe verifies deployment, shared UI, host scope, preset/auto calls and stop.
"""
import argparse
import hashlib
import json
from pathlib import Path
import struct
import tomllib
from unicorn import UC_HOOK_CODE
from unicorn.arm_const import UC_ARM_REG_R0, UC_ARM_REG_PC, UC_ARM_REG_LR
from run_official_cube_checks import MultiCubeProbe
from run_n67_cube_checks import IntakeMachine

ROOT = Path(__file__).resolve().parents[1]


def verify(ap, build):
    report = json.loads((build / 'build-report.json').read_text())
    assert hashlib.sha256(ap).hexdigest() == report['firmware_ap_sha256']
    packages = report['cube_intake']['packages']
    module = next(p for p in packages if p['id'] == 'brightness')
    n67 = report['device_id'] == 'n67'
    if n67:
        m = IntakeMachine(ap, module['module_path'])
        assert m.stage({'n67-stage1.bin': (build / 'assets/n67-stage1.bin').read_bytes()},
                       (build / 'assets/chaos_core.n67b').read_bytes())[0] == 0
        m.phase='ui'; m.owner(True); m.cpu.mem_write(0x20003000,b'R')
        assert m.call(m.words(m.driver+12)[0],0,0x20003000,1) == 1
        assert m.advance() == 1_000_000
    else:
        m = MultiCubeProbe(ap, packages)
        m.boot((build / 'chaos_core.ko').read_bytes())
    m.worker_instruction_budget = 60_000_000
    key = (lambda value: value) if n67 else (lambda value: value.encode())
    m.files[key(module['inbox'])] = (build / module['artifact']).read_bytes()
    assert m.advance() == 1_000_000
    m.files[key(module['load_request'])] = b'1'
    assert m.advance() == 1_000_000
    m.tick(150)
    assert m.advance() == 1_000_000
    assert m.files[key(module['load_result'])] == b'active\n'
    symbols = {s['name']:s['address'] for s in tomllib.loads(
        (ROOT / 'firmwares' / report['target_id'] / 'symbols/brightness.toml').read_text())['symbol']}
    state = symbols['brightness_state']
    m.cpu.mem_write(state + 28, struct.pack('<i', 3))
    m.cpu.mem_write(state + 16, struct.pack('<I', 317))
    m.cpu.mem_write(state + 4, b'\1')
    operations = []

    def hardware(cpu, address, size, data):
        value = cpu.reg_read(UC_ARM_REG_R0)
        if address == symbols['brightness_apply'] & ~1:
            operations.append(('nit', value))
            cpu.mem_write(state + 16, struct.pack('<I', value))
        elif address == symbols['brightness_auto_set'] & ~1:
            operations.append(('auto', value))
            cpu.mem_write(state + 4, bytes([value]))
            # Model native auto-off falling back to a stale manual zero.
            if not value: cpu.mem_write(state + 16, bytes(4))
        else:
            return
        cpu.reg_write(UC_ARM_REG_PC, cpu.reg_read(UC_ARM_REG_LR))
    if n67:
        # This model dispatches every symbol by name. Delegate the two new
        # hardware boundaries to this probe rather than the generic GUI model.
        for name in ('brightness_apply', 'brightness_auto_set'):
            m.functions.pop(symbols[name] & ~1, None)
    m.cpu.hook_add(UC_HOOK_CODE, hardware)
    root = m.mount(3)
    m.select('亮度')

    def under(handle):
        while handle in m.nodes:
            if handle == root: return True
            handle = m.nodes[handle]['parent']
        return False

    def label(title):
        handle, = [handle for handle, node in m.nodes.items() if node['text'] == title and under(handle)]
        return m.nodes[handle]

    def visible(title):
        return any(node['text'] == title and under(handle) for handle,node in m.nodes.items())

    assert all(visible(s) for s in ('亮度','当前亮度','317nit','600nit','1200nit','自定义','自动亮度'))
    assert not visible('2000nit')
    # Same component geometry as Figma, with 2000nit removed and no extra badge.
    cards = [m.nodes[label(s)['parent']] for s in ('当前亮度','600nit','1200nit','自定义','自动亮度')]
    assert [c['size'] for c in cards] == [(324,112)] + [(324,106)] * 4
    assert [c['style'][8] for c in cards] == [6,126,240,354,469]
    assert cards[3]['events']
    assert not operations
    m.select('600nit')
    assert visible('600nit') and operations == [('nit',600)]
    m.select('1200nit')
    assert operations[-1] == ('nit',1200) and bytes(m.cpu.mem_read(state+4,1)) == b'\1'
    m.select('自动亮度')
    assert operations[-2:] == [('auto',0),('nit',1200)]
    assert bytes(m.cpu.mem_read(state+16,4)) == struct.pack('<I',1200)
    m.select('自动亮度')
    assert operations[-1] == ('auto',1)
    # Core rejects unavailable drivers and UI reports failure without changing target.
    m.cpu.mem_write(state+28, struct.pack('<i',-1))
    before = len(operations)
    m.select('600nit')
    assert visible('设置失败') and len(operations) == before
    m.cpu.mem_write(state+28, struct.pack('<i',3))
    # Current failure rendering makes presets unavailable until the next mount.
    back, = [handle for handle,node in m.nodes.items() if node['events'] and node.get('size') == (72,72) and under(handle)]
    m.click(back); m.tick(150); m.select('亮度'); m.select('600nit')
    assert not visible('设置失败') and operations[-1] == ('nit',600)
    # Stopping while open removes its UI; no firmware writes during deactivate.
    before = list(operations)
    m.files[key(module['disable_request'])] = b'1'
    assert m.advance() == 1_000_000
    m.tick(150)
    assert m.advance() == 1_000_000
    assert operations == before and not visible('当前亮度')
    assert m.files[key(module['load_result'])] == b'disabled\n'
    print(report['target_id'] + ': brightness Cube shared layout, presets, auto, numeric custom entry, failure and stop passed')


if __name__ == '__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('ap',type=Path); parser.add_argument('build',type=Path)
    args=parser.parse_args(); verify(args.ap.read_bytes(),args.build)
