#!/usr/bin/env python3
"""Run the P67 Core Cube intake with the original loader and a modeled VFS."""

import argparse
import hashlib
from io import BytesIO
import json
from pathlib import Path
import struct
from zipfile import ZipFile

from elftools.elf.elffile import ELFFile
from unicorn import UC_HOOK_CODE
from unicorn.arm_const import (
    UC_ARM_REG_LR, UC_ARM_REG_PC, UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_SP,
)

from run_p67_core_probe_checks import CoreProbe, REGISTRATION
from run_p67_gallery_checks import Gallery
from run_p67_stock_module_checks import SCRATCH


PREVIEW_NAME = "节日 photos-media_manage_data.txt"
PREVIEW_PATH = "/data/photos/" + PREVIEW_NAME
BROWSED_FILE = PREVIEW_PATH.encode()
CATALOG = b"/data/chaos/cube.catalog"
SNAPSHOT = b"/data/chaos/cube.status"
STATUS_REQUEST = SNAPSHOT + b".request"
STATUS_REPLY = SNAPSHOT + b".reply"


# The official build approves every supported submodule at once. The probe
# models one package in detail, but must tolerate the worker touching the
# state files of the other approved packages.
PACKAGES = []


class CubeProbe(CoreProbe):
    def __init__(self, ap, package):
        super().__init__(ap, {}, b"")
        # This fixture exercises module lifecycle after first-run consent.
        self.files[b"/data/chaos/agreement.cfg"] = hashlib.sha256(
            (Path(__file__).resolve().parents[1] / "core/src/agreement.txt").read_bytes()
        ).digest()
        self.package = package
        self.paths = {key: package[key].encode("ascii") for key in
                      ("inbox", "claimed", "stage", "published", "status", "status_stage",
                       "module_stage", "module_path", "load_request", "disable_request", "load_result",
                       "load_result_stage", "data_directory", "settings_directory",
                       "enabled_path", "enabled_stage")}
        self.write_paths = {item[key].encode("ascii") for item in (PACKAGES or [package])
                            for key in ("stage", "status_stage", "module_stage",
                                        "load_result_stage", "enabled_stage")}
        self.write_paths.add(b"/data/chaos/disable-touch-palm.cfg.tmp")
        self.write_paths.add(REGISTRATION)
        self.directories = {b"/data"}
        self.created_directories = []
        root = self.paths["data_directory"]
        self.resource_root = root + b"/resources"
        self.resource_stage = root + b"/.resources-stage"
        self.resource_previous = root + b"/.resources-previous"
        self.resource_trial = root + b"/.resources-trial"
        self.expected_constructor_resources = {}
        self.io_yields = 0
        self.notice_wait = 0
        self.worker_instruction_budget = 30_000_000
        self.registrations = []
        self.device_write = None
        self.reject_driver = False
        self.foreign_registration = False
        self.lifecycle = []
        self.fail_activate = False
        self.fail_deactivate = False
        services = {0x0C1AFF60: self.register_driver, 0x0C1D05E8: self.mkdir, 0x0C1D1648: self.rmdir}
        # The UI timer can request a keep-on session while Cubes load. The
        # probe has no OS display manager; validate its lifecycle here. The
        # native service itself is covered by run_screen_timeout_firmware_checks.
        if self.target == "p67-3.101.043":
            import tomllib
            table = Path(__file__).resolve().parents[1] / "firmwares" / self.target / "symbols/screen_timeout.toml"
            symbols = {sym["name"]: sym["address"] & ~1 for sym in tomllib.loads(table.read_text("utf8"))["symbol"]}
            self.keep_session = None
            self.keep_state = None

            def create(name):
                assert self.ui_phase and self.keep_session is None
                assert self.name(name) == b"ChaosConnect.Cube"
                self.keep_session = self.alloc(32)
                self.keep_state = "created"
                return self.keep_session

            def keep(handle, mode):
                assert self.ui_phase and self.keep_session == handle and self.keep_state == "created"
                assert mode == 1
                self.keep_state = "configured"
                return 0

            def start(handle, wake):
                assert self.ui_phase and self.keep_session == handle and self.keep_state == "configured"
                assert wake == 0
                self.keep_state = "started"
                return 0

            def destroy(handle):
                assert self.ui_phase and self.keep_session == handle and self.keep_state == "started"
                self.keep_session = self.keep_state = None
                return self.free(handle)

            services.update({symbols["screen_session_create"]: create,
                             symbols["screen_session_set_keepon"]: keep,
                             symbols["screen_session_start"]: start,
                             symbols["screen_session_destroy"]: destroy})
        self.services.update(services)
        for address in services:
            self.cpu.hook_add(UC_HOOK_CODE, self.run_service, begin=address, end=address)
        self.cpu.mem_write(0x200B24D4, struct.pack("<I", SCRATCH + 0x800))

    def sleep(self, microseconds):
        if microseconds == 1_000:
            assert not self.ui_phase
            self.io_yields += 1
            return 0
        # Hold an uneventful sequence of atomic notification checks to the
        # same one-second worker boundary used by the file-based fixtures.
        if microseconds in (10_000, 25_000, 100_000):
            assert not self.ui_phase and not self.handles
            self.notice_wait += microseconds
            if self.notice_wait < 1_000_000:
                return 0
            microseconds = 1_000_000
        self.notice_wait = 0
        return super().sleep(microseconds)

    def boot(self, image):
        assert self.load(image, b"chaos_core_cube") in self.allocations
        assert self.files[REGISTRATION] == b"waiting_ui\n"
        self.tick(16)
        assert self.files[REGISTRATION] == b"registered\n"
        assert self.worker is not None
        assert self.advance() == 1_000_000

    def register_driver(self, name, operations, mode, private):
        if self.name(name) == b"/dev/chaos":
            assert self.ui_phase and mode == 0o600 and private == 0
            ops = struct.unpack("<12I", self.cpu.mem_read(operations, 48))
            assert all(op & 1 for op in ops[:4]) and not any(ops[4:])
            assert not hasattr(self, "font_device")
            self.font_device = ops[:4]
            return 0
        assert self.name(name) == b"/dev/cube" and mode == 0o600 and private == 0
        assert self.device_write is None
        if self.reject_driver:
            return -17
        first, second, third, self.device_write, *others = struct.unpack(
            "<12I", self.cpu.mem_read(operations, 48))
        assert first == second == third == 0 and self.device_write & 1 and not any(others)
        self.files[b"/dev/cube"] = b""
        return 0

    def open(self, pointer, flags):
        path = self.name(pointer)
        managed = (b"/data/cube", self.paths["data_directory"], self.paths["settings_directory"],
                   self.resource_root, self.resource_stage, self.resource_previous)
        resource_file = any(path.startswith(root + b"/") for root in managed[3:])
        module_dir = path.startswith(b"/data/cube/") and path.count(b"/") == 3
        if path not in managed and not resource_file and not (flags == 0x1C01 and
                (module_dir or path == b"/data/chaos")):
            return super().open(pointer, flags)
        assert not self.ui_phase
        if flags == 0x1C01:
            if path in self.files:
                return -20
            if path not in self.directories:
                return -2
        else:
            assert resource_file and path not in self.directories
            if flags == 0x1026:
                assert path.rsplit(b"/", 1)[0] in self.directories
            return super().open(pointer, flags)
        fd = next(fd for fd in range(3, 20) if fd not in self.handles)
        self.handles[fd] = (path, 0)
        return fd

    def mkdir(self, pointer, mode):
        path = self.name(pointer)
        assert not self.ui_phase and mode == 0o700
        assert path.rsplit(b"/", 1)[0] in self.directories
        if path in self.files or path in self.directories:
            self.cpu.mem_write(SCRATCH + 0x200, struct.pack("<i", 17))
            return -1
        self.directories.add(path)
        self.created_directories.append(path)
        return 0

    def rmdir(self, pointer):
        path = self.name(pointer)
        assert not self.ui_phase
        assert path in self.directories
        if any(child.startswith(path + b"/") for child in self.directories | self.files.keys()):
            self.cpu.mem_write(SCRATCH + 0x200, struct.pack("<i", 39))
            return -1
        self.directories.remove(path)
        return 0

    def run_service(self, cpu, address, size, data):
        if address == 0x0C1D2640:
            fd = cpu.reg_read(UC_ARM_REG_R0)
            if self.handles[fd][0] == b"/dev/cube":
                assert self.device_write and cpu.reg_read(UC_ARM_REG_R2) == 16
                source = cpu.reg_read(UC_ARM_REG_R1)
                magic, descriptor, first, second = struct.unpack("<4sIII", cpu.mem_read(source, 16))
                assert magic == b"CBR1" and first == second == 0
                assert all(self.files[path] == value for path, value in self.expected_constructor_resources.items())
                self.registrations.append(descriptor)
                activate, deactivate = struct.unpack("<2I", cpu.mem_read(descriptor + 20, 8))
                cpu.hook_add(UC_HOOK_CODE, self.on_activate, begin=activate & ~1, end=activate & ~1)
                cpu.hook_add(UC_HOOK_CODE, self.on_deactivate, begin=deactivate & ~1, end=deactivate & ~1)
                if self.foreign_registration:
                    cpu.mem_write(0x200B24D4, struct.pack("<I", SCRATCH + 0x900))
                cpu.reg_write(UC_ARM_REG_R0, 0)
                cpu.reg_write(UC_ARM_REG_PC, self.device_write)
                return
        super().run_service(cpu, address, size, data)

    def on_activate(self, cpu, _address, _size, _data):
        assert self.ui_phase
        host = cpu.reg_read(UC_ARM_REG_R0)
        size, abi, owner, open_page, redraw = struct.unpack("<5I", cpu.mem_read(host, 20))
        expected_size = getattr(self, "expected_host_size", 268)
        assert (size, abi) == (expected_size, 1) and owner > 0 and open_page & redraw & 1
        assert struct.unpack("<I", cpu.mem_read(host + 144, 4))[0] & 1  # request_styled_input, Thumb function pointer
        self.lifecycle.append(("activate", host, owner))
        if self.fail_activate:
            cpu.reg_write(UC_ARM_REG_R0, 0xFFFFFFFF)
            cpu.reg_write(UC_ARM_REG_PC, cpu.reg_read(UC_ARM_REG_LR))

    def on_deactivate(self, cpu, _address, _size, _data):
        assert self.ui_phase
        self.lifecycle.append(("deactivate",))
        if self.fail_deactivate:
            cpu.reg_write(UC_ARM_REG_R0, 0xFFFFFFFF)
            cpu.reg_write(UC_ARM_REG_PC, cpu.reg_read(UC_ARM_REG_LR))

    def install_app(self, descriptor, pages, count):
        assert self.ui_phase and pages and count == 8
        app_id, = struct.unpack("<H", self.cpu.mem_read(descriptor + 16, 2))
        self.app = (app_id, descriptor)
        return 0

    def spawn(self, name, entry, actions, attributes):
        assert self.ui_phase and self.name(name) == b"chaos.cube" and actions == 0
        assert entry & 1 and self.worker is None
        stack_size, = struct.unpack("<I", self.cpu.mem_read(attributes + 12, 4))
        self.cube_stack_size = stack_size
        assert stack_size == (24 * 1024 if b"Chaos/Cube/Ed/v1" in self.image else 8192)
        assert bytes(self.cpu.mem_read(self.cpu.reg_read(UC_ARM_REG_SP), 8)) == bytes(8)
        self.worker = entry
        return 4

    def read(self, fd, target, length):
        path, offset = self.handles[fd]
        if path in self.directories and path != b"/data":
            assert not self.ui_phase and length == 98
            children = sorted(child for child in self.directories | self.files.keys()
                              if child.rsplit(b"/", 1)[0] == path)
            if offset == len(children):
                return 0
            child = children[offset]
            name = child.rsplit(b"/", 1)[1]
            self.cpu.mem_write(target, struct.pack("<B97s", 4 if child in self.directories else 8, name))
            self.handles[fd] = path, offset + 1
            return 98
        if path in (self.paths["load_request"], self.paths["disable_request"], STATUS_REQUEST):
            length = min(4, length)
        elif path in (self.paths["claimed"], self.paths["stage"], self.paths["module_stage"],
                    self.paths["published"]):
            length = min(91, length)
        return super().read(fd, target, length)

    def rename(self, source, destination):
        path, dest = self.name(source), self.name(destination)
        if path in self.directories:
            assert not self.ui_phase and dest.rsplit(b"/", 1)[0] in self.directories
            if (dest in self.rename_failures or (path, dest) in self.rename_failures
                    or dest in self.directories):
                return -1
            for child in tuple(self.directories):
                if child == path or child.startswith(path + b"/"):
                    self.directories.remove(child)
                    self.directories.add(dest + child[len(path):])
            for child in tuple(self.files):
                if child.startswith(path + b"/"):
                    self.files[dest + child[len(path):]] = self.files.pop(child)
            return 0
        if path not in self.files:
            return -1
        return super().rename(source, destination)

    def write(self, fd, source, length):
        path, offset = self.handles[fd]
        assert path in self.write_paths or path in (
                        self.resource_trial + b"-stage",
                        CATALOG + b".stage", SNAPSHOT + b".stage", STATUS_REPLY + b".stage") or (
                            path.startswith(self.resource_stage + b"/")
                        )
        assert offset == len(self.files[path])
        count = min(length, 79)
        data = bytes(self.cpu.mem_read(source, count))
        if path in self.corrupt_writes and data:
            data = bytes([data[0] ^ 1]) + data[1:]
        self.files[path] += data
        self.handles[fd] = (path, offset + count)
        return count

    def assert_status(self, expected):
        assert self.files[self.paths["status"]] == expected, self.files[self.paths["status"]]
        assert self.paths["status_stage"] not in self.files
        assert self.paths["stage"] not in self.files
        assert self.paths["module_stage"] not in self.files

    def transfer(self, contents):
        self.files[self.paths["inbox"]] = contents
        assert self.advance() == 1_000_000
        self.assert_status(b"verified\n")

    def advance_ui(self, service_ui=True):
        assert self.advance() == 1_000_000
        if service_ui:
            self.tick(150)
            assert self.advance() == 1_000_000

    def request_lifecycle(self, result, *, request="load_request", service_ui=True, pending=False):
        self.files[self.paths[request]] = b""
        self.advance_ui(service_ui)
        assert self.files[self.paths["load_result"]] == result
        assert (self.paths[request] in self.files) is pending
        assert self.paths["load_result_stage"] not in self.files


