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
