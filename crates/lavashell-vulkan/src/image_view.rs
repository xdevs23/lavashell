// SPDX-License-Identifier: GPL-3.0-only
use crate::error::next_step_after;
use crate::{Device, Image, ImageFormat, SamplerConversion};
use ash::vk;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use std::ops::RangeInclusive;
use std::sync::Arc;

#[derive(Debug, thiserror::Error)]
pub enum ViewError {
    #[error("a view needs an image of a known format, but the image has an external format")]
    ExternalFormat,
    #[error("cannot create an image view")]
    Create(#[source] vk::Result),
    #[error("cannot create a sampler")]
    CreateSampler(#[source] vk::Result),
    #[error("cannot create a sampler conversion")]
    CreateConversion(#[source] vk::Result),
    #[error("a view of {0:?} samples through a sampler conversion")]
    ConversionRequired(vk::Format),
    #[error("the device does not reconstruct the chroma of {format:?} at {offset:?}")]
    ChromaSiting {
        format: vk::Format,
        offset: vk::ChromaLocation,
    },
    #[error("a conversion of {conversion:?} cannot view an image of {image:?}")]
    ConversionFormat {
        image: ImageFormat,
        conversion: ImageFormat,
    },
}

// https://registry.khronos.org/vulkan/specs/latest/html/vkspec.html#formats-requiring-sampler-ycbcr-conversion
const FORMATS_REQUIRING_CONVERSION: [RangeInclusive<vk::Format>; 2] = [
    vk::Format::G8B8G8R8_422_UNORM..=vk::Format::G16_B16_R16_3PLANE_444_UNORM,
    vk::Format::G8_B8R8_2PLANE_444_UNORM..=vk::Format::G16_B16R16_2PLANE_444_UNORM,
];

fn requires_conversion(format: vk::Format) -> bool {
    (FORMATS_REQUIRING_CONVERSION.iter()).any(|formats| formats.contains(&format))
}

pub struct ImageView {
    handle: vk::ImageView,
    format: vk::Format,
    image: Arc<Image>,
    conversion: Option<Arc<SamplerConversion>>,
}

pub struct Sampler {
    device: Arc<Device>,
    handle: vk::Sampler,
    conversion: Option<Arc<SamplerConversion>>,
}

impl ImageView {
    pub fn new(image: &Arc<Image>) -> Result<Arc<Self>, ViewError> {
        let ImageFormat::Known(format) = image.format() else {
            return Err(ViewError::ExternalFormat);
        };
        if requires_conversion(format) {
            return Err(ViewError::ConversionRequired(format));
        }
        let info = vk::ImageViewCreateInfo::default()
            .image(image.handle())
            .view_type(vk::ImageViewType::TYPE_2D)
            .format(format)
            .subresource_range(Image::subresources());
        let device = image.device();
        // SAFETY: ash 0.38 offers vkCreateImageView only as an unsafe function. The image belongs to the device. It is
        // a 2D color image of one level and one layer in this format, which samples without a conversion, and the view
        // covers all of it.
        let handle =
            unsafe { device.ash().create_image_view(&info, None) }.map_err(ViewError::Create)?;
        Ok(Arc::new(Self {
            handle,
            format,
            image: image.clone(),
            conversion: None,
        }))
    }

    pub fn converted(
        image: &Arc<Image>,
        conversion: &Arc<SamplerConversion>,
    ) -> Result<Arc<Self>, ViewError> {
        let key = conversion.key();
        if image.format() != key.image_format() {
            let (image, conversion) = (image.format(), key.image_format());
            return Err(ViewError::ConversionFormat { image, conversion });
        }
        let format = key.view_format();
        let mut converting =
            vk::SamplerYcbcrConversionInfo::default().conversion(conversion.handle());
        let info = vk::ImageViewCreateInfo::default()
            .image(image.handle())
            .view_type(vk::ImageViewType::TYPE_2D)
            .format(format)
            .subresource_range(Image::subresources())
            .push_next(&mut converting);
        let device = image.device();
        // SAFETY: ash 0.38 offers vkCreateImageView only as an unsafe function. The image and the conversion belong to
        // the device. The conversion was made for the format of the image, checked above: the view takes the format of
        // the conversion, which is the image format or, for an image of an external format, the undefined format with
        // the external format chained into the conversion. The view covers the one level and
        // layer of the 2D image.
        let handle =
            unsafe { device.ash().create_image_view(&info, None) }.map_err(ViewError::Create)?;
        Ok(Arc::new(Self {
            handle,
            format,
            image: image.clone(),
            conversion: Some(conversion.clone()),
        }))
    }

    #[must_use]
    pub fn handle(&self) -> vk::ImageView {
        self.handle
    }

    #[must_use]
    pub fn format(&self) -> vk::Format {
        self.format
    }

    #[must_use]
    pub fn image(&self) -> &Arc<Image> {
        &self.image
    }

    pub(crate) fn conversion(&self) -> Option<&Arc<SamplerConversion>> {
        self.conversion.as_ref()
    }
}

impl Drop for ImageView {
    fn drop(&mut self) {
        // SAFETY: ash 0.38 offers vkDestroyImageView only as an unsafe function. The view belongs to the device of its
        // image. Framebuffers, descriptor sets and recordings that use the view have an `Arc` of it.
        unsafe { (self.image.device().ash()).destroy_image_view(self.handle, None) };
    }
}

impl Sampler {
    pub fn linear_clamp(device: &Arc<Device>) -> Result<Arc<Self>, ViewError> {
        let clamp = vk::SamplerAddressMode::CLAMP_TO_EDGE;
        let info = vk::SamplerCreateInfo::default()
            .mag_filter(vk::Filter::LINEAR)
            .min_filter(vk::Filter::LINEAR)
            .address_mode_u(clamp)
            .address_mode_v(clamp)
            .address_mode_w(clamp);
        // SAFETY: ash 0.38 offers vkCreateSampler only as an unsafe function. The device exists as long as its `Arc`.
        // The sampler uses no anisotropy, no comparison and no conversion, so it needs no device feature.
        let handle = unsafe { device.ash().create_sampler(&info, None) }
            .map_err(ViewError::CreateSampler)?;
        Ok(Arc::new(Self {
            device: device.clone(),
            handle,
            conversion: None,
        }))
    }

    pub fn converting(conversion: &Arc<SamplerConversion>) -> Result<Arc<Self>, ViewError> {
        let clamp = vk::SamplerAddressMode::CLAMP_TO_EDGE;
        let filter = conversion.key().filter();
        let mut converting =
            vk::SamplerYcbcrConversionInfo::default().conversion(conversion.handle());
        let info = vk::SamplerCreateInfo::default()
            .mag_filter(filter)
            .min_filter(filter)
            .address_mode_u(clamp)
            .address_mode_v(clamp)
            .address_mode_w(clamp)
            .push_next(&mut converting);
        let device = conversion.device();
        // SAFETY: ash 0.38 offers vkCreateSampler only as an unsafe function. The device exists as long as the `Arc` of
        // the conversion, which belongs to it. The sampler clamps to the edge, uses normalized coordinates, no
        // anisotropy and no comparison, and filters with the chroma filter of the conversion, as a conversion without
        // separate reconstruction filters requires.
        let handle = unsafe { device.ash().create_sampler(&info, None) }
            .map_err(ViewError::CreateSampler)?;
        Ok(Arc::new(Self {
            device: device.clone(),
            handle,
            conversion: Some(conversion.clone()),
        }))
    }

    #[must_use]
    pub fn conversion(&self) -> Option<&Arc<SamplerConversion>> {
        self.conversion.as_ref()
    }

    #[must_use]
    pub fn handle(&self) -> vk::Sampler {
        self.handle
    }

    #[must_use]
    pub fn device(&self) -> &Arc<Device> {
        &self.device
    }
}

impl Drop for Sampler {
    fn drop(&mut self) {
        // SAFETY: ash 0.38 offers vkDestroySampler only as an unsafe function. The sampler belongs to the device.
        // Descriptor sets and recordings that use the sampler have an `Arc` of it.
        unsafe { self.device.ash().destroy_sampler(self.handle, None) };
    }
}

impl NamesNextStep for ViewError {
    fn next_step(&self) -> NextStep {
        match self {
            Self::Create(result) | Self::CreateSampler(result) | Self::CreateConversion(result) => {
                next_step_after(*result)
            }
            Self::ExternalFormat
            | Self::ConversionRequired(_)
            | Self::ChromaSiting { .. }
            | Self::ConversionFormat { .. } => NextStep::ReportTheFailure,
        }
    }
}
