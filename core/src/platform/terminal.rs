//! Exact-target native NSH session behind a PTY. Called only by Core worker.
use crate::{generated_symbols::SYMBOLS, platform};
#[cfg(chaos_lvgl8)]
use core::sync::atomic::{AtomicI32, AtomicUsize, Ordering};
use core::{ffi::c_void, ptr};
#[cfg(chaos_lvgl8)]
static FOREGROUND: AtomicI32 = AtomicI32::new(-1);
#[cfg(chaos_lvgl8)]
static CONSOLE: AtomicUsize = AtomicUsize::new(0);
#[cfg(chaos_lvgl8)]
static ORIGINAL_IOCTL: AtomicUsize = AtomicUsize::new(0);
#[cfg(chaos_lvgl8)]
static ORIGINAL_EXIT: AtomicUsize = AtomicUsize::new(0);

type Entry = extern "C" fn(i32, *mut *mut u8) -> i32;
#[repr(C, align(4))]
struct Attr([u8; 28]);
#[repr(C)]
struct FileAction {
    next: *const FileAction,
    kind: u32,
    old: i32,
    new: i32,
}
#[cfg(target_pointer_width = "32")]
const _: () = {
    assert!(core::mem::size_of::<FileAction>() == 16);
};
#[cfg(chaos_lvgl8)]
unsafe extern "C" fn console_ioctl(console: *mut u8, request: u32, arg: usize) -> i32 {
    if CONSOLE.load(Ordering::Acquire) == console as usize {
        if request == 0x118 {
            if arg == 0 || arg > i32::MAX as usize {
                return -22;
            }
            FOREGROUND.store(arg as i32, Ordering::Release);
            return 0;
        }
        if request == 0x119 {
            FOREGROUND.store(-1, Ordering::Release);
            return 0;
        }
    }
    let call: unsafe extern "C" fn(*mut u8, u32, usize) -> i32 =
        core::mem::transmute(ORIGINAL_IOCTL.load(Ordering::Acquire));
    call(console, request, arg)
}
#[cfg(chaos_lvgl8)]
unsafe extern "C" fn console_exit(console: *mut u8, status: i32) {
    let call: unsafe extern "C" fn(*mut u8, i32) =
        core::mem::transmute(ORIGINAL_EXIT.load(Ordering::Acquire));
    FOREGROUND.store(-1, Ordering::Release);
    CONSOLE.store(0, Ordering::Release);
    call(console, status);
}

extern "C" fn shell(argc: i32, argv: *mut *mut u8) -> i32 {
    let new: unsafe extern "C" fn(u32) -> *mut u8 =
        unsafe { core::mem::transmute(SYMBOLS.terminal_console_new) };
    let run: unsafe extern "C" fn(*mut u8, u32, i32, *mut *mut u8) -> i32 =
        unsafe { core::mem::transmute(SYMBOLS.terminal_session) };
    unsafe {
        let console = new(1);
        if console.is_null() {
            return -12;
        }
        #[cfg(chaos_lvgl8)]
        {
            // Adapt this owned console only. Stock NSH publishes/revokes its
            // foreground child through these callbacks around native waitpid.
            ORIGINAL_IOCTL.store(
                console.add(16).cast::<u32>().read() as usize,
                Ordering::Release,
            );
            ORIGINAL_EXIT.store(
                console
                    .add(SYMBOLS.terminal_exit_offset)
                    .cast::<u32>()
                    .read() as usize,
                Ordering::Release,
            );
            FOREGROUND.store(-1, Ordering::Release);
            CONSOLE.store(console as usize, Ordering::Release);
            console
                .add(16)
                .cast::<u32>()
                .write(console_ioctl as *const () as u32 | 1);
            console
                .add(SYMBOLS.terminal_exit_offset)
                .cast::<u32>()
                .write(console_exit as *const () as u32 | 1);
        }
        let result = run(console, 1, argc, argv);
        let exit: unsafe extern "C" fn(*mut u8, i32) = core::mem::transmute(
            console
                .add(SYMBOLS.terminal_exit_offset)
                .cast::<u32>()
                .read() as usize,
        );
        exit(console, result);
        result
    }
}
// N67's normal Core worker is a pthread in miwear's task group. Open
// neither PTY endpoint there. Start a separate NuttX task with no file
// actions, then create/redirect the child shell from that task only.
#[cfg(chaos_lvgl8)]
pub(crate) unsafe fn spawn_worker(entry: Entry) -> i32 {
    spawn_task(b"chaos.terminal\0", entry, 16384, ptr::null())
}

