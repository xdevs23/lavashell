// SPDX-License-Identifier: GPL-3.0-only
use super::Recording;
use super::transition::{self, Access};
use crate::color_format::ColorFormat;
use crate::{Buffer, BufferOffsetAlignment, BufferUse, Error, Image, ImageFormat, RecordableImage};
use ash::vk;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use std::num::{NonZeroU32, NonZeroU64};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CopyExtent {
    pub width: NonZeroU32,
    pub height: NonZeroU32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CopyRegion {
    pub x: u32,
    pub y: u32,
    pub extent: CopyExtent,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BufferRangeCopy {
    pub source_offset: u64,
    pub destination_offset: u64,
    pub size: NonZeroU64,
}

#[derive(Debug, thiserror::Error)]
pub enum CopyError {
    #[error("the copy reads and writes the same image")]
    WithinImage,
    #[error("the copy reads and writes the same buffer")]
    WithinBuffer,
    #[error("{size} bytes at offset {offset} do not fit in a buffer of {buffer} bytes")]
    OutsideBuffer {
        offset: u64,
        size: NonZeroU64,
        buffer: NonZeroU64,
    },
    #[error(
        "the copy needs one known format on both sides, but the source has {source_format:?} and the destination {destination_format:?}"
    )]
    Formats {
        source_format: ImageFormat,
        destination_format: ImageFormat,
    },
    #[error("the copied region {region:?} does not fit in an image of {image:?}")]
    OutsideImage {
        region: CopyRegion,
        image: vk::Extent2D,
    },
    #[error(
        "a copy between a buffer and an image moves only single-plane color formats, but the image has {0:?}"
    )]
    UnreadableFormat(ImageFormat),
    #[error(
        "{extent:?} texels of {texel_bytes} bytes each from offset {buffer_offset} on do not fit in a buffer of {size} bytes"
    )]
    BufferSize {
        extent: CopyExtent,
        texel_bytes: u32,
        buffer_offset: u64,
        size: NonZeroU64,
    },
    #[error(
        "plane {plane} of the image holds {expected} bytes, but {given} bytes were given for it"
    )]
    PlaneBytes {
        plane: usize,
        expected: usize,
        given: usize,
    },
    #[error(
        "the buffer offset {buffer_offset} is not a multiple of {alignment} bytes, the alignment a copy of its texels needs"
    )]
    MisalignedBufferOffset {
        buffer_offset: u64,
        alignment: NonZeroU64,
    },
    #[error(
        "the least common multiple of 4, the texel size of {texel_bytes} bytes and the optimal offset alignment {optimal:?} is larger than a buffer offset"
    )]
    AlignmentOutOfRange {
        texel_bytes: u32,
        optimal: Option<NonZeroU64>,
    },
}

impl NamesNextStep for CopyError {
    fn next_step(&self) -> NextStep {
        match self {
            Self::WithinImage
            | Self::WithinBuffer
            | Self::OutsideBuffer { .. }
            | Self::Formats { .. }
            | Self::OutsideImage { .. }
            | Self::UnreadableFormat(_)
            | Self::BufferSize { .. }
            | Self::PlaneBytes { .. }
            | Self::MisalignedBufferOffset { .. }
            | Self::AlignmentOutOfRange { .. } => NextStep::ReportTheFailure,
        }
    }
}

impl CopyRegion {
    #[must_use]
    pub const fn at_origin(extent: CopyExtent) -> Self {
        Self { x: 0, y: 0, extent }
    }

    fn offset_inside(self, image: &Image) -> Result<vk::Offset3D, CopyError> {
        let size = image.extent();
        let outside = CopyError::OutsideImage {
            region: self,
            image: size,
        };
        let axes = [
            (self.x, self.extent.width, size.width),
            (self.y, self.extent.height, size.height),
        ];
        let fits = axes.into_iter().all(|(start, length, room)| {
            u64::from(start) + u64::from(length.get()) <= u64::from(room)
        });
        match (fits, i32::try_from(self.x), i32::try_from(self.y)) {
            (true, Ok(x), Ok(y)) => Ok(vk::Offset3D { x, y, z: 0 }),
            _ => Err(outside),
        }
    }
}

impl CopyExtent {
    fn texels(self) -> vk::Extent3D {
        vk::Extent3D {
            width: self.width.get(),
            height: self.height.get(),
            depth: 1,
        }
    }
}

