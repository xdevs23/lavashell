// SPDX-License-Identifier: GPL-3.0-only
use super::extent::ExtentChange;
use super::{
    Chain, DrawnFrame, FrameOutcome, PresentationTime, SkippedFrame, SurfaceTarget, present,
};
use crate::Error;
use crate::vulkan::skia_handoff::{
    SkiaImage, context_state, draw_acquired, gpu_render_target, image_info,
};
use ash::vk;
use lavashell_core::prelude::{OutputProfile, PixelSize};
use lavashell_renderer::scalar;
use lavashell_vulkan::{AcquiredImage, Acquisition, Fit, Presented};
use skia_safe::gpu::{self, DirectContext, SurfaceOrigin, vk as skvk};
use skia_safe::{Canvas, Surface};

impl SurfaceTarget {
    pub(in crate::vulkan) fn draw<T>(
        &mut self,
        context: &mut DirectContext,
        size: PixelSize,
        presentation_time: Option<PresentationTime>,
        draw: impl FnOnce(&Canvas) -> T,
    ) -> Result<DrawnFrame<T>, Error> {
        present::before_acquisition(self.presentation, size, presentation_time, || {
            self.draw_ready(context, size, presentation_time, draw)
        })
    }

    fn draw_ready<T>(
        &mut self,
        context: &mut DirectContext,
        size: PixelSize,
        presentation_time: Option<PresentationTime>,
        draw: impl FnOnce(&Canvas) -> T,
    ) -> Result<DrawnFrame<T>, Error> {
        let mut chain = self.current_chain(size)?;
        let drawn = self.draw_chain(&mut chain, context, presentation_time, draw);
        self.chain = Some(chain);
        drawn.inspect_err(|_| self.stale = true)
    }

    fn current_chain(&mut self, size: PixelSize) -> Result<Chain, Error> {
        if self.extent_change()? == ExtentChange::Changed {
            self.stale = true;
        }
        match self.chain.take() {
            Some(chain) if !self.stale && chain.requested_size == size => Ok(chain),
            old => {
                let chain = self.create_chain(size, old)?;
                self.stale = false;
                Ok(chain)
            }
        }
    }

    fn draw_chain<T>(
        &mut self,
        chain: &mut Chain,
        context: &mut DirectContext,
        presentation_time: Option<PresentationTime>,
        draw: impl FnOnce(&Canvas) -> T,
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
        let image = usize::try_from(acquired.index()).map_err(Error::SwapchainImageIndex)?;
        let extent = skia_extent(chain.swapchain.request().extent)?;
        let mut surface = self.image_surface(chain, &acquired, image, extent, context)?;
        let profile = chain.info.profile;
        let working = &mut chain.working;
        let (painted, finished) =
            draw_acquired(context, acquired, &mut surface, |context, target| {
                let working = working_surface(working, context, extent)?;
                let painted = draw(working.canvas());
                let mut output = skia_safe::Paint::default();
                let output = (output
                    .set_blend_mode(skia_safe::BlendMode::Src)
                    .set_dither(true))
                .set_color_filter(output_color_filter(profile)?);
                working.draw(
                    target,
                    (0, 0),
                    skia_safe::SamplingOptions::default(),
                    Some(&*output),
                );
                Ok(painted)
            })?;
        drop(surface);
        chain.layouts[image] = skvk::ImageLayout::PRESENT_SRC_KHR;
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

    fn image_surface(
        &self,
        chain: &Chain,
        acquired: &AcquiredImage,
        image: usize,
        extent: (i32, i32),
        context: &mut DirectContext,
    ) -> Result<Surface, Error> {
        let skia = SkiaImage {
            image: acquired.image().handle(),
            layout: chain.layouts[image],
            format: chain.format.skia(),
            usage: chain.swapchain.request().usage,
            queue_family: self.device.queue_family(),
            conversion: None,
        };
        // SAFETY: Skia receives the swapchain image without a lifetime. The image outlives every use of the
        // description. The render target made from the description is dropped in the frame that wraps the image, and
        // the chain owns the image.
        let info = unsafe { image_info(&skia) }?;
        let backend = gpu::backend_render_targets::make_vk(extent, &info);
        let output_space = lavashell_renderer::color::output_color_space(chain.info.profile)
            .ok_or(Error::OutputColorSpace(chain.info.profile))?;
        gpu::surfaces::wrap_backend_render_target(
            context,
            &backend,
            SurfaceOrigin::TopLeft,
            chain.format.color_type(),
            Some(output_space),
            None,
        )
        .ok_or_else(|| Error::WrapSwapchainImage(context_state(context)))
    }
}

fn skia_extent(extent: vk::Extent2D) -> Result<(i32, i32), Error> {
    let width = i32::try_from(extent.width).map_err(Error::SwapchainExtent)?;
    let height = i32::try_from(extent.height).map_err(Error::SwapchainExtent)?;
    Ok((width, height))
}

fn working_surface<'a>(
    working: &'a mut Option<Surface>,
    context: &mut DirectContext,
    extent: (i32, i32),
) -> Result<&'a mut Surface, Error> {
    if working.is_none() {
        let info = lavashell_renderer::color::working_image_info(extent)
            .map_err(Error::WorkingImageInfo)?;
        *working = gpu_render_target(context, &info, gpu::Budgeted::Yes);
    }
    working.as_mut().ok_or(Error::WorkingSurface)
}

// https://www.itu.int/pub/R-REP-BT.2408
const BT2408_HDR_REFERENCE_WHITE_CD_PER_M2: f64 = 203.0;

// https://webstore.iec.ch/en/publication/6171
const SCRGB_REFERENCE_WHITE_CD_PER_M2: f64 = 80.0;

fn output_color_filter(profile: OutputProfile) -> Result<Option<skia_safe::ColorFilter>, Error> {
    if profile != OutputProfile::ScRgb {
        return Ok(None);
    }
    let gain = scalar(BT2408_HDR_REFERENCE_WHITE_CD_PER_M2 / SCRGB_REFERENCE_WHITE_CD_PER_M2)
        .map_err(Error::OutputColorFilter)?;
    Ok(Some(skia_safe::color_filters::matrix_row_major(
        &[
            gain, 0.0, 0.0, 0.0, 0.0, 0.0, gain, 0.0, 0.0, 0.0, 0.0, 0.0, gain, 0.0, 0.0, 0.0, 0.0,
            0.0, 1.0, 0.0,
        ],
        skia_safe::color_filters::Clamp::No,
    )))
}
