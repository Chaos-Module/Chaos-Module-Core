/* SPDX-License-Identifier: Apache-2.0 */
#ifndef CHAOS_CUBE_FRAME_METER_H
#define CHAOS_CUBE_FRAME_METER_H
#include "cube_grid_planes.h"

/* UI-owner callback: elapsed milliseconds and distinct painted UI turns.
 * (0, 0) resets the sample window. Return 0 to show "--". NULL releases.
 * Reserved grid_planes stays NULL on P67; no RW6 tail offsets change. */
typedef uint32_t (*cube_frame_sample)(uint32_t elapsed_ms, uint32_t draws);
typedef struct {
  cube_grid_planes_host prefix;
  int32_t (*frame_meter)(uint32_t owner, cube_frame_sample sample);
} cube_frame_host;
#if defined(__arm__)
_Static_assert(sizeof(cube_frame_host) == 268, "frame meter ABI");
#endif
static inline const cube_frame_host *cube_frame_meter(const cube_host_v1 *h) {
  const cube_frame_host *api = (const void *)h;
  return h && h->abi == 1 && h->size >= sizeof(*api) && api->frame_meter ? api : NULL;
}
#endif
