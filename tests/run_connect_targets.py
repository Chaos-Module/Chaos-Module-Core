"""Run the V5 backend against ARM Core workers and exact P65/N67 session lookup.

Link the production relocatable ELF at a test address. Model the UI, scheduler,
filesystem, frame crypto and radio. This does not exercise a device loader.
"""

import argparse
import hashlib
import json
import os
import struct
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path
from types import SimpleNamespace

from elftools.elf.elffile import ELFFile
from unicorn import UC_ARCH_ARM, UC_HOOK_CODE, UC_MODE_MCLASS, UC_MODE_THUMB, Uc
from unicorn.arm_const import (
    UC_ARM_REG_LR,
    UC_ARM_REG_PC,
    UC_ARM_REG_R0,
    UC_ARM_REG_R1,
    UC_ARM_REG_R2,
    UC_ARM_REG_R3,
    UC_ARM_REG_SP,
    UC_ARM_REG_XPSR,
    UC_CPU_ARM_CORTEX_M33,
)

ROOT = Path(__file__).resolve().parents[1]
REGS = (UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R3)
STOP, DATA, SESSION = 0x20100000, 0x20101000, 0x20102000
DIR = b"/data/chaos/connect"
STORE = DIR + b"/plugins.bin"
TEMP = DIR + b"/plugins.new"
INCOMING = DIR + b"/incoming.cube"
ADDR = "connected-device"


def load(cpu, elf):
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / "core.elf"
        subprocess.run(
            [
                "ld.lld",
                "-m",
                "armelf",
                "-Ttext=0x38000000",
                "-e",
                "chaos_core_init",
                elf,
                "-o",
                path,
            ],
            check=True,
        )
        cpu.mem_map(0x38000000, 0x400000)
        with path.open("rb") as f:
            for section in ELFFile(f).iter_sections():
                if section["sh_flags"] & 2 and section["sh_type"] != "SHT_NOBITS":
                    cpu.mem_write(section["sh_addr"], section.data())
        table = subprocess.check_output(["llvm-nm", "-C", path], text=True)
        return {
            name.removeprefix("chaos_core::"): int(addr, 16)
            for line in table.splitlines()
            if " chaos_core::" in line or " chaos_ui::page_surface" in line
            for addr, _, name in [line.split(maxsplit=2)]
        }


