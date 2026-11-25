// SPDX-License-Identifier: GPL-3.0-only
#[cfg(target_os = "android")]
use crate::motion_jni::MalformedMotion;
use crate::platform::ndk::media_error::MediaError;
use crate::platform::{PropertiesError, ReleaseError};
#[cfg(target_os = "android")]
use lavashell_core::animation::PlaybackRateError;
use lavashell_core::prelude::StreamId;
use lavashell_core::units::NumberError;
use lavashell_error_chain::message_chain;
use lavashell_renderer::{FenceCopyError, MultipleFailures};
use lavashell_renderer_vulkan::Error as RendererError;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(
        "the native window reports {width} × {height} pixels, which is a failure status of AOSP"
    )]
    WindowSize { width: i32, height: i32 },
    #[error("cannot create the image reader of a stream")]
    CreateReader(#[source] MediaError),
    #[error("cannot listen for the buffers that the producer of a stream frees")]
    ListenForRemovals(#[source] MediaError),
    #[error("cannot listen for the frames of a stream")]
    ListenForFrames(#[source] MediaError),
    #[error("cannot get the native window of the image reader of a stream")]
    ReaderWindow(#[source] MediaError),
    #[error("cannot acquire a frame of a stream")]
    AcquireFrame(#[source] MediaError),
    #[error("cannot read the hardware buffer of a frame of a stream")]
    FrameBuffer(#[source] MediaError),
    #[error("cannot read the id of the hardware buffer of a frame of a stream")]
    BufferId(#[source] std::io::Error),
    #[error("cannot read the id of a buffer that the producer of a stream freed")]
    RemovedBufferId(#[source] std::io::Error),
    #[error("cannot read the crop of a frame of a stream")]
    FrameCrop(#[source] MediaError),
    #[error("a length of the crop of a frame of a stream is negative")]
    CropLength(#[source] std::num::TryFromIntError),
    #[error("cannot check whether the producer of a stream has written a frame")]
    PollAcquireFence(#[source] rustix::io::Errno),
    #[error("the Vulkan device cannot import the frames of streams")]
    Importer(#[source] RendererError),
    #[error("cannot read how the Vulkan device samples the buffer of a frame of a stream")]
    BufferProperties(#[source] PropertiesError),
    #[error("cannot import the buffer of a frame of a stream")]
    ImportBuffer(#[source] RendererError),
    #[error("cannot wrap the import of a frame of a stream for Skia")]
    WrapImport(#[source] RendererError),
    #[error("cannot hand the frames of streams back to their producers")]
    HandBack(#[source] ReleaseError),
    #[error(transparent)]
    CopyReleaseFence(#[from] FenceCopyError),
    #[error("cannot submit the completion of the GPU work that reads the frames of streams")]
    SubmitCompletion(#[source] RendererError),
    #[error("cannot read the completion of the GPU work that reads the frames of streams")]
    CompletionStatus(#[source] RendererError),
    #[error("cannot destroy the imports of frames that the GPU has finished with")]
    RetireImports(#[source] RendererError),
    #[error("no stream with the id {0:?} is attached to the renderer")]
    FindStream(StreamId),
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
    #[error("the animator duration scale {scale} gives no animation speed")]
    ConvertAnimatorDurationScale {
        scale: f32,
        #[source]
        source: PlaybackRateError,
    },
    #[error("{}", in_order(.0))]
    Several(Vec<Error>),
}

impl MultipleFailures for Error {
    fn several(failures: Vec<Self>) -> Self {
        Self::Several(failures)
    }

    fn into_failures(self) -> Vec<Self> {
        match self {
            Self::Several(failures) => failures,
            failure => vec![failure],
        }
    }
}

#[cfg(target_os = "android")]
pub(crate) fn ensure_no_exception(env: &jni::Env<'_>) -> Result<(), Error> {
    if env.exception_check() {
        Err(Error::PendingException)
    } else {
        Ok(())
    }
}

fn in_order(failures: &[Error]) -> String {
    let chains: Vec<_> = failures.iter().map(message_chain).collect();
    chains.join("; after that, ")
}
