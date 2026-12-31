"""Execute V5 Python against the installed ARM Core, modeling only OS, UI and transport."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import struct
import sys
import tempfile
import tomllib
from types import SimpleNamespace

from unicorn import UC_HOOK_CODE
from unicorn.arm_const import (
    UC_ARM_REG_SP,
    UC_ARM_REG_R0,
    UC_ARM_REG_R1,
    UC_ARM_REG_PC,
    UC_ARM_REG_XPSR,
    UC_ARM_REG_LR,
)
from run_official_cube_checks import MultiCubeProbe
from run_p67_cube_intake_checks import ConnectUiProbe
from run_p67_stock_module_checks import SCRATCH, RETURN, ROOT

STORE = b"/data/chaos/connect/plugins.bin"
INCOMING = b"/data/chaos/connect/incoming.cube"
ADDR = "fixture"


class Band(MultiCubeProbe):
    plugin_worker = None
    context = None
    connect_workers = 0
    unmount = ConnectUiProbe.unmount

    def __init__(self, ap, build, saved=None):
        report = json.loads((build / "build-report.json").read_text())
        assert report["target_id"] == "p67-3.101.043"
        assert hashlib.sha256(ap).hexdigest() == report["firmware_ap_sha256"]
        super().__init__(ap, report["cube_intake"]["packages"])
        self.directories.add(b"/data/chaos")
        self.managed.update([INCOMING, STORE[:-3] + b"new"])
        if saved is not None:
            self.files[STORE] = saved
        folder = ROOT / "firmwares" / report["target_id"]
        self.abi = tomllib.loads((folder / "abi/connect.toml").read_text())
        self.symbols = {
            s["name"]: s["address"]
            for f in (folder / "symbols").glob("*.toml")
            for s in tomllib.loads(f.read_text()).get("symbol", [])
        }
        self.conn = SCRATCH + 0x4000
        head = self.abi["connections"]
        node = self.conn - 32
        self.put(head, node, node)
        self.put(node, head, head, 0, self.conn)
        self.put(self.conn + 4, 7 << 16)
        self.put(self.conn + 12, self.symbols["l2_rx"])
        self.put(self.conn + self.abi["mtu_offset"], 2400)
        for name, fn in [
            ("nuttx_fsync", self.sync),
            ("l2_session", lambda h: self.conn if h == 7 else 0),
            ("l2_send", self.reply),
            ("l2_crypto", self.decrypt),
            ("nuttx_sched_lock", lambda: 0),
            ("nuttx_sched_unlock", lambda: 0),
            ("calendar_localtime", self.calendar),
            ("display_get_default", lambda: 0),
            ("brightness_apply", self.brightness),
        ]:
            addr = self.symbols[name] & ~1
            if addr not in self.services:
                self.cpu.hook_add(UC_HOOK_CODE, self.run_service, begin=addr, end=addr)
            self.services[addr] = fn
        self.put(self.symbols["brightness_state"] + 16, 100)
        self.boot((build / "chaos_core.ko").read_bytes())
        self.worker_instruction_budget = 60_000_000
        root = self.mount(5)
        self.select("启用")
        self.tick(250)
        self.turn()
        self.select("插件权限")
        self.unmount(5, root)
        self.mount(6)

    def choose(self, label):
        parent = self.label(label)["parent"]
        while not any(code == 7 for _, code, _ in self.nodes[parent]["events"]):
            parent = self.nodes[parent]["parent"]
        self.click(parent)
        self.turn()
        self.tick(250)

    def put(self, p, *values):
        self.cpu.mem_write(p, struct.pack("<" + "I" * len(values), *values))

    def spawn(self, name, entry, actions, attributes):
        args = entry, actions, attributes
        if self.name(name) == b"chaos.cube":
            return super().spawn(name, *args)
        return ConnectUiProbe.spawn(self, name, *args)

    def sync(self, fd):
        assert self.handles[fd][0] in self.managed
        return 0

    def brightness(self, n):
        assert self.ui_phase and 1 <= n <= 1200
        self.put(self.symbols["brightness_state"] + 16, n)
        return 0

    def calendar(self, epoch, out):
        self.put(out, 0, 30, 11, 8, 5, 126)
        return out

    def clock_gettime(self, kind, out):
        assert kind in (0, 1)
        self.cpu.mem_write(
            out, struct.pack("<qi", *divmod(self.milliseconds * 1000000, 1000000000))
        )
        return 0

    def open(self, pointer, flags):
        if self.name(pointer) == b"/dev/urandom":
            self.files[b"/dev/urandom"] = os.urandom(16)
        return super().open(pointer, flags)

    def seek(self, fd, padding, low, high):
        whence = self.words(self.cpu.reg_read(UC_ARM_REG_SP))[0]
        if whence == 2 and self.handles[fd][0].startswith(b"/data/chaos/connect/"):
            low = len(self.files[self.handles[fd][0]])
        return super().seek(fd, padding, low, high)

    in_plugin = False

    def sleep(self, us):
        if not self.in_plugin:
            return super().sleep(us)
        self.in_plugin = False
        self.cpu.emu_stop()
        return 0

    def turn(self):
        cpu = self.cpu
        self.ui_phase = False
        self.milliseconds += 10
        if self.context is None:
            cpu.reg_write(UC_ARM_REG_SP, SCRATCH + 0x7000)
            cpu.reg_write(UC_ARM_REG_LR, RETURN | 1)
            cpu.reg_write(UC_ARM_REG_XPSR, 0x1000000)
            cpu.reg_write(UC_ARM_REG_R0, 0)
            cpu.reg_write(UC_ARM_REG_R1, 0)
            pc = self.plugin_worker
        else:
            cpu.context_restore(self.context)
            pc = cpu.reg_read(UC_ARM_REG_PC)
            cpu.reg_write(UC_ARM_REG_R0, 0)
        end = self.symbols["nuttx_usleep"] & ~1
        self.in_plugin = True
        cpu.emu_start(pc | 1, RETURN, count=60000000)
        assert not self.in_plugin and cpu.reg_read(UC_ARM_REG_SP) >= SCRATCH + 0x5000, (
            hex(cpu.reg_read(UC_ARM_REG_PC)),
            hex(cpu.reg_read(UC_ARM_REG_SP)),
            hex(end),
        )
        self.context = cpu.context_save()

    def decrypt(self, session, mode, n, source):
        assert session == self.conn and mode == 0
        dest = self.words(self.cpu.reg_read(UC_ARM_REG_SP))[0]
        self.cpu.mem_write(dest, bytes(self.cpu.mem_read(source, n)))
        return 0

    def reply(self, session, p):
        assert session == self.conn
        _, buf, n, _, _, self.sent, _ = self.words(p, 7)
        self.response = bytes(self.cpu.mem_read(buf, n))
        return 0

    def receive(self, addr, data):
        assert addr == ADDR
        rx = self.words(self.conn + 12)[0]
        assert rx != self.symbols["l2_rx"]
        self.cpu.mem_write(SCRATCH + 0x2000, data)
        self.put(SCRATCH + 0xF000, len(data))
        self.call(
            rx, 7, self.abi["l2_channel"], self.abi["l2_opcode"], SCRATCH + 0x2000
        )

    def send(self, addr, data):
        self.receive(addr, data)
        self.turn()

    def request(self, addr, data):
        self.response = None
        self.receive(addr, data)
        assert self.response
        self.call(self.sent, 0)
        return self.response


def verify(ap, build, plugin):
    sys.path.insert(0, str(plugin / "backend"))
    import model, wire

    band = Band(ap, build)
    assert band.visible("等待插件连接")
    host = SimpleNamespace(
        transport=band,
        device=SimpleNamespace(
            get_connected_device_list=lambda: [{"addr": ADDR, "name": ADDR}]
        ),
    )
    c = model.Controller()
    with tempfile.TemporaryDirectory() as tmp:
        model.credential = lambda addr: tmp + "/fixture.key"
        c.connect(host, None)
        assert STORE not in band.files
        band.tick(250)
        band.choose("AstroBox 1")
        assert band.visible(c.view["fingerprint"])
        assert not band.visible("生成配对密钥")
        key = model.saved(ADDR)
        assert key and key.hex() not in str(c.view)
        assert c.view["mask"] == 0 and len(c.view["rights"]) == 10

        def denied(op, body=b"", expected=3):
            try:
                c.link.call(host, op, body)
            except wire.Failure as e:
                assert e.code == expected, e
            else:
                raise AssertionError(op)

        denied(wire.INFO)
        denied(wire.REMOVE, b"\0")
        denied(254, expected=12)
        band.tick(250)
        for r in c.view["rights"]:
            band.choose(r["name"])
            if r["sensitive"]:
                assert band.visible("确认长期允许")
                band.choose("确认长期允许")
        band.tick(150)
        c.sync(host)
        assert c.view["mask"] == 1023 and len(c.view["modules"]) == len(
            c.view["states"]
        )
        denied(wire.SET, struct.pack("<BI", 0, 1201), 1)
        denied(wire.SET, struct.pack("<BI", 6, 1))
        c.command(host, "setting", {"index": 0, "value": 321})
        band.tick(150)
        c.step(host)
        assert c.view["settings"][0]["value"] == 321, c.view["settings"]
        band.choose("修改设置")
        denied(wire.SET, struct.pack("<BI", 0, 500))
        c.sync(host)
        assert not c.view["mask"] & 256
        band.choose("安装模块")
        c.sync(host)
        i = next(j for j, m in enumerate(c.view["modules"]) if m["id"] == "brightness")
        data = (build / "brightness.cube").read_bytes()
        begin = struct.pack("<BBI", i, 0, len(data)) + hashlib.sha256(data).digest()
        denied(wire.BEGIN, begin)
        band.choose("安装模块")
        band.choose("确认长期允许")
        c.sync(host)
        denied(wire.BEGIN, begin[:-1] + bytes([begin[-1] ^ 1]), 10)
        c.preview(data)
        c.begin(host, c.view["preview"]["sha256"])
        assert INCOMING in band.files
        band.choose("安装模块")
        assert INCOMING not in band.files
        denied(wire.WRITE, bytes(4) + b"X", 11)
        c.job = None
        c.view.pop("progress")
        band.choose("安装模块")
        band.choose("确认长期允许")
        c.sync(host)
        c.preview(data)
        c.begin(host, c.view["preview"]["sha256"])
        while c.job == "transfer":
            c.step(host)
        band.advance()
        c.step(host)
        assert c.view["modules"][i]["installed"]
        denied(wire.BEGIN, begin, 4)
        for action, goal in [("enable", 5), ("disable", 3), ("remove", 2)]:
            c.command(host, action, {"index": i, "id": "brightness"})
            for _ in range(6):
                band.advance()
                band.tick(150)
                c.step(host)
                if not c.job:
                    break
            assert c.view["states"][i] == goal
        old = c.view["mask"]
        c.disconnect(host)
        c.connect(host, ADDR)
        assert c.view["mask"] == old
        band = Band(ap, build, band.files[STORE])
        host.transport = band
        c.clear()
        c.connect(host, ADDR)
        assert c.view["mask"] == old
        band.tick(250)
        band.choose("AstroBox 1")
        band.choose("解除配对")
        band.choose("确认解除")
        try:
            wire.Link(ADDR).connect(host, key[0], key[1:])
        except wire.Failure as e:
            assert e.code == 3
        else:
            raise AssertionError("revoked pairing accepted")
        c.clear()
        c.connect(host, None)
        assert c.view["mask"] == 0 and model.saved(ADDR) != key
        denied(wire.INFO)
        print(
            "ARM + V5: pairing, grants, validation, settings, upload, enable, disable, remove, reconnect, persistence and revoke passed"
        )


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("ap", type=Path)
    p.add_argument("build", type=Path)
    p.add_argument("plugin", type=Path)
    args = p.parse_args()
    verify(args.ap.read_bytes(), args.build, args.plugin)
