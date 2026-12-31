/* SPDX-License-Identifier: Apache-2.0
 * Bounded read-only catalog. Host chooses paths by verified owner. */
#include "cube_n67.h"
static const cube_host_v1 *host;
static uint32_t source,offset;
/* One edge crossing keeps eight rows and fetches only the next block.
 * Each host read returns 8 items plus one lookahead; never retain host memory. */
enum { STRIDE=8, LAST_BLOCK=4088 };
typedef struct {
    cube_directory_entry_v1 rows[STRIDE+1];
    uint32_t offset;
    int count;
} catalog_block;
static catalog_block blocks[2];
static int sliding;
static uint32_t visible;
static catalog_block *block_at(uint32_t first) {
    return &blocks[(first / STRIDE) & 1u];
}
static int read_block(uint32_t first) {
    catalog_block *b=block_at(first);
    if(!sliding || b->offset!=first || b->count<=0) {
        b->offset=first;
        b->count=cube_n67(host)->catalog(host->owner,source,first,b->rows);
        if(b->count>STRIDE+1) b->count=-22;
    }
    return b->count;
}
static int more;
static cube_directory_entry_v1 *item(uint32_t i) {
    return &block_at(offset+i)->rows[i%STRIDE];
}
#ifdef CUBE_N67_MEDIA
static uint8_t path[128];
static uint32_t path_length, previews;
static int previewable(const cube_directory_entry_v1 *entry) {
    const uint8_t *s=entry->name;
    uint32_t len=0;
    while(len<sizeof entry->name && s[len]) len++;
    if(entry->kind!=CUBE_DIRECTORY_FILE || len<11 || len>=sizeof entry->name) return 0;
    for(unsigned i=0;i<6;i++) if(s[i]!="chaos-"[i]) return 0;
    const uint8_t *ext=s+len-4;
    return ext[0]=='.' && ((ext[1]=='p' && ext[2]=='n' && ext[3]=='g') ||
                           (ext[1]=='b' && ext[2]=='m' && ext[3]=='p'));
}
#endif
static int32_t activate(const cube_host_v1 *h) {
    if(!cube_n67(h)) return -71;
    source=offset=visible=0;
    sliding=more=0;
    blocks[0].count=blocks[1].count=0;
#ifdef CUBE_N67_MEDIA
    path_length=previews=0;
#endif
    host=h;
    return 0;
}
static int32_t deactivate(void) {host=NULL;return 0;}
static const char *title(uint32_t p) {return p?NULL:caption;}
static int32_t render(uint32_t p,const cube_ui_v1 *ui) {
    if(!host || p || cube_layout(ui,host->owner,2,2)) return -22;
#ifdef CUBE_N67_MEDIA
    previews=0;
    if(path_length) {
        const cube_file_tools_ui_v1 *tools=(const void *)ui;
        ui->row(ui->parent,"返回媒体目录",NULL,5,CUBE_ROW_LINK);
        const cube_list_navigation_ui_v1 *nav=(const void *)ui;
        if(ui->size>=sizeof(*nav) && nav->list_navigation &&
           nav->list_navigation(host->owner,1,5)) return -71;
        if(!tools->show_image || tools->show_image(host->owner,path,path_length))
            ui->row(ui->parent,"无法预览","仅支持小于等于 256 KB 的兼容图片",0,CUBE_ROW_INFO);
        return 0;
    }
#endif
    const cube_list_ui_v1 *list=(const void *)ui;
    const cube_scrolling_ui_v1 *window=(const void *)ui;
    int continuous=ui->size>=sizeof(*window) && window->list_window && list->identify_list;
    if(!continuous) sliding=0;
    int count=read_block(offset);
    int error=count<0;
    visible=count>0 ? (uint32_t)(count>STRIDE ? STRIDE : count) : 0;
    more=count>STRIDE && offset<LAST_BLOCK;
    if(continuous && more) {
        int tail=read_block(offset+STRIDE);
        if(tail<0) error=1;
        else visible+=(uint32_t)(tail>STRIDE ? STRIDE : tail);
        more=tail>STRIDE && offset+STRIDE<LAST_BLOCK;
    }
    sliding=0;
    if(continuous && list->identify_list(host->owner,source+1,0,offset)) return -71;
    ui->row(ui->parent,caption,detail,0,CUBE_ROW_INFO);
    ui->row(ui->parent,roots[source],"切换目录",1,CUBE_ROW_LINK);
    ui->row(ui->parent,"刷新",NULL,2,CUBE_ROW_LINK);
    if(continuous && visible) {
        if(window->list_window(host->owner,offset?3:0,more?4:0)) return -71;
    } else if(offset) ui->row(ui->parent,"上一页",NULL,3,CUBE_ROW_LINK);
    for(uint32_t i=0;i<visible;i++) {
        cube_directory_entry_v1 *entry=item(i);
#ifdef CUBE_N67_MEDIA
        if(previewable(entry)) {
            previews|=1u<<i;
            ui->row(ui->parent,(const char *)entry->name,"预览",10+i,CUBE_ROW_LINK);
            continue;
        }
#endif
        ui->row(ui->parent,(const char *)entry->name,
                entry->kind==CUBE_DIRECTORY_FOLDER?"目录":"文件",0,CUBE_ROW_INFO|CUBE_ROW_MARQUEE);
    }
    if(error || !visible)
        ui->row(ui->parent,error?"目录不可用":"没有条目","可切换目录或刷新",0,CUBE_ROW_INFO);
    if(!continuous && more) ui->row(ui->parent,"下一页",NULL,4,CUBE_ROW_LINK);
    return 0;
}
static int32_t event(uint32_t p,uint32_t a) {
    if(!host || p) return -22;
#ifdef CUBE_N67_MEDIA
    if(path_length) {
        if(a!=5) return -22;
        path_length=0;
    } else if(a>=10 && a-10<visible && (previews & (1u<<(a-10)))) {
        const char *root=source?"offlinelog/":"chaos/media/";
        while(*root) path[path_length++]=*root++;
        const uint8_t *name=item(a-10)->name;
        while(*name && path_length<sizeof path) path[path_length++]=*name++;
    } else
#endif
    if(a==1){source^=1;offset=0;}
    else if(a==2) offset=0;
    else if(a==3 && offset>=8) offset-=8;
    else if(a==4 && more) offset+=8;
    else return -22;
    sliding=(a==3 || a==4);
    if(!sliding) blocks[0].count=blocks[1].count=0;
    visible=0;
    more=0;
    host->redraw(host->owner);
    return 0;
}
const cube_plugin_v1 cube_plugin={sizeof(cube_plugin_v1),CUBE_DESCRIPTOR_MAGIC,1,
    module_id,1,activate,deactivate,title,render,event};
