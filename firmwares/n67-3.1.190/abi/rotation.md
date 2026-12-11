# Native display rotation — n67 3.1.190

Exact AP identity is profile.toml. Lua display property table at 0x2C75D894
references set_rotation 0x0C46C721. This AP inlines LVGL8's setter. Original
instructions map degree180 to enum2; default display slot 0x200B3750; display
first word is driver*, whose byte+16 bits4..5 are rotated. Native resolution
getters 0x0C2578FD/0x0C257921 read those bits. Native input's display mapping
uses the same driver rotation, unlike object transform styles.

The adapter supports 0/180 only (dimensions unchanged), changes only bits4..5,
clears old dirty areas +0x34..0x154 and count+0x154, then calls the original
lv_obj_invalidate 0x0C23B38B for screen/previous/top/system objects at +0x10..1C.
Original Lua setter performs the same dirty-area reset after the rotation write.
No raw LVGL structure escapes this adapter; no generic business target branch.

`tests/run_rotation_firmware_checks.py` executes the original Lua handler,
models Lua arguments and refresh leaves, verifies default slot and 0/180 bits.
Physical panel and touch-coordinate behavior remain device acceptance work.

## 2026-12-12 crash correction

Exact AP SHA-256 was rechecked locally. 0x0C46C721 is a Lua C handler.
At C46C72A it calls C497E24 to obtain userdata, then C1806A4 with the
Lua state and argument index 2 to read degrees. It cannot be called with
a display pointer or default-display slot. The incorrect native symbol
and call introduced in 6255b8e have been removed.

For 0/180, the adapter writes the verified rotation bits, resets dirty
areas, invalidates roots, and dispatches driver+0x44 with the driver
pointer. The original handler performs that dispatch at C46C7F8..800.
The missing driver update explains the earlier touch-only rotation.
No resolution change is required for 0/180. The firmware probe now checks
the driver callback argument and both directions. The compiled Core probe
checks the same callback on enable and owner cleanup. Physical display
acceptance remains pending.
