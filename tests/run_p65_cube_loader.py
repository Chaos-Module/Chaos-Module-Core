"""Run the P65 .031 ET_REL adapter in stock NSH/modlib with a modeled CBR1 device."""
import hashlib
import io
from capstone import Cs, CS_ARCH_ARM, CS_MODE_THUMB, CS_MODE_MCLASS
from elftools.elf.elffile import ELFFile
from pathlib import Path
import struct
import sys
import tempfile
import tomllib

from run_p65_stock_module_checks import ROOT, RW6, TARGET
from toolchain.cube_authoring import compile_sources, link_native
from toolchain.cube_package import _validate_elf


class Receiver(RW6):
    def __init__(self, ap, failure=""):
        super().__init__(ap)
        self.failure = failure
        self.closed = False

    def open(self, path, flags, mode):
        if flags == 1:
            return super().open(path, flags, mode)
        assert self.name(path) == b"/dev/cube" and flags == 2
        return -1 if self.failure == "open" else 4

    def write(self, fd, source, length):
        assert length == 16
        return 15 if self.failure == "write" else super().write(fd, source, length)

    def close(self, fd):
        if fd == 4:
            self.closed = True
            return -1 if self.failure == "close" else 0
        return super().close(fd)


def verify_addresses(m, image, base):
    # Verify both halves against the actual P65 read-only allocation. The
    # Rust SDK contributes zero-addend MOVW/MOVT references to .rodata.
    elf = ELFFile(io.BytesIO(image))
    md = Cs(CS_ARCH_ARM, CS_MODE_THUMB | CS_MODE_MCLASS)
    md.detail = True
    relocations = elf.get_section_by_name(".rel.text")
    symbols = elf.get_section(relocations["sh_link"])
    data = base + elf.get_section(1)["sh_size"]
    assert elf.get_section(2).name == ".rodata" and data % 4 == 0
    seen = set()
    for item in relocations.iter_relocations():
        kind = item["r_info_type"]
        if kind not in (47, 48):
            continue
        target = symbols.get_symbol(item["r_info_sym"])
        assert target["st_shndx"] == 2
        pc = base + item["r_offset"]
        instr = next(md.disasm(bytes(m.cpu.mem_read(pc, 4)), pc))
        assert instr.mnemonic == ("movw" if kind == 47 else "movt")
        value = data + target["st_value"]
        assert instr.operands[1].imm == (value & 0xffff if kind == 47 else value >> 16)
        seen.add(kind)
    assert seen == {47, 48}


def verify(ap):
    fw = ROOT / "firmwares" / TARGET
    profile = tomllib.loads((fw / "profile.toml").read_text())
    assert hashlib.sha256(ap).hexdigest() == profile["ap_sha256"]
    symbols = tomllib.loads((fw / "symbols/io.toml").read_text())["symbol"]
    with tempfile.TemporaryDirectory() as tmp:
        source = ROOT / "modules/Chaos-Module-ResourceMonitor/src/lib.rs"
        inputs = compile_sources(source, Path(tmp))
        image = link_native(inputs, Path(tmp), profile, symbols)
        _validate_elf(image, explicit=True)
        for entry in (0, 2, 0xFFFFFFFF):
            try:
                _validate_elf(image[:24] + struct.pack("<I", entry) + image[28:], explicit=True)
            except ValueError as error:
                assert "Thumb entry" in str(error)
            else:
                raise AssertionError("invalid entry accepted")
        try:
            _validate_elf(image)
        except ValueError as error:
            assert "Incomplete Cube" in str(error)
        else:
            raise AssertionError("explicit entry accepted by the constructor loader")

    resident = profile["loader"]["resident_image"]
    for failure in ("", "open", "write", "close"):
        m = Receiver(ap, failure)
        status = m.load(image)
        handle = m.word(0x3C3D6808)
        assert m.closed == (failure != "open")
        if failure in ("open", "write"):
            assert status != 0 and not m.events and not handle
            continue
        assert status == 0 and len(m.events) == 1
        magic, address, reserved = struct.unpack("<4sIQ", m.events[0])
        assert magic == b"CBR1" and not reserved
        base = m.word(handle + resident["text_address_offset"])
        end = base + m.word(handle + resident["text_size_offset"])
        assert base <= address <= end - 40
        verify_addresses(m, image, base)
        assert bytes(m.cpu.mem_read(address, 12)) == struct.pack("<I4sI", 40, b"CBA1", 1)
        assert m.name(m.word(address + 12)) == b"resource_monitor"
        for offset in (20, 24):
            callback = m.word(address + offset)
            assert callback & 1 and base < callback < end
    print(TARGET, "stock Cube relocation, CBR1 publish, failed open/write and close passed")


if __name__ == "__main__":
    verify(Path(sys.argv[1]).read_bytes())
