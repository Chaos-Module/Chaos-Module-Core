"""Run P67 local-name wrappers on the exact AP, without contacting a radio."""
import argparse
import tomllib
from pathlib import Path

from unicorn import Uc, UC_ARCH_ARM, UC_MODE_MCLASS, UC_MODE_THUMB, UC_HOOK_CODE
from unicorn.arm_const import UC_ARM_REG_LR, UC_ARM_REG_PC, UC_ARM_REG_SP, UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2


def verify(ap):
    from run_p67_stock_module_checks import identify_p67
    target = identify_p67(ap)
    v4 = target == 'p67-4.103.053'
    symbols = Path(__file__).resolve().parents[1] / 'firmwares' / target / 'symbols/bluetooth_name.toml'
    entries = {s['name']: s['address'] for s in tomllib.loads(symbols.read_text())['symbol']}
    length, copy, ipc = (0xc5975d8, 0xca4ee20, 0xc34ba98) if v4 else (0xc5885b0, 0xc1f0bd8, 0xc3ac47c)
    write, read = (35, 36) if v4 else (34, 35)
    cpu = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
    cpu.mem_map(0x0c0c0000, (len(ap) + 4095) & ~4095)
    cpu.mem_write(0x0c0c0000, ap)
    cpu.mem_map(0x20000000, 0x20000)
    client, buf, stop, stack = 0x20001000, 0x20002000, 0x20003000, 0x2001f000
    calls = []
    accepted = '手环'.encode() + b'X' * 25
    reply = b'Band 10 Pro'.ljust(64, b'\0')
    transport = result = 0

    def leaf(m, address, size, data):
        a, b, c = [m.reg_read(reg) for reg in (UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2)]
        if v4 and address == 0xc596e18:
            assert b == 0 and c == 64
            m.mem_write(a, bytes(c))
            value = a
        elif address == length:
            value = bytes(m.mem_read(a, 128)).index(0)
        elif address == copy:
            source = bytes(m.mem_read(b, c)).split(b'\0')[0]
            m.mem_write(a, source.ljust(c, b'\0'))
            value = a
        else:
            assert address == ipc and a == client
            assert stack - 768 < b < stack and c in (write, read)
            calls.append(c)
            if c == write:
                assert bytes(m.mem_read(b + 60, 64)) == accepted.ljust(64, b'\0')
                m.mem_write(b + 12, bytes([result]))
            else:
                m.mem_write(b + 60, reply)
            value = transport
        m.reg_write(UC_ARM_REG_R0, value)
        m.reg_write(UC_ARM_REG_PC, m.reg_read(UC_ARM_REG_LR))

    for addr in [length, copy, ipc] + ([0xc596e18] if v4 else []):
        cpu.hook_add(UC_HOOK_CODE, leaf, begin=addr, end=addr)

    def invoke(address, owner=client, capacity=64):
        cpu.reg_write(UC_ARM_REG_SP, stack)
        cpu.reg_write(UC_ARM_REG_LR, stop | 1)
        cpu.reg_write(UC_ARM_REG_R0, owner)
        cpu.reg_write(UC_ARM_REG_R1, buf)
        cpu.reg_write(UC_ARM_REG_R2, capacity)
        cpu.emu_start(address | 1, stop, count=400)
        assert cpu.reg_read(UC_ARM_REG_PC) == stop and cpu.reg_read(UC_ARM_REG_SP) == stack
        return cpu.reg_read(UC_ARM_REG_R0)

    setter, getter = entries['bt_local_name_set'], entries['bt_local_name_get']
    cpu.mem_write(buf, b'A' * 65 + b'\0')
    assert invoke(setter) == 7 and invoke(setter, 0) == 7
    invoke(getter, capacity=63)
    assert not calls
    cpu.mem_write(buf, accepted + b'\0')
    assert invoke(setter) == 0
    result = 9
    assert invoke(setter) == 9
    transport = 6
    assert invoke(setter) == 6
    cpu.mem_write(buf, b'!' * 65)
    invoke(getter)
    assert bytes(cpu.mem_read(buf, 65)) == b'!' * 65
    transport = 0
    invoke(getter)
    assert bytes(cpu.mem_read(buf, 65)) == reply + b'!'
    assert calls == [write, write, write, read, read]
    print('P67 local-name AP wrappers passed. IPC, client and string primitives modeled.')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('ap', type=Path)
    verify(parser.parse_args().ap.read_bytes())
