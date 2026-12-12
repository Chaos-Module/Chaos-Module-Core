# Calendar / RTC — exact p67 3.101.043

AP SHA-256 as profile.toml. Independently disassembled the date command and
RTC ioctl at 0x0C1AE8C8: 0x1902 calls device settime then 0x0C201DAC only on
nonnegative status. libc ioctl is 0x0C1D01A5 (fd, request, pointer word).
localtime_r 0x0C1F49AD / gmtime_r 0x0C1F4A71 use aligned 64-bit time_t input,
44-byte tm (11 words; second/minute/hour/day/month0/year1900 first six).
RTC expects UTC. Calendar adapter reads local fields, changes only the requested
pair relative to the fresh realtime epoch, converts UTC with gmtime_r, then
issues RTC ioctl. Current supported device timezone behavior is the firmware's
local timezone; no hard-coded +8 conversion is used for writes.

`tests/run_calendar_firmware_checks.py` executes the original RTC dispatcher;
driver, mutex and clock sync leaves are modeled. `tests/calendar.rs` checks
leap dates, preservation and invalid/open-failure behavior. Physical RTC,
timezone changes/DST and phone resynchronization remain device tests.
