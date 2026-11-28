// SPDX-License-Identifier: GPL-3.0-only
use super::{Recorded, Recording, Submitted};
use crate::external_release::ExternalRelease;
use crate::{Error, Image, ImageState, QueueFamily, Semaphore};
use ash::vk;
use lavashell_store::SurfaceKey;
use std::sync::Arc;

pub struct RenderTarget {
    key: SurfaceKey,
    image: Arc<Image>,
    resting: ImageState,
    ready: Arc<Semaphore>,
    _exported_by: Option<ExternalRelease>,
}

pub(super) struct TrackedRenderTarget {
    key: SurfaceKey,
    image: Arc<Image>,
    resting: ImageState,
}

impl RenderTarget {
    #[must_use]
    pub const fn key(&self) -> SurfaceKey {
        self.key
    }

    #[must_use]
    pub fn image(&self) -> &Arc<Image> {
        &self.image
    }
}

impl Recording {
    pub fn track_render_target(&mut self, target: &RenderTarget) -> Result<(), Error> {
        if self.render_target.is_some() {
            return Err(Error::SecondRenderTarget);
        }
        match target.resting.family {
            QueueFamily::Device => self.track(&target.image, target.resting)?,
            QueueFamily::External => self.take_over(&target.image, target.resting)?,
        }
        self.render_target = Some(TrackedRenderTarget {
            key: target.key,
            image: target.image.clone(),
            resting: target.resting,
        });
        Ok(())
    }

    pub(super) fn rest_render_target(&mut self) -> Result<Option<SurfaceKey>, Error> {
        let Some(tracked) = self.render_target.take() else {
            return Ok(None);
        };
        match tracked.resting.family {
            QueueFamily::Device => self.transition(&tracked.image, tracked.resting)?,
            QueueFamily::External => self.hand_over(&tracked.image, tracked.resting)?,
        }
        Ok(Some(tracked.key))
    }
}

impl Recorded {
    pub fn submit_as_render_target(
        self,
        image: &Arc<Image>,
        resting: vk::ImageLayout,
    ) -> Result<(Submitted, RenderTarget), Error> {
        let resting = ImageState::new(resting, QueueFamily::Device);
        self.submit_as_new_render_target(image, resting, None)
    }

    pub(crate) fn submit_as_new_render_target(
        self,
        image: &Arc<Image>,
        resting: ImageState,
        exported_by: Option<ExternalRelease>,
    ) -> Result<(Submitted, RenderTarget), Error> {
        if self.render_target.is_some() {
            return Err(Error::RenderTargetNotSubmitted);
        }
        match self.final_state(image) {
            None => return Err(Error::ForeignObject),
            Some(state) if state != resting => return Err(Error::NotResting { state, resting }),
            Some(_) => {}
        }
        let ready = Semaphore::new(self.commands.device())?;
        let signals = [ready.handle()];
        // SAFETY: The batch does not wait for a semaphore. The semaphore it signals was created just above, so it is
        // unsignaled and does not have a pending operation. The submission has an `Arc` of the semaphore until it
        // completes.
        let mut submitted = unsafe { self.submit_batch(&[], &[], &signals) }?;
        submitted.submission = submitted.submission.holding(ready.clone());
        let target = RenderTarget {
            key: SurfaceKey::unique(),
            image: image.clone(),
            resting,
            ready,
            _exported_by: exported_by,
        };
        Ok((submitted, target))
    }

    pub fn submit_with_render_target(
        mut self,
        target: &mut RenderTarget,
    ) -> Result<Submitted, Error> {
        if self.render_target.take() != Some(target.key) {
            return Err(Error::RenderTargetNotTracked);
        }
        let ready = Semaphore::new(self.commands.device())?;
        let waits = [target.ready.handle()];
        let signals = [ready.handle()];
        // SAFETY: The ready semaphore of a render target always has a pending signal: the submission that created the
        // target signals the first one, and each submission with the target signals the next one, which replaces the
        // one it waited on. The target is borrowed mutably here, so only this batch waits on it. The semaphore that
        // the batch signals was created just above. The submission has an `Arc` of both semaphores until it completes.
        let mut submitted = unsafe {
            self.submit_batch(&waits, &[vk::PipelineStageFlags::ALL_COMMANDS], &signals)
        }?;
        let waited = std::mem::replace(&mut target.ready, ready.clone());
        submitted.submission = submitted.submission.holding(waited).holding(ready);
        Ok(submitted)
    }
}
