# Local NSH / PTY — n67-3.1.190

Exact AP identity is profile.toml; entries and offsets are in symbols/terminal.toml.
Native console constructor takes interactive=1; session(console,banner=1,argc,argv).
Console holds fd1/fd2 and interactive flag; native exit callback word at +0x28.
Separate task_spawn returns child PID; borrowed actions are 16-byte nodes
(next,kind,old,new), kind2 dup2 to0/1/2, kind1 close fd>2. Chain is consumed
before task activation/return. Attr20 bytes initialized by native routine,
flags4, priority100, stack32768 word at +8. UI stdio is untouched.

Open /dev/ptmx flags0x403; ioctl0x12B writes int index,0x12C value0 unlocks;
0x30A int*1 makes only master nonblocking. Slave /dev/pts/N is blocking.
Only Core worker owns descriptors; EOF triggers waitpid with EINTR retry and
master close. No forced machine-code unload or guessed timeout cleanup.

N67 native PTY ioctl0x118 returns -ENOTTY. Stock NSH C100FD8..C10102E calls
console ioctl(console,0x118,pid), waitpid(pid,status,4), then0x119 with0.
Wrap only owned console ioctl+16 and exit+0x28; atomically publish foreground PID.
Scheduler lock C0BBACD/unlock C0BB901 guard lookup C0BAB75 and kill C0BD309(pid,2).
Exact original waitpid C0BDA70..88 reads TCB+8 -> group, group+8 parent and
caller group+4 leader; adapter also checks child group+4 == foregroundPID and
child parent==ownedNSH pid, rejecting stale leases before SIGINT.
The exit wrapper clears ownership/foreground before delegating original exit.

run_terminal_firmware_checks executes exact original constructor/PTY instructions
and N67 foreground/wait guards with allocation/locks/wait modeled.
run_settings_cube_checks executes actual new worker, task actions/attrs, shell
adapter, partial IO, Ctrl-C ownership, console exit and EOF cleanup with explicit
OS leaves modeled. Physical PTY/task scheduling and long-running commands remain
unverified on device; these probes do not claim hardware acceptance.

## N67 terminal isolation

In the field dump at 04:13:37, UI task 35 asserted at posix-poll.c:308.
Pthread 843 belonged to group 35 and its trace included 0x0c4db90e in
task_spawn. The difference between the two worker entry addresses (0x6bb8)
matches terminal::worker and cube_intake::worker in the affected build.
The dump does not identify a specific invalid descriptor. Later allocation
failures belong to separate boots.

Start now creates a single 16 KiB chaos.terminal task without file actions.
That task owns the PTY and creates the 32 KiB shell in a separate group.
Other Core workers keep their original launch path. After a release build,
run python tests/run_n67_terminal_arm.py for ARM transport regression tests
with modeled system calls. Hardware verification still requires the full
installer, a fresh boot and a manual Core load. Check repeated Start, input,
exit, restart and UI response while the session is open.
