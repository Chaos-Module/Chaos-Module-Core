"""Exercise the four navigation bindings in an exact P67 AP with modeled input."""
import argparse
import struct
import tomllib
from pathlib import Path

from unicorn import Uc, UC_ARCH_ARM, UC_MODE_MCLASS, UC_MODE_THUMB
from unicorn.arm_const import UC_ARM_REG_LR, UC_ARM_REG_PC, UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_SP

from run_p67_stock_module_checks import P67_V4, ROOT, XIP, identify_p67


def verify(ap):
    target = identify_p67(ap)
    table = tomllib.loads((ROOT / "firmwares" / target / "symbols/navigation.toml").read_text())
    assert table.get("target_id", target) == target
    entries = {s["name"]: s["address"] for s in table["symbol"]}
    start, length, active = ((0x542AC, 0x87A40, 0x20101360) if target == P67_V4
                             else (0x4D440, 0x80500, 0x201031C8))
    cpu = Uc(UC_ARCH_ARM, UC_MODE_MCLASS | UC_MODE_THUMB)
    cpu.mem_map(XIP, (len(ap) + 4095) & ~4095)
    cpu.mem_write(XIP, ap)
    cpu.mem_map(0x1C000000, 0x100000)
    cpu.mem_write(0x1C000000, ap[start:start+length])
    cpu.mem_map(0x20000000, 0x200000)
    device, point, stop = 0x20004000, 0x20005000, 0x20006000

    def call(name, value=0, out=0):
        cpu.reg_write(UC_ARM_REG_SP, 0x20008000)
        cpu.reg_write(UC_ARM_REG_LR, stop | 1)
        cpu.reg_write(UC_ARM_REG_R0, value)
        cpu.reg_write(UC_ARM_REG_R1, out)
        cpu.emu_start(entries["lv_indev_" + name], stop, count=80)
        assert cpu.reg_read(UC_ARM_REG_PC) == stop and cpu.reg_read(UC_ARM_REG_SP) == 0x20008000
        return cpu.reg_read(UC_ARM_REG_R0)

    assert call("active") == 0
    cpu.mem_write(active - 4, struct.pack("<III", 123, device, 456))
    assert call("active") == device
    for direction in (0, 1, 2, 4, 8, 15):
        cpu.mem_write(device + 0x9C, bytes([(direction << 4) | 7]))
        assert call("get_gesture_dir", device) == direction
    for flags in (0, 0xA5, 0xFF):
        cpu.mem_write(device + 13, bytes([0x5A, flags, 0xC3]))
        call("wait_release", device)
        call("wait_release", device)
        assert cpu.mem_read(device + 13, 3) == bytes([0x5A, flags | 8, 0xC3])
    for kind in (1, 2, 3, 4):
        cpu.mem_write(device, bytes([kind]))
        for xy in ((0, 0), (335, 479), (-17, 65536)):
            cpu.mem_write(device + 0x38, struct.pack("<ii", *xy))
            cpu.mem_write(point - 4, b"Z" * 16)
            call("get_point", device, point)
            expect = xy if kind in (1, 3) else (-1, -1)
            assert cpu.mem_read(point - 4, 16) == b"ZZZZ" + struct.pack("<ii", *expect) + b"ZZZZ"
    print(f"{target}: active input, gesture bits, release flag and 32-bit points passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
