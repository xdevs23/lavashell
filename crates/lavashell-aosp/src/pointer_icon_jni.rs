// SPDX-License-Identifier: GPL-3.0-only
use crate::JavaObjectError;
use crate::host_jni::static_int_of;
use crate::java_object_error::ensure_no_exception;
use jni::objects::JObject;
use jni::strings::JNIStr;
use jni::{Env, JValue, jni_sig, jni_str};
use lavashell_aosp_host::SystemPointerIcon;

const CONTEXT: &JNIStr = jni_str!("android/content/Context");
const POINTER_ICON: &JNIStr = jni_str!("android/view/PointerIcon");

pub fn pointer_icon_of<'local>(
    env: &mut Env<'local>,
    context: &JObject<'_>,
    icon: SystemPointerIcon,
) -> Result<JObject<'local>, JavaObjectError> {
    ensure_no_exception(env)?;
    if context.as_raw().is_null() {
        return Err(JavaObjectError::NullContext);
    }
    if !env
        .is_instance_of(context, CONTEXT)
        .map_err(JavaObjectError::ContextClass)?
    {
        return Err(JavaObjectError::NotAContext);
    }
    let pointer_icon =
        system_pointer_icon(env, context, icon).map_err(JavaObjectError::ReadPointerIcon)?;
    if pointer_icon.as_raw().is_null() {
        return Err(JavaObjectError::NoSystemPointerIcon(icon));
    }
    Ok(pointer_icon)
}

fn system_pointer_icon<'local>(
    env: &mut Env<'local>,
    context: &JObject<'_>,
    icon: SystemPointerIcon,
) -> jni::errors::Result<JObject<'local>> {
    let icon_type = static_int_of(env, POINTER_ICON, type_field_of(icon))?;
    env.call_static_method(
        POINTER_ICON,
        jni_str!("getSystemIcon"),
        jni_sig!("(Landroid/content/Context;I)Landroid/view/PointerIcon;"),
        &[JValue::Object(context), JValue::Int(icon_type)],
    )?
    .l()
}

fn type_field_of(icon: SystemPointerIcon) -> &'static JNIStr {
    match icon {
        SystemPointerIcon::Arrow => jni_str!("TYPE_ARROW"),
        SystemPointerIcon::Hand => jni_str!("TYPE_HAND"),
        SystemPointerIcon::Text => jni_str!("TYPE_TEXT"),
        SystemPointerIcon::HorizontalDoubleArrow => jni_str!("TYPE_HORIZONTAL_DOUBLE_ARROW"),
        SystemPointerIcon::VerticalDoubleArrow => jni_str!("TYPE_VERTICAL_DOUBLE_ARROW"),
        SystemPointerIcon::TopLeftDiagonalDoubleArrow => {
            jni_str!("TYPE_TOP_LEFT_DIAGONAL_DOUBLE_ARROW")
        }
        SystemPointerIcon::TopRightDiagonalDoubleArrow => {
            jni_str!("TYPE_TOP_RIGHT_DIAGONAL_DOUBLE_ARROW")
        }
    }
}