class CubeUiProbe(CubeProbe):
    gui = Gallery.gui
    node = Gallery.node
    words = Gallery.words
    string = Gallery.string
    mount = Gallery.mount
    click = Gallery.click

    def __init__(self, ap, package):
        super().__init__(ap, package)
        Gallery.install_gui_model(self)
        # The UI dispatch timer also services the initialization keep-awake lease.
        self.lease = None
        for address, service in ((0x0CA72A54, self.create_lease), (0x0CA72D64, self.keep_on),
                                 (0x0CA72B6C, self.start_lease), (0x0CA72ACC, self.destroy_lease)):
            self.services[address] = service
            self.cpu.hook_add(UC_HOOK_CODE, self.run_service, begin=address, end=address)
        self.services[0x0C201FE0] = self.clock_gettime
        self.cpu.hook_add(UC_HOOK_CODE, self.run_service, begin=0x0C201FE0, end=0x0C201FE0)

    def create_lease(self, name):
        assert self.ui_phase and self.lease is None and self.name(name) == b"ChaosConnect.Cube"
        self.lease = self.alloc(32)
        return self.lease

    def keep_on(self, handle, mode):
        assert self.ui_phase and handle == self.lease and mode == 1
        return 0

    def start_lease(self, handle, wake):
        assert self.ui_phase and handle == self.lease and wake == 0
        return 0

    def destroy_lease(self, handle):
        assert self.ui_phase and handle == self.lease
        self.free(handle)
        self.lease = None
        return 0

    def clock_gettime(self, clock_id, out):
        # The .043 startup worker and UI both time the screen lease with
        # CLOCK_MONOTONIC. Realtime rendering remains UI-only.
        assert (self.target == "p67-3.101.043" and clock_id == 1) or (self.ui_phase)
        self.cpu.mem_write(out, struct.pack("<qi", 91680, 0))
        return 0

    def create_timer(self, callback, period, context):
        # The 043 init task now requests registration at 16ms. Only
        # registration may create this timer from outside the UI phase.
        if (period == 16 and not self.ui_phase) or period not in (1, 8, 15, 16, 50, 250, 1000):
            return super().create_timer(callback, period, context)
        assert self.ui_phase and context == 0
        handle = self.alloc(4)
        self.timers[handle] = (callback, period)
        return handle

    def install_app(self, descriptor, pages, count):
        result = super().install_app(descriptor, pages, count)
        for page in self.words(pages, count):
            ident, = struct.unpack("<H", self.cpu.mem_read(page + 20, 2))
            self.pages[ident] = page
        return result

    def advance(self):
        self.ui_phase = False
        self.cpu.mem_write(0x200B24D4, struct.pack("<I", SCRATCH + 0xA00))
        return super().advance()

    def tick(self, period):
        self.cpu.mem_write(0x200B24D4, struct.pack("<I", SCRATCH + 0x800))
        self.ui_phase = True
        for handle, (callback, rate) in list(self.timers.items()):
            # One UI turn services the short dispatch and animation timers.
            # A timer created by a callback is eligible only on the next turn.
            if (rate == period or (period == 16 and rate in (1, 8, 15))) and handle in self.timers:
                self.call(callback, handle)
        self.ui_phase = False

    def read(self, fd, target, length):
        if self.handles[fd][0] == BROWSED_FILE:
            assert self.ui_phase
            length = min(length, 3)
        return super().read(fd, target, length)

    def visible(self, *labels):
        rendered = {node["text"].replace("\n", "") for node in self.nodes.values()}
        return all(label in rendered for label in labels)

    def label(self, text):
        node, = [node for node in self.nodes.values() if node["text"].replace("\n", "") == text]
        return node

    def select(self, label):
        self.click(self.label(label)["parent"])
        self.tick(150)


