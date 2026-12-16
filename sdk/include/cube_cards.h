/* SPDX-License-Identifier: Apache-2.0 */
#ifndef CHAOS_CUBE_CARDS
#define CHAOS_CUBE_CARDS
#include "cube_plugin.h"

/* Shared presentation primitives. Borrowed strings are copied on render.
 * Check ui.size before using any extension. Actions are 16-bit, zero means
 * disabled. A status card in selection mode may omit both inset actions. */
#define CUBE_ROW_PRIMARY (1u << 11)
#define CUBE_LEFT_ACTIVE 1u
#define CUBE_RIGHT_ACTIVE 2u
#define CUBE_CARD_SELECTED 4u
typedef struct {
    const char *title, *subtitle, *left, *right;
    uint32_t open, left_action, right_action, flags;
} cube_status_card_v1;
typedef struct {
    cube_scrolling_ui_v1 base;
    int32_t (*status_card)(uint32_t owner, const cube_status_card_v1 *card);
    int32_t (*styled_pair)(uint32_t owner, const char *left, uint32_t left_action,
                           const char *right, uint32_t right_action, uint32_t active);
    int32_t (*edition)(uint32_t owner, const char *product, const char *version);
} cube_cards_ui_v1;
#if defined(__arm__)
_Static_assert(sizeof(cube_status_card_v1)==32,"status card ABI");
_Static_assert(sizeof(cube_cards_ui_v1)==104,"cards UI ABI");
#endif
static inline const cube_cards_ui_v1 *cube_cards(const cube_ui_v1 *u) {
    const cube_cards_ui_v1 *v = (const void *)u;
    return u && u->abi==1 && u->size>=sizeof(*v) && v->status_card && v->styled_pair && v->edition ? v : NULL;
}
#endif
