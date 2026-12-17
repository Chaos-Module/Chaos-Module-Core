"""Run the original 043 proxy and context accessors against synthetic RAM."""
import hashlib
from pathlib import Path
import struct
import sys
import tomllib

from unicorn import Uc, UC_ARCH_ARM, UC_MODE_MCLASS, UC_MODE_THUMB, UC_HOOK_CODE
from unicorn.arm_const import (
    UC_ARM_REG_LR, UC_ARM_REG_PC, UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2,
    UC_ARM_REG_SP, UC_ARM_REG_XPSR,
)

ROOT = Path(__file__).resolve().parents[1]
FW = ROOT / "firmwares/p67-3.101.043"
BASE = 0x0C0C0000
RAM = 0x20000000
RETURN = RAM + 0x1000
PREFIXES = {
    "quickapp_mutex_trylock": "695efdb7a942303987b5", "quickapp_mutex_unlock": "c161391048113ce33433",
    "face_picker_create": "ba3fa2db031c73763b2c", "face_preview_create": "dd02b6cc71ede73cd881",
    "face_options_create": "2f4d70330472c2a8e367", "tile_goto_page_id": "0d6a14a478df9398d94d",
    "wear_current": "e4e8da67ccf38eb1b988", "wear_open": "660adcae9b095151d65b",
    "wear_check": "7401dc139848aea17f2b", "wear_read": "1f3fbdd917a398fa8b9f",
    "wear_close": "53b84085bb6b13bfd5bd",
    "app_launcher_remove": "8bdeba67a03eaaee7978", "quickapp_info": "ae1fcf5be555cf89c282",
    "quickapp_register": "f015bfa44a2cb8c09f34", "quickapp_context": "f84b2e3cb28ba70bf54f",
    "quickapp_launch": "6a624ce0a89ef7174cf5", "quickapp_uninstall": "612188bfdb29c766db7d",
}


