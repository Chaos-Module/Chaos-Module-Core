#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Drive the P67 Core and the packaged ARM Cube with synthetic apps only."""
import argparse
import hashlib
import json
from pathlib import Path
import struct
import tomllib

from unicorn import UC_HOOK_CODE
from unicorn.arm_const import UC_ARM_REG_SP

from p67_tools_probe import ToolsProbe
from run_p67_stock_module_checks import ROOT, SCRATCH, TARGET

MOD = "application_management"
VISIBLE = b"/data/apps.json"
HIDDEN = VISIBLE + b"_hide"
CHAOS = b"/data/chaos/"
KEEP, EXCL, MODE = (CHAOS + b"appmgr_" + suffix for suffix in (b"keep.bin", b"excl.bin", b"apply.cfg"))
JOURNAL = CHAOS + b"apps.commit"
PREPARE = CHAOS + b"apps.prepare"
SCOPE = CHAOS + b"appmgr_scope.bin"
LIVE = {VISIBLE, HIDDEN, KEEP, EXCL, MODE, SCOPE}
STAGED = {CHAOS + b"apps-" + key + suffix for key in (b"visible", b"hidden", b"keep", b"exclude", b"mode", b"scope")
          for suffix in (b".next", b".before")} | {PREPARE}
FILES = LIVE | STAGED | {JOURNAL}
DEMO = b"/data/app/com.example.clock"
NAMES = ["Clock", "Notes", "Music", "Protected"]


def package(name):
    return "com.example." + name.lower()


def apps(data):
    return [row["package"] for row in json.loads(data)["InstalledApps"]]


