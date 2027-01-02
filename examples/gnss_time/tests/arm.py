# SPDX-License-Identifier: Apache-2.0
# Diagnostic test derived from Chaos Core tests/run_settings_cube_checks.py.
# Run with cwd set to the 043 Core root. Uses a synthetic GNSS and RTC.
import sys
from pathlib import Path
ROOT=Path.cwd()
sys.path.insert(0,str(ROOT/'tests'))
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
def verify(ap,build):
    report=json.loads((build/'build-report.json').read_text())
    assert hashlib.sha256(ap).hexdigest()==report['firmware_ap_sha256']
    n67=report['device_id']=='n67'
    assert report['target_id']=='p67-3.101.043'
    selected=[p for p in report['cube_intake']['packages'] if p['id']=='gnss_time']
    assert len(selected)==1
    m=N67MotionProbe(ap,selected[0]['module_path']) if n67 else MultiCubeProbe(ap,report['cube_intake']['packages'])
    m.expected_host_size=276  # new GNSS tag and service after the 268-byte prefix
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
    host=m.lifecycle[-1][1]
    tag,entry=struct.unpack("<II",m.cpu.mem_read(host+268,8))
    assert tag==0x32544e47 and entry&1
    root=m.mount(3)
    def under(h):
        while h in m.nodes:
            if m.nodes[h]['flags'] & 1:return False
            if h==root:return True
            h=m.nodes[h]['parent']
        return False
    def texts():return {n['text'].replace('\n','') for h,n in m.nodes.items() if under(h)}
    import os
    trace=ROOT/'build/gnss-time-frames.json'
    orig=m.gui
    def gui(name,a,b,c,d):
        if name=='lv_obj_set_style_bg_color' and c==0x20000:
            m.nodes[a]['tint']=b&0xffffff
            return 0
        if name=='lvx_style_apply':m.nodes[a]['style'][86]=c
        return orig(name,a,b,c,d)
    m.gui=gui
    record=os.environ.get("RECORD")=="1"
    samples=[]
    fonts={v:int(k.split('_')[-1]) for k,v in symbols.items() if k.startswith("style_misans_medium_") and k.split('_')[-1].isdigit()}
    def layer():
        matches=[(n["parent"],n['style'].get(8),n.get('size')) for h,n in m.nodes.items() if under(h) and n.get('size',(0,0))[0]==324 and n.get('size',(0,0))[1]>=112]
        assert len(matches)==2 and matches[0][0]==matches[1][0],(matches,texts())
        assert matches[0][1]==86 and matches[1][1]==86+matches[0][2][1]+(12 if matches[0][2][1]==125 else 10),matches
        return matches[0][0]
    def capture(phase,duration=32):
        if not record:return
        body=layer()
        def node(h):
            n=m.nodes[h];s=n['style']
            def it(k):return signed(s.get(k,0))
            return dict(x=it(7),y=it(8),align=it(9),size=n.get('size',(0,0)),text=n.get('text',''),font=fonts.get(s.get(87),20),color=s.get(85,0xffffff)&0xffffff,opacity=s.get(86,255),bg=s.get(32,0)&0xffffff,alpha=s.get(33,0),radius=it(11),bar=n.get('value'),tint=n.get("tint"),children=[node(j) for j,q in m.nodes.items() if q['parent']==h and under(j)])
        sub=[node(j) for j,q in m.nodes.items() if q['parent']==body and under(j) and q.get('size',(0,0))[1]>=70]
        head=[node(j) for j,q in m.nodes.items() if under(j) and (q['text']=='卫星授时' or (len(q['text'])==5 and q['text'][2]==':'))]
        assert len(sub)>=2 and len(head)==2,(sub,head)
        if len(sub)==4:assert [x['size'] for x in sub[2:]]==[(157,74),(157,74)]
        samples.append([phase,duration,head+sub])
    def tap(title,slow_frames=False):
        targets=[n['parent'] for h,n in m.nodes.items() if under(h) and n['text'].replace('\n','')==title
                 and m.nodes[n['parent']]['events']]
        assert len(targets)==1,(title,texts())
        if n67:m.owner(True)
        m.click(targets[0]);m.tick(150)
        if slow_frames and record:
            for i in range(17):
                m.frame(32);capture(title)
        else:m.frame(500)
        m.frame(480)
    m.select=tap
    # Inject only a synthetic uORB producer, RTC and task/time services.
    from datetime import datetime,timezone
    import calendar,os
    unit=os.environ.get("GNSS_UNIT","rmc")
    zone=int(os.environ.get("GNSS_ZONE","28800"))
    unknown=False
    print('Simulated sensor unit:',unit,'timezone seconds east:',zone)
    workers=[];written=[];reads=[];closes=[];paths=[]
    slow=False
    warmtest=False
    scenario=os.environ.get('EPO_TEST','airoha')
    opened={}; attempts=[]
    sources=['/data/gps/airoha/EPO_GR_3_X.DAT','/data/gps/airoha/EPO_GAL_3.DAT','/data/gps/airoha/EPO_BDS_3.DAT','/data/gps/c2t/epo.pgl']
    no_device=False;bad_len=False;bad_readback=False;week_old=False;silent=False
    epoch_base=1798819200
    wall_base=epoch_base-37
    def spawn(name,entry,actions,attr):
        assert string(name)=='chaos.gnss' and not actions and not workers
        workers.append(entry);return 132
    stub('nuttx_task_spawn',spawn)
    def clock(clk,out,*_):
        if clk==1: return m.clock_gettime(1,out)
        assert clk==0
        sec,ms=divmod(m.milliseconds,1000)
        m.cpu.mem_write(out,struct.pack('<qi',wall_base+sec,ms*1_000_000))
        return 0
    stub('nuttx_clock_gettime',clock)
    def convert(at,out,offset):
        stamp=struct.unpack('<q',m.cpu.mem_read(at,8))[0]
        d=datetime.fromtimestamp(stamp+offset,timezone.utc)
        m.cpu.mem_write(out,struct.pack('<11i',d.second,d.minute,d.hour,d.day,d.month-1,d.year-1900,0,0,0,0,0))
        return out
    stub('calendar_localtime',lambda a,b,*_:convert(a,b,zone))
    stub('calendar_gmtime',lambda a,b,*_:convert(a,b,0))
    def op(path,flags,*_):
        s=string(path)
        if s.startswith('/data/gps/'):
            assert warmtest and not m.ui_phase and s in sources and flags==65 and not opened
            attempts.append(s)
            slot=sources.index(s)
            if scenario=='none' or (scenario=='c2t' and slot!=3) or (scenario in ['airoha','changed'] and slot==3):return -2
            if scenario=='new' and len(attempts)<=4:return -2
            opened[91]=slot;return 91
        if s.startswith('/dev/uorb/'):
            assert flags==65 and s in ('/dev/uorb/sensor_gnss0','/dev/uorb/sensor_gnss')
            paths.append(s)
            return -2 if no_device else 78
        if s=='/dev/rtc0':assert flags==1;return 70
        return m.open(path,flags)
    m.services[symbols['nuttx_open']&~1]=op
    def read(fd,p,n,*_):
        if fd==91:
            assert not m.ui_phase and n==32
            m.cpu.mem_write(p,bytes([1+opened[fd]+int(scenario=='changed' and len(attempts)>4)])*n)
            return n
        if fd!=78:return m.read(fd,p,n)
        assert not m.ui_phase and n==72
        if bad_len:return 48
        if silent or (slow and m.milliseconds-started_at<133000):return -11
        t=m.milliseconds
        if reads and t-reads[-1]<1000:return -11
        reads.append(t)
        out=bytearray(72);ms=epoch_base*1000+t
        value={'rmc':ms//1000-zone,'ms':ms,'us':ms*1000}[unit]
        if unknown:value=0x123456789ABCDEF0
        struct.pack_into('<QQ',out,0,t*1000,value)
        struct.pack_into('<I',out,60,17)
        m.cpu.mem_write(p,bytes(out));return n
    def close(fd,*_):
        if fd==91:
            assert not m.ui_phase
            del opened[fd];return 0
        if fd not in (70,78):return m.close(fd)
        closes.append(fd);return 0
    def ioctl(fd,req,arg,*_):
        nonlocal wall_base
        assert fd==70 and req==0x1902 and m.ui_phase
        ss,mm,hh,day,mo,y=struct.unpack('<6i',m.cpu.mem_read(arg,24))
        epoch=calendar.timegm((y+1900,mo+1,day,hh,mm,ss))
        written.append(epoch)
        assert epoch==epoch_base+m.milliseconds//1000,(epoch,epoch_base,m.milliseconds)
        if not bad_readback:wall_base=epoch-m.milliseconds//1000
        return 0
    stub('nuttx_ioctl',ioctl);stub('nuttx_read',read);stub('nuttx_close',close)
    def sleep(us,*_):
        if us==125000:
            if interleave:
                m.cpu.emu_stop()
                return 0
            m.milliseconds+=30000 if silent or unknown else 1000 if warmtest or slow else 125
            return 0
        return m.sleep(us)
    stub('nuttx_usleep',sleep)
    started_at=0;interleave=False
    def runjob(animate=False):
        nonlocal started_at,interleave
        assert len(workers)==1
        m.ui_phase=False
        m.milliseconds+=(-m.milliseconds)%1000
        started_at=m.milliseconds
        code=workers.pop()
        m.cpu.reg_write(UC_ARM_REG_R0,0);m.cpu.reg_write(UC_ARM_REG_R1,0)
        m.cpu.reg_write(UC_ARM_REG_SP,0x2016f000);m.cpu.reg_write(UC_ARM_REG_LR,0x20001001)
        m.cpu.reg_write(UC_ARM_REG_XPSR,0x1000000)
        interleave=animate
        position=code|1
        active_bars=set()
        for turn in range(50):
            m.cpu.emu_start(position,0x20001000,count=16000000)
            if m.cpu.reg_read(UC_ARM_REG_PC)==0x20001000:break
            assert interleave
            context=m.cpu.context_save()
            # Run a real UI service turn between sensor reads; never patch Core progress.
            position=m.cpu.reg_read(UC_ARM_REG_PC)|1
            m.tick(150)
            for ms in (32,32,32,29):
                m.frame(ms)
                capture('搜星',ms)
                assert layer()==body and set(m.nodes)==nodes_before
                bars=tuple(n.get("value",0) for h,n in m.nodes.items() if under(h) and n.get('size')==(284,13))
                assert len(bars)==2,bars
                active_bars.add(bars[1])
            m.cpu.context_restore(context)
            m.ui_phase=False
        if interleave:
            print('Shared readout motion, measured fills:',sorted(active_bars))
            assert len(active_bars)>5 and 33 in active_bars and 66 in active_bars
        interleave=False
        assert m.cpu.reg_read(UC_ARM_REG_PC)==0x20001000
        m.tick(150)
        if animate and record:
            for _ in range(16):m.frame(32);capture('锁定')
        else:m.frame(530)
        m.frame(32)
    def show(part):
        msg=sorted(texts());print(part,msg)
        assert any(part in x for x in msg),msg
    print('menu',sorted(texts()))
    tap('卫星授时');show('开始搜星');show('定位预热');assert not workers and not written
    capture("准备",880)
    tap('开始搜星');show('正在搜星')
    body=layer();nodes_before=set(m.nodes)
    capture('搜星',350)
    for j in range(8):
        m.frame(32)
        assert layer()==body and nodes_before==set(m.nodes)
    runjob(True);show('校准时间');show('手环慢 37 秒');show("17 颗卫星参与定位")
    def digits():
        import re
        hits=[n['text'] for h,n in m.nodes.items() if under(h) and re.fullmatch(r'[0-9]{2}:[0-9]{2}:[0-9]{2}',n['text'])]
        assert len(hits)==1,hits
        return hits[0].replace(':','')
    t=datetime.fromtimestamp(epoch_base+started_at//1000+2+zone,timezone.utc)
    assert digits()==t.strftime('%H%M%S'),(digits(),t)
    show(f"{t.year}年{t.month}月{t.day}日")
    body=layer();values=digits();clock_nodes=set(m.nodes)
    for i in range(42):
        m.frame(32)
        if i%5==0:m.tick(150)
        capture("预览")
        assert layer()==body and clock_nodes==set(m.nodes)
    assert digits()!=values and len(digits())==6,digits()
    print('Live time:',values,'->',digits(),'no page replacement')
    capture('预览',750)
    assert len(reads)==3 and not written and closes==[78]
    tap('校准时间',True);show('确认校时');assert not written;capture('确认',720)
    tap('确认校时',True);show('校时完成');capture('完成',1100)
    assert len(written)==1 and closes==[78,70]
    tap('重新搜星');runjob();show('与手环时间一致')
    m.frame(21000);m.tick(150);m.frame(150);show('已过期');assert len(written)==1
    no_device=True;tap('再试一次');runjob();show('无法订阅');no_device=False
    assert paths[-2:]==['/dev/uorb/sensor_gnss0','/dev/uorb/sensor_gnss']
    bad_len=True;tap('再试一次');runjob();show('格式不匹配');bad_len=False
    silent=True;tap('再试一次');runjob();show('搜星超时');silent=False
    unknown=True;tap('再试一次');runjob();show('时间未通过校验');show('状态 6');show('123456789ABCDEF0');unknown=False
    assert len(written)==1
    tap('再试一次');tap('取消');runjob();show('卫星授时')
    assert len(written)==1 and closes.count(78)==5
    tap('卫星授时');show('开始搜星')
    warmtest=True
    plus=len(reads)
    tap('定位预热');show('定位预热');runjob();show('已连续定位 2 分钟');show({'none':'未读到星历文件','airoha':'Airoha · 文件头未变','c2t':'C2T · 文件头未变','changed':'文件头有变','new':'文件列表有变'}[scenario])
    assert not opened and attempts==sources*2
    print('PASS synthetic cache comparison:',scenario)
    assert len(written)==1 and len(reads)-plus==123
    warmtest=False;tap('完成');tap('卫星授时');tap('开始搜星')
    assert len(workers)==1
    tap('延长搜星');show('/ 10:00');assert len(workers)==1
    slow=True;runjob();slow=False;show('校准时间')
    assert m.milliseconds-started_at>133000 and len(written)==1
    tap('取消');tap('卫星授时')
    print('PASS warm-up 120 s continuous, no writes; same worker acquires after 133 s on manual extension')
    bad_readback=True;wall_base-=54
    tap('开始搜星');runjob();tap('校准时间');tap('确认校时')
    show('回读不一致');assert len(written)==2
    tap('返回');request('gnss_time','disable_request',b'disabled\n')
    assert not m.handles and not workers
    if record:
        trace.write_text(json.dumps(samples,ensure_ascii=False,separators=(',',':')),encoding='utf8')
    print('PASS ARM Core + Cube: fresh UTC, preserved timezone, confirmation, write/readback, stale fix, missing node, malformed frame, timeout, cancel, readback mismatch, disable. Synthetic sensor/RTC only.')
if __name__=='__main__': verify(Path(sys.argv[1]).read_bytes(),Path(sys.argv[2]))
