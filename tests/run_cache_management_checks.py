# SPDX-License-Identifier: Apache-2.0
"""Run the approved ARM Cube against a synthetic P67 filesystem."""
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
nested = b'/data/cache/nested'
busy = b'/data/log/busy'
trash = {nested + b'/a', b'/data/cache/b', b'/data/quickapp/cache/c', b'/data/offlinelog/d'}
protected = {b'/data/fitness/cache/unsynced', b'/data/offlinelog/Chaos-Shot-20261215-01.png',
             b'/data/offlinelog/chaos-rec-12345678-87654321.gif.part', busy}


class CacheProbe(ToolsProbe):
    def create_timer(self, callback, period, context):
        if period == 10000:
            handle = super().create_timer(callback, 16, context)
            self.timers[handle] = (callback, period)
            return handle
        return super().create_timer(callback, period, context)

    def seek(self, fd, pad, offset, high):
        path = self.handles[fd][0]
        if path in trash | protected:
            assert self.ui_phase and not offset and not high
            offset = len(self.files[path])
        return super().seek(fd, pad, offset, high)

    def unlink(self, pointer):
        if not self.ui_phase:
            return super().unlink(pointer)
        path = self.name(pointer)
        assert self.confirmed and path in trash | {busy}, path
        if path == busy:
            return -16
        del self.files[path]
        return 0

    def rmdir(self, pointer):
        if not self.ui_phase:
            return super().rmdir(pointer)
        assert self.confirmed and self.name(pointer) == nested
        assert not any(p.startswith(nested + b'/') for p in self.files)
        self.directories.remove(nested)
        return 0

    def header(self, x):
        button, = [h for h, n in self.nodes.items() if self.under(h) and n["events"]
                   and n.get("size") == (72, 72) and n["style"].get(7) == x
                   and n["style"].get(8) == 6]
        return button

    def prompt(self):
        primary = self.card('开始清理')
        assert self.nodes[primary]['style'][32] == 0xFF2478F5
        self.tap(primary)
        self.card('确认清理缓存和日志吗？删除后无法恢复')
        assert not self.cards('开始清理') and not self.cards('/data/cache')
        assert self.nodes[self.header(258)]['style'][32] == 0xFFF52427
        assert any(self.under(h) and n.get('size') == (128, 128)
                   and n['style'].get(7) == 104 and n['style'].get(8) == 146
                   for h, n in self.nodes.items())

    def wait_for(self, label):
        for _ in range(30):
            if self.cards(label):
                return
            self.frame()
        self.card(label)


m = CacheProbe(ap, packages)
m.confirmed = False
m.mount_tools(build, packages, ['cache_management'])
roots = {b'/data/cache', b'/data/quickapp', b'/data/quickapp/cache', b'/data/log', b'/data/offlinelog'}
m.directories.update(roots | {nested, b'/data/fitness', b'/data/fitness/cache'})
for path in trash | protected:
    m.files[path] = b'abc'
m.tap(m.card('缓存清理'))
m.wait_for('开始清理')
m.card('5 个文件 / 15 B')
m.prompt()
m.tap(m.header(6))
m.wait_for('开始清理')
# Both an idle result and a pending confirmation must survive suspension
# as a fresh read-only scan, with no stale destructive action.
for confirm in (False, True):
    if confirm:
        m.prompt()
    m.ui_phase = True
    for offset in (92, 80):
        m.call(m.words(m.pages[3] + offset)[0], m.pages[3])
    m.ui_phase = False
    m.wait_for('开始清理')
    assert not m.cards('确认清理缓存和日志吗？删除后无法恢复')
m.prompt()
m.tick(10000)
m.wait_for('开始清理')
assert not m.cards('确认清理缓存和日志吗？删除后无法恢复')
m.prompt()
m.confirmed = True
m.tap(m.header(258))
m.wait_for('已删除 4 个，失败 1')
m.card('4 个文件 / 12 B')
m.card('1 个文件 / 3 B')
assert protected <= m.files.keys() and not trash.intersection(m.files)
assert roots <= m.directories and nested not in m.directories
print('PASS: ARM blue primary, shared confirmation, scan, cancel, expiry, recursive cleanup, media, failure and rescan')
