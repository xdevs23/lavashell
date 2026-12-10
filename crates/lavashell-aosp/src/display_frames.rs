// SPDX-License-Identifier: GPL-3.0-only
use lavashell_aosp_host::{
    DisplayFrameRequests, DisplayFramesError, NextFrameCallback, RequestedDisplayFrames,
    display_frame_requests,
};
use lavashell_core::surface::SurfaceId;
use lavashell_platform::DisplayFrameTiming;
use ndk::looper::{FdEvent, LooperError, Poll, ThreadLooper};
use rustix::event::{EventfdFlags, eventfd};
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::ffi::{CStr, c_char, c_void};
use std::os::fd::{AsFd, OwnedFd};
use std::panic::{self, AssertUnwindSafe};
use std::ptr::{self, NonNull};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

pub(crate) struct DisplayFrames {
    stop: Arc<OwnedFd>,
    requests: DisplayFrameRequests,
    thread: Option<JoinHandle<()>>,
}

const STOP_REQUESTED: i32 = 0;
const FRAME_REQUESTED: i32 = 1;

#[cfg(target_pointer_width = "64")]
const RTLD_DEFAULT: *mut c_void = ptr::null_mut();
#[cfg(target_pointer_width = "32")]
const RTLD_DEFAULT: *mut c_void = ptr::without_provenance_mut(usize::MAX);

type PostVsyncCallback = unsafe extern "C" fn(
    *mut ndk_sys::AChoreographer,
    ndk_sys::AChoreographer_vsyncCallback,
    *mut c_void,
);
type GetFrameTimeNanos =
    unsafe extern "C" fn(*const ndk_sys::AChoreographerFrameCallbackData) -> i64;
type GetFrameTimelinesLength =
    unsafe extern "C" fn(*const ndk_sys::AChoreographerFrameCallbackData) -> usize;
type GetPreferredFrameTimelineIndex =
    unsafe extern "C" fn(*const ndk_sys::AChoreographerFrameCallbackData) -> usize;
type GetExpectedPresentationTimeNanos =
    unsafe extern "C" fn(*const ndk_sys::AChoreographerFrameCallbackData, usize) -> i64;

unsafe extern "C" {
    fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
}

/// # Safety
/// `F` must be a non-null `unsafe extern "C" fn` type whose C ABI signature matches the symbol `name`.
unsafe fn lookup_function<F: Copy>(name: &CStr) -> Option<F> {
    // SAFETY: Resolving API 33+ symbols through bionic's `dlsym` avoids linking them statically into an API 31
    // library, and the workspace has no safe dynamic loader wrapper. `RTLD_DEFAULT` is the platform default handle
    // and `name` is NUL-terminated.
    let address = NonNull::new(unsafe { dlsym(RTLD_DEFAULT, name.as_ptr()) })?;
    // SAFETY: The caller guarantees `F` is a non-null C function pointer matching `name`, which on this target has
    // the same pointer layout and alignment as `NonNull<c_void>`; reading the address as `F` avoids `as` casts and
    // `std::mem::transmute`.
    Some(unsafe { ptr::from_ref(&address).cast::<F>().read() })
}

#[derive(Clone, Copy)]
struct VsyncApi {
    post_vsync_callback: PostVsyncCallback,
    get_frame_time_nanos: GetFrameTimeNanos,
    get_frame_timelines_length: GetFrameTimelinesLength,
    get_preferred_frame_timeline_index: GetPreferredFrameTimelineIndex,
    get_expected_presentation_time_nanos: GetExpectedPresentationTimeNanos,
}

impl VsyncApi {
    fn load() -> Option<Self> {
        // SAFETY: `AChoreographer_postVsyncCallback` is an NDK API 33 C function matching `PostVsyncCallback`.
        let post_vsync_callback = unsafe { lookup_function(c"AChoreographer_postVsyncCallback") }?;
        // SAFETY: `AChoreographerFrameCallbackData_getFrameTimeNanos` is an NDK API 33 C function matching
        // `GetFrameTimeNanos`.
        let get_frame_time_nanos =
            unsafe { lookup_function(c"AChoreographerFrameCallbackData_getFrameTimeNanos") }?;
        // SAFETY: `AChoreographerFrameCallbackData_getFrameTimelinesLength` is an NDK API 33 C function matching
        // `GetFrameTimelinesLength`.
        let get_frame_timelines_length =
            unsafe { lookup_function(c"AChoreographerFrameCallbackData_getFrameTimelinesLength") }?;
        // SAFETY: `AChoreographerFrameCallbackData_getPreferredFrameTimelineIndex` is an NDK API 33 C function
        // matching `GetPreferredFrameTimelineIndex`.
        let get_preferred_frame_timeline_index = unsafe {
            lookup_function(c"AChoreographerFrameCallbackData_getPreferredFrameTimelineIndex")
        }?;
        // SAFETY: `AChoreographerFrameCallbackData_getFrameTimelineExpectedPresentationTimeNanos` is an NDK API 33 C
        // function matching `GetExpectedPresentationTimeNanos`.
        let get_expected_presentation_time_nanos = unsafe {
            lookup_function(
                c"AChoreographerFrameCallbackData_getFrameTimelineExpectedPresentationTimeNanos",
            )
        }?;
        Some(Self {
            post_vsync_callback,
            get_frame_time_nanos,
            get_frame_timelines_length,
            get_preferred_frame_timeline_index,
            get_expected_presentation_time_nanos,
        })
    }

