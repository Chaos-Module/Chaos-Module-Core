#!/usr/bin/env python3
"""Execute real Core and five Cube modules; GUI, VFS, RTC and PTY are models.

Separate run_*_firmware_checks probes cover original firmware instructions.
This probe exercises the production SDK bridges, callbacks and owner cleanup.
"""
import argparse
import hashlib
import json
import struct
import tomllib
from pathlib import Path
from unicorn import UC_HOOK_CODE
from unicorn.arm_const import *
from run_official_cube_checks import MultiCubeProbe
from run_motion_checks import N67MotionProbe

ROOT=Path(__file__).resolve().parents[1]

def verify(ap,build):
    report=json.loads((build/'build-report.json').read_text())
    assert hashlib.sha256(ap).hexdigest()==report['firmware_ap_sha256']
    n67=report['device_id']=='n67'
    selected=[p for p in report['cube_intake']['packages'] if p['id'] in
              ('keyboard','screen_flip','date_settings','time_settings','system_about','nsh_terminal','ultra_power_saver','bluetooth_name')]
    m=N67MotionProbe(ap,selected[0]['module_path']) if n67 else MultiCubeProbe(ap,report['cube_intake']['packages'])
    symbols={s['name']:s['address'] for path in (ROOT/'firmwares'/report['target_id']/'symbols').glob('*.toml')
             for s in tomllib.loads(path.read_text()).get('symbol',[])}
    callbacks={}
    def word(p,v):m.cpu.mem_write(p,struct.pack('<I',v))
    def signed(v):return v if v<0x80000000 else v-0x100000000
    def string(p):
        out=bytearray()
        while p:
            b=m.cpu.mem_read(p,1)[0]
            if not b:break
            out.append(b);p+=1
        return out.decode()
    def trap(cpu,address,size,data):
        if address in callbacks:
            value=callbacks[address](*(cpu.reg_read(r) for r in (UC_ARM_REG_R0,UC_ARM_REG_R1,UC_ARM_REG_R2,UC_ARM_REG_R3)))
            cpu.reg_write(UC_ARM_REG_R0,(value or 0)&0xffffffff)
            cpu.reg_write(UC_ARM_REG_PC,cpu.reg_read(UC_ARM_REG_LR))
    def stub(name,callback):
        addr=symbols[name]&~1
        if n67:m.functions.pop(addr,None)
        elif addr in m.services:
            m.services[addr]=lambda a,b,c,d:(callback(a,b,c,d) or 0)
            return
        fresh=addr not in callbacks
        callbacks[addr]=callback
        if fresh:m.cpu.hook_add(UC_HOOK_CODE,trap,begin=addr,end=addr)
    # Existing models delegate only the explicit new hardware leaves below;
    # all production Core and module instructions continue unchanged.
    if n67:
        m.regions={0,1,2,3}
        assert m.stage({'n67-stage1.bin':(build/'assets/n67-stage1.bin').read_bytes()},
                       (build/'assets/chaos_core.n67b').read_bytes())[0]==0
        m.phase='ui';m.owner(True);m.cpu.mem_write(0x20003000,b'R')
        assert m.call(m.words(m.driver+12)[0],0,0x20003000,1)==1
        assert m.advance()==1_000_000
    else:m.boot((build/'chaos_core.ko').read_bytes())
    m.worker_instruction_budget=300_000_000
    key=(lambda s:s) if n67 else (lambda s:s.encode())
    def request(ident,operation,result=b'active\n'):
        p=next(p for p in selected if p['id']==ident)
        m.files[key(p[operation])]=b'1';assert m.advance()==1_000_000
        m.tick(150);assert m.advance()==1_000_000
        assert m.files[key(p['load_result'])]==result,(ident,m.files[key(p['load_result'])])
    for p in selected:m.files[key(p['inbox'])]=(build/p['artifact']).read_bytes()
    assert m.advance()==1_000_000
    for p in selected:request(p['id'],'load_request')
    # Stable time model, deliberately separate from RTC-driver instruction test.
    calendar=[2024,2,29,9,28,15];rtc=[]
    def convert(epoch,out,*_):
        sec,minute,hour,day,month,year=calendar[5],calendar[4],calendar[3],calendar[2],calendar[1]-1,calendar[0]-1900
        m.cpu.mem_write(out,struct.pack('<11i',sec,minute,hour,day,month,year,4,59,0,0,0));return out
    stub('calendar_localtime',convert);stub('calendar_gmtime',convert)
    # Names in generated calendar tables intentionally retain native naming.
    root=m.mount(3)
    def under(h):
        while h in m.nodes:
            if m.nodes[h]['flags'] & 1:return False
            if h==root:return True
            h=m.nodes[h]['parent']
        return False
    def texts():return {n['text'].replace('\n','') for h,n in m.nodes.items() if under(h)}
    def tap(title):
        targets=[n['parent'] for h,n in m.nodes.items() if under(h) and n['text'].replace('\n','')==title
                 and m.nodes[n['parent']]['events']]
        assert len(targets)==1,(title,texts())
        if n67:m.owner(True)
        m.click(targets[0]);m.tick(150);m.frame(4_000)
    m.select=tap
    def confirm():
        button,=[h for h,n in m.nodes.items() if under(h) and n['events']
                 and n.get('size')==(72,72) and n['style'].get(7)==258]
        m.click(button);m.tick(150);m.frame(4_000)
    def back():
        button,=[h for h,n in m.nodes.items() if under(h) and n['events'] and n.get('size')==(72,72) and n['style'].get(7)==6]
        m.click(button);m.tick(150);m.frame(4_000)
    def erase(count):
        for _ in range(count):
            button,=[h for h,n in m.nodes.items() if under(h) and n['events'] and n.get('size')==(106,64)
                     and n['style'].get(7)==224 and n['style'].get(8)==201]
            m.click(button);m.tick(150);m.frame(4_000)
    # RTC file does not exist in ordinary VFS; model only that fd's native IO.
    old_open=m.open if not n67 else None
    fail_config=False
    def open_extra(path,flags,mode=0,*_):
        name=string(path)
        if name=='/dev/rtc0':return 70
        if name.endswith('/config.bin') or name.endswith('/config.new'):
            k=key(name)
            if flags&2:m.files[k]=b''
            if k not in m.files:return -2
            m.handles[71]=[k,0] if n67 else (k,0);return 71
        if n67:
            # Leave all ordinary paths to the existing modeled VFS.
            raise AssertionError(name)
        return old_open(path,flags)
    # P67 callbacks already route virtual dispatch through m.open; for N67
    # handle only the additional paths then delegate to its existing hook.
    if not n67:
        m.open=open_extra
        m.services[symbols['nuttx_open']&~1]=lambda a,b,c:open_extra(a,b,c)
    original_n67_hook=m.hook if n67 else None
    if n67:
        def io_hook(cpu,address,size,data):
            a,b,c,d=m.args();name=m.functions.get(address)
            if name=='nuttx_open' and (string(a)=='/dev/rtc0' or string(a).endswith(('/config.bin','/config.new'))):return m.ret(open_extra(a,b,c))
            if name=='nuttx_close' and a==70:return m.ret(0)
            if name=='nuttx_rename' and string(b).endswith('/config.bin') and fail_config:return m.ret(-5)
            if name=='nuttx_mkdir' and m.phase=='ui':
                path=string(a)
                if path in m.directories:word(m.errno,17);return m.ret(-1)
                m.directories.add(path);return m.ret(0)
            return original_n67_hook(cpu,address,size,data)
        # Existing code hooks hold the original bound method. Replace open,
        # close and mkdir through stubs instead, delegating ordinary paths.
        for name in ('nuttx_open','nuttx_close','nuttx_mkdir','nuttx_rename'):
            address=symbols[name]&~1
            def make_callback(name,address):
                def callback(a,b,c,d):
                    m.functions[address]=name
                    io_hook(m.cpu,address,0,None)
                    m.functions.pop(address)
                    return signed(m.cpu.reg_read(UC_ARM_REG_R0))
                return callback
            stub(name,make_callback(name,address))
    else:
        close=m.close
        m.services[symbols['nuttx_close']&~1]=lambda fd:0 if fd==70 else close(fd)
        mkdir=m.mkdir
        def mk(path,mode):
            if not m.ui_phase:return mkdir(path,mode)
            name=key(string(path))
            if name in m.directories:word(0x21000200,17);return -1
            m.directories.add(name);return 0
        m.services[symbols['nuttx_mkdir']&~1]=mk
        for p in selected:m.managed.add(key(p['settings_directory']+'/config.new'))
        rename=m.rename
        def rename_config(source,target):
            src,dst=key(string(source)),key(string(target))
            if src.endswith(b'/config.new'):
                if fail_config:return -5
                m.files[dst]=m.files.pop(src);return 0
            return rename(source,target)
        m.services[symbols['nuttx_rename']&~1]=rename_config
    def ioctl(fd,req,arg,*_):
        assert fd==70 and req==0x1902
        rtc.append(struct.unpack('<11i',m.cpu.mem_read(arg,44)));return 0
    stub('nuttx_ioctl',ioctl)
    if not n67:
        radio = next(p for p in selected if p['id']=='bluetooth_name')
        worker = []
        adapter = [b'Stock']
        clients = []
        def radio_spawn(name,entry,actions,attr):
            assert string(name)=='chaos.name' and not worker and actions==0
            worker.append(entry)
            return 91
        def radio_open(*_):
            assert not m.ui_phase and not clients
            clients.append(0x2001b000)
            return clients[0]
        def radio_read(client,out,cap,*_):
            assert client==clients[0] and cap==64 and not m.ui_phase
            m.cpu.mem_write(out,adapter[0].ljust(64,b'\0'))
        def radio_write(client,name,*_):
            assert client==clients[0] and not m.ui_phase
            adapter[0]=string(name).encode()
            return 0
        def radio_close(client,*_):
            assert client==clients.pop()
        def finish_radio():
            assert len(worker)==1
            m.ui_phase=False
            assert m.call(worker.pop(),0,0)==0 and not clients
            m.tick(150);m.frame(4000)
        stub('nuttx_task_spawn',radio_spawn)
        stub('bt_client_create',radio_open)
        stub('bt_client_destroy',radio_close)
        stub('bt_local_name_get',radio_read)
        stub('bt_local_name_set',radio_write)
        tap('设备蓝牙名称')
        assert '处理中' in texts()
        finish_radio()
        assert 'Stock' in texts()
        back()
        request('bluetooth_name','disable_request',b'disabled\n')
        m.files[key(radio['inbox'])]=(build/radio['artifact']).read_bytes()
        m.files[key(radio['settings_directory']+'/config.bin')]=b'\x01\x04Band'
        assert m.advance()==1_000_000
        request('bluetooth_name','load_request')
        finish_radio()
        assert adapter[0]==b'Band'
        root=m.mount(3);tap('设备蓝牙名称')
        assert 'Band' in texts()
        tap('自定义名称');finish_radio()
        assert adapter[0]==b'Stock'
        tap('自定义名称');finish_radio()
        assert adapter[0]==b'Band'
        tap('恢复设备名称');finish_radio()
        assert adapter[0]==b'Stock'
        back()
    else:
        assert '设备蓝牙名称' not in texts()
    power=next(p for p in selected if p['id']=='ultra_power_saver')
    preference=key(power['settings_directory']+'/config.bin')
    tap('省电模式')
    fail_config=True
    tap('极致省电模式')
    assert '设置失败' in texts() and preference not in m.files
    fail_config=False
    tap('极致省电模式')
    assert m.files[preference]==b'\x01'
    # A queued phone status request waits for the fifth idle poll.
    status=key('/data/chaos/cube.status.request')
    m.files[status]=b'0123456789abcdef\n'
    for _ in range(4):
        assert m.advance()==1_000_000 and status in m.files
    assert m.advance()==1_000_000 and status not in m.files
    m.tick(150)  # Return to the UI owner after running the worker.
    tap('极致省电模式')
    assert m.files[preference]==b'\x00'
    m.files[status]=b'0123456789abcdef\n'
    assert m.advance()==1_000_000 and status not in m.files
    m.tick(150)  # Return to the UI owner after running the worker.
    back()
    tap('日期设置');assert '02/29' in texts();tap('设置日期');erase(4)
    for d in '1029':tap(d)
    confirm();assert len(rtc)==1
    tap('设置日期');erase(4)
    for d in '0230':tap(d)
    confirm();assert len(rtc)==1 and '输入无效' in texts()
    back();tap('时间设置');assert '09:28' in texts();tap('设置时间');erase(4)
    for d in '1530':tap(d)
    confirm();assert len(rtc)==2
    back()
    # Rotation model exposes only physical refresh leaves. Core owns/restores.
    disp,driver=0x20018000,0x20019000
    word(disp,driver)
    if n67:
        word(symbols['display_default_slot'],disp)
        updates=[]
        symbols['test_driver_update']=symbols['display_obj_invalidate']+0x100
        stub('test_driver_update',lambda p,*_:updates.append(p))
        word(driver+0x44,symbols['test_driver_update'])
    else:
        stub('display_get_default',lambda *_:disp)
        stub('display_get_rotation',lambda *_:m.cpu.mem_read(disp+0x2f4,1)[0]>>1&3)
        stub('display_set_rotation',lambda p,r,*_:m.cpu.mem_write(p+0x2f4,bytes([r<<1])))
    tap('屏幕翻转');tap('屏幕翻转')
    assert (m.cpu.mem_read(driver+16 if n67 else disp+0x2f4,1)[0]>>(4 if n67 else 1))&3==2
    if n67:assert updates==[driver]
    request('screen_flip','disable_request',b'disabled\n')
    if n67:assert updates==[driver,driver]
    assert (m.cpu.mem_read(driver+16 if n67 else disp+0x2f4,1)[0]>>(4 if n67 else 1))&3==0
    # Restore the stock descriptor image (the generic firmware models start
    # most RAM at zero). Check original callbacks against exact AP bytes.
    descriptor=symbols['native_about_descriptor'];create_offset=72 if n67 else 76;signal_offset=48 if n67 else 52
    offset=0x75fb3c if n67 else 0xd0e6a8
    record=ap[offset:offset+(112 if n67 else 116)]
    assert struct.unpack_from('<I',record,create_offset)[0]==symbols['native_about_create']
    assert struct.unpack_from('<I',record,signal_offset)[0]==symbols['native_about_signal']
    m.cpu.mem_write(descriptor,record)
    root=m.mount(3);tap('系统关于界面');tap('设备名称')
    desired_name='小米手环11 Pro 陶瓷版'
    # Every long option must be fully wrapped and the next row must start
    # after its real height. Checked circles get their own horizontal space.
    cards=sorted((n['style'][8],h,n) for h,n in m.nodes.items() if under(h)
                 and n['events'] and n.get('size',(0,0))[0]==324)
    assert len(cards)==6
    for (y,handle,node),(following,_,_) in zip(cards,cards[1:]):
        assert following==y+node['size'][1]+10
    for title in ('小米手环10 Pro 陶瓷版','小米手环11 Pro 陶瓷版'):
        legend,=[n for h,n in m.nodes.items() if under(h) and n['text'].replace('\n','')==title]
        card=m.nodes[legend['parent']]
        assert '\n' in legend['text'] and legend['size'][0]==236
        assert card['size'][1]>=132 and legend['size'][1]+48<=card['size'][1]
    tap(desired_name)
    about=next(p for p in selected if p['id']=='system_about')
    assert key(about['settings_directory']+'/config.bin') in m.files
    saved=m.files[key(about['settings_directory']+'/config.bin')]
    fail_config=True;tap('小米手环10 Pro');fail_config=False
    assert '设置失败' in texts() and m.files[key(about['settings_directory']+'/config.bin')]==saved
    back();tap('手环型号');tap('M2553B1');back()
    tap('手环系统');tap('HarmonyOS');back();tap('OS版本');tap('4.103.022')
    assert m.words(descriptor+create_offset)[0]!=symbols['native_about_create']
    labels=[]
    native_root=m.node('native-about',0)
    native_base=symbols['native_about_name_slot']-0x10
    native_groups=(0x14,0x1c,0x24,0x30,0x40) if n67 else (0x14,0x2c,0x24,0x1c,0x44)
    native_offsets=[0xc,0x10]+[offset for title in native_groups for offset in (title,title+4)]
    if n67:native_offsets.append(0x48)
    def create_native(*_):
        labels.clear()
        word(descriptor+(44 if n67 else 48),native_root)
        for offset in native_offsets:
            label=m.node('native-label',native_root);labels.append(label)
            word(native_base+offset,label)
            m.nodes[label]['text']='stock'
            m.nodes[label]['size']=(304,42)
            m.nodes[label]['style'].update({7:16,8:10+len(labels)*62})
        if n67:m.nodes[labels[-1]]['size']=(336,80)
        if n67:
            word(symbols['native_about_content_slot'],native_root)
            word(symbols['native_about_last_slot'],labels[-1])
            m.cpu.mem_write(native_root+22,struct.pack('<h',100))
        return 0
    relative=[]
    def align_native(obj,anchor,alignment,x):
        assert alignment in (13,14) and x==0
        gap=struct.unpack('<i',m.cpu.mem_read(m.cpu.reg_read(UC_ARM_REG_SP),4))[0]
        relative.append((obj,anchor,alignment,gap))
        before=m.nodes[anchor];current=m.nodes[obj]
        y=before['style'][8]+before['size'][1]+gap
        current['style'].update({7:before['style'][7],8:y})
        if n67:
            m.cpu.mem_write(obj+22,struct.pack('<h',100+y))
            m.cpu.mem_write(obj+26,struct.pack('<h',100+y+current['size'][1]-1))
        return 0
    stub('native_about_align_to',align_native)
    if n67:stub('native_about_update_layout',lambda *_:0)
    def signal_native(*_):
        for label in labels:m.nodes[label]['text']='locale'
        return 0
    stub('native_about_create',create_native);stub('native_about_signal',signal_native)
    if n67:m.phase='ui';m.owner(True)
    else:m.ui_phase=True
    m.call(m.words(descriptor+create_offset)[0],descriptor,native_root,0)
    name_label=m.words(symbols['native_about_name_slot'])[0]
    assert m.nodes[name_label]['text']==desired_name[:-1]+'\n版'
    assert m.nodes[name_label]['size'][1]>=92
    def model_title_y():return m.nodes[m.words(native_base+0x14)[0]]['style'][8]
    assert model_title_y()==m.nodes[name_label]['style'][8]+m.nodes[name_label]['size'][1]+(15 if n67 else 20)
    assert m.nodes[m.words(symbols['native_about_model_slot'])[0]]['text']=='M2553B1'
    assert m.nodes[m.words(symbols['native_about_version_slot'])[0]]['text']=='4.103.022'
    if n67:
        footer=m.nodes[m.words(symbols['native_about_last_slot'])[0]]
        brand_y=footer['style'][8]+footer['size'][1]-1+20
        assert any(n['text']=='HarmonyOS' and m.nodes[n['parent']]['style'].get(8)==brand_y for n in m.nodes.values())
    else:assert m.nodes[m.words(symbols['native_about_system_slot'])[0]]['text']=='HarmonyOS'
    m.call(m.words(descriptor+signal_offset)[0],descriptor,0x12,0,0)
    assert m.nodes[name_label]['text']==desired_name[:-1]+'\n版'
    long_y=model_title_y()
    # A short value must shrink the same flow; repeated recreation and locale
    # callbacks must not accumulate offsets or leave the old multi-line gap.
    back();tap('设备名称');tap('三星note7')
    if n67:m.phase='ui';m.owner(True)
    else:m.ui_phase=True
    m.call(m.words(descriptor+create_offset)[0],descriptor,native_root,0)
    assert m.nodes[m.words(symbols['native_about_name_slot'])[0]]['size'][1]==50
    assert model_title_y()<long_y
    tap(desired_name)
    if n67:m.phase='ui';m.owner(True)
    else:m.ui_phase=True
    m.call(m.words(descriptor+create_offset)[0],descriptor,native_root,0)
    assert model_title_y()==long_y
    request('system_about','disable_request',b'disabled\n')
    assert m.words(descriptor+create_offset)[0]==symbols['native_about_create']
    assert m.words(descriptor+signal_offset)[0]==symbols['native_about_signal']
    # The local disable request is delete; settings survive and a new delivery
    # must recover the selection (watch close/enable is covered separately).
    assert key(about['settings_directory']+'/config.bin') in m.files
    m.files[key(about['inbox'])]=(build/about['artifact']).read_bytes()
    assert m.advance()==1_000_000
    request('system_about','load_request') # persisted selection reapplies on activate
    if n67:m.phase='ui';m.owner(True)
    else:m.ui_phase=True
    m.call(m.words(descriptor+create_offset)[0],descriptor,native_root,0)
    assert m.nodes[m.words(symbols['native_about_name_slot'])[0]]['text'].replace('\n','')==desired_name
    # Native task creation and PTY endpoints are explicit models. Execute the
    # real asynchronous worker and real shell adapter, with partial writes,
    # EOF, Ctrl-C, cooperative stop and restart against those boundaries.
    terminal_worker=[];shell_entry=[];tx=bytearray();rx=bytearray();eof=False;reaped=[]
    if not n67:
        class Handles(dict):
            def __missing__(self,fd):
                if fd==80:return (b'/dev/pty-model',0)
                raise KeyError(fd)
        m.handles=Handles(m.handles)
    def capture_worker(a,b,c,d):
        if n67:
            word(a,93);terminal_worker.append((c,d));return 0
        assert string(a)=='chaos.terminal' and c==0
        terminal_worker.append((b,0));return 93
    stub('nuttx_pthread_create' if n67 else 'nuttx_task_spawn',capture_worker)
    def task_spawn(name,entry,actions,attr):
        assert string(name)=='chaos.nsh'
        if report['target_id']=='p67-4.103.053':
            assert m.words(attr,2)==(4,100)
        else:
            assert m.cpu.mem_read(attr,2)==b'\x04\x64'
        assert m.words(attr+symbols['terminal_stack_offset'])[0]==32768
        chain=[];node=m.words(actions)[0]
        while node:
            node,kind,old,new=m.words(node,4);chain.append((kind,old,new))
        assert chain==[(2,81,0),(2,81,1),(2,81,2),(1,80,0),(1,81,0)]
        assert bytes(m.cpu.mem_read(m.cpu.reg_read(UC_ARM_REG_SP),8))==bytes(8)
        shell_entry.append(entry);return 42
    # P67 shares the symbol for worker and task_spawn: dispatch by name.
    if n67:stub('terminal_task_spawn',task_spawn)
    else:stub('terminal_task_spawn',lambda a,b,c,d:capture_worker(a,b,c,d) if string(a)=='chaos.terminal' else task_spawn(a,b,c,d))
    stub('terminal_attr_init',lambda p,*_:m.cpu.mem_write(p,bytes(28 if report['target_id']=='p67-4.103.053' else 20)))
    opened=open_extra
    def terminal_open(path,flags,mode=0,*_):
        name=string(path)
        if name.startswith('/dev/pt'):
            assert flags==0x403;return 80 if name=='/dev/ptmx' else 81
        return opened(path,flags,mode)
    if n67:
        old_cb=callbacks[symbols['nuttx_open']&~1]
        stub('nuttx_open',lambda a,b,c,d:terminal_open(a,b,c,d) if string(a).startswith('/dev/pt') else old_cb(a,b,c,d))
    else:m.services[symbols['nuttx_open']&~1]=lambda a,b,c:terminal_open(a,b,c)
    def terminal_ioctl(fd,req,arg,*_):
        if fd==70:return ioctl(fd,req,arg)
        assert fd==80
        if req==0x12b:word(arg,7)
        elif req==0x12c:assert arg==0
        elif req==0x30a:assert m.words(arg)[0]==1
        else:raise AssertionError(hex(req))
        return 0
    stub('nuttx_ioctl',terminal_ioctl)
    old_read=m.read if not n67 else None;old_write=m.write if not n67 else None;old_close=m.close if not n67 else None
    def term_read(fd,out,n,*_):
        if fd!=80:
            if n67:return n67_io('nuttx_read',fd,out,n)
            return old_read(fd,out,n)
        if not rx:return 0 if eof else -11
        count=min(n,len(rx));m.cpu.mem_write(out,bytes(rx[:count]));del rx[:count];return count
    def term_write(fd,buf,n,*_):
        if fd!=80:
            if n67:return n67_io('nuttx_write',fd,buf,n)
            return old_write(fd,buf,n)
        count=min(n,2);tx.extend(m.cpu.mem_read(buf,count));return count
    def term_close(fd,*_):
        if fd in (70,80,81):return 0
        if n67:return n67_io('nuttx_close',fd,0,0)
        return old_close(fd)
    def n67_io(name,a,b,c):
        address=symbols[name]&~1;m.functions[address]=name
        for r,v in zip((UC_ARM_REG_R0,UC_ARM_REG_R1,UC_ARM_REG_R2),(a,b,c)):m.cpu.reg_write(r,v)
        original_n67_hook(m.cpu,address,0,None);m.functions.pop(address,None)
        return signed(m.cpu.reg_read(UC_ARM_REG_R0))
    stub('nuttx_read',term_read);stub('nuttx_write',term_write);stub('nuttx_close',term_close)
    stub('terminal_waitpid',lambda pid,status,options,*_:reaped.append(pid) or pid)
    def sleep(us,*_):
        if us==20000:m.cpu.emu_stop();return 0
        if n67:return n67_io('nuttx_usleep',us,0,0)
        return m.sleep(us)
    stub('nuttx_usleep',sleep)
    root=m.mount(3);tap('NSH终端')
    assert any(n.get('size') == (324, 263) and n['style'].get(8) == 85
               for h, n in m.nodes.items() if under(h))
    pairs=[n for h,n in m.nodes.items() if under(h) and n['events'] and n.get('size')==(157,74)]
    assert len(pairs)==10 and {(n['style'][7],n['style'][8]) for n in pairs}=={(x,y+80) for x in (6,173) for y in (276,357,438,519,600)}
    # The backend must actually apply the new font, rather than silently
    # falling back to the label default on either target.
    font=0x3c600000+20*64 if n67 else symbols['style_misans_medium_20']
    assert any(n['style'].get(87)==font for h,n in m.nodes.items() if under(h))
    tap('开始/重开');assert len(terminal_worker)==1
    worker_context=None
    def step():
        nonlocal worker_context
        if n67:m.phase='worker';m.owner(False)
        else:m.ui_phase=False
        if worker_context:m.cpu.context_restore(worker_context);pc=m.cpu.reg_read(UC_ARM_REG_PC)
        else:
            entry,arg=terminal_worker[0];pc=entry
            m.cpu.reg_write(UC_ARM_REG_R0,arg);m.cpu.reg_write(UC_ARM_REG_SP,0x2016f000)
            m.cpu.reg_write(UC_ARM_REG_LR,0x20001001);m.cpu.reg_write(UC_ARM_REG_XPSR,0x1000000)
        m.cpu.emu_start(pc|1,0x20001000,count=1000000);worker_context=m.cpu.context_save()
    step();assert len(shell_entry)==1
    # Execute real shell adapter using a modeled stock console/session/exit.
    console=0x2001b000;exits=[];sigints=[]
    def new_console(interactive,*_):
        assert interactive==1;word(console+16,0x2001c001);word(console+symbols['terminal_exit_offset'],0x2001c005);return console
    stub('terminal_console_new',new_console)
    def run_console(obj,banner,argc,argv):
        assert obj==console and banner==1
        m.cpu.emu_stop();return 0
    stub('terminal_session',run_console)
    callbacks[0x2001c000]=lambda *_:0
    callbacks[0x2001c004]=lambda obj,status,*_:exits.append((obj,status)) or 0
    for addr in (0x2001c000,0x2001c004):m.cpu.hook_add(UC_HOOK_CODE,trap,begin=addr,end=addr)
    # Pause the modeled native session without running the shell's following
    # exit cleanup yet. A separate saved context models the child task.
    if n67:m.phase='worker'
    for reg,val in ((UC_ARM_REG_R0,0),(UC_ARM_REG_R1,0),(UC_ARM_REG_SP,0x2017f000),
                    (UC_ARM_REG_LR,0x20001001),(UC_ARM_REG_XPSR,0x1000000)):m.cpu.reg_write(reg,val)
    m.cpu.emu_start(shell_entry[0]|1,0x20001000,count=100000)
    shell_context=m.cpu.context_save();assert not exits
    if n67:
        task,group=0x2001d000,0x2001e000
        word(task+8,group);word(group+4,55);word(group+8,42)
        stub('terminal_sched_lock',lambda *_:0);stub('terminal_sched_unlock',lambda *_:0)
        stub('terminal_task_lookup',lambda pid,*_:task if pid==55 else 0)
        stub('terminal_kill',lambda pid,sig,*_:sigints.append((pid,sig)) or 0)
        m.call(m.words(console+16)[0],console,0x118,55)
    tap('ctrl-c');step()
    if n67:
        assert sigints==[(55,2)]
        word(group+8,99) # stale/reused foreground PID must never be signaled
        tap('ctrl-c');step();assert sigints==[(55,2)]
        m.call(m.words(console+16)[0],console,0x119,0)
        tap('ctrl-c');step();assert sigints==[(55,2)]
    else:assert tx==b'\3'
    tx.clear()
    rx.extend('hello 中\n'.encode());step()
    tap('更新输出');assert any('hello 中' in n['text'] for h,n in m.nodes.items() if under(h))
    # Returning leaves the shell alive. An explicit stop must retain the
    # resident owner until the background shell really closes its PTY.
    tap('返回');m.tick(150);assert 'NSH终端' in texts();tap('NSH终端')
    request('nsh_terminal','disable_request',b'deactivation_failed\n')
    for _ in range(4):step()
    assert tx==b'exit\n',tx
    m.cpu.context_restore(shell_context)
    m.cpu.emu_start(m.cpu.reg_read(UC_ARM_REG_PC)|1,0x20001000,count=100000)
    assert exits==[(console,0)]
    eof=True;step();assert reaped==[42]
    request('nsh_terminal','disable_request',b'disabled\n')
    assert not m.handles
    print(report['target_id']+': real settings/NSH ARM bridges, shared geometry, config rollback/reactivation, locale hook, owned task actions, partial PTY IO, Ctrl-C lease guard and busy/EOF cleanup passed; firmware leaves modeled')

if __name__=='__main__':
    p=argparse.ArgumentParser(description=__doc__);p.add_argument('ap',type=Path);p.add_argument('build',type=Path)
    a=p.parse_args();verify(a.ap.read_bytes(),a.build)
