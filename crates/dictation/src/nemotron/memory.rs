//! Whether iOS lets this app use enough memory for the model, since it ends an app that goes past its limit, and sets
//! that limit by the device.

use mach2::kern_return::KERN_SUCCESS;
use mach2::message::mach_msg_type_number_t;
use mach2::task::task_info;
use mach2::task_info::{TASK_VM_INFO, task_vm_info};
use mach2::traps::mach_task_self;
use mach2::vm_types::natural_t;

/// The least memory iOS has to let the app use for the model to run in it: the 1.4 GB its 8-bit encoders took at their
/// peak on an iPhone Air, as #3027 measured, where iOS counts what the Neural Engine holds for them, and room for the
/// rest of the app. *Unconfirmed*, in `docs/spec/mobile.md`.
const LEAST_LIMIT_BYTES: u64 = 2_500_000_000;

/// Whether iOS lets the app use at least [`LEAST_LIMIT_BYTES`]. It's `false` if the system doesn't say.
pub(super) fn has_room_for_the_model() -> bool {
    limit_bytes().is_some_and(|limit| limit >= LEAST_LIMIT_BYTES)
}

/// How much memory iOS lets the app use: what it uses now, by the measure iOS ends it by, and how much more it may.
/// The sum stays the same as the app's use changes, so it can be asked at any time.
fn limit_bytes() -> Option<u64> {
    let mut info = task_vm_info::default();
    let mut count = words(size_of::<task_vm_info>());
    // SAFETY: `info` is a `task_vm_info`, which is `count` words long, and the kernel writes at most `count` words of
    // it and says how many it wrote in `count`. `mach_task_self` reads a port the system sets up before `main`.
    let result = unsafe { task_info(mach_task_self(), TASK_VM_INFO, (&raw mut info).cast(), &raw mut count) };
    // The words up to `limit_bytes_remaining`, the last field read, so nothing is read past what a kernel wrote.
    let written = words(std::mem::offset_of!(task_vm_info, limit_bytes_remaining) + size_of::<u64>());
    (result == KERN_SUCCESS && count >= written).then(|| info.phys_footprint + info.limit_bytes_remaining)
}

/// How many of the kernel's words `bytes` is.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the structure is a few hundred bytes, so its count of words fits in 32 bits"
)]
const fn words(bytes: usize) -> mach_msg_type_number_t {
    (bytes / size_of::<natural_t>()) as mach_msg_type_number_t
}
