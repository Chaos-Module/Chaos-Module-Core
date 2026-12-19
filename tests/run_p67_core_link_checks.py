"""Compare the two Core objects using the original 043 loader on the host."""
import argparse
from hashlib import sha256
import json
from pathlib import Path
import struct

from elftools.elf.elffile import ELFFile
from run_p67_cube_intake_checks import ConnectUiProbe
from run_p67_stock_module_checks import RETURN, UC_ARM_REG_PC


def load(ap, package, image, base, timer_offset):
    probe = ConnectUiProbe(ap, package)
    probe.next_allocation += base
    original = probe.cpu.emu_start
    slices = 0

    def measure(pc, end, **options):
        nonlocal slices
        if pc & ~1 != probe.insmod:
            return original(pc, end, **options)
        # A finite reference run also accommodates the unoptimized ELF. The
        # production KO must still pass the ordinary stock loader ceiling.
        for _ in range(1200):
            original(pc, end, count=10_000)
            slices += 1
            pc = probe.cpu.reg_read(UC_ARM_REG_PC)
            if pc == RETURN:
                return
            pc |= 1
        raise AssertionError("Core load timed out")

    probe.cpu.emu_start = measure
    handle = probe.load(image.read_bytes(), b"chaos_core")
    assert handle in probe.allocations
    text, data, _, text_size, data_size = probe.words(handle + 0x74, 5)
    assert text_size == probe.allocations[text] and data_size == probe.allocations[data]
    code = bytes(probe.cpu.mem_read(text, text_size))
    state = bytearray(probe.cpu.mem_read(data, data_size))
    # Stripping symbol names changes temporary heap usage and hence the
    # address returned by lv_timer_create. Verify that live pointer before
    # comparing every other byte including all BSS and relocated data.
    timer, = probe.timers
    callback, period = probe.timers[timer]
    assert period == 16 and text <= callback < text + text_size and callback & 1
    index = data_size + timer_offset
    assert struct.unpack_from("<I", state, index) == (timer,)
    struct.pack_into("<I", state, index, 0)
    return (text, data, code, state, callback), slices


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    parser.add_argument("build", type=Path)
    args = parser.parse_args()
    ap = args.ap.read_bytes()
    report = json.loads((args.build / "build-report.json").read_text(encoding="utf-8"))
    assert report["target_id"] == "p67-3.101.043"
    assert sha256(ap).hexdigest() == report["firmware_ap_sha256"]
    elf = args.build / "chaos_core.elf"
    ko = args.build / "chaos_core.ko"
    package = report["cube_intake"]["packages"][0]
    with elf.open("rb") as stream:
        obj = ELFFile(stream)
        timer, = [s for s in obj.get_section_by_name(".symtab").iter_symbols()
                  if s.name.endswith("14REGISTER_TIMER")]
        assert timer["st_size"] == 4 and obj.get_section(timer["st_shndx"]).name == ".bss"
        offset = timer["st_value"] - obj.get_section_by_name(".bss")["sh_size"]
    for base in (0, 0x14000):
        reference, old = load(ap, package, elf, base, offset)
        actual, new = load(ap, package, ko, base, offset)
        assert reference == actual, "Prelinked Core image differs from stock relocation"
        assert new < old and new <= 1000
        print(f"043 at +{base:#x}: identical loaded image and UI callback, {old} -> {new} slices of 10k instructions")


if __name__ == "__main__":
    main()
