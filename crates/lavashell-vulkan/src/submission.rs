// SPDX-License-Identifier: GPL-3.0-only
use crate::fd::exported_fd;
use crate::sync::{Fence, SyncFdSemaphore};
use crate::{Device, Error, Semaphore, Status};
use ash::vk;
use std::os::fd::OwnedFd;
use std::sync::Arc;

pub struct Submission {
    fence: Fence,
    signaled: Option<SyncFdSemaphore>,
    held: Vec<Arc<Semaphore>>,
}

pub struct SyncFdSignal {
    pub submission: Submission,
    pub fence: Option<OwnedFd>,
}

impl Submission {
    pub(crate) fn new(fence: Fence) -> Self {
        Self {
            fence,
            signaled: None,
            held: Vec::new(),
        }
    }

    pub(crate) fn signaling(mut self, semaphore: SyncFdSemaphore) -> Self {
        self.signaled = Some(semaphore);
        self
    }

    #[must_use]
    pub fn holding(mut self, semaphore: Arc<Semaphore>) -> Self {
        self.held.push(semaphore);
        self
    }

    pub fn status(&self) -> Result<Status, Error> {
        self.fence.status()
    }

    pub fn wait(&self) -> Result<(), Error> {
        self.fence.wait()
    }
}

impl Drop for Submission {
    fn drop(&mut self) {
        if let Err(error) = self.fence.wait()
            && !error.is_device_lost()
        {
            log::error!("Vulkan work is released before it completed: {error}");
        }
        self.held.clear();
    }
}

impl Device {
    pub fn signal(self: &Arc<Self>) -> Result<Submission, Error> {
        let fence = Fence::new(self)?;
        // SAFETY: The batch waits on nothing and signals nothing.
        unsafe { self.submit(&vk::SubmitInfo::default(), &fence) }?;
        Ok(Submission::new(fence))
    }

    pub fn signal_sync_fd(self: &Arc<Self>) -> Result<SyncFdSignal, Error> {
        let semaphore = SyncFdSemaphore::new(self)?;
        let fence = Fence::new(self)?;
        let signals = [semaphore.handle()];
        // SAFETY: The batch waits on nothing. The semaphore it signals was created just above, so it is unsignaled and
        // has no pending operation. The submission below holds the semaphore until its fence signals.
        unsafe {
            self.submit(
                &vk::SubmitInfo::default().signal_semaphores(&signals),
                &fence,
            )
        }?;
        let submission = Submission::new(fence).signaling(semaphore);
        self.export_signal(submission)
    }

    pub(crate) fn export_signal(&self, submission: Submission) -> Result<SyncFdSignal, Error> {
        let Some(semaphore) = &submission.signaled else {
            return Ok(SyncFdSignal {
                submission,
                fence: None,
            });
        };
        let functions =
            ash::khr::external_semaphore_fd::Device::new(self.instance().ash(), self.ash());
        let info = vk::SemaphoreGetFdInfoKHR::default()
            .semaphore(semaphore.handle())
            .handle_type(vk::ExternalSemaphoreHandleTypeFlags::SYNC_FD);
        // SAFETY: ash 0.38 offers vkGetSemaphoreFdKHR only as an unsafe function. The device has the extension enabled,
        // as `SyncFdSemaphore::new` required. The semaphore was created exportable as a sync fd. A sync fd export needs
        // a pending signal operation: a submission holds its signaled semaphore only after a batch that signals it.
        let raw = unsafe { functions.get_semaphore_fd(&info) }.map_err(Error::ExportSemaphore)?;
        // SAFETY: `raw` comes from the export above, and a sync fd export hands its descriptor to the caller alone.
        let fence = unsafe { exported_fd(raw) };
        Ok(SyncFdSignal { submission, fence })
    }

    /// # Safety
    /// The batch has no command buffers. Each semaphore it waits on has a pending signal, and only this batch waits on
    /// it. Each semaphore it signals is unsignaled and has no pending operation. Every semaphore of the batch lives until
    /// `fence` signals.
    pub(crate) unsafe fn submit(&self, info: &vk::SubmitInfo, fence: &Fence) -> Result<(), Error> {
        // SAFETY: The lock in `with_queue` synchronizes the queue. The fence is unsignaled and unused. The caller
        // guarantees the states and the lifetimes of the semaphores. ash 0.38 offers vkQueueSubmit only as an unsafe
        // function.
        self.with_queue(|queue| unsafe {
            self.ash()
                .queue_submit(queue, std::slice::from_ref(info), fence.handle())
        })
        .map_err(Error::Submit)
    }
}
