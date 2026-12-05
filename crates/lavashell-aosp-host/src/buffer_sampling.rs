// SPDX-License-Identifier: GPL-3.0-only

use crate::native_api::{BufferDescription, BufferUsage, ForeignImports};
use lavashell_renderer::{Sampling, StreamRejection};

fn rejection(description: &BufferDescription) -> Option<StreamRejection> {
    let usage = &description.usage;
    let sampled = description.layers == 1 && usage.contains(&BufferUsage::GpuSampled);
    (!sampled
        || usage.contains(&BufferUsage::Protected)
        || usage.contains(&BufferUsage::MipmapComplete))
    .then_some(StreamRejection::UnusableBuffer)
}

pub(crate) fn read_sampling<P: ForeignImports>(
    importer: &P::Importer,
    buffer: &P::Buffer,
) -> Result<Sampling<P::Sampled>, P::PropertiesError> {
    let description = P::describe_buffer(buffer);
    if let Some(rejection) = rejection(&description) {
        return Ok(Sampling::Rejected(rejection));
    }
    let BufferDescription { size, alpha, .. } = description;
    let memory = P::read_memory(importer, buffer, size, alpha)?;
    Ok(memory.map_or(
        Sampling::Rejected(StreamRejection::UnusableBuffer),
        |memory| P::sampling(importer, memory),
    ))
}
