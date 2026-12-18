/* SPDX-License-Identifier: Apache-2.0 */
#ifndef CHAOS_CUBE_LOG_MASK_H
#define CHAOS_CUBE_LOG_MASK_H
#include "cube_local.h"
/* Approved provider only. -1 reads, 0..255 replaces during activation or
 * a page event. Returns the observed mask or a negative error. */
typedef struct {
    cube_local_host prefix;
    int32_t (*log_mask)(uint32_t owner, int32_t value);
} cube_log_mask_host;
#if defined(__arm__)
_Static_assert(sizeof(cube_log_mask_host)==256,"system log mask ABI");
#endif
static inline const cube_log_mask_host *cube_log_mask(const cube_host_v1 *h) {
    const cube_log_mask_host *api=(const void *)h;
    return h && h->abi==1 && h->size>=sizeof(*api) && api->log_mask ? api : NULL;
}
#endif
