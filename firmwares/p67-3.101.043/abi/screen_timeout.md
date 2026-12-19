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

### Transfer keep-on

On this AP the MiWearScreen routines at CA72A54, CA72D64, CA72B6C and
CA72ACC respectively allocate a named 32-byte session, set keep-on (1 is
ENABLED at 2CDBBF48), start it with the boolean flag clear and destroy
it. The name is retained, so its storage must be static. Destruction also
stops active sessions. These UI operations take pointers or integer arguments
in R0/R1. Only the allocator returns a value used by Core. Keep-on folds
active handles at CA71A98 independently of the configured dimmer timeout.
The exact-AP test runs both list transitions and the keep-on fold with
two owners, allocation failure and no setting writes. Physical panel timing,
gesture handling and active display timers remain hardware checks.
