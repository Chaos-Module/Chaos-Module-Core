"""Exercise 3.101.043 native surface bindings in an isolated Thumb model."""
import hashlib
from pathlib import Path
import sys
import tomllib

from unicorn import Uc, UC_ARCH_ARM, UC_MODE_THUMB, UC_HOOK_CODE
from unicorn.arm_const import (UC_ARM_REG_PC, UC_ARM_REG_LR, UC_ARM_REG_SP,
                               UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R3)

TARGET = Path(__file__).resolve().parents[1] / "firmwares/p67-3.101.043"


def check(ap):
    profile = tomllib.loads((TARGET / "profile.toml").read_text())
    if hashlib.sha256(ap).hexdigest() != profile["ap_sha256"]:
        raise ValueError("P67 AP identity mismatch")
    symbols = tomllib.loads((TARGET / "symbols/surfaces.toml").read_text())["symbol"]
    bindings = {s["name"]: s["address"] for s in symbols}
    machine = Uc(UC_ARCH_ARM, UC_MODE_THUMB)
    machine.mem_map(0x0C0C0000, (len(ap) + 4095) & ~4095)
    machine.mem_write(0x0C0C0000, ap)
    machine.mem_map(0x20000000, 0x200000)
    stop = 0x20002000
    calls = []
    persist = True

    def service(cpu, address, size, user):
        if address == 0x0CABE7AC:
            assert cpu.reg_read(UC_ARM_REG_R3) == 1
            calls.append(cpu.mem_read(cpu.reg_read(UC_ARM_REG_R2), 1)[0])
            cpu.reg_write(UC_ARM_REG_R0, int(persist))
        elif address == 0x0CA41584:
            assert cpu.reg_read(UC_ARM_REG_R0) == 0x10000
            calls.append("refresh")
        else:
            return
        cpu.reg_write(UC_ARM_REG_PC, cpu.reg_read(UC_ARM_REG_LR))

    machine.hook_add(UC_HOOK_CODE, service)

    def call(name, *args):
        machine.reg_write(UC_ARM_REG_SP, 0x201FF000)
        machine.reg_write(UC_ARM_REG_LR, stop | 1)
        for reg, value in zip((UC_ARM_REG_R0, UC_ARM_REG_R1), args):
            machine.reg_write(reg, value)
        machine.emu_start(bindings[name], stop, count=150)
        assert machine.reg_read(UC_ARM_REG_PC) == stop
        return machine.reg_read(UC_ARM_REG_R0)

    # The display image copies Thumb code to a separate RAM alias. The
    # input constructor stores its timer and display, then the scanner
    # zeroes a 20-byte packet and reads the packed state at +18.
    for offset, signature in {
        0x9DABC: "a062", 0x9DAD6: "6062", 0x9E938: "14220021",
        0x9E964: "07f10c019847", 0x9E99A: "ba7fc8f85850012a2273",
        0xB1610: "98b5014600af0448c4f7d2fe04460021",
        0xB1ACC: "d4ed0d7a94ed107a", 0xB1AE0: "94ed117a",
        0xB1B7E: "d4ed0d7a94ed0e7a", 0xB1B92: "94ed0f7a",
        0x78744: "2de9f04784b000af0446fef7f7fdd4e9",
    }.items():
        assert ap.startswith(bytes.fromhex(signature), offset), hex(offset)
    assert bindings["cursor_arc_class"] == int.from_bytes(ap[0xB1628:0xB162C], "little")
    assert bindings["cursor_arc_create"] == 0x1C0641D1
    assert bindings["surface_invalidate"] == 0x1C02B305
    assert int.from_bytes(ap[0xC32F00:0xC32F04], "little") == 24
    for period in [20, 1000, 20]:
        machine.mem_write(0x20001000, bytes([0xa5]) * 8)
        call("pointer_period", 0x20001000, period)
        assert machine.mem_read(0x20001000, 8) == period.to_bytes(4, "little") + bytes([0xa5]) * 4
    print("P67 AP passed: pointer input, timer period, sensor stride and arc geometry")
    for value in (2, 1, 0):
        calls.clear()
        assert call("launcher_layout_set", value, 1) == 1
        assert call("launcher_layout_get") == value
        assert machine.mem_read(0x201102A4, 1)[0] == value
        assert call("launcher_layout_set", value, 1) == 1
        assert calls == [value, "refresh"]
    persist = False
    calls.clear()
    assert call("launcher_layout_set", 2, 1) == 0
    assert calls == [2] and call("launcher_layout_get") == 0
    for mute in (1, 0):
        call("mute_set", mute)
        assert call("mute_get") == mute
    for battery in (0, 67, 100):
        machine.mem_write(0x2013EFC0, battery.to_bytes(4, "little"))
        assert call("battery_level") == battery
    print("P67 AP passed: launcher read/write, duplicate, persistence failure, mute, battery")


if __name__ == "__main__":
    check(Path(sys.argv[1]).read_bytes())
