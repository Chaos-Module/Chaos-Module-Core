# N67 configured palm rejection — 2026-12-11

Exact AP SHA-256: `3e264bc267431ec71843cc7c2e4acd928b9280ea39ee1cd888636adcebabf82f`.
Original AP was read only. Independent disassembly and executable probes, no old Chaos implementation used.

Screen state base is `0x200B5BD0`. These are separate settings:

| Offset | Meaning |
| --- | --- |
| +D0 / +D1 | Configured double-click / slide-up wake |
| +D2 | Configured palm rejection |
| +1B4 / +1B5 / +1B6 | Effective wake / palm policy after sessions |
| +328 / +329 | Published double-click / slide-up wake flags |

The previous binding mislabeled +328 as palm. `C44B8EC` only publishes wake
flags (its log string explicitly names `touch_double_click_enabled` and
`touch_slide_up_enable`); writing zero there disables double-click waking and
is overwritten by the next screen-policy refresh. It never updates configured palm.

`C44BAB4` (Thumb `C44BAB5`) is `void(uint8 enabled)` under AAPCS. It compares
and stores +D2, invokes `C4487E8(key, enabled)` with literal `C44BADC` pointing
to `persist.screen.touch_palm` at XIP alias `2C6EED71`, then calls `C44B98C(1)`.
It has no return-status contract. It does nothing when configured palm is unchanged.

`C44B98C` (Thumb `C44B98D`) takes a recompute flag in R0. With 1 it reads
+D0/+D1/+D2 and the active session list (+E4, sentinel +E0), updates effective
policy, then publishes the configured wake flags through `C44B8EC`.
Session +11 uses 0=inherited, 1=enabled, 2=disabled. Session overrides do not
change configured +D2 or the property. `C44C5C8` is one caller recomputing all
screen policies. Core explicitly recomputes even after an unchanged setter to
repair effective wake state left by older Core without overriding user preferences.

Run `.venv-test/bin/python tests/run_n67_touch_palm_checks.py <AP>`.
The probe checks the complete AP hash, executes the original setter and refresh
with all four wake-setting combinations, enabled/disabled transitions, property
key/value, repeated policy refresh, correction of the old corrupted effective
flag, IPC wake payload and temporary session override/removal. Property storage,
logging, IPC and physical hardware are modeled. Sleep/wake and charging on the
physical band require separate validation; repeated refresh is not a charging
hardware simulation. No firmware source or bytes are redistributed.
