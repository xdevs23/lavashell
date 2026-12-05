// SPDX-License-Identifier: GPL-3.0-only
use super::ForeignProducerError;
use crate::external_encoding::Plane;
use ash::vk;
use std::num::NonZeroU64;

pub(super) struct StagedPlanes {
    bytes: Vec<u8>,
    size: NonZeroU64,
    copies: Vec<vk::BufferImageCopy>,
}

impl StagedPlanes {
    pub(super) fn checked(
        layouts: &[Plane],
        planes: &[&[u8]],
    ) -> Result<Self, ForeignProducerError> {
        require_plane_bytes(layouts, planes)?;
        let copies = plane_copies(layouts, planes)?;
        let bytes = planes.concat();
        let size = (u64::try_from(bytes.len()).ok()).ok_or(ForeignProducerError::StagedBytes)?;
        let size = NonZeroU64::new(size).ok_or(ForeignProducerError::NoPlaneBytes)?;
        Ok(Self {
            bytes,
            size,
            copies,
        })
    }

    pub(super) fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub(super) fn size(&self) -> NonZeroU64 {
        self.size
    }

    pub(super) fn copies(&self) -> &[vk::BufferImageCopy] {
        &self.copies
    }
}

fn require_plane_bytes(layouts: &[Plane], planes: &[&[u8]]) -> Result<(), ForeignProducerError> {
    for plane in 0..layouts.len().max(planes.len()) {
        let expected = match layouts.get(plane) {
            Some(layout) => layout.bytes(),
            None => Some(0),
        };
        let given = planes.get(plane).map_or(0, |bytes| bytes.len());
        if expected != Some(given) {
            return Err(ForeignProducerError::PlaneBytes {
                plane,
                expected,
                given,
            });
        }
    }
    Ok(())
}

fn plane_copies(
    layouts: &[Plane],
    planes: &[&[u8]],
) -> Result<Vec<vk::BufferImageCopy>, ForeignProducerError> {
    let mut offset: u64 = 0;
    (layouts.iter().zip(planes))
        .map(|(layout, bytes)| {
            let copy = vk::BufferImageCopy::default()
                .buffer_offset(offset)
                .image_subresource(
                    vk::ImageSubresourceLayers::default()
                        .aspect_mask(layout.aspect)
                        .layer_count(1),
                )
                .image_extent(layout.extent.into());
            offset = (u64::try_from(bytes.len()).ok())
                .and_then(|length| offset.checked_add(length))
                .ok_or(ForeignProducerError::StagedBytes)?;
            Ok(copy)
        })
        .collect()
}
