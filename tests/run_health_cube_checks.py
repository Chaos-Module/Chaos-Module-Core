#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""P67 ARM Core, HealthDataEdit and keyboard with synthetic fitness state."""
import argparse
import hashlib
import json
import struct
import tomllib
from datetime import datetime, timedelta, timezone
from pathlib import Path

from unicorn import UC_HOOK_CODE
from unicorn.arm_const import UC_ARM_REG_SP

from p67_tools_probe import ToolsProbe

TARGET = "p67-3.101.043"
FIRMWARE = Path(__file__).resolve().parents[1] / "firmwares" / TARGET
MIDNIGHT = int(datetime(2026, 12, 12, tzinfo=timezone(timedelta(hours=8))).timestamp())
DATE = 20261212
BASE = b"/data/fitness/"
DAILY = BASE + b"cache/database/daily.db"
ALL = BASE + b"cache/database/allday.db"
VIGOR = BASE + b"view/vigor/20261212_vigor_v1\n"
HISTORY = BASE + b"view/sleep/view_sleep_v2"
STAGES = BASE + b"view/sleep/20261212_stage_for_ui"
TOPIC = b"/dev/uorb/app_data_update0"
STAGED = {b"/data/chaos/sleep-detail.stage": STAGES, b"/data/chaos/sleep-history.stage": HISTORY}
FIELDS = {DAILY: 76, ALL: 10, VIGOR: 24}
FILES = set(FIELDS) | {STAGES, HISTORY, TOPIC} | set(STAGED)


def word(data, at):
    return struct.unpack_from("<I", data, at)[0]


