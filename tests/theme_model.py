"""Run the combined ARM appearance Cube. Only OS and font/image factories are modeled."""

import struct

from unicorn.arm_const import UC_ARM_REG_R1, UC_ARM_REG_SP

FONT = b"/data/chaos/font/"
ICON = b"/data/chaos/icons/"
PREF = b"/data/chaos/theme.v2"


def catalog(name):
    return b"01 " + name.ljust(12) + b"\n" + b" " * 112


def font_fixture():
    # Only directory bounds are modeled here. The P67 factory itself is a stub.
    tables = [b"cmap", b"glyf", b"head", b"hhea", b"hmtx", b"maxp"]
    result = struct.pack(">I4H", 0x10000, len(tables), 64, 2, 32)
    start = 12 + len(tables) * 16
    for i, tag in enumerate(tables):
        result += struct.pack(">4sIII", tag, 0, start + i * 64, 64)
    return result + bytes(64 * len(tables))


class Theme:
    def __init__(self, m, symbols, stub, word):
        self.m = m
        self.stub, self.symbols, self.word = stub, symbols, word
        m.directories.update((FONT[:-1], ICON[:-1], ICON + b"01"))
        # Explicit opt-in through the legacy setting. New installs use the official icon.
        m.files[b"/data/chaos/app-icon.cfg"] = b"AIC2\x01"
        m.files[FONT + b"index.txt"] = catalog(b"TestSans")
        m.files[FONT + b"st1.ttf"] = font_fixture()
        m.files[ICON + b"index.txt"] = catalog(b"TestIcons")
        m.files[ICON + b"01/alarm.bin"] = bytes(
            [25, 16, 0, 0, 96, 0, 96, 0, 128, 1, 0, 0]
        ) + bytes(96 * 96 * 4)
        m.managed.update(
            [PREF + b".new", FONT + b"index.chaos-new", ICON + b"index.chaos-new"]
        )

        def rename(src, dst):
            if not m.ui_phase:
                return m.rename(src, dst)
            a, b = m.name(src), m.name(dst)
            if a in m.directories:
                m.directories.remove(a)
                m.directories.add(b)
                for f in list(m.files):
                    if f.startswith(a + b"/"):
                        m.files[b + f[len(a) :]] = m.files.pop(f)
            else:
                m.files[b] = m.files.pop(a)
            return 0

        def unlink(src):
            if not m.ui_phase:
                return m.unlink(src)
            name = m.name(src)
            assert name.endswith((b".remove", b".new")) or b".remove/" in name
            m.files.pop(name)
            return 0

        def rmdir(src):
            if not m.ui_phase:
                return m.rmdir(src)
            name = m.name(src)
            assert name == ICON + b"01.remove"
            m.directories.remove(name)
            return 0

        def seek(fd, pad, offset, high):
            mode = m.words(m.cpu.reg_read(UC_ARM_REG_SP))[0]
            assert mode in (0, 2)
            if mode == 2:
                offset += len(m.files[m.handles[fd][0]])
            m.cpu.reg_write(UC_ARM_REG_R1, 0)
            return m.seek(fd, pad, offset, high)

        def timer(cb, delay, user):
            if delay != 20:
                return m.create_timer(cb, delay, user)
            handle = m.alloc(4)
            m.timers[handle] = (cb, delay)
            return handle

        stub("capture_lseek", seek)
        stub("lv_timer_create", timer)
        stub("nuttx_unlink", unlink)
        stub("nuttx_rename", rename)
        stub("nuttx_rmdir", rmdir)
        fm, pm = m.alloc(64), m.alloc(64)
        word(symbols["type_manager"], fm)
        word(fm + 28, pm)
        for i, v in enumerate([48, 40, 8]):
            word(pm + 12 * i, v)

        def wrapper(name, size):
            r, d, p = m.alloc(64), m.alloc(64), m.alloc(64)
            word(d, 0x5F5F4654)
            word(d + 16, d + 40)
            word(d + 28, d)
            word(r, d + 4)
            word(r + 4, r + 12)
            word(r + 8, size)
            m.cpu.mem_write(r + 12, name + b"\0")
            m.cpu.mem_write(p, bytes(m.cpu.mem_read(d + 4, 28)))
            word(p + 36, r)
            word(p + 44, m.words(pm + 16)[0])
            word(pm + 16, p)
            return p

        self.wrapper = wrapper
        self.base = wrapper(b"MiSans-Regular", 32)
        self.sport = wrapper(b"MiSans-SportVF", 32)
        self.initial = m.words(self.base + 24)[0]
        self.untouched = m.words(self.sport + 24)[0]
        self.opened = []
        self.closed = []

        def register(name, path):
            assert m.name(path) == FONT + b"st1.ttf"
            self.family = m.name(name)
            return 0

        def create(name, size, style):
            assert m.name(name) == self.family and size == 32 and not style
            p = wrapper(self.family, size)
            self.opened.append(p)
            return p

        def close(p):
            assert m.words(self.base + 24)[0] == self.initial
            assert p in self.opened and p not in self.closed
            self.closed.append(p)
            return 0

        stub("type_register", register)
        stub("type_open", create)
        stub("type_close", close)

    def mount_page(self):
        m, word, stub, s = self.m, self.word, self.stub, self.symbols
        m.files[ICON + b"01/set_display.bin"] = m.files[ICON + b"01/alarm.bin"]
        page, root, img, source = 0x3C021000, 0x3C021100, 0x3C021200, 0x3C021400
        m.cpu.mem_map(page, 4096)
        display = page + 0x700
        stub("display_get_default", lambda: display)
        word(0x2013EDE4, 0x10001)
        m.services[0x0CA6A7CC] = lambda manager, index: page
        from unicorn import UC_HOOK_CODE

        m.cpu.hook_add(UC_HOOK_CODE, m.run_service, begin=0x0CA6A7CC, end=0x0CA6A7CC)
        word(page + 0x14, 0x830000)
        word(page + 0x30, root)
        word(root, s["home_box_class"])
        return page, root, display

    def late_fonts(self):
        m = self.m
        page, root, display = self.mount_page()
        opened = len(self.opened)
        redraws = []
        self.stub("surface_invalidate", lambda p: redraws.append(p) or 0)
        # Simulate a quick app that already painted before opening two wrappers.
        self.word(page + 0x14, 0x810000)
        faces = [self.wrapper(name, 32) for name in (b"MiSans-Regular", b"MiSans-Medium")]
        self.word(display + 56, 2 << 16)
        m.tick(150)
        assert not redraws
        self.word(display + 56, 0)
        m.tick(150)
        assert all(m.words(p + 24)[0] == m.words(self.base + 24)[0] for p in faces)
        assert redraws == [root], redraws
        m.milliseconds += 500
        m.tick(150)
        assert redraws == [root] and len(self.opened) == opened
        # Same list head, but a native wrapper is reset in place.
        record = m.words(faces[0] + 36)[0]
        base = m.words(record)[0]
        m.cpu.mem_write(faces[0], bytes(m.cpu.mem_read(base, 28)))
        m.cpu.mem_write(self.symbols["power_state"], bytes([2]))
        m.milliseconds += 16
        m.tick(16)
        assert redraws == [root, root]
        assert m.words(faces[0] + 24)[0] == m.words(self.base + 24)[0]
        # A wrapper may appear before the quick app publishes its root.
        self.word(page + 0x30, 0)
        m.cpu.mem_write(faces[0], bytes(m.cpu.mem_read(base, 28)))
        m.tick(150)
        assert redraws == [root, root]
        self.word(page + 0x30, root)
        m.tick(16)
        assert redraws == [root, root, root]
        self.word(0x2013EDE4, 0)
        print("ARM: late MiSans wrappers trigger one deferred foreground repaint.")

    def foreground(self):
        m, word, stub, s = self.m, self.word, self.stub, self.symbols
        page, root, img, source = 0x3C021000, 0x3C021100, 0x3C021200, 0x3C021400
        word(0x2013EDE4, 0x10001)
        word(page + 0x14, 0x830000)
        word(img, s["home_img_class"])
        word(img + 4, root)
        word(img + 52, source)
        m.cpu.mem_write(source, b"/resource/app/settings/icon/display.bin\0")
        m.cpu.mem_write(s["power_state"], bytes([2]))
        stub("child_count", lambda p: int(p == root))
        stub("child_at", lambda p, i: img)
        stub("obj_remove_event_callback", lambda p, c: 1)
        self.artwork = []

        def set_src(p, src):
            if p != img:
                return m.gui("lv_image_set_src", p, src, 0, 0)
            self.artwork.append(m.name(src))
            m.cpu.mem_write(source, m.name(src) + b"\0")
            return 0

        def listen(p, cb, code, data):
            if p == img:
                return 1
            return m.gui("lv_obj_add_event_cb", p, cb, code, data)

        stub("lv_obj_add_event_cb", listen)
        stub("lv_image_set_src", set_src)
        m.tick(150)
        assert self.artwork == [ICON + b"01/set_display.bin"]
        m.cpu.mem_write(s["power_state"], bytes([0]))
        word(0x2013EDE4, 0)
        print("ARM: foreground settings image replaced by exact source path.")

    def launcher(self):
        m = self.m
        s, stub, word = self.symbols, self.stub, self.word
        display = 0x3C010000
        m.cpu.mem_map(display, 0x3000)
        stub("display_get_default", lambda: display)
        root, grid = m.alloc(96), m.alloc(0x900)
        image = m.alloc(160)
        word(s["launcher_root_slot"], root)
        word(s["launcher_grid_slot"], grid)
        word(grid, s["launcher_grid_class"])
        word(grid + 4, root)
        word(image, s["home_img_class"])
        word(image + 4, grid)
        word(image + 52, display + 1024)
        word(image + 36, 95)
        word(image + 40, 95)
        m.cpu.mem_write(s["power_state"], bytes([2]))
        name = m.name(m.words(m.app[1] + 12)[0])
        assert (name == b"/data/app/watchface/market/979820260926/_lua/_Lua/chaos_icon.bin"
                or (len(name) > 96 and name.endswith(b"/chaos_icon.bin"))), name
        m.cpu.mem_write(display + 1024, name + b"\0")
        stub("theme_app_id", lambda p: m.app[0] if p == image else 0)
        stub("child_count", lambda p: int(p in (root, grid)))
        stub("child_at", lambda p, i: grid if p == root else image)
        stub("lv_obj_add_event_cb", lambda p, c, k, u: 1)
        stub("obj_remove_event_callback", lambda p, c: 1)
        stub("image_cache_drop", lambda: 0)
        stub("home_cache_clean", lambda: 0)
        stub("user_memalign", lambda align, n: m.alloc(n, align))
        stub("user_free", lambda p: m.free(p))
        self.frames = []
        self.restored = False

        def set_src(p, src):
            if p != image:
                return m.gui("lv_image_set_src", p, src, 0, 0)
            if bytes(m.cpu.mem_read(src, 1)) == b"/":
                assert m.name(src) == name
                self.restored = True
                src = display + 1024
            else:
                magic, wh, pitch, n, buf = struct.unpack("<5I", m.cpu.mem_read(src, 20))
                assert (magic, wh, pitch, n) == (0xA19, 96 << 16 | 96, 96, 10240)
                self.frames.append(bytes(m.cpu.mem_read(buf, 10240)))
            word(image + 52, src)
            return 0

        stub("lv_image_set_src", set_src)
        m.tick(150)
        for _ in range(12):
            m.milliseconds += 35
            m.tick(20)
        assert len(set(self.frames)) > 1, len(self.frames)
        n = len(self.frames)
        for off, v in [(48, 0x60), (44, 1), (28, 340)]:
            word(image + off, v)
            m.milliseconds += 65
            m.tick(20)
            word(image + off, 0)
        m.cpu.mem_write(s["power_state"], bytes([0]))
        m.milliseconds += 90
        m.tick(20)
        assert len(self.frames) == n
        print(
            f"ARM: {len(name)}-byte launcher path, real DGF frames and press/hide/sleep pause passed."
        )

    def original_delivery(self, settle, tap):
        m = self.m
        open_, close, read, write = m.font_device
        # P67 moves the opened file to the fd table. The callback pointer can change.
        temporary, fd, buf = m.alloc(32), m.alloc(32), m.alloc(204)
        m.tick(150)

        def status(expect):
            assert m.call(open_, temporary) == 0
            assert m.call(open_, temporary) == 0xfffffff0
            if expect is None:
                assert m.call(read, fd, buf, 192) == 0xfffffff0
            else:
                m.cpu.mem_write(buf, b"X" * 204)
                assert m.call(read, fd, buf + 1, 47) == 47
                assert m.call(read, fd, buf + 48, 256) == 145
                assert m.call(read, fd, buf, 192) == 0
                words = struct.unpack("<48I", m.cpu.mem_read(buf + 1, 192))
                assert words == (0x53484332,) + (0,) * 45 + (expect, 0)
                assert m.cpu.mem_read(buf + 193, 11) == b"X" * 11
            assert m.call(close, fd) == 0

        def send(slot, op=0x30, size=16):
            frame = struct.pack("<4I", 0x53484331, 2, op, slot)
            m.cpu.mem_write(buf + 1, frame)
            assert m.call(open_, temporary) == 0
            result = m.call(write, fd, buf + 1, size)
            assert m.call(close, fd) == 0
            return result

        status(0)
        for slot, op, size in [(0, 48, 16), (9, 48, 16), (1, 48, 15), (1, 1, 16)]:
            assert send(slot, op, size) == 0xffffffea
        assert not self.opened
        assert send(2) == 16  # Missing slot never obtains an acknowledgement.
        settle()
        status(0)
        assert send(1) == 16
        status(0)
        settle()
        assert m.files[PREF][5] == 1
        assert send(1) == 16  # watchface retries before polling its receipt
        status(1)
        status(None)  # no overwrite of an active face
        assert send(1) == 0xfffffff0
        tap("官方字体")
        settle()
        status(0)
        assert self.closed == self.opened and m.files[PREF][5] == 0
        print("ARM: legacy font frames, short reads, one receipt and live face protection passed.")

    def exercise(self, tap, back, texts, click, under):
        m = self.m

        def settle():
            for _ in range(3):
                m.tick(150)
                m.frame(4000)

        def confirm():
            (btn,) = [
                p
                for p, n in m.nodes.items()
                if under(p)
                and n["events"]
                and n.get("size") == (72, 72)
                and n["style"].get(7) == 258
            ]
            click(btn)
            settle()

        tap("系统美化")
        assert {"更换字体", "更换图标", "重启后设置"} <= texts(), texts()
        tap("重启后设置")
        for name, flags in [
            ("恢复自定义字体", 6),
            ("恢复自定义图标", 4),
            ("恢复模糊设定", 0),
            ("恢复自定义字体", 1),
        ]:
            tap(name)
            assert m.files[PREF][4] == flags
        back()
        tap("更换字体")
        assert {"官方字体", "TestSans"} <= texts(), texts()
        m.files[FONT + b"st1.ttf"] = font_fixture()[:-1]
        tap("TestSans")
        settle()
        assert not self.opened and "资源格式不支持" in texts(), texts()
        m.files[FONT + b"st1.ttf"] = font_fixture()
        self.original_delivery(settle, tap)
        tap("TestSans")
        settle()
        assert (
            self.opened
            and m.words(self.base + 24)[0]
            == m.words(self.opened[-1] + 24)[0]
            != self.initial
        ), texts()
        assert m.words(self.sport + 24)[0] == self.untouched
        assert m.files[PREF][5] == 1
        self.late_fonts()
        tap("TestSans")
        assert "删除字体" in texts(), texts()
        back()
        assert FONT + b"st1.ttf" in m.files
        tap("TestSans")
        m.files[FONT + b"index.txt"] = catalog(b"Other")
        confirm()
        assert FONT + b"st1.ttf" in m.files and "Other" in texts(), texts()
        m.files[FONT + b"index.txt"] = catalog(b"TestSans")
        back()
        tap("更换字体")
        tap("TestSans")
        confirm()
        assert self.closed == self.opened and FONT + b"st1.ttf" not in m.files
        assert m.files[FONT + b"index.txt"] == b" " * 128 and m.files[PREF][5] == 0
        back()
        tap("更换图标")
        assert {"官方图标", "TestIcons"} <= texts(), texts()
        tap("TestIcons")
        settle()
        assert m.files[PREF][6] == 1, texts()
        self.foreground()
        tap("TestIcons")
        assert "删除图标包" in texts(), texts()
        confirm()
        assert (
            ICON + b"01/alarm.bin" not in m.files
            and ICON + b"01.remove" not in m.directories
        )
        assert self.artwork == [
            ICON + b"01/set_display.bin",
            b"/resource/app/settings/icon/display.bin",
        ], self.artwork
        self.word(0x2013EDE4, 0)
        assert m.files[PREF][6] == 0 and m.files[ICON + b"index.txt"] == b" " * 128
        back()
        assert "重启后设置" in texts(), texts()
        assert any(delay == 20 for cb, delay in m.timers.values())
        self.launcher()
        print(
            "ARM P67: combined theme routes, restart bits, family ownership, cancel, stale catalog, removal passed."
        )

    def stopped(self):
        self.m.tick(150)
        assert self.m.call(self.m.font_device[0], self.m.alloc(32)) == 0xffffffed
        assert self.restored
        assert not any(delay == 20 for cb, delay in self.m.timers.values())
        print("Theme provider stopped and playback timer released.")
