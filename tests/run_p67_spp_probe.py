#!/usr/bin/env python3
"""Execute the P67 SPP wrapper with stock firmware and a simulated BT service."""

import argparse
from hashlib import sha256
from io import BytesIO
import os
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
from uuid import UUID

from run_p67_stock_module_checks import ELFFile, P67_V4, ROOT, SCRATCH, StockLoader, UC_HOOK_CODE
from unicorn.arm_const import UC_ARM_REG_SP

from p67_v4_firmware import inputs
from build import generate_bindings, generate_identity, link_module, load_target_config

TARGET = "p67-3.101.043"
APP = SCRATCH + 0x700
PORT = 19
SERVICE_UUID = UUID("43434e31-0001-4a10-8000-4348414f5301")


class Radio(StockLoader):
    def __init__(self, ap: bytes):
        super().__init__(ap)
        self.events = []
        self.responses = {}
        self.link_state = {}
        self.client = None
        self.proxy_callback = None
        self.v4 = self.target == P67_V4
        self.commands = ((0xFC, 0xFD, 0xFE, 0xFF, 0x101, 0x63, 0x60) if self.v4 else
                         (0xF2, 0xF3, 0xF4, 0xF5, 0xF7, 0x5D, 0x5A))
        stubs = {
            0x0C34BC40: self.init_client,
            0x0CA45E9C: lambda: 37,
            0x0C350D44: self.register_client,
            0x0C350EC4: self.unregister_client,
            0x0C34BB5C: self.close_client,
            0x0C3484D4: lambda kind: APP if kind == 1 else 0,
            0x0C348538: self.add_callbacks,
            0x0C3485BC: self.detach_callbacks,
            0x0C348640: self.release_app,
            0x0C34BB44: self.release_app,
            0x0C34BA98: self.radio_ipc,
            0x0C596E18: self.fill,
        } if self.v4 else {
            0x0C3AC5E8: self.init_client,
            0x0C2093EC: lambda: 37,
            0x0C3B17A4: self.register_client,
            0x0C3B1924: self.unregister_client,
            0x0C3AC53C: self.close_client,
            0x0C3A9688: lambda kind: APP if kind == 1 else 0,
            0x0C3A96EC: self.add_callbacks,
            0x0C3A9770: self.detach_callbacks,
            0x0C3A97F4: self.release_app,
            0x0C3AC528: self.release_app,
            0x0C3AC47C: self.radio_ipc,
        }
        self.services.update(stubs)
        for address in stubs:
            self.cpu.hook_add(UC_HOOK_CODE, self.run_service, begin=address, end=address)

    def init_client(self, client, kind, _name, _arg):
        assert kind == 1 and self.allocations[client] == (0xF8 if self.v4 else 0xD4)
        self.client = client
        self.cpu.mem_write(client, struct.pack("<I", 41))
        self.events.append("initialize client")
        return 0

    def register_client(self, client, _, same_group, _name):
        assert client == self.client and not same_group
        group, = struct.unpack("<I", self.cpu.mem_read(self.cpu.reg_read(UC_ARM_REG_SP), 4))
        assert group == 37
        self.events.append("register client")
        return 0

    def unregister_client(self, handle):
        assert handle == 41
        self.events.append("unregister client")
        return 0

    def close_client(self, client):
        assert client == self.client
        self.events.append("close client")
        return 0

    def add_callbacks(self, app, _, callbacks):
        assert app == APP
        length, pty, connection, proxy = struct.unpack("<4I", self.cpu.mem_read(callbacks, 16))
        assert length == 16 and pty == 0 and connection & proxy & 1
        self.proxy_callback = proxy
        self.events.append("add callbacks")
        return APP

    def detach_callbacks(self, app, _, callback_handle):
        assert app == callback_handle == APP
        self.events.append("detach callbacks")
        return 0

    def release_app(self, first, second=0):
        assert first == APP or (first == self.client and second == APP)
        self.events.append("release app")
        return 0

    def radio_ipc(self, client, message, opcode):
        assert client == self.client
        register, unregister, listen, stop, disconnect, bonded, encrypted = self.commands
        status = self.responses.get(opcode, 0)
        payload = message + 0x40
        if opcode == listen:
            assert bytes(self.cpu.mem_read(payload, 20)) == b"\x10\0\0\0" + SERVICE_UUID.int.to_bytes(16, "little")
            assert bytes(self.cpu.mem_read(payload + 20, 3)) == bytes([PORT, 0, 1])
        elif opcode == stop:
            assert bytes(self.cpu.mem_read(payload, 2)) == bytes([PORT, 0])
        elif opcode == register:
            self.events.append(opcode)
            if status == 0:
                self.cpu.mem_write(message + 16, struct.pack("<I", 1))
            return status
        elif opcode in (encrypted, bonded):
            assert bytes(self.cpu.mem_read(payload - 4, 7)) == bytes([1, 2, 3, 4, 5, 6, 1])
            self.cpu.mem_write(message + 12, bytes([self.link_state.get(opcode, 0)]))
            self.events.append(opcode)
            return status
        elif opcode == disconnect:
            assert bytes(self.cpu.mem_read(payload, 8)) == bytes([1, 2, 3, 4, 5, 6, 4, 0])
        else:
            assert opcode == unregister
        self.cpu.mem_write(message + 12, struct.pack("<I", status))
        self.events.append(opcode)
        return 0

    def load_probe(self, image):
        elf = ELFFile(BytesIO(image))
        # Keep the production worker's static buffers clear of both test stacks.
        self.cpu.mem_map(0x22000000, 0x20000)
        for segment in elf.iter_segments():
            if segment["p_type"] == "PT_LOAD" and segment["p_filesz"]:
                self.cpu.mem_write(segment["p_vaddr"], segment.data())
        return elf["e_entry"]

    def notify_proxy(self, state, name=None, *, app=APP, channel=PORT, port=4):
        assert self.proxy_callback is not None
        address = SCRATCH + 0x1000
        self.cpu.mem_write(address, bytes([1, 2, 3, 4, 5, 6]))
        if name is not None:
            self.cpu.mem_write(address + 8, name + b"\0")
        self.cpu.mem_write(SCRATCH + 0xF000, struct.pack("<II", port, address + 8 if name is not None else 0))
        self.call(self.proxy_callback, app, address, state, channel)


