#!/usr/bin/env python3
"""Run the P67 Core Cube intake with the original loader and a modeled VFS."""

import argparse
import hashlib
from io import BytesIO
import json
from pathlib import Path
import struct
from zipfile import ZipFile

from unicorn import UC_HOOK_CODE
from unicorn.arm_const import (
    UC_ARM_REG_LR, UC_ARM_REG_PC, UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_SP,
)

from run_p67_core_probe_checks import CoreProbe
from run_p67_gallery_checks import Gallery
from run_p67_stock_module_checks import SCRATCH


PREVIEW_NAME = "节日 photos-media_manage_data.txt"
PREVIEW_PATH = "/data/photos/" + PREVIEW_NAME
BROWSED_FILE = PREVIEW_PATH.encode()


class CubeProbe(CoreProbe):
    def __init__(self, ap, package):
        super().__init__(ap, {}, b"")
        self.package = package
        self.paths = {key: package[key].encode("ascii") for key in
                      ("inbox", "claimed", "stage", "published", "status", "status_stage",
                       "module_stage", "module_path", "load_request", "disable_request", "load_result",
                       "load_result_stage", "data_directory", "settings_directory")}
        self.directories = {b"/data"}
        self.created_directories = []
        self.worker_instruction_budget = 30_000_000
        self.registrations = []
        self.device_write = None
        self.reject_driver = False
        self.foreign_registration = False
        self.lifecycle = []
        self.fail_activate = False
        self.fail_deactivate = False
        services = {0x0C1AFF60: self.register_driver, 0x0C1D05E8: self.mkdir}
        self.services.update(services)
        for address in services:
            self.cpu.hook_add(UC_HOOK_CODE, self.run_service, begin=address, end=address)
        self.cpu.mem_write(0x200B24D4, struct.pack("<I", SCRATCH + 0x800))

    def boot(self, image):
        assert self.load(image, b"chaos_core_cube") in self.allocations
        self.tick(50)
        assert self.worker is not None
        assert self.advance() == 1_000_000

    def register_driver(self, name, operations, mode, private):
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
        managed = (b"/data/cube", self.paths["data_directory"], self.paths["settings_directory"])
        if path not in managed:
            return super().open(pointer, flags)
        assert flags == 0x1C01 and not self.ui_phase
        if path in self.files:
            return -20
        if path not in self.directories:
            return -2
        fd = next(fd for fd in range(3, 20) if fd not in self.handles)
        self.handles[fd] = (path, 0)
        return fd

    def mkdir(self, pointer, mode):
        path = self.name(pointer)
        assert not self.ui_phase and mode == 0o700
        assert path.rsplit(b"/", 1)[0] in self.directories
        assert path not in self.files and path not in self.directories
        self.directories.add(path)
        self.created_directories.append(path)
        return 0

    def run_service(self, cpu, address, size, data):
        if address == 0x0C1D2640:
            fd = cpu.reg_read(UC_ARM_REG_R0)
            if self.handles[fd][0] == b"/dev/cube":
                assert self.device_write and cpu.reg_read(UC_ARM_REG_R2) == 16
                source = cpu.reg_read(UC_ARM_REG_R1)
                magic, descriptor, first, second = struct.unpack("<4sIII", cpu.mem_read(source, 16))
                assert magic == b"CBR1" and first == second == 0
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
        assert (size, abi) == (20, 1) and owner > 0 and open_page & redraw & 1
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
        assert self.ui_phase and pages and count == 4
        app_id, = struct.unpack("<H", self.cpu.mem_read(descriptor + 16, 2))
        self.app = (app_id, descriptor)
        return 0

    def spawn(self, name, entry, actions, attributes):
        assert self.ui_phase and self.name(name) == b"chaos.cube" and actions == 0
        assert entry & 1 and self.worker is None
        stack_size, = struct.unpack("<I", self.cpu.mem_read(attributes + 12, 4))
        assert stack_size == 8192
        assert bytes(self.cpu.mem_read(self.cpu.reg_read(UC_ARM_REG_SP), 8)) == bytes(8)
        self.worker = entry
        return 4

    def read(self, fd, target, length):
        path, _ = self.handles[fd]
        if path in (self.paths["claimed"], self.paths["stage"], self.paths["module_stage"]):
            length = min(91, length)
        return super().read(fd, target, length)

    def rename(self, source, destination):
        if self.name(source) not in self.files:
            return -1
        return super().rename(source, destination)

    def write(self, fd, source, length):
        path, offset = self.handles[fd]
        assert path in (self.paths["stage"], self.paths["status_stage"], self.paths["module_stage"],
                        self.paths["load_result_stage"])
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
        self.services[0x0C201FE0] = self.clock_gettime
        self.cpu.hook_add(UC_HOOK_CODE, self.run_service, begin=0x0C201FE0, end=0x0C201FE0)

    def clock_gettime(self, clock_id, out):
        assert self.ui_phase
        self.cpu.mem_write(out, struct.pack("<qi", 91680, 0))
        return 0

    def create_timer(self, callback, period, context):
        if period != 1000:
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
        super().tick(period)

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


