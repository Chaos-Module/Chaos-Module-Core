/* SPDX-License-Identifier: Apache-2.0 */
#ifndef CHAOS_CUBE_HEALTH
#define CHAOS_CUBE_HEALTH
#include "cube_theme.h"

/* Local views only. YYYYMMDD is the device's current local date. GET returns
 * a step count or the primary session's duration in seconds (0 if absent).
 * SET requires the corresponding GET result as 'before' and a foreground
 * event. The UI must show the pending change and request confirmation.
 * SET_SLEEP takes whole hours [1,12] and deep sleep percent [0,100].
 * A successful SET returns the read-back value in the same units as GET.
 * SET_SLEEP returning -115 means both files were verified but the system
 * refresh notification failed. Do not retry a committed edit automatically. */
enum {
    CUBE_HEALTH_GET_STEPS = 1, CUBE_HEALTH_GET_SLEEP,
    CUBE_HEALTH_SET_STEPS, CUBE_HEALTH_SET_SLEEP
};
typedef struct {
    cube_theme_host base;
    int32_t (*health)(uint32_t owner, uint32_t op, uint32_t date, uint32_t before,
                      uint32_t value, uint32_t deep_percent);
} cube_health_host;
#if defined(__arm__)
_Static_assert(sizeof(cube_health_host) == 240, "health ABI");
#endif
static inline const cube_health_host *cube_health(const cube_host_v1 *h) {
    const cube_health_host *t = (const void *)h;
    return h && h->abi == 1 && h->size >= sizeof(*t) && t->health ? t : NULL;
}
#endif
