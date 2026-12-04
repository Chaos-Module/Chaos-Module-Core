#!/usr/bin/env python3
"""Execute the two independent P2 ARM artifacts with a host API table stub."""

import argparse
from pathlib import Path
import struct

from run_arm_memory_checks import RAM, STOP, load_module
from toolchain.elf_postprocess import DESCRIPTOR_ABI
from unicorn import UC_HOOK_CODE
from unicorn.arm_const import UC_ARM_REG_LR, UC_ARM_REG_PC, UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R3, UC_ARM_REG_SP, UC_ARM_REG_XPSR

API, PUBLISH, READ = RAM + 0x100, RAM + 0x200, RAM + 0x204
CONTEXTS = {1, 2}


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("modules", type=Path)
    root = parser.parse_args().modules
    cpu, hello = load_module(root / "hello_world/hello_world.elf")
    cpu, device = load_module(root / "device_information/device_information.elf", cpu=cpu, code_base=0x10100000)
    output = {}
    properties = {1: b"Xiaomi Smart Band 10 Pro", 2: b"3.101.043"}

    def host_call(machine, address, _size, _data):
        args = [machine.reg_read(reg) for reg in (UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R3)]
        context, arg1, arg2, arg3 = args
        assert context in CONTEXTS
        status = 0
        if address == PUBLISH:
            assert 0 < arg2 <= 192
            output[context] = bytes(machine.mem_read(arg1, arg2)).decode("utf-8")
        else:
            value = properties.get(arg1)
            if value is None or len(value) > arg3:
                status = -19
            else:
                machine.mem_write(arg2, value)
                status = len(value)
        machine.reg_write(UC_ARM_REG_R0, status & 0xFFFFFFFF)

    for address in (PUBLISH, READ):
        cpu.mem_write(address, b"\x70\x47")  # Thumb bx lr
        cpu.hook_add(UC_HOOK_CODE, host_call, begin=address, end=address)

    def call(address, *args):
        for register, value in zip((UC_ARM_REG_R0, UC_ARM_REG_R1), (*args, 0, 0)):
            cpu.reg_write(register, value)
        cpu.reg_write(UC_ARM_REG_SP, RAM + 0x1F000)
        cpu.reg_write(UC_ARM_REG_LR, STOP | 1)
        cpu.reg_write(UC_ARM_REG_XPSR, 0x1000000)
        cpu.emu_start(address, STOP, count=50000)
        assert cpu.reg_read(UC_ARM_REG_PC) == STOP
        return struct.unpack("<i", struct.pack("<I", cpu.reg_read(UC_ARM_REG_R0)))[0]

    def callbacks(module, module_id):
        descriptor = cpu.mem_read(module["CHAOS_MODULE_DESCRIPTOR"], 48)
        size, abi, identifier, activate, deactivate = struct.unpack("<II32sII", descriptor)
        assert (size, abi, identifier.rstrip(b"\0")) == (48, DESCRIPTOR_ABI, module_id)
        assert activate & 1 and deactivate & 1
        return activate, deactivate

    start_hello, stop_hello = callbacks(hello, b"hello_world")
    start_info, stop_info = callbacks(device, b"device_information")
    cpu.mem_write(API, struct.pack("<4I", 16, 0, READ | 1, PUBLISH | 1))
    assert call(start_hello, API, 1) == -71 and output == {}
    cpu.mem_write(API, struct.pack("<4I", 16, DESCRIPTOR_ABI, READ | 1, PUBLISH | 1))
    assert call(start_hello, API, 1) == 0
    assert call(start_info, API, 2) == 0
    assert output == {1: "Hello, Chaos!", 2: "Xiaomi Smart Band 10 Pro\n3.101.043"}
    assert call(stop_hello) == 0
    assert call(start_hello, API, 1) == 0
    assert call(stop_info) == 0
    del properties[2]
    del output[2]
    assert call(start_info, API, 2) == -19 and 2 not in output
    print("Two ARM modules ran together with one SDK table; incompatible ABI and missing firmware were rejected.")


if __name__ == "__main__":
    main()