def verify_tools(ap, package, core, contents):
    probe = CubeUiProbe(ap, package)
    probe.boot(core)
    probe.files[b"/data"] = struct.pack("<B97s", 4, b"photos") + b"".join(
        struct.pack("<B97s", 8, f"root{index}".encode()) for index in range(9)
    )
    probe.files[b"/data/photos"] = struct.pack("<B97s", 8, PREVIEW_NAME.encode())
    probe.files[BROWSED_FILE] = b"Chaos preview"
    probe.mount(3)
    assert probe.visible("工具", "暂无已启用功能") and not probe.visible("文件管理")
    probe.transfer(contents)
    probe.request_lifecycle(b"active\n")
    assert probe.visible("文件管理") and not probe.visible("暂无已启用功能")
    probe.select("文件管理")
    assert probe.visible("文件管理", "当前路径", "/data", "photos", "目录")
    probe.select("下一页")
    assert probe.visible("上一页", "root8") and not probe.visible("photos")
    probe.select("上一页")
    probe.select("photos")
    assert probe.visible("/data/photos", PREVIEW_NAME, "文件") and not probe.visible("photos")
    wrapped_title = probe.label(PREVIEW_NAME)
    assert "\n" in wrapped_title["text"]
    row = probe.nodes[wrapped_title["parent"]]
    assert row["size"][1] > 112 and row["events"]
    assert probe.label("文件")["style"][8] > 61
    probe.select(PREVIEW_NAME)
    assert probe.visible("文件信息", "查看内容", "查看 HEX", PREVIEW_PATH)
    wrapped_path = probe.label(PREVIEW_PATH)
    assert "\n" in wrapped_path["text"]
    path_card = probe.nodes[wrapped_path["parent"]]
    preview_card = probe.nodes[probe.label("查看内容")["parent"]]
    assert preview_card["style"][8] >= path_card["style"][8] + path_card["size"][1]
    probe.select("查看内容")
    assert probe.visible("文件预览", "Chaos preview")
    back, = [node for node, model in probe.nodes.items()
             if model["events"] and model["style"].get(7) == 6 and model["style"].get(8) == 6]
    probe.click(back)
    probe.tick(150)
    assert probe.visible("文件信息", "查看 HEX")
    probe.select("查看 HEX")
    assert probe.visible("文件预览", "HEX")
    assert any(node["text"].startswith("43 68 61 6F 73") for node in probe.nodes.values())
    back, = [node for node, model in probe.nodes.items()
             if model["events"] and model["style"].get(7) == 6 and model["style"].get(8) == 6]
    probe.click(back)
    probe.tick(150)
    # The selected entry was replaced after the information page opened.
    probe.files[b"/data/photos"] = struct.pack("<B97s", 10, PREVIEW_NAME.encode())
    opens = len(probe.opened)
    probe.select("查看内容")
    assert probe.visible("读取文件失败")
    assert all(path != BROWSED_FILE for path, _ in probe.opened[opens:])
    probe.request_lifecycle(b"disabled\n", request="disable_request")
    assert probe.visible("工具", "暂无已启用功能")
    assert not probe.visible("文件管理") and not probe.visible("文件预览")
    assert not probe.handles


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    parser.add_argument("build", type=Path)
    args = parser.parse_args()
    ap = args.ap.read_bytes()
    report = json.loads((args.build / "build-report.json").read_text(encoding="utf-8"))
    assert report["target_id"] == "p67-3.101.043"
    assert hashlib.sha256(ap).hexdigest() == report["firmware_ap_sha256"]
    package, = report["cube_intake"]["packages"]
    contents = (args.build / package["artifact"]).read_bytes()
    assert hashlib.sha256(contents).hexdigest() == package["package_sha256"]
    with ZipFile(BytesIO(contents)) as archive:
        image = archive.read("module.ko")
    core = (args.build / "chaos_core.ko").read_bytes()
    probe = CubeProbe(ap, package)
    paths = probe.paths
    probe.files[paths["load_result"]] = b"active\n"
    probe.boot(core)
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
    probe.request_lifecycle(b"unverified\n")
    assert not probe.registrations and not probe.created_directories
    probe.files[paths["module_path"]] = image
    probe.files[paths["settings_directory"]] = b"directory path occupied"
    probe.request_lifecycle(b"io_error\n")
    assert not probe.registrations
    assert probe.files.pop(paths["settings_directory"]) == b"directory path occupied"
    probe.request_lifecycle(b"waiting_ui\n", service_ui=False, pending=True)
    assert probe.created_directories == [b"/data/cube", paths["data_directory"], paths["settings_directory"]]
    descriptor, = probe.registrations
    assert bytes(probe.cpu.mem_read(descriptor + 4, 4)) == b"CBA1"
    assert struct.unpack("<I", probe.cpu.mem_read(descriptor + 16, 4))[0] & 0xFFFF == 3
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
    assert paths["load_request"] not in probe.files and paths["published"] not in probe.files
    assert probe.files[paths["module_path"]] == image
    probe.unlink_failures.clear()
    probe.advance_ui(service_ui=False)
    assert probe.files[paths["load_result"]] == b"disabled\n"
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
    print("P67 Cube intake passed: native lifecycle, cleanup, retransmission, Tools, directory, text and HEX preview")


if __name__ == "__main__":
    main()