unsafe fn spawn_task(
    name: &'static [u8],
    entry: Entry,
    stack: u32,
    actions: *const *const FileAction,
) -> i32 {
    let init: unsafe extern "C" fn(*mut Attr) -> i32 =
        core::mem::transmute(SYMBOLS.terminal_attr_init);
    let call: unsafe extern "C" fn(
        *const u8,
        Entry,
        *const *const FileAction,
        *const Attr,
        *const c_void,
        *const c_void,
    ) -> i32 = core::mem::transmute(SYMBOLS.terminal_task_spawn);
    let mut attr = Attr([0; 28]);
    if init(&mut attr) != 0 {
        return -5;
    }
    attr.0[0] = 4;
    // P67 v4 widened sched_priority to a word at +4. The older tasks
    // use a byte at +1 and consume only the prefix of this buffer.
    if cfg!(chaos_p67_v4) {
        attr.0[4..8].copy_from_slice(&100u32.to_le_bytes());
    } else {
        attr.0[1] = 100;
    }
    let offset = SYMBOLS.terminal_stack_offset;
    attr.0[offset..offset + 4].copy_from_slice(&stack.to_le_bytes());
    call(name.as_ptr(), entry, actions, &attr, ptr::null(), ptr::null())
}

unsafe fn spawn(slave: i32, master: i32) -> i32 {
    let mut actions: [FileAction; 5] = core::array::from_fn(|_| FileAction {
        next: ptr::null(),
        kind: 2,
        old: slave,
        new: 0,
    });
    for i in 0..3 {
        actions[i].new = i as i32;
    }
    let mut count = 3;
    for fd in [master, slave] {
        if fd > 2 {
            actions[count] = FileAction {
                next: ptr::null(),
                kind: 1,
                old: fd,
                new: 0,
            };
            count += 1;
        }
    }
    for i in 0..count - 1 {
        actions[i].next = &actions[i + 1];
    }
    // Both exact task_spawn entries consume the borrowed action chain before
    // activation/return. No allocator or task-shared stdio mutation is used.
    let head = &actions[0] as *const FileAction;
    spawn_task(b"chaos.nsh\0", shell, 32768, &head)
}
unsafe fn ioctl(fd: i32, request: u32, arg: usize) -> i32 {
    let f: unsafe extern "C" fn(i32, u32, usize) -> i32 = core::mem::transmute(SYMBOLS.nuttx_ioctl);
    f(fd, request, arg)
}
fn error(result: i32) -> i32 {
    if result >= 0 {
        return result;
    }
    if result != -1 {
        return result;
    }
    let get: unsafe extern "C" fn() -> *const i32 =
        unsafe { core::mem::transmute(SYMBOLS.nuttx_errno_location) };
    -unsafe { get().read() }.abs()
}
pub struct Session {
    master: i32,
    pid: i32,
}
impl Session {
    pub fn open() -> Result<Self, i32> {
        unsafe {
            let master = platform::fs_open(b"/dev/ptmx\0".as_ptr(), 0x403, 0);
            if master < 0 {
                return Err(error(master));
            }
            let mut number = -1i32;
            let mut nonblock = 1i32;
            if ioctl(master, 0x12b, &mut number as *mut i32 as usize) < 0
                || !(0..=255).contains(&number)
                || ioctl(master, 0x12c, 0) < 0
                || ioctl(master, 0x30a, &mut nonblock as *mut i32 as usize) < 0
            {
                platform::fs_close(master);
                return Err(-5);
            }
            let mut path = [0u8; 16];
            path[..9].copy_from_slice(b"/dev/pts/");
            let mut digits = [0u8; 3];
            let mut length = 0;
            let mut n = number as u32;
            loop {
                digits[length] = b'0' + (n % 10) as u8;
                length += 1;
                n /= 10;
                if n == 0 {
                    break;
                }
            }
            for i in 0..length {
                path[9 + i] = digits[length - 1 - i];
            }
            let slave = platform::fs_open(path.as_ptr(), 0x403, 0);
            if slave < 0 {
                let cause = error(slave);
                platform::fs_close(master);
                return Err(cause);
            }
            let pid = spawn(slave, master);
            platform::fs_close(slave);
            if pid <= 0 {
                platform::fs_close(master);
                return Err(if pid == 0 { -5 } else { pid });
            }
            Ok(Self { master, pid })
        }
    }
    pub fn write(&self, bytes: &[u8]) -> i32 {
        unsafe {
            error(platform::fs_write(
                self.master,
                bytes.as_ptr().cast(),
                bytes.len() as u32,
            ))
        }
    }
    pub fn read(&self, bytes: &mut [u8]) -> i32 {
        unsafe {
            error(platform::fs_read(
                self.master,
                bytes.as_mut_ptr().cast(),
                bytes.len() as u32,
            ))
        }
    }
    pub fn interrupt(&self) -> i32 {
        #[cfg(not(chaos_lvgl8))]
        {
            self.write(&[3])
        }
        #[cfg(chaos_lvgl8)]
        unsafe {
            let lock: unsafe extern "C" fn() = core::mem::transmute(SYMBOLS.terminal_sched_lock);
            let unlock: unsafe extern "C" fn() =
                core::mem::transmute(SYMBOLS.terminal_sched_unlock);
            let kill: unsafe extern "C" fn(i32, i32) -> i32 =
                core::mem::transmute(SYMBOLS.terminal_kill);
            // Keep the exact foreground lease stable through signal delivery;
            // the child cannot release its PID and let another task reuse it.
            lock();
            let pid = FOREGROUND.load(Ordering::Acquire);
            let lookup: unsafe extern "C" fn(i32) -> *const u8 =
                core::mem::transmute(SYMBOLS.terminal_task_lookup);
            let result = if pid > 0 && pid != self.pid {
                let task = lookup(pid);
                let group = if task.is_null() {
                    ptr::null()
                } else {
                    task.add(8).cast::<*const u8>().read()
                };
                // Exact waitpid uses group+8 as parent PID, group+4 as leader.
                // Reject an expired lease whose numeric PID has been reused.
                if !group.is_null()
                    && group.add(4).cast::<i32>().read() == pid
                    && group.add(8).cast::<i32>().read() == self.pid
                {
                    error(kill(pid, 2))
                } else {
                    -3
                }
            } else {
                0
            };
            unlock();
            result
        }
    }
    /// Only after master EOF: wait/reap may block this worker until task exit,
    /// never the UI. Console/native task owns child memory until that point.
    pub fn reap(self) -> i32 {
        unsafe {
            let wait: unsafe extern "C" fn(i32, *mut i32, u32) -> i32 =
                core::mem::transmute(SYMBOLS.terminal_waitpid);
            let mut result = 0;
            let mut pid = wait(self.pid, &mut result, 0);
            while pid < 0 && error(pid) == -4 {
                pid = wait(self.pid, &mut result, 0);
            }
            platform::fs_close(self.master);
            if pid == self.pid {
                0
            } else {
                -5
            }
        }
    }
}
pub fn intercept_interrupt() -> bool {
    cfg!(chaos_lvgl8)
}
