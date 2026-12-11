/* SPDX-License-Identifier: Apache-2.0 */
#include <assert.h>
#include <string.h>
#include "cube_plugin.h"
#include MODULE_SOURCE
static cube_datetime_v1 current={2024,2,29,9,28,15};
static unsigned state=CUBE_INPUT_ACCEPTED,calls,requested;
static char input[16]="";
static int32_t get(uint32_t o,cube_datetime_v1 *out) {assert(o==7);*out=current;return 0;}
static int32_t change(uint32_t o,uint32_t a,uint32_t b) {assert(o==7);calls++;return a==0 || b==0?-22:0;}
static int32_t request(uint32_t o,const uint8_t *s,uint32_t n,uint32_t action) {assert(o==7 && n==4 && action==COMPLETE);assert(s[0]=='0');requested++;return 0;}
static int32_t read_result(uint32_t o,uint8_t *out,uint32_t cap,uint32_t *s) {assert(o==7 && cap>strlen(input));strcpy((char*)out,input);*s=state;return strlen(input);}
static void redraw(uint32_t o) {assert(o==7);}
static unsigned rows;
static uint32_t row(uint32_t p,const char *t,const char *v,uint32_t a,uint32_t f) {(void)p;(void)v;(void)a;assert(t);if (!(f&CUBE_ROW_GAP)) rows++;return 1;}
int main(void) {
 cube_calendar_host_v1 host={.host={.size=sizeof(host),.abi=1,.owner=7,.redraw=redraw,.request_numeric=request,.read_input=read_result},.get_datetime=get,.set_date=change,.set_time=change};
 assert(cube_plugin.activate(&host.host)==0);
 cube_ui_v1 ui={.size=sizeof(ui),.abi=1,.owner=7,.row=row};
 assert(cube_plugin.render(0,&ui)==0 && rows==2);
 assert(cube_plugin.event(0,EDIT)==0 && requested==1);
 strcpy(input,"1029");assert(cube_plugin.event(0,COMPLETE)==0 && calls==1 && error==0);
 assert(cube_plugin.event(0,COMPLETE)==-22);
 assert(cube_plugin.event(0,EDIT)==0);state=CUBE_INPUT_CANCELLED;assert(cube_plugin.event(0,COMPLETE)==0 && calls==1);
 state=CUBE_INPUT_ACCEPTED;
 const char *bad[]={"","1","12345","abcd","9999"};
 for (unsigned i=0;i<5;i++) {assert(cube_plugin.event(0,EDIT)==0);strcpy(input,bad[i]);assert(cube_plugin.event(0,COMPLETE)==0 && error==1 && calls==1);}
 assert(cube_plugin.deactivate()==0);return 0;
}
