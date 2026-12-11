# Calendar / RTC — exact n67 3.1.190

AP SHA-256 as profile.toml. Date command 0x0C102540 opens /dev/rtc0 and calls
ioctl 0x0C37E1B5 with 0x1901 and a tm buffer passed to strftime. Original RTC
ioctl 0x0C0C80BC dispatches 0x1902 to driver +4 and synchronizes system time
via 0x0C4DB9AC only after success. Its file->inode->private offset is +16/+28,
independently recovered; it is not the P67 layout.
localtime_r 0x0C0F12D5 / gmtime_r 0x0C0EE72D take aligned int64_t* and tm*;
tm uses 44 bytes including zone fields +36/+40. Caller zero-initializes all.

`tests/run_calendar_firmware_checks.py` executes this target's RTC dispatch,
models mutex/driver/clock-sync leaves, and checks failure propagation.
Date/time adapter reads native localtime, changes only MM/DD or HH:MM from a
fresh realtime snapshot, and writes native gmtime output to UTC RTC.
Physical RTC, DST/timezone changes and mobile resynchronization remain untested.
