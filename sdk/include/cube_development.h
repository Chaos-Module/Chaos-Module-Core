/* SPDX-License-Identifier: Apache-2.0 */
#ifndef CHAOS_CUBE_DEVELOPMENT_H
#define CHAOS_CUBE_DEVELOPMENT_H
#include "cube_plugin.h"
/* Optional native services exposed by Core on targets with verified adapters.
 * Check host size before accessing any tail.
 * Each provider copies inputs before returning. Events run on the UI task.
 * Unsubscribe must quiesce callbacks before returning success. */
typedef struct {
    uint32_t ms, page;
    int32_t dx, dy; /* calibrated displacement at 100%, in hundredths of px */
    uint32_t contact, valid;
    /* cube_model_host only. Latest uORB timestamp and IEEE 754 axis bits.
     * Timestamps can repeat between samples. valid=0 cancels pending input. */
    uint32_t lo, hi, gx, gy, gz, flipped;
} cube_motion_sample;
typedef struct {
    int32_t x, y;
    uint32_t progress, gesture; /* percent; 0 none, 1 tap, 2..5 left/right/up/down */
    /* Host initializes to zero. direct=1 uses the returned raw touch instead.
     * In direct mode gesture=0 is ready, CUBE_POINTER_WAITING is unarmed. */
    int32_t raw_x, raw_y;
    uint32_t direct, down, reset;
} cube_pointer_result;
#define CUBE_POINTER_WAITING (1u << 31)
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
/* P67 surface extension. Encoders run on the capture worker. Sink and pixels
 * are borrowed only for the duration of the callback. Offset UINT32_MAX
 * appends, otherwise it patches previously emitted bytes on finalization. */
typedef int32_t (*cube_sink)(const uint8_t *,uint32_t,uint32_t);
typedef int32_t (*cube_encoder)(uint32_t command,const uint8_t *bgr,
                                uint32_t delay_ms,cube_sink sink);
typedef struct {
    cube_development_host base;
    /* -1 read; 0 icons, 1 list, 2 icons with text. Returns current layout. */
    int32_t (*launcher)(uint32_t owner,int32_t preference);
    /* 0..3 begin BMP, PNG, APNG, GIF. 4 frame, 5 finish. */
    int32_t (*register_encoder)(uint32_t owner,cube_encoder encoder);
} cube_surface_host;
typedef struct {
    cube_surface_host surface;
    /* Three ordered action IDs copied while this owner configures the dot. */
    int32_t (*slots)(uint32_t owner, uint32_t top, uint32_t middle, uint32_t bottom);
} cube_overlay_host;
/* UI-thread callback. Storage is borrowed for this call only. The host
 * supplies a downsampled watch face, never arbitrary application content.
 * BGRA8888 with tightly packed rows. */
typedef int32_t (*cube_background_filter)(uint8_t *bgra,uint32_t width,uint32_t height);
typedef struct {
    cube_overlay_host overlay;
    /* NULL removes this owner's background. A nonzero interval allows
     * resampling when the dial is visible. Zero keeps a static snapshot. */
    int32_t (*background)(uint32_t owner,cube_background_filter filter,uint32_t interval_ms);
} cube_background_host;
typedef uint32_t (*cube_dock_callback)(int32_t x,int32_t y);
typedef struct {
    cube_background_host base;
    /* Only for first activation without Cube settings. No path argument. */
    int32_t (*read_legacy)(uint32_t owner,uint8_t *bytes,uint32_t capacity);
    /* Points pack X low, Y high. Callback on release supplies the snapped target. */
    int32_t (*dock)(uint32_t owner,uint32_t anchor,cube_dock_callback release);
} cube_model_host;
/* Native launcher layout service. All calls and callbacks run on the UI task.
 * Curves: three planes (X, Y, magnification), 7 rows x 3 columns,
 * each cell = [slope, intercept]. Inputs are row coordinate, row coordinate,
 * rendered Y. The host copies all 126 floats. Pass NULL for both to release.
 * A frame contains local center and pixel diameter, no handles or user data. */
typedef struct { int32_t x, y, diameter; uint32_t visible; } cube_grid_frame;
enum cube_grid_op {
    CUBE_GRID_RESET, CUBE_GRID_PRESS, CUBE_GRID_DRAG, CUBE_GRID_RELEASE,
    CUBE_GRID_CANCEL, CUBE_GRID_CLICKABLE, CUBE_GRID_TICK, CUBE_GRID_MOVING,
    CUBE_GRID_ROUTE, CUBE_GRID_FRAME, CUBE_GRID_RETURN_FROM,
    CUBE_GRID_RETURN_BEGIN, CUBE_GRID_RETURN_CANCEL, CUBE_GRID_RETURN_ACTIVE,
    CUBE_GRID_RETURN_TICK, CUBE_GRID_IDENTITY, CUBE_GRID_FOREGROUND, CUBE_GRID_PRESENT, CUBE_GRID_OUTGOING
};
/* op, index/count or timestamp, x/dx or count, y/dy, optional borrowed frame.
 * RESET returns 2 to request icon-only presentation on labelled grids.
 * RESET x >= 1 offers context callbacks. Return 3 for icon-only + context.
 * RESET x >= 2 offers optional passive outgoing art. PRESENT returns 2 only
 * during overlap. OUTGOING n = recent slot 0..5, result = source index + 1
 * (zero skips), frame.visible = opacity 1..255 for this op only. No input.
 * OUTGOING x=1 while at rest: optional source index + 1 for hidden prewarming;
 * no frame contents required. x=0 requests the current outgoing pose.
 * IDENTITY sends each index with x = native app ID, y = count on grid rebuild.
 * FOREGROUND n = matching app ID, return nonzero to repaint. PRESENT precedes
 * FRAME with n = count, x = launcher screen top. Fill optional passive all-apps
 * key in launcher coordinates. The grid retains input, including key gestures.
 * FRAME uses index and x = current icon count (0 on older hosts).
 * CANCEL returns 2 to request repaint after dropping transient geometry.
 * P67 043 and N67 190 TICK optionally pass elapsed milliseconds in x for icon-only
 * grids (0 = nominal 16 ms on older hosts). No change to the callback ABI.
 * DRAG and TICK report changes. ROUTE returns 0 local, 1 horizontal, 2 vertical. */
