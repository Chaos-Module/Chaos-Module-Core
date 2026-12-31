"""Production ARM Core and four P67 Cubes with modeled panel tree, VFS and GPU."""

import hashlib
import json
import struct
import sys
import tomllib
from pathlib import Path

from run_official_cube_checks import MultiCubeProbe
from unicorn import UC_HOOK_CODE

ROOT = Path(__file__).resolve().parents[1]


def check(ap, build, identifier="system_appearance"):
    report = json.loads((build / "build-report.json").read_text())
    assert (
        report["target_id"] == "p67-3.101.043"
        and hashlib.sha256(ap).hexdigest() == report["firmware_ap_sha256"]
    )
    packages = report["cube_intake"]["packages"]
    theme = identifier == "theme"
    if theme:
        identifier = "system_appearance"
    pkg = next(p for p in packages if p["id"] == identifier)
    if identifier == "fps_meter":
        from run_fps_checks import FpsProbe, exercise
        m = FpsProbe(ap, packages)
    else:
        m = MultiCubeProbe(ap, packages)
    symbols = {
        s["name"]: s["address"]
        for path in (ROOT / "firmwares" / report["target_id"] / "symbols").glob(
            "*.toml"
        )
        for s in tomllib.loads(path.read_text()).get("symbol", [])
    }

    def word(p, v):
        m.cpu.mem_write(p, struct.pack("<I", v))

    def stub(name, callback):
        addr = symbols[name] & ~1
        if addr not in m.services:
            m.cpu.hook_add(UC_HOOK_CODE, m.run_service, begin=addr, end=addr)
        m.services[addr] = callback

    m.boot((build / "chaos_core.ko").read_bytes())
    m.worker_instruction_budget = 300_000_000
    config = (pkg["settings_directory"] + "/config.bin").encode()
    stage = (pkg["settings_directory"] + "/config.new").encode()
    m.managed.add(stage)

    def config_open(pointer, flags, mode):
        path = m.name(pointer)
        if path not in (config, stage):
            return m.open(pointer, flags)
        if flags & 2:
            m.files[path] = b""
        if path not in m.files:
            return -2
        m.handles[71] = (path, 0)
        return 71

    def mkdir(pointer, mode):
        if not m.ui_phase:
            return m.mkdir(pointer, mode)
        name = m.name(pointer)
        if name in m.directories:
            word(0x21000200, 17)
            return -1
        m.directories.add(name)
        return 0

    def rename(source, target):
        if m.name(source) == stage:
            assert m.name(target) == config
            m.files[config] = m.files.pop(stage)
            return 0
        return m.rename(source, target)

    stub("nuttx_open", config_open)
    stub("nuttx_mkdir", mkdir)
    stub("nuttx_rename", rename)

    def request(action, status, package=pkg):
        m.files[package[action].encode()] = b"1"
        assert m.advance() == 1_000_000
        m.tick(150)
        assert m.advance() == 1_000_000
        assert m.files[package["load_result"].encode()] == status

    if theme:
        from theme_model import Theme
        assert not {"font_management", "icon_management"} & {p["id"] for p in packages}
        fixture = Theme(m, symbols, stub, word)
    m.files[pkg["inbox"].encode()] = (build / pkg["artifact"]).read_bytes()
    assert m.advance() == 1_000_000
    request("load_request", b"active\n")
    m.tick(150)  # Switch from worker to UI task before clicking the home shortcut.
    root = m.mount(0 if identifier in report["cube_intake"]["initial_home_tools"] else 3)

    def under(h):
        while h in m.nodes:
            if m.nodes[h]["flags"] & 1:
                return False
            if h == root:
                return True
            h = m.nodes[h]["parent"]
        return False

    def texts():
        return {n["text"].replace("\n", "") for h, n in m.nodes.items() if under(h)}

    def card(title):
        rows = [
            n["parent"]
            for h, n in m.nodes.items()
            if under(h)
            and n["text"].replace("\n", "") == title
            and m.nodes[n["parent"]]["events"]
        ]
        assert len(rows) == 1, (title, texts())
        return rows[0]

    def click(h):
        m.click(h)
        m.tick(150)
        m.frame(4000)
        assert "设置未更改" not in texts(), texts()

    def tap(title):
        if title == "系统美化" and identifier in report["cube_intake"]["initial_home_tools"]:
            m.event(card(title), 7)
            m.frame()
            m.frame(4000)
            m.frame(4000)
        else:
            click(card(title))

    def back():
        (button,) = [
            h
            for h, n in m.nodes.items()
            if under(h)
            and n["events"]
            and n.get("size") == (72, 72)
            and n["style"].get(7) == 6
        ]
        click(button)

    if identifier == "fps_meter":
        return exercise(m, stub, symbols, tap, request, config, build, pkg)
    if identifier == "gyro_pointer":
        tap("触控点")
        fields = ["启用", "移动灵敏度", "点击确认时间", "点击位移灵敏度", "切页暂停时间"]
        assert set(fields) <= texts(), texts()
        # Loading and revisiting the page must leave virtual input off.
        assert config not in m.files
        back()
        tap("触控点")
        assert set(fields) <= texts() and config not in m.files
        from pointer_model import exercise
        exercise(m, stub, symbols, word, tap, request, config_open)
        return
    if identifier == "screen_capture":
        tap("截屏与录屏")
        assert {"管理截屏", "管理录屏", "开始录屏", "遮盖截屏"} <= texts(), texts()
        for title, field in [("录屏设置", "录屏模式"), ("截图设置", "截图转换为PNG")]:
            tap(title)
            assert {field, "存放到Chaos文件夹"} <= texts(), texts()
            assert "页面读取失败" not in texts()
            back()
        m.directories.update([b"/data/offlinelog", b"/data/chaos", b"/data/chaos/media"])
        victim = b"/data/chaos/media/clip.gif"
        other = b"/data/offlinelog/clip.gif"
        shot = b"/data/offlinelog/other.png"
        m.files.update({victim: b"video", other: b"other", shot: b"image",
                        shot + b".part": b"busy"})
        tap("管理截屏")
        assert "other.png" in texts() and "clip.gif" not in texts(), texts()
        assert "other.png.part" not in texts()
        albums = [b"/data/offlinelog/", b"/data/chaos/media/"]
        names = [f"img{i:02}.png" for i in range(43)]
        for i, name in enumerate(names):
            m.files[albums[int(i >= 18)] + name.encode()] = b"image"
        names.insert(18, "other.png")
        tap("刷新")
        viewport = m.nodes[card(names[0])]["parent"]
        assert "下一页" not in texts() and "上一页" not in texts()

        def edge(first, forward):
            shared = names[first if forward else first + 4]
            anchor = card(shared)
            m.nodes[viewport].update(scroll_y=1800 if forward else 0,
                                     scroll_bottom=40 if forward else 1500)
            m.event(viewport, 12)
            m.frame()
            assert card(shared) == anchor
            assert set(names) & texts() == set(names[first:first+16]), texts()
            assert not m.directory_records

        for first in range(4, 29, 4):
            edge(first, True)
        for first in range(24, 11, -4):
            edge(first, False)
        # This row has been retained while its relative action changed.
        tap("img19.png")
        assert {"img19.png", "/data/chaos/media"} <= texts(), texts()
        back()
        assert "img19.png" in texts()
        print("ARM media: 44 images across both albums, reverse scroll and retained row tap passed.")
        back()
        tap("管理录屏")
        assert "other.png" not in texts() and "clip.gif" in texts(), texts()

        def unlink(pointer):
            assert m.name(pointer) == victim
            assert m.files.pop(victim) == b"video"
            return 0

        stub("nuttx_unlink", unlink)
        # Identical filenames in different albums must stay distinguishable.
        tap("媒体")
        assert "/data/chaos/media" in texts(), texts()
        tap("删除文件")
        assert "确认删除吗" in texts() and victim in m.files
        back()
        assert victim in m.files
        tap("删除文件")
        (confirm,) = [p for p, node in m.nodes.items() if under(p)
                      and node["events"] and node.get("size") == (72, 72)
                      and node["style"].get(7) == 258]
        click(confirm)
        for _ in range(3):
            m.tick(150)
            m.frame(4000)
        assert victim not in m.files and m.files[other] == b"other"
        assert {"管理录屏", "clip.gif", "日志"} <= texts(), texts()
        assert not {"页面读取失败", "媒体详情", "删除文件", "确认删除吗"} & texts()
        print("ARM P67: both capture preferences, mixed albums, cancellation and confirmed return passed.")
        return
    if identifier == "floating_dot":
        return dot(m, stub, symbols, word, tap, request)
    if theme:
        fixture.exercise(tap, back, texts, click, under)
        request("disable_request", b"disabled\n")
        fixture.stopped()
        return
    tap("系统美化")
    tap("应用列表设置")
    cloud, vertical, dynamic = "蜂窝视图", "OS26蜂窝", "OS27蜂窝"
    scale, spacing, inset = "缩放同RW6", "排距同RW6", "内缩同RW6"
    assert not texts().intersection({"纯图标", "图标文字", "列表"})
    for i, title in enumerate((cloud, vertical, dynamic, scale, spacing, inset)):
        c = card(title)
        assert m.nodes[c]["size"] == (324, 106)
        assert m.nodes[c]["style"][8] == 88 + i * 114, m.nodes[c]
        (track,) = [
            n
            for n in m.nodes.values()
            if n["parent"] == c and n.get("size") == (76, 46)
        ]
        assert track["style"][7] == 228

    def mask():
        return struct.unpack_from("<H", m.files[config], 24)[0]

    tap(vertical)
    assert mask() == 9
    tap(dynamic)
    assert mask() == 10
    tap(dynamic)
    assert mask() == 7
    tap(dynamic)
    assert mask() == 10
    tap(cloud)
    assert mask() == 8
    tap(vertical)
    assert mask() == 9
    tap(vertical)
    assert mask() == 7
    tap(cloud)
    assert mask() == 8
    tap(scale)
    assert mask() == 1
    tap(spacing)
    assert mask() == 3
    tap(inset)
    assert mask() == 7
    back()
    tap("控制按钮样式")
    assert {"官方", "模糊", "s541同款按钮"} <= texts(), texts()
    back()
    tap("模糊模式")
    assert {"官方(关闭模糊)", "实时模糊", "静态背景", "全透(非模糊)"} <= texts(), (
        texts()
    )
    back()
    tap("模糊区域设置")
    assert {"通知列表", "启动器", "控制中心", "控制中心按钮", "小部件", "启动器按钮"} <= texts(), texts()
    # The four background regions are on by default. Both glass buttons
    # are opt-in. The launcher switch shares its value with the style page.
    def style():
        return struct.unpack_from("<H", m.files[config], 34)[0]

    assert struct.unpack_from("<4H", m.files[config], 26) == (1, 1, 1, 0)
    assert style() == 0
    tap("启动器按钮")
    assert style() == 1
    back()
    tap("控制按钮样式")
    tap("s541同款按钮")
    assert style() == 2
    back()
    tap("模糊区域设置")
    tap("启动器按钮")
    assert style() == 1
    tap("启动器按钮")
    assert style() == 0
    tap("通知列表")
    tap("控制中心按钮")
    back()
    tap("模糊参数")
    assert {
        "背景模糊",
        "按钮模糊",
        "状态底色不透明度",
        "背景采集间隔",
        "按钮采集间隔",
        "恢复背景默认参数",
        "恢复按钮默认参数",
        "恢复默认参数",
    } <= texts(), texts()
    back()
    print(
        "ARM P67: six switch cards and placement, mutual exclusion, persistent config and all appearance pages passed."
    )

    # Execute the actual P67 curve writer against the known stock grid.
    def native(parent, cls, x=0, y=0, w=336, h=480):
        p = m.node("native", parent)
        word(p, symbols[cls])
        word(p + 4, parent)
        m.cpu.mem_write(p + 28, struct.pack("<iiii", x, y, x + w - 1, y + h - 1))
        m.nodes[p]["style"][29] = 255
        return p

    home = native(0, "home_page_class")
    desc = symbols["home_scene"]
    word(desc + 0x14, 0x100000)
    word(desc + 0x28, 0x20005)
    word(desc + 0x30, home)

    def panel(offset, slot):
        record = symbols["home_panel_table"] + offset
        content = native(home, "home_page_class")
        word(record, home)
        word(record + 12, content)
        view = native(content, "home_box_class")
        word(symbols[slot], view)
        return view

    launcher = panel(40, "launcher_root_slot")
    control = panel(20, "home_control_root")
    widget = panel(0, "home_widget_root")
    notice = panel(60, "home_notice_root")
    widget_list = native(widget, "home_widget_list_class", 0, 43, 336, 437)
    widget_card = native(widget, "home_page_class")
    widget_detail = native(widget_card, "home_page_class")
    notice_card = native(notice, "home_page_class")
    notice_icon = native(notice_card, "home_img_class")
    notice_path = b"/resource/app/notifications/no_message.bin"
    address = 0x3C010800
    word(notice_icon + 52, address)
    m.files[notice_path] = bytes(
        [25, 10, 0, 0, 96, 0, 96, 0, 96, 0, 0, 0, 0, 0, 0, 255, 0, 1, 0, 255]
    ) + bytes(10232)
    bar = native(control, "home_page_class", 0, 0, 336, 48)
    battery = native(bar, "home_battery_class", 70, 8, 62, 32)
    mask_path = b"/resource/app/common/icon/charge_cont.bin"
    original_mask = address + 256
    word(battery + 52, original_mask)
    word(battery + 56, address + 512)
    palette = bytes([0,0,0,255, 0,0,0,0, 7,8,9,123]) + bytes(1012)
    m.files[mask_path] = (struct.pack("<6H", 0xa19, 0, 64, 36, 64, 0)
                          + palette + bytes([0,1,2]) + bytes(2301))
    button = native(control, "home_button_class", 14, 100, 156, 128)
    dnd = native(button, "home_img_class", 68, 140, 48, 48)
    m.nodes[button]["style"][12] = 36
    grid = m.alloc(0x900)
    word(symbols["launcher_grid_slot"], grid)
    word(grid, symbols["launcher_grid_class"])
    word(grid + 4, launcher)
    word(grid + 0x89C, 1)
    planes = b"".join(struct.pack("<ff", 0, (54, 168, 282)[i % 3]) for i in range(21))
    planes += struct.pack("<ff", 112 / 73, -46) * 21 + struct.pack("<ff", 0, 256) * 21
    m.cpu.mem_write(grid + 0x80, planes)

    def children(p):
        return ([grid] if p == launcher else []) + [
            h for h, n in m.nodes.items() if n["parent"] == p
        ]

    stub("child_count", lambda p: len(children(p)))
    stub("child_at", lambda p, i: children(p)[i])

    def get_style(p, part, prop):
        return 9 if p == grid else m.nodes[p]["style"].get(prop, 0)

    def set_style(p, prop, v, part):
        m.nodes[p]["style"][prop] = v
        return 0

    stub("obj_get_style_value", get_style)
    stub("home_style_set", set_style)
    refresh = []
    stub("launcher_grid_refresh", lambda p: refresh.append(p) or 0)
    for name in [
        "obj_set_layout",
        "launcher_commit_rects",
        "grid_invalidate",
        "child_move",
        "image_scale",
        "image_pivot",
        "image_cache_drop",
        "home_cache_clean",
    ]:
        stub(name, lambda: 0)

    # Native launcher observers use the descriptor list on each ancestor.
    # A synthetic grid has no stock position callbacks in this fixture.
    descriptors = {}
    def events(p):
        return m.nodes.get(p, {}).get("events", [])
    def descriptor(p, index):
        cb, code, context = events(p)[index]
        key = (p, cb, code, context)
        if key not in descriptors:
            item = m.alloc(32)
            m.cpu.mem_write(item, struct.pack("<III", cb, context, code))
            descriptors[key] = item
        return descriptors[key]
    stub("obj_event_count", lambda p: len(events(p)))
    stub("obj_event_descriptor", descriptor)

    def listen(p, cb, code, context):
        m.nodes[p]["events"].append((cb, code, context))
        return 1

    def unlisten(p, cb):
        m.nodes[p]["events"] = [e for e in m.nodes[p]["events"] if e[0] != cb]
        return 1

    def create(p):
        view = m.node("lv_image_create", p)
        word(view + 4, p)
        return view

    def set_src(p, src):
        if p == notice_icon:
            word(p + 52, src)
            return 0
        if (m.words(src)[0] in (0x1019, 0x11019)
                and m.nodes[p]["parent"] in m.nodes):
            m.nodes[p]["descriptor"] = src
            return 0
        return m.gui("lv_image_set_src", p, src, 0, 0)

    def surface(parent):
        view = m.node("lv_obj_create", parent)
        word(view + 4, parent)
        return view

    buffers = set()
    recycled = {}
    oom = [False]

    def allocate(align, n):
        assert align == 64 and n % 64 == 0
        if oom[0]:
            return 0
        # Reuse released blocks as on the device. The probe's bump allocator
        # otherwise writes pixels into the GUI nodes starting at 0x30800000.
        available = recycled.setdefault(n, [])
        if available:
            pointer = available.pop()
            assert pointer not in m.allocations
            m.allocations[pointer] = n
        else:
            pointer = m.alloc(n, align)
            assert pointer + n <= min(m.nodes)
        buffers.add(pointer)
        return pointer

    def dispose(pointer):
        buffers.remove(pointer)
        recycled[m.allocations[pointer]].append(pointer)
        return m.free(pointer)

    stub("user_memalign", allocate)
    stub("user_free", dispose)
    locks = []
    busy = [0]
    for key, service_address, fn in [
        ("test_pm_stay", 0x0C1A78F0, lambda p: locks.append((1,p)) or 0),
        ("test_pm_relax", 0x0C1A79B4, lambda p: locks.append((0,p)) or 0),
        ("test_gpu_fence", 0x0C187BB0, lambda: busy[0]),
    ]:
        symbols[key] = service_address
        stub(key, fn)
    stub("lv_obj_create", surface)
    stub("lv_image_create", create)
    stub("lv_image_set_src", set_src)
    stub("lv_obj_add_event_cb", listen)
    stub("obj_remove_event_callback", unlisten)
    display = 0x3C010000
    m.cpu.mem_map(display, 4096)
    m.cpu.mem_write(address, notice_path + bytes(1))
    m.cpu.mem_write(original_mask, mask_path + bytes(1))
    stub("display_get_default", lambda: display)
    m.cpu.mem_write(symbols["power_state"], bytes([2]))
    m.tick(150)

    def table():
        return bytes(m.cpu.mem_read(grid + 0x80, len(planes)))

    def curve():
        return struct.unpack("<126f", table())

    assert (
        refresh == [grid]
        and curve()[1] == 66
        and curve()[43] == 3
        and curve()[85] != 256
    ), (refresh, curve()[:6])
    tap("应用列表设置")
    # A per-icon move can outlive the grid-wide animation counter.
    icon = native(grid, "home_img_class", 0, 0, 112, 112)
    data = m.alloc(32)
    word(icon + 24, data)
    word(data + 16, 1 << 24)
    before = table()
    word(grid + 0x8B4, 1)
    tap(inset)
    assert table() == before and refresh == [grid]
    word(grid + 0x8B4, 0)
    m.tick(150)
    assert table() == before and refresh == [grid]
    word(data + 16, 0)
    m.tick(150)
    assert refresh == [grid, grid]
    del m.nodes[icon]
    assert curve()[1] == 54 and curve()[43] == 3
    tap(spacing)
    assert curve()[43] == -46 and curve()[85] != 256
    tap(scale)
    assert table() == planes
    # Reject another owner's geometry. Reapply only after a stock reset.
    word(grid + 0x84, 0x7FC00000)
    altered = table()
    tap(scale)
    assert table() == altered
    m.cpu.mem_write(grid + 0x80, planes)
    m.tick(150)
    assert curve()[85] != 256
    back()
    print(
        "ARM P67: stock grid refresh, inset, spacing, scale, restore and foreign geometry guard passed."
    )
    baseline_timers = sum(rate == 50 for _, rate in m.timers.values())
    # Bind the real acquisition and cache code to a synthetic 336x480 dial.
    image = m.alloc(28)
    pixels = m.alloc(336 * 480 * 3)
    m.cpu.mem_write(
        image, struct.pack("<7I", 0xF19, 480 << 16 | 336, 1008, 483840, pixels, 0, 0)
    )

    def color(v):
        m.cpu.mem_write(pixels, bytes(v) * 336 * 480)

    borrowed = []
    returned = []
    stub("dial_snapshot", lambda: borrowed.append(image) or image)
    stub("dial_snapshot_return", lambda p: returned.append(p) or 1)

    layer = m.alloc(128)
    draws = []
    def submit(dst, desc, area):
        assert dst == layer
        rect = m.words(area, 4)
        if rect != (0, 0, 335, 479):
            assert rect in ((14, 100, 91, 163), (78, 360, 167, 399)), rect
            assert m.words(desc + 48, 2) == (512, 512)
        draws.append((m.words(desc+28)[0], m.words(layer+24,4)))
        return 0
    stub("surface_invalidate", lambda p: 0)
    stub("surface_image_init", lambda p: 0)
    stub("surface_draw_image", submit)

    def draw_panel(parent):
        clip = (6, 10, 328, 468)
        m.cpu.mem_write(layer+24,struct.pack("<4I",*clip))
        draws.clear()
        before = len(borrowed)
        m.event(parent,25,layer)
        assert m.words(layer+24,4) == clip and len(borrowed) == before
        assert len(draws)==1, draws
        return draws[0]

    def texture(parent):
        if any(code == 25 for _,code,_ in events(parent)):
            return [draw_panel(parent)[0]]
        return [
            m.nodes[p]["descriptor"]
            for p in children(parent)
            if "descriptor" in m.nodes.get(p, {})
        ]

    def sample(parent):
        (desc,) = texture(parent)
        return bytes(m.cpu.mem_read(m.words(desc + 16)[0], 4))

    def wait(ms=600):
        m.frame(ms)
        m.tick(150)
        assert borrowed == returned

    # A full 336x480 sample and two 84x120 filter jobs run on this timer.
    m.callback_budgets = {
        cb: 80_000_000 for cb, period in m.timers.values() if period == 150
    }
    color((100, 0, 0))
    tap("模糊模式")
    tap("实时模糊")
    wait()
    assert sample(launcher) == bytes([70, 0, 0, 255])
    def check_battery(rgb):
        mask = m.words(battery + 52)[0]
        assert mask != original_mask and m.words(mask, 4) == (0x1019, 36 << 16 | 64, 256, 9216)
        data = m.words(mask + 16)[0]
        assert m.words(data, 3) == (0xff000000 | rgb, rgb, 0x7b090807)
        assert m.words(battery + 56)[0] == address + 512

    check_battery(70)
    # A covered scene is still mounted. Returning should not create a new
    # view or expose the original black mask while the dial is sampled.
    previous = texture(launcher)
    mask_before = m.words(battery + 52)[0]
    # A stock refresh before drawing must not expose even one black frame.
    word(battery + 52, original_mask)
    m.event(battery, 23)
    assert m.words(battery + 52)[0] == mask_before
    word(battery + 52, address + 512)
    m.event(battery, 23)
    assert m.words(battery + 52)[0] == address + 512
    word(battery + 52, mask_before)
    word(desc + 0x24, 1)
    wait()
    assert texture(launcher) == previous and m.words(battery + 52)[0] == mask_before
    word(desc + 0x24, 0)
    wait()
    check_battery(70)
    assert texture(launcher) == texture(widget) == texture(control) and not texture(
        notice
    )
    assert (
        m.nodes[widget_card]["style"][29] == 150
        and m.nodes[widget_detail]["style"][29] == 0
    )
    assert m.nodes[notice_card]["style"][29] == 255
    assert m.nodes[widget_list]["style"][29] == 0
    for panel_root, x, clip in ((control,-168,(6,10,167,468)), (widget,168,(168,10,328,468))):
        def move(dx):
            m.cpu.mem_write(panel_root+28,struct.pack("<4i",dx,0,dx+335,479))
        move(x)
        old = draw_panel(panel_root)
        assert old[1] == clip
        color((0,0,200))
        wait(1500)
        changed = draw_panel(panel_root)
        assert changed[1] == clip and changed[0] != old[0]
        assert sample(panel_root) == bytes([0,0,140,255])
        move(0)
        color((100,0,0))
        wait(1500)
        assert sample(panel_root) == bytes([70,0,0,255])
    m.nodes[widget_card]["style"][29] = 67
    m.event(widget_detail, 36)
    del m.nodes[widget_detail]
    assert texture(button) and m.nodes[button]["style"][29] == 97
    first = texture(launcher)
    assert m.words(first[0], 4) == (0x1019, 480 << 16 | 336, 1344, 645120)
    for icon in (0x3C010900, 0x3C010A00, 0x3C010900):
        assert children(button) == [dnd]
        word(dnd + 52, icon)
        sprite, = texture(button)
        assert m.words(dnd + 52)[0] == icon and children(button) == [dnd]
    assert m.words(sprite, 4) == (0x11019, 64 << 16 | 78, 312, 19968)
    texels = m.words(sprite + 16)[0]
    assert m.words(texels)[0] == 0
    center = m.words(texels + (32 * 78 + 39) * 4)[0]
    assert center >> 24 == 191 and (center & 255) > 0
    assert center == 0xbf010112, hex(center)  # 75% saturation, 31% light, 75% glass
    asleep_count = len(borrowed)
    m.cpu.mem_write(symbols["power_state"], bytes([0]))
    wait()
    assert len(borrowed) == asleep_count
    m.cpu.mem_write(symbols["power_state"], bytes([2]))
    wait()
    assert texture(launcher) == first
    word(launcher + 0x20, 20)
    color((0, 200, 0))
    n = len(borrowed)
    wait()
    word(launcher + 0x20, 0)
    wait(150)
    assert len(borrowed) == n and texture(launcher) == first
    wait(20)
    assert texture(launcher) != first and sample(launcher) == bytes([0, 140, 0, 255])
    # Only request new dial pixels for an active surface. A changed
    # identity while under memory pressure cannot retire the last frame.
    word(symbols["home_dial_id"], 42)
    word(image + 8, 999)
    second = texture(launcher)
    wait()
    assert texture(launcher) == second and borrowed == returned
    word(image + 8, 1008)
    busy[0] = 1
    wait()
    assert texture(launcher) == second
    busy[0] = 0
    wait(3000)
    wait(500)
    assert sample(launcher) == bytes([0, 140, 0, 255])
    check_battery(140 << 8)
    tap("静态背景")
    wait()
    check_battery(140 << 8)
    assert m.nodes[widget_list]["style"][29] == 255
    assert m.nodes[widget_card]["style"][29] == 67
    assert texture(button) and m.nodes[button]["style"][29] == 97
    n = len(borrowed)
    color((0, 0, 255))
    wait()
    assert len(borrowed) == n and sample(launcher) == bytes([0, 140, 0, 255])
    back()
    tap("模糊参数")
    tap("恢复背景默认参数")
    wait()
    assert len(borrowed) == n and sample(launcher) == bytes([0, 140, 0, 255])
    back()
    tap("模糊区域设置")
    # Notice was switched off earlier. Disabling the last consumer must free
    # all large textures but must not turn a frozen frame into a live one.
    for zone in ("启动器", "控制中心", "控制中心按钮", "小部件"):
        tap(zone)
    wait()
    assert m.words(battery + 52)[0] == original_mask
    assert not buffers and len(borrowed) == n
    for zone in ("启动器", "控制中心", "控制中心按钮", "小部件"):
        tap(zone)
    wait()
    assert len(borrowed) == n and sample(launcher) == bytes([0, 140, 0, 255])
    back()
    tap("模糊模式")
    tap("全透(非模糊)")
    wait()
    assert not texture(launcher) and m.nodes[launcher]["style"][29] == 0
    m.nodes[widget]["style"][29] = 123
    tap("官方(关闭模糊)")
    assert m.nodes[launcher]["style"][29] == 255 and m.nodes[widget]["style"][29] == 123
    for p in [launcher, control, widget, notice, button]:
        assert not texture(p) and not m.nodes[p]["events"]
    print(
        "ARM P67: live sampling, button opacity, motion gating, invalid frame, freeze and layer restoration passed."
    )

    # Native layout controller, then shutdown while all three effects are active.
    back()
    layout_button = native(launcher, "home_button_class", 78, 360, 180, 80)
    word(grid + 0x5C, layout_button)
    word(layout_button + 0x2C, 2)
    m.nodes[layout_button]["flags"] = 2
    m.nodes[layout_button]["style"][95] = 255
    preference = [0]
    stub("launcher_layout_get", lambda: preference[-1])
    stub("launcher_layout_set", lambda kind, save: preference.append(kind) or save)
    tap("控制按钮样式")
    # The layout button has its own V3 material even with the background
    # disabled. It must remain the same clickable firmware control.
    m.nodes[layout_button]["style"][12] = 40
    tap("模糊")
    wait()
    sprite, = texture(layout_button)
    assert m.words(sprite, 4) == (0x11019, 40 << 16 | 90, 360, 14400)
    assert not texture(launcher) and m.nodes[layout_button]["flags"] & 2
    assert m.nodes[layout_button]["style"][29] == 97
    pixels = m.words(sprite + 16)[0]
    assert m.words(pixels)[0] == 0 and m.words(pixels + 4 * (20 * 90 + 45))[0] >> 24 == 191
    tap("官方")
    wait()
    assert not texture(layout_button) and m.nodes[layout_button]["style"][29] == 255
    assert not m.nodes[layout_button]["events"] and pixels not in buffers
    tap("s541同款按钮")
    wait()
    assert (
        m.nodes[layout_button]["style"][95] == 0
        and not m.nodes[layout_button]["flags"] & 2
    )
    def selector():
        content = m.nodes[launcher]["parent"]
        layer, = [p for p in children(content) if m.nodes[p].get("size") == (336, 480)]
        assert not m.nodes[layer]["flags"] & (2 | 16)
        track, = [p for p in children(layer) if m.nodes[p].get("size") == (288, 96)]
        assert (m.nodes[track]["style"][7], m.nodes[track]["style"][8]) == (24, 336)
        buttons = [p for p in children(track) if m.nodes[p].get("size") == (83, 83)]
        assert [m.nodes[p]["style"][7] for p in buttons] == [6, 102, 198]
        assert all(m.nodes[p]["flags"] & 2 and not m.nodes[p]["flags"] & 16
                   and m.nodes[p]["style"][8] == 6 for p in buttons)
        return track, buttons

    for i in [0, 1, 2, 0]:
        track, buttons = selector()
        assert len(texture(track)) == 1
        m.event(buttons[i], 4)
        wait()
        wait()
    assert preference == [0, 2, 1, 0]
    # A failed allocation leaves the stock switch transparent only while the
    # replacement artwork is alive. No guessed pixels or stale descriptor.
    oom[0] = True
    back()
    tap("模糊区域设置")
    tap("通知列表")
    back()
    tap("模糊模式")
    tap("实时模糊")
    wait()
    assert not texture(notice) and not texture(control) and not texture(button)
    assert len(texture(selector()[0])) == 1
    oom[0] = False
    # Four seconds of modeled page animation have already expired the
    # initial attempt. A timed-out request waits through the V3 cooldown.
    wait(3001)
    assert texture(notice) and texture(control) and texture(button)
    wait()
    track, _ = selector()
    assert len(texture(track)) == 2
    assert all(m.words(desc, 4) == (0x11019, 96 << 16 | 288, 1152, 110592)
               for desc in texture(track))
    assert m.nodes[notice_card]["style"][29] == 150
    icon = m.words(notice_icon + 52)[0]
    assert m.words(icon)[0] == 0xA19
    palette = m.words(icon + 16)[0]
    assert bytes(m.cpu.mem_read(palette, 8)) == bytes([0, 0, 0, 0, 0, 1, 0, 255])
    assert m.files[notice_path][15] == 255
    # A newly populated list owns an opaque scroll container. A recycled
    # one may reset its opacity while retaining the same native address.
    scroller = native(notice, "home_widget_list_class")
    wait()
    assert texture(notice) and m.nodes[scroller]["style"][29] == 0
    m.nodes[scroller]["style"][29] = 255
    wait()
    assert m.nodes[scroller]["style"][29] == 0
    m.nodes[scroller]["style"][29] = 51
    wait()
    assert m.nodes[scroller]["style"][29] == 51
    # Disappearing layout buttons release their optional backing image on
    # the next safe GPU boundary without needing to disable the module.
    backing, = [m.words(d + 16)[0] for d in texture(track)
                if m.words(d + 16)[0] in buffers]
    word(grid + 0x5C, 0)
    busy[0] = 1
    wait()
    wait()
    assert backing in buffers
    busy[0] = 0
    wait()
    assert backing not in buffers and m.nodes[layout_button]["style"][95] == 255
    word(grid + 0x5C, layout_button)
    wait()
    wait()
    assert len(texture(selector()[0])) == 2
    busy[0] = 1
    request("disable_request", b"disabled\n")
    assert buffers and sum(rate == 50 for _, rate in m.timers.values()) == baseline_timers
    busy[0] = 0
    wait()
    assert table() == planes
    assert not buffers and len(locks) > 0 and len(locks) % 2 == 0
    assert all(locks[i:i+2] == [(1, 0x200eb538), (0, 0x200eb538)]
               for i in range(0, len(locks), 2))
    assert (
        m.nodes[layout_button]["style"][95] == 255
        and m.nodes[layout_button]["flags"] & 2
    )
    assert m.name(m.words(notice_icon + 52)[0]) == notice_path
    assert not events(scroller) and m.nodes[scroller]["style"][29] == 51
    assert m.nodes[notice_card]["style"][29] == 255
    for p in [
        launcher,
        control,
        widget,
        notice,
        button,
        layout_button,
        notice_icon,
        notice_card,
        widget_card,
    ]:
        assert not texture(p) and not m.nodes[p]["events"]
    print(
        "ARM P67: layout selector order, region change and full disable restored all owned objects."
    )


