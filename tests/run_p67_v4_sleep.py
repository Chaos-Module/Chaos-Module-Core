"""Execute the v4 AP's sleep serializer, migration, record iterator and notification."""
import argparse
from pathlib import Path
import struct
from unicorn.arm_const import UC_ARM_REG_SP

from p67_v4_firmware import Firmware
from run_p67_v4_fitness import DAY, DATE

HISTORY = b"/data/fitness/view/sleep/view_sleep_v3"
TOPIC = b"/dev/uorb/app_data_update0"
NOW = DAY + 43200
SOURCE, VEC, BUFFER, INDEX = 0x20003000, 0x20004000, 0x20008000, 0x20005000
OWNER, STAGES, SERVICE = 0x20006000, 0x20007000, 0x2001A000


def native(m):
    def date(timestamp, out, *_):
        assert m.word(timestamp) == DAY + 7*3600 + 8*3600
        m.put(out + 12, 12, 11, 126)
        return out

    def sizes(size, *_):
        assert 0 < size <= 720 and size % 4 == 0
        return INDEX + 32

    m.model(0x0CA4EF40, lambda *_: 0)
    m.model(0x0CA53124, date)
    m.model(0x0CA57FD4, sizes)
    m.put(m.symbols["fitness_timezone"], 32)
    m.put(OWNER, 0x2CDBCBEC)
    assert m.call(0x0C576F18, OWNER) == m.call(0x0C91589C) == 3
    assert m.read(m.call(0x0C576F28, OWNER), len(HISTORY)+1) == HISTORY + b"\0"


def index(m, blob):
    m.cpu.mem_write(BUFFER, bytes(blob))
    assert m.call(0x0C915CB4, BUFFER, len(blob), INDEX, limit=500000) == 0
    return [m.word(m.word(INDEX + 4) + i*4) - BUFFER for i in range(m.word(INDEX))]


def migrated(m):
    start, end = DAY - 3600, DAY + 7*3600
    old = bytearray(24+1192)
    struct.pack_into("<4sIIHHI", old, 0, b"UI\x02\x15", NOW, DAY, 0, 1192, 1)
    struct.pack_into("<IIIIBBBBB", old, 24, DATE, end-start, start, end, 61, 97, 15, 32, 128)
    struct.pack_into("<IHHHHHH", old, 24+24, start-300, 58, 0, 0, 3, 34, 80)
    struct.pack_into("<I", old, 24+44, start+90)
    for i, value in enumerate((41, 42, 43)):
        struct.pack_into("<H", old, 24+40+i*8, value)
    timeline = b"".join(struct.pack("<III", *v) for v in (
        (1, start, start+240*60), (2, start+240*60, start+390*60), (3, start+390*60, end)))
    m.put(0x20104828, STAGES, STAGES+40, STAGES+40)
    m.put(STAGES, start, end, 3, 0, 17, 0, 1, 0, 0, 0)

    def pread(fd, buf, size, _):
        assert fd == 17 and size == len(timeline)
        assert m.word(m.cpu.reg_read(UC_ARM_REG_SP)) == 1
        m.cpu.mem_write(buf, timeline)
        return size

    m.model(0x0CA28B64, pread)
    m.model(0x0C9C1E5C, lambda size, *_: 0x20020000 if size == 1192 else 0)
    m.model(0x0C9C1EAC, lambda *_: 0)
    m.cpu.mem_write(BUFFER, bytes(old))
    m.put(VEC, BUFFER, BUFFER+len(old), BUFFER+len(old), len(old))
    assert m.call(0x0C577B14, OWNER, VEC, limit=200000) == 0
    assert m.word(VEC + 12) == 24 + 352 + len(timeline)
    result = m.read(BUFFER, m.word(VEC + 12))
    assert result[:4] == b"UI\x03\x15" and result[14:16] == b"\x60\x01"
    record = result[24:]
    assert record[:28] == old[24:52]
    assert struct.unpack_from("<HHHHHH", record, 28) == (5, 3, 0, 240, 150, 90)
    assert struct.unpack_from("<HHH", record, 42) == (58, 80, 34)
    assert struct.unpack_from("<IHHH", record, 48) == (start+90, 41, 42, 43)
    assert record[340] == 3 and record[352:] == timeline
    return result


def summary(m):
    start, end = DAY - 3600, DAY + 7*3600
    m.put(SOURCE, end-start, start, end)
    m.put(SOURCE + 40, 61 | (97 << 8), 240 | (90 << 16), 150)
    m.put(SOURCE + 128, 58 | (80 << 16), 34 | (1 << 16) | (3 << 24), start+90)
    m.put(SOURCE + 140, 41 | (42 << 16), 43)
    m.put(SERVICE + 0x1E0, 1, start, 15)
    m.call(0x0C578CD8, SERVICE, BUFFER, 3, SOURCE, SOURCE+128)
    record = m.read(BUFFER, 352)
    assert struct.unpack_from("<IIIIBBBBB", record) == (DATE, end-start, start, end, 61, 97, 15, 32, 128)
    assert struct.unpack_from("<HHHHH", record, 30) == (3, 0, 240, 150, 90)
    assert struct.unpack_from("<HHH", record, 42) == (58, 80, 34)
    assert record[41] == 1 and record[340] == 3


def notify(m):
    published = []

    def clock(clock_id, ptr, *_):
        assert clock_id == 1
        m.put(ptr, NOW, 0, 0)
        return 0

    def write(fd, ptr, n, _):
        assert fd == 7 and n == 8
        published.append(m.read(ptr, n))
        return n

    m.model(m.symbols["nuttx_clock_gettime"], clock)
    m.model(m.symbols["nuttx_write"], write)
    m.put(SERVICE + 16, 7)
    m.call(0x0C577088, SERVICE)
    assert published == [struct.pack("<II", 0x15, NOW)]
    assert m.read(m.word(0x2CE0A798), 16) == b"app_data_update\0"
    assert m.word(0x2CE0A79C) == 8
    assert (m.word(0x0C671848), m.word(0x0C67184C)) == (0x0C67120D, 0x2CE0A798)


def verify(ap):
    m = Firmware(ap)
    native(m)
    summary(m)
    result = migrated(m)
    assert index(m, result) == [24]
    nap = bytearray(352)
    struct.pack_into("<IIII", nap, 0, DATE, 900, NOW-900, NOW)
    nap[19:21] = bytes((32, 128))
    both = bytearray(result) + nap
    struct.pack_into("<I", both, 16, 2)
    assert index(m, both) == [24, len(result)]
    assert index(m, both[:-1]) == [24] and index(m, result[:-1]) == []
    notify(m)
    print("P67 v4 AP passed sleep v3 serializer, migration, inline timeline, bounds and refresh packet")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
