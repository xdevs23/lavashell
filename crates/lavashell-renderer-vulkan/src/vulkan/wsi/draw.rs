// SPDX-License-Identifier: GPL-3.0-only
use super::extent::ExtentChange;
use super::{Chain, DrawnFrame, FrameOutcome, PresentationTime, SkippedFrame, SurfaceTarget};
use crate::Error;
use ash::vk;
use lavashell_core::prelude::PixelSize;
use lavashell_draw::{DrawError, SurfaceBackend};
use lavashell_vulkan::{Acquisition, Fit, Presented, RenderTarget};

pub type PresentingBackend = dyn SurfaceBackend<RenderTarget, vk::SurfaceFormatKHR>;

impl SurfaceTarget {
    pub(in crate::vulkan) fn draw<T>(
        &mut self,
        backend: &mut PresentingBackend,
        size: PixelSize,
        presentation_time: Option<PresentationTime>,
        draw: impl FnOnce(&mut PresentingBackend, &mut RenderTarget) -> Result<T, DrawError>,
    ) -> Result<DrawnFrame<T>, Error> {
        super::present::before_acquisition(self.presentation, size, presentation_time, || {
            let mut chain = self.current_chain(backend, size)?;
            let drawn = self.draw_chain(&mut chain, backend, presentation_time, draw);
            self.chain = Some(chain);
            drawn.inspect_err(|_| self.stale = true)
        })
    }

    fn current_chain(
        &mut self,
        backend: &mut PresentingBackend,
        size: PixelSize,
    ) -> Result<Chain, Error> {
        if self.extent_change()? == ExtentChange::Changed {
            self.stale = true;
        }
        match self.chain.take() {
            Some(chain) if !self.stale && chain.requested_size == size => Ok(chain),
            old => {
                if let Some(old) = &old {
                    backend.retire(&old.key);
                }
                let chain = self.create_chain(backend, size, old)?;
                self.stale = false;
                Ok(chain)
            }
        }
    }

    fn draw_chain<T>(
        &mut self,
        chain: &mut Chain,
        backend: &mut PresentingBackend,
        presentation_time: Option<PresentationTime>,
        draw: impl FnOnce(&mut PresentingBackend, &mut RenderTarget) -> Result<T, DrawError>,
    ) -> Result<DrawnFrame<T>, Error> {
        chain.wait_for_frame_slot()?;
        let acquired = match chain.swapchain.acquire().map_err(Error::Acquire)? {
            Acquisition::Image(acquired) => acquired,
            Acquisition::NotReady => return Ok(DrawnFrame::Skipped(SkippedFrame::ImageNotReady)),
            Acquisition::OutOfDate => {
                self.stale = true;
                return Ok(DrawnFrame::Skipped(SkippedFrame::ChainOutOfDate));
            }
        };
        let acquired_fit = acquired.fit();
        let color_space = chain.swapchain.request().format.color_space;
        let mut target = RenderTarget::presenting(chain.key.clone(), acquired, color_space);
        let painted = draw(backend, &mut target).map_err(Error::DrawFrame)?;
        let finished = target.into_presentation().map_err(Error::FinishDrawing)?;
        self.presentation = self.presentation.after_submission(presentation_time);
        let time = presentation_time.map(PresentationTime::time);
        let (presented, completion) =
            (chain.swapchain.present(finished, time)).map_err(Error::Present)?;
        chain.frames.push_back(completion);
        let outcome = match presented {
            Presented::Shown(fit) => {
                let suboptimal = acquired_fit == Fit::Suboptimal || fit == Fit::Suboptimal;
                self.stale = suboptimal && self.transform.is_none();
                FrameOutcome::Shown
            }
            Presented::OutOfDate => {
                self.stale = true;
                FrameOutcome::Stale
            }
        };
        Ok(DrawnFrame::Drawn { outcome, painted })
    }
}
