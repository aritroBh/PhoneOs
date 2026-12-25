//! What this machine's processor can do, and how many threads to use on it.

use crate::types::LlmError;

/// More than this many do not make a small model faster: the memory is the limit.
const MOST_CHOSEN: usize = 8;
/// The most a caller may ask for. llama.cpp has room for 512 and ends the process above that.
const MOST: u32 = 64;
/// The threads chosen on a phone: its performance cores. Two give most of the speed of four,
/// and iOS ends an app in the background that uses too much of the processor.
const PHONE_CHOSEN: usize = 2;
/// The most used on a phone. More than four are slower, because all wait for the slowest.
const PHONE_MOST: u32 = 4;

/// The number of threads to use for `asked`, where 0 leaves the choice to the engine.
pub(crate) fn threads(asked: u32) -> Result<u32, LlmError> {
    let fast = system_number(c"hw.perflevel0.physicalcpu").and_then(|n| usize::try_from(n).ok());
    let cores = std::thread::available_parallelism().ok().map(usize::from);
    decide(asked, fast.or(cores), cfg!(target_os = "ios"))
}

/// The number of threads on a machine with `cores` cores of its fastest kind.
///
/// The work of a model is split evenly and every thread waits for the slowest at each
/// operation, hundreds of times per token. So only cores of the fastest kind are used: the
/// two performance cores of an iPhone, not its four efficiency cores.
fn decide(asked: u32, cores: Option<usize>, phone: bool) -> Result<u32, LlmError> {
    let most = if phone { PHONE_CHOSEN } else { MOST_CHOSEN };
    match asked {
        0 => Ok(u32::try_from(cores.unwrap_or(1).clamp(1, most)).unwrap_or(1)),
        n if n > MOST => Err(LlmError::Unsupported {
            reason: format!("{n} threads; at most {MOST}"),
        }),
        n if phone => Ok(n.min(PHONE_MOST)),
        n => Ok(n),
    }
}

/// Whether the processor has the 8-bit matrix product, `None` where the system does not say.
///
/// llama.cpp's instructions are chosen when it is compiled, and the library for the iPhone is
/// compiled with this one (A15 and newer). On an older phone the first use would end the
/// process, so opening a model asks first.
#[cfg(feature = "llama")]
pub(crate) fn has_matrix_product() -> Option<bool> {
    cfg!(target_vendor = "apple")
        .then(|| system_number(c"hw.optional.arm.FEAT_I8MM").is_some_and(|n| n != 0))
}

/// A number the system knows by name. `None` when it does not know the name, and on systems
/// without such names.
#[cfg(target_vendor = "apple")]
#[allow(unsafe_code)]
fn system_number(name: &std::ffi::CStr) -> Option<i32> {
    use std::ffi::{c_char, c_int, c_void};

    extern "C" {
        fn sysctlbyname(
            name: *const c_char,
            old: *mut c_void,
            old_size: *mut usize,
            new: *mut c_void,
            new_size: usize,
        ) -> c_int;
    }
    let mut number: c_int = 0;
    let mut size = std::mem::size_of::<c_int>();
    // SAFETY: `name` is a zero-ended string; `old` has room for `size` bytes, which is what
    // these values take; nothing is written to the system (`new` is null).
    let result = unsafe {
        sysctlbyname(
            name.as_ptr(),
            std::ptr::from_mut(&mut number).cast::<c_void>(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    (result == 0 && size == std::mem::size_of::<c_int>()).then_some(number)
}

#[cfg(not(target_vendor = "apple"))]
fn system_number(_name: &std::ffi::CStr) -> Option<i32> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_is_always_a_thread_and_never_too_many() {
        assert!((1..=8).contains(&threads(0).unwrap()));
        #[cfg(not(target_vendor = "apple"))]
        {
            let cores = std::thread::available_parallelism().unwrap().get();
            assert_eq!(threads(0), decide(0, Some(cores), false));
        }
        assert_eq!(threads(3), Ok(3));
        for (asked, cores, chosen) in [
            (0, None, 1),
            (0, Some(0), 1),
            (0, Some(4), 4),
            (0, Some(96), 8),
            (3, Some(1), 3),
            (64, Some(4), 64),
        ] {
            assert_eq!(decide(asked, cores, false), Ok(chosen), "{asked} {cores:?}");
        }
        for asked in [65, 513, u32::MAX] {
            for phone in [false, true] {
                let r = decide(asked, Some(4), phone);
                assert!(matches!(r, Err(LlmError::Unsupported { .. })), "{asked}");
            }
        }
    }

    #[test]
    fn a_phone_uses_its_two_performance_cores_and_never_more_than_four_threads() {
        for (asked, cores, chosen) in [
            (0, Some(2), 2),
            (0, Some(6), 2),
            (0, Some(1), 1),
            (0, None, 1),
            (1, Some(2), 1),
            (4, Some(2), 4),
            (5, Some(2), 4),
            (6, Some(6), 4),
        ] {
            assert_eq!(decide(asked, cores, true), Ok(chosen), "{asked} {cores:?}");
        }
    }
}