class ConnectUiProbe(CubeUiProbe):
    connect_workers = 0
    plugin_worker = None

    def spawn(self, name, entry, actions, attributes):
        if self.name(name) == b"chaos.plugin":
            assert self.ui_phase and self.plugin_worker is None and entry & 1 and not actions
            assert self.words(attributes + 12) == (8192,)
            self.plugin_worker = entry
            return 6
        if self.name(name) != b"chaos.connect":
            return super().spawn(name, entry, actions, attributes)
        assert self.ui_phase and entry & 1 and actions == 0
        assert self.words(attributes + 12) == (8192,)
        self.connect_workers += 1
        return 5

    def unmount(self, ident, root):
        self.ui_phase = True
        page = self.pages[ident]
        for offset in (92, 100):
            assert self.call(self.words(page + offset)[0], page) == 0
        self.gui("lvx_object_delete", root, 0, 0, 0)
        assert not any(rate == 250 for _, rate in self.timers.values())


def verify_connect_pages(ap, package, build):
    probe = ConnectUiProbe(ap, package)
    handle = probe.load((build / "chaos_core.ko").read_bytes(), b"chaos_connect_ui")
    assert handle in probe.allocations
    probe.tick(16)
    _, data, _, _, data_size = probe.words(handle + 0x74, 5)
    with (build / "chaos_core.elf").open("rb") as stream:
        elf = ELFFile(stream)
        bss = elf.get_section_by_name(".bss")
        data_end = data + data_size
        initialized = elf.get_section_by_name(".data")["sh_size"]
        alignment = bss["sh_addralign"]
        assert data_size == (initialized + alignment - 1) // alignment * alignment + bss["sh_size"]
        symbols = {}
        for name in ("PENDING", "DECISION", "RESOLVED", "GRANT_DECISION", "GRANTS_RESOLVED"):
            suffix = f"chaos_core7connect3p67{len(name)}{name}"
            symbol, = [symbol for symbol in elf.get_section_by_name(".symtab").iter_symbols()
                       if symbol.name.split(".", 1)[0].endswith(suffix)]
            assert elf.get_section(symbol["st_shndx"]).name == ".bss" and symbol["st_size"] == 4
            symbols[name] = data_end - bss["sh_size"] + symbol["st_value"]

    def set_state(name, value):
        probe.cpu.mem_write(symbols[name], struct.pack("<I", value))

    settings = probe.mount(1)
    page_prefix = probe.app[0] << 16
    probe.select("ChaosConnect")
    assert probe.navigation[-1] == page_prefix | 5
    connect = probe.mount(5)
    assert probe.visible("Connect", "启用", "未连接", "App 权限")
    toggle = probe.label("启用")["parent"]
    assert probe.nodes[toggle]["size"] == (324, 74)
    track, = [node for node in probe.nodes.values()
              if node["parent"] == toggle and node.get("size") == (76, 46)]
    assert (track["style"][7], track["style"][8]) == (228, 14)
    probe.click(toggle)
    probe.tick(250)
    assert probe.connect_workers == 1 and probe.visible("正在开启")
    probe.select("App 权限")
    assert probe.navigation[-1] == page_prefix | 6
    probe.unmount(5, connect)
    approval = probe.mount(6)
    assert probe.visible("暂无连接请求") and not probe.visible("允许投递模块")
    back, = [address for address, node in probe.nodes.items()
             if node["parent"] == approval and node.get("size") == (72, 72) and node["events"]]
    probe.click(back)
    assert probe.navigation[-1] == "back"
    probe.unmount(6, approval)

    set_state("PENDING", 31)
    connect = probe.mount(5)
    assert probe.visible("等待确认", "确认连接")
    probe.select("确认连接")
    assert probe.navigation[-1] == page_prefix | 6
    probe.unmount(5, connect)
    approval = probe.mount(6)
    actions = ("完整访问", "确认所选权限", "拒绝连接")
    toggles = ("模块管理", "文件浏览", "文件上传", "文件修改", "系统美化包", "远程终端", "截屏与录屏")
    assert probe.visible("仅本次连接", *actions, *toggles)
    for choice in actions:
        assert probe.nodes[probe.label(choice)["parent"]]["size"] == (324, 70)
    set_state("PENDING", 32)
    probe.select("完整访问")
    assert probe.words(symbols["GRANT_DECISION"]) == (0,)
    probe.unmount(6, approval)

    for epoch, title, mask, feedback in (
        (32, "完整访问", 127, "已按选择授权"),
        (33, "确认所选权限", 3, "已按选择授权"),
        (34, "拒绝连接", None, "已拒绝连接"),
        (35, "确认所选权限", 1, "已按选择授权"),
    ):
        set_state("PENDING", epoch)
        approval = probe.mount(6)
        if mask == 1:
            probe.select("截屏与录屏")
            probe.tick(250)
        probe.select(title)
        legacy = mask is None
        pending = "DECISION" if legacy else "GRANT_DECISION"
        resolved = "RESOLVED" if legacy else "GRANTS_RESOLVED"
        decision = ((epoch << 3) | 1) if legacy else ((epoch << 8) | mask)
        assert probe.words(symbols[pending]) == (decision,)
        probe.tick(250)
        assert probe.visible("正在确认")
        set_state(pending, 0)
        set_state("PENDING", 0)
        set_state(resolved, decision)
        probe.tick(250)
        assert probe.visible(feedback)
        probe.unmount(6, approval)
        set_state(resolved, 0)

    connect = probe.mount(5)
    set_state("PENDING", 36)
    before = len(probe.navigation)
    probe.tick(250)
    assert probe.navigation[before:] == [page_prefix | 6]
    probe.tick(250)
    assert len(probe.navigation) == before + 1
    set_state("PENDING", 0)
    probe.tick(250)
    probe.select("启用")
    probe.tick(250)
    assert probe.visible("未连接")
    probe.select("启用")
    probe.tick(250)
    assert probe.connect_workers == 1 and probe.visible("正在开启")
    probe.unmount(5, connect)
    probe.gui("lvx_object_delete", settings, 0, 0, 0)
    print("P67 ChaosConnect settings, task opt-in, session-bound approval and navigation passed.")


