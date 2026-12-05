//! A Cube module can provide the resource values displayed by the home page.

use crate::{cube_abi::Resident, cube_runtime, io, metrics::Snapshot};
use chaos_sdk::cube::{ResourceSample, SampleResources, CPU_USAGE, DATA_STORAGE, USER_MEMORY};
use core::ptr;

struct Activation {
    owner: u32,
    resident: Resident,
    sampler: Option<SampleResources>,
}

// These slots are accessed only on the UI owner. Copies are taken before
// entering module code so no borrowed slot survives a callback.
static mut ACTIVATING: Option<Activation> = None;
static mut PROVIDER: Option<(usize, SampleResources)> = None;
static mut READING: bool = false;

pub(crate) unsafe fn activate(
    index: usize,
    owner: u32,
    resident: Resident,
    invoke: impl FnOnce() -> i32,
) -> i32 {
    if !resident.resource_sampler {
        return invoke();
    }
    ptr::addr_of_mut!(ACTIVATING).write(Some(Activation { owner, resident, sampler: None }));
    let status = invoke();
    let candidate = ptr::addr_of_mut!(ACTIVATING).replace(None);
    if status != 0 {
        return status;
    }
    let Some(sampler) = candidate.and_then(|candidate| candidate.sampler) else {
        return -22;
    };
    ptr::addr_of_mut!(PROVIDER).write(Some((index, sampler)));
    0
}

pub(crate) extern "C" fn register(owner: u32, sampler: Option<SampleResources>) -> i32 {
    if !cube_runtime::is_ui_owner() {
        return -13;
    }
    let Some(sampler) = sampler else { return -22; };
    let Some(activation) = (unsafe { (&mut *ptr::addr_of_mut!(ACTIVATING)).as_mut() }) else {
        return -13;
    };
    if activation.owner != owner || !activation.resident.contains_callback(sampler as usize) {
        return -22;
    }
    if activation.sampler.is_some() || unsafe { (*ptr::addr_of!(PROVIDER)).is_some() } {
        return -17;
    }
    activation.sampler = Some(sampler);
    0
}

pub(crate) unsafe fn remove(index: usize) {
    if (*ptr::addr_of!(PROVIDER)).is_some_and(|(slot, _)| slot == index) {
        ptr::addr_of_mut!(PROVIDER).write(None);
    }
}

pub(crate) fn snapshot() -> Snapshot {
    let mut sample = ResourceSample::UNAVAILABLE;
    if cube_runtime::is_ui_owner() {
        unsafe {
            if let Some((_, sampler)) = *ptr::addr_of!(PROVIDER) {
                ptr::addr_of_mut!(READING).write(true);
                let status = sampler(read_source, &mut sample);
                ptr::addr_of_mut!(READING).write(false);
                if status != 0 {
                    sample = ResourceSample::UNAVAILABLE;
                }
            }
        }
    }
    let capacity = |used, total| (total > 0 && used <= total).then_some((used, total));
    Snapshot {
        cpu_tenths: (0..=1000).contains(&sample.cpu_tenths).then_some(sample.cpu_tenths),
        memory_kib: capacity(sample.memory_used_kib, sample.memory_total_kib),
        storage_kib: capacity(sample.storage_used_kib, sample.storage_total_kib),
    }
}

unsafe extern "C" fn read_source(field: u32, output: *mut u8, capacity: u32) -> i32 {
    if !cube_runtime::is_ui_owner() || !*ptr::addr_of!(READING) {
        return -13;
    }
    if output.is_null() || !(1..=1024).contains(&capacity) {
        return -22;
    }
    let path: &[u8] = match field {
        CPU_USAGE => b"/proc/cpuload\0",
        USER_MEMORY => b"/proc/meminfo\0",
        DATA_STORAGE => b"/proc/fs/usage\0",
        _ => return -22,
    };
    io::chaos_fs_read(path.as_ptr(), output, capacity)
}
