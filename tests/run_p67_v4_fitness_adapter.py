"""Run production P67 health transactions against AP-serialized synthetic files."""
import argparse
from pathlib import Path
import struct
from unicorn.arm_const import UC_ARM_REG_BASEPRI, UC_ARM_REG_R1, UC_ARM_REG_SP

from p67_v4_firmware import Firmware, ROOT
from p67_v4_rust import load_probe
from run_p67_v4_fitness import native_objects, serialize, HEAD, VIGOR, ALLDAY, DAILY, NODE

PROBE = """
#[path = "@CORE@/io.rs"] mod io;
#[path = "@CORE@/platform/p67_health"]
mod health {
    mod codec;
    mod details;
    mod vitality;
    mod guard;
    mod live;
    mod steps;
    mod storage;
    const DAY: codec::Day = codec::Day { date: 20261212, midnight: 1797004800, now: 1797048000, zone: 32 };
    fn same_day(_: codec::Day) -> bool { true }
    #[no_mangle]
    pub unsafe extern "C" fn activity(ptr: *mut details::Edit, write: bool) -> i32 {
        match live::activity(DAY, write.then(|| ptr.read())) {
            Ok(v) => { ptr.write(v); 0 },
            Err(code) => code,
        }
    }
    #[no_mangle]
    pub extern "C" fn get() -> i32 {
        steps::current(DAY).map(|v| v as i32).unwrap_or_else(|e| e)
    }
    #[no_mangle]
    pub extern "C" fn set(before: u32, target: u32) -> i32 {
        steps::set(DAY, before, target).map(|v| v as i32).unwrap_or_else(|e| e)
    }
}
"""

NATIVE = f'#[path = "{ROOT}/core/src/platform/native_modules.rs"] pub mod native_modules;'
D_PATH = b"/data/fitness/cache/database/daily.db"
A_PATH = b"/data/fitness/cache/database/allday.db"
V_PATH = b"/data/fitness/view/vigor/20261212_vigor_v3"


class Files:
    def __init__(self, m, files):
        self.m, self.files = m, files
        self.fds, self.live = {}, set()
        self.writes = []
        self.heap = 0x20040000
        self.fault = None
        for name in ("open", "close", "read", "write", "fsync"):
            m.model(m.symbols[f"nuttx_{name}"], getattr(self, name))
        m.model(m.symbols["capture_lseek"], self.seek)
        m.model(m.symbols["user_memalign"], self.alloc)
        m.model(m.symbols["user_free"], self.free)

    def idle(self):
        assert not self.m.cpu.reg_read(UC_ARM_REG_BASEPRI)

    def alloc(self, align, size, *_):
        self.idle()
        assert align == 8 and size <= 200000
        addr = self.heap
        self.heap += (size + 7) & ~7
        assert self.heap <= 0x200C0000
        self.live.add(addr)
        return addr

    def free(self, addr, *_):
        self.idle()
        self.live.remove(addr)
        if not self.live:
            self.heap = 0x20040000

    def open(self, path, flags, *_):
        self.idle()
        name = self.m.read(path, 64).split(b"\0")[0]
        assert flags in (0x1001, 0x1003) and name in self.files, (name, hex(flags))
        fd = max(self.fds, default=2) + 1
        self.fds[fd] = [name, 0, flags]
        return fd

    def close(self, fd, *_):
        self.idle()
        del self.fds[fd]

    def seek(self, fd, _, lo, hi):
        self.idle()
        origin = self.m.word(self.m.cpu.reg_read(UC_ARM_REG_SP))
        assert hi == 0 and origin in (0, 2)
        self.m.cpu.reg_write(UC_ARM_REG_R1, 0)
        file = self.fds[fd]
        file[1] = lo if origin == 0 else len(self.files[file[0]])
        return file[1]

    def read(self, fd, buf, size, _):
        self.idle()
        name, pos, _ = self.fds[fd]
        chunk = self.files[name][pos:pos+min(size, 93)]
        if chunk:
            self.m.cpu.mem_write(buf, bytes(chunk))
        self.fds[fd][1] += len(chunk)
        return len(chunk)

    def write(self, fd, buf, size, _):
        self.idle()
        name, pos, flags = self.fds[fd]
        assert flags == 0x1003 and size == 4
        self.writes.append((name, pos))
        if self.fault == "short" and name == A_PATH:
            self.fault, size = None, 2
        self.files[name][pos:pos+size] = self.m.read(buf, size)
        self.fds[fd][1] += size
        return size

    def fsync(self, fd, *_):
        self.idle()
        if self.fds[fd][0] == V_PATH:
            fault, self.fault = self.fault, None
            if fault == "drift":
                self.m.put(ALLDAY + 56, 4322)
            elif fault == "sync":
                return -5
        return 0