impl Recording {
    pub fn copy_image(
        &mut self,
        source: &impl RecordableImage,
        destination: &impl RecordableImage,
        region: CopyRegion,
    ) -> Result<(), Error> {
        let source = source.recorded_image().image();
        let destination = destination.recorded_image().image();
        if Arc::ptr_eq(source, destination) {
            return Err(CopyError::WithinImage.into());
        }
        match (source.format(), destination.format()) {
            (ImageFormat::Known(from), ImageFormat::Known(to)) if from == to => {}
            (source_format, destination_format) => {
                return Err(CopyError::Formats {
                    source_format,
                    destination_format,
                }
                .into());
            }
        }
        source.require_usage(vk::ImageUsageFlags::TRANSFER_SRC)?;
        destination.require_usage(vk::ImageUsageFlags::TRANSFER_DST)?;
        let source_offset = region.offset_inside(source)?;
        let destination_offset = region.offset_inside(destination)?;
        let read = transition::transfer_source(self.images.state(source)?.state);
        self.access(source, read, Some(Access::Read))?;
        let written = transition::transfer_destination(self.images.state(destination)?.state);
        self.access(destination, written, Some(Access::Write))?;
        let layers = Image::subresource_layers();
        let region = vk::ImageCopy::default()
            .src_subresource(layers)
            .dst_subresource(layers)
            .src_offset(source_offset)
            .dst_offset(destination_offset)
            .extent(region.extent.texels());
        let device = self.commands.device().ash();
        // SAFETY: ash 0.38 offers vkCmdCopyImage only as an unsafe function. The command buffer is recording outside a
        // render pass. Both images belong to its device, because the recording tracks only images of its device. They
        // are two images of one format, with the transfer usage that the copy needs, in the layouts that the access
        // step above brought them to, and the copied region fits in both. The recording has an `Arc` of both images
        // until its submission completes.
        unsafe {
            device.cmd_copy_image(
                self.commands.buffer,
                source.handle(),
                read.layout,
                destination.handle(),
                written.layout,
                &[region],
            );
        }
        Ok(())
    }

    pub fn copy_buffer_to_image(
        &mut self,
        buffer: &Arc<Buffer>,
        image: &impl RecordableImage,
        region: CopyRegion,
    ) -> Result<(), Error> {
        self.copy_buffer_range_to_image(buffer, 0, image, region)
    }

    pub fn copy_buffer_range_to_image(
        &mut self,
        buffer: &Arc<Buffer>,
        buffer_offset: u64,
        image: &impl RecordableImage,
        region: CopyRegion,
    ) -> Result<(), Error> {
        let image = image.recorded_image().image();
        self.commands
            .device()
            .require_same_device(buffer.device())?;
        image.require_usage(vk::ImageUsageFlags::TRANSFER_DST)?;
        buffer.require_use(BufferUse::TransferSource)?;
        let copied = buffer_image_copy(image, buffer, buffer_offset, region)?;
        let written = transition::transfer_destination(self.images.state(image)?.state);
        self.access(image, written, Some(Access::Write))?;
        // SAFETY: ash 0.38 offers vkCmdCopyBufferToImage only as an unsafe function. The command buffer is recording
        // outside a render pass. The image and the buffer belong to its device. The image has the transfer destination
        // usage and is in the layout that the access step above brought it to. The buffer has the transfer source use,
        // the region fits in the image, and its texels fit in the buffer from the offset on, which is a multiple of both
        // the texel size and 4. The host writes to the buffer happened before the submission, which makes them visible
        // to the device. The recording has an `Arc` of both until its
        // submission completes.
        unsafe {
            self.commands.device().ash().cmd_copy_buffer_to_image(
                self.commands.buffer,
                buffer.handle(),
                image.handle(),
                written.layout,
                &[copied],
            );
        }
        self.buffers.push(buffer.clone());
        Ok(())
    }

    pub fn copy_buffer(
        &mut self,
        source: &Arc<Buffer>,
        destination: &Arc<Buffer>,
        ranges: &[BufferRangeCopy],
    ) -> Result<(), Error> {
        if Arc::ptr_eq(source, destination) {
            return Err(CopyError::WithinBuffer.into());
        }
        let device = self.commands.device();
        device.require_same_device(source.device())?;
        device.require_same_device(destination.device())?;
        source.require_use(BufferUse::TransferSource)?;
        destination.require_use(BufferUse::TransferDestination)?;
        let regions = (ranges.iter())
            .map(|range| {
                require_inside(source, range.source_offset, range.size)?;
                require_inside(destination, range.destination_offset, range.size)?;
                Ok(vk::BufferCopy::default()
                    .src_offset(range.source_offset)
                    .dst_offset(range.destination_offset)
                    .size(range.size.get()))
            })
            .collect::<Result<Vec<_>, CopyError>>()?;
        if regions.is_empty() {
            return Ok(());
        }
        let shaders =
            vk::PipelineStageFlags::VERTEX_SHADER | vk::PipelineStageFlags::FRAGMENT_SHADER;
        let transfer = vk::PipelineStageFlags::TRANSFER;
        let write = vk::AccessFlags::TRANSFER_WRITE;
        let earlier = (shaders | transfer, write);
        let copying = (transfer, vk::AccessFlags::TRANSFER_READ | write);
        for buffer in [source, destination] {
            self.buffer_barrier(buffer, earlier, copying);
        }
        // SAFETY: ash 0.38 offers vkCmdCopyBuffer only as an unsafe function. The command buffer is recording outside a
        // render pass. Both buffers belong to its device and are two buffers, so the regions do not overlap. The source
        // has the transfer source use and the destination the transfer destination use, every region fits in both, and
        // there is at least one region. The host writes to the source happened before the submission, which makes them
        // visible to the device, and the barriers above make earlier transfer writes to both buffers visible to the
        // copy. The recording has an `Arc` of both buffers until its submission completes.
        unsafe {
            (self.commands.device().ash()).cmd_copy_buffer(
                self.commands.buffer,
                source.handle(),
                destination.handle(),
                &regions,
            );
        }
        self.buffer_barrier(
            destination,
            (transfer, write),
            (shaders, vk::AccessFlags::SHADER_READ),
        );
        self.buffers.push(source.clone());
        self.buffers.push(destination.clone());
        Ok(())
    }