class Watch(ToolsProbe):
    now = MIDNIGHT + 43200
    locked = False
    fault = None

    def start(self, build, packages):
        self.notifications = []
        self.changes = []
        self.worker_instruction_budget = 300_000_000
        self.syms = {s["name"]: s["address"] for p in (FIRMWARE / "symbols").glob("*.toml")
                     for s in tomllib.loads(p.read_text()).get("symbol", [])}
        for name, fn in (("calendar_localtime", self.localtime),
                         ("nuttx_sched_lock", self.lock), ("nuttx_sched_unlock", self.unlock),
                         ("nuttx_fsync", self.sync)):
            addr = self.syms[name] & ~1
            if addr not in self.services:
                self.cpu.hook_add(UC_HOOK_CODE, self.run_service, begin=addr, end=addr)
            self.services[addr] = fn
        self.mount_tools(build, packages, ("keyboard", "health_data_edit"))
        directory = self.catalog["health_data_edit"]["settings_directory"].encode()
        self.config, self.temp = directory + b"/config.bin", directory + b"/config.new"
        self.managed.add(self.temp)
        self.seed()

    def put(self, addr, *values):
        self.cpu.mem_write(addr, struct.pack("<" + "I" * len(values), *values))

    def seed(self):
        # Two native record owners and an embedded buffered Vigor file in
        # the view registry. Deliberately leave seven steps in the minute.
        s = self.syms
        ram = 0x3C120000
        self.cpu.mem_map(ram, 0x4000)
        a, b, daily, node, view, head = (ram + 0x400 * i for i in range(6))
        self.put(s["fitness_timezone"], 32)
        self.put(s["fitness_allday_slot"], a)
        self.put(s["fitness_daily_slot"], b)
        totals = s["fitness_counters"]
        self.put(a, s["fitness_allday_db_type"], 0, totals)
        self.put(b, s["fitness_daily_db_type"], 0, daily + 8)
        self.put(daily, s["fitness_daily_type"], 0, self.now)
        root = s["fitness_views"]
        self.put(root + 4, node, 1)
        self.put(node + 16, view + 32)
        self.put(view, s["fitness_vigor_type"])
        self.put(view + 28, 12, s["fitness_buffer_type"], 9, 388, head, 0, root)
        self.put(view + 64, head, head + 24)
        daily_data = bytearray().join(struct.pack("<BI", tag, 0)
                                      for tag in [*range(1, 37), *range(60, 72)])
        struct.pack_into("<I", daily_data, 1, self.now)
        all_data = struct.pack("<BQ", 1, self.now * 1_000_000)
        all_data += b"".join(struct.pack("<BI", tag, 0) for tag in range(2, 11))
        vigor = bytearray(388)
        struct.pack_into("<4sIIHH", vigor, 0, b"UI\x01\x0b", 0, self.now, 0, 364)
        vigor[35] = 24
        struct.pack_into("<H", vigor, 24 + 0x144, 7)
        self.cpu.mem_write(head, bytes(vigor))
        self.fields = (totals + 8, totals + 36, daily + 60, head + 24,
                       view + 80, s["fitness_activity"] + 108)
        for path, data in ((DAILY, daily_data), (ALL, all_data), (VIGOR, vigor)):
            body = bytearray(data)
            struct.pack_into("<I", body, FIELDS[path], 123 - (7 if path == VIGOR else 0))
            self.files[path] = bytes(body)
        for n, p in enumerate(self.fields):
            self.put(p, 116 if n == 3 else 123)

    def clock_gettime(self, clock, out):
        assert self.ui_phase
        self.cpu.mem_write(out, struct.pack("<qi", self.now, 0))
        return 0

    def localtime(self, ptr, buf):
        seconds, = struct.unpack("<q", self.cpu.mem_read(ptr, 8))
        dt = datetime.fromtimestamp(seconds, timezone(timedelta(hours=8)))
        self.put(buf, dt.second, dt.minute, dt.hour, dt.day, dt.month - 1, dt.year - 1900)
        return buf

    def lock(self):
        assert self.ui_phase and not self.locked
        self.locked = True
        return 0

    def unlock(self):
        assert self.locked
        self.locked = False
        return 0

    def sync(self, fd):
        assert not self.locked and self.handles[fd][0] in FILES
        if self.fault == "drift" and self.handles[fd][0] == VIGOR:
            self.fault = None
            self.put(self.fields[0], 124)
        return 0

    def open(self, pointer, flags):
        path = self.name(pointer)
        if path == TOPIC:
            assert self.ui_phase and flags == 0x40000402
            if self.fault == "notify":
                return -19
            self.files[path] = b""
        elif path in FILES:
            assert self.ui_phase and not self.locked
        return super().open(pointer, flags)

    def seek(self, fd, padding, offset, high):
        path, _ = self.handles[fd]
        if path in FILES:
            assert not self.locked
            whence = self.words(self.cpu.reg_read(UC_ARM_REG_SP))[0]
            assert whence in (0, 2)
            if whence == 2:
                assert offset == 0
                offset = len(self.files[path])
        return super().seek(fd, padding, offset, high)

    def read(self, fd, target, length):
        if self.handles[fd][0] in FILES:
            assert not self.locked
            length = min(length, 109)
        return super().read(fd, target, length)

    def write(self, fd, source, length):
        path, at = self.handles[fd]
        if path not in FILES:
            return super().write(fd, source, length)
        assert self.ui_phase and not self.locked
        if path in FIELDS:
            assert at == FIELDS[path] and length == 4
            if path == ALL and self.fault == "partial":
                length = 2
                self.fault = None
        elif path == TOPIC:
            assert length == 12 and at == 0
            self.notifications.append(self.words(source, 3))
        else:
            assert path in STAGED and at == len(self.files[path])
            length = min(length, 103)
        self.changes.append(path)
        body = self.files[path]
        self.files[path] = body[:at] + bytes(self.cpu.mem_read(source, length)) + body[at + length:]
        self.handles[fd] = (path, at + length)
        return length

    def rename(self, source, destination):
        path, dest = self.name(source), self.name(destination)
        if path in STAGED or path == getattr(self, "temp", None):
            assert self.ui_phase and not self.locked
            assert dest == STAGED.get(path, self.config)
            if self.fault == "history" and dest == HISTORY:
                return -5
            self.files[dest] = self.files.pop(path)
            return 0
        return super().rename(source, destination)

    def unlink(self, pointer):
        path = self.name(pointer)
        if path in STAGED or path in (STAGES, HISTORY):
            assert not self.locked and self.ui_phase
            return 0 if self.files.pop(path, None) is not None else -2
        return super().unlink(pointer)

    def mkdir(self, pointer, mode):
        if self.ui_phase:
            self.directories.add(self.name(pointer))
            return 0
        return super().mkdir(pointer, mode)

    def texts(self):
        return {n["text"].replace("\n", "") for h, n in self.nodes.items() if self.under(h)}

    def press(self, label):
        buttons = [h for h in self.cards(label) if self.nodes[h]["events"]]
        assert len(buttons) == 1, (label, self.texts())
        self.tap(buttons[0])

    def button(self, size, x, y=6):
        button, = [h for h, n in self.nodes.items() if self.under(h) and n["events"]
                   and n.get("size") == size and n["style"].get(7) == x and n["style"].get(8) == y]
        self.tap(button)

    def number(self, old, new):
        assert "数字输入" in self.texts(), self.texts()
        for _ in str(old):
            self.button((106, 64), 224, 201)
        for digit in str(new):
            self.press(digit)
        self.button((72, 72), 258)


