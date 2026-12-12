/* SPDX-License-Identifier: Apache-2.0 */
#ifndef CHAOS_CUBE_DEVELOPMENT_H
#define CHAOS_CUBE_DEVELOPMENT_H
#include "cube_plugin.h"
/* Optional services exposed by Core on targets with verified adapters.
 * Each provider copies inputs before returning. Events run on the UI task.
 * Unsubscribe must quiesce callbacks before returning success. */
typedef struct {
    uint32_t ms, page;
    int32_t dx, dy; /* calibrated displacement at 100%, in hundredths of px */
    uint32_t contact, valid;
} cube_motion_sample;
typedef struct {
    int32_t x, y;
    uint32_t progress, gesture; /* percent; 0 none, 1 tap, 2..5 left/right/up/down */
} cube_pointer_result;
typedef void (*cube_motion_handler)(const cube_motion_sample *,cube_pointer_result *);
typedef struct {
    cube_maintenance_host_v1 base;
    /* Match the production radio prefix, including nullable N67 slots. */
    int32_t (*local_name)(uint32_t,uint8_t *,uint32_t);
    int32_t (*rename_local)(uint32_t,const uint8_t *,uint32_t);
    int32_t (*motion)(uint32_t,cube_motion_handler);
    int32_t (*overlay)(uint32_t,uint32_t diameter,uint32_t opacity,
                       void (*on_select)(uint32_t slot));
    /* IDs 0..8 follow the shared device action catalog. */
    int32_t (*shortcut)(uint32_t,uint32_t);
    /* 0 stop, 1 start, 2 arm capture, 3 cancel, 4 open media browser.
     * paths 0 device log / 1 app media. Formats 0 BMP/APNG, 1 PNG/GIF. */
    int32_t (*media)(uint32_t,uint32_t,uint32_t,uint32_t);
    /* bit 0 recording, bit 1 armed. Negative values are errors. */
    int32_t (*media_state)(uint32_t);
    /* Preference query on the UI task. Event 1 opens, 2 closes. Return zero
     * to disable that direction, nonzero to request the native transition.
     * Core owns lifecycle event coalescing, captured frames and cleanup. */
    int32_t (*transitions)(uint32_t,uint32_t (*)(uint32_t app,uint32_t event,uint32_t now));
} cube_development_host;
#if defined(__arm__)
_Static_assert(offsetof(cube_development_host,motion)==sizeof(cube_radio_host_v1),"radio prefix");
_Static_assert(sizeof(cube_development_host)==184,"development ABI");
#endif
static inline const cube_development_host *cube_dev(const cube_host_v1 *h) {
    if(!h || h->abi!=1 || h->size<sizeof(cube_development_host) || !h->redraw) return NULL;
    const cube_development_host *d=(const void*)h;
    return d->base.input.terminal.settings.read_config && d->base.input.terminal.settings.write_config ? d:NULL;
}
static inline int cube_layout(const cube_ui_v1 *ui,uint32_t owner,int x,uint32_t top) {
    if(!ui || ui->size<sizeof(cube_preference_ui_v1) || ui->owner!=owner || ui->abi!=1 || !ui->row) return -71;
    const cube_page_layout_ui_v1 *l=(const void*)ui;
    return l->configure_page ? l->configure_page(owner,x,top):-71;
}
#endif
