// SPDX-License-Identifier: GPL-3.0-only
use lavashell_actor::Latest;
use std::sync::Arc;

#[derive(Default)]
pub struct OfferedShaderCalibration {
    stored: Option<Vec<u8>>,
    measured: MeasuredShaderCalibration,
    probes: ShaderProbes,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShaderProbes {
    #[default]
    Allowed,
    Forbidden,
}

#[derive(Clone, Default)]
pub struct MeasuredShaderCalibration {
    latest: Arc<Latest<Vec<u8>>>,
}

impl OfferedShaderCalibration {
    pub fn offer(&mut self, stored: Vec<u8>) {
        self.stored = Some(stored);
    }

    pub const fn set_probes(&mut self, probes: ShaderProbes) {
        self.probes = probes;
    }

    #[must_use]
    pub const fn probes(&self) -> ShaderProbes {
        self.probes
    }

    #[must_use]
    pub fn stored(&self) -> Option<&[u8]> {
        self.stored.as_deref()
    }

    #[must_use]
    pub const fn measured(&self) -> &MeasuredShaderCalibration {
        &self.measured
    }
}

impl MeasuredShaderCalibration {
    pub fn publish(&self, record: Vec<u8>) {
        self.latest.publish(record);
    }

    #[must_use]
    pub fn take(&self) -> Option<Vec<u8>> {
        self.latest.take().map(Arc::unwrap_or_clone)
    }
}
