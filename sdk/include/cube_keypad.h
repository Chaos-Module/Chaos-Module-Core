/* SPDX-License-Identifier: Apache-2.0 */
#ifndef CHAOS_CUBE_KEYPAD
#define CHAOS_CUBE_KEYPAD
#include "cube_cards.h"

/* Opt in to the shared menu's short-label metrics. SWITCH|WRAP reserves
 * room for the control even on multi-line catalog names. */
#define CUBE_ROW_MENU (1u << 16)
typedef struct {
  cube_cards_ui_v1 base;
  /* Render as the only component below the header. No text/session buffer
   * is exchanged with a keyboard provider. Keys send base..base+9, delete
   * sends base+10. Back or pause sends base+11 without a write permit.
   * The owner must erase its input and reject incomplete sessions. */
  int32_t (*masked_keypad)(uint32_t owner, uint32_t filled, uint32_t base);
} cube_keypad_ui_v1;
#if defined(__arm__)
_Static_assert(sizeof(cube_keypad_ui_v1) == 108, "keypad UI ABI");
#endif
static inline const cube_keypad_ui_v1 *cube_keypad(const cube_ui_v1 *ui) {
  const cube_keypad_ui_v1 *api = (const void *)ui;
  return ui && ui->abi == 1 && ui->size >= sizeof(*api) && api->masked_keypad
             ? api : NULL;
}
#endif
