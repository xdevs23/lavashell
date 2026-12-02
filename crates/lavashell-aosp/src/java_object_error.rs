// SPDX-License-Identifier: GPL-3.0-only
#[cfg(target_os = "android")]
use crate::animator_scale::UnusableDurationScale;
#[cfg(target_os = "android")]
use crate::motion_jni::MalformedMotion;
use lavashell_core::units::NumberError;

#[derive(Debug, thiserror::Error)]
pub enum JavaObjectError {
    #[cfg(target_os = "android")]
    #[error("an exception is pending, so JNI cannot convert the Java object")]
    PendingException,
    #[cfg(target_os = "android")]
    #[error("the Surface to convert is null")]
    NullSurface,
    #[cfg(target_os = "android")]
    #[error("cannot check whether the object to convert is a Surface")]
    SurfaceClass(#[source] jni::errors::Error),
    #[cfg(target_os = "android")]
    #[error("the object to convert is not a Surface")]
    NotASurface,
    #[cfg(target_os = "android")]
    #[error("AOSP returned no native window for the Surface")]
    SurfaceWindow,
    #[cfg(target_os = "android")]
    #[error("AOSP returned no Surface for the native window")]
    WindowSurface,
    #[cfg(target_os = "android")]
    #[error("the MotionEvent to convert is null")]
    NullMotionEvent,
    #[cfg(target_os = "android")]
    #[error("cannot check whether the object to convert is a MotionEvent")]
    MotionEventClass(#[source] jni::errors::Error),
    #[cfg(target_os = "android")]
    #[error("the object to convert is not a MotionEvent")]
    NotAMotionEvent,
    #[cfg(target_os = "android")]
    #[error("AOSP did not return a native copy of the MotionEvent")]
    MotionEventCopy,
    #[cfg(target_os = "android")]
    #[error("cannot read the action button of the MotionEvent")]
    ActionButton(#[source] jni::errors::Error),
    #[cfg(target_os = "android")]
    #[error("cannot read the flag that marks a MotionEvent as canceled")]
    CanceledFlag(#[source] jni::errors::Error),
    #[cfg(target_os = "android")]
    #[error("the MotionEvent is malformed")]
    MalformedMotion(#[from] MalformedMotion),
    #[cfg(target_os = "android")]
    #[error("cannot read the display or the display metrics used by the Context")]
    ReadDisplay(#[source] jni::errors::Error),
    #[error("cannot convert the dpi of the display into a density")]
    ConvertDensity(#[source] NumberError),
    #[cfg(target_os = "android")]
    #[error("cannot read the configuration used by the Context")]
    ReadConfiguration(#[source] jni::errors::Error),
    #[cfg(target_os = "android")]
    #[error("cannot read the animator duration scale setting or whether animators are enabled")]
    ReadAnimatorScale(#[source] jni::errors::Error),
    #[cfg(target_os = "android")]
    #[error("cannot read the cache directory of the Context")]
    ReadCacheDirectory(#[source] jni::errors::Error),
    #[cfg(target_os = "android")]
    #[error(transparent)]
    ConvertAnimatorDurationScale(UnusableDurationScale),
}

#[cfg(target_os = "android")]
pub(crate) fn ensure_no_exception(env: &jni::Env<'_>) -> Result<(), JavaObjectError> {
    if env.exception_check() {
        Err(JavaObjectError::PendingException)
    } else {
        Ok(())
    }
}