def verify(ap):
    profile = tomllib.loads((FW / "profile.toml").read_text())
    assert hashlib.sha256(ap).hexdigest() == profile["ap_sha256"]
    symbols = {s["name"]: s["address"] for name in ("theme", "applications", "wear", "face_picker")
               for s in tomllib.loads((FW / "symbols" / (name + ".toml")).read_text())["symbol"]}
    for fn, check in PREFIXES.items():
        pos = symbols[fn] - BASE - 1
        assert symbols[fn] & 1 and hashlib.sha256(ap[pos:pos+48]).hexdigest()[:20] == check
    for addr, field in ((0xC54A810, "quickapp_proxy_slot"), (0xC549884, "quickapp_next_id")):
        assert struct.unpack_from("<I", ap, addr-BASE)[0] == symbols[field], field
    for addr, field in (
        (0x0CA7898C, "face_manager_slot"), (0x0C5F5FFC, "face_picker_context"),
        (0x0C5F5FF4, "face_picker_aod"), (0x0C5F6008, "face_picker_sorting"),
        (0x0C5F6F10, "face_picker_view"), (0x0C5F5FE4, "face_preview_create"),
        (0x0CA605AC, "face_view_class"), (0x0CA60C54, "face_tile_class"),
    ):
        assert struct.unpack_from("<I", ap, addr-BASE)[0] == symbols[field], field
    cpu = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
    cpu.mem_map(BASE, (len(ap)+4095) & ~4095)
    cpu.mem_write(BASE, ap)
    cpu.mem_map(RAM, 0x200000)
    proxy, record, info, table, node, extra, context, pkg = [RAM + 0x8000 + i*0x400 for i in range(8)]
    find, attach = RAM+0x2000, RAM+0x2100
    def put(addr, value):
        cpu.mem_write(addr, struct.pack("<I", value))
    def word(addr):
        return int.from_bytes(cpu.mem_read(addr, 4), "little")
    def call(key, r0, r1=0):
        for reg, val in ((UC_ARM_REG_SP, RAM+0x7800), (UC_ARM_REG_LR, RETURN|1),
                         (UC_ARM_REG_R0, r0), (UC_ARM_REG_R1, r1), (UC_ARM_REG_XPSR, 0x01000000)):
            cpu.reg_write(reg, val)
        cpu.emu_start(symbols[key], RETURN, count=500)
        assert cpu.reg_read(UC_ARM_REG_PC) == RETURN
        return cpu.reg_read(UC_ARM_REG_R0)
    # Run the AP list accessor, then the chooser indexing helpers on a
    # synthetic tileview. Leave the list, count and backing array intact.
    symbols["catalog"] = 0x0CA95B4D
    symbols["active_page"] = 0x0CA6131D
    symbols["page_index"] = 0x0CA612E1
    put(symbols["face_manager_slot"], record)
    assert call("catalog", 0) == record + 0x70
    put(proxy + 0x64, 2)
    put(proxy + 0x68, table)
    put(proxy + 0x70, 4)
    cpu.mem_write(proxy + 0x8D, b"\x03")
    for i in range(4):
        put(table + i * 4, info + i * 48)
        assert call("page_index", proxy, info + i * 48) == i
    assert call("active_page", proxy) == info + 96
    assert call("page_index", proxy, 0) == 0xffffffff
    jumps = []
    def jump_leaf(vm, addr, _size, _data):
        assert vm.reg_read(UC_ARM_REG_R0) == proxy
        jumps.append((addr, vm.reg_read(UC_ARM_REG_R1)))
        vm.reg_write(UC_ARM_REG_PC, vm.reg_read(UC_ARM_REG_LR))
    for addr in (0x0CA62B9C, 0x0CA6106C, 0x0CA60E88):
        cpu.hook_add(UC_HOOK_CODE, jump_leaf, begin=addr, end=addr)
    for dest in (0, 1, 2, 3):
        cpu.reg_write(UC_ARM_REG_R2, 0)
        call("tile_goto_page_id", proxy, dest)
    assert jumps == [(0x0CA62B9C, 0), (0x0CA60E88, 0), (0x0CA6106C, 0)], jumps
    assert word(proxy + 0x70) == 4 and word(table + 8) == info + 96
    cpu.mem_write(proxy, bytes(0x100))
    cpu.mem_write(table, bytes(0x100))
    print("P67 face picker: catalog sentinel, active tile, index, non-animated jumps and unchanged slots passed")
    # The native manager stores activity and page counts separately. Run
    # the unmodified page resolver on a nested stack, including About/VELA.
    manager = RAM + 0x12000
    put(manager, (5 << 16) | 3)
    put(manager + 4, 48)
    groups = [RAM + 0x13000 + i * 128 for i in range(3)]
    put(manager + 8, groups[0])
    ids = [0x100000, 0x160000, 0x160013, 0x160018, 0x330000]
    pages = []
    for i, (group, count) in enumerate(zip(groups, (1, 3, 1))):
        put(group + 4, count)
        put(group + 12, 8)
        put(group + 52, groups[i + 1] if i + 1 < len(groups) else 0)
        previous = group + 16
        for j in range(count):
            offset = len(pages)
            n = RAM + 0x15000 + offset * 32
            p = RAM + 0x16000 + offset * 128
            put(previous, n)
            put(n, p)
            put(p + 20, ids[offset])
            previous = n + 12
            pages.append(p)
    def list_leaf(vm, addr, _size, _data):
        head, current = vm.reg_read(UC_ARM_REG_R0), vm.reg_read(UC_ARM_REG_R1)
        result = word(head+4) if addr == 0x0CAC0C98 else word(current+word(head)+4)
        vm.reg_write(UC_ARM_REG_R0, result)
        vm.reg_write(UC_ARM_REG_PC, vm.reg_read(UC_ARM_REG_LR))
    for addr in (0x0CAC0C98, 0x0CAC0FB8):
        cpu.hook_add(UC_HOOK_CODE, list_leaf, begin=addr, end=addr)
    symbols["app_list_get_page"] = 0x0CA6A7CD
    for i, p in enumerate(pages):
        assert call("app_list_get_page", manager, i) == p and word(p+20) == ids[i]
    print("P67 page manager: five pages across three activities, including nested Settings and VELA passed")
    topic = symbols["wear_topic"] - 0x20000000 - BASE
    name, size = struct.unpack_from("<IH", ap, topic)
    assert size == 16 and ap[name-0x20000000-BASE:].startswith(b"algo_off_body\0")
    for normalized in range(3):
        cpu.mem_write(0x2013DBF0, bytes([normalized]))
        assert call("wear_current", 0) == normalized
    # Replay the stock P67 package lookup instead of replacing it with a
    # name-based fixture. Verify both the occupied and empty vector bounds.
    for addr, digest in ((0xC8F1080, "86319abf6afb76f97290"), (0xC8F14C0, "39a6b5e54fbaf7000c76"),
                         (0xC8F3470, "73a0659e89820750a8d8"), (0xC8F3DB8, "1568736e1f1935fd9840"),
                         (0xC8F3E48, "e63c9a806a410156d7c2")):
        assert hashlib.sha256(ap[addr-BASE:addr-BASE+48]).hexdigest()[:20] == digest
    exists = True
    def intercept(uc, address, _size, _data):
        r0, r1, r2 = (uc.reg_read(reg) for reg in (UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2))
        if address == 0xC589518:  # strcmp veneer into relocated SRAM
            assert r0 in (record, record+0x200) and r1 == pkg
            value = int(uc.mem_read(r0, 44).split(b"\0")[0] != uc.mem_read(r1, 44).split(b"\0")[0])
        elif address == 0xC54A584:
            assert (r0, r1) == (0, info)
            value = record+0x80
        elif address == find:
            assert r0 == pkg
            value = node if exists else 0
        elif address == attach:
            assert r0 == 0x1a3 and r2 == 1
            put(r1, extra)
            value = 1
        else:
            return
        uc.reg_write(UC_ARM_REG_R0, value)
        uc.reg_write(UC_ARM_REG_PC, uc.reg_read(UC_ARM_REG_LR))
    cpu.hook_add(UC_HOOK_CODE, intercept)
    put(symbols["quickapp_proxy_slot"], proxy)
    put(symbols["theme_registry"]+24, table)
    put(table+12, find|1)
    put(table+88, attach|1)
    put(node+16, 0x1a3)
    put(extra+4, context)
    cpu.mem_write(pkg, b"com.example.test\0")
    cpu.mem_write(record, b"com.example.test\0")
    cpu.mem_write(record+0x200, b"com.example.other\0")
    entries = proxy+0x200
    put(proxy+0x68, entries)
    put(proxy+0x6C, entries+4)
    put(proxy+0x70, entries+8)
    put(entries, record+0x200)
    put(entries+4, record)
    assert call("quickapp_info", pkg, info) == 0xffffffff
    put(proxy+0x6C, entries+8)
    assert call("quickapp_info", pkg, info) == 0
    assert [word(info+i) for i in (0, 4, 8, 12, 16, 32)] == [
        record, record+128, record+128, record+192, record+268, record]
    assert call("quickapp_context", pkg) == context
    exists = False
    put(proxy+0x6C, entries)
    assert call("quickapp_info", pkg, info) == 0xffffffff
    assert call("quickapp_context", pkg) == 0
    print("P67 3.101.043 application ABI: wear topic, state, context, proxy fields and missing records passed")


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run with Python assertions enabled")
    verify(Path(sys.argv[1]).read_bytes())
