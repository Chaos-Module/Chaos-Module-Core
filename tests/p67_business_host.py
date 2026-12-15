"""Read-only Cube SDK model for the isolated ARM business test.

The firmware adapters are tested separately. Only the callbacks required by
these views are modeled. Unknown services and unexpected writes fail the test.
"""
from unicorn.arm_const import UC_ARM_REG_SP

HOST, UI, PARENT, OUTPUT = 0x20010000, 0x20010200, 0x20010400, 0x20010600
CALLBACKS = 0x20011000
HOST_API = """
open_page redraw register_resource_sampler register_home_cards get_touch_palm set_touch_palm
get_brightness set_brightness get_auto_brightness set_auto_brightness get_screen_timeout_ms
register_input_provider request_input read_input edit_input finish_input input_session
request_numeric input_kind set_screen_timeout_ms get_datetime set_date set_time
get_screen_flip set_screen_flip read_config write_config set_system_about request_text
terminal_start terminal_write terminal_read terminal_close request_styled_input idle_backoff
local_name rename_local motion overlay shortcut media media_state transitions launcher
register_encoder slots background read_legacy dock grid legacy_slot scene fan media_defaults
scene_split theme health health_record
""".split()
UI_API = """
row read_directory read_preview read_at show_image confirm_delete remove_file navigate
configure_page keyboard chinese_keyboard input_preview text_panel action_pair identify_list
list_navigation candidate_page preference list_window
""".split()
assert 4 * (len(HOST_API) + 3) == 244 and 4 * (len(UI_API) + 4) == 92
FILE_SAMPLE = "P67 文件\r\n".encode()
THEMES = {1: b"TestFont", 2: b"TestIcons"}
# For each child, dispatch the action actually advertised by its parent.
ROUTES = {
    "file_management": {1: (0, 16), 2: (1, 6), 3: (1, 8), 4: (1, 7), 5: (1, 9)},
    "screen_capture": {1: (0, 5), 2: (0, 6), 3: (0, 3), 4: (0, 4), 5: (4, 20), 6: (5, 12)},
    "system_appearance": {**{p: (0, p) for p in range(1, 9)}, 9: (7, 11), 10: (8, 11)},
}


