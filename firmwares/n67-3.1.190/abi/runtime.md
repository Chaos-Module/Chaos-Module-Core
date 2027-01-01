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
stage1 is a small kernel-heap temporary. Its complete input bundle and the
resident Core use user heap. Stage1 uses RX; unified Core contains data/BSS and requires RWX.
Stage0 reserves rounded MPU coverage plus alignment padding, not just code size.

The explicit native entry checks version 3.1.190 before invoking any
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

## 2026-12-04: actual Lua capture/layout correction

Device feedback stopped at `unexpected closed UpVal/TValue layout` before any
native execution. The previous workspace created its captured local inside
the still-active acquire frame, so the UpVal was open. Its tag+20 check was
also wrong. Earlier fixture tests assumed closed state and reproduced that
incorrect offset; their PASS was not evidence for the real Lua capture ABI.

Exact AP has Lua 5.4.0 (version string AP+0x5CCF99). Independent disassembly:

- newupval 0x0C18AABC allocates 32 bytes (0x0C18AAC8), writes the stack TValue
  pointer at UpVal+8 (0x0C18AAD4), and open links at +16/+20 (0x0C18AAD8).
- Close path 0x0C18ABEA..0x0C18ABFA copies the 8-byte Value to UpVal+16,
  writes its tag at +24 and then points UpVal+8 to its own +16 field.
  lua_type at 0x0C17FEAE independently reads TValue tag+8, not +4.
- debug.upvalueid wrapper 0x0C188819 returns the closure's actual UpVal pointer;
  obtaining its identity does not close it.
- Long string creation 0x0C179E2C allocates len+17 bytes, tag0x14; length+12
  and data+16 are unchanged. 0x0C179E4A writes the length, and 0x0C17B334
  copies bytes to object+16.

The holder now comes from a returned factory frame, before inspecting the
closed pointer. The entire 32-byte UpVal must be in bounds; string TValue tag
is checked at +24. Open pointers and the former tag+20 model remain rejected.
Real Lua 5.4.0 host-VM regression checks closure state and collection between
reads; only host addresses are normalized to the independently verified target
offsets. It is not execution inside the watch's interpreter or a device pass.

## 2026-12-04: directory creation and requested version-only policy

The device then failed at resource-directory creation. cmd_mkdir 0x0C10038D
uses strchr on the absolute full path when -p is set (0x0C1003D8..0x0C1003EE),
temporarily replacing its first slash with NUL before calling mkdir at
0x0C1003F8. nsh_fullpath 0x0C0FC894's absolute path branch duplicates the input
unchanged (0x0C0FC8AA..0x0C0FC8B0). The initial operation is therefore mkdir("").
Also, the -p EEXIST branch at 0x0C100408..0x0C100410 does not clear the negative
saved return value. It cannot be treated as an idempotent recursive mkdir.

N67 now issues plain mkdir for /data/chaos, /data/chaos/assets and the fixed
resource generation in order. An EEXIST return does not interrupt deployment;
actual temporary-file write/readback/rename reports real missing-directory,
permission or disk failures. No unverified directory-open probe is used.

Per the user's explicit override, runtime firmware identity is version-only:
Lua, stage0/stage1 and Core require 3.1.190 including its terminator, and do not
read/compare the Build string. Profile boot_identity.match_build=false drives
Core/model fallback policy; p67 defaults to version-and-Build. AP SHA remains
provenance for target bindings and package transport, not a live device hash
check. Buffer/relocation/payload validity remains part of loader correctness.


## 2026-12-04: user heap memory statistics

Same exact AP SHA-256 as above, inspected read-only. The resource module's
previous name-last/seven-number parser does not match this target's procfs.

- `meminfo_read` at `0x0C3859A0` uses header format at LMA `0x2C6F1861`:
  `%13s%11s%11s%11s%11s%7s%7s\n`. Header arguments are empty name, total,
  used, free, largest, nused, nfree (`0x0C3859D2..0x0C3859FA`).
- Row format LMA `0x2C6F1885` is
  `%12s:%11lu%11lu%11lu%11lu%7lu%7lu\n`. Heap name precedes six numbers;
  capacities are byte counts, with no KiB scaling in the print path.
