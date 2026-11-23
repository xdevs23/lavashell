// SPDX-License-Identifier: GPL-3.0-only
use ndk::looper::{ForeignLooper, LooperError, Poll, ThreadLooper};
use std::ffi::c_void;
use std::ops::ControlFlow;
use std::panic::{self, AssertUnwindSafe};
use std::ptr::{self, NonNull};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};

#[derive(Debug, thiserror::Error)]
pub enum DisplayFramesError {
    #[error("cannot start the thread that requests display frames")]
    StartThread(#[source] std::io::Error),
    #[error("the thread that requests display frames has no Choreographer")]
    NoChoreographer,
    #[error("the looper of the thread that requests display frames failed")]
    Poll(#[source] LooperError),
}

pub(crate) struct DisplayFrames {
    looper: ForeignLooper,
    stop: mpsc::Sender<()>,
    thread: Option<JoinHandle<()>>,
}

type FrameCallback = Box<dyn Fn() -> ControlFlow<()> + Send>;

struct FrameRequests {
    choreographer: NonNull<ndk_sys::AChoreographer>,
    on_frame: FrameCallback,
}

impl DisplayFrames {
    pub(crate) fn start(
        on_frame: impl Fn() -> ControlFlow<()> + Send + 'static,
        on_failure: impl FnOnce(DisplayFramesError) + Send + 'static,
    ) -> Result<Self, DisplayFramesError> {
        let (prepared, looper) = mpsc::sync_channel(1);
        let (stop, stopped) = mpsc::channel();
        let on_frame: FrameCallback = Box::new(on_frame);
        let thread = (thread::Builder::new().name("display frames".to_owned()))
            .spawn(move || {
                if let Err(error) = request_frames(on_frame, &prepared, &stopped) {
                    on_failure(DisplayFramesError::Poll(error));
                }
            })
            .map_err(DisplayFramesError::StartThread)?;
        let looper =
            (looper.recv()).map_err(|mpsc::RecvError| DisplayFramesError::NoChoreographer)?;
        Ok(Self {
            looper,
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for DisplayFrames {
    fn drop(&mut self) {
        let _ended_thread_reads_nothing = self.stop.send(());
        self.looper.wake();
        if let Some(thread) = self.thread.take() {
            let _panicked_thread_requests_no_more_frames = thread.join();
        }
    }
}

fn request_frames(
    on_frame: FrameCallback,
    prepared: &mpsc::SyncSender<ForeignLooper>,
    stopped: &mpsc::Receiver<()>,
) -> Result<(), LooperError> {
    let looper = ThreadLooper::prepare();
    // SAFETY: Native code calls `AChoreographer_getInstance` to get the Choreographer on a thread, and ndk-sys 0.6.0
    // offers that function only as an unsafe fn. The call requires a looper on the calling thread, which
    // `ThreadLooper::prepare` created above.
    let Some(choreographer) = NonNull::new(unsafe { ndk_sys::AChoreographer_getInstance() }) else {
        return Ok(());
    };
    let requests = FrameRequests {
        choreographer,
        on_frame,
    };
    let _starter_waits_for_the_looper = prepared.send(looper.as_foreign().clone());
    requests.post();
    loop {
        let woken = matches!(looper.poll_once()?, Poll::Wake);
        if woken && stopped.try_recv() != Err(mpsc::TryRecvError::Empty) {
            return Ok(());
        }
    }
}

impl FrameRequests {
    fn post(&self) {
        // SAFETY: Native code requests the next frame only through `AChoreographer_postFrameCallback64`, which
        // ndk-sys 0.6.0 offers only as an unsafe fn. `choreographer` is tied to the looper on this thread. The
        // Choreographer calls `request_next_frame` only inside `poll_once` on this thread, and `request_frames` does
        // not drop `self` until it stops polling, so the pointer handed over is valid for every call.
        unsafe {
            ndk_sys::AChoreographer_postFrameCallback64(
                self.choreographer.as_ptr(),
                Some(request_next_frame),
                ptr::from_ref(self).cast_mut().cast(),
            );
        }
    }
}

extern "C" fn request_next_frame(
    _vsync_time_unused_by_frames_presented_at_once: i64,
    requests: *mut c_void,
) {
    // SAFETY: Only `FrameRequests::post` registers this callback, with a pointer to the `FrameRequests` that
    // `request_frames` does not drop while the Choreographer can call it. Nothing writes through that pointer.
    let requests = unsafe { &*requests.cast::<FrameRequests>() };
    let requested = panic::catch_unwind(AssertUnwindSafe(|| (requests.on_frame)()));
    if matches!(requested, Ok(ControlFlow::Continue(()))) {
        requests.post();
    }
}