class Watch:
    def __init__(self, ap, build):
        report = json.loads((build / "build-report.json").read_text())
        target = report["target_id"]
        assert target in ("p65-3.100.031", "n67-3.1.190")
        folder = ROOT / "firmwares" / target
        self.profile = tomllib.loads((folder / "profile.toml").read_text())
        assert (
            hashlib.sha256(ap).hexdigest()
            == self.profile["ap_sha256"]
            == report["firmware_ap_sha256"]
        )
        self.abi = tomllib.loads((folder / "abi/connect.toml").read_text())
        self.n67 = target.startswith("n67-")
        self.cpu = cpu = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
        cpu.ctl_set_cpu_model(UC_CPU_ARM_CORTEX_M33)
        self.core = load(cpu, build / "chaos_core.elf")
        for alias in (0, 0x20000000):
            base = alias + (0x0C080000 if self.n67 else 0x0C0C0000)
            cpu.mem_map(base, (len(ap) + 4095) & ~4095)
            cpu.mem_write(base, ap)
        cpu.mem_map(0x20000000, 0x200000)
        cpu.mem_map(0x3C000000, 0x600000)
        fw = {
            s["name"]: s["address"]
            for f in (folder / "symbols").glob("*.toml")
            for s in tomllib.loads(f.read_text()).get("symbol", [])
        }
        lock = "terminal_sched_" if self.n67 else "nuttx_sched_"
        attr = "nuttx_pthread_attr_" if self.n67 else "nuttx_spawnattr_"
        for name in (
            attr + "init",
            attr + "setstacksize",
            "brightness_apply",
            "calendar_localtime",
            *([] if self.n67 else ["display_get_default"]),
            "nuttx_clock_gettime",
            "nuttx_usleep",
            "nuttx_pthread_create" if self.n67 else "nuttx_task_spawn",
            "lv_timer_create",
            "nuttx_open",
            "nuttx_read",
            "nuttx_close",
            "nuttx_write",
            "nuttx_fsync",
            "nuttx_rename",
            "nuttx_unlink",
            "nuttx_errno_location",
            "capture_lseek",
            "l2_crypto",
            "l2_send",
            "l2_rx",
            lock + "lock",
            lock + "unlock",
        ):
            pc = fw[name] & ~1
            cpu.hook_add(UC_HOOK_CODE, self.service, name, begin=pc, end=pc)
        for name in (
            "components::titled_header",
            "chaos_ui::page_surface",
            "core_pages::clicked",
        ):
            pc = self.core[name]
            cpu.hook_add(UC_HOOK_CODE, self.service, name, begin=pc, end=pc)
        self.tasks = []
        self.brightness = fw["brightness_state"] + 16
        self.put(self.brightness, 100)
        self.stock = fw["l2_rx"]
        self.contexts = {}
        self.files = {DIR: b""}
        self.handles = {}
        self.clock = 10000
        self.forwarded = []
        self.locked = False
        self.enabled = self.core[
            "connect::" + ("n67" if self.n67 else "p67") + "::ENABLED"
        ]
        cpu.mem_write(self.core["agreement::STATUS"], b"\x03")  # modeled local consent
        intake = report["cube_intake"]
        self.catalog = [p["id"] for p in intake["packages"] + intake["detached"]]
        cpu.mem_write(
            self.core["cube_intake::WATCH_STATES"], b"\x02" * len(self.catalog)
        )
        head = self.abi["connections"]
        # The active phone is not the first node visited from head.prev.
        nodes = [DATA + i * 256 + 0x4000 for i in range(3)]
        self.slots = []
        self.put(head, nodes[0], nodes[-1])
        for i, node in enumerate(nodes):
            conn = node + 32
            self.put(node, (nodes + [head])[i + 1], ([head] + nodes)[i], 0, conn)
            self.put(conn + 4, (7 + i) << 16)
            self.slots.append(conn + self.abi["rx_callback_offset"])
            self.put(self.slots[-1], self.stock if i != 2 else STOP | 1)
            self.put(conn + self.abi["mtu_offset"], 1024 if i == 0 else 2048)
        # Use the AP's actual l2_session, which walks its own list.
        registry = 0x200AEF64 if self.n67 else 0x3C3CFC04
        self.put(registry, SESSION, SESSION)
        self.put(SESSION, registry, registry, 0, 7 << 16)

    def put(self, addr, *values):
        self.cpu.mem_write(addr, struct.pack("<" + "I" * len(values), *values))

    def word(self, addr):
        return int.from_bytes(self.cpu.mem_read(addr, 4), "little")

    def service(self, cpu, pc, size, name):
        a, b, c, d = (cpu.reg_read(r) for r in REGS)
        fifth = self.word(cpu.reg_read(UC_ARM_REG_SP))
        value = 0

        def path(p):
            return bytes(cpu.mem_read(p, 80)).split(b"\0")[0]

        if name == "nuttx_usleep":
            assert not self.locked
            assert all(f == INCOMING for f, _ in self.handles.values())
            self.slept = True
            cpu.emu_stop()
        elif name.endswith("attr_init"):
            self.attr = a
        elif name.endswith("attr_setstacksize"):
            assert a == self.attr and b == (16384 if self.n67 else 8192)
        elif name == "nuttx_task_spawn":
            assert d == self.attr
            task = path(a)
            assert task in (b"chaos.connect", b"chaos.plugin") and not c and not fifth
            self.tasks.append(b)
            value = len(self.tasks)
        elif name == "nuttx_pthread_create":
            assert (
                b == self.attr
                and c == self.core["platform::native_modules::worker"] | 1
            )
            self.tasks.append(d)
            self.put(a, len(self.tasks))
        elif name == "lv_timer_create":
            assert b == 250 and not c
            value = SESSION + 512
        elif name == "core_pages::clicked":
            value = int(a == SESSION + 768)
        elif name == "components::titled_header":
            self.put(a, 0, 0, 0, 0)  # PageHeader without live widgets
        elif name == "chaos_ui::page_surface":
            value = 0
        elif name == "brightness_apply":
            assert a == 321
            self.put(self.brightness, a)
        elif name == "calendar_localtime":
            self.put(b, 0, 30, 11, 8, 5, 126)
            value = b
        elif name == "display_get_default":
            value = 0
        elif name == "nuttx_clock_gettime":
            assert a in (0, 1)
            cpu.mem_write(
                b, struct.pack("<qi", *divmod(self.clock * 1000000, 1000000000))
            )
        elif name.endswith("sched_lock"):
            assert not self.locked
            self.locked = True
        elif name.endswith("sched_unlock"):
            assert self.locked
            self.locked = False
        elif name == "nuttx_open":
            file = path(a)
            if file == b"/dev/urandom":
                self.files[file] = os.urandom(16)
            if b & 2:
                assert file in (TEMP, INCOMING) and c == 0o600
                self.files[file] = b""
            if file not in self.files:
                assert file == STORE
                value = -2
            else:
                value = 6 if file == INCOMING else 5
                assert value not in self.handles
                self.handles[value] = [file, 0]
        elif name == "nuttx_close":
            del self.handles[a]
        elif name == "nuttx_write":
            file = self.handles[a][0]
            assert file in (TEMP, INCOMING)
            self.files[file] += bytes(cpu.mem_read(b, c))
            value = c
        elif name == "nuttx_fsync":
            assert self.handles[a][0] in (TEMP, INCOMING)
        elif name == "nuttx_unlink":
            assert path(a) == INCOMING and 6 not in self.handles
            if self.files.pop(INCOMING, None) is None:
                value = -1
        elif name == "nuttx_errno_location":
            value = SESSION + 256
            self.put(value, 2)  # ENOENT
        elif name == "nuttx_rename":
            assert (path(a), path(b)) == (TEMP, STORE)
            self.files[STORE] = self.files.pop(TEMP)
        elif name == "capture_lseek":
            assert c == d == 0 and fifth in (0, 2)
            value = len(self.files[self.handles[a][0]]) if fifth == 2 else 0
            self.handles[a][1] = value
            cpu.reg_write(UC_ARM_REG_R1, 0)
        elif name == "nuttx_read":
            file, offset = self.handles[a]
            data = self.files[file][offset : offset + c]
            if data:
                cpu.mem_write(b, data)
            value = len(data)
            self.handles[a][1] += value
        elif name == "l2_crypto":
            assert (a, b) == (SESSION, 0)
            cpu.mem_write(fifth, bytes(cpu.mem_read(d, c)))
        elif name == "l2_rx":
            self.forwarded.append((a, b, c, bytes(cpu.mem_read(d, fifth))))
        elif name == "l2_send":
            assert a == SESSION and self.word(b) == 0x201
            n = self.word(b + 8)
            assert 0 < n < 1023
            self.response = bytes(cpu.mem_read(self.word(b + 4), n))
            self.sent = self.word(b + 20)
        else:
            raise AssertionError(name)
        cpu.reg_write(UC_ARM_REG_R0, value & 0xFFFFFFFF)
        cpu.reg_write(UC_ARM_REG_PC, cpu.reg_read(UC_ARM_REG_LR))

    def run(self, pc, *args, worker=False):
        cpu = self.cpu
        self.slept = False
        if worker and pc in self.contexts:
            cpu.context_restore(self.contexts[pc])
            start = cpu.reg_read(UC_ARM_REG_PC)
        else:
            start = pc
            stack = (
                0x20180000
                if not worker
                else (0x20160000 if pc == self.plugin else 0x20140000)
            )
            cpu.reg_write(UC_ARM_REG_SP, stack)
            cpu.reg_write(UC_ARM_REG_XPSR, 0x1000000)
            cpu.reg_write(UC_ARM_REG_LR, STOP | 1)
            for reg, value in zip(REGS, args):
                cpu.reg_write(reg, value)
            self.put(stack, *args[4:])
        cpu.emu_start(start | 1, STOP, count=60000000)
        assert self.slept == worker and (worker or cpu.reg_read(UC_ARM_REG_PC) == STOP)
        if worker:
            self.contexts[pc] = cpu.context_save()

    @property
    def plugin(self):
        return self.core["connect::plugin::carrier::worker"]

    def turn(self):
        self.clock += 20
        self.run(self.plugin, 0, 0, worker=True)

    def receive(self, data):
        self.response = None
        self.cpu.mem_write(DATA, data)
        self.run(self.word(self.slots[0]), 7, 1, 2, DATA, len(data))

    def send(self, addr, data):
        assert addr == ADDR
        self.receive(data)
        self.turn()

    def request(self, addr, data):
        assert addr == ADDR
        self.receive(data)
        assert self.response
        self.run(self.sent, 7, 0, 0)
        return self.response

    def grant(self, mask):
        # Local editor submission, using the pinned compiler's Option<u16> ABI.
        access = "connect::plugin::access::"
        self.run(
            self.core[access + "change"],
            0,
            self.word(self.core[access + "REV"]),
            1,
            mask,
        )
        self.turn()
        assert STORE in self.files


