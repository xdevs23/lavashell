// SPDX-License-Identifier: GPL-3.0-only
use crate::{
    ConversionKey, DescriptorBinding, DescriptorError, DescriptorSetLayout, Device, Error, Image,
    ImageView, ImmutablySampled, Sampler, SamplerConversion, ShaderStages, ViewError,
};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ExternalSampling {
    Rgba,
    Converted(ConversionKey),
}

pub struct ExternalSampler {
    sampling: ExternalSampling,
    sampler: Arc<Sampler>,
}

impl ExternalSampler {
    pub fn new(device: &Arc<Device>, sampling: ExternalSampling) -> Result<Arc<Self>, Error> {
        let sampler = match sampling {
            ExternalSampling::Rgba => Sampler::linear_clamp(device)?,
            ExternalSampling::Converted(key) => {
                Sampler::converting(&SamplerConversion::new(device, key)?)?
            }
        };
        Ok(Arc::new(Self { sampling, sampler }))
    }

    #[must_use]
    pub const fn sampling(&self) -> ExternalSampling {
        self.sampling
    }

    pub fn view(&self, image: &Arc<Image>) -> Result<Arc<ImageView>, ViewError> {
        match self.sampler.conversion() {
            Some(conversion) => ImageView::converted(image, conversion),
            None => ImageView::new(image),
        }
    }

    pub fn set_layout(
        &self,
        bindings: &[DescriptorBinding],
        binding: u32,
        stages: ShaderStages,
    ) -> Result<Arc<DescriptorSetLayout>, DescriptorError> {
        let combined = ImmutablySampled {
            binding,
            stages,
            sampler: Arc::clone(&self.sampler),
        };
        DescriptorSetLayout::with_immutable_sampler(bindings, &combined)
    }
}