- The heap list head is at `0x200B83F4`; each record has name+0, heap+4,
  next+8. `0x0C385A34..0x0C385A68` calls mallinfo `0x0C0F0900` and prints
  arena, uordblks, fordblks, mxordblk, aordblks, ordblks in that order.
  Its result is six u32 words; this is evidence for procfs, not a new SDK ABI.
- Startup `0x0C0C1064..0x0C0C107C` initializes the heap with name `Umem`
  (LMA `0x2C5D9CE9`, literal `0x0C0C1290`), byte range
  `0x3CF7E080..0x3DFF0000`, then stores the returned heap at `0x200B0D44`.
  User memalign at `0x0C0F0E7C` loads that same cell (literal
  `0x0C0F0EA4`). Kmem and img_cache are separate registered heaps.
- The reader uses procfs offset/copy helper `0x0C37EF38` and updates file
  position at+8. Reads can split rows; the host file API collects chunks before
  the module parses the text. Missing/corrupt/full-buffer samples stay invalid.

`tests/run_n67_memory_checks.py <exact AP>` executes the real meminfo handler
and procfs copy helper with synthetic linked heaps/statistics, checking full
and 1/17/79-byte reads plus EOF. mallinfo, snprintf and the external-ROM memcpy
trampoline are explicit mocks. The generated text then passes through the
actual compiled staged Core, host IO, resource module and homepage: 6 MiB of
16 MiB displays `6.0M/16.0M`; this is a synthetic regression value, never a
claimed physical-device measurement. Bad, truncated and missing data clear
that label to `--`, and valid input restores it. Firmware UI/VFS remain models.


## 2026-12-05: independent module experiment

The user explicitly requested extending dynamic modules to N67. The existing
flat-image backend is reused; no P67 insmod address or new firmware loader is
assumed. Core has an opt-in `--p2-probe` build, the same ABI 2 descriptor and
single-request delivery protocol. Descriptor bundles set word+72 to 1 (Core
bootstrap remains 0); materializers reject the other entry mode. Module code
is never invoked as a Core bootstrap constructor.

Independently disassembled the exact AP before binding:
- errno 0x0C0E4120 calls TLS getter 0x0C0EF48C, returns TLS+20 or fallback.
- pthread_attr_init 0x0C0E4744 copies exactly 12 bytes; stack setter
  0x0C0E4776 checks >255 and writes attr+8. pthread_create 0x0C0E6A00 takes
  thread-output, attrs, callback, argument; reads stack+8 and callback/argument
  from r2/r3. The resident worker requests a 16 KiB stack.
- usleep 0x0C0EE82C creates sec64/nsec32 and calls 0x0C4DF23C.
- opendir 0x0C0E4138 allocates 104 bytes, opens with 0xC01, stores fd+0;
  readdir 0x0C0E4198 reads 98 bytes to dir+4. closedir 0x0C0E4170 closes fd
  then frees the stream. Shared directory code uses initialized 98-byte records.
- NSH rename calls 0x0C37F490 at 0x0C0FDA3C, r0/r1 are full old/new paths.
  Its public error exit 0x0C37F632 stores positive errno and returns -1.
  unlink 0x0C37FE00 has the same errno translation.
- Native `app_lookup` loads registry slot `0x200A1DD0` through the literal at
  `0x0C4467D4`. It follows the forward link at offset 4 and compares the
  16-bit ID at offset 16. `python tests/run_native_app_registry_checks.py
  n67-3.1.190 <AP>` verifies empty, populated and updated registry cases by
  executing the exact AP lookup with modeled records. The offline Mirage
  install database contains 44 package records. Live enumeration on this
  target still needs the device-side registry snapshot.
- file_open 0x0C37C9E8 extracts flags bit12 into lookup options; type8 is
  refused at 0x0C37CA1C when set. O_NOFOLLOW=0x1000 is target evidence.
- Allocation, MPU and cache functions are those already verified for stages.
  New module mapping masks interrupts across allocate/configure/rollback of
  MPU regions, then uses the existing cache publication helper. This remains
  same-address-space RWX, not isolation or physical cache verification.

Independent code and source boundary: only the existing MC target symbol JSON
was read for errno/pthread/usleep/unlink candidate facts; no MC implementation
or loader code was imported. Candidates were checked against original AP
instructions above. Original images and reference files were not modified.

