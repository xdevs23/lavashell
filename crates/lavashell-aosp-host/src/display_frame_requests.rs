// SPDX-License-Identifier: GPL-3.0-only
mod error;
pub(crate) mod schedule;

pub use error::DisplayFramesError;
use lavashell_core::surface::SurfaceId;
use rustix::event::{EventfdFlags, eventfd};
use rustix::io::Errno;
use schedule::DisplayFrameSchedule;
pub use schedule::NextFrameCallback;
use std::collections::BTreeSet;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};
use std::sync::{Arc, mpsc};

pub fn display_frame_requests() -> Result<(DisplayFrameRequests, RequestedDisplayFrames), Errno> {
    let wake = Arc::new(eventfd(0, EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK)?);
    let (sender, arrived) = mpsc::channel();
    let requests = DisplayFrameRequests {
        sender,
        wake: Arc::clone(&wake),
    };
    let requested = RequestedDisplayFrames {
        arrived,
        wake,
        schedule: DisplayFrameSchedule::default(),
    };
    Ok((requests, requested))
}

#[derive(Clone)]
pub struct DisplayFrameRequests {
    sender: mpsc::Sender<SurfaceId>,
    wake: Arc<OwnedFd>,
}

impl DisplayFrameRequests {
    pub(crate) fn for_surface(&self, surface: SurfaceId) -> DisplayFrameRequest {
        DisplayFrameRequest {
            surface,
            requests: self.clone(),
        }
    }
}

#[derive(Clone)]
pub(crate) struct DisplayFrameRequest {
    surface: SurfaceId,
    requests: DisplayFrameRequests,
}

impl DisplayFrameRequest {
    pub(crate) fn request(&self) {
        let DisplayFrameRequests { sender, wake } = &self.requests;
        if sender.send(self.surface).is_ok() {
            let _counter_at_its_limit_already_wakes_the_reader =
                rustix::io::write(wake, &1_u64.to_ne_bytes());
        }
    }
}

pub struct RequestedDisplayFrames {
    arrived: mpsc::Receiver<SurfaceId>,
    wake: Arc<OwnedFd>,
    schedule: DisplayFrameSchedule,
}

impl RequestedDisplayFrames {
    #[must_use]
    pub fn wake(&self) -> BorrowedFd<'_> {
        self.wake.as_fd()
    }

    pub fn take_woken(&mut self) -> Result<NextFrameCallback, Errno> {
        let cleared = rustix::io::read(&*self.wake, &mut [0; 8]).map(|_counter_length| ());
        match cleared {
            Ok(()) | Err(Errno::AGAIN) => Ok(self.schedule.request(self.arrived.try_iter())),
            Err(error) => Err(error),
        }
    }

    pub fn take_due(&mut self) -> BTreeSet<SurfaceId> {
        self.schedule.fire(self.arrived.try_iter())
    }
}