def check_more(probe, root, *, file_active):
    # Home can stay mounted underneath More and has its own management
    # entry. Count only the controls belonging to this active page.
    def within(handle):
        while handle in probe.nodes:
            if probe.nodes[handle]["flags"] & 1:
                return False
            if handle == root:
                return True
            handle = probe.nodes[handle]["parent"]
        return False

    visible = [node for h, node in probe.nodes.items() if node["text"] and within(h)]
    labels = [n["text"].replace("\n", "") for n in visible]
    has_extension = any(p["id"] == "feature_pack" for p in PACKAGES)
    assert all(labels.count(title) == 1 for title in ("更多", "工具", "编辑")), labels
    assert labels.count("文件管理") == int(file_active)
    assert labels.count("功能扩展包") == int(has_extension)
    assert labels.count("暂无已启用功能") == int(not file_active and not has_extension)
    if has_extension:
        entry = probe.nodes[visible[labels.index("功能扩展包")]["parent"]]
        assert any(code == 7 for _, code, _ in entry["events"])
        if file_active:
            tool = probe.nodes[visible[labels.index("文件管理")]["parent"]]
            assert tool["style"][8] < entry["style"][8]


def verify_tools(ap, package, core, contents):
    # A push keeps the outgoing tree mounted for the duration of the spring.
    # Advance the mock clock before checking which labels remain on screen.
    class ToolsProbe(CubeUiProbe):
        seconds = 91680

        def clock_gettime(self, clock_id, out):
            assert self.ui_phase
            self.cpu.mem_write(out, struct.pack("<qi", self.seconds, 0))
            return 0

        def tick(self, period):
            super().tick(period)
            if period == 150:
                self.seconds += 4
                super().tick(16)

    probe = ToolsProbe(ap, package)
    probe.boot(core)
    probe.files[b"/data"] = struct.pack("<B97s", 4, b"photos") + b"".join(
        struct.pack("<B97s", 8, f"root{index}".encode()) for index in range(9)
    )
    probe.files[b"/data/photos"] = struct.pack("<B97s", 8, PREVIEW_NAME.encode())
    probe.files[BROWSED_FILE] = b"Chaos preview"

    root = probe.mount(3)
    check_more(probe, root, file_active=False)
    probe.transfer(contents)
    probe.request_lifecycle(b"active\n")
    check_more(probe, root, file_active=True)
    probe.select("文件管理")
    assert probe.visible("文件管理", "当前路径", "/data", "photos", "目录")
    assert probe.visible("root8", "photos")
    assert not probe.visible("上一页") and not probe.visible("下一页")
    probe.select("photos")
    short, = (node['text'].replace("\n", "") for node in probe.nodes.values() if "…" in node["text"])
    assert short.startswith("节日") and short.endswith(".txt") and len(short) < len(PREVIEW_NAME)
    assert probe.visible("/data/photos", "上一级", "文件") and not probe.visible("photos")
    wrapped_title = probe.label(short)
    assert "\n" in wrapped_title["text"]
    row = probe.nodes[wrapped_title["parent"]]
    assert row["size"][1] > 112 and row["events"]
    assert probe.label("文件")["style"][8] > 61
    probe.select(short)
    assert probe.visible(PREVIEW_NAME)
    assert probe.visible("文件管理", "查看文件(文本)", "查看文件(HEX)", PREVIEW_PATH)
    wrapped_path = next(node for node in probe.nodes.values() if node["parent"] == probe.label("路径")["parent"] and node["text"].replace("\n", "") == PREVIEW_PATH)
    assert "\n" in wrapped_path["text"]
    path_card = probe.nodes[wrapped_path["parent"]]
    preview_card = probe.nodes[probe.label("查看文件(文本)")["parent"]]
    assert preview_card["style"][8] < path_card["style"][8]
    probe.select("查看文件(文本)")
    assert probe.visible("文本查看", "Chaos preview")
    back, = [node for node, model in probe.nodes.items()
             if model["events"] and model.get("size") == (72,72) and model["style"].get(7) == 6 and model["style"].get(8) == 6]
    probe.click(back)
    probe.tick(150)
    assert probe.visible("文件管理", "查看文件(HEX)")
    probe.select("查看文件(HEX)")
    assert probe.visible("HEX查看")
    assert any(node["text"].startswith("00000000\n43 68 61 6F") for node in probe.nodes.values())
    back, = [node for node, model in probe.nodes.items()
             if model["events"] and model.get("size") == (72,72) and model["style"].get(7) == 6 and model["style"].get(8) == 6]
    probe.click(back)
    probe.tick(150)
    # The selected entry was replaced after the information page opened.
    probe.files[b"/data/photos"] = struct.pack("<B97s", 10, PREVIEW_NAME.encode())
    opens = len(probe.opened)
    probe.select("查看文件(文本)")
    assert probe.visible("读取文件失败")
    assert all(path != BROWSED_FILE for path, _ in probe.opened[opens:])
    probe.request_lifecycle(b"disabled\n", request="disable_request")
    check_more(probe, root, file_active=False)
    assert not probe.visible("文件预览")
    assert not probe.handles