def verify(ap, build):
    report = json.loads((build / "build-report.json").read_text())
    assert report["target_id"] == TARGET
    assert hashlib.sha256(ap).hexdigest() == report["firmware_ap_sha256"]
    watch = Watch(ap, report["cube_intake"]["packages"])
    watch.start(build, report["cube_intake"]["packages"])
    watch.press("健康数据修改")
    watch.press("步数修改")
    assert "123" in watch.texts(), watch.texts()
    original = {p: watch.files[p] for p in FIELDS}
    watch.press("修改")
    watch.number(123, 321)
    watch.press("取消")
    assert not watch.changes and "当前步数" in watch.texts()
    for fault, message in (("partial", "请检查存储并刷新"), ("drift", "数据已变，请刷新")):
        watch.press("修改")
        watch.number(123, 999)
        watch.fault = fault
        watch.press("确认修改")
        assert message in watch.texts() and watch.fault is None, watch.texts()
        assert all(watch.files[p] == body for p, body in original.items())
        # The firmware increment must survive a concurrent, rejected edit.
        assert watch.words(watch.fields[0])[0] == (124 if fault == "drift" else 123)
        watch.put(watch.fields[0], 123)
        watch.press("刷新")
        assert "123" in watch.texts()
    watch.changes.clear()
    print("ARM health: cancel, short second write and concurrent native increment rolled back.")
    watch.press("修改")
    watch.number(123, 4321)
    assert "确认修改" in watch.texts() and not watch.changes
    watch.press("确认修改")
    assert "已在本机读回" in watch.texts(), watch.texts()
    assert [watch.words(p)[0] for p in watch.fields] == [4321, 4321, 4321, 4314, 4321, 4321]
    assert [word(watch.files[p], off) for p, off in FIELDS.items()] == [4321, 4321, 4314]
    for path, at in FIELDS.items():
        assert watch.files[path][:at] == original[path][:at]
        assert watch.files[path][at + 4:] == original[path][at + 4:]
    assert watch.changes == [DAILY, ALL, VIGOR]
    print("ARM health: numeric keyboard, confirmation, six live fields and three stores passed.")
    watch.button((72, 72), 6)
    watch.press("睡眠数据修改")
    watch.press("睡眠时长")
    watch.number(7, 10)
    watch.press("深睡占比")
    watch.number(28, 25)
    watch.press("修改")
    assert not watch.notifications and HISTORY not in watch.files
    watch.fault = "history"
    watch.press("确认修改")
    assert "请检查存储并刷新" in watch.texts(), watch.texts()
    assert not watch.notifications and not ({HISTORY, STAGES} | STAGED.keys()) & watch.files.keys()
    watch.fault = None
    watch.press("刷新")
    watch.press("修改")
    watch.press("确认修改")
    assert "已在本机读回" in watch.texts(), watch.texts()
    assert watch.notifications == [(0x15, watch.now, DATE)]
    history, detail = watch.files[HISTORY], watch.files[STAGES]
    assert len(history) == 24 + 1192 and len(detail) == 1489
    assert word(history, 24) == DATE and word(history, 28) == 36000
    assert word(detail, 1441) == 2 and detail[1] == 1 and detail[13] == 2
    assert word(detail, 9) - word(detail, 5) == 27000
    assert word(detail, 21) - word(detail, 17) == 9000
    assert watch.files[watch.config] == bytes([2, 10, 25, 0, 0, 0])
    print("ARM health: failed publication, retry, 10 hours, 25% deep and view update passed.")

    watch.press("睡眠时长")
    watch.number(10, 8)
    watch.press("修改")
    watch.fault = "notify"
    watch.press("确认修改")
    assert "重启后刷新睡眠" in watch.texts(), watch.texts()
    assert len(watch.files[HISTORY]) == len(history) and len(watch.files[STAGES]) == len(detail)
    assert word(watch.files[HISTORY], 28) == 8 * 3600
    assert len(watch.notifications) == 1
    assert not watch.locked and not STAGED.keys() & watch.files.keys()
    assert not any(path in FILES for path, _ in watch.handles.values())
    print("ARM health: a failed refresh kept exactly one committed sleep record and no open handles.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    parser.add_argument("build", type=Path)
    args = parser.parse_args()
    verify(args.ap.read_bytes(), args.build)
