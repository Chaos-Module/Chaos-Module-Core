/* SPDX-License-Identifier: Apache-2.0 */
#include "cube_frame_meter.h"

static const cube_host_v1 *host;
static const cube_frame_host *service;
static const cube_settings_host_v1 *settings;
static int enabled, error;
static uint32_t frames[4], periods[4], next;

/* Count only reported draw passes. Normalize by elapsed time, not timer rate.
 * A wake/recreate starts an empty window; no frames are carried across sleep. */
static uint32_t sample(uint32_t ms, uint32_t draws) {
  if (!ms || ms > 2000) {
    for (unsigned i = 0; i < 4; ++i) periods[i] = frames[i] = 0;
    next = 0;
    return 0;
  }
  periods[next] = ms;
  frames[next] = draws;
  next = (next + 1) % 4;
  uint32_t elapsed = 0, count = 0;
  for (unsigned i = 0; i < 4; ++i) {
    elapsed += periods[i];
    count += frames[i];
  }
  return elapsed < 1000 ? 0 : (count * 1000 + elapsed / 2) / elapsed;
}

static int set_enabled(int on) {
  int rc = service->frame_meter(host->owner, on ? sample : NULL);
  if (!rc) enabled = on;
  return rc;
}

static int32_t activate(const cube_host_v1 *h) {
  service = cube_frame_meter(h);
  if (!service || !h->redraw) return -71;
  host = h;
  settings = (const void *)h;
  enabled = error = 0;
  uint8_t pref[2];
  if (settings->read_config && settings->read_config(h->owner, pref, sizeof pref) == 2 &&
      pref[0] == 1 && pref[1] == 1)
    error = set_enabled(1);
  return 0;
}

static int32_t deactivate(void) {
  if (host && enabled) {
    int rc = set_enabled(0);
    if (rc) return rc;
  }
  host = NULL;
  service = NULL;
  settings = NULL;
  return 0;
}

static const char *title(uint32_t page) {
  (void)page;
  return "帧率悬浮球";
}

static int32_t render(uint32_t page, const cube_ui_v1 *ui) {
  if (page || !host || !ui || ui->abi != 1 || ui->owner != host->owner) return -71;
  ui->row(ui->parent, "显示帧率", NULL, 1,
          CUBE_ROW_SWITCH | (enabled ? CUBE_ROW_CHECKED : 0));
  if (error)
    ui->row(ui->parent, "设置失败", "请重试", 0, CUBE_ROW_INFO);
  ui->row(ui->parent, "全局显示", "退出 Chaos 后继续显示。拖动悬浮球可移动，松手贴边。", 0,
          CUBE_ROW_INFO | CUBE_ROW_WRAP);
  ui->row(ui->parent, "读数说明", "显示最近约一秒的界面重绘帧率。静止时显示 --。", 0,
          CUBE_ROW_INFO | CUBE_ROW_WRAP);
  return 0;
}

static int32_t event(uint32_t page, uint32_t action) {
  if (page || !host || action != 1) return -22;
  const int old = enabled;
  error = set_enabled(!old);
  if (!error) {
    uint8_t pref[2] = {1, (uint8_t)enabled};
    if (!settings->write_config || settings->write_config(host->owner, pref, sizeof pref)) {
      set_enabled(old);
      error = -5;
    }
  }
  host->redraw(host->owner);
  return 0;
}

const cube_plugin_v1 cube_plugin = {
    .size = sizeof(cube_plugin_v1), .magic = CUBE_DESCRIPTOR_MAGIC,
    .abi = CUBE_ABI_V1, .id = "fps_meter", .page_count = 1,
    .activate = activate, .deactivate = deactivate, .title = title,
    .render = render, .event = event,
};
