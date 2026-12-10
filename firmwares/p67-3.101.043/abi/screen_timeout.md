# Configured screen timeout — 2026-12-10

Exact AP SHA-256 `519307675665e4866d722a8119a98589c397b614ac3294cb87bfc86de45756ec`.

Native getter `0x0CA722DC` reads screen base `0x2013F368` +0xD4. Setter `0x0CA72288` rejects non-positive R0, writes +0xD4 at `0x0CA722AA`, and calls `0x0CA70360`. Literal `0x0CA722CC` fixes the base. Refresh `0x0CA70360` reads +0xD4, folds session +0x0C through +0xE0/+0xE4, and keeps effective timeout separately at +0x1B8.

The public read-only binding is `screen_dimmer_timeout_ms` at `0x2013F43C`.
It is a signed positive millisecond field. Non-positive/uninitialized values are
unavailable. The module uses integer seconds (ms / 1000), matching the old display.
No setter, persistence function or temporary lease mechanism is exposed by this task.

`tests/run_screen_timeout_firmware_checks.py TARGET AP` verifies the full AP hash,
executes the original refresh with no sessions and with a longer session lease,
and proves the configured field remains 5000 while effective timeout is 600000.
P67 additionally executes the original getter at several values. Sleeping/no-op
refresh branches avoid timer/hardware effects; this is not a physical timeout test.
Core/Cube ARM tests separately verify actual module UI and strictly read-only behavior.