def verify_resource_lifecycle(ap, package, core, contents):
    probe = CubeProbe(ap, package)
    probe.boot(core)
    probe.transfer(contents)
    root, stage, previous, trial = (
        probe.resource_root, probe.resource_stage, probe.resource_previous, probe.resource_trial)
    old_file = root + b"/legacy/old.txt"
    before = b"previous version"
    preferences = probe.paths["settings_directory"] + b"/preferences"
    with ZipFile(BytesIO(contents)) as archive:
        files = {entry["path"].removeprefix("resources").encode(): archive.read(entry["path"])
                 for entry in package["resources"] if "offset" in entry}
    assert files and any(files.values()), "fixture must have a nonempty resource file"
    directories = {root + entry["path"].removeprefix("resources").encode()
                   for entry in package["resources"] if "offset" not in entry}
    probe.expected_constructor_resources = {root + path: value for path, value in files.items()}
    sample = next(path for path, data in files.items() if data)
    probe.directories.update({b"/data/cube", probe.paths["data_directory"],
                              probe.paths["settings_directory"], root, root + b"/legacy"})
    probe.files.update({old_file: before, preferences: b"keep"})

    probe.corrupt_writes.add(stage + sample)
    probe.request_lifecycle(b"io_error\n")
    assert probe.files[old_file] == before and not probe.registrations and stage not in probe.directories

    # An interrupted swap is restored before a new, independently failing stage.
    probe.directories.difference_update({root + b"/legacy"})
    probe.directories.update({previous, previous + b"/legacy"})
    probe.files[previous + b"/legacy/old.txt"] = probe.files.pop(old_file)
    probe.files.update({root + b"/partial": b"partial", trial: b"1"})
    probe.request_lifecycle(b"io_error\n")
    assert probe.files[old_file] == before and root + b"/partial" not in probe.files
    assert previous not in probe.directories and trial not in probe.files
    probe.corrupt_writes.clear()

    probe.rename_failures.add((stage, root))
    probe.request_lifecycle(b"io_error\n")
    assert probe.files[old_file] == before and not probe.registrations
    probe.rename_failures.clear()

    probe.request_lifecycle(b"waiting_ui\n", service_ui=False, pending=True)
    assert len(probe.registrations) == 1 and trial in probe.files
    del probe.files[probe.paths["load_request"]]
    probe.advance_ui(service_ui=False)
    assert probe.files[probe.paths["load_result"]] == b"cancelled\n"
    assert probe.files[old_file] == before and not probe.lifecycle

    probe.fail_activate = True
    probe.request_lifecycle(b"activation_failed\n")
    assert probe.files[old_file] == before and trial not in probe.files
    assert root + sample not in probe.files and probe.files[preferences] == b"keep"
    probe.fail_activate = False
    probe.request_lifecycle(b"active\n")
    assert directories <= probe.directories and old_file not in probe.files
    assert all(probe.files[root + path] == value for path, value in files.items())
    assert trial not in probe.files and previous not in probe.directories
    mkdir_calls = len(probe.created_directories)
    probe.request_lifecycle(b"active\n")
    assert len(probe.created_directories) == mkdir_calls and len(probe.registrations) == 1

    probe.unlink_failures.add(root + sample)
    probe.request_lifecycle(b"disabled_cleanup_pending\n", request="disable_request", pending=True)
    assert probe.files[preferences] == b"keep" and root + sample in probe.files
    probe.unlink_failures.clear()
    probe.advance_ui(service_ui=False)
    assert probe.files[probe.paths["load_result"]] == b"disabled\n"
    assert probe.files[preferences] == b"keep" and root not in probe.directories
    probe.request_lifecycle(b"delivery_required\n")
    probe.transfer(contents)
    probe.request_lifecycle(b"active\n")
    assert probe.files[preferences] == b"keep" and len(probe.registrations) == 1
    assert all(probe.files[root + path] == value for path, value in files.items())

    probe.request_lifecycle(b"disabled\n", request="disable_request")
    probe.transfer(contents)
    probe.directories.update({root, root + b"/legacy"})
    probe.files[old_file] = before
    probe.fail_activate = True
    probe.rename_failures.add((previous, root))
    probe.request_lifecycle(b"waiting_ui\n", pending=True)
    assert trial in probe.files and previous in probe.directories
    probe.request_lifecycle(b"disabled\n", request="disable_request")
    assert previous not in probe.directories and probe.files[preferences] == b"keep"
    print("P67 Cube resource lifecycle passed: stage, reset, rollback, cleanup and retransmission")


