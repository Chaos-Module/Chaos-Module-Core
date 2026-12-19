"""Execute the .043 native sort and inspect its write request, entirely in RAM."""
import hashlib
from pathlib import Path
import sys
import tomllib

from unicorn import Uc, UC_ARCH_ARM, UC_MODE_THUMB, UC_MODE_MCLASS, UC_HOOK_CODE
from unicorn.arm_const import (
    UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R4, UC_ARM_REG_R5,
    UC_ARM_REG_R7, UC_ARM_REG_R11, UC_ARM_REG_LR, UC_ARM_REG_PC, UC_ARM_REG_SP,
)
from run_p67_control_center_checks import BASE, PROFILE


def sort(ap, shown, available):
    m = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
    m.mem_map(BASE, (len(ap) + 4095) & ~4095)
    m.mem_write(BASE, ap)
    m.mem_map(0x20100000, 0x10000)
    state, table, scratch = 0x2010FE70, 0x20101000, 0x20102000
    groups = {0x20103000: shown, 0x20104000: available}
    writes = []

    def word(addr, value):
        m.mem_write(addr, value.to_bytes(4, "little"))

    word(state + 12, 0x20103000)
    word(state + 24, 0x20104000)
    word(0x2010FE10, table)
    for i in range(9):
        word(table + i * 64, 0x20105000 + i * 128)
    m.mem_write(scratch, bytes([0xff]) * 576)

    def service(cpu, addr, size, data):
        a, b, n = (cpu.reg_read(r) for r in (UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2))
        value = 0
        if addr == 0x0C5881D8:
            value = len(groups[a])
        elif addr == 0x0C5886E0:
            if a in groups:
                value = 0x20105000 + groups[a][b] * 128
            else:
                assert b == 0
                value = a + 32
        elif addr == 0x0C1F903C:
            assert a == 576
            value = scratch
        elif addr == 0x0C588DB0:
            assert (a, b, n) == (table, scratch, 576)
            cpu.mem_write(a, bytes(cpu.mem_read(b, n)))
            value = a
        elif addr == 0x0C503384:
            assert (a, b) == (table, 576)
            writes.append(bytes(cpu.mem_read(a, b)))
            cpu.emu_stop()
            return
        cpu.reg_write(UC_ARM_REG_R0, value)
        cpu.reg_write(UC_ARM_REG_PC, cpu.reg_read(UC_ARM_REG_LR))

    # Model child access, allocation, memcpy, styling, zero event callbacks,
    # logging and free. Stop at the persistence boundary.
    for addr in (0x0C5881D8, 0x0C5886E0, 0x0C1F903C, 0x0C588DB0, 0x0C587F58,
                 0x0C589380, 0x0C588A48, 0x0C1F0D20, 0x0C1F8FF8, 0x0C503384):
        m.hook_add(UC_HOOK_CODE, service, begin=addr, end=addr)
    for reg, value in ((UC_ARM_REG_SP, 0x20108000), (UC_ARM_REG_R7, 0x20108008),
                       (UC_ARM_REG_R5, state), (UC_ARM_REG_R4, 1), (UC_ARM_REG_R11, 0)):
        m.reg_write(reg, value)
    m.emu_start(0x0C504881, 0x0C5048A6, count=5000)
    assert len(writes) == 1
    return [int.from_bytes(writes[0][i:i+4], "little") for i in range(0, 576, 64)]


def check(ap):
    assert hashlib.sha256(ap).hexdigest() == tomllib.loads(PROFILE.read_text())["ap_sha256"]
    original = list(range(9))
    order = [8, 1, 0, 4, 2, 5, 3, 7, 6]
    for shown, available, expected in [
        (order + [9], [], original), (order, [9], original),
        (order, [], order), (order[:6], order[6:], order),
        (order[:8], [9], original),
    ]:
        assert sort(ap, shown, available) == [0x20105000 + i * 128 for i in expected]
        print(shown, available, "=>", expected)


if __name__ == "__main__":
    check(Path(sys.argv[1]).read_bytes())
