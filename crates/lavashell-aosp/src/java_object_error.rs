// SPDX-License-Identifier: GPL-3.0-only
use crate::motion_jni::MalformedMotion;
use jni::jni_str;
use jni::objects::JObject;
use jni::strings::JNIStr;
use lavashell_aosp_host::{SystemPointerIcon, UnusableDurationScale};
use lavashell_core::units::NumberError;

pub(crate) const CONTEXT: &JNIStr = jni_str!("android/content/Context");

#[derive(Debug, thiserror::Error)]
pub enum JavaObjectError {
    #[error("an exception is pending, so JNI cannot convert the Java object")]
    PendingException,
    #[error("the Surface to convert is null")]
    NullSurface,
    #[error("cannot check whether the object to convert is a Surface")]
    SurfaceClass(#[source] jni::errors::Error),
    #[error("the object to convert is not a Surface")]
    NotASurface,
    #[error("AOSP returned no native window for the Surface")]
    SurfaceWindow,
    #[error("AOSP returned no Surface for the native window")]
    WindowSurface,
    #[error("the MotionEvent to convert is null")]
    NullMotionEvent,
    #[error("cannot check whether the object to convert is a MotionEvent")]
    MotionEventClass(#[source] jni::errors::Error),
    #[error("the object to convert is not a MotionEvent")]
    NotAMotionEvent,
    #[error("AOSP did not return a native copy of the MotionEvent")]
    MotionEventCopy,
    #[error("cannot read the action button of the MotionEvent")]
    ActionButton(#[source] jni::errors::Error),
    #[error("cannot read the flag that marks a MotionEvent as canceled")]
    CanceledFlag(#[source] jni::errors::Error),
    #[error("the MotionEvent is malformed")]
    MalformedMotion(#[from] MalformedMotion),
    #[error("cannot read the display or the display metrics used by the Context")]
    ReadDisplay(#[source] jni::errors::Error),
    #[error("cannot convert the dpi of the display into a density")]
    ConvertDensity(#[source] NumberError),
    #[error("cannot read the configuration used by the Context")]
    ReadConfiguration(#[source] jni::errors::Error),
    #[error("cannot read the animator duration scale setting or whether animators are enabled")]
    ReadAnimatorScale(#[source] jni::errors::Error),
    #[error("cannot read the cache directory of the Context")]
    ReadCacheDirectory(#[source] jni::errors::Error),
    #[error("the Context is null")]
    NullContext,
    #[error("cannot check whether the object is a Context")]
    ContextClass(#[source] jni::errors::Error),
    #[error("the object is not a Context")]
    NotAContext,
    #[error("cannot read the system pointer icon")]
    ReadPointerIcon(#[source] jni::errors::Error),
    #[error("AOSP returned no system pointer icon for {0:?}")]
    NoSystemPointerIcon(SystemPointerIcon),
    #[error(transparent)]
    ConvertAnimatorDurationScale(UnusableDurationScale),
    #[error("cannot read the clipboard service of the Context")]
    ReadClipboardService(#[source] jni::errors::Error),
    #[error("the Context offers no clipboard service")]
    NoClipboardService,
}

pub(crate) fn ensure_no_exception(env: &jni::Env<'_>) -> Result<(), JavaObjectError> {
    if env.exception_check() {
        Err(JavaObjectError::PendingException)
    } else {
        Ok(())
    }
}

pub(crate) fn ensure_context(
    env: &mut jni::Env<'_>,
    context: &JObject<'_>,
) -> Result<(), JavaObjectError> {
    ensure_no_exception(env)?;
    if context.as_raw().is_null() {
        return Err(JavaObjectError::NullContext);
    }
    if env
        .is_instance_of(context, CONTEXT)
        .map_err(JavaObjectError::ContextClass)?
    {
        Ok(())
    } else {
        Err(JavaObjectError::NotAContext)
    }
}