def verify_phone_control(ap, package, core, contents):
    probe = CubeProbe(ap, package)
    probe.boot(core)
    paths = probe.paths
    begin, stop, refresh = b"1234567890abcdef", b"0123456789abcdef", b"a1234567890bcdef"
    probe.files[paths["load_request"]] = begin + b"x\n"
    assert probe.advance() == 1_000_000
    assert paths["load_result"] not in probe.files and not probe.registrations
    probe.files[paths["load_request"]] = begin + b"\n"
    assert probe.advance() == 1_000_000
    assert probe.files[paths["load_result"]] == begin + b" delivery_required\n"
    probe.transfer(contents)
    probe.files[paths["load_request"]] = begin + b"\n"
    probe.advance_ui(service_ui=False)
    assert probe.files[paths["load_result"]] == begin + b" waiting_ui\n"
    probe.tick(150)
    probe.files[STATUS_REQUEST] = refresh + b"\n"
    probe.advance_ui(service_ui=False)
    assert probe.files[paths["load_result"]] == begin + b" active\n"
    assert probe.files[STATUS_REPLY].startswith(b"chaos-cube-status 1 " + refresh + b"\n")
    assert probe.files[STATUS_REPLY].splitlines()[1:] == probe.files[SNAPSHOT].splitlines()[1:]
    assert b"file_management active" in probe.files[STATUS_REPLY].splitlines()[1:]
    assert STATUS_REQUEST not in probe.files
    probe.files[paths["disable_request"]] = stop + b"\n"
    probe.unlink_failures.add(paths["module_path"])
    probe.advance_ui()
    assert probe.files[paths["load_result"]] == stop + b" disabled_cleanup_pending\n"
    assert b"file_management cleanup_pending\n" in probe.files[SNAPSHOT]
    probe.unlink_failures.clear()
    probe.advance_ui(service_ui=False)
    assert probe.files[paths["load_result"]] == stop + b" disabled\n"
    assert b"file_management disabled\n" in probe.files[SNAPSHOT]
    assert paths["disable_request"] not in probe.files
    print("P67 Cube phone control passed: short reads, token replies, fresh batch status and cleanup retry")


def verify_resource_monitor(ap, package, core, contents):
    probe = CubeUiProbe(ap, package)
    # Home scrolls under the fixed header. Coordinates are relative to the
    # full P67 surface, including the 80 px reserved for that header.
    header = 80

    def check_tools(offset):
        heading = probe.label("工具")
        assert probe.nodes[heading["parent"]]["size"] == (336, 480)
        assert heading["style"][8] == header + offset
        more = probe.nodes[probe.label("更多")["parent"]]
        assert more["parent"] == heading["parent"]
        assert more["style"][8] == header + offset + 50

    probe.files.update({
        b"/proc/cpuload": b"67.5%\n",
        b"/proc/meminfo": b"16384 2048 14336 0 0 1 1 Umem\n",
        b"/proc/fs/usage": b"littlefs 128M 48M 80M /data\n",
    })
    probe.boot(core)
    probe.mount(0)
    assert not probe.visible("--") and not probe.visible("67.5%")
    assert not probe.visible("CPU占用") and not probe.visible("内存占用")
    assert not any(node.get("source","").endswith("home_content.bin") for node in probe.nodes.values())
    check_tools(6)
    probe.transfer(contents)
    probe.request_lifecycle(b"active\n")
    probe.tick(1000)
    assert probe.visible("67.5%", "2K/16K", "48.0M/128.0M"), [
        node["text"] for node in probe.nodes.values() if node["text"]
    ]
    assert probe.visible("CPU占用","内存占用","存储占用")
    for title,y,h in (("CPU占用",12,112),("内存占用",136,125),("存储占用",273,125)):
        card=probe.nodes[probe.label(title)["parent"]]
        assert card["size"]==(324,h) and (card["style"][7],card["style"][8])==(7,header + y)
    check_tools(413)
    # Offscreen home must not keep sampling. Resume reuses registrations.
    Gallery.pause(probe,0)
    probe.files[b"/proc/cpuload"]=b"21.0%\n"
    probe.tick(1000)
    assert not probe.visible("21.0%")
    probe.ui_phase=True
    probe.call(probe.words(probe.pages[0]+80)[0],probe.pages[0]);probe.tick(1000)
    assert probe.visible("21.0%")
    probe.files[b"/proc/cpuload"]=b"67.5%\n";probe.tick(1000)
    saved = probe.paths["settings_directory"] + b"/preferences"
    probe.files[saved] = b"keep"
    probe.files[b"/proc/meminfo"] = b"invalid"
    probe.tick(1000)
    assert probe.visible("--", "67.5%", "48.0M/128.0M")
    assert not probe.visible("2K/16K")
    probe.fail_deactivate=True
    probe.request_lifecycle(b"deactivation_failed\n",request="disable_request")
    probe.tick(1000)
    assert probe.visible("CPU占用","内存占用","存储占用","67.5%")
    probe.fail_deactivate=False
    probe.request_lifecycle(b"disabled\n", request="disable_request")
    probe.tick(1000)
    assert not probe.visible("--") and not probe.visible("67.5%")
    assert not probe.visible("CPU占用") and not probe.visible("内存占用")
    assert not any(node.get("source","").endswith("home_content.bin") for node in probe.nodes.values())
    check_tools(6)
    assert probe.paths["published"] not in probe.files
    assert probe.paths["module_path"] not in probe.files
    assert probe.files[saved] == b"keep"
    probe.transfer(contents)
    probe.request_lifecycle(b"active\n")
    probe.tick(1000)
    assert probe.visible("67.5%") and len(probe.registrations) == 1
    check_tools(413)
    check_more(probe, probe.mount(3), file_active=False)
    print("P67 Cube resource monitor passed: native load, home readouts, invalid data, stop and retransmission")


def verify_delayed_automatic_start(ap, package, core, contents, report):
    if not package["bundled_asset"]:
        first = CubeProbe(ap, package)
        first.boot(core)
        p = first.paths
        assert not first.registrations and p["published"] not in first.files
        first.transfer(contents)
        first.request_lifecycle(b"active\n")
        assert first.files[p["enabled_path"]] == b"1"
        reboot = CubeProbe(ap, package)
        reboot.files.update(first.files)
        reboot.directories.update(first.directories)
        reboot.boot(core)
        assert reboot.files[p["load_result"]] == b"waiting_ui\n"
        reboot.tick(150)
        reboot.advance()
        assert reboot.files[p["load_result"]] == b"active\n"
        reboot.request_lifecycle(b"disabled\n", request="disable_request")
        assert p["module_path"] not in reboot.files and p["published"] not in reboot.files
        clean = CubeProbe(ap, package)
        clean.files.update(reboot.files)
        clean.directories.update(reboot.directories)
        clean.boot(core)
        assert not clean.registrations and p["published"] not in clean.files
        print("Little: phone install survived reboot and removal stayed removed.")
        return
    probe = CubeProbe(ap, package)
    p = probe.paths
    asset = (report["core_asset_directory"] + "/" + package["bundled_asset"]).encode()
    probe.files[asset] = contents
    probe.boot(core)
    # The UI can be painting the installer for several whole worker polls.
    for _ in range(3):
        assert probe.files[p["load_result"]] == b"waiting_ui\n"
        assert p["load_request"] not in probe.files and not probe.lifecycle
        assert probe.advance() == 1_000_000
    probe.files[p["load_request"]] = b"1"
    probe.tick(150)
    assert probe.advance() == 1_000_000
    assert probe.files[p["load_result"]] == b"active\n"
    assert probe.files[p["load_request"]] == b"1"  # This request has a different owner.
    assert len(probe.lifecycle) == 1
    print("P67 automatic start survived a busy UI and preserved an arriving load request.")


