"""Execute exact 4.103.053 application ABI routines in an isolated ARM model."""
import hashlib
import struct
import tomllib
from pathlib import Path

from unicorn import Uc, UC_ARCH_ARM, UC_MODE_MCLASS, UC_MODE_THUMB, UC_HOOK_CODE
from unicorn.arm_const import (
    UC_ARM_REG_LR, UC_ARM_REG_PC, UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2,
    UC_ARM_REG_R3, UC_ARM_REG_SP, UC_ARM_REG_XPSR,
)

ROOT = Path(__file__).resolve().parents[1]
FW = ROOT / "firmwares/p67-4.103.053"
ARGUMENTS = (UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R3)
RETURN, STACK = 0x20001000, 0x201FF000


def inputs(ap):
    """Read pinned data for offline tests. Never confer a native build approval."""
    profile = tomllib.loads((FW / "profile.toml").read_text())
    if len(ap) != profile["ap_size_bytes"] or hashlib.sha256(ap).hexdigest() != profile["ap_sha256"]:
        raise ValueError("Expected the exact p67-4.103.053 AP")
    device = tomllib.loads((ROOT / "devices/p67/device.toml").read_text())
    assert profile["target_id"] == FW.name and profile["device_id"] == device["device_id"] == "p67"
    assert profile["native_layout"] == "p67_v4" and profile["ui_abi"] == "lvgl9"
    symbols = {}
    for file in sorted((FW / "symbols").glob("*.toml")):
        table = tomllib.loads(file.read_text())
        assert table["target_id"] == FW.name and table["schema"] == 1
        for item in table["symbol"]:
            name = item["name"]
            assert name not in symbols and item["evidence"] and item["prototype"], name
            assert item["status"] in ("static_recovered", "device_proven")
            assert item["isa"] in ("thumb", "data") and 0 < item["address"] < 2**32
            if item["isa"] == "thumb":
                assert item["address"] & 1 and item["calling_convention"] == "arm-aapcs", name
            symbols[name] = item
    return device, profile, list(symbols.values())


class Firmware:
    def __init__(self, ap):
        self.device, self.profile, self.bindings = inputs(ap)
        self.symbols = {item["name"]: item["address"] for item in self.bindings}
        cpu = self.cpu = Uc(UC_ARCH_ARM, UC_MODE_MCLASS | UC_MODE_THUMB)
        for base in (0x0C0C0000, 0x2C0C0000):
            cpu.mem_map(base, (len(ap) + 4095) & ~4095)
            cpu.mem_write(base, ap)
        cpu.mem_map(0x20000000, 0x200000)
        cpu.mem_map(0x1C000000, 0x100000)
        cpu.mem_map(0x00200000, 0x100000)
        # Startup copies the display code, fast code and initialized data.
        for base, offset, size in ((0x1C000000, 0x542AC, 0x87A40),
                                   (0x002B9700, 0x43CCC, 0x105D8),
                                   (0x00276600, 0x1B54, 0x42178),
                                   (0x200CE1C0, 0xDDE458, 0x2FC28)):
            cpu.mem_write(base, ap[offset:offset+size])

    def read(self, address, size):
        return bytes(self.cpu.mem_read(address, size))

    def word(self, address):
        return struct.unpack("<I", self.read(address, 4))[0]

    def put(self, address, *values):
        self.cpu.mem_write(address, struct.pack("<" + "I"*len(values), *values))

    def model(self, address, function):
        def enter(cpu, pc, size, _):
            args = [cpu.reg_read(r) for r in ARGUMENTS]
            result = function(*args)
            cpu.reg_write(UC_ARM_REG_R0, 0 if result is None else result)
            cpu.reg_write(UC_ARM_REG_PC, cpu.reg_read(UC_ARM_REG_LR))
        pc = address & ~1
        self.cpu.hook_add(UC_HOOK_CODE, enter, begin=pc, end=pc)

    def call(self, entry, *args, end=RETURN, limit=10000):
        cpu = self.cpu
        if isinstance(entry, str):
            entry = self.symbols[entry]
            assert entry & 1
        cpu.reg_write(UC_ARM_REG_SP, STACK)
        cpu.reg_write(UC_ARM_REG_LR, RETURN | 1)
        cpu.reg_write(UC_ARM_REG_XPSR, 0x01000000)
        for r, value in zip(ARGUMENTS, args):
            cpu.reg_write(r, value)
        if len(args) > 4:
            self.put(STACK, *args[4:])
        cpu.emu_start(entry | 1, end, count=limit)
        assert cpu.reg_read(UC_ARM_REG_PC) == end, hex(cpu.reg_read(UC_ARM_REG_PC))
        if end == RETURN:
            assert cpu.reg_read(UC_ARM_REG_SP) == STACK
        return cpu.reg_read(UC_ARM_REG_R0)
