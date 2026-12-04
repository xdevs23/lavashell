// SPDX-License-Identifier: GPL-3.0-only
use crate::{Device, DeviceFeature, Error, ForeignFormat, ForeignSampling, ImageFormat, ViewError};
use ash::vk;
use lavashell_enum_values::FlagSet;
use std::num::NonZeroU64;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ConversionKey {
    format: vk::Format,
    external_format: Option<NonZeroU64>,
    components: [vk::ComponentSwizzle; 4],
    model: vk::SamplerYcbcrModelConversion,
    range: vk::SamplerYcbcrRange,
    chroma_offsets: [vk::ChromaLocation; 2],
    filter: vk::Filter,
}

pub struct SamplerConversion {
    device: Arc<Device>,
    handle: vk::SamplerYcbcrConversion,
    key: ConversionKey,
}

impl ForeignFormat {
    #[must_use]
    pub fn conversion(&self, sampling: ForeignSampling) -> ConversionKey {
        let (format, external_format) = match sampling {
            ForeignSampling::ReportedFormat => (self.format, None),
            ForeignSampling::ExternalFormat => (vk::Format::UNDEFINED, self.external_format),
        };
        let linear = (self.features)
            .contains(vk::FormatFeatureFlags::SAMPLED_IMAGE_YCBCR_CONVERSION_LINEAR_FILTER);
        let swizzle = self.components;
        ConversionKey {
            format,
            external_format,
            components: [swizzle.r, swizzle.g, swizzle.b, swizzle.a],
            model: self.model,
            range: self.range,
            chroma_offsets: self.chroma_offsets,
            filter: if linear {
                vk::Filter::LINEAR
            } else {
                vk::Filter::NEAREST
            },
        }
    }
}

impl ConversionKey {
    pub(crate) const fn filter(&self) -> vk::Filter {
        self.filter
    }

    pub(crate) const fn view_format(&self) -> vk::Format {
        self.format
    }

    pub(crate) const fn image_format(&self) -> ImageFormat {
        match self.external_format {
            Some(external) => ImageFormat::External(external),
            None => ImageFormat::Known(self.format),
        }
    }
}

fn chroma_samples(offset: vk::ChromaLocation) -> vk::FormatFeatureFlags {
    if offset == vk::ChromaLocation::MIDPOINT {
        vk::FormatFeatureFlags::MIDPOINT_CHROMA_SAMPLES
    } else {
        vk::FormatFeatureFlags::COSITED_CHROMA_SAMPLES
    }
}

impl SamplerConversion {
    pub fn new(device: &Arc<Device>, key: ConversionKey) -> Result<Arc<Self>, Error> {
        device
            .physical_device()
            .require_version(vk::API_VERSION_1_1)?;
        if !device
            .features()
            .contains(DeviceFeature::SamplerYcbcrConversion)
        {
            return Err(Error::FeatureNotEnabled(
                DeviceFeature::SamplerYcbcrConversion,
            ));
        }
        if key.external_format.is_none() {
            let features = (device.physical_device()).optimal_tiling_features(key.format);
            if let Some(&offset) = (key.chroma_offsets.iter())
                .find(|offset| !features.contains(chroma_samples(**offset)))
            {
                let format = key.format;
                return Err(ViewError::ChromaSiting { format, offset }.into());
            }
        }
        let [r, g, b, a] = key.components;
        let [x_offset, y_offset] = key.chroma_offsets;
        let info = vk::SamplerYcbcrConversionCreateInfo::default()
            .format(key.format)
            .ycbcr_model(key.model)
            .ycbcr_range(key.range)
            .components(vk::ComponentMapping { r, g, b, a })
            .x_chroma_offset(x_offset)
            .y_chroma_offset(y_offset)
            .chroma_filter(key.filter);
        let mut external = vk::ExternalFormatANDROID::default()
            .external_format(key.external_format.map_or(0, NonZeroU64::get));
        let info = match key.external_format {
            Some(_) => info.push_next(&mut external),
            None => info,
        };
        // SAFETY: ash 0.38 offers vkCreateSamplerYcbcrConversion only as an unsafe function. The device exists as long
        // as its `Arc`, offers Vulkan 1.1 and enabled the samplerYcbcrConversion feature. The key comes from the format
        // that the driver reported for the imported memory: a known format with no external format, or the undefined
        // format with the external format chained. The chroma filter is linear only where the format reports linear
        // filtering for the conversion. A known format reports chroma samples at each offset of the key, checked
        // above, and an external format takes the offsets that the driver suggested for it.
        let handle = unsafe { device.ash().create_sampler_ycbcr_conversion(&info, None) }
            .map_err(ViewError::CreateConversion)?;
        Ok(Arc::new(Self {
            device: device.clone(),
            handle,
            key,
        }))
    }

    #[must_use]
    pub const fn key(&self) -> ConversionKey {
        self.key
    }

    pub(crate) const fn handle(&self) -> vk::SamplerYcbcrConversion {
        self.handle
    }

    #[must_use]
    pub fn device(&self) -> &Arc<Device> {
        &self.device
    }
}

impl Drop for SamplerConversion {
    fn drop(&mut self) {
        // SAFETY: ash 0.38 offers vkDestroySamplerYcbcrConversion only as an unsafe function. The conversion belongs to
        // the device. Samplers and image views made with it have an `Arc` of it.
        unsafe {
            (self.device.ash()).destroy_sampler_ycbcr_conversion(self.handle, None);
        };
    }
}
