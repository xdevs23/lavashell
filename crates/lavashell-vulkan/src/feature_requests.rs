// SPDX-License-Identifier: GPL-3.0-only
use crate::{DeviceFeature, Features};
use lavashell_enum_values::FlagSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RequestableFeature {
    DualSourceBlending,
    SamplerYcbcrConversion,
    RobustBufferAccess,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DeviceFeatureRequests {
    requested: Features,
}

impl RequestableFeature {
    fn device_feature(self) -> DeviceFeature {
        match self {
            Self::DualSourceBlending => DeviceFeature::DualSourceBlending,
            Self::SamplerYcbcrConversion => DeviceFeature::SamplerYcbcrConversion,
            Self::RobustBufferAccess => DeviceFeature::RobustBufferAccess,
        }
    }
}

impl DeviceFeatureRequests {
    pub fn request(&mut self, feature: RequestableFeature) {
        self.requested = self.requested.with(feature.device_feature());
    }

    #[must_use]
    pub fn union(self, other: Self) -> Self {
        Self {
            requested: self.requested.union(other.requested),
        }
    }

    #[must_use]
    pub fn supported_by(&self, offered: Features) -> Features {
        self.requested.intersection(offered)
    }
}