class Watch(ToolsProbe):
    """All storage and launch operations are local to this in-memory fixture."""

    extent_reads = 0

    def gui(self, name, a, b, c, d):
        if name == "lv_obj_get_scroll_bottom":
            self.extent_reads += 1
        return super().gui(name, a, b, c, d)

    def put(self, ptr, *values):
        self.cpu.mem_write(ptr, struct.pack("<" + "I"*len(values), *values))

    def open(self, pointer, flags):
        path = self.name(pointer)
        if path == VISIBLE:
            self.catalog_reads += 1
        if path.startswith(DEMO):
            self.detail_opens += 1
        return super().open(pointer, flags)

    def start(self, build, packages):
        self.catalog_reads = self.detail_opens = 0
        self.worker_instruction_budget = 300_000_000
        self.commands = []
        self.pending_context = None
        self.fault = None
        self.entries = {}
        self.native = {}
        self.managed.update(STAGED)
        self.directories.update({b"/data/app", DEMO, DEMO+b"/js"})
        self.files[DEMO+b"/app.js"] = bytes(1024)
        for i in range(32):
            self.files[DEMO+b"/js/"+str(i).encode()] = bytes(16)
        self.syms = {s["name"]: s["address"]
                     for path in (ROOT/"firmwares"/TARGET/"symbols").glob("*.toml")
                     for s in tomllib.loads(path.read_text()).get("symbol", [])}
        for key, fn in (("nuttx_fsync", self.sync), ("quickapp_info", self.info),
                        ("quickapp_context", self.context), ("quickapp_launch", self.launch),
                        ("quickapp_uninstall", self.remove), ("app_launcher_remove", self.drop_icon),
                        ("quickapp_register", self.register)):
            address = self.syms[key] & ~1
            if address not in self.services:
                self.cpu.hook_add(UC_HOOK_CODE, self.run_service, begin=address, end=address)
            self.services[address] = fn
        # Firmware-owned list, proxy and vtable. The separate ABI test exercises
        # the actual stock query instructions. Here the services are simulated.
        self.head = head = 0x20130000
        self.put(self.syms["theme_registry"], head)
        self.put(self.syms["theme_registry"]+24, head+0x100)
        for offset in (4, 12, 88):
            self.put(head+0x100+offset, self.syms["quickapp_context"])
        self.put(self.syms["quickapp_proxy_slot"], head+0x200)
        self.cpu.mem_write(self.syms["quickapp_next_id"], struct.pack("<H", 0x3A0))
        rows = []
        for i, title in enumerate(NAMES + ["Native"]):
            name = package(title)
            key = name.encode()
            ptr = head + 0x400*(i+1)
            record, ctx = ptr+0x80, ptr+0x240
            self.cpu.mem_write(record, key+b"\0")
            self.cpu.mem_write(record+128, title.encode()+b"\0")
            self.cpu.mem_write(record+192, b"2.1\0")
            fingerprint = bytes(range(i+1, i+21))
            self.cpu.mem_write(record+268, fingerprint)
            self.put(ctx+4, record)
            self.put(ptr+8, record)
            self.put(ptr+16, 0x320+i)
            self.put(ptr+60, 0xA4)
            self.native[0x320+i] = ptr
            if title == "Native":
                continue
            self.entries[key] = (record, ctx, fingerprint)
            rows.append(dict(package=name, label=title, versionName="2.1", locked=title=="Protected",
                             fingerprint=fingerprint.hex(), extra={"retain": i}))
        self.relink()
        self.files[VISIBLE] = json.dumps(dict(schema=17, InstalledApps=rows)).encode()
        self.mount_tools(build, packages, [MOD], page=0)
        assert self.nodes[self.card("应用管理")]["style"][8] < self.nodes[self.card("更多")]["style"][8]
        self.event(self.card("应用管理"), 7)
        self.frame()
        self.settle()

    def settle(self):
        super().settle()
        # Navigation mounts offscreen status cards one per display tick.
        for _ in range(4):
            self.frame()

    def relink(self):
        chain = [self.head, *self.native.values(), self.head]
        for previous, current in zip(chain, chain[1:]):
            self.put(previous+4, current)
            self.put(current, previous)

    def lookup_app(self, ident):
        return self.native.get(ident, super().lookup_app(ident))

    def info(self, name, output):
        assert self.ui_phase
        if self.name(name) not in self.entries:
            return -1  # stock quickapp_info result for a missing package
        record, _, _ = self.entries[self.name(name)]
        self.put(output, record, record+128, record+128, record+192, record+268, 0, 0, 0, record, 0, 0)
        return 0

    def context(self, name):
        assert self.ui_phase
        if self.pending_context == self.name(name):
            return 0
        return self.entries[self.name(name)][1] if self.name(name) in self.entries else 0

    def register(self, ident, info):
        assert self.ui_phase and ident not in self.native
        record = self.words(info)[0]
        assert self.name(record) in self.entries
        self.native[ident] = record-0x80
        self.put(record-0x80+16, ident)
        self.relink()
        self.commands.append(("register", ident))
        return 0

    def drop_icon(self, ident):
        assert self.ui_phase and ident in self.native
        self.commands.append(("drop", ident))
        return 0

    def add_launcher(self, ident):
        if ident in self.native:
            assert self.ui_phase
            self.commands.append(("add", ident))
            return 0
        return super().add_launcher(ident)

    def identity(self, name, digest):
        key = self.name(name)
        assert self.ui_phase and self.entries[key][2] == self.cpu.mem_read(digest, 20)
        return key

    def launch(self, name, digest):
        self.commands.append(("launch", self.identity(name, digest)))
        return 0

    def remove(self, name, digest):
        key = self.identity(name, digest)
        self.commands.append(("remove", key))
        assert key.decode() in apps(self.files[VISIBLE])
        return 0

    def finish_remove(self, name, *, keep_proxy=False):
        # The mock native service owns deletion. No system data or host
        # filesystem is touched, even if the requested package goes missing.
        assert ("remove", name.encode()) in self.commands
        data = json.loads(self.files[VISIBLE])
        data["InstalledApps"] = [row for row in data["InstalledApps"] if row["package"] != name]
        self.files[VISIBLE] = json.dumps(data).encode()
        ident, = [i for i, node in self.native.items() if self.name(self.words(node+8)[0]) == name.encode()]
        del self.native[ident]
        self.relink()
        if not keep_proxy:
            del self.entries[name.encode()]

    def wait_removal(self):
        for _ in range(31):
            self.tick(150)
        self.settle()

    def sync(self, fd):
        assert self.ui_phase and self.handles[fd][0] in STAGED
        return 0

    def seek(self, fd, pad, offset, high):
        path = self.handles[fd][0]
        if path in FILES or path.startswith(DEMO):
            assert self.ui_phase
            whence = self.words(self.cpu.reg_read(UC_ARM_REG_SP))[0]
            assert whence in (0, 2)
            if whence == 2:
                assert not offset
                offset = len(self.files[path])
        return super().seek(fd, pad, offset, high)

    def read(self, fd, target, length):
        if self.handles[fd][0] in FILES:
            assert self.ui_phase
            length = min(length, 93)
        return super().read(fd, target, length)

    def rename(self, source, destination):
        path, dest = self.name(source), self.name(destination)
        if path not in STAGED:
            return super().rename(source, destination)
        assert self.ui_phase and dest in LIVE | {JOURNAL}
        if self.fault == dest:
            self.fault = None
            return -5
        self.files[dest] = self.files.pop(path)
        return 0

    def unlink(self, pointer):
        path = self.name(pointer)
        if path not in FILES:
            return super().unlink(pointer)
        assert self.ui_phase
        if self.files.pop(path, None) is None:
            self.put(SCRATCH+0x200, 2)
            return -1
        return 0

    def back(self):
        self.header(6)

    def confirm(self):
        self.header(258)

    def texts(self):
        return [n["text"].replace("\n", "") for h, n in self.nodes.items() if self.under(h) and n["text"]]

    def press(self, label, pos=0):
        rows = [h for h in self.cards(label) if self.nodes[h]["events"]]
        assert len(rows) > pos, (label, pos, self.texts())
        self.tap(rows[pos])

    def header(self, x):
        h, = [h for h, n in self.nodes.items() if self.under(h) and n["events"] and n.get("size") == (72, 72)
              and n["style"].get(7) == x and n["style"].get(8) == 6]
        self.tap(h)


