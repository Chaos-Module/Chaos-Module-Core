"""Compare the Rust event adapter with named event constants in both stock APs."""
import argparse
from pathlib import Path
import subprocess
import tempfile

from p67_v4_firmware import Firmware, ROOT
from run_p67_stock_module_checks import identify_p67, P67_V4, TARGET


def constants(ap):
    v4 = identify_p67(ap) == P67_V4
    # Each named field in the stock UI library has a literal pointer and a
    # MOVS R2, #code / MOVS R3, #0 before the integer setter.
    strings, instructions = (0x81E72C, 0x81E37E) if v4 else (0x9E6AA4, 0x9E66F6)
    result = {}
    for index in range(34):
        pos = strings + 4 * index
        start = int.from_bytes(ap[pos:pos + 4], "little") - 0x2C0C0000
        assert 0 <= start < len(ap)
        name = ap[start:ap.index(b"\0", start, start + 32)].decode("ascii")
        mov = instructions + 28 * index
        assert ap[mov + 1:mov + 4] == b"\x22\x00\x23"
        assert name not in result
        result[name] = ap[mov]
    return result


def verify(old, new):
    assert identify_p67(old) == TARGET and identify_p67(new) == P67_V4
    old_fields, new_fields = constants(old), constants(new)
    assert old_fields.keys() == new_fields.keys() and len(old_fields) == 34
    # The native input reset and tree delete dispatchers supply real codes
    # even when no language binding subscribes to the event.
    m = Firmware(new)
    from unicorn.arm_const import UC_ARM_REG_R4, UC_ARM_REG_R5
    obj, indev = 0x20003000, 0x20004000
    sent = []
    m.model(0x002C6AF0, lambda target, code, data, _: sent.append((target, code, data)))
    m.cpu.reg_write(UC_ARM_REG_R4, obj)
    m.cpu.reg_write(UC_ARM_REG_R5, indev)
    m.put(indev + 0x78, obj)
    m.call(0x1C0534DC, end=0x1C0534EA)
    assert m.word(indev + 0x78) == 0
    m.cpu.reg_write(UC_ARM_REG_R4, obj)
    m.call(0x1C02F720, end=0x1C02F72A)
    assert sent == [(obj, 22, indev), (obj, new_fields["DELETE"], 0)]
    with tempfile.TemporaryDirectory() as folder:
        probe = Path(folder) / "events.rs"
        probe.write_text('#[path="' + (ROOT / "core/src/platform/events.rs").as_posix() + '"] mod events;\n'
                         'fn main() { for arg in std::env::args().skip(1) {'
                         'let (a,b) = arg.split_once(",").unwrap();'
                         'let (a,b) = (a.parse().unwrap(), b.parse().unwrap());'
                         'assert_eq!(events::received(b),a); assert_eq!(events::filter(a),Some(b)); }}')
        subprocess.run(["rustc", "--edition=2021", "--cfg", "chaos_p67_v4", probe], cwd=folder, check=True)
        subprocess.run([Path(folder) / "events", "20,22",
                        *(f"{number},{new_fields[name]}" for name, number in old_fields.items())], check=True)
    print("P67 event adapter matches 34 named fields on both APs, input reset and native deletion")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("old", type=Path)
    parser.add_argument("new", type=Path)
    args = parser.parse_args()
    verify(args.old.read_bytes(), args.new.read_bytes())
