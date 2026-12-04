// SPDX-License-Identifier: GPL-3.0-only
use crate::error::{BackendStep, CountedValue, VulkanDrawError};
use crate::output_encode::{OutputImage, SurfaceOutput, TargetPixels};
use crate::packing::ExternalImages;
use crate::pipelines::{PipelineKey, Pipelines, WORKING_FORMAT};
use crate::sampled_state::SAMPLED;
use crate::steps::{PassClear, RootStart};
use crate::surface_state::{ResidentTarget, TargetImage};
use lavashell_draw::{
    DrawError, ExecutionPlan, HostTarget, PixelExtent, PixelRange, ReadbackPixels, ReadbackRequest,
    WorkingImage, WorkingPixel,
};
use lavashell_vulkan::{
    Buffer, ColorFormat, CopyExtent, CopyRegion, ExternalBindings, RecordableImage, Recorded,
    Recording, RenderTarget, Submitted,
};
use std::num::NonZeroU32;
use std::sync::Arc;

pub(crate) enum FrameRoot<'frame> {
    Host {
        target: &'frame mut HostTarget,
        decoded: &'frame mut WorkingImage,
        request: ReadbackRequest,
        working_read: Option<Readback>,
    },
    Render {
        target: &'frame mut RenderTarget,
        external: &'frame ExternalBindings,
        output: OutputImage,
        encoded: &'frame mut SurfaceOutput,
        request: ReadbackRequest,
        working_read: Option<Readback>,
        output_read: Option<Readback>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReadImage {
    Working,
    Output,
}

pub(crate) struct ImageRead {
    range: PixelRange,
    format: ColorFormat,
}

pub(crate) struct Readback {
    read: ImageRead,
    buffer: Arc<Buffer>,
}

fn copy_region(range: &PixelRange) -> Option<CopyRegion> {
    let length =
        |range: &std::ops::Range<u32>| NonZeroU32::new(range.end.checked_sub(range.start)?);
    Some(CopyRegion {
        x: range.columns.start,
        y: range.rows.start,
        extent: CopyExtent {
            width: length(&range.columns)?,
            height: length(&range.rows)?,
        },
    })
}

fn copy_read(
    recording: &mut Recording,
    source: &impl RecordableImage,
    readback: Option<&Readback>,
) -> Result<(), lavashell_vulkan::Error> {
    let Some((readback, region)) =
        readback.and_then(|readback| Some((readback, copy_region(&readback.read.range)?)))
    else {
        return Ok(());
    };
    recording.copy_image_to_buffer(source, &readback.buffer, region)
}

pub(crate) fn texel_bytes(format: ColorFormat, texels: usize) -> Result<usize, VulkanDrawError> {
    let per_texel = usize::try_from(format.texel_bytes())
        .map_err(VulkanDrawError::range(CountedValue::BufferBytes))?;
    per_texel
        .checked_mul(texels)
        .ok_or(VulkanDrawError::TooLarge {
            value: CountedValue::BufferBytes,
        })
}

fn read_bytes(readback: &Readback) -> Result<Vec<u8>, VulkanDrawError> {
    let read = &readback.read;
    (readback.buffer)
        .read(0, texel_bytes(read.format, read.range.pixel_count())?)
        .map_err(VulkanDrawError::at(BackendStep::ReadBackPixels))
}

fn decode(readback: &Readback, image: &mut WorkingImage) -> Result<(), VulkanDrawError> {
    let bytes = read_bytes(readback)?;
    let (texels, _partial_texel) = bytes.as_chunks::<{ size_of::<[u16; 4]>() }>();
    for ((x, y), texel) in readback.read.range.pixels().zip(texels) {
        *image.pixel_mut(x, y) = WorkingPixel::from_f16_bits(bytemuck::cast(*texel));
    }
    Ok(())
}

const fn reads_working(request: ReadbackRequest) -> bool {
    matches!(
        request,
        ReadbackRequest::WorkingPixels | ReadbackRequest::WorkingAndOutputPixels
    )
}

const fn reads_output(request: ReadbackRequest) -> bool {
    matches!(
        request,
        ReadbackRequest::OutputPixels | ReadbackRequest::WorkingAndOutputPixels
    )
}

#[derive(Clone, Copy)]
pub(crate) struct RootInputs<'frame> {
    pub(crate) external: ExternalImages<'frame>,
    pub(crate) start: RootStart,
}

