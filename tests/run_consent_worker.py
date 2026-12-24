"""Exercise the built ARM worker with a memory VFS, without a stock AP image.

Run after both P67 Full builds. Use the same consent requests as the UI.
Record start attempts, not just UI switch positions. Empty bundle fixtures
are intentional: the test stops at package verification and runs no device code.
"""
import hashlib
import json
import tomllib
from pathlib import Path

from unicorn import UC_HOOK_CODE
from unicorn.arm_const import (
    UC_ARM_REG_LR, UC_ARM_REG_PC, UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2,
    UC_ARM_REG_SP, UC_ARM_REG_XPSR,
)
from run_arm_memory_checks import load_module, RAM, STOP


def run(target, previous=None):
    out = Path("build") / target / "release/full"
    report = json.loads((out / "build-report.json").read_bytes())
    packages = report["cube_intake"]["packages"]
    cpu, entries = load_module(out / "chaos_core.elf")
    symbols = {e["name"]: e["address"] & ~1
               for path in (Path("firmwares") / target / "symbols").glob("*.toml")
               for e in tomllib.loads(path.read_text()).get("symbol", [])}

    def entry(suffix):
        return next(v for k, v in entries.items() if k.endswith(suffix))

    status = entry("agreement6STATUS")
    consent = "/data/chaos/agreement.cfg"
    digest = hashlib.sha256(Path("core/src/agreement.txt").read_bytes()).digest()
    files = {}
    handles = {}
    starts = []
    opened = []
    mapped = set()
    for pkg in packages[:3]:
        files[report["core_asset_directory"] + "/" + pkg["bundled_asset"]] = b""
    on, off = (p["enabled_path"] for p in packages[1:3])
    files[on], files[off] = b"1", b"0"
    load = packages[3]["load_request"]
    files[load] = b"load"
    if previous is not None:
        files = previous
        assert consent not in files and files[on] == b"1" and files[off] == b"0"
    fail_save = True

    def name(ptr):
        return bytes(cpu.mem_read(ptr, 180)).split(b"\0")[0].decode()

    def service(cpu, address, size, op):
        a, b, c = [cpu.reg_read(x) for x in (UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2)]
        ret = 0
        if op == "open":
            path = name(a)
            opened.append(path)
            if b & 2:
                files[path] = b""
            if path not in files and not (b & 0xc00):
                ret = -2
            else:
                ret = max(handles, default=2) + 1
                handles[ret] = path, 0
        elif op == "read":
            path, pos = handles[a]
            data = files.get(path, b"")[pos:pos+c]
            if data:
                cpu.mem_write(b, data)
            handles[a] = path, pos+len(data)
            ret = len(data)
        elif op == "write":
            path, _ = handles[a]
            files[path] += bytes(cpu.mem_read(b, c))
            ret = c
        elif op == "close":
            del handles[a]
        elif op == "rename":
            src, dst = name(a), name(b)
            if src not in files or (dst == consent and fail_save):
                ret = -1
            else:
                files[dst] = files.pop(src)
        elif op == "unlink":
            files.pop(name(a), None)
        elif op == "usleep" and a != 1000:
            assert not handles
            cpu.emu_stop()
        elif op == "errno_location":
            ret = RAM
        cpu.reg_write(UC_ARM_REG_R0, ret & 0xffffffff)
        cpu.reg_write(UC_ARM_REG_PC, cpu.reg_read(UC_ARM_REG_LR))

    for op in ("open", "read", "write", "close", "mkdir", "unlink", "rename",
               "usleep", "errno_location", "register_driver"):
        addr = symbols["nuttx_"+op]
        page = addr & ~4095
        if page not in mapped:
            cpu.mem_map(page, 4096)
            mapped.add(page)
        cpu.hook_add(UC_HOOK_CODE, service, op, begin=addr, end=addr)
    addr = entry("cube_intake12start_enable") & ~1
    cpu.hook_add(UC_HOOK_CODE, lambda *args: starts.append(cpu.mem_read(status, 1)[0]),
                 begin=addr, end=addr)
    cpu.mem_write(RAM, b"\x02\0\0\0")
    cpu.reg_write(UC_ARM_REG_SP, RAM+0x1f000)
    cpu.reg_write(UC_ARM_REG_XPSR, 0x1000000)
    cpu.reg_write(UC_ARM_REG_PC, entry("cube_intake6worker") | 1)

    def poll(request=None):
        if request is not None:
            cpu.mem_write(status, bytes([request]))
        cpu.emu_start(cpu.reg_read(UC_ARM_REG_PC) | 1, STOP, count=10_000_000)
        assert not handles
        return cpu.mem_read(status, 1)[0]

    # The palm setting is shared by Core and modules. Exercise the actual
    # UI consent handler with a cached preference and a native default.
    palm = symbols["screen_touch_palm"]
    refresh = symbols["screen_touch_palm_refresh"]
    cpu.mem_map(palm & ~4095, 4096)
    if (refresh & ~4095) not in mapped:
        cpu.mem_map(refresh & ~4095, 4096)
    cpu.hook_add(UC_HOOK_CODE, service, "refresh", begin=refresh, end=refresh)
    cpu.mem_write(palm, bytes([1]))
    cpu.mem_write(entry("touch_palm5SAVED.0"), bytes([2]))

    def check_palm(expected):
        ctx = cpu.context_save()
        cpu.reg_write(UC_ARM_REG_SP, RAM + 0x8000)
        cpu.reg_write(UC_ARM_REG_LR, STOP | 1)
        cpu.emu_start(entry("touch_palm12sync_consent") | 1, STOP, count=10000)
        assert cpu.reg_read(UC_ARM_REG_PC) == STOP
        assert cpu.mem_read(palm, 1)[0] == expected
        cpu.context_restore(ctx)

    assert poll() == 0 and poll() == 0
    check_palm(1)
    assert poll(1) == 2 and consent not in files
    assert not starts and load not in opened
    check_palm(1)
    fail_save = False
    assert poll(1) == 3 and files[consent] == digest
    check_palm(0)
    assert starts == [3, 3, 3], starts  # default, explicit on, local request
    assert all(packages[i]["load_result_stage"] in opened for i in (0, 1, 3))
    assert packages[2]["load_result_stage"] not in opened
    assert poll(4) == 0 and consent not in files
    assert files[off] == b"0" and files[on] == b"1"
    check_palm(1)
    files[load] = b"load"
    if previous is None:
        run(target, dict(files))
    assert poll() == 0 and len(starts) == 3
    assert poll(1) == 3 and starts == [3]*4
    check_palm(0)
    if previous is None:
        print(target, "ARM consent, failed save, defaults, switches, local request, palm and restart passed")


if __name__ == "__main__":
    for target in ("p67-3.101.043", "p67-4.103.053"):
        run(target)
