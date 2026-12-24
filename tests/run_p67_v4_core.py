"""Exercise the compiled P67 Core with stock application and launcher registration."""
import argparse
from pathlib import Path
import tomllib

from unicorn import UC_HOOK_CODE
from unicorn.arm_const import UC_ARM_REG_SP

from p67_v4_core import Core
from p67_v4_firmware import Firmware, FW
from run_p67_v4_registration import registry_model

NODE, POINTERS, LOOKUP = 0x20006000, 0x20006100, 0x20006200
MODEL, OBSERVER = 0x20006400, 0x20006600
REGISTRATION = b"/data/chaos/core-registration.state"
TRACE = b"/data/chaos/settings.trace"
SETTINGS = b"/data/chaos/settings.cfg"
LAUNCHER = b"/data/chaos/launcher.cfg"
CONSENT = b"/data/chaos/agreement.cfg"
STATE = b"/data/chaos/settings.state"
PAGES = {0: "main", 1: "settings", 2: "about", 3: "tools", 5: "connect",
         6: "connect_approval", 7: "cube_management", 8: "motion_gallery"}
CANDIDATES = (0xCD, 0xC8, 0xCE, 0xCF)


class Runtime(Firmware):
    def __init__(self, ap, core, occupied=()):
        super().__init__(ap)
        self.core = core
        core.attach(self)
        sentinel = self.word(self.symbols["theme_registry"])
        assert sentinel == 0x200EB1A0
        foreign = [0x20007000 + i * 0x100 for i in range(len(occupied))]
        nodes = [sentinel, *foreign, sentinel]
        self.put(sentinel, nodes[-2], nodes[1])
        for i, (key, ptr) in enumerate(zip(occupied, foreign, strict=True)):
            self.put(ptr, nodes[i], nodes[i + 2])
            self.put(ptr + 20, key)
            assert self.call("app_lookup", key) == ptr
        self.allocations, self.trace = registry_model(self, NODE, POINTERS, LOOKUP)
        self.launched, self.workers, self.history = [], [], []
        self.timers, self.files = {}, {}
        self.opens = []
        self.read_error = self.close_error = False
        self.pending = None
        self.no_timer = False
        self.next_timer = 0x20008000
        self.put(self.symbols["launcher_model_slot"], MODEL)
        self.put(self.symbols["nuttx_running_task"], 0x20009000)
        self.put(0x200EB21C, OBSERVER)
        self.put(OBSERVER + 4, self.symbols["app_lookup"])
        # Run the stock launcher wrapper and its ID lookup. Model rendering.
        self.model(0x0C6C65D4, lambda model, node, *_: self.launched.append((model, node)))
        for name, callback in (
            ("nuttx_open", self.open), ("nuttx_read", self.read_file),
            ("nuttx_write", self.write), ("nuttx_close", self.close),
            ("lv_timer_create", self.timer), ("lv_timer_del", self.delete),
            ("nuttx_task_spawn", self.spawn),
        ):
            self.model(self.symbols[name], callback)
        self.model(0x0CA66ED8, lambda pid, out, *_: self.put(out, 80))
        self.model(0x0CA67040, lambda *_: 1)

    def string(self, ptr):
        return self.read(ptr, 160).split(b"\0", 1)[0]

    def open(self, path, flags, mode, _):
        name = self.string(path)
        assert self.pending is None
        self.opens.append(name)
        if flags == 1:
            assert name in (b"/data/chaos/disable-touch-palm.cfg", SETTINGS, LAUNCHER, CONSENT), name
            if name not in self.files:
                return -2
            self.pending, self.offset = name, 0
            return 9
        assert name in (REGISTRATION, TRACE, STATE) and (flags, mode) == (0x26, 0o644), (name, flags, mode)
        self.files[name] = b""
        self.pending = name
        return 9

    def read_file(self, fd, out, count, _):
        assert fd == 9 and self.pending in (SETTINGS, LAUNCHER, CONSENT) and count
        if self.read_error and self.offset:
            return -5
        # A short read does not imply EOF.
        part = self.files[self.pending][self.offset:self.offset + 1]
        if part:
            self.cpu.mem_write(out, part)
            self.offset += 1
        return len(part)

    def write(self, fd, src, count, _):
        assert fd == 9 and self.pending is not None and count
        n = min(count, 7)
        self.files[self.pending] += self.read(src, n)
        return n

    def close(self, fd, *_):
        assert fd == 9 and self.pending is not None
        if self.pending == REGISTRATION:
            self.history.append(self.files[self.pending])
        error = self.pending == SETTINGS and self.close_error
        self.pending = None
        return -5 if error else 0

    def timer(self, callback, period, context, _):
        assert callback & 1 and callback in self.core.code
        if self.no_timer:
            return 0
        self.next_timer += 32
        self.timers[self.next_timer] = callback, period, context
        return self.next_timer

    def delete(self, timer, *_):
        del self.timers[timer]

    def tick(self, interval):
        (ptr, callback), = [(ptr, cb) for ptr, (cb, ms, _) in self.timers.items() if ms == interval]
        self.call(callback, ptr, limit=400000)

    def spawn(self, name, entry, actions, options):
        assert self.string(name) == b"chaos.cube" and entry & 1 and entry in self.core.code
        assert not actions and self.read(self.cpu.reg_read(UC_ARM_REG_SP), 8) == bytes(8)
        assert self.word(options + 20) == 8192 and self.word(options + 8) == 1
        self.workers.append(entry)
        return 42

    def boot(self):
        self.call(self.core.init)
        assert self.history[-1] == b"waiting_ui\n"
        assert not self.launched and not self.workers and not self.allocations
        assert len(self.timers) == 1 and next(iter(self.timers.values()))[1:] == (50, 0)
        (timer, (callback, _, _)), = self.timers.items()
        before = self.history.copy()
        self.call(self.core.init)
        self.call(callback, 0)
        self.call(callback, timer + 4)
        assert self.history == before and list(self.timers) == [timer]
        self.tick(50)
        self.call(callback, timer)  # late delivery after the UI owner deleted it
        return self.history[-1]

    def check(self, identifier):
        assert self.boot() == b"registered\n"
        before = self.history.copy()
        self.call(self.core.init)
        assert self.history == before
        assert self.call("app_lookup", identifier) == NODE
        assert self.launched == [(MODEL + 0x70, NODE)]
        assert self.allocations == [84, 40] and len(self.workers) == 1
        assert sorted(ms for _, ms, _ in self.timers.values()) == [150, 400]
        assert self.string(self.word(NODE + 12)) == b"chaos"
        assert self.string(self.word(NODE + 16)) == b"/data/chaos/assets/test/chaos_icon.bin"
        assert self.string(self.call(self.word(NODE + 36), NODE)) == b"Chaos"
        assert self.word(NODE + 60) == POINTERS and self.word(POINTERS) == len(PAGES)
        assert self.word(POINTERS + 4) == LOOKUP
        assert self.trace[-1] == (28, self.word(NODE + 12))
        for i, (page_id, label) in enumerate(PAGES.items()):
            page = self.word(POINTERS + 8 + 4 * i)
            assert page and page % 8 == 0 and self.call(0x0C8A38C0, identifier, page_id) == page
            assert self.word(page + 20) == (identifier << 16) | page_id
            assert self.string(self.word(page + 16)) == ("chaos_" + label).encode()
            assert self.trace[i] == (LOOKUP, self.word(page + 16), page)
            assert self.read(page + 45, 3) == bytes([4, 4, 2])
            assert self.word(page + 88) == self.word(page + 100) == 0
            for offset in (84, 92, 104, 108, 112):
                cb = self.word(page + offset)
                assert cb & 1 and cb in self.core.code
        for missing in (4, 9, 65535):
            assert self.call(0x0C8A38C0, identifier, missing) == 0
        self.tick(400)  # no settings preference -> release the timer
        assert self.files[TRACE] == b"01 config-read\n"
        assert [ms for _, ms, _ in self.timers.values()] == [150]


