// SPDX-License-Identifier: GPL-3.0-only
use lavashell_hosting_protocol::SendProgress;
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::io::Errno;
use std::io;
use std::os::fd::OwnedFd;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FenceReadiness {
    Ready,
    Pending,
}

pub(crate) fn fence_readiness(revents: PollFlags) -> FenceReadiness {
    let ready = PollFlags::IN | PollFlags::ERR | PollFlags::HUP | PollFlags::NVAL;
    if revents.intersects(ready) {
        FenceReadiness::Ready
    } else {
        FenceReadiness::Pending
    }
}

pub(crate) fn poll_fence_readiness(fence: &OwnedFd) -> io::Result<FenceReadiness> {
    let mut watched = [PollFd::new(fence, PollFlags::IN)];
    let zero = Timespec::default();
    poll_through_interrupts(&mut watched, Some(&zero))?;
    Ok(fence_readiness(watched[0].revents()))
}

#[derive(Clone, Copy)]
pub(crate) struct SocketReadiness(PollFlags);

impl SocketReadiness {
    pub(crate) fn of(watched: &PollFd<'_>) -> Self {
        Self(watched.revents())
    }

    pub(crate) fn readable(self) -> bool {
        self.0
            .intersects(PollFlags::IN | PollFlags::HUP | PollFlags::ERR)
    }

    pub(crate) fn writable(self) -> bool {
        self.0.contains(PollFlags::OUT)
    }
}

pub(crate) fn socket_interest(sending: SendProgress) -> PollFlags {
    match sending {
        SendProgress::AllSent => PollFlags::IN,
        SendProgress::WaitsForWritable => PollFlags::IN | PollFlags::OUT,
    }
}

pub(crate) fn poll_through_interrupts(
    watched: &mut [PollFd<'_>],
    timeout: Option<&Timespec>,
) -> io::Result<()> {
    loop {
        match poll(watched, timeout) {
            Ok(_) => return Ok(()),
            Err(Errno::INTR) => {}
            Err(error) => return Err(error.into()),
        }
    }
}
