// SPDX-License-Identifier: GPL-3.0-only
use rustix::event::{EventfdFlags, eventfd};
use rustix::io::Errno;
use std::io;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};

pub(crate) struct Wake(OwnedFd);

const SIGNAL: [u8; size_of::<u64>()] = 1_u64.to_ne_bytes();

impl Wake {
    pub(crate) fn new() -> io::Result<Self> {
        Ok(Self(eventfd(
            0,
            EventfdFlags::CLOEXEC | EventfdFlags::NONBLOCK,
        )?))
    }

    pub(crate) fn signal(&self) {
        match rustix::io::write(&self.0, &SIGNAL) {
            Ok(_) | Err(Errno::AGAIN) => {}
            Err(error) => log::error!("cannot wake the thread that serves the guest: {error}"),
        }
    }

    pub(crate) fn clear(&self) -> io::Result<()> {
        let mut count = [0; size_of::<u64>()];
        match rustix::io::read(&self.0, &mut count) {
            Ok(_) | Err(Errno::AGAIN) => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
}

impl AsFd for Wake {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}
