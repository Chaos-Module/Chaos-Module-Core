"""Execute RW6 NSH insmod, modlib, UI dispatch and launcher with modeled leaf services."""

import hashlib
import struct
import sys
import tempfile
import tomllib
from pathlib import Path

from run_p67_stock_module_checks import HEAP, RAM, SCRATCH, XIP, StockLoader
from unicorn import UC_ARCH_ARM, UC_HOOK_CODE, UC_MODE_MCLASS, UC_MODE_THUMB, Uc
from unicorn.arm_const import UC_CPU_ARM_CORTEX_M33

from toolchain.elf_postprocess import validate_artifact

ROOT = Path(__file__).resolve().parents[1]
TARGET = "p65-3.100.031"


class RW6(StockLoader):
    def __init__(self, ap):
        self.cpu = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
        self.cpu.ctl_set_cpu_model(UC_CPU_ARM_CORTEX_M33)
        self.cpu.mem_map(RAM, 0x200000)
        self.cpu.mem_map(SCRATCH, 0x10000)
        self.cpu.mem_map(HEAP, 0x1000000)
        for base in (XIP, 0x2C0C0000):
            self.cpu.mem_map(base, (len(ap) + 4095) & ~4095)
            self.cpu.mem_write(base, ap)
        for base in (0x3C000000, 0x1C000000):
            self.cpu.mem_map(base, 0x500000)
            self.cpu.mem_write(base, ap[0x2FDC4:0x401E84])
        self.next_allocation = HEAP
        self.allocations = {}
        self.position = None
        self.services = {
            0x0C4F7528: self.abort,
            0x0C4F797C: lambda: SCRATCH + 0x200,
            0x0C4F8B58: lambda: 0,
            0x0C4F8BC4: lambda: 0,
            0x0C8BD250: self.open,
            0x0C8BEA08: self.stat,
            0x0C8BC3B8: self.seek,
            0x0C8BD450: self.read,
            0x0C8BBC10: self.close,
            0x0C8BBCA0: self.fill,
            0x0C504900: self.copy_name,
            0x0C504360: self.compare_names,
            0x0C50B2E0: lambda size: self.alloc(size),
            0x0C50B308: lambda align, size: self.alloc(size, align),
            0x0C50B334: self.resize,
            0x0C50B360: lambda size: self.alloc(size),
            0x0C50B29C: self.free,
        }
        self.events = []
        # Model map storage, launcher refresh, root creation, logging and drawing.
        # Actual .031 code performs registration, launcher row creation, name
        # dispatch, timer removal and page creation including the Rust callback.
        self.services.update(
            {
                0x0C8BD9E8: self.write,
                0x0C782860: lambda size: self.alloc(size),
                0x0C78289C: self.free,
                0x1C167230: lambda size: self.alloc(size),
                0x1C167740: lambda size: self.alloc(size),
                0x1C167F70: self.fill,
                0x1C167ED8: self.fill,
                0x1C166ED0: self.duplicate_name,
                0x1C168A60: lambda size: self.alloc(128),
                0x1C167448: lambda: 0,
                0x1C1347D8: lambda: 0,
                0x0C7F074C: lambda: 0,
                0x0C7EBA44: lambda: 0,
                0x0C504A94: lambda: 0,
                0x1C153314: lambda: RAM + 0x4000,
                0x1C168918: lambda: 432,
                0x1C167418: lambda: 514,
                0x1C166070: lambda: 0,
                0x1C167880: lambda: 0,
                0x1C168160: lambda: 0,
                0x1C165AE0: lambda: 0,
                0x1C165FA8: lambda: 0,
                0x0C7B0074: self.create,
                0x0C7AED20: self.create,
                0x0C7B0D14: self.set_source,
                0x0C7AF0B0: self.set_source,
                0x0C8BD928: self.align,
            }
        )
        self.services[SCRATCH + 0x1600] = lambda: 0  # NSH error printer
        for pc in self.services:
            self.cpu.hook_add(UC_HOOK_CODE, self.run_service, begin=pc, end=pc)
        self.put(0x3C3CF974, RAM + 0x100)
        self.put(RAM + 0x100, RAM + 0x100, RAM + 0x100)
        self.put(0x3C3BFA34, 24, 0, 0)
        self.put(0x3C3BFA4C, 136, 0, 0)
        self.call(0x0C782011)

    def put(self, addr, *words):
        self.cpu.mem_write(addr, struct.pack("<" + "I" * len(words), *words))

    def word(self, addr):
        return int.from_bytes(self.cpu.mem_read(addr, 4), "little")

    def create(self, parent):
        assert parent == RAM + 0x4000
        return self.alloc(128)

    def set_source(self, obj, text):
        self.events.append(self.name(text))
        return 0

    def align(self, obj, mode, x, y):
        assert (mode, x) in ((9, 0), (1, 0), (1, 20))
        self.events.append(y)
        return 0

    def open(self, path, flags, mode):
        if flags == 1:
            assert (
                self.name(path) == b"/data/chaos/chaos_core.ko"
                and self.position is None
            )
            self.position = 0
            return 3
        assert (
            self.name(path) == b"/data/chaos/core-registration.state"
            and flags == 0x26
            and mode == 0o666
        )
        return 4

    def close(self, fd):
        return 0 if fd == 4 else super().close(fd)

    def write(self, fd, source, length):
        assert fd == 4
        self.events.append(bytes(self.cpu.mem_read(source, length)))
        return length

    def stat(self, fd, out):
        assert fd == 3
        self.cpu.mem_write(out, bytes(0x60))
        self.cpu.mem_write(out + 8, struct.pack("<I", 0x8000))
        self.cpu.mem_write(out + 0x18, struct.pack("<Q", len(self.image)))
        return 0

    def load(self, image):
        self.image = image
        self.cpu.mem_write(SCRATCH + 0x1000, b"/data/chaos/chaos_core.ko\0")
        self.cpu.mem_write(SCRATCH + 0x1100, b"chaos_core\0")
        self.cpu.mem_write(SCRATCH + 0x1200, b"insmod\0")
        self.put(SCRATCH + 0x1400, SCRATCH + 0x1200, SCRATCH + 0x1000, SCRATCH + 0x1100)
        self.put(SCRATCH + 0x1500 + 20, SCRATCH + 0x1601)
        result = self.call(0x0C6011F1, SCRATCH + 0x1500, 3, SCRATCH + 0x1400)
        assert self.position is None
        return result