def dot(m, stub, symbols, word, tap, request):
    display = 0x3C010000
    m.cpu.mem_map(display, 4096)
    root = m.node("system")
    stub("display_get_default", lambda: display)
    stub("system_layer", lambda p: root)
    stub("battery_level", lambda: 62)

    def children(p):
        return [h for h, n in m.nodes.items() if n["parent"] == p]

    def timer(cb, ms, ctx):
        if ms != 33:
            return m.create_timer(cb, ms, ctx)
        handle = m.alloc(4)
        m.timers[handle] = (cb, ms)
        return handle

    def src(p, image):
        if m.words(image)[0] == 0x11019:
            m.nodes[p]["bitmap"] = m.words(image, 7)
            return 0
        return m.gui("lv_image_set_src", p, image, 0, 0)

    def set_style(p, k, v, part):
        m.nodes[p]["style"][k] = v
        return 0

    def timeout(value):
        word(symbols["screen_dimmer_timeout_ms"], value)
        return 0

    brightness = symbols["brightness_state"]

    def apply(value):
        word(brightness + 16, value)
        return 0

    def step(ms=33):
        m.milliseconds += ms
        m.tick(33)

    def gesture(p, x, y):
        m.pointer = (x, y)
        for code in (1, 8, 7):
            m.event(p, code)
        step()

    stub("lv_timer_create", timer)
    stub("lv_image_set_src", src)
    stub("home_style_set", set_style)
    stub("brightness_apply", apply)
    stub("screen_dimmer_timeout_set", timeout)
    for name in ["image_scale", "image_pivot", "home_cache_clean", "image_cache_drop"]:
        stub(name, lambda: 0)
    timeout(12000)
    apply(456)
    m.cpu.mem_write(symbols["power_state"], bytes([2]))
    tap("灵动点")
    tap("启用")
    (ball,) = children(root)
    m.callback_budgets = {
        cb: 16_000_000 for cb, period in m.timers.values() if period == 33
    }
    step()
    assert m.nodes[ball]["size"] == (48, 48)
    assert any(
        m.nodes[p].get("bitmap", [0, 0])[1] == 64 << 16 | 64 for p in children(ball)
    )
    gesture(ball, 300, 36)
    step(200)
    _, panel = children(root)
    (arc,) = children(panel)
    assert (
        m.nodes[arc]["bitmap"][1] == 128 << 16 | 128
        and m.nodes[arc]["style"][95] == 255
    )
    for pos, duration in [
        ((205, 61), 300000),
        ((231, 105), 600000),
        ((274, 130), 900000),
        ((274, 130), 12000),
    ]:
        gesture(panel, 231, 105)
        gesture(panel, *pos)
        assert m.words(symbols["screen_dimmer_timeout_ms"])[0] == duration
    gesture(panel, 274, 130)
    m.pointer = (231, 105)
    m.event(panel, 1)
    step()
    assert m.words(brightness + 16)[0] == 456
    m.event(panel, 5)
    m.pointer = (231, 106)
    m.event(panel, 2)
    m.event(panel, 8)
    step()
    assert m.words(brightness + 16)[0] == 457
    gesture(panel, 300, 36)
    gesture(panel, 231, 105)
    gesture(panel, 205, 61)
    assert m.words(symbols["screen_dimmer_timeout_ms"])[0] == 300000
    timeout(18000)
    step()
    step(6001)
    assert panel in children(root)
    step(90)
    assert 0 < m.nodes[arc]["style"][95] < 255
    step(100)
    assert panel not in children(root)
    # Use a 32-bit lv_hit_test_info_t, as supplied by LVGL before PRESSED.
    hit = m.alloc(16)
    def accepts(target, x, y):
        m.cpu.mem_write(hit, struct.pack("<IIii", hit + 8, 1, x, y))
        m.event(target, 19, hit)
        return m.words(hit + 4)[0] == 1

    gesture(ball, 300, 36)
    step(200)
    _, panel = children(root)
    assert accepts(panel, 300, 36) and accepts(panel, 205, 61)
    assert not accepts(panel, 160, 320)
    step(33)
    assert not accepts(panel, 205, 61) and not accepts(ball, 300, 36)
    step(200)
    assert panel not in children(root) and accepts(ball, 300, 36)
    request("disable_request", b"disabled\n")
    assert m.words(symbols["screen_dimmer_timeout_ms"])[0] == 18000
    assert not children(root) and not any(
        period == 33 for cb, period in m.timers.values()
    )
    print(
        "ARM P67: battery texture, fan, 5/10/15 min, external override, relative nit adjustment and owner cleanup passed."
    )


if __name__ == "__main__":
    for name in sys.argv[3:] or ("floating_dot", "system_appearance", "screen_capture", "gyro_pointer", "theme"):
        check(Path(sys.argv[1]).read_bytes(), Path(sys.argv[2]), name)