    fn read_timing(
        self,
        callback_data: NonNull<ndk_sys::AChoreographerFrameCallbackData>,
    ) -> Option<DisplayFrameTiming> {
        let data = callback_data.as_ptr();
        // SAFETY: The Choreographer invokes `deliver_next_vsync` with a live `callback_data` pointer valid for the
        // duration of the callback, and `get_frame_time_nanos` is the resolved NDK C function.
        let frame_time = positive_nanos(unsafe { (self.get_frame_time_nanos)(data) })?;
        // SAFETY: `data` is valid for the duration of the Choreographer callback, and `get_frame_timelines_length`
        // is the resolved NDK C function.
        let length = unsafe { (self.get_frame_timelines_length)(data) };
        // SAFETY: `data` is valid for the duration of the Choreographer callback, and
        // `get_preferred_frame_timeline_index` is the resolved NDK C function.
        let preferred = unsafe { (self.get_preferred_frame_timeline_index)(data) };
        let expected_presentation = (preferred < length).then(|| {
            // SAFETY: `data` is valid for the duration of the Choreographer callback, `preferred` is in bounds of
            // `length`, and `get_expected_presentation_time_nanos` is the resolved NDK C function.
            unsafe { (self.get_expected_presentation_time_nanos)(data, preferred) }
        });
        let expected_presentation = expected_presentation.and_then(positive_nanos);
        Some(DisplayFrameTiming {
            frame_time,
            expected_presentation,
        })
    }
}

fn positive_nanos(nanos: i64) -> Option<Duration> {
    u64::try_from(nanos)
        .ok()
        .filter(|nanos| *nanos > 0)
        .map(Duration::from_nanos)
}

type OnDisplayFrame = Box<dyn Fn(BTreeSet<SurfaceId>, Option<DisplayFrameTiming>) + Send>;

struct FrameRequests {
    choreographer: NonNull<ndk_sys::AChoreographer>,
    vsync_api: Option<VsyncApi>,
    requested: RefCell<RequestedDisplayFrames>,
    on_frame: OnDisplayFrame,
}

impl DisplayFrames {
    pub(crate) fn start(
        on_frame: impl Fn(BTreeSet<SurfaceId>, Option<DisplayFrameTiming>) + Send + 'static,
        on_failure: impl FnOnce(DisplayFramesError) + Send + 'static,
    ) -> Result<Self, DisplayFramesError> {
        let stop = Arc::new(
            eventfd(0, EventfdFlags::CLOEXEC).map_err(DisplayFramesError::CreateStopEvent)?,
        );
        let (requests, requested) =
            display_frame_requests().map_err(DisplayFramesError::CreateRequestEvent)?;
        let (prepared, started) = mpsc::sync_channel(1);
        let on_frame: OnDisplayFrame = Box::new(on_frame);
        let stop_requests = Arc::clone(&stop);
        let thread = (thread::Builder::new().name("display frames".to_owned()))
            .spawn(move || {
                if let Err(error) = request_frames(requested, on_frame, &stop_requests, &prepared) {
                    on_failure(error);
                }
            })
            .map_err(DisplayFramesError::StartThread)?;
        (started.recv()).map_err(|mpsc::RecvError| DisplayFramesError::NoChoreographer)?;
        Ok(Self {
            stop,
            requests,
            thread: Some(thread),
        })
    }

    pub(crate) fn requests(&self) -> DisplayFrameRequests {
        self.requests.clone()
    }
}

impl Drop for DisplayFrames {
    fn drop(&mut self) {
        let _fresh_counter_takes_the_stop = rustix::io::write(&self.stop, &1_u64.to_ne_bytes());
        if let Some(thread) = self.thread.take() {
            let _panicked_thread_requests_no_more_frames = thread.join();
        }
    }
}