    fn buffer_barrier(
        &mut self,
        buffer: &Buffer,
        (from_stages, from_access): (vk::PipelineStageFlags, vk::AccessFlags),
        (to_stages, to_access): (vk::PipelineStageFlags, vk::AccessFlags),
    ) {
        let barrier = vk::BufferMemoryBarrier::default()
            .src_access_mask(from_access)
            .dst_access_mask(to_access)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .buffer(buffer.handle())
            .size(vk::WHOLE_SIZE);
        // SAFETY: ash 0.38 offers vkCmdPipelineBarrier only as an unsafe function. The command buffer is recording
        // outside a render pass, and the buffer belongs to its device, as the caller checked. The barrier orders the
        // accesses of `to_stages` on the buffer after those of `from_stages`.
        unsafe {
            self.commands.device().ash().cmd_pipeline_barrier(
                self.commands.buffer,
                from_stages,
                to_stages,
                vk::DependencyFlags::empty(),
                &[],
                &[barrier],
                &[],
            );
        }
    }

    pub fn copy_image_to_buffer(
        &mut self,
        image: &impl RecordableImage,
        buffer: &Arc<Buffer>,
        region: CopyRegion,
    ) -> Result<(), Error> {
        let image = image.recorded_image().image();
        self.commands
            .device()
            .require_same_device(buffer.device())?;
        image.require_usage(vk::ImageUsageFlags::TRANSFER_SRC)?;
        buffer.require_use(BufferUse::TransferDestination)?;
        let region = buffer_image_copy(image, buffer, 0, region)?;
        let read = transition::transfer_source(self.images.state(image)?.state);
        self.access(image, read, Some(Access::Read))?;
        let device = self.commands.device().ash();
        let commands = self.commands.buffer;
        // SAFETY: ash 0.38 offers vkCmdCopyImageToBuffer only as an unsafe function. The command buffer is recording
        // outside a render pass. The image and the buffer belong to its device. The image has the transfer source usage
        // and is in the layout that the access step above brought it to. The buffer has the transfer destination use,
        // and the region fits in the image and its texels fit in the buffer. The recording has an `Arc` of both until its submission completes.
        unsafe {
            device.cmd_copy_image_to_buffer(
                commands,
                image.handle(),
                read.layout,
                buffer.handle(),
                &[region],
            );
        }
        let barrier = vk::BufferMemoryBarrier::default()
            .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
            .dst_access_mask(vk::AccessFlags::HOST_READ)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .buffer(buffer.handle())
            .size(vk::WHOLE_SIZE);
        // SAFETY: ash 0.38 offers vkCmdPipelineBarrier only as an unsafe function. The command buffer is recording
        // outside a render pass, and the buffer belongs to its device. The barrier makes the copy above visible to
        // reads of the host.
        unsafe {
            device.cmd_pipeline_barrier(
                commands,
                vk::PipelineStageFlags::TRANSFER,
                vk::PipelineStageFlags::HOST,
                vk::DependencyFlags::empty(),
                &[],
                &[barrier],
                &[],
            );
        }
        self.buffers.push(buffer.clone());
        Ok(())
    }
}

fn require_inside(buffer: &Buffer, offset: u64, size: NonZeroU64) -> Result<(), CopyError> {
    if u128::from(offset) + u128::from(size.get()) <= u128::from(buffer.size().get()) {
        Ok(())
    } else {
        Err(CopyError::OutsideBuffer {
            offset,
            size,
            buffer: buffer.size(),
        })
    }
}

fn buffer_image_copy(
    image: &Image,
    buffer: &Buffer,
    buffer_offset: u64,
    region: CopyRegion,
) -> Result<vk::BufferImageCopy, CopyError> {
    let format = image.format();
    let color = ColorFormat::of(format).ok_or(CopyError::UnreadableFormat(format))?;
    let offset = region.offset_inside(image)?;
    let extent = region.extent;
    let texel_bytes = color.texel_bytes();
    let alignment = BufferOffsetAlignment::REQUIRED.for_format(color)?;
    if !buffer_offset.is_multiple_of(alignment.get()) {
        return Err(CopyError::MisalignedBufferOffset {
            buffer_offset,
            alignment,
        });
    }
    let required = u128::from(buffer_offset)
        + u128::from(extent.width.get())
            * u128::from(extent.height.get())
            * u128::from(texel_bytes);
    let size = buffer.size();
    if required > u128::from(size.get()) {
        return Err(CopyError::BufferSize {
            extent,
            texel_bytes,
            buffer_offset,
            size,
        });
    }
    Ok(vk::BufferImageCopy::default()
        .buffer_offset(buffer_offset)
        .image_subresource(Image::subresource_layers())
        .image_offset(offset)
        .image_extent(extent.texels()))
}