def verify(ap, build):
    report = json.loads((build/"build-report.json").read_text())
    assert report["target_id"] == TARGET == "p67-3.101.043"
    assert hashlib.sha256(ap).hexdigest() == report["firmware_ap_sha256"]
    packages = report["cube_intake"]["packages"]
    m = Watch(ap, packages)
    m.start(build, packages)
    assert set(NAMES).issubset(m.texts()), m.texts()
    assert m.nodes[m.card("Clock")]["size"] == (324, 187)
    assert m.nodes[m.card("显示中")]["size"] == (148, 58)
    # Interleave the 150ms owner tick with real 16ms motion frames. A size
    # refresh used to destroy the outgoing list before the spring settled.
    m.catalog_reads = m.detail_opens = 0
    m.event(m.card("Clock"), 7)
    m.frame()
    assert m.catalog_reads == 0 and m.detail_opens == 0
    assert "正在计算" in m.texts()
    outgoing = set(m.nodes)
    front_id, = (h for h, n in m.nodes.items() if n.get("size") == (336, 480)
                 and n["style"].get(7) == 336)
    front = m.nodes[front_id]
    # Both real headers must travel with their own canvas and hit targets.
    def header(surface, title):
        children = [n for n in m.nodes.values() if n["parent"] == surface]
        assert any(n["text"] == title for n in children)
        assert any(n.get("size") == (72, 72) and n["events"] for n in children)

    header(front_id, "应用详情")
    for frame in range(1, 13):
        m.frame()
        shade, = (n for n in m.nodes.values() if n.get("size") == (336, 480)
                  and 0 < n["style"].get(33, 0) < 148)
        header(shade["parent"], "应用管理")
        rear = m.nodes[shade["parent"]]
        clip = m.nodes[rear["parent"]]
        assert front["size"] == rear["size"] == clip["size"] == (336, 480)
        left = (clip["style"][7] + 2**31) % 2**32 - 2**31
        assert left + 336 == front["style"][7]
        assert abs(3 * (left + rear["style"][7]) - left) <= 2
        if frame in (4, 12):
            m.tick(150)
            assert m.catalog_reads == 0 and m.detail_opens == 0
            assert outgoing <= m.nodes.keys()
            assert any(entry[1] == 8 for entry in m.timers.values())
    m.frame(4000)
    for _ in range(16):
        m.settle()
        if "正在计算" not in m.texts():
            break
    assert m.catalog_reads > 0 and m.detail_opens > 0
    assert {"应用详情", "1.5 KB", "2.1"}.issubset(m.texts()), m.texts()
    m.press("打开应用")
    assert m.commands == [("launch", package("Clock").encode())]
    m.back()
    print("ARM applications: measured status cards, bounded directory size, detail and native launch passed.")

    original = m.files[VISIBLE]
    clock, notes, music, protected = map(package, NAMES)
    # Simulate a duplicate introduced by a second installer. Read-only
    # details retain a bounded size scan but expose no mutation controls.
    m.press("Clock")
    damaged = json.loads(original)
    damaged["InstalledApps"].append(damaged["InstalledApps"][0])
    m.files[VISIBLE] = json.dumps(damaged).encode()
    m.catalog_reads = 0
    m.back()
    assert m.catalog_reads == 0
    m.tick(150)
    assert m.catalog_reads > 0
    assert "重复包名已合并显示" in m.texts() and m.texts().count("Clock") == 1
    assert not m.cards("深度隐藏") and not m.cards("批量操作->")
    m.press("Clock")
    assert m.cards("只读模式") and not m.cards("卸载应用") and not m.cards("打开应用")
    m.back()
    m.files[VISIBLE] = json.dumps({"InstalledApps": [
        {"package": f"app.extra{i}", "label": f"Item{i}"} for i in range(65)
    ]}).encode()
    oversized = m.files[VISIBLE]
    m.press("刷新列表")
    assert "仅显示前64个应用" in m.texts(), m.texts()
    assert "下一页" not in m.texts() and "上一页" not in m.texts()
    viewport = m.nodes[m.card("Item3")]["parent"]
    reads = m.catalog_reads

    def move(start, forward):
        shared = m.card(f"Item{start if forward else start+3}")
        m.nodes[viewport].update(scroll_y=1750 if forward else 0,
                                 scroll_bottom=30 if forward else 1400)
        before = m.extent_reads
        m.event(viewport, 12)
        # Overlay and prefetch share a sample; recheck only on a later timer.
        assert m.extent_reads == before + 1
        assert shared in m.nodes
        m.frame()
        assert m.card(f"Item{start if forward else start+3}") == shared
        assert {t for t in m.texts() if t.startswith("Item")} == {
            f"Item{i}" for i in range(start, min(start + 8, 64))}, m.texts()
        assert m.catalog_reads == reads and m.files[VISIBLE] == oversized

    for start in range(3, 58, 3):
        move(start, True)
    for start in range(54, -1, -3):
        move(start, False)
    print("ARM continuous list: 64 apps, 38 refills, one extent read/event, retained shared cards, no catalog rereads.")
    m.files[VISIBLE] = original
    for bad in (b"", b'{"InstalledApps":['):
        m.files[HIDDEN] = bad
        m.press("刷新列表")
        assert m.cards("只读模式") and set(NAMES).issubset(m.texts()), m.texts()
        assert m.files.pop(HIDDEN) == bad and m.files[VISIBLE] == original
    mixed = json.loads(original)
    mixed["InstalledApps"].insert(1, {"package": "../unsafe"})
    mixed["InstalledApps"].append({"package": "org.variant", "locked": 1})
    m.files[VISIBLE] = json.dumps(mixed).encode()
    m.press("刷新列表")
    assert set(NAMES + ["org.variant", "部分应用记录格式不兼容"]).issubset(m.texts()), m.texts()
    assert not m.cards("深度隐藏") and not m.cards("批量操作->")
    m.files[VISIBLE] = b'{"InstalledApps":['
    m.press("刷新列表")
    assert m.cards("只读模式") and m.cards(clock) and not m.cards(package("Native")), m.texts()
    m.press(clock)
    assert m.cards("只读模式") and not m.cards("打开应用") and not m.cards("卸载应用")
    m.back()
    m.press("系统应用")
    assert m.cards(package("Native")), m.texts()
    m.back()
    assert m.files[VISIBLE] == b'{"InstalledApps":[' and len(m.commands) == 1
    m.files[VISIBLE] = original
    print("ARM applications: isolated malformed rows, hidden source and registry fallback passed.")
    m.files[EXCL] = b"bad"
    m.press("刷新列表")
    assert "隐藏或排除配置异常" in m.texts() and m.files.pop(EXCL) == b"bad"
    m.press("刷新列表")
    assert not m.cards("只读模式") and m.cards("深度隐藏")
    assert m.files[VISIBLE] == original and not m.files.keys() & STAGED
    print("ARM applications: duplicate, 65-entry and damaged preference catalogs stayed read-only.")

    # A failed second rename rolls the first one back without touching icons.
    m.fault = HIDDEN
    m.press("显示中")
    assert m.files[VISIBLE] == original and HIDDEN not in m.files and JOURNAL not in m.files
    assert len(m.commands) == 1, m.commands
    m.press("显示中")
    assert apps(m.files[VISIBLE]) == [notes, music, protected], m.texts()
    assert apps(m.files[HIDDEN]) == [clock]
    assert m.words(m.native[0x320]+60)[0] == 0xA5
    assert json.loads(m.files[VISIBLE])["schema"] == 17
    # Model a registry rebuild after deep hiding. No fabricated identity
    # may be used to republish the missing quick app.
    del m.native[0x320]
    m.relink()
    m.press("已隐藏")
    assert m.commands[-3:] == [("register", 0x3A0), ("drop", 0x3A0), ("add", 0x3A0)], m.commands
    assert clock in apps(m.files[VISIBLE]) and not apps(m.files[HIDDEN])
    m.press("深度隐藏")
    assert m.files[MODE] == b"21"
    m.press("显示中")
    first = apps(m.files[VISIBLE])[0]
    assert first.encode() in m.files[KEEP] and not apps(m.files[HIDDEN])
    assert m.files[KEEP].startswith(b"KH01")
    # Force a same-address launcher refresh while the Cube stays active.
    ident = m.commands[-1][1]
    m.put(m.native[ident]+60, 0xA4)
    m.pending_context = first.encode()
    for _ in range(21):
        m.tick(150)
    assert m.words(m.native[ident]+60)[0] == 0xA4
    m.pending_context = None
    for _ in range(21):
        m.tick(150)
    assert m.words(m.native[ident]+60)[0] == 0xA5
    m.press("重新应用隐藏")
    assert m.commands[-1] == ("drop", ident)
    m.press("已隐藏")
    assert first.encode() not in m.files[KEEP] and m.commands[-1] == ("add", ident)
    m.press("系统应用")
    assert package("Native") in m.texts() and "卸载应用" not in m.texts(), m.texts()
    m.back()
    print("ARM applications: rollback, mode migration, signed re-registration and read-only native list passed.")

    m.press("未排除")
    assert first.encode() in m.files[EXCL] and m.files[EXCL].startswith(b"EX02")
    m.press("批量操作->")
    m.press("全选")
    assert "已选 2 / 2" in m.texts(), m.texts()
    assert first not in m.texts() and protected not in m.texts(), m.texts()
    m.press("隐藏选中")
    assert first.encode() not in m.files[KEEP] and protected.encode() not in m.files[KEEP]
    others = {clock, notes, music} - {first}
    assert all(k.encode() in m.files[KEEP] for k in others)
    m.press("全选")
    m.press("显示选中")
    assert not any(k.encode() in m.files[KEEP] for k in others)
    print("ARM applications: exclusion, protected rows, bulk hide and restore passed.")
    m.press("全选")
    m.press("删除选中")
    assert any("2 个应用" in s for s in m.texts()), m.texts()
    m.back()
    assert not any(op == "remove" for op, _ in m.commands)
    m.press("删除选中")
    m.files[VISIBLE] += b" "
    m.confirm()
    assert not any(op == "remove" for op, _ in m.commands), m.commands
    assert "应用列表已更新，请重新选择" in m.texts(), m.texts()
    m.press("全选")
    m.press("删除选中")
    m.confirm()
    assert {key.decode() for op, key in m.commands if op == "remove"} == others, m.commands
    assert not (JOURNAL in m.files or STAGED.intersection(m.files))
    assert not any(path in FILES for path, _ in m.handles.values())
    print("ARM applications: cancellation, stale confirmation and exact batch handoff passed.")
    assert {"系统正在卸载", "返回列表"}.issubset(m.texts()), m.texts()
    removed, retained = sorted(others)
    m.finish_remove(removed)
    m.wait_removal()
    assert "已卸载 1，未确认 1" in m.texts(), m.texts()
    m.press("返回列表")
    assert retained in m.texts() and removed not in m.texts(), m.texts()
    assert first.encode() in m.files[EXCL]
    print("ARM applications: original selection survives a reordered, partially removed native catalog.")

    # A stale native fingerprint may never authorize a removal, even if
    # the UI confirmed the current JSON revision.
    title, = [title for title in NAMES if package(title) == first]
    m.press(title)
    record, _, fingerprint = m.entries[first.encode()]
    m.cpu.mem_write(record+268, bytes(20))
    m.press("卸载应用")
    m.confirm()
    assert len([op for op, _ in m.commands if op == "remove"]) == 2, m.commands
    assert "应用列表已更新，请重新选择" in m.texts(), m.texts()
    m.cpu.mem_write(record+268, fingerprint)
    m.back()
    m.press("深度隐藏")
    m.press(title)
    m.press("隐藏应用")
    assert apps(m.files[HIDDEN]) == [first]
    m.press("卸载应用")
    m.confirm()
    assert m.commands[-1] == ("remove", first.encode())
    assert first in apps(m.files[VISIBLE]) and first.encode() in m.files[KEEP]
    assert first.encode() in m.files[EXCL]
    m.wait_removal()
    assert "已卸载 0，未确认 1" in m.texts(), m.texts()
    assert apps(m.files[HIDDEN]) == [first] and first not in apps(m.files[VISIBLE])
    assert first.encode() in m.files[EXCL]
    print("ARM applications: changed signature rejected, timeout restored deep hiding and exclusions.")

    m.press("返回列表")
    m.press(title)
    m.press("卸载应用")
    m.confirm()
    m.finish_remove(first, keep_proxy=True)
    for _ in range(8):
        m.tick(150)
    m.settle()
    assert "系统正在卸载" in m.texts() and first.encode() in m.files[EXCL]
    del m.entries[first.encode()]
    m.wait_removal()
    assert "已卸载 1" in m.texts(), m.texts()
    assert all(first.encode() not in m.files[p] for p in (EXCL, KEEP, VISIBLE, HIDDEN))
    m.press("返回列表")
    assert title not in m.texts() and package("Protected") in m.texts()
    assert not (JOURNAL in m.files or STAGED.intersection(m.files))
    assert not any(path in FILES for path, _ in m.handles.values())
    print("ARM applications: preferences released only after both registries and the catalog agreed.")

    # The owner may be deactivated while the native operation is outstanding.
    # A stale timer must never mutate the catalog or enter the retired Cube.
    title, = [title for title in NAMES if package(title) == retained]
    m.press(title)
    m.press("隐藏应用")
    m.press("卸载应用")
    m.confirm()
    assert retained in apps(m.files[VISIBLE]) and retained.encode() in m.files[KEEP]
    m.request(MOD, "disable_request")
    count = len(m.commands)
    m.wait_removal()
    assert len(m.commands) == count and retained in apps(m.files[VISIBLE])
    assert not any(path in FILES for path, _ in m.handles.values())
    pkg = m.catalog[MOD]
    m.files[pkg["inbox"].encode()] = (build/pkg["artifact"]).read_bytes()
    assert m.advance() == 1_000_000
    m.request(MOD)
    for _ in range(4):
        m.tick(150)
    assert apps(m.files[HIDDEN]) == [retained] and retained not in apps(m.files[VISIBLE])
    assert retained.encode() not in m.files[KEEP] and len(m.commands) == count
    print("ARM applications: late native context, owner teardown and interrupted removal recovery passed.")



if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run with Python assertions enabled")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    parser.add_argument("build", type=Path)
    args = parser.parse_args()
    verify(args.ap.read_bytes(), args.build)
