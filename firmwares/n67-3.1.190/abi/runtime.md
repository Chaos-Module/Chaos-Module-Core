# N67 / 3.1.190 exact-firmware evidence

AP: 7,775,288 bytes, SHA-256
`3e264bc267431ec71843cc7c2e4acd928b9280ea39ee1cd888636adcebabf82f`.
Source is the user-supplied indexed OTA `77174e6a...deb4`; no firmware bytes
are build inputs or redistributed. Native and device validation are separate.

Independently inspected ARM instructions:

- AP +0x10 reset code references the Thumb entry `0x0C080015`: XIP base is
  `0x0C080000`. Version +0x810 and full Build +0x850 match profile.toml.
- Startup 0x0C08003A..4C copies LMA 0x2C7D1114 to
  0x20096648..0x200AF7F8; BSS ends at 0x200F0ADC. MSP is
  0x2015F260..0x2015FE60. These are observations, not allocation permission.
- NSH command table 0x0C5E9DFC..0x0C5EA20C has 16-byte records. It includes
  exec (0x0C1001BD), mw (0x0C101FBD); no insmod or rmmod. The p67 loader and
  its boot script must not be emitted for this target.
- app_install 0x0C4497CC copies 60 bytes; page registry +44, hidden flag +56.
  Success/refusal does not define a returned status; use lookup to confirm.
  Launcher metadata +28 is called with the app descriptor and returns text.
- Page size 112: remove p67's scheduler_priority field (not activity_context).
  lifecycle/layer/kind +36/37/38, activity_context +40, root +44, signal +48,
  create +72, resume +76, UI destruction +96. System deletes root after callback.
- LVGL v8 and v9 have different style IDs, event layouts and image headers.
  0x0C25EBA1 is the v8 image constructor. Conflicting old candidates
  0x0C1BC041 (image) and 0x0C2BF7ED (style) must not be used.
  0x0C242E8B is the local-style setter (object, property, value, selector).

UI geometry/business source remains the shared component library. The target
backend owns ABI translation, native image conversion and installation.

## Independently reviewed interface details

- `app_lookup` 0x0C4467B5 takes u16. Launcher load 0x0C2A308D takes the
  descriptor pointer; insert 0x0C2A1CBD returns void. No guessed launcher root
  or order-reset call is used. Back 0x0C4490B9 takes no argument.
- LVGL event code is byte +8 masked with 0x7F, CLICKED=7, EVENT_BUBBLE=0x4000.
  Style properties: align=9, x=7, y=8, radius=11, background color=32,
  opacity=33, text color=85, opacity=86, font=87. Colors use 0xAARRGGBB.
  Font 0x0C2665F1 takes NUL family/u16 size/u16 style; MiSans-Medium/style0.
- Settings vtable RAM 0x200A4B1C corresponds to AP offset 0x75F5E8;
  live mirror +0x48, list 0x200CC0B0, shadow 0x200CC238, original row count14.
  Exact callback fingerprint and heap bounds are in settings.toml. Shared
  settings-entry code adds one kind0xFD row only after checking that evidence.
- register_driver 0x0C4F03F1 takes (path, fops, private). First four fops slots
  are open/close/read/write; remaining slots are zero. Buffers are borrowed
  only during the synchronous VFS callback. Core does not use file private+20.
- clock_gettime 0x0C0BB095 writes sec64 at0 and nsec32 at8. VFS and all other
  function pointers are listed in symbols/native.toml, with Thumb state.

## Experimental installation contract

The AP's command table cannot load p67 KO files. This target instead builds a
checked flat image from its own ARM ELF. The host resolves PC-relative branches;
the native materializer validates the complete ABS32/MOVW/MOVT plan before
writing a resident image. The format is internal, not a frozen SDK/module ABI.

Lua verifies a closed UpVal/TString, roots a 4160-byte holder and selects an
aligned 4096-byte span within that allocation. Stage0 runs there temporarily;
stage1 and its input are kernel-heap temporaries, and Core remains in aligned
user heap. Stage1 uses RX; unified Core contains data/BSS and requires RWX.
Stage0 reserves rounded MPU coverage plus alignment padding, not just code size.

The explicit native entry checks exact version/full Build before invoking any
firmware function, then registers /dev/chaos_core. It makes no LVGL calls.
After NSH returns, the watchface UI writes R to register the shared three pages
and settings timer; CHN1 confirms success. Repeated R is idempotent. Failure
before driver publication releases native allocations; success keeps Core
resident because callbacks cannot be unloaded safely.

Lua cleanup disables the temporary mapping before dropping its holder. On
uncertain writes/readback or cleanup failure, an environment-rooted owner table
retains the buffer and refuses another load. This covers the Lua environment's
lifetime; destruction of that environment before reboot is not yet validated.

Host checks execute real compiled ARM instructions with modeled firmware
services. They do not emulate MPU enforcement, cache coherency, GUI rendering,
or NSH scheduling. Bootstrap MPU bitmap/RNR transactions are not atomic against
other firmware loaders. The stock cache helper/register sequence has static
evidence but no physical-device coherency result. These are explicit device
experiment gates. No persistent autoload, trusted release, hot unload, or
independent business-module loading is claimed for N67.
