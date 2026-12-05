// SPDX-License-Identifier: GPL-3.0-only
use super::DeviceIdentity;
use crate::Error;
use ash::vk;

const EXPORTER: DeviceIdentity = DeviceIdentity {
    device_uuid: [1; vk::UUID_SIZE],
    driver_uuid: [2; vk::UUID_SIZE],
};

fn refused_import_on(importer: DeviceIdentity) -> bool {
    matches!(
        importer.require_exporter(EXPORTER),
        Err(Error::ForeignFromAnotherDevice { exporter, importer: refused })
            if *exporter == EXPORTER && *refused == importer
    )
}

#[test]
fn an_import_on_the_physical_device_and_driver_of_the_exporter_is_admitted() {
    assert!(EXPORTER.require_exporter(EXPORTER).is_ok());
}

#[test]
fn an_import_on_another_physical_device_is_refused() {
    assert!(refused_import_on(DeviceIdentity {
        device_uuid: [3; vk::UUID_SIZE],
        ..EXPORTER
    }));
}

#[test]
fn an_import_on_the_same_physical_device_under_another_driver_is_refused() {
    assert!(refused_import_on(DeviceIdentity {
        driver_uuid: [3; vk::UUID_SIZE],
        ..EXPORTER
    }));
}
