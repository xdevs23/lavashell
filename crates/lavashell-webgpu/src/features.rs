// SPDX-License-Identifier: GPL-3.0-only
use crate::{JsException, WebGpuAcquireError};
use js_sys::JsString;
use lavashell_enum_values::{FlagSet, flag_set};
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{GpuFeatureName, GpuSupportedFeatures};

flag_set!(
    pub enum DeviceFeature in DeviceFeatures {
        DualSourceBlending,
        Float32Blendable,
        Float32Filterable,
    }
    pub const ALL;
);

impl DeviceFeature {
    fn raw(self) -> GpuFeatureName {
        match self {
            Self::DualSourceBlending => GpuFeatureName::DualSourceBlending,
            Self::Float32Blendable => GpuFeatureName::Float32Blendable,
            Self::Float32Filterable => GpuFeatureName::Float32Filterable,
        }
    }

    fn from_raw(raw: GpuFeatureName) -> Option<Self> {
        Self::ALL.into_iter().find(|feature| feature.raw() == raw)
    }
}

pub(crate) fn supported_features(
    features: &GpuSupportedFeatures,
) -> Result<DeviceFeatures, JsException> {
    (features.values().into_iter())
        .filter_map(|name| {
            name.map_or_else(
                |thrown| Some(Err(JsException::from(thrown))),
                |name| {
                    GpuFeatureName::from_js_value(&name)
                        .and_then(DeviceFeature::from_raw)
                        .map(Ok)
                },
            )
        })
        .collect::<Result<Vec<_>, _>>()
        .map(DeviceFeatures::new)
}

pub(crate) fn feature_names(features: DeviceFeatures) -> Result<Vec<JsString>, WebGpuAcquireError> {
    (features.iter())
        .map(|feature| {
            JsValue::from(feature.raw())
                .dyn_into::<JsString>()
                .ok()
                .ok_or(WebGpuAcquireError::FeatureName(feature))
        })
        .collect()
}
