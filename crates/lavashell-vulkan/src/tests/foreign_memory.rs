// SPDX-License-Identifier: GPL-3.0-only
use super::*;
use std::num::NonZeroU64;

fn hardware_buffer(format: vk::Format, external_format: u64) -> ForeignMemoryDescription {
    ForeignMemoryDescription {
        handle: ForeignHandle::HardwareBuffer,
        allocation_size: 4096,
        memory_type_bits: 0b10,
        extent: vk::Extent2D {
            width: 16,
            height: 16,
        },
        format: ForeignFormat {
            format,
            external_format: NonZeroU64::new(external_format),
            features: vk::FormatFeatureFlags::SAMPLED_IMAGE,
            components: vk::ComponentMapping::default(),
            model: vk::SamplerYcbcrModelConversion::default(),
            range: vk::SamplerYcbcrRange::default(),
            chroma_offsets: [vk::ChromaLocation::default(); 2],
        },
    }
}

#[test]
fn foreign_memory_is_importable_in_each_format_it_reports() {
    let rgba = hardware_buffer(vk::Format::R8G8B8A8_UNORM, 0x22);
    for sampling in ForeignSampling::ALL {
        assert!(rgba.importable(sampling).is_ok());
    }
}

#[test]
fn foreign_memory_without_a_memory_type_is_not_importable() {
    let description = ForeignMemoryDescription {
        memory_type_bits: 0,
        ..hardware_buffer(vk::Format::R8G8B8A8_UNORM, 0x22)
    };
    for sampling in ForeignSampling::ALL {
        let refusal = description.importable(sampling).err();
        assert!(matches!(refusal, Some(Error::ForeignWithoutMemoryType)));
    }
}

#[test]
fn foreign_memory_without_a_vulkan_format_is_not_importable_in_its_reported_format() {
    let description = hardware_buffer(vk::Format::UNDEFINED, 0x22);
    let refusal = description
        .importable(ForeignSampling::ReportedFormat)
        .err();
    assert!(matches!(refusal, Some(Error::ForeignWithoutFormat)));
}

#[test]
fn foreign_memory_without_an_external_format_is_not_importable_in_one() {
    let description = hardware_buffer(vk::Format::R8G8B8A8_UNORM, 0);
    let refusal = description
        .importable(ForeignSampling::ExternalFormat)
        .err();
    assert!(matches!(refusal, Some(Error::ForeignWithoutExternalFormat)));
}

const EXPORTER: DeviceIdentity = DeviceIdentity {
    device_uuid: [1; vk::UUID_SIZE],
    driver_uuid: [2; vk::UUID_SIZE],
};

const EXPORTED_USAGE: vk::ImageUsageFlags = vk::ImageUsageFlags::SAMPLED;

const OPAQUE_FD: ForeignHandle = ForeignHandle::OpaqueFd {
    exporter: EXPORTER,
    usage: EXPORTED_USAGE,
};

#[test]
fn an_opaque_fd_imports_on_the_physical_device_and_driver_of_the_exporter_with_its_usage() {
    let admitted = OPAQUE_FD.require_identical_image(|| Ok(EXPORTER), EXPORTED_USAGE);

    assert!(admitted.is_ok());
}

#[test]
fn an_opaque_fd_import_on_another_physical_device_is_refused() {
    let importer = DeviceIdentity {
        device_uuid: [3; vk::UUID_SIZE],
        ..EXPORTER
    };

    let refused = OPAQUE_FD.require_identical_image(|| Ok(importer), EXPORTED_USAGE);

    assert!(matches!(
        refused,
        Err(Error::ForeignFromAnotherDevice { exporter, importer: refused_importer })
            if *exporter == EXPORTER && *refused_importer == importer
    ));
}

#[test]
fn an_opaque_fd_import_on_the_same_physical_device_under_another_driver_is_refused() {
    let importer = DeviceIdentity {
        driver_uuid: [3; vk::UUID_SIZE],
        ..EXPORTER
    };

    let refused = OPAQUE_FD.require_identical_image(|| Ok(importer), EXPORTED_USAGE);

    assert!(matches!(
        refused,
        Err(Error::ForeignFromAnotherDevice { exporter, importer: refused_importer })
            if *exporter == EXPORTER && *refused_importer == importer
    ));
}

#[test]
fn an_opaque_fd_import_with_another_usage_than_the_exported_image_is_refused() {
    let requested = EXPORTED_USAGE | vk::ImageUsageFlags::TRANSFER_SRC;

    let refused = OPAQUE_FD.require_identical_image(|| Ok(EXPORTER), requested);

    assert!(matches!(
        refused,
        Err(Error::ForeignUsage { exported, requested: refused_usage })
            if exported == EXPORTED_USAGE && refused_usage == requested
    ));
}
