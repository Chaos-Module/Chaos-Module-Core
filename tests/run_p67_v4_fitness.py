"""Exercise native v4 fitness object ownership, file serialization and Vigor decoding."""
import argparse
from pathlib import Path
import struct
from unicorn.arm_const import UC_ARM_REG_R4, UC_ARM_REG_R5

from p67_v4_firmware import Firmware

DAILY, ALLDAY, VIGOR = 0x20006000, 0x20007000, 0x20008000
HEAD, NODE = 0x20009000, 0x2000A000
DAY, DATE = 1797004800, 20261212


def native_objects(m):
    s = m.symbols
    memory = {16: 0x20003100, 12: 0x20003200, 20: NODE, 544: HEAD, 200: ALLDAY}
    m.model(0x0C9C1E5C, lambda size, *_: memory[size])
    m.model(0x0C5B4C84, lambda *_: None)
    m.model(0x0CA4EF40, lambda *_: None)
    m.model(0x0CA4FA14, lambda *_: DAY + 300)
    m.model(0x0C561948, lambda time, date, *_: m.put(date + 12, DATE % 100))
    assert m.call(0x0C5BB534, DAILY, 0) == DAILY == m.word(s["fitness_daily_owner"])
    m.cpu.reg_write(UC_ARM_REG_R4, DAILY)
    m.call(0x0C5BCEAC, 12, end=0x0C5BCEC6)
    m.call(0x0C1D7FCA, end=0x0C1D805E)
    m.cpu.reg_write(UC_ARM_REG_R5, ALLDAY)
    m.call(0x0C5C68F6, end=0x0C5C691C)
    for name, owner, offset in (("daily", DAILY, 8), ("allday", ALLDAY, 48)):
        obj = m.word(s[f"fitness_{name}_slot"])
        assert m.word(owner) == s[f"fitness_{name}_type"]
        assert m.word(obj) == s[f"fitness_{name}_db_type"]
        assert m.read(m.word(obj + 4), 48).split(b"\0")[0] == f"/data/fitness/cache/database/{name}.db".encode()
        assert m.word(obj + 8) == owner + offset
    assert m.call(0x0C56D7C0, VIGOR) == VIGOR
    views = s["fitness_views"]
    assert m.word(VIGOR) == s["fitness_vigor_type"]
    assert m.word(VIGOR + 32) == s["fitness_buffer_type"]
    assert m.word(VIGOR + 40) == 544 and m.word(VIGOR + 52) == views
    m.put(views, views + 4, 0, 0)
    m.call(0x0C55665C, VIGOR + 32)
    assert m.word(views + 4) == NODE and m.word(views + 8) == 1
    assert m.word(NODE + 16) == VIGOR + 32 and m.word(VIGOR + 44) == HEAD
    m.call(0x0C56D858, VIGOR)
    assert m.word(VIGOR + 64) == HEAD and m.word(VIGOR + 68) == HEAD + 24
    assert m.word(VIGOR + 28) == DATE % 100
    assert m.word(HEAD) >> 16 == 0x0B03 and m.word(HEAD + 14) & 65535 == 520
    assert m.word(HEAD + 8) == DAY + 300


def serialize(m):
    data = []

    def capture(ptr, width, count, file):
        assert file == 0x2000B000 and width == 1
        data.append(m.read(ptr, count))
        return count

    for addr, value in ((0x0CA46938, 0), (0x0CA46F2C, 0x2000B000), (0x0CA4686C, 3),
                        (0x0CA26840, 0), (0x0CA9D35C, 0)):
        m.model(addr, lambda *_, v=value: v)
    m.model(0x0CA47704, capture)
    m.put(DAILY + 8, DAY + 300)
    m.put(DAILY + 64, 4321)
    m.cpu.mem_write(ALLDAY + 48, struct.pack("<QI", (DAY + 300)*1000000, 4321))
    files = []
    for key, end in (("daily", 0x0C558F7A), ("allday", 0x0C558602)):
        obj = m.word(m.symbols[f"fitness_{key}_slot"])
        if key == "allday":
            m.put(obj + 12, 1)
        data.clear()
        m.call(m.word(m.word(obj) + 4), obj, end=end)
        files.append(b"".join(data))
        assert [chunk[0] for chunk in data] == (
            [*range(1, 37), *range(60, 74)] if key == "daily" else [1, 2, 4, 5, 6, 10])
    for blob, length, offset in zip(files, (250, 34), (76, 10)):
        assert len(blob) == length and struct.unpack_from("<I", blob, offset)[0] == 4321
    return files


def analyze(m):
    data, path = 0x2000C000, 0x2000D000
    m.model(0x0CA53F70, lambda *_: 0)
    m.model(m.symbols["nuttx_open"], lambda *_: 7)
    m.model(m.symbols["nuttx_close"], lambda *_: 0)

    def read(fd, buf, size, _):
        assert (fd, size) == (7, 520)
        m.cpu.mem_write(buf, m.read(HEAD + 24, size))
        return size

    m.model(0x0CA28B64, read)
    for index in (0, 1, 17, 48):
        for old, new in ((0, 0), (1, 0), (0, 1), (1, 1)):
            payload = bytearray(520)
            struct.pack_into("<IIIIHBB", payload, 0, 4314, 80, 110, 300, 23, 7, index)
            struct.pack_into("<HHHHHH", payload, 0x1DC, 7, 9, 0, new, 5, 4)
            payload[0x134 + max(index - 1, 0)//2] = old
            m.cpu.mem_write(HEAD + 24, bytes(payload))
            assert m.call(0x0C917430, path, data, 1) == 0
            steps, kcal, other, distance, minutes, hours, slot = struct.unpack("<IIIIHBB", m.read(data, 20))
            assert (steps, kcal, other, distance) == ((4321, 89, 115, 304) if index else (4314, 80, 110, 300))
            assert (minutes, hours, slot) == (23, 7 + int(index and new and not old), index)


def verify(ap):
    m = Firmware(ap)
    native_objects(m)
    serialize(m)
    analyze(m)
    print("P67 v4 AP passed actual fitness owners, both DB serializers, Vigor v3 and current slot totals")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
