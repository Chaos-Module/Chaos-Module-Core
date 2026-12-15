#!/usr/bin/env python3
"""Exercise the production ARM editor, catalog, persistence and pointer callbacks.

The original P67 loader runs under Unicorn. The GUI, pointer, time and VFS
are models. The second launch uses a new machine and only the saved bytes.
"""
import argparse
import hashlib
import json
from pathlib import Path
import struct
import zlib

from run_official_cube_checks import MultiCubeProbe

LAYOUT = b"/data/chaos/cards.v1"
NEW = LAYOUT + b".new"
MODULES = ("brightness", "date_settings", "file_management", "resource_monitor")


class Probe(MultiCubeProbe):
    fault = None

    def create_timer(self, callback, period, context):
        if period != 30:
            return super().create_timer(callback, period, context)
        assert self.ui_phase and callback & 1 and context == 0
        h = self.alloc(4)
        self.timers[h] = (callback, period)
        return h

    def read(self, fd, target, length):
        path, _ = self.handles[fd]
        if path in (LAYOUT, NEW):
            length = min(length, 29)
        return super().read(fd, target, length)

    def write(self, fd, source, length):
        path, off = self.handles[fd]
        if path == NEW:
            assert self.ui_phase
            if self.fault == "short" and off:
                return 0
        n = super().write(fd, source, length)
        if path == NEW and self.fault == "corrupt" and not off:
            self.files[NEW] = b"?" + self.files[NEW][1:]
        return n

    def rename(self, source, dest):
        if self.name(source) != NEW:
            return super().rename(source, dest)
        assert self.name(dest) == LAYOUT and self.ui_phase
        if self.fault == "rename":
            return -1
        self.files[LAYOUT] = self.files.pop(NEW)
        return 0

    def unlink(self, pointer):
        if self.name(pointer) != NEW:
            return super().unlink(pointer)
        assert self.ui_phase
        self.files.pop(NEW, None)
        return 0

    def request(self, ident, key="load_request"):
        pkg = self.catalog[ident]
        self.files[pkg[key].encode()] = b"1"
        assert self.advance() == 1_000_000
        self.tick(150)
        assert self.advance() == 1_000_000
        expect = b"active\n" if key == "load_request" else b"disabled\n"
        assert self.files[pkg["load_result"].encode()] == expect

    def start(self, build, packages, layout=None):
        self.managed.add(NEW)
        self.directories.add(b"/data/chaos")
        self.catalog = {pkg["id"]: pkg for pkg in packages}
        if layout is not None:
            self.files[LAYOUT] = layout
        self.boot((build / "chaos_core.ko").read_bytes())
        for ident in MODULES:
            pkg = self.catalog[ident]
            body = (build / pkg["artifact"]).read_bytes()
            assert hashlib.sha256(body).hexdigest() == pkg["package_sha256"]
            self.files[pkg["inbox"].encode()] = body
        assert self.advance() == 1_000_000
        for ident in MODULES:
            self.request(ident)
        self.root = self.mount(3)

    def under(self, handle):
        while handle in self.nodes:
            if self.nodes[handle]["flags"] & 1:
                return False
            if handle == self.root:
                return True
            handle = self.nodes[handle]["parent"]
        return False

    def cards(self, name):
        result = [n["parent"] for h, n in self.nodes.items()
                  if self.under(h) and n["text"].replace("\n", "") == name]
        return sorted(result, key=lambda h: self.nodes[h]["style"].get(8, 0))

    def card(self, name, pos=0):
        rows = self.cards(name)
        assert len(rows) > pos, (name, [n["text"] for h, n in self.nodes.items()
                                         if n["text"] and self.under(h)])
        return rows[pos]

    def y(self, row):
        return self.nodes[row]["style"][8]

    def settle(self):
        self.tick(150)
        self.frame(4000)
        self.frame(4000)

    def tap(self, h):
        self.click(h)
        self.settle()

    def corner(self, row, left):
        targets = [h for h, n in self.nodes.items() if n["parent"] == row
                   and n.get("size") == (46, 46) and (n["style"][7] < 50) == left]
        assert len(targets) == 1
        self.tap(targets[0])

    def begin(self, row, hold=True):
        self.pointer = (153, 197)
        self.event(row, 1)
        assert any(rate == 30 for _, rate in self.timers.values())
        if hold:
            self.milliseconds += 390
            self.tick(30)
            parent = self.nodes[row]["parent"]
            assert self.nodes[parent]["scroll_dir"] == 0

    def end(self, row, release=True):
        parent = self.nodes[row]["parent"]
        self.event(row, 8 if release else 3)
        assert self.nodes[parent]["scroll_dir"] == 12
        assert not any(rate == 30 for _, rate in self.timers.values())
        self.settle()

    def drag(self, row, dest):
        parent = self.nodes[row]["parent"]
        scroll = self.nodes[parent].get("scroll_y", 0)
        self.pointer = (151, self.y(row) + 66 - scroll)
        self.event(row, 1)
        self.milliseconds += 390
        self.tick(30)
        self.pointer = (151, self.y(dest) + (75 if self.y(row) < self.y(dest) else 20) - scroll)
        self.event(row, 2)
        self.end(row)

    def check_saved(self):
        raw = self.files[LAYOUT]
        magic, count, crc = struct.unpack_from("<4sII", raw)
        assert magic == b"CCL1" and len(raw) == 12 + 40 * count
        assert crc == zlib.crc32(raw[12:])
        assert not any(path in (LAYOUT, NEW) for path, _ in self.handles.values())
        assert NEW not in self.files
        return raw