def verify_upgrade(ap, package, core, contents, image, report):
    probe = CubeProbe(ap, package)
    p = probe.paths
    probe.directories.update({b"/data/chaos", b"/data/cube", p["data_directory"],
                              p["settings_directory"]})
    old = b"/data/chaos/cube-file_management"
    legacy_image = old + b"-" + hashlib.sha256(image).hexdigest().encode() + b".ko"
    archived = b"old image"
    history = hashlib.sha256(archived).hexdigest().encode() + b".ko"
    other = b"/data/chaos/unknown.ko"
    mismatch = old + b"-" + b"0" * 64 + b".ko"
    saved = p["settings_directory"] + b"/saved"
    asset = (report["core_asset_directory"] + "/" + package["bundled_asset"]).encode() if package["bundled_asset"] else None
    if asset:
        probe.files[asset] = contents
    probe.files.update({old + b".enabled": b"0", old + b".cube": contents,
                        old + b".state": b"verified\n", legacy_image: image,
                        old + b"-" + history: archived, other: image,
                        mismatch: b"preserve", saved: b"keep"})
    probe.boot(core)
    assert not probe.registrations and not probe.handles
    assert b"file_management inactive_with_files\n" in probe.files[SNAPSHOT]
    assert probe.files[p["published"]] == contents and probe.files[p["module_path"]] == image
    assert probe.files[p["data_directory"] + b"/" + history] == archived
    assert probe.files[p["enabled_path"]] == b"0" and probe.files[p["status"]] == b"verified\n"
    assert probe.files[other] == image and probe.files[mismatch] == b"preserve"
    assert not {legacy_image, old + b".cube", old + b".enabled", old + b".state",
                old + b"-" + history} & probe.files.keys()
    assert probe.files[saved] == b"keep"
    # Interrupted migration cannot interpret a failed rename as a fresh install.
    retry = CubeProbe(ap, package)
    retry.files[old + b".enabled"] = b"0"
    if asset:
        retry.files[asset] = contents
    retry.rename_failures.add(p["enabled_path"])
    retry.boot(core)
    assert retry.files[old + b".enabled"] == b"0" and not retry.registrations
    retry.rename_failures.clear()
    assert retry.advance() == 1_000_000
    assert retry.files[p["enabled_path"]] == b"0" and not retry.registrations
    assert p["published"] not in retry.files
    if asset:
        closed = CubeProbe(ap, package)
        prior = b"previous catalogued archive"
        head = f"chaos-cube 1 {report['target_id']} {report['firmware_ap_sha256']}\n"
        closed.files[CATALOG] = (head + "file_management " + hashlib.sha256(prior).hexdigest() + "\n").encode()
        closed.files.update({old + b".cube": prior, asset: contents, old + b".enabled": b"0"})
        closed.boot(core)
        assert closed.files[p["published"]] == contents and not closed.registrations
        assert closed.files[p["enabled_path"]] == b"0" and old + b".cube" not in closed.files
    print("P67 flat upgrade passed: disabled, settings, history, unknown files and retry")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    parser.add_argument("build", type=Path)
    parser.add_argument("--resource-monitor", action="store_true")
    args = parser.parse_args()
    ap = args.ap.read_bytes()
    report = json.loads((args.build / "build-report.json").read_text(encoding="utf-8"))
    assert report["target_id"] == "p67-3.101.043"
    assert hashlib.sha256(ap).hexdigest() == report["firmware_ap_sha256"]
    wanted = "resource_monitor" if args.resource_monitor else "file_management"
    package = next(p for p in report["cube_intake"]["packages"] if p["id"] == wanted)
    PACKAGES[:] = report["cube_intake"]["packages"] + report["cube_intake"].get("detached", [])
    verify_connect_pages(ap, package, args.build)
    contents = (args.build / package["artifact"]).read_bytes()
    assert hashlib.sha256(contents).hexdigest() == package["package_sha256"]
    with ZipFile(BytesIO(contents)) as archive:
        image = archive.read("module.ko")
    core = (args.build / "chaos_core.ko").read_bytes()
    if args.resource_monitor:
        verify_resource_monitor(ap, package, core, contents)
        return
    verify_delayed_automatic_start(ap, package, core, contents, report)
    verify_upgrade(ap, package, core, contents, image, report)
    probe = CubeProbe(ap, package)
    paths = probe.paths
    probe.files[paths["load_result"]] = b"active\n"
    probe.files[CATALOG] = b"previous build"
    probe.files[SNAPSHOT] = b"chaos-cube-status 1\nfile_management active\n"
    probe.boot(core)
    expected_catalog = f"chaos-cube 1 {report['target_id']} {report['firmware_ap_sha256']}\n"
    expected_catalog += "".join(f"{item['id']} {item.get('catalog_sha256', item['package_sha256'])}\n"
                                for item in PACKAGES)
    assert probe.files[CATALOG] == expected_catalog.encode()
    assert b"file_management disabled\n" in probe.files[SNAPSHOT]
    assert paths["load_result"] not in probe.files
    assert paths["status"] not in probe.files and paths["published"] not in probe.files

    probe.files[paths["inbox"]] = contents[:-1]
    assert probe.advance() == 1_000_000
    probe.assert_status(b"unverified\n")
    assert paths["published"] not in probe.files and paths["claimed"] not in probe.files
    assert paths["module_path"] not in probe.files

    probe.files[paths["inbox"]] = contents
    probe.rename_failures.add(paths["module_path"])
    assert probe.advance() == 1_000_000
    probe.assert_status(b"io_error\n")
    assert probe.files[paths["claimed"]] == contents
    assert paths["published"] not in probe.files and paths["module_path"] not in probe.files
    probe.rename_failures.clear()
    assert probe.advance() == 1_000_000
    probe.assert_status(b"verified\n")
    assert probe.files[paths["published"]] == contents
    assert probe.files[paths["module_path"]] == image
    assert b"file_management inactive_with_files\n" in probe.files[SNAPSHOT]
    assert paths["inbox"] not in probe.files and paths["claimed"] not in probe.files

    probe.files[paths["inbox"]] = bytes([contents[0] ^ 1]) + contents[1:]
    assert probe.advance() == 1_000_000
    probe.assert_status(b"unverified\n")
    assert probe.files[paths["published"]] == contents

    probe.files[paths["inbox"]] = contents + b"tail"
    assert probe.advance() == 1_000_000
    probe.assert_status(b"unverified\n")
    assert probe.files[paths["published"]] == contents

    for stage in ("stage", "module_stage"):
        probe.files[paths["claimed"]] = contents
        probe.corrupt_writes.add(paths[stage])
        assert probe.advance() == 1_000_000
        probe.assert_status(b"io_error\n")
        assert probe.files[paths["claimed"]] == contents
        assert probe.files[paths["published"]] == contents
        assert probe.files[paths["module_path"]] == image
        probe.corrupt_writes.clear()
        assert probe.advance() == 1_000_000
        probe.assert_status(b"verified\n")
        assert paths["claimed"] not in probe.files and probe.files[paths["published"]] == contents

    probe.files[paths["inbox"]] = contents
    probe.rename_failures.add(paths["published"])
    assert probe.advance() == 1_000_000
    probe.assert_status(b"io_error\n")
    assert probe.files[paths["claimed"]] == contents
    assert probe.files[paths["published"]] == contents
    probe.files[paths["inbox"]] = contents[:-1]
    probe.rename_failures.clear()
    assert probe.advance() == 1_000_000
    probe.assert_status(b"verified\n")
    assert paths["claimed"] not in probe.files and probe.files[paths["inbox"]] == contents[:-1]
    assert probe.advance() == 1_000_000
    probe.assert_status(b"unverified\n")
    assert probe.files[paths["published"]] == contents
    assert paths["claimed"] not in probe.files and paths["inbox"] not in probe.files
    assert probe.files[paths["module_path"]] == image
    assert not probe.registrations
    probe.files[paths["module_path"]] = bytes([image[0] ^ 1]) + image[1:]
    # A deployed image that no longer matches the approved digest is treated as
    # undelivered so a new delivery can replace it.
    probe.request_lifecycle(b"delivery_required\n")
    assert not probe.registrations and paths["settings_directory"] not in probe.created_directories
    probe.files[paths["module_path"]] = image
    probe.files[paths["settings_directory"]] = b"directory path occupied"
    probe.request_lifecycle(b"io_error\n")
    assert not probe.registrations
    assert probe.files.pop(paths["settings_directory"]) == b"directory path occupied"
    probe.request_lifecycle(b"waiting_ui\n", service_ui=False, pending=True)
    assert probe.created_directories == [b"/data/cube"] + [
        p["data_directory"].encode() for p in PACKAGES] + [paths["settings_directory"]]
    descriptor, = probe.registrations
    assert bytes(probe.cpu.mem_read(descriptor + 4, 4)) == b"CBA1"
    assert struct.unpack("<I", probe.cpu.mem_read(descriptor + 16, 4))[0] & 0xFFFF == 6
    probe.files.pop(paths["load_request"])
    probe.advance_ui(service_ui=False)
    assert probe.files[paths["load_result"]] == b"cancelled\n"
    probe.tick(150)
    assert not probe.lifecycle
    probe.request_lifecycle(b"waiting_ui\n", service_ui=False, pending=True)
    probe.advance_ui(service_ui=False)
    assert probe.files[paths["load_result"]] == b"waiting_ui\n" and not probe.lifecycle
    probe.tick(150)
    probe.advance_ui(service_ui=False)
    assert probe.files[paths["load_result"]] == b"active\n"
    probe.request_lifecycle(b"active\n")
    assert probe.registrations == [descriptor]
    assert len(probe.lifecycle) == 1
    assert b"file_management active\n" in probe.files[SNAPSHOT]
    _, host, owner = probe.lifecycle[0]

    probe.fail_deactivate = True
    probe.request_lifecycle(b"deactivation_failed\n", request="disable_request")
    assert probe.files[paths["published"]] == contents and probe.files[paths["module_path"]] == image
    probe.request_lifecycle(b"active\n")
    probe.fail_deactivate = False
    saved = paths["settings_directory"] + b"/preferences"
    probe.files[saved] = b"example setting"
    probe.files[paths["load_request"]] = b""
    probe.unlink_failures.add(paths["module_path"])
    probe.request_lifecycle(b"disabled_cleanup_pending\n", request="disable_request", pending=True)
    assert b"file_management cleanup_pending\n" in probe.files[SNAPSHOT]
    assert paths["load_request"] not in probe.files and paths["published"] not in probe.files
    assert probe.files[paths["module_path"]] == image
    probe.unlink_failures.clear()
    probe.advance_ui(service_ui=False)
    assert probe.files[paths["load_result"]] == b"disabled\n"
    assert b"file_management disabled\n" in probe.files[SNAPSHOT]
    assert paths["disable_request"] not in probe.files and paths["module_path"] not in probe.files
    assert paths["status"] not in probe.files and probe.files[saved] == b"example setting"
    assert paths["settings_directory"] in probe.directories
    probe.request_lifecycle(b"disabled\n", request="disable_request")
    assert [event[0] for event in probe.lifecycle] == ["activate", "deactivate", "deactivate"]

    probe.request_lifecycle(b"delivery_required\n")
    probe.transfer(contents)
    probe.fail_activate = True
    probe.request_lifecycle(b"activation_failed\n")
    assert [event[0] for event in probe.lifecycle[-2:]] == ["activate", "deactivate"]
    probe.fail_activate = False
    probe.request_lifecycle(b"active\n")
    event, next_host, next_owner = probe.lifecycle[-1]
    assert event == "activate" and next_host == host and next_owner != owner
    assert probe.registrations == [descriptor]
    probe.request_lifecycle(b"disabled\n", request="disable_request")
    probe.transfer(contents)
    probe.fail_activate = probe.fail_deactivate = True
    probe.request_lifecycle(b"restart_required\n")
    attempts = len(probe.lifecycle)
    probe.request_lifecycle(b"restart_required\n")
    probe.request_lifecycle(b"restart_required\n", request="disable_request")
    assert len(probe.lifecycle) == attempts
    assert probe.files[saved] == b"example setting" and probe.files[paths["published"]] == contents

    frame = SCRATCH + 0x1000
    probe.cpu.mem_write(frame, struct.pack("<4sIII", b"CBR1", descriptor, 0, 0))
    assert probe.call(probe.device_write, 0, frame, 16) == 0xFFFFFFF3

    foreign = CubeProbe(ap, package)
    foreign.foreign_registration = True
    foreign.boot(core)
    foreign.files[paths["inbox"]] = contents
    assert foreign.advance() == 1_000_000
    foreign.request_lifecycle(b"registration_failed\n")
    foreign.request_lifecycle(b"registration_failed\n")
    assert len(foreign.registrations) == 1

    collision = CubeProbe(ap, package)
    collision.reject_driver = True
    collision.boot(core)
    collision.request_lifecycle(b"driver_unavailable\n")
    assert not collision.registrations
    verify_tools(ap, package, core, contents)
    verify_phone_control(ap, package, core, contents)
    if package["resources"]:
        verify_resource_lifecycle(ap, package, core, contents)
    print("P67 Cube intake passed: native lifecycle, cleanup, retransmission, Tools, directory, text and HEX preview")


if __name__ == "__main__":
    main()
