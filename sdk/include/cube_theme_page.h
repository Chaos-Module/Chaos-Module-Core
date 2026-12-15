/* SPDX-License-Identifier: Apache-2.0 */
#ifndef CHAOS_CUBE_THEME_PAGE
#define CHAOS_CUBE_THEME_PAGE
#include "cube_theme.h"
/* Keep a separate snapshot for each resource kind. A render discovers newly delivered
 * resources. Do not refresh the snapshot behind a confirmation. */
typedef struct {
  const cube_host_v1 *host;
  const cube_theme_host *api;
  cube_theme_list list;
  uint32_t kind, confirm, confirm_page;
  int32_t error;
} cube_theme_page;
static inline int theme_call(cube_theme_page *p, uint32_t op, uint32_t value) {
  if (!p->host)
    return -13;
  return p->api->theme(p->host->owner, op, p->kind, value, &p->list);
}
static inline int theme_start(cube_theme_page *p, const cube_host_v1 *h,
                              uint32_t kind) {
  const cube_theme_host *t = cube_theme(h);
  if (!t || !h->redraw || !h->open_page)
    return -71;
  p->host = h;
  p->api = t;
  p->kind = kind;
  p->confirm_page = 1;
  p->confirm = 0;
  p->error = 0;
  int rc = theme_call(p, THEME_START, 0);
  if (rc)
    p->host = NULL;
  return rc;
}
static inline int theme_end(cube_theme_page *p) {
  if (!p->host)
    return 0;
  int rc = theme_call(p, THEME_END, 0);
  if (!rc)
    p->host = NULL;
  return rc;
}
static inline int theme_render(cube_theme_page *p, uint32_t page,
                               const cube_ui_v1 *u, const char *official) {
  if (!p->host || !u || u->owner != p->host->owner || page > 1)
    return -22;
  if (page == 1) {
    if (p->confirm && !theme_call(p, THEME_PROMPT, p->confirm))
      return 0;
    const cube_file_tools_ui_v1 *f = (const void *)u;
    if (p->confirm)
      p->error = -116;
    if (u->size < sizeof(*f) || !f->navigate)
      return -71;
    return f->navigate(u->owner, 1);
  }
  if (cube_layout(u, u->owner, 2, 2))
    return -22;
  int status = theme_call(p, THEME_LIST, 0);
  if (status < 0) {
    u->row(u->parent, "无法读取清单", NULL, 0, CUBE_ROW_INFO);
    u->row(u->parent, official, NULL, 10, CUBE_ROW_RADIO);
    return 0;
  }
  for (unsigned i = 0; i <= 8; i++) {
    const char *name = i ? p->list.names[i - 1] : official;
    if (name[0])
      u->row(u->parent, name, NULL, 10 + i,
             CUBE_ROW_RADIO | CUBE_ROW_AFTER(10) |
                 (i == p->list.selected ? CUBE_ROW_CHECKED : 0));
  }
  int err = p->error ? p->error : p->list.error;
  if (p->list.pending)
    u->row(u->parent, "正在应用", NULL, 0, CUBE_ROW_INFO);
  else if (err < 0)
    u->row(u->parent,
           err == -116  ? "清单已更新，请重选"
           : err == -16 ? "正在切换，请稍后重试"
           : err == -2  ? "资源文件缺失"
           : err == -22 ? "资源格式不支持"
                        : "操作失败，请重试",
           NULL, 0, CUBE_ROW_INFO);
  return 0;
}
static inline int theme_event(cube_theme_page *p, uint32_t page,
                              uint32_t action) {
  if (!p->host)
    return -13;
  p->error = 0;
  if (!page && action >= 10 && action <= 18) {
    uint32_t slot = action - 10;
    if (slot && !p->list.names[slot - 1][0])
      return -22;
    if (p->list.pending)
      p->error = -16;
    else if (slot && slot == p->list.selected) {
      p->confirm = slot;
      return p->host->open_page(p->host->owner, p->confirm_page);
    } else
      p->error = theme_call(p, THEME_SELECT, slot);
  } else if (page == 1 && action == 30 && p->confirm) {
    p->error = theme_call(p, THEME_REMOVE, p->confirm);
    p->confirm = 0;
  } else
    return -22;
  p->host->redraw(p->host->owner);
  return 0;
}
#endif
