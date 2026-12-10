// SPDX-License-Identifier: GPL-3.0-only
use std::ffi::{CStr, c_char, c_void};
use std::ptr::{self, NonNull};

#[cfg(target_pointer_width = "64")]
const RTLD_DEFAULT: *mut c_void = ptr::null_mut();
#[cfg(target_pointer_width = "32")]
const RTLD_DEFAULT: *mut c_void = ptr::without_provenance_mut(usize::MAX);

unsafe extern "C" {
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

/// # Safety
/// `F` must be a non-null `unsafe extern "C" fn` type whose C ABI signature matches the symbol `name`.
pub(crate) unsafe fn lookup_function<F: Copy>(name: &CStr) -> Option<F> {
    // SAFETY: Resolving API 33+ symbols through bionic's `dlsym` avoids linking them statically into an API 31
    // library, and the workspace has no safe dynamic loader wrapper. `RTLD_DEFAULT` is the platform default handle
    // and `name` is NUL-terminated.
    let address = NonNull::new(unsafe { dlsym(RTLD_DEFAULT, name.as_ptr()) })?;
    // SAFETY: The caller guarantees `F` is a non-null C function pointer matching `name`, which on this target has
    // the same pointer layout and alignment as `NonNull<c_void>`; reading the address as `F` avoids `as` casts and
    // `std::mem::transmute`.
    Some(unsafe { ptr::from_ref(&address).cast::<F>().read() })
}
