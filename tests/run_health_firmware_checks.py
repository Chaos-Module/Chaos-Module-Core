"""Read-only binding and layout checks for the P67 fitness services."""
from hashlib import sha256
from pathlib import Path
import struct
import sys
import tomllib

FW = Path(__file__).resolve().parents[1] / "firmwares/p67-3.101.043"


def verify(ap: bytes):
    assert sha256(ap).hexdigest() == tomllib.loads((FW / "profile.toml").read_text())["ap_sha256"]
    table = tomllib.loads((FW / "symbols/health.toml").read_text())["symbol"]
    symbols = {s["name"]: s["address"] for s in table}
    base = 0x0C0C0000
    for name, source in {
        "allday_slot": 0xC4847F8, "daily_slot": 0xC47D7B4,
        "daily_db_type": 0xC42DB60, "allday_db_type": 0xC42DB78,
        "daily_type": 0xC47C168, "counters": 0xC4847E8,
        "views": 0xC437C30, "vigor_type": 0xC437C2C, "buffer_type": 0xC437C34,
        "activity": 0xC4CF750, "timezone": 0xC42F570,
    }.items():
        assert struct.unpack_from("<I", ap, source - base)[0] == symbols["fitness_" + name]
    for name, entry in {
        "nuttx_sched_lock": "0a4b1b684bb1eff3058232b9",
        "nuttx_sched_unlock": "f8b5194d00af2c683cb3eff3",
        "nuttx_fsync": "b0b582b000af391de6f73cfe",
    }.items():
        code = symbols[name]
        assert code & 1 and ap[code - 1 - base:code + 11 - base] == bytes.fromhex(entry)
    for name, write in (("daily", 0xC4287F1), ("allday", 0xC4279F1)):
        offset = symbols[f"fitness_{name}_db_type"] - base - 0x20000000
        assert struct.unpack_from("<I", ap, offset + 4)[0] == write
    assert b"%s%lu_vigor_v1\n\0" in ap
    assert b"/data/fitness/view/sleep/view_sleep_v2\0" in ap
    assert b"_stage_for_ui\0" in ap
    # Decode the consumers as well as checking symbol literals. The words
    # immediately after stage dispatch are branch tables, never instructions.
    from capstone import Cs, CS_ARCH_ARM, CS_MODE_THUMB, CS_MODE_MCLASS
    md = Cs(CS_ARCH_ARM, CS_MODE_THUMB | CS_MODE_MCLASS)
    for addr, mnemonic, operands in [
        (0xC6400CC, "ldrb", "r2, [r5, #0x10]"),
        (0xC6400E0, "ldrb", "r2, [r5, #0x11]"),
        (0xC6400EE, "ldrb", "r2, [r5, #0x12]"),
        (0xC6401B8, "ldrh", "r2, [r5, #0x1c]"),
        (0xC63FFE0, "cmp", "r3, #3"),
        (0xC6BC518, "ldrh.w", "r1, [r4, #0x146]"),
        (0xC6BC53A, "ldrh.w", "r2, [r4, #0x14a]"),
        (0xC438154, "vstr", "s15, [r4, #0x58]"),
        (0xC43815E, "strh.w", "r3, [r4, #0x5c]"),
        (0xC43819C, "strh.w", "r2, [r4, #0x5e]"),
        (0xC4CF6E6, "str", "r1, [r4, #4]"),
        (0xC4CF710, "str.w", "r2, [r4, #0xd4]"),
        (0xC4CF732, "str.w", "r3, [r4, #0x13c]"),
    ]:
        opcode = next(md.disasm(ap[addr - base:addr - base + 4], addr))
        assert (opcode.mnemonic, opcode.op_str) == (mnemonic, operands), hex(addr)
    print("P67 .043 REM, respiration, HRV, minute deltas, Vigor owner and activity cache passed")
    print("P67 .043 AP digest, 11 object/type literals, 3 native entries and view paths passed")


if __name__ == "__main__":
    verify(Path(sys.argv[1]).read_bytes())
