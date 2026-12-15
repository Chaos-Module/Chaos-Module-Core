"""Run both health host commands with the AP's own v3 records on a simulated VFS."""
import argparse
from pathlib import Path
import struct
from p67_v4_firmware import Firmware
from p67_v4_rust import load_probe
from run_p67_v4_fitness_adapter import Files
from run_p67_v4_sleep import native, migrated, index, NOW, DATE, HISTORY, TOPIC

STAGING = b"/data/chaos/sleep-history-v3.stage"
PENDING = b"/data/fitness/view/sleep/view_sleep_tmp_v3"
EDIT = 0x2000C000
PROBE = """
#[path = "@CORE@/io.rs"] mod io;
mod cube_intake { pub fn service_role(i: usize) -> u32 { if i == 4 {4} else {0} } }
mod cube_pages {
    pub fn callback_owner(o: u32) -> bool { o != 0 }
    pub fn event_owner(o: u32) -> bool { o == 4 && unsafe { (0x2000b000 as *const u32).read_volatile() == 1 } }
}
mod cube_runtime {
    pub struct Image;
    impl Image {
        pub fn contains_data(&self, addr: usize, size: usize) -> bool {addr==0x2000c000 && size==64}
    }
    pub fn is_ui_owner() -> bool {true}
    pub fn owner_index(o: u32) -> Option<usize> { Some(o as usize) }
    pub fn active(i: usize) -> Option<(Image,u32)> {Some((Image,i as u32))}
}
use platform::p67_health;
#[no_mangle]
pub unsafe extern "C" fn record(owner: u32, op: u32, ptr: *mut u8, size: u32) -> i32 {
    p67_health::record(owner,op,ptr.cast(),size)
}
#[no_mangle]
pub unsafe extern "C" fn command(owner: u32, op: u32, date: u32, old: u32, n: u32, deep: u32) -> i32 {
    p67_health::command(owner,op,date,old,n,deep)
}
"""


class Views(Files):
    def __init__(self, m):
        super().__init__(m, {})
        self.packets = []
        self.renames = 0
        m.model(m.symbols["nuttx_unlink"], self.unlink)
        m.model(m.symbols["nuttx_rename"], self.rename)
        m.model(m.symbols["nuttx_errno_location"], lambda *_: 0x2000B020)
        m.put(0x2000B020, 2)

    def path(self, ptr):
        return self.m.read(ptr, 64).split(b"\0")[0]

    def open(self, ptr, flags, mode, _):
        self.idle()
        path = self.path(ptr)
        if path == TOPIC:
            assert flags == 0x40000402
            if self.fault == "notify":
                return -2
        elif path == STAGING and flags == 0x1026:
            assert mode == 0o600
            self.files[path] = bytearray()
        else:
            assert path in (HISTORY, PENDING, STAGING, HISTORY[:-1]+b"1", HISTORY[:-1]+b"2")
            assert flags == 0x1001
            if path not in self.files:
                return -2
        fd = max(self.fds, default=2)+1
        self.fds[fd] = [path, 0, flags]
        return fd

    def write(self, fd, ptr, count, _):
        self.idle()
        path, pos, flags = self.fds[fd]
        if path == TOPIC:
            assert count == 8 and self.m.read(ptr, count) == struct.pack("<II", 21, NOW)
            self.packets.append(self.m.read(ptr, count))
            return 4 if self.fault == "short_notify" else 8
        assert path == STAGING and flags == 0x1026 and pos == len(self.files[path])
        n = min(count, 81)
        self.files[path].extend(self.m.read(ptr, n))
        self.fds[fd][1] += n
        return n

    def rename(self, src, dest, *_):
        self.idle()
        assert self.path(src) == STAGING and self.path(dest) == HISTORY and not self.fds
        if self.fault == "rename":
            return -1
        self.renames += 1
        self.files[HISTORY] = self.files.pop(STAGING)
        if self.fault == "pending":
            self.files[PENDING] = bytearray(b"session-in-progress")
            self.fault = None
        return 0

    def unlink(self, ptr, *_):
        self.idle()
        name = self.path(ptr)
        assert name in (HISTORY, STAGING)
        return 0 if self.files.pop(name, None) is not None else -1

    def fsync(self, fd, *_):
        self.idle()
        assert self.fds[fd][0] == STAGING
        return -1 if self.fault == "sync" else 0


