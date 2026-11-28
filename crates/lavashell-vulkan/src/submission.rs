// SPDX-License-Identifier: GPL-3.0-only
use crate::fd::exported_fd;
use crate::sync::{Fence, SyncFdSemaphore};
use crate::{Device, Error, Semaphore, Status};
use ash::vk;
use std::os::fd::OwnedFd;
use std::sync::Arc;

pub struct Submission {
    fence: Fence,
    _signaled: Option<SyncFdSemaphore>,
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
            _signaled: None,
            held: Vec::new(),
        }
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
        if let Err(error) = self.fence.wait() {
            log::error!("Vulkan work is released before it completed: {error}");
        }
        self.held.clear();
    }
}

impl Device {
    pub fn signal(self: &Arc<Self>) -> Result<Submission, Error> {
        let fence = Fence::new(self)?;
        self.submit(&vk::SubmitInfo::default(), &fence)?;
        Ok(Submission::new(fence))
    }

    pub fn signal_sync_fd(self: &Arc<Self>) -> Result<SyncFdSignal, Error> {
        let semaphore = SyncFdSemaphore::new(self)?;
        let fence = Fence::new(self)?;
        let signals = [semaphore.handle()];
        self.submit(
            &vk::SubmitInfo::default().signal_semaphores(&signals),
            &fence,
        )?;
        let submission = Submission {
            fence,
            _signaled: Some(semaphore),
            held: Vec::new(),
        };
        let functions =
            ash::khr::external_semaphore_fd::Device::new(self.instance().ash(), self.ash());
        let info = vk::SemaphoreGetFdInfoKHR::default()
            .semaphore(signals[0])
            .handle_type(vk::ExternalSemaphoreHandleTypeFlags::SYNC_FD);
        // SAFETY: ash 0.38 offers vkGetSemaphoreFdKHR only as an unsafe function. The device has the extension enabled,
        // as `SyncFdSemaphore::new` required. The semaphore was created exportable as a sync fd. A sync fd export needs
        // a pending signal operation, and `submission` contains it.
        let raw = unsafe { functions.get_semaphore_fd(&info) }.map_err(Error::ExportSemaphore)?;
        // SAFETY: `raw` comes from the export above, and a sync fd export hands its descriptor to the caller alone.
        let fence = unsafe { exported_fd(raw) };
        Ok(SyncFdSignal { submission, fence })
    }

    fn submit(&self, info: &vk::SubmitInfo, fence: &Fence) -> Result<(), Error> {
        // SAFETY: The lock in `with_queue` synchronizes the queue. The fence is unsignaled and unused. The batch does
        // not have command buffers, and it does not wait for a semaphore. A semaphore signaled by the batch exists in
        // the `Submission` until the fence signals. ash 0.38 offers vkQueueSubmit only as an unsafe function.
        self.with_queue(|queue| unsafe {
            self.ash()
                .queue_submit(queue, std::slice::from_ref(info), fence.handle())
        })
        .map_err(Error::Submit)
    }
}
