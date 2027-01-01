"""Run stock P65 modlib and UI registration for the standard Core, including Cube startup."""
import hashlib
import sys
import tomllib
from pathlib import Path
from typing import ClassVar

from run_p65_stock_module_checks import RAM, ROOT, RW6, TARGET
from unicorn import UC_HOOK_CODE

from toolchain.elf_postprocess import validate_artifact


class Standard(RW6):
    callback_budgets: ClassVar[dict[int, int]] = {0x0C6011F1: 18_000_000}

    def __init__(self, ap, failure="", slot=b"0"):
        super().__init__(ap)
        # The Core checks ownership against the real address classes. Model
        # the app registry and module allocations in the external RAM range.
        self.cpu.mem_map(0x3D000000, 0x1000000)
        self.next_allocation = 0x3D000000
        self.failure = failure
        self.slot = slot
        self.tasks = []
        self.pages = []
        for pc, handler in ((0x0C4C5F88, lambda: 0), (0x0C4C6070, lambda: 2),
                            (0x0C4FDA98, lambda: 0), (0x0C4C9734, self.spawn),
                            (0x1C133FD0, self.start_page)):
            self.services[pc] = handler
            self.cpu.hook_add(UC_HOOK_CODE, self.run_service, begin=pc, end=pc)

    def start_page(self, request):
        # Model navigation at the .031 dispatcher boundary. Check the complete
        # launch request against the stock registry before any ROM rendering.
        row = self.word(0x3C3BFA38)
        key = (self.word(row) & 0xFFFF) << 16
        record = self.word(RAM + 0x104)
        page = self.word(self.word(record + 48) + 8)
        assert key and self.word(page + 20) == key
        assert [self.word(request + i * 4) for i in range(11)] == [0, key] + [0] * 9
        self.pages.append(self.word(page + 76))
        return 0

    def spawn(self, name, entry, actions, attr):
        assert not actions and self.name(name) == b"chaos.cube"
        assert self.word(attr + 12) in (8192, 24576)
        self.tasks.append(entry)
        return 10

    def alloc(self, size, alignment=16):
        start = (self.next_allocation + alignment - 1) & -alignment
        self.next_allocation = start + max(size, 4)
        assert self.next_allocation < 0x3E000000
        self.allocations[start] = size
        return start

    def open(self, path, flags, mode):
        name = self.name(path)
        if name == b"/data/chaos/chaos_core.ko":
            return super().open(path, flags, mode)
        if flags == 1:
            if name == b"/data/chaos/installer.slot":
                return 5
            assert name in (b"/data/chaos/launcher.cfg", b"/data/chaos/disable-touch-palm.cfg", b"/data/chaos/agreement.cfg")
            return -1
        assert name == b"/data/chaos/core-registration.state" and flags == 0x26 and mode == 0o644
        return -1 if self.failure == "open" else 4

    def read(self, fd, out, size):
        if fd != 5:
            return super().read(fd, out, size)
        data, self.slot = self.slot[:size], self.slot[size:]
        if data:
            self.cpu.mem_write(out, data)
        return len(data)

    def write(self, fd, source, length):
        if self.failure == "write":
            return -1
        return super().write(fd, source, length)

    def close(self, fd):
        if fd == 5:
            return 0
        if fd == 4 and self.failure == "close":
            return -1
        return super().close(fd)


def verify(ap, elf):
    profile = tomllib.loads((ROOT / "firmwares" / TARGET / "profile.toml").read_text())
    assert hashlib.sha256(ap).hexdigest() == profile["ap_sha256"]
    validate_artifact(elf, entry_symbol="chaos_core_init")
    image = elf.read_bytes()
    for failure, slot in [("version", b"0"), ("build", b"0"), ("open", b"0"),
                          ("write", b"0"), ("close", b"0"), ("slot", b"10"), ("", b"0"), ("", b"1")]:
        m = Standard(ap, failure, slot)
        if failure in ("version", "build"):
            m.cpu.mem_write(profile["boot_identity"][failure + "_address"], b"?")
        status = m.load(image)
        handle = m.word(0x3C3D6808)
        if failure:
            assert status != 0 and not handle and not m.tasks and not m.pages and not m.word(0x3C452F98), failure
            assert m.events == {"close": [b"waiting_ui\n"], "slot": [b"invalid_installer_slot\n"]}.get(failure, []), failure
            continue
        assert status == 0 and handle in m.allocations and m.events == [b"waiting_ui\n"]
        assert m.load(image) == 0xFFFFFFFF and m.word(0x3C3D6808) == handle
        m.put(0x3C452FD8, 50)
        m.call(0x0C782041)
        assert m.events == [b"waiting_ui\n", b"registered\n"]
        row = m.word(0x3C3BFA38)
        assert m.name(m.word(row + 4)) == b"Chaos" and m.name(m.word(row + 8)) == b"chaos"
        face = profile["installer"]["legacy_project_id" if slot == b"1" else "watchface_id"]
        assert m.name(m.word(row + 12)) == f"/data/app/watchface/market/{face}/_lua/_Lua/chaos_icon.bin".encode()
        layout = profile["loader"]["resident_image"]
        base = m.word(handle + layout["text_address_offset"])
        size = m.word(handle + layout["text_size_offset"])
        assert len(m.pages) == 1 and base <= m.pages[0] < base + size and m.pages[0] & 1
        assert len(m.tasks) == 1 and base <= m.tasks[0] < base + size and m.tasks[0] & 1
    print("P65 standard Core: stock load, identity, receipts, duplicate rejection, startup request and Cube dispatch passed")


if __name__ == "__main__":
    verify(Path(sys.argv[1]).read_bytes(), Path(sys.argv[2]))
