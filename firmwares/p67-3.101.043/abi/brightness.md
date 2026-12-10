# Brightness ABI — 2026-12-10

AP SHA-256 `519307675665e4866d722a8119a98589c397b614ac3294cb87bfc86de45756ec`.
XIP base `0x0C0C0000`. `0x0CA6EF34` takes one u32 in R0, loads state `0x2013F148`
from literal `0x0CA6EFAC`, rejects driver (+0x1C) < 0 and writes target +0x10 before
scheduling a transition through firmware timer services. +0x180 is the outstanding
transition flag; this entry bypasses the UI manual-value conversion.
`0x0CA6F6F8` compares and writes auto byte +4 (literal at `0x0CA6F7A8`), then
selects firmware manual/AGC policy. Its off branch can apply saved manual +0x0C.
Core captures the current target first and reapplies it after disabling auto to
avoid falling back to an uninitialized/zero manual value.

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
