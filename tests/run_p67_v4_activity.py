"""Compare production activity commands and the v4 AP's own Vigor reader."""
import argparse
from pathlib import Path
import struct
from p67_v4_firmware import Firmware
from p67_v4_rust import load_probe
from run_p67_v4_fitness import HEAD, VIGOR
from run_p67_v4_fitness_adapter import PROBE, NATIVE, V_PATH, setup

EDIT, RESULT, PATH = 0x2000E000, 0x2000D000, 0x2000C000
PAYLOAD = HEAD + 24


def verify(ap):
    m, native = Firmware(ap), Firmware(ap)
    entry = load_probe(m, PROBE, ["activity"], platform_extra=NATIVE)["activity"]
    fs = setup(m)
    ui = m.symbols["fitness_activity"]
    disk = fs.files[V_PATH]
    native.model(0x0CA4EF40, lambda *_: 0)
    native.model(0x0CA53F70, lambda *_: 0)
    native.model(native.symbols["nuttx_open"], lambda *_: 7)
    native.model(native.symbols["nuttx_close"], lambda *_: 0)

    def read(fd, buf, size, _):
        assert (fd, size) == (7, 520)
        native.cpu.mem_write(buf, payload)
        return size

    native.model(0x0CA28B64, read)

    def decode(blob):
        nonlocal payload
        payload = bytes(blob)
        assert native.call(0x0C917430, PATH, RESULT, 1) == 0
        return (native.word(RESULT + 4), *struct.unpack("<HB", native.read(RESULT + 16, 3)))

    def call(write=0, expect=0):
        result = m.call(entry, EDIT, write, limit=500000)
        assert result == expect & 0xFFFFFFFF, (hex(result), expect)
        assert not fs.live and not fs.fds
        fs.idle()
        return struct.unpack("<III", m.read(EDIT + 52, 12))

    payload = b""
    for slot in (0, 1, 2, 13, 48):
        for old, current in ((0, 0), (0, 1), (1, 0), (1, 1)):
            data = bytearray(520)
            struct.pack_into("<IIIIHBB", data, 0, 4314, 80, 110, 300, 23, 7, slot)
            struct.pack_into("<HHHHHH", data, 0x1DC, 7, 9, 0, current, 5, 4)
            data[0x134 + max(slot - 1, 0)//2] = old
            m.cpu.mem_write(PAYLOAD, bytes(data))
            assert call() == decode(data)

    data[0x14B] = 0
    m.cpu.mem_write(PAYLOAD, bytes(data))
    disk[24:] = data
    struct.pack_into("<H", disk, 24 + 0x1DE, 3)
    disk[24 + 0x1E2] = 0
    assert call() == (89, 23, 8) and decode(disk[24:]) == (83, 23, 7)
    m.put(EDIT + 12, 64 | 128 | 256)
    m.put(EDIT + 52, 101, 44, 11)
    request = m.read(EDIT, 64)
    for offset, value, error in ((8, 0, -116), (12, 1, -22), (52, 8, -16),
                                 (56, 1441, -22), (60, 25, -22), (60, 0, -16)):
        m.put(EDIT + offset, value)
        call(1, error)
        assert not fs.writes
        m.cpu.mem_write(EDIT, request)
    before = bytes(disk)
    fs.fault = "sync"
    call(1, -5)
    assert disk == before and m.read(PAYLOAD, 520) == data
    fs.writes.clear()
    assert call(1) == call() == (101, 44, 11)
    assert fs.writes == [(V_PATH, 28), (V_PATH, 40)]
    assert decode(disk[24:]) == decode(m.read(PAYLOAD, 520)) == (101, 44, 11)
    for expected, actual, base, hours in ((bytearray(before[24:]), disk[24:], 98, 11),
                                           (data, m.read(PAYLOAD, 520), 92, 10)):
        struct.pack_into("<I", expected, 4, base)
        struct.pack_into("<HB", expected, 16, 44, hours)
        assert expected == actual
    assert m.read(VIGOR + 88, 8) == struct.pack("<fHH", 101.0, 44, 11)
    assert [m.word(ui + i) for i in (4, 316, 212)] == [101, 44, 11]
    print("P67 v4 activity passed 20 native comparisons, stale forms, rollback and dual-view totals")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
