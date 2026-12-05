// SPDX-License-Identifier: GPL-3.0-only

use crate::error::Error;
use crate::native_api::{CropRect, FencedImage, ForeignImports, ImageQueues};
use rustix::event::{PollFd, PollFlags, Timespec, poll};
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WriteProgress {
    Finished,
    Ongoing,
}

pub(crate) struct AcquiredImage<P: ImageQueues> {
    image: P::Image,
    acquire: Option<OwnedFd>,
}

pub(crate) fn acquire_next<P: ImageQueues>(
    reader: &P::Reader,
) -> Result<Option<AcquiredImage<P>>, P::MediaError> {
    // SAFETY: A latch must never wait for a producer. Only the asynchronous acquire returns the acquire fence without
    // waiting for it, and its condition is that the pixels of the image are accessed only after the fence has
    // signalled. `AcquiredImage` stores the fence with the image and returns only the buffer handle and the crop. The
    // stream passes a frame to the import of its pixels only after `write_progress` has returned `Finished`.
    let acquired = unsafe { P::acquire_next_image(reader) }?;
    Ok(acquired.map(|FencedImage { image, fence }| AcquiredImage {
        image,
        acquire: fence,
    }))
}

impl<P: ForeignImports> AcquiredImage<P> {
    pub fn hardware_buffer(&self) -> Result<P::Buffer, P::MediaError> {
        P::image_buffer(&self.image)
    }

    pub fn crop_rect(&self) -> Result<CropRect, P::MediaError> {
        P::image_crop(&self.image)
    }

    pub fn acquire_fence(&self) -> Option<BorrowedFd<'_>> {
        self.acquire.as_ref().map(AsFd::as_fd)
    }

    pub fn return_after(self, after: Option<OwnedFd>) {
        match after.or(self.acquire) {
            Some(fence) => P::return_image_after(self.image, fence),
            None => drop(self.image),
        }
    }

    pub fn write_progress(&self) -> Result<WriteProgress, Error<P>> {
        let Some(acquire) = &self.acquire else {
            return Ok(WriteProgress::Finished);
        };
        let mut fences = [PollFd::new(acquire, PollFlags::IN)];
        let without_waiting = Timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        let ready = poll(&mut fences, Some(&without_waiting)).map_err(Error::PollAcquireFence)?;
        Ok(if ready > 0 {
            WriteProgress::Finished
        } else {
            WriteProgress::Ongoing
        })
    }
}