def check(ap, build):
    report = json.loads((build / "build-report.json").read_text())
    assert report["target_id"] == "p67-3.101.043"
    assert hashlib.sha256(ap).hexdigest() == report["firmware_ap_sha256"]
    packages = report["cube_intake"]["packages"]
    m = Probe(ap, packages)
    m.start(build, packages)
    edit = m.card("编辑")
    assert m.nodes[edit]["size"] == (136, 60) and m.nodes[edit]["style"][7] == 100
    m.tap(edit)
    assert all(m.cards(t) for t in ("更多", "已隐藏", "主页", "完成", "拖到这里隐藏"))
    r = m.card("亮度")
    m.begin(r, False)
    m.pointer = (153, 156)
    m.event(r, 2)
    m.end(r)
    assert LAYOUT not in m.files
    m.begin(r)
    m.pointer = (157, 380)
    m.event(r, 2)
    m.end(r, False)
    assert LAYOUT not in m.files
    m.drag(m.card("亮度"), m.card("日期设置"))
    assert m.y(m.card("日期设置")) < m.y(m.card("亮度"))
    saved = m.check_saved()
    for fault in ("short", "corrupt", "rename"):
        m.fault = fault
        m.corner(m.card("亮度"), True)
        assert m.cards("保存失败") and len(m.cards("亮度")) == 1
        assert m.check_saved() == saved
    m.fault = None
    m.corner(m.card("亮度"), True)
    assert len(m.cards("亮度")) == 2 and m.cards("已在主页")
    m.drag(m.card("亮度", 1), m.card("CPU占用"))
    assert m.y(m.card("亮度", 1)) < m.y(m.card("CPU占用"))
    m.corner(m.card("日期设置"), False)
    assert m.cards("恢复")
    m.corner(m.card("日期设置"), True)
    assert not m.cards("恢复")
    r = m.card("文件管理")
    parent = m.nodes[r]["parent"]
    drop_center = m.y(m.card("拖到这里隐藏")) + 37
    m.nodes[parent]["scroll_bottom"] = 1500
    m.begin(r)
    m.pointer = (150, 470)
    m.event(r, 2)
    for _ in range(32):
        m.milliseconds += 30
        m.tick(30)
    assert m.nodes[parent]["scroll_y"] + 470 == drop_center
    m.end(r)
    assert m.cards("恢复")
    m.tap(m.card("完成"))
    assert not m.cards("文件管理") and m.cards("编辑")
    saved = m.check_saved()
    m.request("brightness", "disable_request")
    m.settle()
    assert not m.cards("亮度") and saved == m.check_saved()
    pkg = m.catalog["brightness"]
    m.files[pkg["inbox"].encode()] = (build / pkg["artifact"]).read_bytes()
    assert m.advance() == 1_000_000
    m.request("brightness")
    m.settle()
    assert m.y(m.card("日期设置")) < m.y(m.card("亮度"))
    print("ARM editor: scroll, cancel, reorder, hide, restore, pin, I/O rollback and reactivation passed.")
    m = Probe(ap, packages)
    m.start(build, packages, saved)
    assert not m.cards("文件管理")
    assert m.y(m.card("日期设置")) < m.y(m.card("亮度"))
    m.tap(m.card("编辑"))
    assert m.y(m.card("亮度", 1)) < m.y(m.card("CPU占用"))
    m.corner(m.card("亮度", 1), False)
    assert len(m.cards("亮度")) == 1 and not m.cards("已在主页")
    assert saved != m.check_saved()
    r = m.card("亮度")
    m.begin(r)
    m.ui_phase = True
    m.call(m.words(m.pages[3] + 92)[0], m.pages[3])
    assert not any(rate == 30 for _, rate in m.timers.values())
    assert m.nodes[m.nodes[r]["parent"]]["scroll_dir"] == 12
    print("ARM editor: fresh boot, independent Home order, unpin and pause during drag passed.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    parser.add_argument("build", type=Path)
    args = parser.parse_args()
    check(args.ap.read_bytes(), args.build)
