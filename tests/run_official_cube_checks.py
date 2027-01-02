#!/usr/bin/env python3
"""Run the all-module Core and real ARM Cube images together. VFS/UI/tasks are
models; P67 uses its exact firmware loader, N67 its real materializer.
"""
import argparse
import hashlib
import json
from pathlib import Path
import struct

from run_p67_cube_intake_checks import CATALOG,SNAPSHOT,STATUS_REPLY,verify_connect_pages
from run_motion_checks import MotionProbe, N67MotionProbe


class MultiCubeProbe(MotionProbe):
    def __init__(self,ap,packages):
        super().__init__(ap,packages[0])
        del self.files[b'/data']
        self.directory_records = {}
        self.directories.add(b'/data/photos')
        self.managed=set()
        for package in packages:
            self.managed.update(package[key].encode() for key in
                ('stage','status_stage','module_stage','load_result_stage','enabled_stage'))
            base=package['data_directory']
            self.managed.update((base+suffix).encode() for suffix in ("/.resources-trial-stage","/.resources-trial"))
            self.managed.update((base+"/.resources-stage"+entry['path'].removeprefix('resources')).encode()
                for entry in package['resources'] if 'size_bytes' in entry)
        self.managed.update((CATALOG+b'.stage',SNAPSHOT+b'.stage',STATUS_REPLY+b'.stage',
                             b'/data/chaos/disable-touch-palm.cfg.tmp',
                             b'/data/chaos/core-registration.state'))
    def clock_gettime(self,clock_id,out):
        if clock_id == 1:  # Cube initialization and transfer lease use monotonic time.
            seconds,ms=divmod(self.milliseconds,1000)
            self.cpu.mem_write(out,struct.pack('<qi',seconds,ms*1_000_000))
            return 0
        return super().clock_gettime(clock_id,out)
    def open(self,pointer,flags):
        path=self.name(pointer)
        if flags==0x1c01:
            if path in self.files:return -20
            if path not in self.directories:return -2
            fd=next(fd for fd in range(3,40) if fd not in self.handles)
            children = sorted(child for child in self.directories | self.files.keys()
                              if child.rsplit(b'/', 1)[0] == path)
            self.directory_records[fd] = b''.join(
                struct.pack('<B97s', 4 if child in self.directories else 8, child.rsplit(b'/', 1)[1])
                for child in children)
            self.handles[fd]=(path,0);return fd
        return super().open(pointer,flags)
    def read(self, fd, target, length):
        if fd not in self.directory_records:
            return super().read(fd, target, length)
        assert length == 98
        path, offset = self.handles[fd]
        data = self.directory_records[fd][offset:offset + length]
        if data:
            self.cpu.mem_write(target, data)
        self.handles[fd] = (path, offset + len(data))
        return len(data)
    def close(self, fd):
        self.directory_records.pop(fd, None)
        return super().close(fd)
    def write(self,fd,source,length):
        path,offset=self.handles[fd]
        assert path in self.managed and offset==len(self.files[path]),path
        count=min(length,79)
        self.files[path]+=bytes(self.cpu.mem_read(source,count))
        self.handles[fd]=(path,offset+count)
        return count
    def on_activate(self,cpu,address,size,data):
        descriptor=next(d for d in self.registrations if self.words(d+20)[0]&~1==address)
        # Core publishes every optional service tail; the 92-byte prefix stays intact.
        self.expected_host_size=276 if self.target=='p67-3.101.043' else 268
        return super().on_activate(cpu,address,size,data)


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('ap',type=Path);parser.add_argument('build',type=Path)
    args=parser.parse_args()
    report=json.loads((args.build/'build-report.json').read_text())
    ap=args.ap.read_bytes();assert hashlib.sha256(ap).hexdigest()==report['firmware_ap_sha256']
    packages=report['cube_intake']['packages']
    expected = {
        'brightness', 'date_settings', 'file_management', 'keyboard', 'nsh_terminal',
        'resource_monitor', 'screen_cover', 'screen_flip', 'screen_timeout', 'system_about',
        'time_settings', 'ultra_power_saver',
    }
    if report['target_id']=='p67-3.101.043':
        expected.update({'cache_management', 'log_level', 'application_management', 'bluetooth_name', 'quick_app_animation', 'screen_capture',
                         'floating_dot', 'gyro_pointer', 'system_appearance', 'fps_meter', 'gnss_time'})
    assert {item['id'] for item in packages} == expected
    archives={item['id']:(args.build/item['artifact']).read_bytes() for item in packages}
    for item in packages:assert hashlib.sha256(archives[item['id']]).hexdigest()==item['package_sha256']
    n67=report['device_id']=='n67'
    if n67:
        m=N67MotionProbe(ap,packages[0]['module_path'])
        # Firmware occupies four of the eight physical regions before Core.
        # The previous {7} fixture hid exhaustion after the third Cube.
        m.regions = {0, 1, 2, 3}
        m.cpu.mem_write(0x200B5CA0, b'\x01\x01\x01')  # firmware default: palm on
        assert m.stage({'n67-stage1.bin':(args.build/'assets/n67-stage1.bin').read_bytes()},
                       (args.build/'assets/chaos_core.n67b').read_bytes())[0]==0
        m.phase='ui';m.owner(True);m.cpu.mem_write(0x20003000,b'R')
        assert m.call(m.words(m.driver+12)[0],0,0x20003000,1)==1
        assert m.advance()==1_000_000
    else:
        verify_connect_pages(ap,packages[0],args.build)
        m=MultiCubeProbe(ap,packages)
        m.cpu.mem_write(0x2013F43A, b'\x01')  # firmware default: palm on
        m.boot((args.build/'chaos_core.ko').read_bytes())
    # The official keyboard now carries a complete offline dictionary. Scale the
    # emulator's instruction ceiling with the verified archives, without changing
    # production timeouts or package/ABI validation.
    m.worker_instruction_budget=max(60_000_000,sum(p['size_bytes'] for p in packages)*200)
    def key(text):return text if n67 else text.encode()
    def names():return {node['text'] for node in m.nodes.values() if node['text']}
    def detail_status(value):
        return any(text.replace('\n','').startswith(value+' 版本号: ') for text in names())
    def put(path,body):m.files[key(path)]=body
    def request(item,operation,expected):
        put(item[operation],b'1')
        assert m.advance()==1_000_000
        m.tick(150)
        assert m.advance()==1_000_000
        assert m.files[key(item['load_result'])]==expected, (item['id'],m.files[key(item['load_result'])])
    def pause(ident):
        if n67:m.phase='ui';m.owner(True)
        else:m.ui_phase=True
        m.call(m.words(m.pages[ident]+(88 if n67 else 92))[0],m.pages[ident])
    def resume(ident):
        if n67:m.phase='ui';m.owner(True)
        else:m.ui_phase=True
        m.call(m.words(m.pages[ident]+(76 if n67 else 80))[0],m.pages[ident])
    for path,body in {'/proc/cpuload':b'67.5%\n','/proc/meminfo':b'Umem: 16384 2048 14336 1024 2 1\n',
                      '/proc/fs/usage':b'littlefs 128M 48M 80M /data\n'}.items():put(path,body)
    m.mount(0)
    assert 'CPU占用' not in names()
    # This fixture starts with no bundled files, then delivers all approved
    # archives below. Follow the actual partial-startup UI before delivery.
    if '部分模块未能加载' in names():
        m.select('进入首页')
        m.tick(150)
        assert '部分模块未能加载' not in names()
    for item in packages:
        assert item['id'].encode() in m.files[key('/data/chaos/cube.catalog')]
        put(item['inbox'],archives[item['id']])
    assert m.advance()==1_000_000
    if report['cube_intake'].get('detached'):
        assert m.io_yields >= len(packages) + sum((len(data)-1)//32768 for data in archives.values())
    for item in packages:assert m.files[key(item['status'])]==b'verified\n'
    files=next(item for item in packages if item['id']=='file_management')
    resources=next(item for item in packages if item['id']=='resource_monitor')
    cover=next(item for item in packages if item['id']=='screen_cover')
    if n67:
        baseline = dict(m.allocations)
        regions = set(m.regions)
        for failure in ('allocation', 'regions', 'configuration'):
            m.fail_module_alloc = failure == 'allocation'
            m.variant = 'mpu_failure' if failure == 'configuration' else None
            m.regions = set(range(8)) if failure == 'regions' else set(regions)
            request(files, 'load_request', b'load_failed\n')
            assert m.allocations == baseline, failure
            assert m.regions == (set(range(8)) if failure == 'regions' else regions)
            from unicorn.arm_const import UC_ARM_REG_PRIMASK
            assert m.cpu.reg_read(UC_ARM_REG_PRIMASK) == 0
        m.fail_module_alloc = False
        m.variant = None
        m.regions = regions
        mapping_start = len(m.mpu)
    request(files,'load_request',b'active\n');request(resources,'load_request',b'active\n')
    request(cover,'load_request',b'active\n')
    for item in packages:
        if item not in (files, resources, cover):
            request(item, 'load_request', b'active\n')
    for item in packages:
        assert (item['id']+' active').encode() in m.files[key('/data/chaos/cube.status')]
        assert m.files.get(key(item['enabled_path']), b'1' if item['default_enabled'] else b'0') == b'1'
    if n67:
        assert len(m.regions) == 7, m.regions  # firmware + Core + two owned arenas
        module_mappings = m.mpu[mapping_start:]
        assert len(module_mappings) == 2
        assert any(mapping[2] == 64 * 1024 for mapping in module_mappings)
    for _ in range(3):
        assert m.advance() == 1_000_000
        m.tick(150)
    for item in packages:
        assert (item['id']+' active').encode() in m.files[key('/data/chaos/cube.status')]
    m.tick(1000)
    assert {'CPU占用','内存占用','存储占用','67.5%'}<=names(),names()
    if report["target_id"] == "p67-3.101.043":
        assert report["cube_intake"]["initial_home_tools"] == ["system_appearance", "application_management"]
        def position(label):
            card, = (node["parent"] for node in m.nodes.values() if node["text"] == label)
            return m.nodes[card]["style"][8]
        assert position("系统美化") < position("应用管理") < position("更多") < position("功能扩展包")
    saved=resources['settings_directory']+'/fixture';put(saved,b'preserve')
    pause(0);m.mount(3);m.select('文件管理')
    assert {'文件管理','当前路径','刷新'}<=names(),names()
    request(resources,'disable_request',b'disabled\n')
    assert '当前路径' in names() # stopping the sampler does not close another module's page
    assert m.files[key(saved)]==b'preserve'
    pause(3);resume(0)
    assert 'CPU占用' not in names()
    assert b'file_management active' in m.files[key('/data/chaos/cube.status')]
    put(resources['inbox'],archives[resources['id']]);assert m.advance()==1_000_000
    request(resources,'load_request',b'active\n');m.tick(1000)
    assert '67.5%' in names() and m.files[key(saved)]==b'preserve'

    # Verify a P67-only deployment can be removed before exercising the
    # common catalog's continuous list and card transition anchors.
    if not n67:
        radio = next(item for item in packages if item['id']=='bluetooth_name')
        request(radio, 'disable_request', b'disabled\n')
        assert key(radio['published']) not in m.files
    # Screen cover shares the Tools page; one switch drives the host palm tail.
    m.mount(3)
    m.select('遮盖熄屏')
    assert '关闭遮盖熄屏' in names(), names()
    def cover_card():
        card, = (node['parent'] for node in m.nodes.values() if node['text'] == '关闭遮盖熄屏')
        return card

    def cover_knob_x():
        card = cover_card()
        track, = (handle for handle, node in m.nodes.items()
                  if node['parent'] == card and node.get('size') == (76, 46))
        knob, = (node for node in m.nodes.values() if node['parent'] == track)
        return knob['style'][7]

    palm = 0x200B5CA2 if n67 else 0x2013F43A
    assert m.cpu.mem_read(palm,1)==b'\x01'
    before = cover_card()
    m.click(before)
    assert cover_card() == before
    m.frame()
    assert cover_card() != before
    assert m.cpu.mem_read(palm,1)==b'\x00'
    assert cover_knob_x() == 5
    m.frame(64)
    before_reversal = cover_knob_x()
    assert 5 < before_reversal < 35
    m.select('关闭遮盖熄屏')
    assert cover_knob_x() == before_reversal
    m.frame(4_000)
    assert m.cpu.mem_read(palm,1)==b'\x01' and cover_knob_x() == 5
    m.select('关闭遮盖熄屏')
    assert m.advance()==1_000_000
    assert m.files[key('/data/chaos/disable-touch-palm.cfg')]==b'\x01'

    def under_root(node, root):
        while node in m.nodes:
            if m.nodes[node]['flags'] & 1:
                return False
            if node == root:
                return True
            node = m.nodes[node]['parent']
        return False

    def tap_label(root, title, period=250):
        targets = [node['parent'] for handle, node in m.nodes.items()
                   if node['text'].replace('\n', '') == title and under_root(handle, root)
                   and m.nodes[node['parent']]['events']]
        assert len(targets) == 1, (title, names())
        m.click(targets[0])
        m.tick(period)

    def find_module(root, title):
        assert any(node['text'].replace('\n', '') == title and under_root(handle, root)
                   for handle, node in m.nodes.items()), (title, names())
        assert not {'上一页', '下一页'} & names()

    def visible_surface(root):
        surface, = (handle for handle, node in m.nodes.items()
                    if node.get('size') == (336, 480) and node['parent'] in m.nodes
                    and m.nodes[node['parent']]['parent'] == root and under_root(handle, root))
        return surface

    def matched_overlay(root):
        overlay, = (handle for handle, node in m.nodes.items()
                    if node['parent'] == root and node.get('size') == (336, 400))
        card, = (handle for handle, node in m.nodes.items() if node['parent'] == overlay)
        return overlay, card

    def tap_back_on(root):
        back_button, = (handle for handle, node in m.nodes.items()
                        if node.get('size') == (72, 72) and node['events']
                        and under_root(handle, root))
        m.click(back_button)
        m.tick(16)

    pause(0)
    # These cases mount individual page descriptors to test their lifecycle.
    # End the launcher activity first so the live router owns no visible page.
    m.call(m.words(m.pages[0]+(96 if n67 else 100))[0],m.pages[0])
    settings = m.mount(1)
    tap_label(settings, '模块管理')
    assert m.navigation[-1] & 0xffff == 7
    pause(1)
    management = m.mount(7)
    assert {'模块管理', '已启用'} <= names()
    manager_surface = visible_surface(management)
    title, = (handle for handle, node in m.nodes.items()
              if node['text'] == '模块管理' and under_root(handle, manager_surface))
    title_y = m.nodes[title]['style'].get(8, 0)

    def canvas_y(handle):
        node = m.nodes[handle]
        clip = m.nodes[node['parent']]
        offset = struct.unpack('<i', struct.pack('<I', node['style'][8]))[0]
        return offset + clip['style'][8]

    # The former second page is already present in the same native list.
    assert not {'上一页', '下一页'} & names()
    assert under_root(title, manager_surface) and m.nodes[title]['style'].get(8, 0) == title_y
    resource_label = resources['name']
    find_module(management, resource_label)
    original_list = visible_surface(management)
    list_card, = (node['parent'] for handle, node in m.nodes.items()
                  if node['text'].replace('\n', '') == resource_label
                  and under_root(handle, original_list))
    list_content = m.nodes[list_card]['parent']
    scroll = max(0, m.nodes[list_card]['style'][8] - 206)
    m.nodes[list_content]['scroll_y'] = scroll
    original_y = m.nodes[list_card]['style'][8] - scroll - 80
    tap_label(management, resource_label, period=16)
    overlay, proxy = matched_overlay(management)
    assert visible_surface(management) == original_list
    assert m.nodes[proxy]['style'][8] == original_y
    assert m.nodes[proxy]['size'] == m.nodes[list_card]['size']
    assert m.nodes[list_card]['style'][33] == 0
    m.frame(64)
    assert m.nodes[proxy]['style'][8] != original_y and 0 < m.nodes[overlay]['style'][33] < 230
    m.frame(32)
    assert m.nodes[overlay]['style'][33] == 255
    current_y = m.nodes[proxy]['style'][8]
    tap_back_on(visible_surface(management))
    assert matched_overlay(management) == (overlay, proxy)
    assert m.nodes[proxy]['style'][8] == current_y
    m.frame(4_000)
    assert visible_surface(management) == original_list
    assert overlay not in m.nodes and m.nodes[list_card]['style'][33] == 255
    assert m.nodes[list_content]['scroll_y'] == scroll

    tap_label(management, resource_label, period=16)
    m.frame(4_000)
    detail_surface = visible_surface(management)
    assert detail_surface != original_list and m.nodes[original_list]['flags'] & 1
    tap_back_on(detail_surface)
    overlay, proxy = matched_overlay(management)
    assert m.nodes[proxy]['style'][8] == 120
    m.frame(4_000)
    assert visible_surface(management) == original_list
    assert detail_surface not in m.nodes and overlay not in m.nodes
    assert m.nodes[list_content]['scroll_y'] == scroll

    tap_label(management, resource_label, period=16)
    m.frame(160)
    assert matched_overlay(management)
    assert visible_surface(management) != original_list
    toggle, = (node['parent'] for handle, node in m.nodes.items()
               if node['text'] == '开启' and under_root(handle, management))
    track, = (handle for handle, node in m.nodes.items()
              if node['parent'] == toggle and node.get('size') == (76, 46))
    enabled_color = m.nodes[track]['style'][32]

    if not n67:
        # Fail a real stop request after the knob has begun sliding. The page
        # must retain the same switch while the actual state takes it back on.
        m.fail_deactivate = True
        tap_label(management, '开启')
        assert not any(node['parent'] == management and node.get('size') == (336, 400)
                       for node in m.nodes.values())
        m.frame(64)
        assert m.nodes[track]['style'][32] != enabled_color
        assert not m.nodes[toggle]['flags'] & 2
        assert m.advance() == 1_000_000
        m.tick(150)
        assert m.advance() == 1_000_000
        m.tick(250)
        assert detail_status('停用失败，可重试')
        m.frame(4_000)
        assert m.nodes[track]['style'][32] == enabled_color
        assert m.nodes[toggle]['flags'] & 2
        m.fail_deactivate = False

    # Closing from the watch keeps the verified deployment so the same switch
    # can turn the module back on without a phone delivery.
    tap_label(management, '开启')
    assert detail_status('正在处理')
    m.frame(64)
    assert m.nodes[track]['style'][32] != enabled_color
    assert m.advance() == 1_000_000
    m.tick(150)
    assert m.advance() == 1_000_000
    m.tick(250)
    assert detail_status('未启用'), names()
    m.frame(4_000)
    disabled_color = m.nodes[track]['style'][32]
    assert disabled_color != enabled_color and m.nodes[toggle]['flags'] & 2
    assert key(resources['published']) in m.files
    assert key(resources['module_path']) in m.files
    assert b'resource_monitor inactive_with_files' in m.files[key('/data/chaos/cube.status')]
    assert m.files[key(saved)] == b'preserve'

    tap_label(management, '开启')
    assert detail_status('正在处理')
    assert m.advance() == 1_000_000
    # A worker tick may arrive before the UI owner applies the queued activation.
    # The switch must not treat its own request as cancelled.
    assert m.advance() == 1_000_000
    assert detail_status('正在处理'), names()
    m.tick(150)
    assert m.advance() == 1_000_000
    m.tick(250)
    assert detail_status('启用'), names()
    m.frame(4_000)
    assert m.nodes[track]['style'][32] == enabled_color
    assert b'resource_monitor active' in m.files[key('/data/chaos/cube.status')]

    # Releasing the space uses the shared Figma 40:423 delete page: the trash
    # button confirms, the header back cancels.
    def boxes():
        return {node['style'].get(7): node['style'].get(8) for handle, node in m.nodes.items()
                if node['events'] and node.get('size') == (72, 72)
                and under_root(handle, management)}

    def tap_box(x):
        surface = visible_surface(management)
        pointer, = (handle for handle, node in m.nodes.items()
                    if node['events'] and node.get('size') == (72, 72)
                    and node['style'].get(7) == x and under_root(handle, surface))
        m.click(pointer)
        m.tick(250)
        m.frame(4_000)

    tap_label(management, '删除模块')
    prompt, = (node for node in m.nodes.values() if node['text'] == '确认删除吗')
    confirm_surface = prompt['parent']
    assert m.nodes[confirm_surface]['style'][7] == 336
    assert m.nodes[confirm_surface]['style'][8] == 0
    m.frame(80)
    assert 0 < m.nodes[confirm_surface]['style'][7] < 336
    m.frame(4_000)
    assert '确认删除吗' in names() and resource_label in names(), names()
    # The delete frame keeps its full-page coordinates: the trash button shares
    # the header row with the back button instead of being pushed down.
    row = boxes()
    assert row[6] == row[258] and row[258] < 100, row
    name_y, = (node['style'].get(8) for handle, node in m.nodes.items()
               if node['text'].replace('\n', '') == resource_label
               and under_root(handle, management))
    assert 300 < name_y < 420, name_y
    tap_box(6)
    assert '确认删除吗' not in names() and '开启' in names(), names()
    assert m.advance() == 1_000_000 and key(resources['published']) in m.files

    tap_label(management, '删除模块')
    pause(7)
    assert not any(timer[1] == 250 for timer in m.timers.values())
    resume(7)
    assert '确认删除吗' not in names()

    if not n67:
        m.fail_deactivate = True
        tap_label(management, '删除模块')
        m.frame(4_000)
        tap_box(258)
        assert m.advance() == 1_000_000
        m.tick(150)
        assert m.advance() == 1_000_000
        m.tick(250)
        assert detail_status('停用失败，可重试')
        assert key(resources['published']) in m.files
        assert m.files[key(saved)] == b'preserve'
        m.fail_deactivate = False

    tap_label(management, '删除模块')
    m.frame(4_000)
    tap_box(258)
    assert detail_status('正在处理')
    assert m.advance() == 1_000_000
    m.tick(150)
    assert m.advance() == 1_000_000
    m.tick(250)
    # The deleted module leaves the list; no placeholder row or page remains.
    assert list_card in m.nodes and not m.nodes[list_card]['flags'] & 2
    m.frame(64)
    assert 0 < m.nodes[list_card]['style'][33] < 255
    m.frame(4_000)
    assert list_card not in m.nodes
    assert resource_label not in names(), names()
    assert '开启' not in names() and '模块管理' in names()
    assert visible_surface(management) == original_list
    assert m.nodes[list_content]['scroll_y'] == scroll
    assert key(resources['published']) not in m.files and key(resources['module_path']) not in m.files
    assert key(resources['disable_request']) not in m.files
    assert m.files[key(resources['load_result'])] == b'active\n'
    assert m.files[key(resources['enabled_path'])] == b'0'
    assert m.files[key(saved)] == b'preserve'

    token = b'0123456789abcdef'
    put(resources['disable_request'], token + b'\n')
    assert m.files[key(resources['load_result'])] == b'active\n'
    if not n67:
        m.unlink_failures.add(key(resources['published']))
    assert m.advance() == 1_000_000
    m.tick(150)
    assert m.advance() == 1_000_000
    m.tick(250)
    if not n67:
        find_module(management, resource_label)
        assert '正在回收部署空间' in names(), names()
        assert m.files[key(resources['load_result'])].startswith(token + b' '), m.files[key(resources['load_result'])]
        assert m.files[key(saved)] == b'preserve'
        m.unlink_failures.remove(key(resources['published']))
        assert m.advance() == 1_000_000
        m.tick(250)
    m.frame(4_000)
    assert resource_label not in names(), names()
    assert key(resources['disable_request']) not in m.files
    assert m.files[key(resources['load_result'])] == token + b' disabled\n'
    assert b'file_management active' in m.files[key('/data/chaos/cube.status')]

    # A delivery returns the module to the list and the switch starts it again.
    put(resources['inbox'], archives[resources['id']])
    assert m.advance() == 1_000_000
    request(resources, 'load_request', b'active\n')
    m.tick(250)
    m.frame(4_000)
    find_module(management, resource_label)
    assert resource_label in names() and '已启用' in names(), names()
    assert m.files[key(saved)] == b'preserve'

    # The module preceding this card leaves during a phone update. Observe the
    # native card at the same pixel before the next frame, en route, and settled.
    nsh = next(item for item in packages if item['id'] == 'nsh_terminal')
    resource_card, = (node['parent'] for handle, node in m.nodes.items()
                      if node['text'].replace('\n', '') == resource_label
                      and under_root(handle, original_list))
    previous_y = m.nodes[resource_card]['style'][8]
    request(nsh, 'disable_request', b'disabled\n')
    m.tick(250)
    assert m.nodes[resource_card]['style'][8] == previous_y
    m.frame(64)
    partial_y = m.nodes[resource_card]['style'][8]
    assert 86 < partial_y < previous_y
    assert m.nodes[list_content]['scroll_y'] == scroll
    m.frame(4_000)
    final_y = m.nodes[resource_card]['style'][8]
    assert 86 <= final_y < partial_y
    assert visible_surface(management) == original_list
    assert m.nodes[list_content]['scroll_y'] == scroll

    put(nsh['inbox'], archives[nsh['id']])
    assert m.advance() == 1_000_000
    request(nsh, 'load_request', b'active\n')
    m.tick(250)
    assert m.nodes[resource_card]['style'][8] == final_y
    m.frame(64)
    assert final_y < m.nodes[resource_card]['style'][8] < previous_y
    # Pause while moving. Resume keeps the list and doesn't replay the motion
    # or allow an old timer to act on its retained objects.
    pause(7)
    assert not any(timer[1] in (1, 8, 15, 16) for timer in m.timers.values())
    assert m.nodes[resource_card]['style'][8] == previous_y
    resume(7)
    assert visible_surface(management) == original_list
    assert m.nodes[list_content]['scroll_y'] == scroll

    m.directories.add(key('/data/chaos'))
    preview = key('/data/photos/note.txt')
    m.files[preview] = b'keep until confirmed\n' * 25
    pause(7)
    browser = m.mount(3)

    def browser_tap(title, settle=True):
        tap_label(browser, title, 150)
        if settle:
            m.frame(4_000)

    def browser_back():
        button, = (handle for handle, node in m.nodes.items()
                   if node['events'] and node.get('size') == (72, 72) and under_root(handle, browser))
        m.click(button)
        m.tick(150)
        m.frame(4_000)

    def browser_labels():
        return {node['text'].replace('\n', '') for handle, node in m.nodes.items()
                if node['text'] and under_root(handle, browser)}

    def browser_content():
        return [node for handle, node in m.nodes.items()
                if node.get('scroll_dir') == 12 and under_root(handle, browser)][-1]

    def browser_scrim():
        scrim, = (handle for handle, node in m.nodes.items()
                   if node.get('size') == (336, 480)
                   and node.get('scroll_dir') is None
                   and node['style'].get(33) in range(149)
                   and not any(child['parent'] == handle for child in m.nodes.values())
                   and m.nodes[node['parent']]['style'].get(33) == 255
                   and under_root(handle, browser))
        assert not m.nodes[scrim]['flags'] & (2 | 16 | 0x4000)
        return scrim

    browser_tap('系统关于界面')
    assert {'设备名称', '手环型号', '手环系统', 'OS版本'} <= browser_labels()
    browser_back()

    browser_tap('文件管理')
    browser_tap('刷新')
    for index in range(42):
        m.directories.add(key(f'/data/zz-motion-{index:02}'))
    browser_tap('刷新')
    assert not {'上一页', '下一页'} & browser_labels()
    viewport = browser_content()
    handle, = (h for h, node in m.nodes.items() if node is viewport)

    def window_rows():
        return {node['text']: node['parent'] for h, node in m.nodes.items()
                if node['text'] and node['text'].startswith('zz-motion-')
                and under_root(h, handle)}

    def move_to_edge(y, remaining):
        rows = window_rows()
        viewport.update(scroll_y=y, scroll_bottom=remaining)
        m.event(handle, 11 if n67 else 12)
        assert rows == window_rows()  # Native dispatch never edits its own tree.
        m.frame()
        assert browser_content() is viewport and canvas_y(viewport['parent']) == 0
        # New cards are appended to the list. The thumb is above the whole
        # list, even after both directions of recycling and scroll correction.
        siblings = [h for h, node in m.nodes.items() if node['parent'] == viewport['parent']]
        track, = [h for h in siblings if m.nodes[h]['flags'] & 0x40000]
        assert siblings.index(handle) < siblings.index(track)
        assert m.nodes[track]['size'] == (14, 86)
        assert not {'上一页', '下一页'} & browser_labels()
        assert not m.handles

    # Reverse before the scheduled refill. A stale bottom event must not
    # advance the provider when the finger has already returned to mid-list.
    first = window_rows()
    viewport.update(scroll_y=2600, scroll_bottom=70)
    m.event(handle, 11 if n67 else 12)
    viewport.update(scroll_y=1100, scroll_bottom=1300)
    m.frame()
    assert window_rows() == first
    assert 11 <= len(first) <= 24, first
    anchor = first[sorted(first)[-4]]
    y = m.nodes[anchor]['style'][8] - 40
    move_to_edge(y, 90)
    second = window_rows()
    assert len(second) <= 24 and max(second) > max(first), (first, second)
    assert anchor in second.values()
    assert m.nodes[anchor]['style'][8] - viewport['scroll_y'] == 40
    # Reach the final partial batch, then reverse over every recycled slot.
    steps = 0
    while 'zz-motion-41' not in window_rows():
        steps += 1
        assert steps <= 5
        move_to_edge(2600, 80)
        assert len(window_rows()) <= 24
    last = window_rows()
    move_to_edge(2200, 0)
    assert window_rows() == last
    for _ in range(steps):
        move_to_edge(350, 2000)
    assert window_rows().keys() == second.keys()
    anchor = window_rows()[sorted(second)[0]]
    offset = m.nodes[anchor]['style'][8] - 350
    move_to_edge(350, 2000)
    assert window_rows().keys() == first.keys()
    assert m.nodes[anchor]['style'][8] - viewport['scroll_y'] == offset
    browser_content()['scroll_y'] = 172
    browser_tap('zz-motion-10')
    assert '/data/zz-motion-10' in browser_labels()
    assert browser_content().get('scroll_y', 0) == 0
    browser_back()
    assert 'zz-motion-10' in browser_labels()
    assert browser_content()['scroll_y'] == 172
    browser_tap('刷新')
    assert 'zz-motion-10' in browser_labels()
    assert browser_content()['scroll_y'] == 172
    m.directories.remove(key('/data/zz-motion-10'))
    browser_tap('zz-motion-10')
    assert '读取失败' in browser_labels() and '/data' in browser_labels()
    assert browser_content()['scroll_y'] == 172
    assert sum(node.get('scroll_dir') == 12 and under_root(handle, browser)
               for handle, node in m.nodes.items()) == 1
    assert not {'上一页', '下一页'} & browser_labels()
    browser_tap('photos')
    browser_content()['scroll_y'] = 81
    browser_tap('note.txt', settle=False)
    assert browser_content().get('scroll_y', 0) == 0
    scrim = browser_scrim()
    assert m.nodes[scrim]['style'][33] == 0
    m.frame(80)
    assert 0 < m.nodes[scrim]['style'][33] < 148
    m.frame(4_000)
    browser_content()['scroll_y'] = 206
    browser_tap('查看文件(文本)')
    assert scrim not in m.nodes
    assert any(label.startswith('偏移 0x') for label in browser_labels()), browser_labels()
    content = browser_content()
    canvas = m.nodes[content['parent']]
    clip = m.nodes[canvas['parent']]
    assert content['size'] == canvas['size'] == clip['size'] == (336, 480)
    assert content['style'][8] == clip['style'][8] == 0
    siblings = [handle for handle, node in m.nodes.items() if node['parent'] == clip['parent']]
    fade, = (handle for handle in siblings if m.nodes[handle].get('size') == (336, 102))
    assert m.nodes[fade]['style'][33] == 0
    assert not m.nodes[fade]['flags'] & (2 | 16 | 0x4000)
    image, = (node for node in m.nodes.values() if node['parent'] == fade)
    assert not image['flags'] & (2 | 16 | 0x4000)
    back, = (handle for handle in siblings if m.nodes[handle].get('size') == (72, 72)
             and m.nodes[handle]['events'])
    assert siblings.index(canvas['parent']) < siblings.index(fade) < siblings.index(back)
    browser_tap('下一页')
    assert any('0x00000100' in label for label in browser_labels()), browser_labels()
    browser_tap('上一页', settle=False)
    current = browser_content()['parent']
    for elapsed in (0, 80):
        if elapsed:
            m.frame(elapsed)
        assert m.nodes[m.nodes[current]['parent']]['size'] == (336, 480)
        assert canvas_y(current) == 0 and m.nodes[current]['style'][7] == 0
        assert sum(node.get('scroll_dir') == 12 and under_root(h, browser)
                   for h, node in m.nodes.items()) == 1
    m.frame(4_000)
    browser_back()
    assert browser_content()['scroll_y'] == 206
    browser_back()
    assert browser_content()['scroll_y'] == 81
    assert scrim not in m.nodes
    browser_tap('note.txt')
    assert browser_content().get('scroll_y', 0) == 0
    assert not m.handles
    print(report['target_id']+': official modules, watch management and file viewers passed.')


if __name__=='__main__':main()
