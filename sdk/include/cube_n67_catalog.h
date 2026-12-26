/* SPDX-License-Identifier: Apache-2.0
 * Bounded read-only catalog. Host chooses paths by verified owner. */
#include "cube_n67.h"
static const cube_host_v1 *host;
static cube_directory_entry_v1 rows[9];
static uint32_t source,offset;
static int more;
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
    source=offset=more=0;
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
        if(!tools->show_image || tools->show_image(host->owner,path,path_length))
            ui->row(ui->parent,"无法预览","仅支持小于等于 256 KB 的兼容图片",0,CUBE_ROW_INFO);
        return 0;
    }
#endif
    int count=cube_n67(host)->catalog(host->owner,source,offset,rows);
    more=count==9 && offset<4088;
    ui->row(ui->parent,caption,detail,0,CUBE_ROW_INFO);
    ui->row(ui->parent,roots[source],"切换目录",1,CUBE_ROW_LINK);
    ui->row(ui->parent,"刷新",NULL,2,CUBE_ROW_LINK);
    if(offset) ui->row(ui->parent,"上一页",NULL,3,CUBE_ROW_LINK);
    if(count<=0 || count>9)
        ui->row(ui->parent,count?"目录不可用":"没有条目","可切换目录或刷新",0,CUBE_ROW_INFO);
    else for(int i=0;i<count && i<8;i++) {
#ifdef CUBE_N67_MEDIA
        if(previewable(&rows[i])) {
            previews|=1u<<i;
            ui->row(ui->parent,(const char *)rows[i].name,"预览",10+i,CUBE_ROW_LINK);
            continue;
        }
#endif
        ui->row(ui->parent,(const char *)rows[i].name,
                rows[i].kind==CUBE_DIRECTORY_FOLDER?"目录":"文件",0,CUBE_ROW_INFO|CUBE_ROW_MARQUEE);
    }
    if(more) ui->row(ui->parent,"下一页",NULL,4,CUBE_ROW_LINK);
    return 0;
}
static int32_t event(uint32_t p,uint32_t a) {
    if(!host || p) return -22;
#ifdef CUBE_N67_MEDIA
    if(path_length) {
        if(a!=5) return -22;
        path_length=0;
    } else if(a>=10 && a<18 && (previews & (1u<<(a-10)))) {
        const char *root=source?"offlinelog/":"chaos/media/";
        while(*root) path[path_length++]=*root++;
        const uint8_t *name=rows[a-10].name;
        while(*name && path_length<sizeof path) path[path_length++]=*name++;
    } else
#endif
    if(a==1){source^=1;offset=0;}
    else if(a==2) offset=0;
    else if(a==3 && offset>=8) offset-=8;
    else if(a==4 && more) offset+=8;
    else return -22;
    more=0;
    host->redraw(host->owner);
    return 0;
}
const cube_plugin_v1 cube_plugin={sizeof(cube_plugin_v1),CUBE_DESCRIPTOR_MAGIC,1,
    module_id,1,activate,deactivate,title,render,event};
