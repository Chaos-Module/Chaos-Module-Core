"""Run the three production ARM Cubes. Only OS and font/image factories are modeled."""
import struct
from unicorn.arm_const import UC_ARM_REG_R1, UC_ARM_REG_SP

FONT = b"/data/chaos/font/"
ICON = b"/data/chaos/icons/"
PREF = b"/data/chaos/theme.v2"


def catalog(name):
    return b"01 " + name.ljust(12) + b"\n" + b" " * 112


class Theme:
    def __init__(self,m,symbols,stub,word):
        self.m = m
        self.stub,self.symbols,self.word=stub,symbols,word
        m.directories.update((FONT[:-1],ICON[:-1],ICON+b"01"))
        m.files[FONT+b"index.txt"]=catalog(b"TestSans")
        m.files[FONT+b"st1.ttf"]=b"\0\1\0\0\0\1"+bytes(50)
        m.files[ICON+b"index.txt"]=catalog(b"TestIcons")
        m.files[ICON+b"01/alarm.bin"]=bytes([25,16,0,0,96,0,96,0,128,1,0,0])+bytes(96*96*4)
        m.managed.update([PREF+b".new",FONT+b"index.chaos-new",ICON+b"index.chaos-new"])
        def rename(src,dst):
            if not m.ui_phase:return m.rename(src,dst)
            a,b=m.name(src),m.name(dst)
            if a in m.directories:
                m.directories.remove(a)
                m.directories.add(b)
                for f in list(m.files):
                    if f.startswith(a+b"/"):m.files[b+f[len(a):]]=m.files.pop(f)
            else:
                m.files[b]=m.files.pop(a)
            return 0
        def unlink(src):
            if not m.ui_phase:return m.unlink(src)
            name=m.name(src)
            assert name.endswith(b".remove") or b".remove/" in name or name.endswith(b".new")
            m.files.pop(name)
            return 0
        def rmdir(src):
            if not m.ui_phase:return m.rmdir(src)
            name=m.name(src)
            assert name==ICON+b"01.remove"
            m.directories.remove(name)
            return 0
        def seek(fd,pad,offset,high):
            mode=m.words(m.cpu.reg_read(UC_ARM_REG_SP))[0]
            assert mode in (0,2)
            if mode==2:offset+=len(m.files[m.handles[fd][0]])
            m.cpu.reg_write(UC_ARM_REG_R1,0)
            return m.seek(fd,pad,offset,high)
        def timer(cb,delay,user):
            if delay!=20:return m.create_timer(cb,delay,user)
            handle=m.alloc(4)
            m.timers[handle]=(cb,delay)
            return handle
        stub("capture_lseek",seek)
        stub("lv_timer_create",timer)
        stub("nuttx_unlink",unlink)
        stub("nuttx_rename",rename)
        stub("nuttx_rmdir",rmdir)
        fm,pm=m.alloc(64),m.alloc(64)
        word(symbols["type_manager"],fm)
        word(fm+28,pm)
        for i,v in enumerate([48,40,8]):word(pm+12*i,v)
        def wrapper(name,size):
            r,d,p=m.alloc(64),m.alloc(64),m.alloc(64)
            word(d,0x5f5f4654)
            word(d+16,d+40)
            word(d+28,d)
            word(r,d+4)
            word(r+4,r+12)
            word(r+8,size)
            m.cpu.mem_write(r+12,name+b"\0")
            m.cpu.mem_write(p,bytes(m.cpu.mem_read(d+4,28)))
            word(p+36,r)
            word(p+44,m.words(pm+16)[0])
            word(pm+16,p)
            return p
        self.base=wrapper(b"MiSans-Regular",32)
        self.sport=wrapper(b"MiSans-SportVF",32)
        self.initial=m.words(self.base+24)[0]
        self.untouched=m.words(self.sport+24)[0]
        self.opened=[]
        self.closed=[]
        def register(name,path):
            assert m.name(path)==FONT+b"st1.ttf"
            self.family=m.name(name)
            return 0
        def create(name,size,style):
            assert m.name(name)==self.family and size==32 and not style
            p=wrapper(self.family,size)
            self.opened.append(p)
            return p
        def close(p):
            assert m.words(self.base+24)[0]==self.initial
            assert p in self.opened and p not in self.closed
            self.closed.append(p)
            return 0
        stub("type_register",register)
        stub("type_open",create)
        stub("type_close",close)

    def exercise(self,tap,back,texts,click,under):
        m=self.m
        def settle():
            for _ in range(3):
                m.tick(150)
                m.frame(4000)
        def confirm():
            (btn,)=[p for p,n in m.nodes.items() if under(p) and n["events"]
                and n.get("size")== (72,72) and n["style"].get(7)==258]
            click(btn)
            settle()
        tap("系统美化")
        assert {"更换字体","更换图标","重启后设置"} <= texts(),texts()
        tap("重启后设置")
        for name,flags in [("恢复自定义字体",6),("恢复自定义图标",4),("恢复模糊设定",0),("恢复自定义字体",1)]:
            tap(name)
            assert m.files[PREF][4]==flags
        back()
        tap("更换字体")
        assert {"官方字体","TestSans"}<=texts(),texts()
        tap("TestSans")
        settle()
        assert self.opened and m.words(self.base+24)[0]==m.words(self.opened[0]+24)[0]!=self.initial,texts()
        assert m.words(self.sport+24)[0]==self.untouched
        assert m.files[PREF][5]==1
        tap("TestSans")
        assert "删除字体" in texts(),texts()
        back()
        assert FONT+b"st1.ttf" in m.files
        tap("TestSans")
        m.files[FONT+b"index.txt"]=catalog(b"Other")
        confirm()
        assert FONT+b"st1.ttf" in m.files and "Other" in texts(),texts()
        m.files[FONT+b"index.txt"]=catalog(b"TestSans")
        back()
        tap("更换字体")
        tap("TestSans")
        confirm()
        assert self.closed==self.opened and FONT+b"st1.ttf" not in m.files
        assert m.files[FONT+b"index.txt"]==b" "*128 and m.files[PREF][5]==0
        back()
        tap("更换图标")
        assert {"官方图标","TestIcons"} <=texts(),texts()
        tap("TestIcons")
        settle()
        assert m.files[PREF][6]==1,texts()
        tap("TestIcons")
        assert "删除图标包" in texts(),texts()
        confirm()
        assert ICON+b"01/alarm.bin" not in m.files and ICON+b"01.remove" not in m.directories
        assert m.files[PREF][6]==0 and m.files[ICON+b"index.txt"]==b" "*128
        back()
        assert "重启后设置" in texts(),texts()
        assert any(delay==20 for cb,delay in m.timers.values())
        print("ARM P67: provider links, restart bits, family ownership, cancel, stale catalog, removal passed.")

    def stopped(self):
        assert not any(delay==20 for cb,delay in self.m.timers.values())
        print("Theme providers stopped and playback timer released.")
