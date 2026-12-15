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
    print("P67 .043 AP digest, 11 object/type literals, 3 native entries and view paths passed")


if __name__ == "__main__":
    verify(Path(sys.argv[1]).read_bytes())
