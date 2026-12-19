"""Execute P65 radio client and callback ABI with modeled IPC and task leaves."""
from pathlib import Path
import hashlib
import struct
import sys
import tomllib

from unicorn import Uc, UC_ARCH_ARM, UC_MODE_MCLASS, UC_MODE_THUMB, UC_HOOK_CODE
from unicorn.arm_const import (UC_ARM_REG_LR, UC_ARM_REG_PC, UC_ARM_REG_SP,
                               UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R3)

FW = Path(__file__).resolve().parents[1] / "firmwares" / "p65-3.100.031"


def verify(ap, rom):
    assert hashlib.sha256(ap).hexdigest() == tomllib.loads((FW / "profile.toml").read_text())["ap_sha256"]
    assert hashlib.sha256(rom).hexdigest() == "0c6de4bb49c30eddb696405a6299f106c995060f5c29ed248b496d5ab210c37e"
    syms = {s["name"]: s["address"] for s in tomllib.loads((FW / "symbols/bluetooth.toml").read_text())["symbol"]}
    cpu = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
    for base, data in ((0x0C0C0000, ap), (0x00300000, rom), (0x1C000000, ap[0x2FDC4:0x401E84]),
                       (0x3C000000, ap[0x2FDC4:0x401E84])):
        cpu.mem_map(base, (len(data) + 4095) & ~4095)
        cpu.mem_write(base, data)
    cpu.mem_map(0x20000000, 0x20000)
    client, app, entry, cb, peer, buf, stack, stop = (0x20000000 + n * 4096 for n in (1, 2, 3, 4, 5, 6, 30, 31))
    registers = [UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R3]
    def put(addr, *words):
        cpu.mem_write(addr, struct.pack("<" + "I" * len(words), *words))
    def get(addr):
        return int.from_bytes(cpu.mem_read(addr, 4), "little")
    def call(name, *args):
        for reg, val in zip(registers, args):
            cpu.reg_write(reg, val)
        put(stack, *args[4:])
        cpu.reg_write(UC_ARM_REG_SP, stack)
        cpu.reg_write(UC_ARM_REG_LR, stop | 1)
        cpu.emu_start(syms[name] if isinstance(name, str) else name, stop, count=20000)
        assert cpu.reg_read(UC_ARM_REG_PC) == stop
        return cpu.reg_read(UC_ARM_REG_R0)

    events, operations, requests = [], [], []
    transport, response = 0, 0
    def leaf(cpu, pc, size, data):
        a, b, c, d = (cpu.reg_read(reg) for reg in registers)
        operations.append(pc)
        value = 0
        if pc == 0x0C50B360:
            assert a == 176
            value = client
        elif pc == 0x0C4C93A0:
            value = 37
        elif pc == 0x0CB8BD34:
            assert a == client and d == 37
        elif pc == 0x0CB89E64:
            assert a == 1
            value = app
        elif pc == 0x0CB89EC4:
            assert a == app and not b and c == cb
            value = entry
        elif pc == 0x1C00C494:
            assert a == client and stack - 768 < b < stack
            requests.append((c, bytes(cpu.mem_read(b + 44, 80))))
            put(b + 4, response)
            if c == 0x23:
                cpu.mem_write(b + 44, b"RW6".ljust(64, b"\0"))
            value = transport
        elif pc in (0x1C007F48, 0x1C007F8C):
            value = entry
        elif pc in (cb + 16, cb + 32):
            events.append((pc, a, bytes(cpu.mem_read(b, 6)), c, d, get(cpu.reg_read(UC_ARM_REG_SP))))
        cpu.reg_write(UC_ARM_REG_R0, value)
        cpu.reg_write(UC_ARM_REG_PC, cpu.reg_read(UC_ARM_REG_LR))
    for pc in (0x0C50B360, 0x1C00C590, 0x0C4C93A0, 0x0CB8BD34, 0x0CB8BE54, 0x1C00C4EC,
               0x0C50B29C, 0x0CB89E64, 0x0CB89EC4, 0x0CB89F48, 0x0CB89FCC, 0x1C00C494,
               0x0C4FD1BC, 0x0C4C52A8, 0x1C007F48, 0x1C007F8C, 0x1C007F68, cb + 16, cb + 32):
        cpu.hook_add(UC_HOOK_CODE, leaf, begin=pc, end=pc)
    assert call("bt_client_create") == client
    cpu.mem_write(buf, b"RW6-031\0")
    assert call("bt_local_name_set", client, buf) == 0
    assert requests[-1][0] == 34 and requests[-1][1][:64] == b"RW6-031".ljust(64, b"\0")
    cpu.mem_write(buf, b"!" * 65)
    call("bt_local_name_get", client, buf, 63)
    assert cpu.mem_read(buf, 65) == b"!" * 65
    call("bt_local_name_get", client, buf, 64)
    assert requests[-1][0] == 35 and cpu.mem_read(buf, 65) == b"RW6".ljust(64, b"\0") + b"!"
    put(cb, 12, cb + 17, cb + 33)
    put(entry, 0, cb)
    response = 1
    assert call("bt_spp_register", client, cb) == entry
    assert requests[-1][0] == 0xDA and not any(requests[-1][1]) and get(client + 0x8C) == app
    response = 0
    uuid = bytes(range(20))
    cpu.mem_write(buf, uuid)
    assert call("bt_spp_listen", client, entry, 19, buf, 1) == 0
    op, payload = requests[-1]
    assert op == 0xDC and payload[4:6] == b"\x13\0" and payload[8:29] == uuid + b"\1"
    address = b"012345"
    cpu.mem_write(peer, address)
    for function, command in (("bt_device_is_encrypted", 0x55), ("bt_device_is_bonded", 0x58)):
        for transport, response, expected in ((0, 1, 1), (0, 0, 0), (1, 1, 0)):
            assert call(function, client, peer, 1) == expected
            assert requests[-1][0] == command and requests[-1][1][:7] == address + b"\1"
    transport, response = 0, 0
    # Exact dispatcher, both slots. The PTY number is independent of the SPP port.
    put(buf, 0x141)
    cpu.mem_write(buf + 0x30, address + struct.pack("<HH", 19, 4) + b"/dev/pts/7\0")
    assert call(0x1C00F609, 0, 0, client, buf) == 0
    put(buf, 0x142)
    cpu.mem_write(buf + 0x80, address + struct.pack("<HHB", 19, 4, 0))
    assert call(0x1C00F609, 0, 0, client, buf) == 0
    assert events == [(cb + 16, entry, address, 19, 4, buf + 0x3A), (cb + 32, entry, address, 19, 4, 0)]
    assert call("bt_spp_disconnect", client, entry, peer, 4) == 0
    assert requests[-1][0] == 0xDF and requests[-1][1][4:12] == address + b"\4\0"
    assert call("bt_spp_stop", client, entry, 19) == 0 and requests[-1][0] == 0xDD
    assert call("bt_spp_unregister", client, entry) == 1 and requests[-1][0] == 0xDB
    assert get(client + 0x8C) == 0
    call("bt_client_destroy", client)
    assert operations[-3:] == [0x0CB8BE54, 0x1C00C4EC, 0x0C50B29C]
    print("P65 Bluetooth client, name, SPP PTY events, security checks and shutdown passed (modeled IPC)")


if __name__ == "__main__":
    verify(*(Path(path).read_bytes() for path in sys.argv[1:]))
