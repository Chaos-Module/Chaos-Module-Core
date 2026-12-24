"""Dispatch the production Core's UI callbacks on the stock P67 v4 page records."""
import argparse
import hashlib
from pathlib import Path

from unicorn.arm_const import UC_ARM_REG_R4, UC_ARM_REG_R5

from p67_v4_core import Core
from run_p67_v4_core import CANDIDATES, CONSENT, PAGES, Runtime


class Screen(Runtime):
    """Use stock LVGL constructors, geometry, flags, subscriptions and event codes.

    The display, allocation, drawing, property service and clock are modeled.
    Every GUI write requires a live object from the current tree.
    """

    def __init__(self, ap, core):
        super().__init__(ap, core)
        self.files[CONSENT] = hashlib.sha256(
            (Path(__file__).resolve().parents[1] / "core/src/agreement.txt").read_bytes()
        ).digest()
        self.check(CANDIDATES[0])
        self.nodes = {}
        self.next_object = 0x20030000
        self.next_listener = 0x20010000
        self.now = 86400000
        self.external = []
        self.text_updates = []
        self.classes = {0x2CDFAEC0: "content", 0x2CD87834: "label", 0x2CD86EF0: "bar",
                        0x2CD80EB0: "object", self.symbols["home_img_class"]: "image"}
        self.model(0x1C029684, self.allocate)
        self.model(0x1C029778, self.initialize)
        self.model(0x1C02F6DC, self.remove)
        self.model(0x0C597748, self.remove)
        self.model(0x1C02B968, self.invalidate)
        self.model(0x002C3A60, lambda *_: 0)  # No matching local style before setting.
        self.model(0x002C9638, self.listen)
        self.model(0x002C9470, self.append)
        self.model(0x1C05E258, lambda *_: 0)  # No pending bar animation.
        self.cpu.mem_write(0x20119C01, b"\1")
        for leaf in (0x0C597018, 0x0C596930):
            self.model(leaf, self.invalidate)
        for name, callback in (
            ("lvx_label_set_text", self.label), ("lv_image_set_src", self.image),
            ("home_style_set", self.style), ("nuttx_clock_gettime", self.time),
            ("property_get", self.property_get),
            ("activity_page_goto", lambda key, *_: self.external.append(key)),
            ("activity_page_back", lambda *_: self.external.append("back")),
        ):
            self.model(self.symbols[name], callback)

    def open(self, path, flags, mode, arg):
        if self.string(path) == b"/data/chaos/cards.v1":
            assert (flags, mode) == (0x1001, 0)
            return -2  # Fresh card layout.
        return super().open(path, flags, mode, arg)

    def allocate(self, cls, parent, *_):
        kind = self.classes[cls] if cls else "root"
        assert parent in self.nodes if cls else parent == 0
        obj = self.next_object
        self.next_object += 0x200
        assert self.next_object < 0x200C0000
        self.nodes[obj] = dict(kind=kind, parent=parent, style={}, text="", events=[], ready=not cls)
        self.put(obj, cls, parent, obj + 0x100)
        self.put(obj + 0x110, 1)  # Initialized event vector.
        return obj

    def initialize(self, obj, *_):
        assert not self.nodes[obj]["ready"]
        self.nodes[obj]["ready"] = True

    def remove(self, obj, *_):
        for child in [p for p, node in self.nodes.items() if node["parent"] == obj]:
            self.remove(child)
        assert self.nodes.pop(obj)["ready"]

    def invalidate(self, obj, *_):
        assert self.nodes[obj]["ready"]

    def listen(self, size, *_):
        assert size == 12
        ptr = self.next_listener
        self.next_listener += size
        assert self.next_listener <= 0x20030000
        return ptr

    def append(self, head, entry, *_):
        obj = head - 0x10C
        listener = self.word(entry)
        cb, data, code = (self.word(listener + i) for i in (0, 4, 8))
        assert cb in self.core.code and cb & 1
        self.nodes[obj]["events"].append((code, cb, data))

    def style(self, obj, key, value, selector):
        self.nodes[obj]["style"][key, selector] = value

    def label(self, obj, text, *_):
        assert self.nodes[obj]["kind"] == "label"
        value = self.read(text, 1024).split(b"\0", 1)[0].decode()
        self.nodes[obj]["text"] = value
        self.text_updates.append((obj, value))

    def image(self, obj, src, *_):
        assert self.nodes[obj]["kind"] == "image"
        path = self.string(src)
        assert path.startswith(b"/data/chaos/assets/test/") and path.endswith(b".bin"), path
        self.nodes[obj]["image"] = path.rsplit(b"/", 1)[1]

    def time(self, clock, out, *_):
        assert clock in (1, 2)
        self.put(out, self.now // 1000, 0, self.now % 1000 * 1000000)

    def property_get(self, key, out, default, _):
        values = {b"ro.product.model": b"", b"ro.build.version": self.profile["firmware_version"].encode(),
                  b"ro.build.id": self.profile["firmware_build"].encode()}
        value = values[self.string(key)]
        assert not self.string(default)
        self.cpu.mem_write(out, value + b"\0")
        return len(value)

    def dispatch(self, start, end):
        self.cpu.reg_write(UC_ARM_REG_R4, self.page)
        self.cpu.reg_write(UC_ARM_REG_R5, self.page)
        self.call(start, end=end, limit=3000000)

    def enter(self, page_id):
        assert not self.nodes
        self.page = self.call(0x0C8A38C0, CANDIDATES[0], page_id)
        self.root = self.allocate(0, 0)
        self.put(self.page + 56, self.root)
        self.dispatch(0x0C869DB6, 0x0C869DC2)
        self.dispatch(0x0C8696E6, 0x0C8696F4)
        self.resume()

    def resume(self):
        self.dispatch(0x0C86976A, 0x0C869782)
        self.dispatch(0x0C869F1C, 0x0C869F36)

    def pause(self):
        self.dispatch(0x0C86A91C, 0x0C86A934)
        self.dispatch(0x0C8697CA, 0x0C8697E2)

    def destroy(self):
        self.dispatch(0x0C869968, 0x0C869990)
        assert self.word(self.page + 56) == 0 and not self.nodes
        assert self.periods() == [150]

    def periods(self):
        return sorted(ms for _, ms, _ in self.timers.values())

    def visible(self, obj):
        while obj:
            if self.word(obj + 0x2C) & 1:
                return False
            obj = self.nodes[obj]["parent"]
        return True

    def texts(self):
        return {n["text"] for obj, n in self.nodes.items() if n["text"] and self.visible(obj)}

    def click(self, action, code=7):
        # Header hit labels are empty. Other controls own a text descendant.
        owners = set()
        for obj, node in self.nodes.items():
            if not self.visible(obj) or node["kind"] != "label":
                continue
            if isinstance(action, int):
                if node["text"] or node["style"].get((8, 0)) != action:
                    continue
            elif node["text"] != action:
                continue
            while obj:
                callbacks = [cb for event, cb, data in self.nodes[obj]["events"] if event == 7 and not data]
                if callbacks:
                    callback, = callbacks
                    owners.add((obj, callback))
                    break
                obj = self.nodes[obj]["parent"]
        assert len(owners) == 1, (action, self.texts(), owners)
        obj, callback = owners.pop()
        assert self.word(obj + 0x2C) & 2
        event = 0x2000C000
        self.put(event, obj, obj, code, 0, 0, 0, 0)
        self.call(callback, event, limit=2000000)

    def frame(self):
        self.now += 16
        for ptr, (cb, period, _) in list(self.timers.items()):
            if period == 16 and ptr in self.timers:
                self.call(cb, ptr, limit=3000000)

    def settle(self, destination):
        for _ in range(100):
            if 16 not in self.periods():
                break
            self.frame()
        assert self.periods() == [150, 250 if destination in (5, 6, 7) else 1000]
        assert EXPECTED[destination] <= self.texts(), (destination, self.texts())
        active = [obj for obj, n in self.nodes.items() if n["parent"] == self.root and self.visible(obj)]
        assert len(active) == 1 and self.nodes[active[0]]["style"].get((8, 0)) == 0
        assert not self.external


EXPECTED = {
    0: {"工具", "更多"},
    1: {"ChaosConnect", "模块管理", "关于", "动效预览", "用户协议"},
    2: {"Chaos Core", "运行设备", "固件版本", "4.103.053", "Xiaomi Smart Band\n10 Pro"},
    3: {"工具", "编辑", "暂无已启用功能"},
    5: {"Connect", "未连接", "App 权限"},
    6: {"App 权限", "暂无连接请求"},
    7: {"模块管理", "暂无可管理模块"},
    8: {"动效预览", "开关", "选项一", "选项二", "进度", "减少动态效果"},
}


def lifecycle(m):
    assert EXPECTED.keys() == PAGES.keys()
    for cycle in range(2):
        for page, expected in EXPECTED.items():
            m.now = 86400000
            m.enter(page)
            interval = 250 if page in (5, 6, 7) else 1000
            assert m.periods() == [150, interval]
            assert expected | {"08:00"} <= m.texts(), (page, m.texts())
            assert all(n["ready"] for n in m.nodes.values())
            assert any({14, 39} <= {e[0] for e in n["events"]} for n in m.nodes.values()), page
            if page == 0:
                assert {n["image"] for n in m.nodes.values() if "image" in n} == {
                    b"home_header.bin", b"scrolling_header.bin"}
            before, timers = set(m.nodes), m.timers.copy()
            m.resume()
            assert set(m.nodes) == before and m.timers == timers
            (timer, callback), = [(p, cb) for p, (cb, ms, _) in timers.items() if ms == interval]
            m.now += 60000
            m.tick(interval)
            assert "08:01" in m.texts() and "08:00" not in m.texts(), (page, m.texts())
            m.pause()
            assert m.periods() == [150]
            count = len(m.text_updates)
            m.call(callback, timer)
            assert len(m.text_updates) == count
            m.resume()
            assert set(m.nodes) == before and m.periods() == [150, interval]
            assert timer not in m.timers
            count = len(m.text_updates)
            m.call(callback, timer)
            m.call(callback, 0)
            assert len(m.text_updates) == count, page
            if cycle == 0:
                m.pause()
            m.destroy()
            m.call(m.word(m.page + 92), m.page)
            assert not m.nodes and m.periods() == [150] and not m.external

    # First paint must not depend on successfully obtaining a clock timer.
    m.no_timer = True
    m.enter(0)
    assert EXPECTED[0] | {"08:01"} <= m.texts() and m.periods() == [150]
    before = set(m.nodes)
    m.no_timer = False
    m.resume()
    assert set(m.nodes) == before and m.periods() == [150, 1000]
    m.destroy()


def navigation(m):
    back, settings = 6, 258
    m.enter(0)
    home = set(m.nodes)
    for code in (1, 4, 8, 14, 39):
        m.click(settings, code)
        assert m.periods() == [150, 1000] and set(m.nodes) == home
    m.click("更多")
    m.click(back)  # A quick return before dispatch cancels the pending push.
    assert m.periods() == [150, 1000] and set(m.nodes) == home
    for action, dest in (("更多", 3), (back, 0), (settings, 1), ("关于", 2), (back, 1),
                         ("模块管理", 7), (back, 1), ("ChaosConnect", 5), ("App 权限", 6),
                         (back, 5), (back, 1), ("动效预览", 8), (back, 1), (back, 0)):
        m.click(action)
        assert m.periods().count(16) == 1
        m.settle(dest)
    assert set(m.nodes) == home
    m.click(settings)
    m.frame()
    assert 16 in m.periods()
    m.pause()  # The system can suspend the activity during a transition.
    assert m.periods() == [150]
    m.resume()
    m.settle(1)
    m.click("关于")
    m.frame()
    m.destroy()  # No frame or label may outlive the root.
    m.enter(0)
    m.click(back)
    assert m.external == ["back"]
    m.destroy()


def verify(ap):
    core = Core(ap)
    lifecycle(Screen(ap, core))
    print("P67 v4 compiled Core: stock dispatch, 8 UI trees, clock updates, pause, resume and 2 teardown cycles passed")
    navigation(Screen(ap, core))
    print("P67 v4 compiled Core: 14 internal routes, cancelled push, suspended transition and root exit passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
