/* SPDX-License-Identifier: Apache-2.0 */
#ifndef CHAOS_CUBE_STATUS_WINDOW
#define CHAOS_CUBE_STATUS_WINDOW
#include "cube_keypad.h"

/* Same identity and edge semantics as list_window, but each card has
 * three actions. Use at most 8 prefix slots, then 8 status cards.
 * Keep prefix controls stable while sliding. Older hosts retain paging. */
typedef struct {
  cube_keypad_ui_v1 base;
  int32_t (*status_window)(uint32_t owner, uint32_t before, uint32_t after);
} cube_status_window_ui_v1;
#if defined(__arm__)
_Static_assert(sizeof(cube_status_window_ui_v1)==112, "status window ABI");
#endif
static inline const cube_status_window_ui_v1 *cube_status_window(const cube_ui_v1 *u) {
  const cube_status_window_ui_v1 *w = (const void *)u;
  return u && u->abi == 1 && u->size >= sizeof(*w) && w->status_window ? w : NULL;
}
#endif
