# Keyboard horizontal scroll ABI

Exact AP SHA-256 `519307675665e4866d722a8119a98589c397b614ac3294cb87bfc86de45756ec`.
Startup copies AP `[0x4d440,0xcd940)` to executable `0x1c000000`.
`lv_obj_get_scroll_x` Thumb `0x1c02cce9`: live object+8 points to specific attributes,
returns negative signed32 at +0x20, zero when attributes absent.
`lv_obj_scroll_to_x` Thumb `0x1c02dfed`: AAPCS(object, signed32 target, animation).
Cancels the X animation via `0x1c059dd0`, updates native layout `0x1c02c760`,
clamps against native extents and dispatches movement to `0x1c02d708`.
Core calls only on UI owner with a live shared-component viewport, animation=0.
No private offsets are used by business/UI code.

`tests/run_keyboard_scroll_abi_checks.py <AP> p67-3.101.043` executes the original
getter/setter instructions; lower animation/layout/style/extent/movement calls
are explicit models. Checks zero/nonzero current coordinates, movement in both
directions, same-position shortcut, absent attributes and bounded movement.
Host+static ABI verification passed; device gestures and actual layout pending.
Candidate addresses were oriented using existing target symbol metadata only,
then independently checked against this AP. No reference implementation copied.
