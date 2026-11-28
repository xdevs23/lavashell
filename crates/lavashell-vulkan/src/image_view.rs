// SPDX-License-Identifier: GPL-3.0-only
use crate::error::next_step_after;
use crate::{Device, Image, ImageFormat};
use ash::vk;
use lavashell_error_chain::next_step::{NamesNextStep, NextStep};
use std::sync::Arc;

#[derive(Debug, thiserror::Error)]
pub enum ViewError {
    #[error("a view needs an image of a known format, but the image has an external format")]
    ExternalFormat,
    #[error("cannot create an image view")]
    Create(#[source] vk::Result),
    #[error("cannot create a sampler")]
    CreateSampler(#[source] vk::Result),
}

pub struct ImageView {
    handle: vk::ImageView,
    format: vk::Format,
    image: Arc<Image>,
}

pub struct Sampler {
    device: Arc<Device>,
    handle: vk::Sampler,
}

impl ImageView {
    pub fn new(image: &Arc<Image>) -> Result<Arc<Self>, ViewError> {
        let ImageFormat::Known(format) = image.format() else {
            return Err(ViewError::ExternalFormat);
        };
        let info = vk::ImageViewCreateInfo::default()
            .image(image.handle())
            .view_type(vk::ImageViewType::TYPE_2D)
            .format(format)
            .subresource_range(Image::subresources());
        let device = image.device();
        // SAFETY: ash 0.38 offers vkCreateImageView only as an unsafe function. The image belongs to the device. It is
        // a 2D color image of one level and one layer in this format, and the view covers all of it.
        let handle =
            unsafe { device.ash().create_image_view(&info, None) }.map_err(ViewError::Create)?;
        Ok(Arc::new(Self {
            handle,
            format,
            image: image.clone(),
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
        }))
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
            Self::Create(result) | Self::CreateSampler(result) => next_step_after(*result),
            Self::ExternalFormat => NextStep::ReportTheFailure,
        }
    }
}
