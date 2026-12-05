// SPDX-License-Identifier: GPL-3.0-only
use crate::Error;
use ash::vk;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceIdentity {
    pub(crate) device_uuid: [u8; vk::UUID_SIZE],
    pub(crate) driver_uuid: [u8; vk::UUID_SIZE],
}

impl DeviceIdentity {
    pub(crate) fn require_exporter(self, exporter: Self) -> Result<(), Error> {
        if self == exporter {
            Ok(())
        } else {
            Err(Error::ForeignFromAnotherDevice {
                exporter: Box::new(exporter),
                importer: Box::new(self),
            })
        }
    }
}

#[cfg(test)]
mod tests;