impl FrameRoot<'_> {
    pub(crate) fn prepare_reads(
        &mut self,
        plan: &ExecutionPlan,
        mut buffer_for: impl FnMut(ReadImage, usize) -> Result<Arc<Buffer>, VulkanDrawError>,
    ) -> Result<(), VulkanDrawError> {
        let mut readback = |image, range: PixelRange, format| {
            let buffer = buffer_for(image, texel_bytes(format, range.pixel_count())?)?;
            let read = ImageRead { range, format };
            Ok::<_, VulkanDrawError>(Readback { read, buffer })
        };
        match self {
            Self::Host { working_read, .. } => {
                *working_read = (plan.scissor())
                    .and_then(|damage| damage.pixel_range(plan.extent()))
                    .map(|range| readback(ReadImage::Working, range, WORKING_FORMAT))
                    .transpose()?;
            }
            Self::Render {
                output,
                request,
                working_read,
                output_read,
                ..
            } => {
                let whole = plan.extent().pixel_range();
                *working_read = (reads_working(*request))
                    .then(|| readback(ReadImage::Working, whole.clone(), WORKING_FORMAT))
                    .transpose()?;
                *output_read = (reads_output(*request))
                    .then(|| readback(ReadImage::Output, whole, output.format()))
                    .transpose()?;
            }
        }
        Ok(())
    }

    pub(crate) const fn reads_back(&self) -> bool {
        match self {
            Self::Host { working_read, .. } => working_read.is_some(),
            Self::Render {
                working_read,
                output_read,
                ..
            } => working_read.is_some() || output_read.is_some(),
        }
    }

    pub(crate) fn copy_reads(
        &self,
        recording: &mut Recording,
        root: &ResidentTarget,
    ) -> Result<(), lavashell_vulkan::Error> {
        let working = root.resident().image();
        match self {
            Self::Host { working_read, .. } => copy_read(recording, working, working_read.as_ref()),
            Self::Render {
                target,
                working_read,
                output_read,
                ..
            } => {
                copy_read(recording, working, working_read.as_ref())?;
                copy_read(recording, &**target, output_read.as_ref())
            }
        }
    }

    pub(crate) fn inputs(&self) -> RootInputs<'_> {
        match self {
            Self::Host { target, .. } => RootInputs {
                external: ExternalImages::Host(target.external()),
                start: RootStart::Planned,
            },
            Self::Render {
                target, external, ..
            } => RootInputs {
                external: ExternalImages::Bound(external),
                start: if target.starts_from_its_pixels() {
                    RootStart::HostPixels
                } else {
                    RootStart::Planned
                },
            },
        }
    }

    pub(crate) fn decode(
        &mut self,
        recording: &mut Recording,
        pipelines: &Pipelines,
        into: &TargetImage,
        clear: &PassClear,
    ) -> Result<Option<PixelRange>, DrawError> {
        let Self::Render {
            target,
            output,
            encoded,
            ..
        } = self
        else {
            return Ok(None);
        };
        encoded.decode(recording, pipelines, into, target, output, clear)?;
        Ok(Some(clear.range.clone()))
    }

    pub(crate) fn track(&self, recording: &mut Recording) -> Result<(), lavashell_vulkan::Error> {
        match self {
            Self::Host { .. } => Ok(()),
            Self::Render { target, .. } => recording.track_render_target(target),
        }
    }

    pub(crate) fn pipelines(&self, plan: &ExecutionPlan, decodes: bool) -> Vec<PipelineKey> {
        let Self::Render { output, .. } = self else {
            return Vec::new();
        };
        let encodes = decodes || self.encoded_region(plan).is_some();
        (decodes.then_some(PipelineKey::Decode))
            .into_iter()
            .chain(encodes.then(|| output.encoding()))
            .collect()
    }

    fn encoded_region(&self, plan: &ExecutionPlan) -> Option<PixelRange> {
        let Self::Render { output, .. } = self else {
            return None;
        };
        let extent = plan.extent();
        match output.target_pixels() {
            TargetPixels::Kept => (plan.scissor()).and_then(|damage| damage.pixel_range(extent)),
            TargetPixels::Replaced => Some(extent.pixel_range()),
        }
    }

    pub(crate) fn encode(
        &mut self,
        recording: &mut Recording,
        pipelines: &Pipelines,
        root: &ResidentTarget,
        plan: &ExecutionPlan,
    ) -> Result<Option<PixelRange>, DrawError> {
        let Some(region) = self.encoded_region(plan) else {
            return Ok(None);
        };
        let Self::Render {
            target,
            output,
            encoded,
            ..
        } = self
        else {
            return Ok(None);
        };
        (recording.transition(root.resident().image(), SAMPLED))
            .map_err(VulkanDrawError::at(BackendStep::RecordFrame))?;
        encoded.record(recording, pipelines, target, output, &region)?;
        Ok(Some(region))
    }

    pub(crate) fn submit(&mut self, recorded: Recorded) -> Result<Submitted, VulkanDrawError> {
        let submitted = match self {
            Self::Host { .. } => recorded.submit(),
            Self::Render { target, .. } => recorded.submit_with_render_target(target),
        };
        submitted.map_err(VulkanDrawError::at(BackendStep::SubmitFrame))
    }

    pub(crate) fn read_back(self, extent: PixelExtent) -> Result<ReadbackPixels, DrawError> {
        let readback = match self {
            Self::Host {
                target,
                decoded,
                request,
                working_read,
            } => {
                if let Some(working) = &working_read {
                    decode(working, decoded)?;
                    target.store_region(decoded, &working.read.range)?;
                }
                target.readback(request)
            }
            Self::Render {
                output,
                working_read,
                output_read,
                ..
            } => {
                let working = (working_read.as_ref())
                    .map(|working| {
                        let mut image = WorkingImage::transparent(extent);
                        decode(working, &mut image)?;
                        Ok::<_, DrawError>(image)
                    })
                    .transpose()?;
                let encoded = (output_read.as_ref())
                    .map(|encoded| output.pixels(extent, &read_bytes(encoded)?))
                    .transpose()?;
                match (working, encoded) {
                    (None, None) => ReadbackPixels::None,
                    (Some(working), None) => ReadbackPixels::Working(working),
                    (None, Some(output)) => ReadbackPixels::Output(output),
                    (Some(working), Some(output)) => {
                        ReadbackPixels::WorkingAndOutput { working, output }
                    }
                }
            }
        };
        Ok(readback)
    }
}
