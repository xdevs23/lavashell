// SPDX-License-Identifier: GPL-3.0-only
use crate::external_encoding::ExternalEncoding;
use crate::foreign_producer::{ForeignProducer, ForeignProducerError};
use ash::vk;
use lavashell_vulkan::{
    BoundExternalImage, Device, ExternalSampler, ExternalSampling, ForeignMemory, ForeignSampling,
    ResidentImage,
};
use std::sync::Arc;

const UPLOADED_USAGE: vk::ImageUsageFlags = vk::ImageUsageFlags::from_raw(
    vk::ImageUsageFlags::SAMPLED.as_raw() | vk::ImageUsageFlags::TRANSFER_DST.as_raw(),
);

pub fn upload_external_image(
    device: &Arc<Device>,
    encoding: ExternalEncoding,
    extent: vk::Extent2D,
    planes: &[&[u8]],
) -> Result<BoundExternalImage, ForeignProducerError> {
    let mut producer = ForeignProducer::on_device_of(device)?;
    let memory = producer.produce(encoding, extent, UPLOADED_USAGE, planes)?;
    let format = &memory.description().format;
    let importable = memory
        .description()
        .importable(ForeignSampling::ReportedFormat)?;
    let sampling = match encoding {
        ExternalEncoding::Rgba8 | ExternalEncoding::Rgba16 | ExternalEncoding::Rgba16Float => {
            ExternalSampling::Rgba
        }
        ExternalEncoding::Ycbcr420TwoPlanes => {
            ExternalSampling::Converted(format.conversion(ForeignSampling::ReportedFormat))
        }
    };
    let resident = ResidentImage::import_foreign(
        device,
        &memory,
        &importable,
        UPLOADED_USAGE,
        vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
    )?;
    let sampler = ExternalSampler::new(device, sampling)?;
    let view = (sampler.view(resident.image())).map_err(lavashell_vulkan::Error::from)?;
    Ok(BoundExternalImage::new(Arc::new(resident), view, sampler))
}
