// SPDX-License-Identifier: GPL-3.0-only
use crate::display_frame_requests::{
    DisplayFrameRequests, NextFrameCallback, RequestedDisplayFrames, display_frame_requests,
};
use lavashell_core::surface::SurfaceId;
use ndk::looper::{FdEvent, LooperError, Poll, ThreadLooper};
use rustix::event::{EventfdFlags, eventfd};
use rustix::io::Errno;
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::ffi::c_void;
use std::os::fd::{AsFd, OwnedFd};
use std::panic::{self, AssertUnwindSafe};
use std::ptr::{self, NonNull};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};

#[derive(Debug, thiserror::Error)]
pub enum DisplayFramesError {
    #[error("cannot create the event that stops the thread that requests display frames")]
    CreateStopEvent(#[source] Errno),
    #[error("cannot create the event that wakes the thread that requests display frames")]
    CreateRequestEvent(#[source] Errno),
    #[error("cannot start the thread that requests display frames")]
    StartThread(#[source] std::io::Error),
    #[error("the thread that requests display frames has no Choreographer")]
    NoChoreographer,
    #[error("the looper of the thread that requests display frames failed")]
    Poll(#[source] LooperError),
    #[error("the thread that requests display frames cannot read the event that wakes it")]
    ReadRequestEvent(#[source] Errno),
}

pub(crate) struct DisplayFrames {
    stop: Arc<OwnedFd>,
    requests: DisplayFrameRequests,
    thread: Option<JoinHandle<()>>,
}

const STOP_REQUESTED: i32 = 0;
const FRAME_REQUESTED: i32 = 1;

type OnDisplayFrame = Box<dyn Fn(BTreeSet<SurfaceId>) + Send>;

struct FrameRequests {
    choreographer: NonNull<ndk_sys::AChoreographer>,
    requested: RefCell<RequestedDisplayFrames>,
    on_frame: OnDisplayFrame,
}

impl DisplayFrames {
    pub(crate) fn start(
        on_frame: impl Fn(BTreeSet<SurfaceId>) + Send + 'static,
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
    .map_err(DisplayFramesError::Poll)?;
    (foreign.add_fd(
        requests.requested.borrow().wake(),
        FRAME_REQUESTED,
        FdEvent::INPUT,
        ptr::null_mut(),
    ))
    .map_err(DisplayFramesError::Poll)?;
    loop {
        match looper.poll_once().map_err(DisplayFramesError::Poll)? {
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

    fn deliver_due(&self) {
        let due = self.requested.borrow_mut().take_due();
        if !due.is_empty() {
            (self.on_frame)(due);
        }
    }

    fn post(&self) {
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

extern "C" fn deliver_next_frame(
    _vsync_time_unused_by_frames_presented_at_once: i64,
    requests: *mut c_void,
) {
    // SAFETY: Only `FrameRequests::post` registers this callback, with a pointer to the `FrameRequests` that
    // `request_frames` does not drop while the Choreographer can call it. Nothing writes through that pointer.
    let requests = unsafe { &*requests.cast::<FrameRequests>() };
    let _panicked_delivery_leaves_the_host_without_this_frame =
        panic::catch_unwind(AssertUnwindSafe(|| requests.deliver_due()));
}
