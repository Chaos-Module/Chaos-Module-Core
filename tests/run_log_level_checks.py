# SPDX-License-Identifier: Apache-2.0
"""Exercise the built ARM Cube, Core and stock P67 setter with modeled UI/VFS."""
import hashlib
import json
import sys
from pathlib import Path
from p67_tools_probe import ToolsProbe

ap = Path(sys.argv[1]).read_bytes()
build = Path(sys.argv[2])
report = json.loads((build / 'build-report.json').read_text())
assert report['target_id'] == 'p67-3.101.043'
assert hashlib.sha256(ap).hexdigest() == report['firmware_ap_sha256']
intake = report['cube_intake']
packages = intake['packages'] + intake.get('detached', [])

config = b'/data/cube/log_level/settings/config.bin'
stage = b'/data/cube/log_level/settings/config.new'


class LogProbe(ToolsProbe):
    def rename(self, source, destination):
        if self.name(source) == stage:
            assert self.name(destination) == config
            self.files[config] = self.files.pop(stage)
            return 0
        return super().rename(source, destination)


m = LogProbe(ap, packages)
m.managed.add(stage)
address = 0x200C8958
m.cpu.mem_write(address, b'\x7f')
m.files[b'/data/chaos/log-level.cfg'] = b'LOG1\x05\xfa'
m.mount_tools(build, packages, ['log_level'])
assert m.cpu.mem_read(address, 1)[0] == 5
m.tap(m.card('日志级别'))
m.cpu.mem_write(address, b'\x41')
for label, expected in [('DEBUG', 193), ('全部关闭', 0), ('仅开启 EMERG', 1)]:
    m.tap(m.card(label))
    assert m.cpu.mem_read(address, 1)[0] == expected, label
    assert m.files[config] == b'LOG1' + bytes([expected, 255-expected])
assert m.files[b'/data/chaos/log-level.cfg'] == b'LOG1\x05\xfa'
print('PASS: LOG1 restore, live merge, presets and persisted mask')