def check_settings(ap, core):
    for config, read_error, close_error in (
        (b"", False, False), (b"\0", False, False), (b"\2", False, False),
        (b"\1x", False, False), (b"\1", True, False), (b"\1", False, True),
    ):
        m = Runtime(ap, core)
        m.files[SETTINGS] = config
        m.read_error, m.close_error = read_error, close_error
        assert m.boot() == b"registered\n"
        m.tick(400)
        assert m.pending is None and m.opens.count(SETTINGS) == 1 and STATE not in m.files
        assert [ms for _, ms, _ in m.timers.values()] == [150], (config, read_error, close_error)

    m = Runtime(ap, core)
    m.files[SETTINGS] = b"\1"
    assert m.boot() == b"registered\n"
    (owner, callback), = [(ptr, cb) for ptr, (cb, ms, _) in m.timers.items() if ms == 400]
    m.call(callback, 0)
    m.call(callback, owner + 4)
    assert TRACE not in m.files and SETTINGS not in m.opens
    m.tick(400)
    assert STATE not in m.files and m.pending is None
    abi = tomllib.loads((FW / "abi/settings.toml").read_text())
    ctx, flags = 0x2000A000, 0x2000A100
    refreshed = []
    m.model(0x0C901054, lambda *_: flags)
    m.model(m.symbols["settings_list_refresh"], lambda view, *_: refreshed.append(view))
    slot = m.symbols["settings_context"]
    for view in (0x2000B000, 0x2000C000):
        m.put(slot, ctx)
        m.put(ctx, view, 0)
        m.tick(400)
        assert m.files[STATE] == b"\2"
        start = view + abi["live_vtable_offset"]
        m.put(view, m.symbols["settings_list_class"])
        m.put(start, *abi["original_vtable"])
        m.put(ctx + 4, view)
        m.tick(400)
        m.tick(400)
        assert m.files[STATE] == b"\0" and refreshed.count(view) == 1
        assert m.call(m.word(start + 20), view, 0) == 10
        m.put(slot, 0)
        m.tick(400)
    assert m.opens.count(SETTINGS) == 1 and m.opens.count(STATE) == 4
    assert refreshed == [0x2000B000, 0x2000C000]
    m.put(slot, ctx)
    m.put(start, 1)
    m.tick(400)
    assert m.files[STATE] == b"\1" and m.word(start) == 1 and len(refreshed) == 2
    assert [ms for _, ms, _ in m.timers.values()] == [150]
    m.put(start, *abi["original_vtable"])
    m.call(callback, owner)
    assert len(refreshed) == 2 and m.files[STATE] == b"\1" and m.opens.count(STATE) == 5