def setup(m):
    native_objects(m)
    daily, all_day = serialize(m)
    m.put(VIGOR + 36, 9)
    m.put(HEAD + 24, 4314)
    m.put(HEAD + 24 + 16, 13 << 24 | 5 << 16 | 30)
    m.put(HEAD + 24 + 0x1DC, 9 << 16 | 7)
    m.put(VIGOR + 0x50, 4321)
    m.put(m.symbols["fitness_activity"] + 108, 4321)
    # Old all-day +0x24 and daily +0x3c are no longer step counters.
    m.put(ALLDAY + 48 + 36, 0x42F60000)
    m.put(DAILY + 60, 0x66110000)
    disk = bytearray(m.read(HEAD, 544))
    struct.pack_into("<H", disk, 24 + 0x1DC, 5)
    return Files(m, {D_PATH: bytearray(daily), A_PATH: bytearray(all_day), V_PATH: disk})


def verify(ap):
    m = Firmware(ap)
    probe = load_probe(m, PROBE, ["get", "set"], platform_extra=NATIVE)
    fs = setup(m)
    s = m.symbols

    def call(name, *args):
        result = m.call(probe[name], *args, limit=500000)
        assert not fs.fds and not fs.live
        fs.idle()
        return result if result < 2**31 else result - 2**32

    assert call("get") == 4321
    for addr, value in ((ALLDAY, s["fitness_daily_type"]), (s["fitness_daily_owner"], 0),
                        (m.word(s["fitness_allday_slot"]) + 8, 4), (NODE, NODE),
                        (VIGOR + 40, 388), (VIGOR + 68, HEAD), (HEAD, 0x0B010000),
                        (HEAD + 24 + 16, 49 << 24), (VIGOR + 52, 0)):
        old = m.word(addr)
        m.put(addr, value)
        assert call("get") == -19, hex(addr)
        m.put(addr, old)
    assert call("set", 4321, 4) == -16 and not fs.writes
    assert call("set", 123, 6000) == -116 and not fs.writes
    for path, offset in ((D_PATH, 245), (A_PATH, 14), (V_PATH, 2), (V_PATH, 14), (V_PATH, 43)):
        old = fs.files[path][offset]
        fs.files[path][offset] = 255
        assert call("set", 4321, 6000) == -74 and not fs.writes
        fs.files[path][offset] = old
    before = {p: bytes(blob) for p, blob in fs.files.items()}
    for fault in ("short", "sync", "drift"):
        fs.fault = fault
        assert call("set", 4321, 5600) == (-116 if fault == "drift" else -5)
        assert fs.files == before and fs.fault is None
        assert call("get") == (4322 if fault == "drift" else 4321)
        m.put(ALLDAY + 56, 4321)
    fs.writes.clear()
    assert call("set", 4321, 6000) == 6000 == call("get")
    assert fs.writes == [(D_PATH, 76), (A_PATH, 10), (V_PATH, 24)]
    for (path, offset), value in zip(fs.writes, (6000, 6000, 5995)):
        expected = bytearray(before[path])
        struct.pack_into("<I", expected, offset, value)
        assert fs.files[path] == expected
    assert m.word(HEAD + 24) == 5993
    assert m.word(DAILY + 64) == m.word(VIGOR + 80) == m.word(s["fitness_activity"] + 108) == 6000
    assert m.word(ALLDAY + 48 + 36) == 0x42F60000 and m.word(DAILY + 60) == 0x66110000
    print("P67 v4 Rust passed native step files, stale owners, short write, rollback and separate minute deltas")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
