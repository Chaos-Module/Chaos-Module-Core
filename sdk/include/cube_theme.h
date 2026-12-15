/* SPDX-License-Identifier: Apache-2.0 */
#ifndef CHAOS_CUBE_THEME
#define CHAOS_CUBE_THEME
#include "cube_development.h"
/* Roles are capabilities assigned by the exact target's bundled approvals.
 * No filesystem path or native object crosses the boundary. */
enum { THEME_FONT = 1, THEME_ICONS = 2, THEME_SETTINGS = 3 };
enum {
  THEME_LIST,
  THEME_START,
  THEME_END,
  THEME_ACTIVE,
  THEME_SELECT,
  THEME_PROMPT,
  THEME_REMOVE,
  THEME_APP_GET,
  THEME_APP_SET,
  THEME_AVAILABLE,
  THEME_OPEN,
  THEME_RESTORE,
  THEME_SAVE_RESTORE,
  /* The bundled settings provider owns both catalogs. Register its own
   * application-icon page at activation, release both roles on shutdown. */
  THEME_ATTACH,
  THEME_DETACH,
  /* Optional. Only the approved About page may request the bundled animation
   * during a user event. Pass ICONS, 1, NULL. No other preference is changed. */
  THEME_ANIMATE_ON_RESTART
};
typedef struct {
  char names[8][13];
  uint32_t selected, pending;
  int32_t error;
} cube_theme_list;
typedef struct {
  cube_split_scene_host base;
  /* LIST copies one complete snapshot. SELECT, PROMPT and REMOVE require
   * that same snapshot and a 1-based slot. Slot 0 restores the system.
   * A destructive operation additionally requires a host confirmation. */
  int32_t (*theme)(uint32_t owner, uint32_t op, uint32_t kind, uint32_t value,
                   cube_theme_list *entries);
} cube_theme_host;
#if defined(__arm__)
_Static_assert(sizeof(cube_theme_host) == 236 && sizeof(cube_theme_list) == 116,
               "theme ABI");
#endif
static inline const cube_theme_host *cube_theme(const cube_host_v1 *h) {
  const cube_theme_host *t = (const void *)h;
  return h && h->abi == 1 && h->size >= sizeof(*t) && t->theme ? t : NULL;
}
#endif
