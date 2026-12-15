"""Run the original About page with modeled LVGL, translation and device data."""
import argparse
from pathlib import Path

from unicorn.arm_const import UC_ARM_REG_SP
from p67_v4_firmware import Firmware


class About:
    # Object slots in construction order. Display order differs.
    BASE, CONTEXT = 0x2010CAFC, 0x2010CB38
    TITLES = (8, 0x10, 0x20, 0x28, 0x18, 0x30)
    FIELDS = (0x0C, 0x14, 0x24, 0x2C)
    ROOT, CONTENT, HEADER, FOOTER = 0x20006000, 0x20006100, 0x20006200, 0x20006300
    CTX, VM, HANDLE, DATA = 0x20007000, 0x20007100, 0x20007200, 0x20007300

    def __init__(self, m):
        self.m = m
        self.page = m.symbols["native_about_descriptor"]
        self.create, self.signal, self.destroy = (m.word(self.page + n) for n in (84, 60, 112))
        assert self.string(m.word(self.page + 16)) == "about"
        assert m.word(self.page + 20) == 0x160025 == 0x160000 | m.symbols["native_about_page_id"]
        assert self.create == m.symbols["native_about_create"]
        assert self.signal == m.symbols["native_about_signal"]
        assert self.destroy == 0x0C73A3F9
        for name, offset in zip(("name", "model", "system", "version"), self.FIELDS, strict=True):
            assert m.symbols[f"native_about_{name}_slot"] == self.BASE + offset
        m.put(self.page + 56, self.ROOT)
        m.put(self.VM + 16, 0x20007901)
        m.put(self.HANDLE, 0x1234)
        for offset, value in ((0, "serial"), (0x20, "mac"), (0x60, "4.103.053"),
                              (0x80, "HyperOS"), (0xE0, "model"), (0x100, "0")):
            m.cpu.mem_write(self.DATA + offset, value.encode() + b"\0")
        self.pid = 0
        self.available = True
        self.labels, self.text, self.sizes, self.aligns = [], {}, {}, []
        self.events, self.freed, self.updates, self.flags = [], [], [], []
        # The AP populates its real object slots and callback table
        # against modeled allocation, view-model data and LVGL constructors.
        m.model(0x0C596910, lambda n, *_: self.CTX if n == 36 and self.available else 0)
        m.model(0x0C733364, lambda *_: self.VM)
        m.model(0x20007900, lambda vm, a, root, b: self.HANDLE if
                (vm, a, root, b) == (self.VM, 0, self.ROOT, 0) else 0)
        m.model(0x0C595DB0, lambda h, *_: self.DATA if h == 0x1234 else 0)
        m.model(0x0CA41974, lambda key, *_: key)
        m.model(0x0CA48520, lambda v, null, base, _: self.pid if
                (v, null, base) == (self.DATA + 0x100, 0, 10) else -1)
        m.model(0x0C89E6C8, lambda parent, *_: self.CONTENT if parent == self.ROOT else 0)
        m.model(0x0C89E6E4, lambda view, *_: self.HEADER if view == self.CONTENT else 0)
        m.model(0x0C597170, self.label)
        m.model(0x0C889960, lambda parent, *_: self.FOOTER if parent == self.CONTENT else 0)
        m.model(0x0C596100, lambda *_: 336)
        m.model(0x0C596248, lambda p, w, h, _: self.sizes.update({p: (w, h)}))
        for address in (0x0C5F97EC, 0x0C595C20):
            m.model(address, lambda p, s, *_: self.text.update({p: self.string(s)}))
        m.model(m.symbols["native_about_align_to"], self.align)
        m.model(0x0C596CF0, lambda p, flag, *_: self.flags.append((p, flag)))
        m.model(0x0C595E50, lambda *a: self.events.append(a))
        m.model(0x0C8899D8, lambda p, *_: self.updates.append(p))
        for address in (0x0CA4EF40, 0x0C5960A0, 0x0C596FC0, 0x0C5969C0, 0x0C909348,
                        0x0C596DD0, 0x0C5F9860, 0x0C596930, 0x0C5975C0, 0x0C595BC8,
                        0x0C596568, 0x0C595D88, 0x0C89E70C, 0x0C909364, 0x0C597290, 0x0C5966A0):
            m.model(address, lambda *_: None)
        for address in (0x0C733388, 0x0C596B38):
            m.model(address, lambda p, *_: self.freed.append(p))

    def string(self, address):
        return self.m.read(address, 128).split(b"\0", 1)[0].decode()

    def label(self, parent, *_):
        assert parent == self.CONTENT
        self.labels.append(0x20010000 + len(self.labels) * 0x100)
        return self.labels[-1]

    def align(self, obj, anchor, kind, x):
        gap = self.m.word(self.m.cpu.reg_read(UC_ARM_REG_SP))
        self.aligns.append((obj, anchor, kind, x, gap))

    def obj(self, offset):
        return self.m.word(self.BASE + offset)

    def flow(self):
        order = [o for t in self.TITLES for o in (t, t + 4)] + [0x38]
        return [(self.obj(n), self.obj(p), 14, 0, 20 if n in (*self.TITLES, 0x38) else 0)
                for p, n in zip(order, order[1:])]

    def assert_population(self, device):
        expected = {"device_name.common": device, "device_type.common": "model",
                    "os_ver.common": "HyperOS", "fw_ver.common": "4.103.053",
                    "mac.common": "mac", "sn.common": "serial"}
        assert self.text[self.HEADER] == "about.settings"
        for t, (title, value) in zip(self.TITLES, expected.items(), strict=True):
            assert self.text[self.obj(t)] == title and self.text[self.obj(t+4)] == value
        assert self.aligns == self.flow()
        assert self.flags[-1] == (self.obj(0x24), 2)
        assert self.events[-1] == (self.obj(0x24), 0x0C73A4C9, 4, 0)
        assert self.updates[-1] == self.FOOTER


def verify(ap):
    m = Firmware(ap)
    ui = About(m)
    ui.available = False
    m.call(ui.create, ui.page, ui.ROOT, 0)
    assert m.word(ui.CONTEXT) == 0 and not ui.labels
    ui.available = True
    m.call(ui.create, ui.page, ui.ROOT, 0)
    assert m.word(ui.CONTEXT) == ui.CTX and ui.obj(0x38) == ui.FOOTER
    assert ui.labels == [ui.obj(i) for i in range(8, 0x38, 4)]
    assert {ui.sizes[p] for p in ui.labels} == {(304, 0x200007D1)}
    ui.assert_population("device_cn.settings")
    ui.aligns.clear()
    for code in (0, 1, 0x11, 0x13):
        m.call(ui.signal, ui.page, code, 0, 0)
    assert not ui.aligns and ui.updates == [ui.FOOTER]
    for pid, region in ((0x739F, "tc"), (0x73A0, "glt"), (0x73A1, "gl"), (0x823F, "ggln")):
        ui.pid = pid
        m.call(ui.signal, ui.page, 0x12, 0, 0)
        ui.assert_population(f"device_{region}.settings")
        ui.aligns.clear()
    m.call(ui.destroy, ui.page)
    assert ui.freed == [ui.VM, ui.CTX] and m.read(ui.BASE, 0x40) == bytes(0x40)
    m.call(ui.signal, ui.page, 0x12, 0, 0)
    assert not ui.aligns and len(ui.updates) == 5
    print("P67 v4 About passed original create, six groups, footer, locale changes and teardown")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("ap", type=Path)
    verify(parser.parse_args().ap.read_bytes())
