// SPDX-License-Identifier: GPL-3.0-only
use crate::WebGpuDevice;
use send_wrapper::SendWrapper;
use web_sys::{
    GpuAddressMode, GpuFilterMode, GpuMipmapFilterMode, GpuSampler, GpuSamplerDescriptor,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Filter {
    Nearest,
    Linear,
}

impl Filter {
    fn raw(self) -> GpuFilterMode {
        match self {
            Self::Nearest => GpuFilterMode::Nearest,
            Self::Linear => GpuFilterMode::Linear,
        }
    }

    fn raw_mipmap(self) -> GpuMipmapFilterMode {
        match self {
            Self::Nearest => GpuMipmapFilterMode::Nearest,
            Self::Linear => GpuMipmapFilterMode::Linear,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AddressMode {
    ClampToEdge,
    Repeat,
    MirrorRepeat,
}

impl AddressMode {
    fn raw(self) -> GpuAddressMode {
        match self {
            Self::ClampToEdge => GpuAddressMode::ClampToEdge,
            Self::Repeat => GpuAddressMode::Repeat,
            Self::MirrorRepeat => GpuAddressMode::MirrorRepeat,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SamplerDescription {
    pub filter: Filter,
    pub address: AddressMode,
}

pub struct Sampler {
    raw: SendWrapper<GpuSampler>,
}

impl Sampler {
    #[must_use]
    pub fn new(device: &WebGpuDevice, description: SamplerDescription) -> Self {
        let SamplerDescription { filter, address } = description;
        let descriptor = GpuSamplerDescriptor::new();
        descriptor.set_mag_filter(filter.raw());
        descriptor.set_min_filter(filter.raw());
        descriptor.set_mipmap_filter(filter.raw_mipmap());
        descriptor.set_address_mode_u(address.raw());
        descriptor.set_address_mode_v(address.raw());
        descriptor.set_address_mode_w(address.raw());
        Self {
            raw: SendWrapper::new(device.raw().create_sampler_with_descriptor(&descriptor)),
        }
    }

    pub(crate) fn raw(&self) -> &GpuSampler {
        &self.raw
    }
}