`tests/run_n67_module_checks.py <AP> dist/n67-3.1.190/p2-probe` executes the
compiled staged Core and independently compiled HelloWorld/FileManagement:
missing upload, corrupt SHA refusal, concurrent residency, directory output,
stop/file cleanup, user-data preservation and same-image redelivery pass.
Firmware VFS, scheduler, MPU/cache and GUI are modeled. Physical-device loading,
Bluetooth delivery, power-loss recovery and coherency remain unverified.
Code remains resident after disable; replacing a version requires reboot.
## 2026-12-06: owned file image cache cleanup

Exact AP SHA-256 remains `3e264bc267431ec71843cc7c2e4acd928b9280ea39ee1cd888636adcebabf82f`.
`C241C88..92` forwards source R0 through the installed image cache table +8.
Init `C4BE61E..630` installs `C267C61` in that slot. `C267C60..92` walks the LRU,
saves the next link before removal, compares source via `C241D04`, and removes
matches via `C267A30`. Chaos passes only its owned descriptor after deleting
the widget, then frees its cf5 BGRA pixels/descriptor through existing user heap bindings.
Actual Core/decoder ARM checks cover formats, pixel bytes and release order;
cache/GUI/GPU services remain modeled, not device proof.


### 2026-12-11: shared resident MPU arenas

Exact AP `C51DAE8` scans the firmware bitmap through literal `C51DB3C`
(`200E4918`), selects the first free bit 0..7, and returns 255 on exhaustion.
`C51DB40` clears only the selected bit. `C51D970` accepts region <=7,
base aligned to 32 and size >=32. Live Mirage read-only NSH inspection found
bitmap `0xff`: brightness/file_management/keyboard active while the other
three approved modules returned `load_failed`. The original ARM model's
single reserved region hid this constraint.

Module images now occupy nonoverlapping 32-byte slices in allocator-owned
arenas: 64 KiB minimum, or the full rounded size of a larger image. Each arena
uses one native MPU mapping; no heap gaps, firmware ranges or freed allocations
are mapped. Loading is serialized with an atomic guard. SHA/target checks,
materializer and per-image descriptor/callback bounds remain before publication.
An unpublished reservation rolls back on close/descriptor/MPU errors. Published
arenas and their mappings remain resident until reboot. Every new image has
cache publication and barriers; this is still shared-address-space RWX, not
isolation or hardware cache proof. Six current official Cubes need two arenas.
The integration regression reserves four firmware regions before Core, enables
all six simultaneously, tests allocation/MPU failure rollback and reactivation.

## 2026-12-13: injection reset from Core bundle Kmem exhaustion

Exact AP SHA-256 remains `3e264bc267431ec71843cc7c2e4acd928b9280ea39ee1cd888636adcebabf82f`.
The user-provided Mirage console ends the failed operation at line 10780,
`exec 0x3d08db41`, then reports `Crash happened from board_crashdump` at
10822. This alone does not locate the fault inside Stage0/Stage1/Core.
The inspected console SHA-256 was
`07114551e0fb6a211789a323aeddd810acaf4bc68163f318032a6cdb90608bda`.
Original device images, logs and firmware were only read. Debugging used the
previous session's project-local NAND/NOR copies under ignored `build/`.

Continuous debugger stepping and an assertion breakpoint on that copy showed:

- Stage0 allocation, complete Stage1 read/checksum, MPU configuration and
  cache calls succeed. Stage1's version/request checks also succeed.
- Stage1 calls `0x0C0F11F5` with R0=`0x37ECC` (229068 bytes) to hold the
  complete Core bundle. The previous model's unlimited Kmem hid this problem.
- Captured assertion PC `0x0C0E4B8A`, LR `0x0C0F0C07`, R0 points to
  `mm_heap/mm_malloc.c`, R1=`0x136` (310), R2 points to `panic`.
  Its allocation size including allocator rounding is `0x37ED0`.
  Kmem mallinfo in the saved frame: total 452064, free 279600,
  largest block 172464 bytes. Total free space does not imply a sufficiently
  large contiguous allocation.
- Exact AP `0x0C0F0C22..0C9A` has no suitable block, logs allocator statistics
  and calls the assertion entry. This firmware can panic on Kmem exhaustion;
  checking the returned pointer cannot catch that path.

`adae5eb` allocates the bundle through the already verified user-heap
`memalign(8, size)` and frees it through matching `ufree`. Only the small
Stage1 executable stays in Kmem. The data-only bundle gains no executable
mapping. Identity, file length/checksum, relocation and callback checks remain
in the original execution path.

