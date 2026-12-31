/* SPDX-License-Identifier: Apache-2.0
 * Run the real module callbacks with a host that records all side effects. */
#include <assert.h>
#include <string.h>
#include "cube_n67.h"

enum { OWNER=23 };
static unsigned offset_seen, root_seen, checked, options;
static int long_catalog, fail_at=-1;
static unsigned first, before, after, items, paging, navigation_back;
static int32_t identity(uint32_t o,uint32_t low,uint32_t high,uint32_t at) {
    assert(o==OWNER && low==root_seen+1 && !high);
    first=at;
    return 0;
}
static int32_t window(uint32_t o,uint32_t prev,uint32_t next) {
    assert(o==OWNER);
    before=prev; after=next; items=0;
    return 0;
}
static int32_t navigation(uint32_t o,uint32_t depth,uint32_t back) {
    assert(o==OWNER && depth==1 && back==5);
    navigation_back=back;
    return 0;
}
static int stored=-2, reject, effect_value, redraws, pictures, pages;
static int32_t read_cfg(uint32_t o,uint8_t *p,uint32_t size) {
    assert(o==OWNER && size==1);
    if(stored<0) return stored;
    *p=stored;
    return 1;
}
static int32_t write_cfg(uint32_t o,const uint8_t *p,uint32_t size) {
    assert(o==OWNER && size==1);
    if(reject) return -5;
    stored=*p;
    return 0;
}
static void redraw(uint32_t o){assert(o==OWNER);redraws++;}
static int32_t effect(uint32_t o,uint32_t value) {
    assert(o==OWNER);
    effect_value=value;
    return 0;
}
static int32_t catalog(uint32_t o,uint32_t source,uint32_t off,cube_directory_entry_v1 *out) {
    assert(o==OWNER && source<=1);
    offset_seen=off; root_seen=source;
    pages++;
    if((int)off==fail_at) return -5;
    assert(off%8==0 && off<=4088);
    for(int i=0;i<9;i++) {
        out[i].kind=CUBE_DIRECTORY_FILE;
        const char *name=i==0?"chaos-a.png":"other.png";
        memcpy(out[i].name,name,strlen(name)+1);
        if(long_catalog && i==0) out[i].name[6]=(uint8_t)('a'+off/8);
    }
    if(long_catalog) return off<24?9:3;
    return off?1:9;
}
static int32_t image(uint32_t o,const uint8_t *name,uint32_t len) {
    const char *expected="offlinelog/chaos-a.png";
    if(long_catalog) expected="offlinelog/chaos-c.png";
    assert(o==OWNER && len==strlen(expected) && !memcmp(name,expected,len));
    pictures++;
    return -27;
}
static uint32_t row(uint32_t parent,const char *a,const char *b,uint32_t action,uint32_t flags) {
    assert(parent==1 && a && *a);
    if(!strcmp(a,"上一页") || !strcmp(a,"下一页")) paging++;
    if(!strncmp(a,"chaos-",6) || !strcmp(a,"other.png")) items++;
    if(flags&CUBE_ROW_RADIO) options++;
    if(flags&CUBE_ROW_CHECKED) checked=action;
    (void)b;
    return 1;
}
static int32_t layout(uint32_t o,int32_t x,uint32_t top){
    assert(o==OWNER && x==2 && top==2);
    return 0;
}
int main(void) {
    cube_n67_host n={0};
    cube_host_v1 *h=(void*)&n;
    h->size=sizeof n; h->abi=1; h->owner=OWNER; h->redraw=redraw;
    n.dev.base.input.terminal.settings.read_config=read_cfg;
    n.dev.base.input.terminal.settings.write_config=write_cfg;
    n.effect=effect; n.catalog=catalog;
    cube_scrolling_ui_v1 storage={0};
    cube_ui_v1 *ui=(void*)&storage;
    ui->size=sizeof(cube_preference_ui_v1);ui->abi=1;ui->parent=1;ui->owner=OWNER;ui->row=row;
    ((cube_page_layout_ui_v1*)ui)->configure_page=layout;
    ((cube_file_tools_ui_v1*)ui)->show_image=image;
    const cube_plugin_v1 *m=&cube_plugin;
    assert(m->activate(h)==-71);
    n.tag=0x4e363701u;
    h->size=offsetof(cube_n67_host,tag);
    assert(m->activate(h)==-71);
    h->size=sizeof n;
    assert(!m->activate(h) && m->title(0) && !m->title(1));
    assert(!m->render(0,ui) && m->render(1,ui)<0 && m->event(0,100)<0);
    if(!strcmp(m->id,"application_management") || !strcmp(m->id,"screen_capture")){
        assert(pages==1 && !offset_seen && !root_seen);
        assert(!m->event(0,4) && !m->render(0,ui) && offset_seen==8);
        assert(m->event(0,4)<0);
        assert(!m->event(0,3) && !m->render(0,ui) && offset_seen==0);
        assert(!m->event(0,1) && !m->render(0,ui) && root_seen==1);
        assert(m->event(0,11)<0);
        if(!strcmp(m->id,"screen_capture")) {
            assert(!m->event(0,10) && !m->render(0,ui) && pictures==1);
            assert(!m->event(0,5) && !m->render(0,ui));
        } else assert(m->event(0,10)<0);
        /* Same module, extended UI. Verify full and final partial windows,
         * reverse scrolling, retained preview identity and error recovery. */
        long_catalog=1; pages=paging=0;
        ui->size=sizeof storage;
        storage.list_window=window;
        ((cube_list_ui_v1*)ui)->identify_list=identity;
        ((cube_list_navigation_ui_v1*)ui)->list_navigation=navigation;
        assert(!m->event(0,2) && !m->render(0,ui));
        assert(!first && !before && after==4 && items==16 && pages==2);
        assert(!m->event(0,after) && !m->render(0,ui));
        assert(first==8 && before==3 && after==4 && items==16 && pages==3);
        assert(!m->event(0,after) && !m->render(0,ui));
        assert(first==16 && before==3 && !after && items==11 && pages==4);
        assert(m->event(0,4)<0 && m->event(0,21)<0);
        assert(!m->event(0,before) && !m->render(0,ui));
        assert(first==8 && items==16 && pages==5 && !paging);
        if(!strcmp(m->id,"screen_capture")) {
            assert(!m->event(0,18) && !m->render(0,ui) && pictures==2);
            assert(navigation_back==5 && !m->event(0,navigation_back));
            assert(!m->render(0,ui) && first==8);
        }
        fail_at=8;
        assert(!m->event(0,2) && !m->render(0,ui));
        assert(!first && items==8 && !after && m->event(0,18)<0);
        fail_at=-1;
        assert(!m->event(0,1) && !m->render(0,ui));
        assert(!first && !root_seen && items==16 && after==4 && !paging);
    } else {
        assert(options>=3 && checked==1 && !effect_value);
        assert(!m->event(0,2) && stored==1 && effect_value==1);
        reject=1;
        assert(!m->event(0,3) && stored==1 && effect_value==1);
        assert(!m->render(0,ui) && checked==2);
        assert(!m->deactivate() && !m->activate(h) && effect_value==1);
        stored=255;
        assert(!m->deactivate() && m->activate(h)==-22);
    }
    assert(redraws && !m->deactivate() && m->event(0,1)<0);
}
