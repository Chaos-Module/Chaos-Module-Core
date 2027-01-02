// SPDX-License-Identifier: Apache-2.0
// Satellite time. Only the paired 043 host has this versioned read/confirm service.
#include "cube_frame_meter.h"
enum { IDLE, SEARCH, READY, NODE, TIMEOUT, IO, FORMAT, EXPIRED, OK,
       WRITE_ERR, VERIFY_ERR, BUSY, CLOCK };
enum { SNAPSHOT, START, CANCEL, COMMIT, MOUNT, MOUNT_CONFIRM, EXTEND, WARM };
enum { BEGIN=1, BACK, CHECK, CONFIRM, REFRESH, LONG_SEARCH, PREHEAT };
typedef struct {
    uint32_t state,used,streak,reason;
    int32_t detail,delta;
    uint32_t year,month,day,hour,minute,second,unit,raw_lo,raw_hi;
} view_t;
typedef struct {
    cube_frame_host prefix;
    uint32_t tag;
    int32_t (*time)(uint32_t,uint32_t,view_t*,uint32_t);
} gnss_host;
#if defined(__arm__)
_Static_assert(sizeof(gnss_host)==276 && offsetof(gnss_host,time)==272 && sizeof(view_t)==60,"GNSS time ABI");
#endif
static const cube_host_v1 *host;
static view_t v;
static uint8_t buf[512];
static unsigned n,confirm,leaving;
static int fault;
static void put(const char *s){while(*s && n+1<sizeof buf)buf[n++]=(uint8_t)*s++;buf[n]=0;}
static void num(unsigned x){uint8_t b[11];cube_format_u32(b,x);put((const char*)b);}
static void two(unsigned x){if(x<10)put("0");num(x);}
static void code(int x){if(x<0)put("-");num(x<0?0u-(unsigned)x:(unsigned)x);}
static int query(unsigned op){
    const gnss_host *h=(const gnss_host*)host;
    int r=h->time(host->owner,op,&v,sizeof(v));
    fault=r;return r;
}
static int32_t activate(const cube_host_v1 *h){
    if(!h||h->abi!=1||h->size<sizeof(gnss_host)||!h->redraw)return -71;
    const gnss_host *p=(const gnss_host*)h;
    if(p->tag!=0x32544e47u||!p->time)return -71;
    host=h;confirm=leaving=0;fault=0;v.state=IDLE;return 0;
}
static int32_t deactivate(void){host=0;confirm=leaving=0;fault=0;v.state=IDLE;return 0;}
static const char *title(uint32_t page){(void)page;return "卫星授时";}
static const char *unit(void){
    if(v.unit==1)return "秒";
    if(v.unit==2)return "毫秒";
    if(v.unit==3)return "微秒";
    return "待识别";
}
static void hexword(uint32_t x){
    static const char digits[]="0123456789ABCDEF";
    for(int i=28;i>=0;i-=4){if(n+1<sizeof(buf))buf[n++]=digits[(x>>i)&15];}
    buf[n]=0;
}
static void show_progress(void){
    put(v.used>=4?"正在校验    ":"正在搜星    ");code(v.detail);put(" / 120 秒\n\n");
    put("参与定位    ");num(v.used);put(" 颗\n");
    put("时间校验    ");num(v.streak);put(" / 3\n\n");
    if(v.reason==1)put("等待卫星时间");
    else if(v.reason==2)put("卫星计数异常");
    else if(v.reason==3)put("等待新定位数据");
    else if(v.reason==4)put("需要至少 4 颗卫星");
    else if(v.reason==5)put("时间跳变，重新校验");
    else if(v.reason==6)put("未识别的时间格式");
    else if(v.streak){put("已读到时间 · ");put(unit());}else put("请到室外开阔处");
}
static void preview(void){
    put(confirm?"确认修改系统时间？":"卫星时间 · 本地时区");
    put("\n\n");num(v.year);put("-");two(v.month);put("-");two(v.day);put("  ");
    two(v.hour);put(":");two(v.minute);put(":");two(v.second);
    put("\n");
    if(!v.delta)put("手环时间一致");
    else if(v.delta>=86400||v.delta<=-86400){put("时间相差至少一天");}
    else {
       put(v.delta>0?"手环慢 ":"手环快 ");
       unsigned d=v.delta>0?(unsigned)v.delta:0u-(unsigned)v.delta;
       if(d>=3600){num(d/3600);put("时");d%=3600;}
       if(d>=60){num(d/60);put("分");d%=60;}
       num(d);put("秒");
    }
    put("\n\n");put(confirm?"请核对上方日期时间":"三帧通过 · ");if(!confirm){num(v.used);put(" 颗 · ");put(unit());}
}
static int32_t render(uint32_t page,const cube_ui_v1 *ui){
    if(!host||page||!ui||ui->abi!=1||ui->size<sizeof(cube_controls_ui_v1))return -22;
    const cube_controls_ui_v1 *c=(const cube_controls_ui_v1*)ui;
    if(leaving){leaving=0;return c->input.chinese.keyboard.layout.file.navigate(ui->owner,3);}
    if(c->input.chinese.keyboard.layout.configure_page(ui->owner,2,0)<0)return -22;
    query(SNAPSHOT);
    if(v.state!=READY||fault)confirm=0;
    // 0.1.1 hosts return -EINVAL here. Retain their legacy panel as a
    // compatibility fallback. Only mount in render, never on an input event.
    if (!fault) {
        int mounted=host ? ((const gnss_host*)host)->time(host->owner,
             confirm ? MOUNT_CONFIRM : MOUNT,&v,sizeof v) : -22;
        if(!mounted)return 0;
        if(mounted!=-22 && mounted!=-38)return mounted;
    }
    n=0;
    const char *left="再试一次",*right="返回";unsigned action=BEGIN;
    if(fault){put("服务不可用\n\n错误 ");code(fault);put("\n请使用配套 Core");}
    else switch(v.state){
      case IDLE:
        put("卫星校时  0.1.2\n\n请到室外开阔处\n无需手机或网络\n\n确认前不会改时间");
        left="开始搜星";break;
      case SEARCH:
        show_progress();left="刷新";right="取消";action=REFRESH;break;
      case READY:
        preview();left=confirm?"确认校时":"校准时间";right="取消";action=confirm?CONFIRM:CHECK;break;
      case NODE:
        put("无法订阅 GNSS\n\n系统接口未就绪\n错误 ");code(v.detail);put("\n未修改时间");break;
      case TIMEOUT:
        if(!v.detail){put("搜星超时\n\n未收到定位数据\n请到室外开阔处\n\n未修改时间");break;}
        put("时间未通过校验\n");code(v.detail);put(" 帧 · ");num(v.used);put(" 颗星\n");
        put("状态 ");num(v.reason);put(" · ");put(unit());put("\n");
        if(v.reason==6){put("时间字段\n");hexword(v.raw_hi);hexword(v.raw_lo);}
        else if(v.reason==1)put("定位未提供时间");
        else if(v.reason==4)put("参与定位的卫星不足");
        else if(v.reason==3)put("定位时间戳过期");
        else if(v.reason==5)put("时间未连续递增");
        else put("未收齐三帧有效时间");
        put("\n未修改时间");break;
      case IO:case FORMAT:
        put(v.state==IO?"读取未完成\n\n错误 ":"定位格式不匹配\n\n收到字节数 ");code(v.detail);put("\n未修改时间");break;
      case EXPIRED:put("卫星时间已过期\n\n请重新搜星\n未修改时间");break;
      case OK:put("校时完成\n\n已回读系统时间\n回读与目标相差 ≤1 秒\n\n已结束本次搜星");left="重新搜星";break;
      case WRITE_ERR:put("校时返回错误\n\n请核对系统时间\n错误 ");code(v.detail);break;
      case VERIFY_ERR:put("未能确认校时结果\n\n写入后回读不一致\n请核对系统时间");break;
      case BUSY:put("正在结束上次搜星\n\n请稍后重试");break;
      default:put("无法读取系统时钟\n\n未修改时间");break;
    }
    if(c->text_panel(ui->owner,buf,n,263,-1)<0)return -22;
    return c->action_pair(ui->owner,left,action,right,BACK);
}
static int32_t event(uint32_t page,uint32_t action){
    if(!host||page)return -22;
    switch(action){
      case BEGIN:confirm=0;query(START);break;
      case BACK:query(CANCEL);confirm=0;leaving=1;break;
      case REFRESH:query(SNAPSHOT);break;
      case LONG_SEARCH:query(EXTEND);break;
      case PREHEAT:confirm=0;query(WARM);break;
      case CHECK:confirm=(query(SNAPSHOT)==0&&v.state==READY);break;
      case CONFIRM:
        if(confirm&&v.state==READY)query(COMMIT);
        confirm=0;break;
      default:return -22;
    }
    host->redraw(host->owner);return 0;
}
const cube_plugin_v1 cube_plugin={.size=sizeof(cube_plugin_v1),.magic=CUBE_DESCRIPTOR_MAGIC,.abi=1,
 .id="gnss_time",.page_count=1,.activate=activate,.deactivate=deactivate,.title=title,.render=render,.event=event};
