// SPDX-License-Identifier: GPL-3.0-only
use crate::image::OPAQUE_FD_EXTENSIONS;
use crate::image_memory::ImageMemory;
use crate::{
    Error, ExportableImage, ForeignFormat, ForeignHandle, ForeignMemory, ForeignMemoryDescription,
    ImageDescription, OpaqueFdExport,
};
use ash::vk;
use std::ffi::CStr;

pub struct OpaqueFdForeignMemory {
    export: OpaqueFdExport,
    description: ForeignMemoryDescription,
}

impl ExportableImage {
    pub fn export_as_foreign(&self) -> Result<OpaqueFdForeignMemory, Error> {
        let export = self.export()?;
        let physical = self.device().physical_device();
        let ImageDescription {
            format,
            extent,
            usage,
        } = export.description();
        let allocation = export.allocation();
        let description = ForeignMemoryDescription {
            handle: ForeignHandle::OpaqueFd {
                exporter: physical.identity()?,
                usage,
            },
            allocation_size: allocation.size,
            memory_type_bits: 1 << allocation.memory_type,
            extent,
            format: ForeignFormat {
                format,
                external_format: None,
                features: physical.optimal_tiling_features(format),
                components: vk::ComponentMapping::default(),
                model: vk::SamplerYcbcrModelConversion::RGB_IDENTITY,
                range: vk::SamplerYcbcrRange::ITU_FULL,
                chroma_offsets: [vk::ChromaLocation::COSITED_EVEN; 2],
            },
        };
        Ok(OpaqueFdForeignMemory {
            export,
            description,
        })
    }
}

// SAFETY: `memory_chain` imports a duplicate of the opaque fd that `ExportableImage::export` read from one live
// allocation, through the import of `OpaqueFdExport`, which names the opaque fd handle that `description.handle`
// states. The descriptor keeps that allocation alive while it is open, and the driver owns the duplicate once the
// import succeeds. `Image::exportable` dedicated the allocation to an image it created on the physical device and
// driver whose identity `export_as_foreign` read into the handle, with the format, extent and usage of the export, and
// every other parameter as `Image` creates the imported image. `export_as_foreign` filled the description from that
// export: the exact allocation size, a mask holding only the memory type of the allocation, the extent and format of
// the image, the usage of the image in the handle, and the features the exporting physical device reports for that
// format with optimal tiling, which are those of the importer, since `import_foreign` refuses another physical device
// or driver.
unsafe impl ForeignMemory for OpaqueFdForeignMemory {
    const EXTENSIONS: &'static [&'static CStr] = OPAQUE_FD_EXTENSIONS;

    fn description(&self) -> &ForeignMemoryDescription {
        &self.description
    }

    fn memory_chain(
        &self,
        info: vk::MemoryAllocateInfo<'_>,
        allocate: impl FnOnce(&vk::MemoryAllocateInfo<'_>) -> Result<vk::DeviceMemory, Error>,
    ) -> Result<vk::DeviceMemory, Error> {
        self.export.memory_chain(info, allocate)
    }
}
