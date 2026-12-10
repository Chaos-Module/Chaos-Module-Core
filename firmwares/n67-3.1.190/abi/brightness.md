# Brightness ABI — 2026-12-10

AP SHA-256 `3e264bc267431ec71843cc7c2e4acd928b9280ea39ee1cd888636adcebabf82f`.
XIP base `0x0C080000`, read-only strings use alias `0x2C080000`.
`0x0C44C1CC` takes one u32 in R0; literal `0x0C44C228` is state `0x200CA360`.
It guards driver +0x1C >= 0, writes target +0x10 and schedules a transition;
+0x118 is the outstanding flag. `apply_brightness_smoothly` string `0x2C75128E`
is referenced at literal `0x0C44C22C`.
`0x0C44CCA0` takes bool in R0, compares/writes primary screen state `0x200B5BD0`
+0xC1, notifies the firmware property service `0x0C4487E8`, then calls
`0x0C44C420(1)`. That routine derives effective auto at brightness state +4
(`0x0C44C4C2..0x0C44C508`) and selects start/stop AGC or manual target.
`brightness_set_auto_adjustment` string `0x2C750FBF` is at literal `0x0C44C5B8`.
Disabling auto is followed by reapplying the captured target, as on P67.

Public host operations run on the UI owner and accept only 600/1200 nit preset
values or boolean auto mode. Presets preserve the existing auto setting; AGC may
subsequently adjust brightness. No full-power flag, manual UI scale, hardware
register, or new persistence policy is changed by a preset.

`tests/run_brightness_firmware_checks.py TARGET AP` executes the original AP
entries, verifies both preset target writes, auto on/off, unchanged auto during
presets, and unavailable driver rejection. Timer/property/log boundaries are
modeled; the auto probe uses the sleeping-screen branch. Core/module/UI tests
separately verify callbacks. This is host/ARM validation, not measured panel
luminance, physical transition, AGC sensor or power validation.
