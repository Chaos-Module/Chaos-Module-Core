/* SPDX-License-Identifier: Apache-2.0
 * N67 3.1.190 only. The first 260 bytes retain the existing ABI.
 * Offset 260 stays reserved for the wide display's grid extension.
 * Each owner can configure only its own Chaos-local effect or enumerate
 * its own fixed, read-only directory. No pointers survive a callback.
 */
#ifndef CHAOS_CUBE_N67_H
#define CHAOS_CUBE_N67_H
#include "cube_development.h"
typedef struct {
    cube_development_host dev;
    uintptr_t reserved[20];
    uint32_t tag;
    int32_t (*effect)(uint32_t owner, uint32_t value);
    int32_t (*catalog)(uint32_t owner, uint32_t source, uint32_t offset,
                       cube_directory_entry_v1 *rows);
} cube_n67_host;
#if defined(__arm__)
_Static_assert(offsetof(cube_n67_host,tag)==264 && sizeof(cube_n67_host)==276,"N67 ABI");
#endif
static inline const cube_n67_host *cube_n67(const cube_host_v1 *h) {
    const cube_n67_host *n=(const void *)h;
    if(!cube_dev(h) || h->size<sizeof(*n) || n->tag!=0x4e363701u ||
       !n->effect || !n->catalog) return NULL;
    return n;
}
#endif
