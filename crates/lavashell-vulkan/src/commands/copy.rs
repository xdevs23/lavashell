// SPDX-License-Identifier: GPL-3.0-only
use super::Recording;
use super::transition::{self, Access};
use crate::{Error, Image, ImageFormat};
use ash::vk;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use std::num::NonZeroU32;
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
}

impl NamesNextStep for CopyError {
    fn next_step(&self) -> NextStep {
        match self {
            Self::WithinImage | Self::Formats { .. } | Self::OutsideImage { .. } => {
                NextStep::ReportTheFailure
            }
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
        // step above brought them to, and the copied extent fits in both. The recording keeps both images alive until
        // its submission completes.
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
}