def build_probe(device, profile, symbols, mirage_module):
    with tempfile.TemporaryDirectory(prefix="chaos-spp-probe-") as path:
        work = Path(path)
        header = work / "bindings.rs"
        generate_bindings(symbols, profile["target_id"], header)
        identity = work / "identity.rs"
        generate_identity(device, profile, identity)
        rust = {**os.environ, "CHAOS_SPP_BINDINGS": str(header), "CHAOS_SPP_IDENTITY": str(identity)}
        library = work / "probe.a"
        exe = work / "probe.elf"
        compile_probe = [
            "rustc", "--edition=2021", "--crate-type=staticlib", "-Clto=fat", "-Ccodegen-units=1",
            "--target=thumbv8m.main-none-eabi", "-Copt-level=z", "-Cpanic=abort",
            "--cfg=chaos_target_generated", '--cfg=feature="cube-intake"', "tests/p67_spp_probe.rs",
        ]
        if profile["target_id"] == P67_V4:
            compile_probe += ["--cfg=chaos_p67_v4"]
        subprocess.run([*compile_probe, "-o", library], cwd=ROOT, env=rust, check=True)
        linker = shutil.which("ld.lld")
        if linker is None:
            raise RuntimeError("ld.lld is required")
        script = work / "probe.ld"
        script.write_text(
            "SECTIONS { .text 0x22000000 : { *(.text .text.*) } "
            ".rodata : { *(.rodata .rodata.*) } .data : { *(.data .data.*) } "
            ".bss : { *(.bss .bss.*) } /DISCARD/ : { *(.ARM.exidx*) } }"
        )
        subprocess.run([linker, "-T", script, "--entry=spp_probe", "--undefined=spp_probe",
                        "--gc-sections", "-o", exe, library],
                       check=True)
        if mirage_module is not None:
            from toolchain.elf_postprocess import validate_and_postprocess

            mirage_library = work / "mirage.a"
            mirage_obj = work / "mirage.o"
            mirage_elf = work / "mirage.elf"
            subprocess.run([*compile_probe, "--cfg=chaos_spp_mirage", "-o", mirage_library],
                           cwd=ROOT, env=rust, check=True)
            subprocess.run([linker, "-r", "--undefined=spp_probe", "-o", mirage_obj, mirage_library], check=True)
            link_module(mirage_obj, mirage_elf)
            mirage_module.parent.mkdir(parents=True, exist_ok=True)
            validate_and_postprocess(mirage_elf, mirage_module)
        return exe.read_bytes()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    parser.add_argument("--mirage-module", type=Path, help="Write a QA-only listener module")
    args = parser.parse_args()
    ap = args.ap.read_bytes()
    radio = Radio(ap)
    if radio.v4:
        if args.mirage_module is not None:
            parser.error("P67 v4 SPP checks are ARM model only")
        device, profile, symbols = inputs(ap)
    else:
        device, profile, symbols = load_target_config(TARGET)
    assert sha256(ap).hexdigest() == profile["ap_sha256"]
    elf = build_probe(device, profile, symbols, args.mirage_module)
    entry = radio.load_probe(elf)

    # Exercise the production UI support check independently of the SPP driver.
    # Both firmware lines must match the complete Build, including its delimiter.
    assert radio.call(entry, 6) == 1, "ChaosConnect rejected the exact AP"
    for key, field in (("version_address", "firmware_version"), ("build_address", "firmware_build")):
        address = profile["boot_identity"][key]
        for offset in range(len(profile[field].encode()) + 1):
            at = address + offset
            old = bytes(radio.cpu.mem_read(at, 1))
            radio.cpu.mem_write(at, bytes([old[0] ^ 1]))
            assert radio.call(entry, 6) == 0, (field, offset)
            radio.cpu.mem_write(at, old)
    assert radio.call(entry, 6) == 1 and not radio.events

    register, unregister, listen, stop, disconnect, bonded, encrypted = radio.commands
    radio.responses[register] = 9
    assert radio.call(entry, 0) == 2
    assert radio.events == ["initialize client", "register client", "add callbacks", register,
                            "release app", "unregister client", "close client"]
    assert not radio.allocations
    radio.events.clear()
    radio.responses.clear()

    radio.responses[listen] = 9
    assert radio.call(entry, 0) == 0x109
    assert radio.events == ["initialize client", "register client", "add callbacks", register, listen]
    radio.events.clear()
    radio.responses.clear()
    assert radio.call(entry, 0) == 0
    assert radio.call(entry, 0) == 0 and radio.events == [listen]

    assert radio.call(entry, 3) == 0 and radio.events[-1] == bonded
    radio.link_state[bonded] = 1
    assert radio.call(entry, 3) == 0 and radio.events[-2:] == [bonded, encrypted]
    radio.link_state[encrypted] = 1
    assert radio.call(entry, 3) == 1
    radio.responses[encrypted] = 6
    assert radio.call(entry, 3) == 0
    radio.responses.clear()
    assert radio.call(entry, 4) == 0 and radio.events[-1] == disconnect

    radio.notify_proxy(0, b"btspp-srv-4", app=APP + 4)
    radio.notify_proxy(0, b"btspp-srv-4", channel=PORT + 1)
    radio.notify_proxy(2)
    assert radio.call(entry, 2) == 0
    radio.notify_proxy(0, b"btspp-srv-4")
    radio.notify_proxy(3)
    radio.notify_proxy(1)
    assert [radio.call(entry, 2) for _ in range(4)] == [0x404, 0x504, 0x504, 0]
    radio.notify_proxy(0, b"btspp-srv-4/other")
    assert radio.call(entry, 2) == 4
    radio.notify_proxy(0, b"btspp-srv-5")
    assert radio.call(entry, 2) == 4
    for _ in range(5):
        radio.notify_proxy(1)
    assert radio.call(entry, 2) == 4 and radio.call(entry, 2) == 0
    radio.notify_proxy(1)
    assert radio.call(entry, 5) == 0 and radio.call(entry, 2) == 0

    radio.responses[stop] = 6
    assert radio.call(entry, 1) == 0x206 and radio.events[-1] == stop
    radio.events.clear()
    radio.responses.clear()
    assert radio.call(entry, 1) == 0
    assert radio.events == [stop, "detach callbacks", "release app", unregister,
                            "unregister client", "close client"]
    assert not radio.allocations
    assert radio.call(entry, 1) == 0 and radio.events.count(unregister) == 1

    radio.responses[unregister] = 9
    assert radio.call(entry, 0) == 0 and radio.call(entry, 1) == 0x300
    count = len(radio.events)
    assert radio.call(entry, 0) == 3 and radio.call(entry, 1) == 3
    assert len(radio.events) == count
    print(f"{radio.target} SPP ARM passed: private listener, callback ABI, link security, stop and failed cleanup")


if __name__ == "__main__":
    main()
