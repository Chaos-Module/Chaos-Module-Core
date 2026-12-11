# Configured screen timeout — 2026-12-10

Exact AP SHA-256 `3e264bc267431ec71843cc7c2e4acd928b9280ea39ee1cd888636adcebabf82f`.

Native setter `0x0C44BBE4` rejects non-positive R0, reads and writes screen base `0x200B5BD0` +0xD4; literal `0x0C44BC08` fixes that base. Refresh `0x0C44BAE0` reads +0xD4 at `0x0C44BAEA`, folds session +0x0C through the +0xE0/+0xE4 linked list, and stores effective timeout at +0x1B8 (`0x0C44BB78`).

The public read-only binding is `screen_dimmer_timeout_ms` at `0x200B5CA4`.
It is a signed positive millisecond field. Non-positive/uninitialized values are
unavailable. The module uses integer seconds (ms / 1000), matching the old display.
No setter, persistence function or temporary lease mechanism is exposed by this task.

`tests/run_screen_timeout_firmware_checks.py TARGET AP` verifies the full AP hash,
executes the original refresh with no sessions and with a longer session lease,
and proves the configured field remains 5000 while effective timeout is 600000.
P67 additionally executes the original getter at several values. Sleeping/no-op
refresh branches avoid timer/hardware effects; this is not a physical timeout test.
Core/Cube ARM tests separately verify actual module UI and strictly read-only behavior.


2026-12-11: the optional host tail now exposes a native setter. It accepts
positive signed-32 milliseconds; the business module converts seconds only
when 1 <= seconds <= 2147483. The exact native setter compares/stores configured
+D4, writes `persist.screen.dimmer_timeout`, then refreshes session policy.
N67 entry C44BBE4 calls C4487E8 with literal C44BC0C -> 2C6EEDE4.
P67 entry CA72288 formats with C1EA8BC and calls C2E4A98 using literal
CA722D8 -> 2CCADC34. Both literal strings are `persist.screen.dimmer_timeout`.
The functions return no status; Core verifies the configured readback and
requires the current module's UI event. The exact-AP probe executes setter,
unchanged/invalid input refusal and refresh; property/log/timer boundaries
remain modeled. Actual timeout and persistence across reboot require hardware.
