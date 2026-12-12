use super::{gyro, MotionHandler, MotionSample, PointerResult};
use crate::{
    cube_runtime,
    generated_symbols::SYMBOLS,
    platform::{self, p67_display as display},
};
use core::{ffi::c_void, mem, ptr};

struct Device {
    owner: u32,
    handler: MotionHandler,
    fd: i32,
    input: u32,
    ring: chaos_ui::floating::Ring,
    timer: *mut c_void,
    stamp: u64,
    last: u32,
    context: u32,
    gesture: u32,
    started: u32,
    x: i32,
    y: i32,
    progress: u32,
    direct: Option<(i32, i32, bool)>,
}
static mut DEVICE: Option<Device> = None;
unsafe fn physical(input: u32) -> bool {
    let next: unsafe extern "C" fn(u32) -> u32 = mem::transmute(SYMBOLS.pointer_next);
    let mut item = 0;
    for _ in 0..16 {
        item = next(item);
        if item == 0 {
            return false;
        }
        if item != input && ptr::read_volatile((item as *const u8).add(12)) == 1 {
            return true;
        }
    }
    true
}
unsafe extern "C" fn read(input: u32, data: *mut u8) {
    if data.is_null() {
        return;
    }
    ptr::write_bytes(data, 0, 20);
    let Some(dev) = (&mut *ptr::addr_of_mut!(DEVICE)).as_mut() else {
        return;
    };
    if dev.input != input || dev.owner == 0 {
        return;
    }
    let now = platform::motion_milliseconds().unwrap_or(0);
    let (x, y, down) = dev
        .direct
        .unwrap_or_else(|| gyro::point(dev.gesture, dev.x, dev.y, now.wrapping_sub(dev.started)));
    if !down {
        dev.gesture = 0;
    }
    data.cast::<i32>().write_unaligned(x);
    data.add(4).cast::<i32>().write_unaligned(y);
    // The LVGL read-data state is a byte after enc_diff, not the encoder's count.
    *data.add(18) = u8::from(down && display::power() == 2 && now.wrapping_sub(dev.last) < 160);
}
unsafe fn close_device() {
    let Some(dev) = ptr::replace(ptr::addr_of_mut!(DEVICE), None) else {
        return;
    };
    if !dev.timer.is_null() {
        platform::lv_timer_del(dev.timer);
    }
    let reset: unsafe extern "C" fn(u32, u32) = mem::transmute(SYMBOLS.pointer_reset);
    let delete: unsafe extern "C" fn(u32) = mem::transmute(SYMBOLS.pointer_delete);
    reset(dev.input, 0);
    delete(dev.input);
    crate::motion::forget_tree(dev.ring.root);
    platform::lvx_object_delete(dev.ring.root);
    if dev.fd >= 0 {
        platform::fs_close(dev.fd);
    }
}
unsafe fn open_sensor() -> i32 {
    let fd = platform::fs_open(
        b"/dev/uorb/sensor_gyro0\0".as_ptr(),
        platform::O_RDONLY | 0x40,
        0,
    );
    if fd < 0 {
        return -1;
    }
    if display::ioctl(fd, 0xa81, 20000) < 0 {
        platform::fs_close(fd);
        return -1;
    }
    fd
}
unsafe fn suspend(dev: &mut Device, now: u32) {
    let direct_down = dev.direct.take().is_some_and(|t| t.2);
    if dev.gesture != 0 || direct_down {
        dev.gesture = 0;
        let reset: unsafe extern "C" fn(u32, u32) = mem::transmute(SYMBOLS.pointer_reset);
        reset(dev.input, 0);
    }
    dev.stamp = 0;
    dev.context = 0;
    platform::lvx_object_add_flag(dev.ring.root, 1);
    let mut result = PointerResult {
        x: 0,
        y: 0,
        gesture: 0,
        progress: 0,
        ..Default::default()
    };
    (dev.handler)(
        &MotionSample {
            ms: now,
            page: 0,
            dx: 0,
            dy: 0,
            valid: 0,
            contact: 1,
            ..Default::default()
        },
        &mut result,
    );
}
unsafe extern "C" fn tick(timer: *mut c_void) {
    let Some(dev) = (&mut *ptr::addr_of_mut!(DEVICE)).as_mut() else {
        return;
    };
    if timer != dev.timer {
        return;
    }
    if dev.owner == 0 {
        close_device();
        return;
    }
    let Some(now) = platform::motion_milliseconds() else {
        return;
    };
    if display::power() != 2 {
        if dev.fd >= 0 {
            platform::fs_close(dev.fd);
            dev.fd = -1;
            suspend(dev, now);
        }
        return;
    }
    if dev.fd < 0 {
        if now.wrapping_sub(dev.last) < 1000 {
            return;
        }
        dev.last = now;
        dev.fd = open_sensor();
        if dev.fd < 0 {
            return;
        }
    }
    let rotation = platform::rotation::get();
    let page = display::page()
        ^ crate::navigation::pointer_page()
        ^ crate::cube_pages::pointer_page()
        ^ (rotation as u32);
    let hand = physical(dev.input);
    let mut dx = 0;
    let mut dy = 0;
    let mut samples = 0;
    let mut latest = [0u32; 5];
    let mut invalid =
        rotation < 0 || hand || dev.context != page || now.wrapping_sub(dev.last) > 160;
    for _ in 0..8 {
        let mut event = [0u32; 6];
        let n = platform::fs_read(dev.fd, event.as_mut_ptr().cast(), 24);
        if n <= 0 {
            break;
        }
        if n != 24 {
            invalid = true;
            break;
        }
        samples += 1;
        latest.copy_from_slice(&event[..5]);
        let stamp = ((event[1] as u64) << 32) | event[0] as u64;
        let delta = stamp.wrapping_sub(dev.stamp);
        if dev.stamp != 0 {
            if delta == 0 || delta > 160000 {
                invalid = true;
            } else {
                let ms = (delta as u32 + 500) / 1000;
                match (gyro::axis(event[3], ms), gyro::axis(event[2], ms)) {
                    (Some(x), Some(y)) => {
                        dx -= x;
                        dy += y;
                    }
                    _ => invalid = true,
                }
            }
        }
        dev.stamp = stamp;
    }
    if samples == 0 && now.wrapping_sub(dev.last) > 2000 {
        platform::fs_close(dev.fd);
        dev.fd = -1;
        dev.last = now;
        invalid = true;
    }
    if samples != 0 {
        dev.last = now;
    }
    if invalid || samples == 8 {
        suspend(dev, now);
        dev.context = page;
        return;
    }
    if samples == 0 || dev.gesture != 0 {
        return;
    }
    if rotation == 1 {
        dx = -dx;
        dy = -dy;
    }
    let mut result = PointerResult {
        x: 168,
        y: 240,
        progress: 0,
        gesture: 0,
        ..Default::default()
    };
    (dev.handler)(
        &MotionSample {
            ms: now,
            page,
            dx,
            dy,
            contact: 0,
            valid: 1,
            raw: latest,
            flipped: rotation as u32,
        },
        &mut result,
    );
    dev.x = result.x.clamp(24, 312);
    dev.y = result.y.clamp(24, 456);
    if result.reset != 0 {
        let reset: unsafe extern "C" fn(u32, u32) = mem::transmute(SYMBOLS.pointer_reset);
        reset(dev.input, 0);
    }
    dev.direct = (result.direct == 1).then_some((
        result.raw_x.clamp(0, 335),
        result.raw_y.clamp(0, 479),
        result.down == 1,
    ));
    dev.gesture = if result.gesture <= 5 {
        result.gesture
    } else {
        0
    };
    dev.started = now;
    platform::lv_obj_clear_flag(dev.ring.root, 1);
    platform::lvx_object_align(dev.ring.root, 1, dev.x - 24, dev.y - 24);
    let progress = result.progress.min(100);
    if progress / 6 != dev.progress / 6 {
        dev.ring.draw(&crate::components::backend(), 48, progress);
        dev.progress = progress;
    }
}
pub extern "C" fn motion(owner: u32, h: Option<MotionHandler>) -> i32 {
    unsafe {
        if !cube_runtime::service_owner(owner) {
            return -13;
        }
        if let Some(dev) = (&mut *ptr::addr_of_mut!(DEVICE)).as_mut() {
            if dev.owner != 0 && dev.owner != owner {
                return -16;
            }
            if let Some(f) = h {
                if !cube_runtime::valid_handler(owner, f as usize) {
                    return -13;
                }
                dev.owner = owner;
                dev.handler = f;
                dev.context = 0;
            } else {
                // Defer deletion if a pointer dispatch itself toggled the switch.
                dev.owner = 0;
                dev.gesture = 0;
                dev.direct = None;
                platform::lvx_object_add_flag(dev.ring.root, 1);
            }
            return 0;
        }
        let Some(handler) = h else {
            return 0;
        };
        if !cube_runtime::valid_handler(owner, handler as usize) {
            return -13;
        }
        let fd = open_sensor();
        if fd < 0 {
            return -19;
        }
        let Some(ring) = chaos_ui::floating::Ring::create(
            &crate::components::backend(),
            display::layer(),
            48,
            false,
        ) else {
            platform::fs_close(fd);
            return -12;
        };
        platform::lvx_object_add_flag(ring.root, 1);
        let create: unsafe extern "C" fn() -> u32 = mem::transmute(SYMBOLS.pointer_create);
        let input = create();
        if input == 0 {
            crate::motion::forget_tree(ring.root);
            platform::lvx_object_delete(ring.root);
            platform::fs_close(fd);
            return -12;
        }
        let kind: unsafe extern "C" fn(u32, u32) = mem::transmute(SYMBOLS.pointer_type);
        let reader: unsafe extern "C" fn(u32, unsafe extern "C" fn(u32, *mut u8)) =
            mem::transmute(SYMBOLS.pointer_reader);
        kind(input, 1);
        reader(input, read);
        let timer = platform::lv_timer_create(tick, 20, ptr::null_mut());
        DEVICE = Some(Device {
            owner,
            handler,
            fd,
            ring,
            input,
            timer,
            stamp: 0,
            last: 0,
            context: 0,
            gesture: 0,
            started: 0,
            x: 168,
            y: 240,
            progress: 0,
            direct: None,
        });
        if timer.is_null() {
            close_device();
            return -12;
        }
        0
    }
}