Validation:

- The old packaged ARM stages actually request Kmem sizes 1311 and 229068;
  the new regression rejects the second request. The fixed stages request
  only their small executable from Kmem and both large buffers from user heap.
- `tests/run_n67_core_checks.py <AP> dist/n67-3.1.190/cube-intake --loader-only`
  passes 9 checks, including bundle/resident allocation-failure cleanup,
  target/corruption/truncation/MPU refusal and successful driver publication.
  Allocator failure returns are modeled; this is not hardware OOM recovery.
- `python -m unittest tests.test_n67_loader`: 8 pass.
  `tests/verify_artifacts.py n67-3.1.190 --cube-intake`: pass.
- On the isolated Mirage copy, the debugger substituted the compiled 1272-byte
  fixed Stage1 into the existing, owned 1280-byte Stage1 allocation immediately
  before its call. All subsequent bundle validation/materialization and Core
  execution used the copy's original inputs and stock firmware functions.
  Stage1 returned 0, with resident base `0x3D0C69C0`, size `0x311D4`, MPU
  region 6. Lua then completed its original receipt cleanup and control-node
  registration, displaying `已注入Chaos`. Screenshot and raw captures remain
  local in `build/n67-crash-probe/`.

This isolates and verifies the allocator fix; it is not a fresh end-to-end
import of the rebuilt installer or physical-device acceptance. One broader
Core/UI model invocation reaches an existing homepage coordinate assertion
(`tools` expected x20/y6) with the current full Cube catalog; it is outside
this loader correction and was not reported as passing. Loader-only and
artifact checks above passed. No default production backend, cache/MPU
concurrency, persistent recovery or hardware validation gate is promoted.

Delivery: the successfully built and checked installer is
`dist/n67-3.1.190/cube-intake/chaos-installer.bin`, 6241832 bytes, SHA-256
`1e5af662d2d12d0dde6a428d701fac609bed80f40965ecf997fdcc0b6702070f`.
Its report accurately records the pre-commit source as dirty, including this
fix. A post-commit catalog rebuild was then refused because other work had
modified FloatingDot and ScreenCapture submodule working trees. Those changes
were preserved; the clean-submodule gate was not bypassed and the checked
installer above was not replaced by the failed attempt. The isolated
diagnostic VM was stopped after capture; the user's original device was not
operated or updated.

## 3.1.190 application, display and detached package checks (2026-12-15)

- The application registry uses a 16-bit ID at +16. Quick applications start
  at 82. Recheck the package, current entry and context before requesting an
  operation. The selector and menu observe native LVGL8 deletion event 35.
- On the 336 × 480 target, the launcher grid, its parent and the home panes
  are borrowed on the UI task. Native draw event 22 supplies the clip. The
  background sampler accepts only the validated BGR888 buffer and two
  consecutive unobstructed home polls. Live drag uses screen coordinates.
  Fully occluded watch faces retain the last visible frame. Background and
  button filter periods are independent. Neither panel refresh nor an idle
  display implies that a new watch-face image exists.
- The battery uses a 64 × 36 inverse mask from common.res. The empty message
  image uses a 96 × 96 indexed palette in notifications.res. Both resources
  are read locally after checking index, dimensions, size and format. The
  deployment contains neither firmware image. The font wrapper has its
  descriptor at +16, record at +28 and link at +36.
- Host table offsets 208, 228 and 232 are grid, split scene and theme. The
  health view uses the v1 codec, a 24-byte header and a 16-byte extra prefix
  in the 404-byte activity file. Offsets 40, 44 and 48 hold steps, energy
  and counts. No HRV mapping was established. Unknown fields stay unchanged.
- Authorize original Cube bytes before N67 conversion. Check the staged
  digest separately. Detached signed packages use independent deployment
  banks and an exact AP match. In an isolated Mirage copy the full catalog
  and a separately staged signed package loaded after restart. Both app
  lists, the three entry points, health menu, launcher half drag, OS27
  navigation, three native layouts, notifications and controls were observed.
  Host fixtures cover health mutations. Live health writes, destructive
  actions, private unlock flows, on-watch Lua delivery, external theme hot
  swaps, hardware power and suspend/resume remain unverified on this target.
