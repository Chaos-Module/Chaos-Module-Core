"""Verify stock application lookup on exact AP images using a modeled registry."""

import argparse
import hashlib
import struct
import tomllib
from pathlib import Path

from unicorn import Uc, UC_ARCH_ARM, UC_MODE_MCLASS, UC_MODE_THUMB
from unicorn.arm_const import (
    UC_ARM_REG_LR, UC_ARM_REG_PC, UC_ARM_REG_R0, UC_ARM_REG_SP, UC_ARM_REG_XPSR,
)


ROOT = Path(__file__).resolve().parents[1]
TARGETS = {
    "p67-3.101.043": (0x0C0C0000, "core.toml"),
    "p67-4.103.053": (0x0C0C0000, "core.toml"),
    "n67-3.1.190": (0x0C080000, "native.toml"),
}
RAM = 0x20000000
STACK = RAM + 0x4000
RETURN = RAM + 0x8000
SENTINEL = RAM + 0x2000


def verify(target, image):
    directory = ROOT / "firmwares" / target
    base, symbols_path = TARGETS[target]
    profile = tomllib.loads((directory / "profile.toml").read_text())
    assert hashlib.sha256(image).hexdigest() == profile["ap_sha256"], "unexpected AP"
    symbols = tomllib.loads((directory / "symbols" / symbols_path).read_text())["symbol"]
    lookup, = (symbol["address"] for symbol in symbols if symbol["name"] == "app_lookup")

    # The first load in each binding is a Thumb literal load. Its data cell
    # points to the registry sentinel, as seen on the running P67 simulator.
    literal_load = (lookup & ~1) + 2
    opcode, = struct.unpack_from("<H", image, literal_load - base)
    assert opcode & 0xFF00 == 0x4B00, hex(opcode)
    literal = ((literal_load + 4) & ~3) + (opcode & 0xFF) * 4
    global_slot, = struct.unpack_from("<I", image, literal - base)
    assert RAM < global_slot < RAM + 0x100000 and global_slot % 4 == 0

    cpu = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
    cpu.mem_map(base, (len(image) + 4095) & ~4095)
    cpu.mem_write(base, image)
    cpu.mem_map(RAM, 0x100000)
    cpu.mem_write(global_slot, struct.pack("<I", SENTINEL))

    def call(ident):
        cpu.reg_write(UC_ARM_REG_SP, STACK)
        cpu.reg_write(UC_ARM_REG_LR, RETURN | 1)
        cpu.reg_write(UC_ARM_REG_R0, ident)
        cpu.reg_write(UC_ARM_REG_XPSR, 0x01000000)
        cpu.emu_start(lookup, RETURN, count=256)
        assert cpu.reg_read(UC_ARM_REG_PC) == RETURN, "lookup did not return"
        return cpu.reg_read(UC_ARM_REG_R0)

    cpu.mem_write(SENTINEL, struct.pack("<II", SENTINEL, SENTINEL))
    assert call(1) == 0

    addresses = [RAM + 0x2100, RAM + 0x2150, RAM + 0x21A0]
    identifiers = [0x53, 1, 0x1A3]
    links = [SENTINEL, *addresses, SENTINEL]
    id_offset = 20 if target == "p67-4.103.053" else 16
    for index, (address, ident) in enumerate(zip(addresses, identifiers)):
        cpu.mem_write(address, struct.pack("<II", links[index], links[index + 2]))
        cpu.mem_write(address + id_offset, struct.pack("<H", ident))
    cpu.mem_write(SENTINEL, struct.pack("<II", addresses[-1], addresses[0]))

    for ident, address in zip(identifiers, addresses):
        assert call(ident) == address
    assert call(0xA3) == 0 and call(0xFFFF) == 0

    # Unlink the middle record in the fixture as a stock registry update would
    # do. A later call must resolve the live links again.
    cpu.mem_write(addresses[0] + 4, struct.pack("<I", addresses[-1]))
    cpu.mem_write(addresses[-1], struct.pack("<I", addresses[0]))
    assert call(1) == 0 and call(0x1A3) == addresses[-1]
    print(f"{target}: stock lookup resolved current native registry records")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("target", choices=TARGETS)
    parser.add_argument("ap", type=Path)
    args = parser.parse_args()
    verify(args.target, args.ap.read_bytes())


if __name__ == "__main__":
    main()
