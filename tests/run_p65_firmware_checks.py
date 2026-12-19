"""Run the exact RW6 AP registry and page setup with modeled leaf services."""
import hashlib
from pathlib import Path
import struct
import sys
import tomllib

from capstone import Cs, CS_ARCH_ARM, CS_MODE_THUMB, CS_MODE_MCLASS
from unicorn import Uc, UC_ARCH_ARM, UC_MODE_MCLASS, UC_MODE_THUMB, UC_HOOK_CODE, UC_HOOK_MEM_WRITE
from unicorn.arm_const import (UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R3,
                               UC_ARM_REG_SP, UC_ARM_REG_PC, UC_ARM_REG_LR)

TARGET = "p65-3.100.031"
ROOT = Path(__file__).resolve().parents[1] / "firmwares" / TARGET
FLASH, XIP = 0x2C0C0000, 0x0C0C0000
DATA, CODE = 0x3C000000, 0x1C000000


def verify(ap, rom=None):
    profile = tomllib.loads((ROOT / "profile.toml").read_text())
    assert len(ap) == profile["ap_size_bytes"] and hashlib.sha256(ap).hexdigest() == profile["ap_sha256"]
    boot = profile["boot_identity"]
    props = ap[0x2FEE6C:0x2FEE6C + boot["build_prop_bytes"]]
    assert hashlib.sha256(props).hexdigest() == boot["build_prop_sha256"]
    assert boot["readable_start"] == FLASH and boot["readable_end"] == FLASH + len(ap)
    for key, prefix in (("version", b"ro.build.version="), ("build", b"REV_INFO=")):
        start = boot[key + "_address"] - FLASH
        expected = profile["firmware_" + key].encode() + b"\n"
        assert ap[start-len(prefix):start+len(expected)] == prefix + expected
    symbols = {}
    for path in sorted((ROOT / "symbols").glob("*.toml")):
        table = tomllib.loads(path.read_text())
        assert table["target_id"] == TARGET
        for item in table["symbol"]:
            assert item["name"] not in symbols and item["evidence"]
            assert item["status"] in ("static_recovered", "device_proven")
            if item.get("kind") == "constant":
                assert item["isa"] == "data"
                constants = {"native_about_page_id": 0x19, "terminal_exit_offset": 40,
                             "terminal_stack_offset": 12}
                assert item["address"] == constants[item["name"]]
            elif item["isa"] == "data":
                assert 0x20000000 <= item["address"] < 0x21000000 or DATA <= item["address"] < 0x3E000000
            else:
                assert item["isa"] == "thumb" and item["address"] & 1
            symbols[item["name"]] = item["address"]

    # Startup copy loop C0C0314..352. Test the published execution aliases.
    src, dst, end = struct.unpack_from("<III", ap, 0x36C)
    assert (src, dst, end) == (0x2C0EFDC4, DATA, 0x2C4C1E84)
    copied = ap[src-FLASH:end-FLASH]
    def word(off):
        return struct.unpack_from("<I", ap, off)[0]
    assert word(0x380958) == symbols["app_lookup"]
    assert word(0x3FF758) == symbols["app_install"]
    assert word(0x996E58) == symbols["lvx_label_create"]
    assert word(0x37BEA8) == 0x0CA56E4D
    assert word(0x3CF98C+0x2FDC4) == DATA+0x380954-0x2FDC4
    assert symbols["app_launcher_add"] == 0x0C7EC491
    about = symbols["native_about_descriptor"] - DATA
    for offset, expected in ((20, 0x160000 | symbols["native_about_page_id"]),
                             (52, symbols["native_about_signal"]), (76, symbols["native_about_create"])):
        assert struct.unpack_from("<I", copied, about + offset)[0] == expected
    page = symbols["settings_page"] - DATA
    assert struct.unpack_from("<I", copied, page + 20)[0] == 0x00160000
    assert struct.unpack_from("<I", copied, page + 76)[0] == symbols["settings_create"]
    assert struct.unpack_from("<I", copied, page + 100)[0] == 0x0C853079
    assert word(0x3FF3B8) == symbols["activity_page_start"]
    assert word(0x8532F0 - 0xC0000) == symbols["settings_title"]
    md = Cs(CS_ARCH_ARM, CS_MODE_THUMB | CS_MODE_MCLASS)
    md.detail = True
    for entry, name, call, binding in (
        (0x1D42E0, "insmod", 0x0C6011FE, "nuttx_insmod"),
        (0x37BE74, "Object", 0x0CA57640, "lv_obj_create"),
        (0x37BBCC, "onevent", 0x0CA519A8, "lv_obj_add_event_cb"),
        (0x37B9D4, "set_text_static", 0x0CA50EDA, "lv_label_set_text_static"),
        (0x37BE94, "Image", 0x0CA57508, "lv_image_create"),
        (0x37B994, "set_src", 0x0CA51D5C, "lv_image_set_src"),
        (0x37BB8C, "center", 0x0CA529FE, "lvx_object_align"),
        (0x37B814, "get_act", 0x0CA50462, "lv_indev_active"),
        (0x37BCE4, "get_point", 0x0CA50D94, "lv_indev_get_point"),
        (0x37BCEC, "get_gesture_dir", 0x0CA50C5C, "lv_indev_get_gesture_dir"),
        (0x37BD14, "wait_release", 0x0CA50A8C, "lv_indev_wait_release"),
        (0x37BAFC, "add_flag", 0x0CA5343E, "lvx_object_add_flag"),
        (0x37BB04, "clear_flag", 0x0CA534C6, "lv_obj_clear_flag"),
        (0x37BA5C, "Timer", 0x0CA5540E, "lv_timer_create"),
        (0x37BC74, "pause", 0x0CA5029A, "lv_timer_pause"),
        (0x37BC7C, "resume", 0x0CA502CA, "lv_timer_resume"),
        (0x37BC8C, "ready", 0x0CA5026A, "lv_timer_ready"),
        (0x37BB2C, "remove_style_all", 0x0CA528FA, "lv_obj_remove_style_all"),
    ):
        assert copied.startswith(name.encode()+b"\0", word(entry)-DATA)
        wrapper = word(entry+4) & ~1
        instructions = list(md.disasm(ap[wrapper-XIP:call-XIP+4], wrapper))
        last = instructions[-1]
        assert last.address == call and last.mnemonic == "bl"
        assert last.operands[0].imm | 1 == symbols[binding]
        if binding.startswith(("lv_indev_", "lv_obj_", "lvx_object_")):
            veneer = symbols[binding] - 1 - XIP
            assert word(veneer) == 0xF000F85F and word(veneer+4) & 1

    for call, binding in ((0x0C5FF1F8, "nuttx_open"), (0x0C5FF226, "nuttx_write"),
                          (0x0C5FF250, "nuttx_close")):
        ins = next(md.disasm(ap[call-XIP:call-XIP+4], call))
        assert ins.mnemonic == "bl" and ins.operands[0].imm | 1 == symbols[binding]
        assert word(symbols[binding]-1-XIP) == 0xF000F85F

    # NSH, device registration, system properties and the stock task startup path.
    for call, key in (
        (0x0C82FEFC, "app_launcher_remove"), (0x0C82E478, "quickapp_info"),
        (0x0C830056, "quickapp_register"), (0x0C82CAFC, "quickapp_context"),
        (0x0C830344, "quickapp_launch"), (0x0C830280, "quickapp_uninstall"),
        (0x0C60A6E0, "nuttx_fsync"), (0x0C4F9F4E, "capture_lseek"),
        (0x0C5FE2B2, "terminal_console_new"), (0x0C5FE2C0, "terminal_session"),
        (0x0C5FD908, "terminal_waitpid"),
        (0x0CA4FC60, "display_set_rotation"), (0x0C4F9C46, "user_memalign"),
        (0x0C732912, "image_cache_drop"),
        (0x0C83EAE4, "native_about_align_to"), (0x0C83EC08, "native_about_align_to"),
        (0x0CA66D8A, "brightness_apply"), (0x0CA6792E, "brightness_auto_set"),
        (0x0C84713A, "screen_dimmer_timeout_set"), (0x0CA69ABE, "screen_touch_palm_refresh"),
        (0x0C604D90, "calendar_gmtime"), (0x0C604DDE, "calendar_localtime"),
        (0x0C54B20E, "nuttx_ioctl"),
        (0x0C853098, "lv_event_get_code"), (0x0C8531E2, "lv_obj_align_to"),
        (0x0C853182, "lvx_page_content_create"), (0x0CA4FF66, "lv_obj_get_child_count"),
        (0x0CA4FF76, "lv_obj_get_child"),
        (0x0C72FD4A, "pointer_create"), (0x0C72FD54, "pointer_type"),
        (0x0C72FD5C, "pointer_reader"),
        (0x0C8B96D8, "home_panels_reset"), (0x0C8B96DE, "home_prepare"),
        (0x0C78273C, "transition_buffer_create"), (0x0C78275A, "transition_buffer_destroy"),
        (0x0C8125A4, "battery_level"), (0x0C9657B4, "home_cache_clean"),
        (0x0CA7489E, "property_get_bool"),
        (0x0C5FF4CE, "nuttx_opendir"), (0x0C5FF534, "nuttx_closedir"),
        (0x0C6000C0, "nuttx_mkdir"), (0x0C600308, "nuttx_rename"),
        (0x0C60042C, "nuttx_unlink"), (0x0C6004D2, "nuttx_rmdir"),
        (0x0C600346, "nuttx_errno_location"), (0x0C4CC130, "nuttx_register_driver"),
        (0x0CB94D8A, "property_get"), (0x0C4C3024, "nuttx_spawnattr_init"),
        (0x0C52FB24, "nuttx_spawnattr_setstacksize"), (0x0C4C3042, "nuttx_task_spawn"),
    ):
        ins = next(md.disasm(ap[call-XIP:call-XIP+4], call))
        assert ins.mnemonic == "bl" and ins.operands[0].imm | 1 == symbols[key], key
    def literal(pc):
        op = next(md.disasm(ap[pc-XIP:pc-XIP+4], pc))
        assert op.mnemonic.startswith("ldr") and "[pc" in op.op_str
        return word(((pc + 4) & ~3) - XIP + op.operands[1].mem.disp)

    assert literal(0x0C82CEE6) == symbols["quickapp_proxy_slot"]
    assert literal(0x0C82FD6A) == symbols["quickapp_next_id"]
    assert struct.unpack_from("<I", copied, 0x3BFA98 + 20)[0] == 1 << 16
    assert struct.unpack_from("<I", copied, 0x3BF530 + 20)[0] == 16 << 16
    for index, label in enumerate(("name", "model", "system", "version"), 1):
        assert literal(0x0C83EA9C) + 16 * index == symbols["native_about_" + label + "_slot"]
    assert literal(0x0CA686BC) + 0x8CA == symbols["power_state"]
    states = literal(0x0CA686BE) - DATA
    for i, label in enumerate((b"OFF", b"AOD", b"ON", b"UNSPECIFIED")):
        entry = struct.unpack_from("<I", copied, states + 4*i)[0]
        assert copied.startswith(label + b"\0", entry - DATA)
    assert literal(0x0CA665EC) == literal(0x0CA66DFC) == symbols["brightness_state"]
    assert literal(0x0CA695FC) + 0xD4 == symbols["screen_dimmer_timeout_ms"]
    assert literal(0x0CA67A10) + 0xD2 == symbols["screen_touch_palm"]
    assert struct.unpack_from("<I", copied, 0x16AB7C + 20)[0] == 0x0C4DB139
    assert 0x0C4DB180 + 2 * struct.unpack_from("<H", ap, 0x0C4DB182-XIP)[0] == 0x0C4DB1E2
    assert word(0x4022D4) == symbols["nuttx_running_task"]
    assert word(0x402640) == symbols["nuttx_running_task"]
    assert word(symbols["nuttx_register_driver"] - 1 - XIP + 4) == 0x1C15A955
    assert symbols["nuttx_usleep"] == 0x0C5098F1
    for key, target in {
        "transition_init": 0x1C136A8D, "transition_snapshot": 0x1C149C15,
        "transition_top_layer": 0x375265, "transition_frame_finish": 0x389E41,
        "home_cache_clean": 0x36FAB5,
        "system_layer": 0x3752A5, "pointer_create": 0x38556D, "pointer_type": 0x3856AD,
        "pointer_reader": 0x3856C5, "pointer_next": 0x385655, "pointer_reset": 0x385761,
        "surface_invalidate": 0x3796A5,
        "display_get_default": 0x374F7D, "display_set_rotation": 0x375AC1,
        "lvx_object_set_size": 0x378739, "lvx_object_delete": 0x37FF29,
        "lv_obj_set_style_bg_color": 0x37EFB1, "lv_obj_set_style_bg_opa": 0x37EFDD,
        "lv_obj_set_style_radius": 0x37F469, "lv_obj_set_style_text_color": 0x37F3C5,
        "lv_obj_set_style_text_opa": 0x37F3F1, "lv_obj_set_style_text_font": 0x37F409,
        "lv_obj_get_scroll_x": 0x37B0D9, "lv_obj_get_scroll_y": 0x37B0ED,
        "lv_obj_get_scroll_bottom": 0x37B115, "lv_obj_scroll_to_x": 0x37C3A5,
        "lv_obj_scroll_to_y": 0x37C541,
        "lv_obj_create": 0x387B79, "lv_obj_set_local_style_prop": 0x37E409,
        "lv_obj_add_event_cb": 0x388099, "lv_obj_set_scroll_dir": 0x37AFD9,
        "lv_obj_set_scrollbar_mode": 0x37AFAD, "nuttx_read": 0x1C158721,
    }.items():
        veneer = symbols[key] - XIP - 1
        assert word(veneer) == 0xF000F85F and word(veneer + 4) == target
    for entry, name, prop in (
        (0x37B3F8, b"width", 1), (0x37B410, b"height", 2),
        (0x37B4C0, b"bg_color", 28), (0x37B4C8, b"bg_opa", 29),
        (0x37B600, b"text_color", 88), (0x37B608, b"text_opa", 89),
        (0x37B610, b"text_font", 90), (0x37B638, b"radius", 12),
    ):
        assert copied.startswith(name + b"\0", word(entry) - DATA)
        assert word(entry + 4) & 255 == prop
    for call in (0x0C9D4B18, 0x0C9D4B80):
        ins = next(md.disasm(ap[call-XIP:call-XIP+4], call))
        assert ins.operands[0].imm | 1 == symbols["nuttx_statfs"]
    assert word(symbols["nuttx_statfs"] - XIP + 3) == 0x1C159759
    assert copied[0x159796:0x159798] == bytes.fromhex("4022")  # 64-byte statfs
    assert symbols["lvx_font_create"] == 0x0C2188ED
    assert symbols["lvx_label_set_text"] == 0x0C7B0C39
    assert next(md.disasm(ap[0x544D76:0x544D7A], XIP + 0x544D76)).operands[0].imm | 1 == symbols["nuttx_clock_gettime"]

    assert word(0x15B4A0) == 0x1C12B329
    call = next(md.disasm(copied[0x12B32C:0x12B330], CODE + 0x12B32C))
    assert call.mnemonic == "bl" and call.operands[0].imm | 1 == symbols["activity_page_back"]
    assert copied[0x153EBC:0x153EC2] == bytes.fromhex("48233846bb81")
    cpu = Uc(UC_ARCH_ARM, UC_MODE_THUMB | UC_MODE_MCLASS)
    for base in (DATA, CODE):
        cpu.mem_map(base, 0x500000)
        cpu.mem_write(base, copied)
    ram = 0x20000000
    cpu.mem_map(ram, 0x10000)
    def put(addr, *values):
        cpu.mem_write(addr, struct.pack("<"+"I"*len(values), *values))
    def get(addr):
        return int.from_bytes(cpu.mem_read(addr, 4), "little")
    head, desc, pages, record, registry = (ram+i for i in (0x100, 0x200, 0x300, 0x400, 0x500))
    put(0x3C3CF974, head)
    put(head, head, head)
    page_list = [ram+0x600, ram+0x700]
    put(pages, *page_list)
    put(desc+8, ram+0x900, 0, 0x1A3)
    cpu.mem_write(ram+0x900, b"chaos\0")
    for index, page in enumerate(page_list):
        put(page+16, ram+0x920+index*16, (0x1A3 << 16) | index)
        cpu.mem_write(ram+0x920+index*16, f"page{index}\0".encode())

    # Model allocation, zeroing, string duplication, map creation/insertion and logging.
    # The actual registry lookup, descriptor copy, list links and page setup execute.
    leaves = {0x1C167230: record, 0x1C167ED8: None, 0x1C167F70: None, 0x1C166ED0: None,
              0x1C167740: registry, 0x1C168A60: ram+0x800, 0x1C167448: 0, 0x1C1347D8: 0}
    calls = []
    def leaf(cpu, pc, size, user):
        calls.append(pc)
        if pc == 0x1C167F70:
            a, fill, n = (cpu.reg_read(r) for r in (UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2))
            assert n <= 4096
            cpu.mem_write(a, bytes([fill & 255]) * n)
        if leaves[pc] is not None:
            cpu.reg_write(UC_ARM_REG_R0, leaves[pc])
        cpu.reg_write(UC_ARM_REG_PC, cpu.reg_read(UC_ARM_REG_LR))
    for pc in leaves:
        cpu.hook_add(UC_HOOK_CODE, leaf, begin=pc, end=pc)
    def call(name, a=0, b=0, c=0):
        stop = ram + 0xF000
        for reg, value in zip((UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2), (a, b, c)):
            cpu.reg_write(reg, value)
        cpu.reg_write(UC_ARM_REG_SP, ram + 0xE000)
        cpu.reg_write(UC_ARM_REG_LR, stop | 1)
        cpu.emu_start(symbols[name] if isinstance(name, str) else name, stop, count=2000)
        assert cpu.reg_read(UC_ARM_REG_PC) == stop
        return cpu.reg_read(UC_ARM_REG_R0)
    assert call("app_lookup", 0x1A3) == 0
    call("app_install", 0, pages, 2)
    assert not calls
    call("app_install", desc, pages, 2)
    assert get(head+4) == get(head) == record and get(record+48) == registry
    assert get(registry) == 2 and [get(registry+i) for i in (8, 12)] == page_list
    for page in page_list:
        assert cpu.mem_read(page+40, 3) == b"\x04\x04\x02"
    assert call("app_lookup", 0x1A3) == record and call("app_lookup", 0xA3) == 0
    calls.clear()
    call("app_install", desc, pages, 2)
    assert not calls and get(head+4) == record
    # Run the AP timer list, scheduler, tick reads, pause/resume and deletion.
    # Only the allocator, deallocator and consumer callback are modeled.
    cpu.mem_map(XIP, (len(ap) + 4095) & ~4095)
    cpu.mem_write(XIP, ap)
    # Exercise the actual .031 LVX family registration, wrapper factory and
    # close paths. Model only the lower font library, allocator and task lock.
    assert symbols["type_open"] == symbols["lvx_font_create"]
    for pc in (0x0C2188BE, 0x0C2188F8, 0x0C2189D6):
        assert literal(pc) + 480 == symbols["type_manager"]
    fm, pm, family, path, wrapper, fallback = [ram+0x3000+i*128 for i in range(6)]
    put(symbols["type_manager"], fm)
    put(fm+28, pm)
    put(pm, 48, 0, 0, 40, 0, 0, 8)
    cpu.mem_write(family, b"TestFamily\0")
    cpu.mem_write(path, b"/data/fixture.ttf\0")
    history = []
    def font_leaf(cpu, pc, size, user):
        a, b, c = (cpu.reg_read(r) for r in (UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2))
        if pc == 0x0C257D34:
            assert b == 0 and c == 8
            put(a, 0, 0)
        elif pc != 0x0C257774:
            assert a == pm
            history.append(pc)
            if pc == 0x0C7B9FC4:
                assert (b, c) == (family, path)
            elif pc in (0x0C7BA178, 0x0C7BA560):
                assert get(b) == family and get(b+4) == 0x00020020
                cpu.reg_write(UC_ARM_REG_R0, wrapper if pc == 0x0C7BA178 else fallback)
            elif pc == 0x0C7BA628:
                assert b == fallback
            else:
                assert b == wrapper and get(wrapper+28) == 0
        cpu.reg_write(UC_ARM_REG_PC, cpu.reg_read(UC_ARM_REG_LR))
    font_calls = (0x0C7B9FC4, 0x0C7BA178, 0x0C7BA560, 0x0C7BA628, 0x0C7BA3A4)
    hooks = [cpu.hook_add(UC_HOOK_CODE, font_leaf, begin=pc, end=pc)
             for pc in (*font_calls, 0x0C257D34, 0x0C257774)]
    call("type_register", family, path)
    assert call("type_open", family, 32, 2) == wrapper and get(wrapper+28) == fallback
    call("type_close", wrapper)
    call("type_close", literal(0x0C2189CC))
    assert history == list(font_calls)
    for hook in hooks:
        cpu.hook_del(hook)
    put(symbols["type_manager"], 0)
    assert word(0x1B54A4 + 12) == 0x0C5ACC15
    for pc in range(0x0C5ACC44, 0x0C5ACC8B, 10):
        ins = next(md.disasm(ap[pc-XIP:pc-XIP+4], pc))
        assert ins.mnemonic == "bl" and ins.operands[0].imm | 1 == symbols["syslog_exchange"]
    mask = symbols["syslog_mask"]
    original = get(mask)
    previous = original & 255
    for value in (0, 255, 0x35, original & 255):
        assert call("syslog_exchange", value) == previous
        assert get(mask) == (original & ~255) | value
        previous = value
    # Execute the VFS wrappers, modeling only descriptor ownership and
    # the mount's operations. A 64-bit off_t occupies r2:r3, not r1:r2.
    file, node, ops = ram + 0x9100, ram + 0x9200, ram + 0x9300
    seek, sync = ram + 0x9400, ram + 0x9500
    put(file + 16, node)
    put(node + 12, 3 << 16, ops)
    put(ops + 16, seek | 1)
    put(ops + 36, sync | 1)
    activity = []
    def vfs(cpu, pc, size, user):
        a, b, c, d = (cpu.reg_read(r) for r in
                      (UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R3))
        activity.append(pc)
        if pc == 0x1C154700:
            assert a == 18
            put(b, file)
        else:
            assert a == file
        if pc == seek:
            assert (c, d, get(cpu.reg_read(UC_ARM_REG_SP))) == (13, 0, 2)
            put(file + 8, 175, 1)
            cpu.reg_write(UC_ARM_REG_R1, 1)
        cpu.reg_write(UC_ARM_REG_R0, 0)
        cpu.reg_write(UC_ARM_REG_PC, cpu.reg_read(UC_ARM_REG_LR))
    hooks = [cpu.hook_add(UC_HOOK_CODE, vfs, begin=pc, end=pc)
             for pc in (0x1C154700, 0x1C15479C, seek, sync)]
    put(ram + 0xE000, 2)
    cpu.reg_write(UC_ARM_REG_R3, 0)
    assert call("capture_lseek", 18, 0xFFFFFFFF, 13) == 175 and cpu.reg_read(UC_ARM_REG_R1) == 1
    assert call("nuttx_fsync", 18) == 0
    assert activity == [0x1C154700, seek, 0x1C15479C, 0x1C154700, sync, 0x1C15479C]
    for handle in hooks:
        cpu.hook_del(handle)
    first, second, callback = ram + 0x1000, ram + 0x1100, ram + 0x1200
    alloc, free = 0x0C782860, 0x0C78289C
    available = iter([first, second, 0])
    events, freed = [], []
    def timer_service(cpu, pc, size, user):
        arg = cpu.reg_read(UC_ARM_REG_R0)
        if pc == alloc:
            assert arg in (32, 0xC8)
            cpu.reg_write(UC_ARM_REG_R0, next(available))
        elif pc == free:
            freed.append(arg)
        else:
            events.append((arg, get(arg+12)))
        cpu.reg_write(UC_ARM_REG_PC, cpu.reg_read(UC_ARM_REG_LR))
    for pc in (alloc, free, callback):
        cpu.hook_add(UC_HOOK_CODE, timer_service, begin=pc, end=pc)
    tick, timer_list = 0x3C452FD8, 0x3C452F94
    init, dispatch = 0x0C782011, 0x0C782041
    call(init)
    put(tick, 100)
    assert call("lv_timer_create", callback | 1, 16, 7) == first
    assert call("lv_timer_create", callback | 1, 50, 9) == second
    assert call("lv_timer_create", callback | 1, 1, 0) == 0
    assert (get(timer_list+4), get(timer_list+8)) == (second, first)
    put(tick, 115)
    assert call(dispatch) == 1 and not events
    put(tick, 116)
    call(dispatch)
    assert events == [(first, 7)]
    call("lv_timer_pause", first)
    put(tick, 150)
    call(dispatch)
    assert events == [(first, 7), (second, 9)]
    call("lv_timer_resume", first)
    call(dispatch)
    assert events[-1] == (first, 7) and len(events) == 3
    call("lv_timer_del", first)
    assert freed == [first] and get(timer_list+4) == get(timer_list+8) == second
    call("lv_timer_ready", second)
    call(dispatch)
    assert events[-1] == (second, 9) and len(events) == 4
    call("lv_timer_del", second)
    put(tick, 300)
    call(dispatch)
    assert not get(timer_list+4) and not get(timer_list+8)
    assert freed == [first, second] and len(events) == 4
    # Traverse a real nested activity list. The group count differs from
    # the page count when e.g. Settings opens its About page.
    manager, group, one, two = symbols["activity_manager"], ram+0x3100, ram+0x3200, ram+0x3300
    put(manager, 0x20001, 48, group, group)
    put(group+4, 2, manager, 4, one, two)
    put(one, page_list[0], 0, two)
    put(two, page_list[1], one, 0)
    leaves[0x0C504A94] = 0  # out-of-bounds diagnostic
    cpu.hook_add(UC_HOOK_CODE, leaf, begin=0x0C504A94, end=0x0C504A94)
    assert [call("activity_lookup_page", manager, i) for i in range(3)] == page_list + [0]
    # Execute the native three-way selector with a failed preference write,
    # a repeat selection, and each successful change including publication.
    layout_byte, persist, publish = 0x3C456FA8, 0x0CA3D228, 0x1C1347D8
    put(layout_byte, 0xA5A5A500)
    leaves[persist] = 0
    hook = cpu.hook_add(UC_HOOK_CODE, leaf, begin=persist, end=persist)
    calls.clear()
    assert call("launcher_layout_set", 2, 1) == 0
    assert not call("launcher_layout_get") and persist in calls and publish not in calls
    leaves[persist] = 1
    for mode in (2, 1, 0):
        calls.clear()
        assert call("launcher_layout_set", mode, 1) == 1
        assert persist in calls and publish in calls
        assert call("launcher_layout_get") == mode and get(layout_byte) == 0xA5A5A500 | mode
        calls.clear()
        assert call("launcher_layout_set", mode, 1) == 1
        assert persist not in calls and publish not in calls
    cpu.hook_del(hook)
    assert literal(0x0C7A71F2) == symbols["cursor_arc_class"]
    assert get(symbols["cursor_arc_class"]+4) == 0x0C7A7081
    assert word(0x1D58BC + 4) == 24 and copied.startswith(b"sensor_gyro\0", word(0x1D58BC)-DATA)
    assert literal(0x0C4D4A86) == 0x3C16A518
    assert get(0x3C16A518 + 8) == 0x0C4D42FD
    for level in (0, 20, 80, 100, 101, 0xFFFFFFFF):
        put(0x3C496400, level)
        assert call("battery_level") == level
    assert literal(0x0CA747E0) == symbols["vibration_runtime_disabled"]
    for disabled in (0, 1):
        put(symbols["vibration_runtime_disabled"], 0xA5A5A500 | disabled)
        assert call("vibration_disabled") == disabled
    assert literal(0x0C8B96E2) + 16 == symbols["home_request_slot"]
    assert get(symbols["home_request_slot"]) == symbols["home_request"]
    requests = []
    def return_home(cpu, pc, size, user):
        request = cpu.reg_read(UC_ARM_REG_R0)
        requests.append(bytes(cpu.mem_read(request, 44)))
        cpu.reg_write(UC_ARM_REG_PC, cpu.reg_read(UC_ARM_REG_LR))
    dispatch_home = get(symbols["home_request_slot"] + 4) & ~1
    hook = cpu.hook_add(UC_HOOK_CODE, return_home, begin=dispatch_home, end=dispatch_home)
    call("home_request", 0)
    cpu.hook_del(hook)
    assert len(requests) == 1
    target, start = struct.unpack_from("<II", requests[0], 16)
    assert copied.startswith(b"com.xiaomi.miwear.home\0", target-DATA) and start == 0x1C137591
    # Quick-app page creation and animation ABI. Exercise the .031 AP
    # wrappers up to their two native animation sinks, including stack args.
    slot = symbols["transition_table_slot"]
    assert get(slot) == symbols["transition_table"]
    assert get(get(slot)+24) == symbols["transition_show"]
    assert get(symbols["theme_registry"]+24) == symbols["transition_registry_api"]
    assert get(symbols["transition_registry_api"]+76) == symbols["transition_page"]
    assert call("transition_page", 0x1A3) == page_list[0]
    descriptor, ctx = ram+0x4000, ram+0x4200
    call(0x0C82DD6D, 0x122, descriptor, ram+0x4400)
    assert get(descriptor+20) == 0x01220000
    for offset, callback_name in [(76, "create"), (80, "foreground"), (92, "hide"), (100, "destroy")]:
        assert get(descriptor+offset) == symbols["transition_" + callback_name]
    put(ctx+48, 0xC0FFEE)
    call("transition_init", ctx)
    assert [get(ctx+i*4) for i in range(13)] == [0x7FFF]*6 + [0] + [0x7FFF]*4 + [0, 0xC0FFEE]
    sink_args = []
    def animate(cpu, pc, size, user):
        regs = [cpu.reg_read(r) for r in (UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2, UC_ARM_REG_R3)]
        stack = cpu.reg_read(UC_ARM_REG_SP)
        sink_args.append([pc] + regs + [get(stack+i*4) for i in range(6)])
        cpu.reg_write(UC_ARM_REG_PC, cpu.reg_read(UC_ARM_REG_LR))
    for name, pc, alpha, scale in (("enter", 0x1C1370BC, [0, 255], [204, 256]),
                                    ("leave", 0x1C1371E8, [255, 0], [256, 204])):
        hook = cpu.hook_add(UC_HOOK_CODE, animate, begin=pc, end=pc)
        call("transition_init", ctx)
        call("transition_"+name, 0x1230, 0x5551, ctx)
        assert sink_args[-1] == [pc, 0x1230, *alpha, *scale, 200, 0, 0x5551, 0, 0], sink_args[-1]
        put(ctx + 28, 216, 257, 173, 17, 9)
        call("transition_"+name, 0x1230, 0x5551, ctx)
        assert sink_args[-1] == [pc, 0x1230, *alpha, *scale, 173, 17, 0x5551, ctx+28, 9], sink_args[-1]
        cpu.hook_del(hook)
    assert get(CODE+0x167694) == symbols["transition_pm_stay"]
    assert get(CODE+0x1666A4) == symbols["transition_pm_relax"]
    # Stock NSH and PTY. The scheduler and semaphore leaves are modeled.
    assert symbols["terminal_task_spawn"] == symbols["nuttx_task_spawn"]
    assert symbols["terminal_attr_init"] == symbols["nuttx_spawnattr_init"]
    console, attr = ram + 0x8000, ram + 0x8700
    for pc, value in ((0x0C50B360, console), (0x0C4F8A44, 0), (0x0C4F8A84, 0),
                      (0x0C4C7124, 0), (0x0C4C5F88, 0), (0x0C4C6070, 2), (0x0C4FDA98, 0)):
        leaves[pc] = value
        cpu.hook_add(UC_HOOK_CODE, leaf, begin=pc, end=pc)
    assert call("terminal_console_new", 1) == console
    assert get(console + symbols["terminal_exit_offset"]) == 0x0C5FE09D
    assert get(console + 0x4A8) == 1 and get(console + 0x4AC) == 2
    assert cpu.mem_read(console + 0x4A4, 1) == b"\x01"
    put(attr + 20, 0xDEADBEEF)
    assert call("terminal_attr_init", attr) == 0 and get(attr + 20) == 0xDEADBEEF
    assert get(attr + symbols["terminal_stack_offset"]) == 4096
    fd, inode, endpoint, state, arg = (ram + i for i in (0x8800, 0x8900, 0x8A00, 0x8B00, 0x8D00))
    put(fd + 16, inode)
    put(inode + 24, endpoint)
    put(endpoint, state)
    put(state + 0xE0, 0x07000100)
    pty = get(0x3C16A7E8 + 20)
    assert call(pty, fd, 0x12B, arg) == 0 and get(arg) == 7
    assert call(pty, fd, 0x12C, 0) == 0 and get(state + 0xE0) == 0x07000000
    # Real allocator wrappers and cache key construction. Model the heap
    # and the two cache containers, including the different source offsets.
    put(0x3C3D7EDC, 0x1234)
    put(0x3C452F10 + 0xFC, 0x1000, 0x2000)
    image, operations = ram + 0xA000, []
    def service(cpu, pc, size, user):
        a, b, c = (cpu.reg_read(r) for r in (UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2))
        if pc == 0x0C77C7FC:
            operations.append((a, get(b + (4 if a == 0x1000 else 0)), c))
        elif pc == 0x0C50AAA8:
            operations.append((a, b, c))
            cpu.reg_write(UC_ARM_REG_R0, image)
        else:
            operations.append((a, b))
        cpu.reg_write(UC_ARM_REG_PC, cpu.reg_read(UC_ARM_REG_LR))
    for pc in (0x0C77C7FC, 0x0C50AAA8, 0x0C50A648):
        cpu.hook_add(UC_HOOK_CODE, service, begin=pc, end=pc)
    assert call("user_memalign", 16, 32) == image
    put(image, 0x1019)
    call("image_cache_drop", image)
    call("user_free", image)
    assert operations == [(0x1234, 16, 32), (0x2000, image, 0), (0x1000, image, 0), (0x1234, image)]
    if rom is not None:
        assert hashlib.sha256(rom).hexdigest() == "0c6de4bb49c30eddb696405a6299f106c995060f5c29ed248b496d5ab210c37e"
        cpu.mem_map(0x300000, len(rom))
        cpu.mem_write(0x300000, rom)
        # Every draw phase brackets the recursive child walk. In particular
        # the background listener must run at 24, before any children.
        for pc, event in ((0x3857B4, 19), (0x384560, 20), (0x383938, 22), (0x383942, 23),
                          (0x38394C, 24), (0x3839EC, 25), (0x3839F6, 26), (0x383A00, 27)):
            op = next(md.disasm(rom[pc-0x300000:pc-0x300000+4], pc))
            assert op.mnemonic == "bl" and op.operands[0].imm == 0x387F74
            assert bytes([event, 0x21]) in rom[pc-0x300000-12:pc-0x300000]
        # Execute the actual event accessors and descriptor initializer.
        # Use a two-entry synthetic callback list and retain the neighbours.
        grid_class = symbols["launcher_grid_class"]
        assert get(grid_class) == symbols["home_box_class"]
        for k, field in enumerate(("ctor", "dtor", "event"), 1):
            assert get(grid_class+4*k) == symbols["launcher_grid_"+field]
        assert get(grid_class+32) >> 4 & 0xFFFF == 0xAF4
        for name, key, create in (("launcher_page", 1, 0x0C7F0551),
                                  ("home_control_page", 79, 0x0C78A395),
                                  ("home_scene", 16, None)):
            page = symbols[name]
            assert get(page+20) == key << 16
            if create:
                assert get(page+76) == create
        for name, a in (("child_count", 0x3800C4), ("child_at", 0x38002C),
                        ("obj_get_style_value", 0x37D538), ("child_move", 0x37F790),
                        ("obj_event_base", 0x388060), ("grid_set_position", 0x37866C),
                        ("surface_invalidate", 0x3796A4), ("obj_remove_event_callback", 0x3880FC)):
            assert get(symbols[name]+3) == a | 1
        obj, spec, entries, ev, v, device = [ram+0xC000+i*0x100 for i in range(6)]
        put(obj+8, spec)
        put(spec+8, entries, 2, 2, 4)
        put(entries, ev, ev+16)
        put(ev, 0x10001, 0, 21, 0, symbols["launcher_icon_click"], 19, 4)
        assert call("obj_event_count", obj) == 2
        assert [call("obj_event_descriptor", obj, i) for i in range(3)] == [ev, ev+16, 0]
        assert not call("obj_remove_event_callback", obj, 0xF001)
        put(ev, obj, spec, 2, 0, device)
        put(device, 1)
        put(device+72, 55, 0xFFFFFFD4)
        assert call("event_current_target", ev) == obj and call("event_input_device", ev) == device
        call("input_device_vector", device, v)
        assert (get(v), get(v+4)) == (55, 0xFFFFFFD4)
        cpu.mem_write(v, b"\xAC"*100)
        call("surface_image_init", v+4)
        assert get(v) == get(v+96) == 0xACACACAC
        assert [get(v+4+i) for i in (20, 28, 48, 52)] == [92, 0, 256, 256]
        assert get(v+4+76) & 255 == 255
        call("surface_draw_image", 0, v+4, 0)  # NULL source cannot enqueue a task
        # Exercise the stock borrow/render/return logic, including the
        # three busy bits. Model only the dial renderer and LVGL leaves.
        dial, pool, view = 0x3C46C060, 0x3C4793E4, ram+0xB700
        images = [ram+0xB800+i*0x40 for i in range(3)]
        draws, drops = [], []
        def dial_service(cpu, pc, size, user):
            a, b, c = [cpu.reg_read(reg) for reg in (UC_ARM_REG_R0, UC_ARM_REG_R1, UC_ARM_REG_R2)]
            result = {0x37AB0C: 0, 0x378BA4: 432, 0x378BB8: 514}.get(pc, 0)
            if pc == 0x1C149C14:
                assert a == view and b == 15 and c in images
                draws.append(c)
                result = rendered
            if pc == 0x0C77C9F8:
                drops.append(a)
            cpu.reg_write(UC_ARM_REG_R0, result)
            cpu.reg_write(UC_ARM_REG_PC, cpu.reg_read(UC_ARM_REG_LR))
        hooks = [cpu.hook_add(UC_HOOK_CODE, dial_service, begin=pc, end=pc)
                 for pc in (0x37AB0C, 0x378BA4, 0x378BB8, 0x1C149C14, 0x0C77C9F8)]
        put(dial, 0)
        for i, image_ptr in enumerate(images):
            put(pool+8*i, image_ptr, 0xA4)
        assert not call("dial_snapshot")
        put(dial, view)
        rendered = 0
        assert not call("dial_snapshot") and drops == draws == [images[0]]
        assert get(pool+4) == 0xA4
        rendered = 1
        assert [call("dial_snapshot") for _ in range(4)] == images + [0]
        assert draws[1:] == images and not call("dial_snapshot_return", view)
        for i in (2, 0, 1):
            assert get(pool+8*i+4) == 0xA5
            assert call("dial_snapshot_return", images[i]) == 1
            assert get(pool+8*i+4) == 0xA4 and drops[-1] == images[i]
        for hook in hooks:
            cpu.hook_del(hook)
        # Run the stock installed-app walker and name/context queries with
        # synthetic data. The only registry leaf modeled is the name map.
        proxy, installed, info, pkg, entries, ctx = [ram + 0x5000 + i*512 for i in range(6)]
        put(symbols["quickapp_proxy_slot"], proxy)
        put(proxy+0x70, entries, entries+4, entries+8)
        put(entries, installed)
        cpu.mem_write(installed, b"com.example.chaos\0")
        cpu.mem_write(installed+0xC0, b"3.2.1\0")
        cpu.mem_write(installed+0x10C, bytes(range(20)))
        cpu.mem_write(pkg, b"com.example.chaos\0")
        put(info+44, 0xC0FFEE)
        assert call("quickapp_info", pkg+1, info) == 0xFFFFFFFF
        assert call("quickapp_info", pkg, info) == 0
        assert [get(info+i) for i in (0, 8, 12, 16, 32, 44)] == [
            installed, installed+128, installed+192, installed+268, installed, 0xC0FFEE]
        assert call("quickapp_launch", pkg, pkg+1) == 0xFFFFFFFF
        def name_lookup(cpu, pc, size, user):
            if cpu.reg_read(UC_ARM_REG_R1) == pkg:
                put(cpu.reg_read(UC_ARM_REG_R2), record)
            cpu.reg_write(UC_ARM_REG_R0, 0)
            cpu.reg_write(UC_ARM_REG_PC, cpu.reg_read(UC_ARM_REG_LR))
        hook = cpu.hook_add(UC_HOOK_CODE, name_lookup, begin=0x0CA3CD74, end=0x0CA3CD74)
        put(page_list[0]+4, ctx)
        put(ctx+4, pkg)
        assert call("quickapp_context", pkg) == ctx
        assert call("quickapp_context", pkg+1) == 0
        cpu.hook_del(hook)
        display = ram + 0x9000
        put(0x3C452F10 + 0x14, display)
        put(display + 0x2EC, 0xE9)
        cpu.hook_add(UC_HOOK_CODE, service, begin=0x374ADC, end=0x374ADC)
        assert call("display_get_default") == display
        for angle in (2, 0):
            call("display_set_rotation", display, angle)
            assert operations[-1][0] == display
            assert call("display_get_rotation", display) == angle
            assert get(display + 0x2EC) == 0xE9 | (angle << 1)
        # RAM-backed peripheral registers, never physical cache IO.
        cache, writes = 0x23FFA000, []
        cpu.mem_map(cache, 0x1000)
        hook = cpu.hook_add(UC_HOOK_MEM_WRITE,
            lambda _, __, p, size, v, ___: writes.append((p-cache, size, v)),
            begin=cache, end=cache+0xFFF)
        assert call("home_cache_clean", 1, 0x3C80003C, 68) == 0
        assert writes == [(0x80, 4, 0x3C800000), (0x80, 4, 0x3C800040)]
        writes.clear()
        assert call("home_cache_clean", 1, 0x3C800000, 0x7FC1) == 0
        assert writes == [(0x34, 4, 1)]
        cpu.hook_del(hook)
        layer = ram + 0x9800
        put(display + 0x2C4, layer)
        assert call("system_layer", display) == call("system_layer", 0) == layer
        inputs, touch, reader = 0x3C452F54, ram+0xA800, ram+0xA900
        put(inputs, 0xC0, touch, touch)
        put(touch, 1, reader | 1, 1)
        put(touch+0x20, display)
        # Leave the stock touch device pressed while creating and deleting
        # two independent virtual devices. Use the AP timer and list code.
        for i in range(2):
            dev, timer = ram+0xB000+i*0x200, ram+0xB100+i*0x200
            available = iter([dev, timer])
            assert call("pointer_create") == dev
            assert get(dev+0x20) == display and get(dev+0x24) == timer
            assert get(timer) == 8 and get(timer+12) == dev
            assert call("pointer_next") == dev and call("pointer_next", dev) == touch
            assert call("pointer_next", touch) == 0
            call("pointer_type", dev, 1)
            call("pointer_reader", dev, reader | 1)
            for ms in (20, 1000, 20):
                call("pointer_period", timer, ms)
                assert get(timer) == ms and get(timer+12) == dev
            assert get(dev) == 1 and get(dev+4) == reader | 1
            call("pointer_reset", dev, 0)
            call("pointer_delete", dev)
            assert freed[-2:] == [timer, dev]
            assert call("pointer_next") == touch and get(touch+8) == 1
            assert not get(timer_list+4) and not get(timer_list+8)
        print("P65 ROM rotation, system layer and virtual pointer lifecycle passed")
    print(f"{TARGET}: identity, {len(symbols)} bindings, registry, two pages and timer lifecycle passed")


if __name__ == "__main__":
    verify(*(Path(path).read_bytes() for path in sys.argv[1:]))
