# SPDX-License-Identifier: Apache-2.0
"""Exercise independent P67 launcher publication and the stock settings route."""
import hashlib
import json
import sys
from pathlib import Path
from unicorn import UC_HOOK_CODE
from p67_tools_probe import ToolsProbe

ap = Path(sys.argv[1]).read_bytes()
build = Path(sys.argv[2])
report = json.loads((build / 'build-report.json').read_text())
assert report['target_id'] == 'p67-3.101.043'
assert hashlib.sha256(ap).hexdigest() == report['firmware_ap_sha256']
image = (build / 'chaos_core.ko').read_bytes()
table = 0x200D3514
stock = ap[0xD0FB8C:0xD0FB8C + 40]
state = b'/data/chaos/settings.state'
trace = b'/data/chaos/settings.trace'


class EntryProbe(ToolsProbe):
    def add_launcher(self, app_id):
        self.icons.append(app_id)
        return super().add_launcher(app_id)

    def open(self, pointer, flags):
        if flags == 0x26 and self.name(pointer) in (state, trace):
            self.files[self.name(pointer)] = b''
        return super().open(pointer, flags)

    def configure(self, row, icon, label, secondary):
        assert self.string(label) == 'Chaos' and self.string(icon).endswith('/settings_chaos_icon.bin')
        return 0


def verify(settings, launcher, expect_icon):
    m = EntryProbe(ap, report['cube_intake']['packages'])
    m.icons = []
    m.managed.update((state, trace))
    m.directories.add(b'/data/chaos')
    m.files[b'/data/chaos/settings.cfg'] = bytes([settings])
    if launcher is not None:
        m.files[b'/data/chaos/launcher.cfg'] = launcher
    m.cpu.mem_write(table, stock)
    for addr, fn in [(0x0C5663A8, lambda a, b: 10),
                     (0x0C4C8514, lambda parent: m.node('settings', parent)),
                     (0x0C4C8560, m.configure)]:
        m.services[addr] = fn
        m.cpu.hook_add(UC_HOOK_CODE, m.run_service, begin=addr, end=addr)
    m.boot(image)
    assert m.app[0] and 0 in m.pages
    assert m.icons == ([m.app[0]] if expect_icon else [])
    m.tick(400)
    if not settings:
        assert m.cpu.mem_read(table, 40) == stock and state not in m.files
        return
    assert m.files[state] == b'\0'
    slots = m.words(table, 10)
    m.ui_phase = True
    assert m.call(slots[5], 1, 0) == 11
    assert m.call(slots[1], 1, 10, 0) == 0xfd
    row = m.call(slots[2], 1, 10, 0)
    m.click(row)
    assert m.navigation == [m.app[0] << 16]
    assert len(m.icons) == int(expect_icon)


verify(1, b'\0', False)
verify(0, b'\1', True)
verify(1, b'\1', True)
verify(1, None, True)
verify(1, b'\0\1', True)
print('PASS: settings-only click to page zero, launcher-only, both, missing and malformed config')
