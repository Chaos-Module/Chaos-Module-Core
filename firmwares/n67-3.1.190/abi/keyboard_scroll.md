# Native list scroll ABI

Exact AP SHA-256 `3e264bc267431ec71843cc7c2e4acd928b9280ea39ee1cd888636adcebabf82f`,
mapped at `0x0c080000`. `lv_obj_get_scroll_x` Thumb `0x0c23bcc9` reads object+8,
negates the signed16 coordinate at specific attributes+0x10, zero if absent.
`lv_obj_scroll_to_x` Thumb `0x0c2426b5`: AAPCS(object, signed coordinate, animation).
Cancels the X animation via `0x0c258710`, reads the native getter and forwards
signed16(current-target), Y=0 and animation to bounded native scroll `0x0c2425d8`.
`lv_obj_scroll_to_y` Thumb `0x0c242ca1` cancels its previous axis animation,
calls the Y getter, and sends X=0 and signed16(current-target) to the same
bounded scroll routine. The adapter limits restoration to nonnegative signed16 coordinates.
Before restoring into a newly built view, the adapter calls `lv_obj_update_layout`
Thumb `0x0c23c881`. The AP's scroll-to-visible caller uses the same layout function.
The instruction test checks that dirty layout runs on the containing screen and
that nested calls return while the update is already running.
Core uses live UI-owner viewports only, animation=0, small screen coordinates.
The function was located by independently inspecting the neighboring exact-AP
Y setter/callers, not by reusing a P67 address.

`tests/run_keyboard_scroll_abi_checks.py <AP> n67-3.1.190` executes original
getter and absolute setter instructions on both axes with explicit lower animation/movement models,
checking zero/nonzero positions and both movement directions. Native lower
bounds/layout remain a model boundary; device gestures remain pending.
