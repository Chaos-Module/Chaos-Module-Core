/* SPDX-License-Identifier: Apache-2.0 */
#ifndef CHAOS_CUBE_GRID_PLANES_H
#define CHAOS_CUBE_GRID_PLANES_H
#include "cube_scoped_files.h"

/* Optional multi-column launcher service. The legacy grid() ABI always
 * reads three columns. Use this entry for a different native column count.
 * Planes are X, Y, magnification, each with seven rows of [slope, intercept]
 * per column. The UI owner copies 3 * 7 * columns * 2 finite floats during
 * the call. Release via grid(owner, NULL, NULL), also used for stock curves.
 * A shape mismatch fails before the first read. */
typedef struct {
    cube_scoped_host prefix;
    int32_t (*grid_planes)(uint32_t owner, uint32_t columns,
                           uint32_t float_count, const float *planes);
} cube_grid_planes_host;
#if defined(__arm__)
_Static_assert(sizeof(cube_grid_planes_host) == 264, "multi-column grid ABI");
#endif
static inline const cube_grid_planes_host *cube_grid_planes(const cube_host_v1 *h) {
    const cube_grid_planes_host *api = (const void *)h;
    return h && h->abi == 1 && h->size >= sizeof(*api) && api->grid_planes ? api : NULL;
}
#endif
