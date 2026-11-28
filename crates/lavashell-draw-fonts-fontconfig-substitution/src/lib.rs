// SPDX-License-Identifier: GPL-3.0-only
use fontconfig::{FC_FAMILY, FontconfigError, Pattern};
use fontconfig_sys::{FcChar8, FcPattern, FcResult, FcType, FcTypeString, FcTypeVoid};
use std::ffi::{CStr, CString, c_char, c_double, c_int};

// https://gitlab.freedesktop.org/fontconfig/fontconfig/-/blob/2.18.3/fontconfig/fontconfig.h#L287-293
const VALUE_BINDING_WEAK: c_int = 0;
const VALUE_BINDING_STRONG: c_int = 1;
const VALUE_BINDING_SAME: c_int = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ValueBinding {
    Strong,
    Weak,
}

#[derive(PartialEq, Eq)]
pub struct SubstitutedFamily {
    pub name: CString,
    pub binding: ValueBinding,
}

#[repr(C)]
struct FcValue {
    kind: FcType,
    value: FcValueUnion,
}

#[repr(C)]
union FcValueUnion {
    string: *const FcChar8,
    widest: c_double,
}

unsafe extern "C" {
    fn FcPatternGetWithBinding(
        pattern: *const FcPattern,
        object: *const c_char,
        id: c_int,
        value: *mut FcValue,
        binding: *mut c_int,
    ) -> FcResult;
}

pub fn read_substituted_families(
    mut pattern: Pattern<'_>,
) -> Result<Vec<SubstitutedFamily>, FontconfigError> {
    pattern.config_substitute()?;
    pattern.default_substitute();
    (0..)
        .map_while(|index| read_family(&pattern, index).transpose())
        .collect()
}

fn read_family(
    pattern: &Pattern<'_>,
    index: c_int,
) -> Result<Option<SubstitutedFamily>, FontconfigError> {
    let mut value = FcValue {
        kind: FcTypeVoid,
        value: FcValueUnion { widest: 0.0 },
    };
    let mut binding = VALUE_BINDING_WEAK;
    // SAFETY: fontconfig 0.11.0 reads only the first value of an object and no binding, so FcPatternGetWithBinding is
    // the only way to read the others with their binding. The pattern is live for the borrow, `value` and `binding`
    // have the layout fontconfig.h gives FcValue and FcValueBinding, and an index out of range is reported in the result.
    let result = unsafe {
        FcPatternGetWithBinding(
            pattern.as_ptr(),
            FC_FAMILY.as_ptr(),
            index,
            &raw mut value,
            &raw mut binding,
        )
    };
    match result {
        fontconfig_sys::FcResultMatch => Ok(Some(SubstitutedFamily {
            name: read_string(&value)?,
            binding: read_binding(binding)?,
        })),
        fontconfig_sys::FcResultNoMatch | fontconfig_sys::FcResultNoId => Ok(None),
        fontconfig_sys::FcResultTypeMismatch => Err(FontconfigError::TypeMismatch),
        fontconfig_sys::FcResultOutOfMemory => Err(FontconfigError::OutOfMemory),
        _ => Err(FontconfigError::Failed),
    }
}

fn read_string(value: &FcValue) -> Result<CString, FontconfigError> {
    if value.kind != FcTypeString {
        return Err(FontconfigError::TypeMismatch);
    }
    // SAFETY: reading a union field is the only way to read the value fontconfig wrote, and the type FcTypeString
    // says it wrote the string member.
    let string = unsafe { value.value.string };
    // SAFETY: CStr::from_ptr is the only way to read the string fontconfig returns. A string value points at a
    // nul-terminated string the pattern owns, and it is copied before the pattern is used again.
    Ok(unsafe { CStr::from_ptr(string.cast()) }.to_owned())
}

fn read_binding(binding: c_int) -> Result<ValueBinding, FontconfigError> {
    match binding {
        VALUE_BINDING_WEAK => Ok(ValueBinding::Weak),
        VALUE_BINDING_STRONG | VALUE_BINDING_SAME => Ok(ValueBinding::Strong),
        _ => Err(FontconfigError::Failed),
    }
}
