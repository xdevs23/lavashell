// SPDX-License-Identifier: GPL-3.0-only
use super::Recording;
use super::transition::{self, Access};
use crate::color_format::ColorFormat;
use crate::{Buffer, BufferUse, Error, Image, ImageFormat};
use ash::vk;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use std::num::{NonZeroU32, NonZeroU64};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CopyExtent {
    pub width: NonZeroU32,
    pub height: NonZeroU32,
}

#[derive(Debug, thiserror::Error)]
pub enum CopyError {
    #[error("the copy reads and writes the same image")]
    WithinImage,
    #[error(
        "the copy needs one known format on both sides, but the source has {source_format:?} and the destination {destination_format:?}"
    )]
    Formats {
        source_format: ImageFormat,
        destination_format: ImageFormat,
    },
    #[error("the copied extent {extent:?} does not fit in an image of {image:?}")]
    OutsideImage {
        extent: CopyExtent,
        image: vk::Extent2D,
    },
    #[error("a readback copies only single-plane color formats, but the image has {0:?}")]
    UnreadableFormat(ImageFormat),
    #[error("{extent:?} texels of {texel_bytes} bytes each do not fit in a buffer of {size} bytes")]
    BufferSize {
        extent: vk::Extent2D,
        texel_bytes: u32,
        size: NonZeroU64,
    },
}

impl NamesNextStep for CopyError {
    fn next_step(&self) -> NextStep {
        match self {
            Self::WithinImage
            | Self::Formats { .. }
            | Self::OutsideImage { .. }
            | Self::UnreadableFormat(_)
            | Self::BufferSize { .. } => NextStep::ReportTheFailure,
        }
    }
}

impl CopyExtent {
    fn require_inside(self, image: &Image) -> Result<(), CopyError> {
        let size = image.extent();
        if self.width.get() <= size.width && self.height.get() <= size.height {
            Ok(())
        } else {
            Err(CopyError::OutsideImage {
                extent: self,
                image: size,
            })
        }
    }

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
        source: &Arc<Image>,
        destination: &Arc<Image>,
        extent: CopyExtent,
    ) -> Result<(), Error> {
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
        extent.require_inside(source)?;
        extent.require_inside(destination)?;
        let read = transition::transfer_source(self.images.state(source)?.state);
        self.access(source, read, Some(Access::Read))?;
        let written = transition::transfer_destination(self.images.state(destination)?.state);
        self.access(destination, written, Some(Access::Write))?;
        let layers = Image::subresource_layers();
        let region = vk::ImageCopy::default()
            .src_subresource(layers)
            .dst_subresource(layers)
            .extent(extent.texels());
        let device = self.commands.device().ash();
        // SAFETY: ash 0.38 offers vkCmdCopyImage only as an unsafe function. The command buffer is recording outside a
        // render pass. Both images belong to its device, because the recording tracks only images of its device. They
        // are two images of one format, with the transfer usage that the copy needs, in the layouts that the access
        // step above brought them to, and the copied extent fits in both. The recording has an `Arc` of both images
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

    pub fn copy_image_to_buffer(
        &mut self,
        image: &Arc<Image>,
        buffer: &Arc<Buffer>,
    ) -> Result<(), Error> {
        self.commands
            .device()
            .require_same_device(buffer.device())?;
        image.require_usage(vk::ImageUsageFlags::TRANSFER_SRC)?;
        buffer.require_use(BufferUse::TransferDestination)?;
        require_room(image, buffer)?;
        let read = transition::transfer_source(self.images.state(image)?.state);
        self.access(image, read, Some(Access::Read))?;
        let region = vk::BufferImageCopy::default()
            .image_subresource(Image::subresource_layers())
            .image_extent(image.extent().into());
        let device = self.commands.device().ash();
        let commands = self.commands.buffer;
        // SAFETY: ash 0.38 offers vkCmdCopyImageToBuffer only as an unsafe function. The command buffer is recording
        // outside a render pass. The image and the buffer belong to its device. The image has the transfer source usage
        // and is in the layout that the access step above brought it to. The buffer has the transfer destination use
        // and room for every byte of the image. The recording has an `Arc` of both until its submission completes.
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

fn require_room(image: &Image, buffer: &Buffer) -> Result<(), CopyError> {
    let format = image.format();
    let color = ColorFormat::of(format).ok_or(CopyError::UnreadableFormat(format))?;
    let extent = image.extent();
    let texel_bytes = color.texel_bytes();
    let required = u128::from(extent.width) * u128::from(extent.height) * u128::from(texel_bytes);
    let size = buffer.size();
    if required <= u128::from(size.get()) {
        Ok(())
    } else {
        Err(CopyError::BufferSize {
            extent,
            texel_bytes,
            size,
        })
    }
}
