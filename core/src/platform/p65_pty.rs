//! Local stream allocated by the P65 Bluetooth service. The PTY minor is
//! independent of the RFCOMM port. Only the system's 32 slave paths are valid.
pub(super) fn valid_path(name: &[u8]) -> bool {
    let Some(end) = name.iter().position(|&b| b == 0) else {
        return false;
    };
    matches!(
        name[..end].strip_prefix(b"/dev/pts/"),
        Some([b'0'..=b'9'] | [b'1'..=b'2', b'0'..=b'9'] | [b'3', b'0'..=b'1'])
    )
}

pub(super) unsafe fn configure(
    fd: i32,
    ioctl: unsafe extern "C" fn(i32, u32, usize) -> i32,
) -> bool {
    // 0x0C4D8264 reads iflag, oflag and lflag into termios +0,4,12.
    // Set a binary stream. Echo, CR/LF conversion and control handling
    // would change Cube bytes. No termios state is shared with the console.
    let mut attrs = [0u32; 8];
    if ioctl(fd, 0x101, attrs.as_mut_ptr() as usize) != 0 {
        return false;
    }
    attrs[0] = 0;
    attrs[1] = 0;
    attrs[3] = 0;
    ioctl(fd, 0x102, attrs.as_mut_ptr() as usize) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_allocatable_slave_names() {
        for minor in 0..32 {
            assert!(valid_path(format!("/dev/pts/{minor}\0").as_bytes()));
        }
        for path in [
            "/dev/pts/32\0",
            "/dev/pts/09\0",
            "/dev/pts/\0",
            "/dev/pts/3",
            "/dev/ptmx\0",
            "/dev/pts/2/../1\0",
            "/dev/pts/-1\0",
            "/dev/ttySPP0\0",
        ] {
            assert!(!valid_path(path.as_bytes()));
        }
    }

    #[test]
    fn binary_stream_and_termios_failures() {
        unsafe extern "C" fn control(fd: i32, request: u32, arg: usize) -> i32 {
            let fields = &mut *(arg as *mut [u32; 8]);
            match request {
                0x101 => {
                    fields[..4].copy_from_slice(&[4, 2, 7, 8]);
                    if fd == 1 {
                        -1
                    } else {
                        0
                    }
                }
                0x102 if fd != 1 && fields[..4] == [0, 0, 7, 0] => {
                    if fd == 2 {
                        -1
                    } else {
                        0
                    }
                }
                _ => -22,
            }
        }
        unsafe {
            assert!(!configure(1, control));
            assert!(!configure(2, control));
            assert!(configure(3, control));
        }
    }
}