def partial_registration(ap, core, address, value):
    m = Runtime(ap, core)
    # Change the simulated registry between app_install and the acknowledgement.
    # A non-null record alone cannot attest that it retained this Core's pages.
    def change(cpu, pc, size, data):
        if m.trace and m.trace[-1][0] == 28:
            m.put(address, value)

    lookup = m.symbols["app_lookup"] & ~1
    m.cpu.hook_add(UC_HOOK_CODE, change, begin=lookup, end=lookup)
    assert m.boot() == b"page_rejected\n", (hex(address), m.history)
    assert m.allocations == [84, 40] and not (m.timers or m.launched or m.workers)
    m.call(core.init)
    assert not m.timers and m.history[-1] == b"page_rejected\n"


def verify(ap):
    core = Core(ap)
    m = Runtime(ap, core)
    for field in ("version", "build"):
        address = m.profile["boot_identity"][field + "_address"]
        for p in (address, address + len(m.profile["firmware_" + field])):
            original = m.read(p, 1)
            m.cpu.mem_write(p, b"?")
            m.call(core.init)
            assert not m.timers and not m.history and not m.workers and not m.launched
            m.cpu.mem_write(p, original)
    m.no_timer = True
    m.call(core.init)
    assert m.history == [b"waiting_ui\n", b"timer_unavailable\n"] and not m.timers
    m.no_timer = False
    m.check(CANDIDATES[0])
    for i in range(1, len(CANDIDATES)):
        Runtime(ap, core, CANDIDATES[:i]).check(CANDIDATES[i])
    m = Runtime(ap, core, CANDIDATES)
    assert m.boot() == b"app_ids_occupied\n"
    assert not (m.allocations or m.timers or m.launched or m.workers)
    sentinel = m.word(m.symbols["theme_registry"])
    m.put(sentinel, sentinel, sentinel)
    m.check(CANDIDATES[0])
    m = Runtime(ap, core)
    m.model(m.symbols["app_install"], lambda *_: 0)
    assert m.boot() == b"registration_rejected\n"
    assert not (m.allocations or m.timers or m.launched or m.workers)
    for field, value in ((NODE + 12, 0), (NODE + 16, 0), (NODE + 36, 0), (NODE + 60, 0),
                         (NODE + 60, 0x201FEFFC), (NODE + 60, POINTERS + 2), (NODE + 76, 1),
                         (POINTERS, 7), (POINTERS + 4, 0), (POINTERS + 8, 0), (POINTERS + 36, NODE)):
        partial_registration(ap, core, field, value)
    check_settings(ap, core)
    print("P67 v4 settings: exact switch, short reads, errors, rebuilt lists and state transitions passed")
    print("P67 v4 compiled Core: identity, UI owner, 4 registry slots, 8 sparse pages, launcher and Cube worker passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
