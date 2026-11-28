// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{BackendStep, CountedValue, VulkanDrawError};
use crate::pipelines::WORKING_FORMAT;
use lavashell_draw::{
    CompletedFrame, DrawError, ExecutionPlan, FrameMetrics, HostTarget, PixelExtent, PixelRange,
    ReadbackPixels, ReadbackRequest, WorkingImage, WorkingPixel,
};
use lavashell_vulkan::Buffer;

pub(crate) enum FrameRoot<'frame> {
    Host {
        target: &'frame mut HostTarget,
        decoded: &'frame mut WorkingImage,
        request: ReadbackRequest,
    },
    Render {
        request: ReadbackRequest,
    },
}

pub(crate) fn texel_bytes(texels: usize) -> Result<usize, VulkanDrawError> {
    let per_texel = usize::try_from(WORKING_FORMAT.texel_bytes())
        .map_err(VulkanDrawError::range(CountedValue::BufferBytes))?;
    per_texel
        .checked_mul(texels)
        .ok_or(VulkanDrawError::TooLarge {
            value: CountedValue::BufferBytes,
        })
}

fn decode(
    buffer: &Buffer,
    range: &PixelRange,
    image: &mut WorkingImage,
) -> Result<(), VulkanDrawError> {
    let bytes = buffer
        .read(0, texel_bytes(range.pixel_count())?)
        .map_err(VulkanDrawError::at(BackendStep::ReadBackPixels))?;
    let (texels, _partial_texel) = bytes.as_chunks::<{ size_of::<[u16; 4]>() }>();
    for ((x, y), texel) in range.pixels().zip(texels) {
        *image.pixel_mut(x, y) = WorkingPixel::from_f16_bits(bytemuck::cast(*texel));
    }
    Ok(())
}

impl FrameRoot<'_> {
    pub(crate) fn readback_range(
        &self,
        plan: &ExecutionPlan,
    ) -> Result<Option<PixelRange>, VulkanDrawError> {
        match self {
            Self::Host { .. } => Ok(plan
                .scissor()
                .and_then(|damage| damage.pixel_range(plan.extent()))),
            Self::Render { request } => match request {
                ReadbackRequest::None => Ok(None),
                ReadbackRequest::WorkingPixels => Ok(Some(plan.extent().pixel_range())),
                ReadbackRequest::OutputPixels | ReadbackRequest::WorkingAndOutputPixels => {
                    Err(VulkanDrawError::NoOutputImage { request: *request })
                }
            },
        }
    }

    pub(crate) fn complete(
        self,
        extent: PixelExtent,
        metrics: FrameMetrics,
        readback: Option<(&Buffer, &PixelRange)>,
    ) -> Result<CompletedFrame, DrawError> {
        let readback = match (self, readback) {
            (
                Self::Host {
                    target,
                    decoded,
                    request,
                },
                readback,
            ) => {
                if let Some((buffer, range)) = readback {
                    decode(buffer, range, decoded)?;
                    target.store_region(decoded, range)?;
                }
                target.readback(request)
            }
            (Self::Render { .. }, Some((buffer, range))) => {
                let mut working = WorkingImage::transparent(extent);
                decode(buffer, range, &mut working)?;
                ReadbackPixels::Working(working)
            }
            (Self::Render { .. }, None) => ReadbackPixels::None,
        };
        Ok(CompletedFrame { metrics, readback })
    }
}