def verify(ap, elf):
    profile = tomllib.loads((ROOT / "firmwares" / TARGET / "profile.toml").read_text())
    assert hashlib.sha256(ap).hexdigest() == profile["ap_sha256"]
    image = elf.read_bytes()
    validate_artifact(elf, entry_symbol="chaos_core_init")
    with tempfile.TemporaryDirectory() as tmp:
        bad = Path(tmp) / "bad.ko"
        for entry in (0, 2, 0xFFFFFFFF):
            bad.write_bytes(image[:24] + struct.pack("<I", entry) + image[28:])
            try:
                validate_artifact(bad, entry_symbol="chaos_core_init")
            except ValueError as exc:
                assert "Thumb entry" in str(exc)
            else:
                raise AssertionError("accepted wrong entry")
    m = RW6(ap)
    assert m.load(image) == 0 and m.events == [b"waiting_ui\n"]
    handle = m.word(0x3C3D6808)
    assert handle in m.allocations and m.name(handle + 4) == b"chaos_core"
    resident = profile["loader"]["resident_image"]
    base = m.word(handle + resident["text_address_offset"])
    size = m.word(handle + resident["text_size_offset"])
    entry = struct.unpack_from("<I", image, 24)[0]
    assert base in m.allocations and 0 < entry < size <= m.allocations[base]
    assert m.word(handle + 0x64) == base + entry
    data = m.word(handle + resident["data_address_offset"])
    writable = m.word(handle + resident["data_size_offset"])
    assert data in m.allocations and 0 < writable <= m.allocations[data]
    assert base + size <= data or data + writable <= base
    # Check every actual tail branch after .031 modlib has relocated it.
    from capstone import Cs, CS_ARCH_ARM, CS_MODE_THUMB, CS_MODE_MCLASS
    from elftools.elf.elffile import ELFFile
    import io
    obj = ELFFile(io.BytesIO(image))
    md = Cs(CS_ARCH_ARM, CS_MODE_THUMB | CS_MODE_MCLASS)
    md.detail = True
    rel = obj.get_section_by_name(".rel.text")
    for item in rel.iter_relocations():
        if item["r_info_type"] == 30:
            sym = obj.get_section(rel["sh_link"]).get_symbol(item["r_info_sym"])
            pc = base + item["r_offset"]
            branch = next(md.disasm(bytes(m.cpu.mem_read(pc, 4)), pc))
            assert branch.mnemonic == "b.w" and branch.operands[0].imm == base + (sym["st_value"] & ~1)

    assert m.load(image) == 0xFFFFFFFF and m.word(SCRATCH + 0x200) == 17
    assert m.word(0x3C3D6808) == handle
    m.put(0x3C452FD8, 99)
    m.call(0x0C782041)
    assert m.events == [b"waiting_ui\n"]
    m.put(0x3C452FD8, 100)
    m.call(0x0C782041)
    assert m.events == [b"waiting_ui\n", b"registered\n"] and not m.word(0x3C452F98)
    row = m.word(0x3C3BFA38)
    assert m.name(m.word(row + 4)) == b"Chaos" and m.name(m.word(row + 8)) == b"chaos"
    icon = m.name(m.word(row + 12))
    assert icon.endswith(b"/chaos_icon.bin")
    record = m.word(RAM + 0x104)
    page = m.word(m.word(record + 48) + 8)
    assert (
        m.word(page + 20) == (m.word(row) & 65535) << 16
        and base <= m.word(page + 76) < base + size
    )
    # UI dispatch executes target LVGL and is verified on the isolated Mirage
    # image. The host loader model verifies registration and the page callback
    # pointer without emulating every native style/font allocation.
    assert base <= m.word(page + 76) < base + size
    for key in ["version_address", "build_address"]:
        wrong = RW6(ap)
        wrong.cpu.mem_write(profile["boot_identity"][key], b"!")
        assert wrong.load(image) == 0xFFFFFFFF and not wrong.events
        assert not wrong.word(0x3C3D6808) and not wrong.word(0x3C452F98)
    failed = RW6(ap)
    failed.services[0x0C782860] = lambda size: 0
    assert failed.load(image) == 0xFFFFFFFF and not failed.word(0x3C3D6808)
    assert failed.events == [b"waiting_ui\n", b"timer_unavailable\n"]
    for reason in (b"app_ids_occupied\n", b"page_rejected\n", b"registration_rejected\n"):
        conflict = RW6(ap)
        assert conflict.load(image) == 0
        handle = conflict.word(0x3C3D6808)
        if reason == b"app_ids_occupied\n":
            # Populate every candidate using the stock registry's circular list.
            head = RAM + 0x100
            previous = head
            for candidate in profile["loader"]["manual"]["app_ids"]:
                node = conflict.alloc(64)
                conflict.put(node, previous, head, 0, 0, candidate)
                conflict.put(previous + 4, node)
                previous = node
            conflict.put(head, previous)
        else:
            # Change the registry between installation and the confirming lookup.
            def disrupt(cpu, pc, size, data):
                record = conflict.word(RAM + 0x104)
                if record == RAM + 0x100:
                    return
                if reason == b"page_rejected\n":
                    conflict.put(conflict.word(record + 48) + 8, 0)
                else:
                    conflict.put(RAM + 0x104, RAM + 0x100)

            conflict.cpu.hook_add(UC_HOOK_CODE, disrupt, begin=0x1C151108, end=0x1C151108)
        conflict.put(0x3C452FD8, 100)
        conflict.call(0x0C782041)
        assert conflict.events == [b"waiting_ui\n", reason], conflict.events
        assert not conflict.word(0x3C3BFA38) and not conflict.word(0x3C452F98)
        assert conflict.word(0x3C3D6808) == handle
    print(
        f"{TARGET}: NSH insmod, ET_REL relocation, identity, duplicate rejection, timer, launcher and page passed"
    )


if __name__ == "__main__":
    verify(Path(sys.argv[1]).read_bytes(), Path(sys.argv[2]))