typedef uint32_t (*cube_grid_model)(uint32_t, uint32_t, int32_t, int32_t, cube_grid_frame *);
typedef struct {
    cube_model_host base;
    int32_t (*grid)(uint32_t owner, const float *curves, cube_grid_model model);
    /* Activation only. Slots are assigned in the bundled catalog,
     * never filenames supplied by a Cube. */
    int32_t (*legacy_slot)(uint32_t owner, uint32_t slot, uint8_t *bytes, uint32_t capacity);
} cube_grid_host;
#if defined(__arm__)
_Static_assert(sizeof(cube_grid_host)==216,"grid ABI");
#endif
/* Optional scene provider. Bits 0..3 launcher, controls, widgets, messages;
 * bit 4 controls glass, bit 5 launcher glass, bit 6 transparent roots,
 * bit 7 native layout selector. No flags and NULL filters release all layers.
 * Both filters receive separate copies of the same dial thumbnail. */
typedef struct {
    cube_grid_host base;
    int32_t (*scene)(uint32_t owner, uint32_t flags, uint32_t interval_ms,
                     cube_background_filter backdrop, cube_background_filter buttons,
                     uint32_t active_opacity);
} cube_scene_host;
#if defined(__arm__)
_Static_assert(sizeof(cube_scene_host)==220,"scene ABI");
#endif
/* The overlay owner draws premultiplied BGRA into a synchronous borrow.
 * op 0 ball 64x64, op 1..3 menu/interval/slider 128x128.
 * Output size is in the low byte, bits 8/9 mean extend left/up.
 * op 4 hit testing, 5/6/7/8 press/move/hold/release, 9 cancel.
 * A NULL pixel buffer is used for all input operations. */
typedef struct {
    uint32_t op, value, preset;
    int32_t x, y;
    uint8_t clock[8];
} cube_fan_request;
/* Query with pixels == NULL. Return 1 to keep the collapsed dot in stills.
 * This does not affect recording, hit testing or the menu itself. */
#define CUBE_FAN_SHOW_IN_SCREENSHOT 10u
typedef uint32_t (*cube_fan_model)(const cube_fan_request *, uint8_t *);
typedef struct {
    cube_scene_host base;
    int32_t (*fan)(uint32_t owner, cube_fan_model model);
    /* Capture provider only. Bits 0..3 = still path, still format, movie format, movie path. */
    int32_t (*media_defaults)(uint32_t owner, uint32_t options);
} cube_fan_host;
#if defined(__arm__)
_Static_assert(sizeof(cube_fan_host)==228 && sizeof(cube_fan_request)==28,"fan ABI");
#endif
/* With this split-scene flag, the button filter first receives an 84x120
 * BGRA thumbnail for spatial filtering, then a 168x240 interpolated copy
 * for color and opacity. Return zero for both stages to publish. Never keep
 * either pointer. Without the flag the original single call is preserved. */
#define CUBE_SCENE_BUTTON_ATLAS (1u << 8)
/* Retain this owner's unmodified sample while a frozen scene temporarily
 * has no visible regions. Incompatible with live periods and transparency.
 * This does not keep a displayed texture or capture another dial image. */
#define CUBE_SCENE_KEEP_SNAPSHOT (1u << 9)
/* Optional P67 tail. Independent dial sampling periods in ms, 100..5000
 * or zero for a frozen image. The old scene callback keeps one period. */
typedef struct {
    cube_fan_host base;
    int32_t (*scene_split)(uint32_t owner, uint32_t flags, uint32_t interval_ms,
                           cube_background_filter backdrop, cube_background_filter buttons,
                           uint32_t active_opacity, uint32_t button_interval_ms);
} cube_split_scene_host;
#if defined(__arm__)
_Static_assert(sizeof(cube_split_scene_host)==232,"split scene ABI");
#endif
static inline int32_t cube_previous(const cube_host_v1 *h,uint8_t *bytes,uint32_t capacity) {
    const cube_model_host *model=(const void*)h;
    if(!h || h->size<sizeof(*model) || !model->read_legacy)return -2;
    return model->read_legacy(h->owner,bytes,capacity);
}
#if defined(__arm__)
_Static_assert(sizeof(cube_model_host)==208,"model ABI");
_Static_assert(sizeof(cube_surface_host)==192,"surface ABI");
_Static_assert(sizeof(cube_background_host)==200,"background ABI");
#endif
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
