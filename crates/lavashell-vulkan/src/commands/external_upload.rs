// SPDX-License-Identifier: GPL-3.0-only
use super::transition::{self, Access};
use super::{Commands, CopyError, Recording, ResidentImage};
use crate::{
    BoundExternalImage, Buffer, BufferDescription, BufferMemoryKind, BufferUse, BufferUses, Device,
    Error, ExternalSampler, ExternalSampling, ForeignFormat, ForeignSampling, Image,
    ImageDescription, ImageState, QueueFamily,
};
use ash::vk;
use lavashell_enum_values::FlagSet;
use lavashell_enum_values::enum_with_values;
use std::num::NonZeroU64;
use std::sync::Arc;

const SAMPLED: ImageState = ImageState::new(
    vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
    QueueFamily::Device,
);

enum_with_values! {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum ExternalEncoding {
        Rgba8,
        Ycbcr420TwoPlanes,
    }

    pub const ALL;
}

struct Plane {
    aspect: vk::ImageAspectFlags,
    extent: vk::Extent2D,
    texel_bytes: u32,
}

impl Plane {
    fn bytes(&self) -> Option<usize> {
        let texels = u64::from(self.extent.width) * u64::from(self.extent.height);
        usize::try_from(texels * u64::from(self.texel_bytes)).ok()
    }
}

impl ExternalEncoding {
    #[must_use]
    pub const fn format(self) -> vk::Format {
        match self {
            Self::Rgba8 => vk::Format::R8G8B8A8_UNORM,
            Self::Ycbcr420TwoPlanes => vk::Format::G8_B8R8_2PLANE_420_UNORM,
        }
    }

    fn planes(self, extent: vk::Extent2D) -> Result<Vec<Plane>, Error> {
        match self {
            Self::Rgba8 => Ok(vec![Plane {
                aspect: vk::ImageAspectFlags::COLOR,
                extent,
                texel_bytes: 4,
            }]),
            Self::Ycbcr420TwoPlanes
                if !(extent.width.is_multiple_of(2) && extent.height.is_multiple_of(2)) =>
            {
                Err(Error::ImageExtent)
            }
            Self::Ycbcr420TwoPlanes => Ok(vec![
                Plane {
                    aspect: vk::ImageAspectFlags::PLANE_0,
                    extent,
                    texel_bytes: 1,
                },
                Plane {
                    aspect: vk::ImageAspectFlags::PLANE_1,
                    extent: vk::Extent2D {
                        width: extent.width / 2,
                        height: extent.height / 2,
                    },
                    texel_bytes: 2,
                },
            ]),
        }
    }

    fn sampling(self, device: &Device) -> ExternalSampling {
        match self {
            Self::Rgba8 => ExternalSampling::Rgba,
            Self::Ycbcr420TwoPlanes => {
                let format = self.format();
                let features = device.physical_device().optimal_tiling_features(format);
                let encoded = ForeignFormat {
                    format,
                    external_format: None,
                    features,
                    components: vk::ComponentMapping::default(),
                    model: vk::SamplerYcbcrModelConversion::YCBCR_709,
                    range: vk::SamplerYcbcrRange::ITU_NARROW,
                    chroma_offsets: [vk::ChromaLocation::COSITED_EVEN; 2],
                };
                let key = encoded.conversion(ForeignSampling::ReportedFormat);
                ExternalSampling::Converted(key)
            }
        }
    }
}

impl BoundExternalImage {
    pub fn uploaded(
        device: &Arc<Device>,
        encoding: ExternalEncoding,
        extent: vk::Extent2D,
        planes: &[&[u8]],
    ) -> Result<Self, Error> {
        let layouts = encoding.planes(extent)?;
        for plane in 0..layouts.len().max(planes.len()) {
            let expected = match layouts.get(plane) {
                Some(layout) => layout.bytes().ok_or(Error::ImageExtent)?,
                None => 0,
            };
            let given = planes.get(plane).map_or(0, |bytes| bytes.len());
            if expected != given {
                return Err(CopyError::PlaneBytes {
                    plane,
                    expected,
                    given,
                }
                .into());
            }
        }
        let staged = planes.concat();
        let size = u64::try_from(staged.len()).ok().and_then(NonZeroU64::new);
        let buffer = Buffer::new(
            device,
            BufferDescription {
                size: size.ok_or(Error::ImageExtent)?,
                uses: BufferUses::new([BufferUse::TransferSource]),
                memory: BufferMemoryKind::HostUpload,
            },
        )?;
        buffer.write(0, &staged)?;
        let description = ImageDescription {
            format: encoding.format(),
            extent,
            usage: vk::ImageUsageFlags::SAMPLED | vk::ImageUsageFlags::TRANSFER_DST,
        };
        let image = Image::new(device, &description)?;
        let mut recording = Commands::new(device)?.record()?;
        recording.discard(&image, vk::ImageLayout::TRANSFER_DST_OPTIMAL)?;
        recording.copy_planes(&buffer, &image, &layouts)?;
        recording.transition(&image, SAMPLED)?;
        let _commands: Commands = recording.finish()?.submit()?.reclaim()?;
        let sampler = ExternalSampler::new(device, encoding.sampling(device))?;
        let view = sampler.view(&image)?;
        Ok(Self::new(
            Arc::new(ResidentImage::found_in(image, SAMPLED, SAMPLED)),
            view,
            sampler,
        ))
    }
}

impl Recording {
    fn copy_planes(
        &mut self,
        buffer: &Arc<Buffer>,
        image: &Arc<Image>,
        planes: &[Plane],
    ) -> Result<(), Error> {
        let written = transition::transfer_destination(self.images.state(image)?.state);
        self.access(image, written, Some(Access::Write))?;
        let mut offset = 0;
        let copies: Vec<_> = (planes.iter())
            .map(|plane| {
                let copy = vk::BufferImageCopy::default()
                    .buffer_offset(offset)
                    .image_subresource(
                        vk::ImageSubresourceLayers::default()
                            .aspect_mask(plane.aspect)
                            .layer_count(1),
                    )
                    .image_extent(vk::Extent3D {
                        width: plane.extent.width,
                        height: plane.extent.height,
                        depth: 1,
                    });
                offset += u64::from(plane.extent.width)
                    * u64::from(plane.extent.height)
                    * u64::from(plane.texel_bytes);
                copy
            })
            .collect();
        // SAFETY: ash 0.38 offers vkCmdCopyBufferToImage only as an unsafe function. The command buffer is recording
        // outside a render pass. The image and the buffer belong to its device, and the image was created with the
        // transfer destination usage and is in the layout that the access step above brought it to. Each region copies
        // one whole plane of the image's format, at that plane's extent and texel size, from the bytes the caller gave
        // for it, which `uploaded` checked against that size and wrote into the buffer one plane after the other, so
        // every region lies inside the buffer. The host write happened before the submission, which makes it visible
        // to the device. The recording keeps an `Arc` of the buffer, and the image is tracked by it, until the
        // submission completes.
        unsafe {
            self.commands.device().ash().cmd_copy_buffer_to_image(
                self.commands.buffer,
                buffer.handle(),
                image.handle(),
                written.layout,
                &copies,
            );
        }
        self.buffers.push(Arc::clone(buffer));
        Ok(())
    }
}
