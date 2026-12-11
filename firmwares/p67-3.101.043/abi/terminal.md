# Local NSH / PTY — p67-3.101.043

Exact AP identity is profile.toml; entries and offsets are in symbols/terminal.toml.
Native console constructor takes interactive=1; session(console,banner=1,argc,argv).
Console holds fd1/fd2 and interactive flag; native exit callback word at +0x2C.
Separate task_spawn returns child PID; borrowed actions are 16-byte nodes
(next,kind,old,new), kind2 dup2 to0/1/2, kind1 close fd>2. Chain is consumed
before task activation/return. Attr20 bytes initialized by native routine,
flags4, priority100, stack32768 word at +12. UI stdio is untouched.

Open /dev/ptmx flags0x403; ioctl0x12B writes int index,0x12C value0 unlocks;
0x30A int*1 makes only master nonblocking. Slave /dev/pts/N is blocking.
Only Core worker owns descriptors; EOF triggers waitpid with EINTR retry and
master close. No forced machine-code unload or guessed timeout cleanup.

P67 uses native PTY foreground signaling for Ctrl-C byte3.

run_terminal_firmware_checks executes exact original constructor/PTY instructions
and N67 foreground/wait guards with allocation/locks/wait modeled.
run_settings_cube_checks executes actual new worker, task actions/attrs, shell
adapter, partial IO, Ctrl-C ownership, console exit and EOF cleanup with explicit
OS leaves modeled. Physical PTY/task scheduling and long-running commands remain
unverified on device; these probes do not claim hardware acceptance.

Terminal output20px: exact initialization C4C1434..1448/literal C4C1524 initializes style0x2010CEC8, then factory(id1,size20,0), followed by set_text_font(style,font). run_terminal_firmware_checks executes these original instructions; the style address is not inferred from neighbors.