def verify(ap):
    ref, m = Firmware(ap), Firmware(ap)
    native(ref)
    source = migrated(ref)
    entries = load_probe(m, PROBE, ["command", "record"],
                         platform_modules=("native_modules", "calendar", "p67_health"))
    fs = Views(m)

    def clock(cid, ptr, *_):
        assert cid == 1
        m.put(ptr, NOW, 0, 0)

    def tm(ptr, out, *_):
        assert m.word(ptr) == NOW
        m.put(out, 0, 0, 12, 12, 11, 126, 0, 0, 0, 0, 0)
        return out

    m.model(m.symbols["nuttx_clock_gettime"], clock)
    m.model(m.symbols["calendar_localtime"], tm)
    m.put(m.symbols["fitness_timezone"], 32)

    def call(name, *args):
        value = m.call(entries[name], *args, limit=1800000)
        assert STAGING not in fs.files and not fs.fds and not fs.live
        return value-(1 << 32) if value & (1 << 31) else value

    def record(op, owner=4, ptr=EDIT, size=64):
        return call("record", owner, op, ptr, size)

    def duration(before, hours=8):
        return call("command", 4, 4, DATE, before, hours, 25)

    m.put(EDIT, 1, DATE)
    assert record(1, owner=3) == record(2) == duration(0) == -13
    assert record(1, ptr=EDIT+1) == record(1, ptr=EDIT+4) == record(1, size=60) == -22
    m.put(0x2000B000, 1)
    m.put(EDIT, 2, DATE)
    assert record(1) == -71
    m.put(EDIT, 1, DATE-1)
    assert record(1) == -116
    m.put(EDIT, 1, DATE)
    for path in (PENDING, HISTORY[:-1]+b"2", HISTORY[:-1]+b"1"):
        fs.files[path] = bytearray(b"native")
        assert duration(0) == -16 and fs.renames == 0
        del fs.files[path]
    assert call("command", 4, 2, DATE, 0, 0, 0) == 0
    assert duration(0) == 28800 and len(fs.packets) == 1
    assert index(ref, fs.files[HISTORY]) == [24]
    assert duration(0) == -116
    fs.files[HISTORY] = bytearray(source)
    assert record(1) == 0
    assert struct.unpack("<9I", m.read(EDIT+16, 36)) == (28800, 1380, 420, 31, 19, 61, 97, 15, 58)
    m.put(EDIT+12, 32)
    m.put(EDIT+48, 76)
    fs.files[HISTORY][100] ^= 1
    assert record(2) == -116
    fs.files[HISTORY][100] ^= 1
    for fault, error in (("sync", -5), ("rename", -5), ("pending", -16)):
        fs.fault = fault
        assert record(2) == error and fs.files[HISTORY] == source
        assert len(fs.packets) == 1
        fs.files.pop(PENDING, None)
    fs.fault = "notify"
    assert record(2) == -115
    expected = bytearray(source)
    struct.pack_into("<H", expected, 24+42, 76)
    assert fs.files[HISTORY] == expected
    fs.fault = None
    m.put(EDIT+12, 2)
    m.put(EDIT+28, 100, 0)
    assert record(2) == 0
    result = fs.files[HISTORY]
    assert index(ref, result) == [24] and len(result) == 24+352+12
    assert struct.unpack_from("<5H", result, 24+30) == (1, 0, 0, 480, 0)
    assert result[24+41:24+352] == expected[24+41:24+352]
    fs.fault = "short_notify"
    assert duration(28800, 6) == -115
    assert call("command", 4, 2, DATE, 0, 0, 0) == 21600
    assert index(ref, fs.files[HISTORY]) == [24]
    assert len(fs.packets) == 3 and set(fs.files) == {HISTORY}
    print("P67 v4 health host passed both ABIs, native v3 reads, isolated measurements, rollback and refresh failure")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
