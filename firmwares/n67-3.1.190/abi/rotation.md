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
