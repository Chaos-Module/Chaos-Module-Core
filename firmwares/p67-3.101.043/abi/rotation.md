# Native display rotation — p67 3.101.043

Exact AP identity is profile.toml. Display Lua property table references
set_rotation handler 0x0CAA75B1, which uses thunk 0x0CAC0D69 pointing to
0x1C03046D. RAM code is mapped from AP +0x4D440 as already verified by keyboard
scroll ABI. Native set stores rotation bits1..2 at display+0x2F4 and calls
0x1C02F3E4; getter is 0x1C030495, default getter 0x1C02F869.
SDK accepts only 0 and 180, preserving native display/input transformation.
No object-level rotation or flash modification. Disable restores captured
native direction; no persistent rotation config is introduced.

`tests/run_rotation_firmware_checks.py` executes native 0/180 setter and checks
flags; refresh is a model. Physical display orientation and touch must be tested.
