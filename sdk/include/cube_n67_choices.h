/* SPDX-License-Identifier: Apache-2.0
 * Single preference, registered only while the module is active.
 * The caller provides module_id, caption, detail and choices. */
#include "cube_n67.h"
static const cube_host_v1 *host;
static uint8_t selected;
static int failed;
#define OPTIONS (sizeof choices / sizeof choices[0])
#define SETTINGS(n) ((n)->dev.base.input.terminal.settings)
static int32_t activate(const cube_host_v1 *h) {
    const cube_n67_host *n=cube_n67(h);
    if(!n) return -71;
    uint8_t value=0;
    int rc=SETTINGS(n).read_config(h->owner,&value,1);
    if(rc==-2) value=0;
    else if(rc!=1 || value>=OPTIONS) return -22;
    rc=n->effect(h->owner,value);
    if(rc) return rc;
    selected=value;
    failed=0;
    host=h;
    return 0;
}
static int32_t deactivate(void) {
    /* Core releases the owner's state after successful deactivation. */
    host=NULL;
    return 0;
}
static const char *title(uint32_t p) {return p?NULL:caption;}
static int32_t render(uint32_t p,const cube_ui_v1 *ui) {
    if(!host || p || cube_layout(ui,host->owner,2,2)) return -22;
    ui->row(ui->parent,caption,detail,0,CUBE_ROW_INFO);
    for(uint32_t i=0;i<OPTIONS;i++)
        ui->row(ui->parent,choices[i],NULL,i+1,CUBE_ROW_RADIO|(i==selected?CUBE_ROW_CHECKED:0));
    if(failed) ui->row(ui->parent,"设置未更改","请重试",0,CUBE_ROW_INFO);
    return 0;
}
static int32_t event(uint32_t p,uint32_t a) {
    if(!host || p || !a || a>OPTIONS) return -22;
    uint8_t value=a-1;
    const cube_n67_host *n=cube_n67(host);
    failed=n->effect(host->owner,value);
    if(!failed) {
        failed=SETTINGS(n).write_config(host->owner,&value,1);
        if(failed) n->effect(host->owner,selected);
        else selected=value;
    }
    host->redraw(host->owner);
    return 0;
}
const cube_plugin_v1 cube_plugin={sizeof(cube_plugin_v1),CUBE_DESCRIPTOR_MAGIC,1,
    module_id,1,activate,deactivate,title,render,event};
