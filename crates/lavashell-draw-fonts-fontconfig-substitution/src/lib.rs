// SPDX-License-Identifier: GPL-3.0-only
use fontconfig::{FC_FAMILY, FontconfigError, Pattern};
use fontconfig_sys::{FcChar8, FcPatternGetString};
use std::ffi::{CStr, CString, c_int};

pub fn read_substituted_families(
    mut pattern: Pattern<'_>,
) -> Result<Vec<CString>, FontconfigError> {
    pattern.config_substitute()?;
    pattern.default_substitute();
    (0..)
        .map_while(|index| read_family(&mut pattern, index).transpose())
        .collect()
}

fn read_family(
    pattern: &mut Pattern<'_>,
    index: c_int,
) -> Result<Option<CString>, FontconfigError> {
    let mut family: *mut FcChar8 = std::ptr::null_mut();
    // SAFETY: fontconfig 0.11.0 reads only the first value of an object, so FcPatternGetString is the only way to
    // read the others. The pattern is live for the borrow, and an index out of range is reported in the result.
    let result = unsafe {
        FcPatternGetString(
            pattern.as_mut_ptr(),
            FC_FAMILY.as_ptr(),
            index,
            &raw mut family,
        )
    };
    match result {
        fontconfig_sys::FcResultMatch => {
            // SAFETY: CStr::from_ptr is the only way to read the string fontconfig returns. A match points `family`
            // at a nul-terminated string the pattern owns, and it is copied before the pattern is used again.
            Ok(Some(unsafe { CStr::from_ptr(family.cast()) }.to_owned()))
        }
        fontconfig_sys::FcResultNoMatch | fontconfig_sys::FcResultNoId => Ok(None),
        fontconfig_sys::FcResultTypeMismatch => Err(FontconfigError::TypeMismatch),
        fontconfig_sys::FcResultOutOfMemory => Err(FontconfigError::OutOfMemory),
        _ => Err(FontconfigError::Failed),
    }
}