class BusinessHost:
    def __init__(self, m):
        self.m = m
        self.addresses = {}
        names = HOST_API + UI_API + ["sample"]
        for i, name in enumerate(names):
            addr = CALLBACKS + i * 4
            self.addresses[name] = addr | 1
            m.model(addr, lambda a, b, c, d, name=name: self.service(name, a, b, c, d))

    def string(self, p, cap=256):
        raw = self.m.read(p, cap)
        assert b"\0" in raw, (self.identifier, self.page, hex(p))
        return raw.partition(b"\0")[0].decode("utf-8")

    def extra(self, n=0):
        return self.m.word(self.m.cpu.reg_read(UC_ARM_REG_SP) + 4 * n)

    def callback(self, ptr):
        assert ptr & 1 and (ptr & ~1) in self.text, (self.identifier, hex(ptr))
        return ptr

    def service(self, name, owner, a, b, c):
        m = self.m
        if name == "sample":
            assert self.identifier == "resource_monitor" and self.phase == "refresh"
            data = {1: b"67.5%\n", 2: b"Umem: 16384 2048 14336 1024 2 1\n",
                    3: b"littlefs 128M 48M 80M /data\n"}[owner]
            assert len(data) < b
            m.cpu.mem_write(a, data)
            return len(data)
        assert owner == (PARENT if name == "row" else self.owner), (self.identifier, name, owner)
        self.calls.add(name)
        if name in UI_API:
            assert self.phase == "render"
        if name == "open_page":
            assert self.phase == "event" and self.opened is None
            self.opened = a
            return 0
        if name == "row":
            label = self.string(a, 1025)
            text = self.string(b, 1025) if b else None
            self.draw.append((label, text, c, self.extra()))
            return len(self.draw)
        if name == "preference":
            self.draw.append((self.string(a), self.string(b), self.string(c), self.extra(1)))
            assert self.extra(2) in (0, 1)
            return 0
        if name == "action_pair":
            self.draw.append((self.string(a), b, self.string(c), self.extra()))
            return 0
        if name == "text_panel":
            assert b <= 1024 and 60 <= c <= 480
            self.draw.append(m.read(a, b).decode())
            return 0
        if name in ("read_config", "read_legacy", "legacy_slot"):
            return -2
        if name == "get_datetime":
            m.put(a, 2026, 12, 15, 19, 30, 0)
            return 0
        if name == "local_name":
            assert b >= 64
            m.cpu.mem_write(a, b"P67\0")
            return 3
        if name == "register_input_provider":
            assert self.identifier == "keyboard" and self.phase == "activate" and a == 1
            return 0
        if name == "read_input":
            if self.identifier != "keyboard" or self.page != 1:
                return -2
            assert b > 3
            m.cpu.mem_write(a, b"abc\0")
            m.put(c, 1)
            return 3
        if name == "input_preview":
            self.draw.append((self.string(a), self.string(b) if b else None))
            return 0
        if name == "candidate_page":
            assert self.identifier == "keyboard" and m.word(a + 4) <= 12
            return 0
        if name == "register_home_cards":
            assert self.identifier == "resource_monitor" and b == 3 and self.phase == "activate"
            assert not self.cards
            for i in range(b):
                card = a + i * 80
                assert m.word(card) == 80 and m.word(card + 4) == i + 1
                assert m.word(card + 72) == int(i != 0)
                self.cards.append((self.string(card + 8, 64), self.callback(m.word(card + 76))))
            return 0
        if name == "register_encoder":
            assert self.identifier == "screen_capture"
            assert (self.phase == "activate" and a & 1) or (self.phase == "deactivate" and not a)
            self.encoder = self.callback(a) if a else 0
            return 0
        if name == "theme":
            assert self.identifier == "system_appearance"
            if a == 0:
                assert self.phase == "render" and self.page == b + 6 and not c
                entries = self.extra()
                m.cpu.mem_write(entries, THEMES[b].ljust(104, b"\0"))
                m.put(entries + 104, 1, 0, 0)
            elif a == 5:
                assert self.phase == "render" and self.page == b + 8 and c == 1
                assert self.string(self.extra(), 13) == THEMES[b].decode()
                self.draw.append(("prompt", b, c))
            elif a == 13:
                assert self.phase == "activate" and b == 3 and c == 11 and not self.catalogs
                self.catalogs.add(b)
            elif a == 14:
                assert self.phase == "deactivate"
                self.catalogs.remove(b)
            else:
                assert a in (3, 7, 9, 11), (self.phase, a, b, c)
            return 0
        if name == "health":
            assert self.identifier == "health_data_edit" and b == 20261215 and c == 0
            return {1: 3456, 2: 28800}[a]
        if name == "read_directory":
            assert self.identifier in ("screen_capture", "file_management")
            path = m.read(a, b) if b else b""
            assert not c and self.extra(1) == 9
            if self.identifier == "file_management":
                assert path == b""
                names = [b"sample.png"]
            else:
                names = {b"offlinelog": [b"movie.gif", b"system.log"],
                         b"chaos/media": [b"ignored.png.part", b"image.png"]}[path]
            for i, filename in enumerate(names):
                m.cpu.mem_write(self.extra() + 98 * i, b"\x02" + filename.ljust(97, b"\0"))
            return len(names)
        if name == "read_at":
            assert self.identifier == "file_management" and m.read(a, b) == b"sample.png"
            assert not c and self.extra(1) == {2: 264, 4: 33}[self.page]
            m.cpu.mem_write(self.extra(), FILE_SAMPLE)
            return len(FILE_SAMPLE)
        if name in ("show_image", "confirm_delete"):
            path, action = {"file_management": (b"sample.png", 10),
                            "screen_capture": (b"chaos/media/image.png", 13)}[self.identifier]
            assert m.read(a, b) == path
            if name == "confirm_delete":
                assert c == action
            self.draw.append((name, path))
            return 0
        values = {"get_brightness": 600, "get_auto_brightness": 1, "get_screen_timeout_ms": 10000,
                  "input_session": 1, "get_touch_palm": 0, "get_screen_flip": 0, "input_kind": 0,
                  "terminal_read": 0, "terminal_close": 0, "media_state": 0, "media_defaults": 0,
                  "grid": 0, "scene_split": 0, "launcher": 0, "configure_page": 0,
                  "list_window": 0, "identify_list": 0, "list_navigation": 0}
        assert name in values, (self.identifier, self.phase, self.page, name, a, b, c)
        return values[name]

    def refresh_cards(self):
        self.phase = "refresh"
        readings = []
        for index, (title, refresh) in enumerate(self.cards):
            assert refresh & 1
            assert self.m.call(refresh, index + 1, self.addresses["sample"], OUTPUT, limit=50000) == 0
            readings.append((title, self.string(OUTPUT, 64), self.m.word(OUTPUT + 64)))
        assert readings == [("CPU占用", "67.5%", 0xffffffff), ("内存占用", "2K/16K", 12),
                            ("存储占用", "48.0M/128.0M", 37)]
        return readings

    def exercise(self, identifier, desc, count, text):
        self.identifier = identifier
        self.text = text
        m = self.m
        activate, deactivate, title, render, event = [m.word(desc + i) for i in range(20, 40, 4)]
        results = []
        for cycle in range(2):
            self.calls = set()
            self.owner, self.page = 41 + cycle, 0
            self.cards, self.encoder, self.catalogs = [], 0, set()
            host = [self.addresses[k] if not k.startswith("register_resource") and
                    (k != "register_home_cards" or identifier == "resource_monitor") else 0 for k in HOST_API]
            m.put(HOST, 244, 1, self.owner, *host)
            m.put(UI, 92, 1, self.owner, PARENT, *(self.addresses[k] for k in UI_API))
            self.phase = "activate"
            assert m.call(activate, HOST, limit=500000) == 0, identifier
            if identifier == "screen_capture":
                assert self.encoder
            if identifier == "keyboard":
                assert "register_input_provider" in self.calls
            titles = [self.string(m.call(title, p), 64) for p in range(count)]
            assert all(titles), (identifier, titles)
            routes = ROUTES.get(identifier, {})
            rows = {}
            for page in range(count):
                if page in routes:
                    source, action = routes[page]
                    assert any(len(r) == 4 and r[2] == action for r in rows[source]), (identifier, page)
                    self.phase, self.page, self.opened = "event", source, None
                    assert m.call(event, source, action, limit=500000) == 0
                    assert self.opened == page, (identifier, source, action, self.opened)
                self.phase, self.page, self.draw = "render", page, []
                rc = m.call(render, page, UI, limit=500000)
                assert not rc and self.draw, (identifier, page, rc, self.calls)
                rows[page] = self.draw
            if identifier == "file_management":
                assert rows[2][0][0] == "P67 文件\n" and rows[4][0][0].startswith("00000000\n50 36 37 20")
                assert rows[3] == [("show_image", b"sample.png")]
                assert rows[5] == [("confirm_delete", b"sample.png")]
            if identifier == "screen_capture":
                assert [r[0] for r in rows[3]] == ["movie.gif", "刷新"]
                assert [r[0] for r in rows[4]] == ["image.png", "刷新"]
                assert ("show_image", b"chaos/media/image.png") in rows[5]
                assert rows[6] == [("confirm_delete", b"chaos/media/image.png")]
            if identifier == "system_appearance":
                assert rows[9] == [("prompt", 1, 1)] and rows[10] == [("prompt", 2, 1)]
            cards = self.refresh_cards() if identifier == "resource_monitor" else []
            self.phase = "deactivate"
            assert m.call(deactivate, limit=500000) == 0 and not self.encoder and not self.catalogs, identifier
            results.append((titles, rows, cards, self.calls))
        assert results[0] == results[1], identifier
        return dict(cycles=len(results), titles=titles, rendered=list(rows), navigation_events=len(routes),
                    controls=sum(map(len, rows.values())), readouts=len(cards), services=sorted(self.calls))