fn request_frames(
    requested: RequestedDisplayFrames,
    on_frame: OnDisplayFrame,
    stop_requests: &OwnedFd,
    prepared: &mpsc::SyncSender<()>,
) -> Result<(), DisplayFramesError> {
    let looper = ThreadLooper::prepare();
    // SAFETY: Native code calls `AChoreographer_getInstance` to get the Choreographer on a thread, and ndk-sys 0.6.0
    // offers that function only as an unsafe fn. The call requires a looper on the calling thread, which
    // `ThreadLooper::prepare` created above.
    let Some(choreographer) = NonNull::new(unsafe { ndk_sys::AChoreographer_getInstance() }) else {
        return Ok(());
    };
    let requests = FrameRequests {
        choreographer,
        vsync_api: VsyncApi::load(),
        requested: RefCell::new(requested),
        on_frame,
    };
    let _starter_waits_for_the_choreographer = prepared.send(());
    let foreign = looper.as_foreign();
    (foreign.add_fd(
        stop_requests.as_fd(),
        STOP_REQUESTED,
        FdEvent::INPUT,
        ptr::null_mut(),
    ))
    .map_err(|LooperError| DisplayFramesError::Poll)?;
    (foreign.add_fd(
        requests.requested.borrow().wake(),
        FRAME_REQUESTED,
        FdEvent::INPUT,
        ptr::null_mut(),
    ))
    .map_err(|LooperError| DisplayFramesError::Poll)?;
    loop {
        match looper
            .poll_once()
            .map_err(|LooperError| DisplayFramesError::Poll)?
        {
            Poll::Event {
                ident: STOP_REQUESTED,
                ..
            } => return Ok(()),
            Poll::Event {
                ident: FRAME_REQUESTED,
                ..
            } => requests.take_woken()?,
            Poll::Event { .. } | Poll::Wake | Poll::Callback | Poll::Timeout => {}
        }
    }
}

impl FrameRequests {
    fn take_woken(&self) -> Result<(), DisplayFramesError> {
        let next = (self.requested.borrow_mut().take_woken())
            .map_err(DisplayFramesError::ReadRequestEvent)?;
        match next {
            NextFrameCallback::Post => self.post(),
            NextFrameCallback::AlreadyPosted | NextFrameCallback::Unneeded => {}
        }
        Ok(())
    }

    fn deliver_due(&self, timing: Option<DisplayFrameTiming>) {
        let due = self.requested.borrow_mut().take_due();
        if !due.is_empty() {
            (self.on_frame)(due, timing);
        }
    }

    fn post(&self) {
        if let Some(vsync_api) = self.vsync_api {
            // SAFETY: Native code requests API 33+ VSync timelines only through `AChoreographer_postVsyncCallback`,
            // resolved dynamically above. `choreographer` is tied to the looper on this thread. The Choreographer
            // calls `deliver_next_vsync` only inside `poll_once` on this thread, and `request_frames` does not drop
            // `self` until it stops polling, so the pointer handed over is valid for every call.
            unsafe {
                (vsync_api.post_vsync_callback)(
                    self.choreographer.as_ptr(),
                    Some(deliver_next_vsync),
                    ptr::from_ref(self).cast_mut().cast(),
                );
            }
            return;
        }
        // SAFETY: Native code requests the next frame only through `AChoreographer_postFrameCallback64`, which
        // ndk-sys 0.6.0 offers only as an unsafe fn. `choreographer` is tied to the looper on this thread. The
        // Choreographer calls `deliver_next_frame` only inside `poll_once` on this thread, and `request_frames` does
        // not drop `self` until it stops polling, so the pointer handed over is valid for every call.
        unsafe {
            ndk_sys::AChoreographer_postFrameCallback64(
                self.choreographer.as_ptr(),
                Some(deliver_next_frame),
                ptr::from_ref(self).cast_mut().cast(),
            );
        }
    }
}

extern "C" fn deliver_next_vsync(
    callback_data: *const ndk_sys::AChoreographerFrameCallbackData,
    requests: *mut c_void,
) {
    // SAFETY: Only `FrameRequests::post` registers this callback, with a pointer to the `FrameRequests` that
    // `request_frames` does not drop while the Choreographer can call it. Nothing writes through that pointer.
    let requests = unsafe { &*requests.cast::<FrameRequests>() };
    if panic::catch_unwind(AssertUnwindSafe(|| {
        let timing = NonNull::new(callback_data.cast_mut())
            .zip(requests.vsync_api)
            .and_then(|(data, vsync_api)| vsync_api.read_timing(data));
        requests.deliver_due(timing);
    }))
    .is_err()
    {
        log::error!("display vsync callback panicked before delivering the frame");
    }
}

extern "C" fn deliver_next_frame(frame_time_nanos: i64, requests: *mut c_void) {
    // SAFETY: Only `FrameRequests::post` registers this callback, with a pointer to the `FrameRequests` that
    // `request_frames` does not drop while the Choreographer can call it. Nothing writes through that pointer.
    let requests = unsafe { &*requests.cast::<FrameRequests>() };
    if panic::catch_unwind(AssertUnwindSafe(|| {
        let timing = positive_nanos(frame_time_nanos).map(|frame_time| DisplayFrameTiming {
            frame_time,
            expected_presentation: None,
        });
        requests.deliver_due(timing);
    }))
    .is_err()
    {
        log::error!("display frame callback panicked before delivering the frame");
    }
}
