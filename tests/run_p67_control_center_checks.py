"""Check the original .043 control-center edit decision without writing storage."""
import hashlib
from pathlib import Path
import sys
import tomllib

from unicorn import Uc, UC_ARCH_ARM, UC_MODE_THUMB, UC_MODE_MCLASS, UC_HOOK_CODE
from unicorn.arm_const import UC_ARM_REG_R0, UC_ARM_REG_R5, UC_ARM_REG_R7, UC_ARM_REG_LR, UC_ARM_REG_PC

BASE = 0x0C0C0000
PROFILE = Path(__file__).resolve().parents[1] / "firmwares/p67-3.101.043/profile.toml"


def check(ap):
    assert hashlib.sha256(ap).hexdigest() == tomllib.loads(PROFILE.read_text())["ap_sha256"]
    m = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
    m.mem_map(BASE, (len(ap) + 4095) & ~4095)
    m.mem_write(BASE, ap)
    m.mem_map(0x2010F000, 4096)
    state = 0x2010FE70
    counts = {}
    result = []

    def service(cpu, address, size, data):
        if address == 0x0C5881D8:
            cpu.reg_write(UC_ARM_REG_R0, counts[cpu.reg_read(UC_ARM_REG_R0)])
            cpu.reg_write(UC_ARM_REG_PC, cpu.reg_read(UC_ARM_REG_LR))
        else:
            result.append(address)
            cpu.emu_stop()

    for address in (0x0C5881D8, 0x0C50489A, 0x0C5048AE):
        m.hook_add(UC_HOOK_CODE, service, begin=address, end=address)
    for shown, other in [(6, 3), (8, 1), (9, 0), (6, 2), (9, 1), (10, 0)]:
        result.clear()
        for offset, count in [(12, shown), (24, other)]:
            handle = state + offset + 128
            counts[handle] = count
            m.mem_write(state + offset, handle.to_bytes(4, "little"))
        m.reg_write(UC_ARM_REG_R5, state)
        m.reg_write(UC_ARM_REG_R7, 0x2010F100)
        m.emu_start(0x0C504881, 0x0C5048B2, count=32)
        assert result == [0x0C5048AE if shown + other == 9 else 0x0C50489A], result
        print(shown, other, "rebuild order" if result[0] == 0x0C5048AE else "reuse order")


if __name__ == "__main__":
    check(Path(sys.argv[1]).read_bytes())