def verify(ap, build, plugin):
    sys.path.insert(0, str(plugin / "backend"))
    import model
    import wire

    watch = Watch(ap, build)
    page = watch.core["app::CONNECT_DESC"]
    toggle = watch.core["connect_ui::toggle_connection"]
    click = SESSION + 768
    watch.run(watch.core["connect_ui::on_create"], page, SESSION + 1024, 0)
    watch.run(watch.core["connect_ui::on_resume"], page)
    build_addr = watch.profile["boot_identity"]["build_address"]
    original = bytes(watch.cpu.mem_read(build_addr, 1))
    watch.cpu.mem_write(build_addr, b"?")
    watch.run(toggle, click)
    assert not watch.tasks and not watch.cpu.mem_read(watch.enabled, 1)[0]
    watch.cpu.mem_write(build_addr, original)
    watch.run(toggle, click)
    android = "connect::" + ("n67" if watch.n67 else "p67") + "::worker"
    assert watch.tasks == [watch.plugin | 1, watch.core[android] | 1], watch.tasks
    assert watch.cpu.mem_read(watch.enabled, 1)[0]
    watch.turn()
    rx = watch.core["connect::plugin::carrier::receive"] | 1
    assert list(map(watch.word, watch.slots)) == [rx, rx, STOP | 1]
    watch.receive(b"ordinary frame")
    assert watch.forwarded == [(7, 1, 2, b"ordinary frame")]
    host = SimpleNamespace(
        transport=watch,
        device=SimpleNamespace(
            get_connected_device_list=lambda: [{"addr": ADDR, "name": ADDR}]
        ),
    )
    with tempfile.TemporaryDirectory() as tmp:
        model.credential = lambda addr: str(Path(tmp) / "fixture.key")
        c = model.Controller()
        c.connect(host, None)
        assert c.view["online"] and c.view["mask"] == 0 and STORE not in watch.files
        assert c.view["chunk"] == 880 and len(c.view["rights"]) == 10
        try:
            c.link.call(host, wire.INFO)
        except wire.Failure as exc:
            assert exc.code == 3
        else:
            raise AssertionError("unapproved device read")
        watch.grant(
            model.DEVICE | model.LIST | model.LIVE | model.INSTALL | model.READ | 256
        )
        watch.run(watch.core["cube_runtime::dispatch_ui"], 0)
        c.sync(host)
        info = c.view["info"]
        for field, key in [
            ("ap", "ap_sha256"),
            ("cube", "cube_target"),
            ("target", "target_id"),
            ("firmware", "firmware_version"),
        ]:
            assert info[field] == watch.profile[key], info
        assert len(c.view["settings"]) == 9 and c.view["settings"][0]["value"] == 100
        c.command(host, "setting", {"index": 0, "value": 321})
        assert watch.word(watch.brightness) == 100
        watch.run(watch.core["cube_runtime::dispatch_ui"], 0)
        c.step(host)
        assert c.view["settings"][0]["value"] == 321
        assert [m["id"] for m in c.view["modules"]] == watch.catalog
        package = (build / "brightness.cube").read_bytes()
        c.preview(package)
        c.begin(host, c.view["preview"]["sha256"])
        while c.job == "transfer":
            c.step(host)
        assert c.job == "verify" and not watch.handles
        assert watch.files[INCOMING] == package
        # Leave the job unclaimed so revocation must discard the staged file.
        legacy = wire.packet(9, 1, b"CCA1")
        watch.receive(legacy)
        if watch.n67:
            watch.run(watch.core["connect::n67::worker"], 0, 0, worker=True)
            assert wire.unpack(watch.response, 9, 1)[0] == 0
            watch.run(watch.sent, 7, 0, 0)
        else:
            assert watch.forwarded[-1] == (7, 1, 2, legacy)
        watch.grant(0)
        assert INCOMING not in watch.files and not watch.handles
        c.sync(host)
        assert c.view["mask"] == 0 and "info" not in c.view
        c.disconnect(host)
        c.connect(host, None)
        assert c.view["online"] and c.view["mask"] == 0
        watch.put(watch.slots[1], STOP | 1)  # a different receiver took ownership
        watch.run(toggle, click)
        assert not watch.cpu.mem_read(watch.enabled, 1)[0]
        watch.turn()
        assert list(map(watch.word, watch.slots)) == [watch.stock, STOP | 1, STOP | 1]
        print(
            info["target"],
            "ARM Connect: shared routing, V5 enrollment, grants, catalog, "
            "UI settings, Cube upload and cleanup, reconnect and callback restoration passed",
        )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for name in ("ap", "build", "plugin"):
        parser.add_argument(name, type=Path)
    args = parser.parse_args()
    verify(args.ap.read_bytes(), args.build, args.plugin)
